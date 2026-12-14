use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

pub const DEFAULT_BROKERS: [&str; 2] = ["broker-cn.emqx.io:1883", "broker.emqx.io:1883"];

const KEEPALIVE_SECS: u16 = 60;
const MAX_PACKET: usize = 4 * 1024 * 1024;

fn encode_len(mut len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut byte = (len % 128) as u8;
        len /= 128;
        if len > 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if len == 0 {
            return out;
        }
    }
}

fn encode_str(value: &str) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(2 + bytes.len());
    out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    out.extend_from_slice(bytes);
    out
}

async fn read_packet<R>(reader: &mut R) -> anyhow::Result<(u8, Vec<u8>)>
where
    R: AsyncRead + Unpin,
{
    let mut head = [0u8; 1];
    reader.read_exact(&mut head).await?;
    let fixed = head[0];

    let mut multiplier = 1usize;
    let mut len = 0usize;
    for _ in 0..4 {
        let mut byte = [0u8; 1];
        reader.read_exact(&mut byte).await?;
        len += (byte[0] as usize & 0x7f) * multiplier;
        multiplier *= 128;
        if byte[0] & 0x80 == 0 {
            break;
        }
    }
    if len > MAX_PACKET {
        return Err(anyhow::anyhow!("MQTT 报文过长: {}", len));
    }
    let mut body = vec![0u8; len];
    if len > 0 {
        reader.read_exact(&mut body).await?;
    }
    Ok((fixed, body))
}

fn parse_publish(fixed: u8, body: &[u8]) -> Option<(String, Vec<u8>)> {
    let qos = (fixed >> 1) & 0x03;
    if body.len() < 2 {
        return None;
    }
    let topic_len = u16::from_be_bytes([body[0], body[1]]) as usize;
    if body.len() < 2 + topic_len {
        return None;
    }
    let topic = String::from_utf8_lossy(&body[2..2 + topic_len]).to_string();
    let mut offset = 2 + topic_len;
    if qos > 0 {
        offset += 2;
    }
    if body.len() < offset {
        return None;
    }
    Some((topic, body[offset..].to_vec()))
}

struct PacketWriter {
    tx: mpsc::UnboundedSender<Vec<u8>>,
}

impl PacketWriter {
    fn send(&self, packet: Vec<u8>) {
        let _ = self.tx.send(packet);
    }
}

pub struct MqttClient {
    writer: PacketWriter,
    pid: AtomicU16,
    reader_task: tokio::task::JoinHandle<()>,
    writer_task: tokio::task::JoinHandle<()>,
}

impl Drop for MqttClient {
    fn drop(&mut self) {
        self.reader_task.abort();
        self.writer_task.abort();
    }
}

impl MqttClient {
    pub async fn connect_public(
        client_id: &str,
    ) -> anyhow::Result<(Self, mpsc::UnboundedReceiver<(String, Vec<u8>)>)> {
        let mut last = String::new();
        for broker in DEFAULT_BROKERS {
            match Self::connect(broker, client_id).await {
                Ok(v) => return Ok(v),
                Err(e) => last = format!("{}: {}", broker, e),
            }
        }
        Err(anyhow::anyhow!("公共 MQTT 节点均不可用（{}）", last))
    }

    pub async fn connect(
        broker: &str,
        client_id: &str,
    ) -> anyhow::Result<(Self, mpsc::UnboundedReceiver<(String, Vec<u8>)>)> {
        let stream = tokio::time::timeout(Duration::from_secs(8), TcpStream::connect(broker))
            .await
            .map_err(|_| anyhow::anyhow!("连接 {} 超时", broker))?
            .map_err(|e| anyhow::anyhow!("连接 {} 失败: {}", broker, e))?;
        let _ = stream.set_nodelay(true);
        let (mut read_half, mut write_half) = stream.into_split();

        let mut flags = encode_str("MQTT");
        flags.push(4);
        flags.push(0x02);
        flags.extend_from_slice(&KEEPALIVE_SECS.to_be_bytes());
        let mut body = flags;
        body.extend_from_slice(&encode_str(client_id));
        let mut connect_packet = vec![0x10];
        connect_packet.extend_from_slice(&encode_len(body.len()));
        connect_packet.extend_from_slice(&body);
        write_half.write_all(&connect_packet).await?;
        write_half.flush().await?;

        let (fixed, connack) = tokio::time::timeout(Duration::from_secs(10), read_packet(&mut read_half))
            .await
            .map_err(|_| anyhow::anyhow!("等待 CONNACK 超时"))??;
        if fixed >> 4 != 0x02 || connack.len() < 2 || connack[1] != 0 {
            return Err(anyhow::anyhow!("MQTT 连接被拒绝"));
        }

        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (pub_tx, pub_rx) = mpsc::unbounded_channel::<(String, Vec<u8>)>();

        let writer_task = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(25));
            loop {
                tokio::select! {
                    packet = cmd_rx.recv() => {
                        let Some(packet) = packet else { break };
                        if write_half.write_all(&packet).await.is_err() {
                            break;
                        }
                        let _ = write_half.flush().await;
                    }
                    _ = ticker.tick() => {
                        if write_half.write_all(&[0xC0, 0x00]).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });

        let reader_task = tokio::spawn(async move {
            loop {
                match read_packet(&mut read_half).await {
                    Ok((fixed, body)) => {
                        let kind = fixed >> 4;
                        if kind == 0x03 {
                            if let Some((topic, payload)) = parse_publish(fixed, &body) {
                                if pub_tx.send((topic, payload)).is_err() {
                                    break;
                                }
                            }
                        } else if kind == 0x0e {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        Ok((
            Self {
                writer: PacketWriter { tx: cmd_tx },
                pid: AtomicU16::new(0),
                reader_task,
                writer_task,
            },
            pub_rx,
        ))
    }

    fn next_pid(&self) -> u16 {
        let value = self.pid.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if value == 0 {
            1
        } else {
            value
        }
    }

    pub fn subscribe(&self, topic: &str) {
        let mut body = self.next_pid().to_be_bytes().to_vec();
        body.extend_from_slice(&encode_str(topic));
        body.push(0x00);
        let mut packet = vec![0x82];
        packet.extend_from_slice(&encode_len(body.len()));
        packet.extend_from_slice(&body);
        self.writer.send(packet);
    }

    pub fn publish(&self, topic: &str, payload: &[u8]) {
        let mut body = encode_str(topic);
        body.extend_from_slice(payload);
        let mut packet = vec![0x30];
        packet.extend_from_slice(&encode_len(body.len()));
        packet.extend_from_slice(&body);
        self.writer.send(packet);
    }
}
