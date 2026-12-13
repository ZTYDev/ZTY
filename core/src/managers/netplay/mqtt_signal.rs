//! MQTT 公共信令（ZTY-Link 风格）
//!
//! 通过免费公共 MQTT 节点（EMQX public broker）交换地址信息，
//! 实现"免服务器"的开箱即用 P2P 联机信令。
//!
//! 协议（MQTT 3.1.1，QoS0，不依赖任何第三方 crate）：
//! - 房主发布 retained 消息到 `ztylink/{room}`：{"type":"host", id, name, pub, lan, nat}
//! - 玩家订阅同 topic，收到 host 消息后发布自己的 guest 消息
//! - 房主收到 guest 消息后重发 host 消息（触发玩家开始打洞）
//!
//! 打洞协调时序：
//!   1. 玩家收到 host（已知房主公网/局域网地址）
//!   2. 玩家向房主公网地址发 UDP hello（在房主 NAT 建立映射）
//!   3. 玩家发布 guest（房主获知玩家地址）
//!   4. 房主收到 guest 后向玩家地址发 UDP hello（在玩家 NAT 建立映射），
//!      并重发 host 消息
//!   5. 玩家收到 host 第二版后开始 TCP 打洞（concurrent_punch）

use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// 默认公共 MQTT broker（EMQX 免费公共服务器）
pub const DEFAULT_MQTT_BROKERS: [&str; 2] = ["broker-cn.emqx.io:1883", "broker.emqx.io:1883"];

/// MQTT keepalive（秒）
const KEEPALIVE_SECS: u16 = 60;
/// 单条消息最大长度
const MAX_PACKET: usize = 64 * 1024;

/// 信令交换的对端信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalPeer {
    /// 本机唯一标识（用于忽略自己发布的 retained 消息）
    pub id: String,
    /// 昵称
    pub name: String,
    /// 公网地址 "ip:port"
    pub pub_addr: String,
    /// 局域网地址 "ip:port"
    pub lan_addr: String,
    /// NAT 类型字符串（NatType 的 Display）
    pub nat: String,
}

impl SignalPeer {
    pub fn new(id: String, name: String, pub_addr: String, lan_addr: String, nat: String) -> Self {
        Self { id, name, pub_addr, lan_addr, nat }
    }
}

/// 极简 MQTT 3.1.1 客户端（仅 QoS0 发布/订阅 + 心跳）
pub struct MqttClient {
    stream: TcpStream,
    client_id: String,
}

// ======================== MQTT 编解码 ========================

/// 编码 MQTT 剩余长度（1-4 字节）
fn encode_remaining_len(mut len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut byte = (len % 128) as u8;
        len /= 128;
        if len > 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if len == 0 {
            break;
        }
    }
    out
}

/// 长度前缀 UTF-8 字符串（MQTT 规范）
fn encode_utf8_str(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(2 + bytes.len());
    out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    out.extend_from_slice(bytes);
    out
}

/// 读取一条 MQTT 报文，返回 (固定头第一字节, 报文体)
async fn read_packet(stream: &mut TcpStream) -> anyhow::Result<(u8, Vec<u8>)> {
    let mut header = [0u8; 1];
    stream.read_exact(&mut header).await?;
    let fixed = header[0];

    // 解码剩余长度（最多 4 字节）
    let mut multiplier: usize = 1;
    let mut rem_len: usize = 0;
    for _ in 0..4 {
        let mut b = [0u8; 1];
        stream.read_exact(&mut b).await?;
        rem_len += (b[0] as usize & 0x7f) * multiplier;
        multiplier *= 128;
        if b[0] & 0x80 == 0 {
            break;
        }
    }
    if rem_len > MAX_PACKET {
        return Err(anyhow::anyhow!("MQTT 报文过长: {}", rem_len));
    }
    let mut body = vec![0u8; rem_len];
    if rem_len > 0 {
        stream.read_exact(&mut body).await?;
    }
    Ok((fixed, body))
}

/// 从 PUBLISH 报文体解析出 (topic, payload)
fn parse_publish(body: &[u8]) -> anyhow::Result<(String, Vec<u8>)> {
    if body.len() < 2 {
        return Err(anyhow::anyhow!("PUBLISH 报文过短"));
    }
    let topic_len = u16::from_be_bytes([body[0], body[1]]) as usize;
    if body.len() < 2 + topic_len {
        return Err(anyhow::anyhow!("PUBLISH topic 越界"));
    }
    let topic = String::from_utf8_lossy(&body[2..2 + topic_len]).to_string();
    let payload = body[2 + topic_len..].to_vec();
    Ok((topic, payload))
}

// ======================== MQTT 客户端 ========================

impl MqttClient {
    /// 连接公共 broker（按顺序尝试，全部失败则报错）
    pub async fn connect_public(client_id: &str) -> anyhow::Result<Self> {
        let mut last_err = String::new();
        for broker in DEFAULT_MQTT_BROKERS {
            match Self::connect(broker, client_id).await {
                Ok(c) => return Ok(c),
                Err(e) => {
                    last_err = format!("{}: {}", broker, e);
                    tracing::warn!("MQTT broker {} 连接失败: {}", broker, e);
                }
            }
        }
        Err(anyhow::anyhow!("所有公共 MQTT broker 均不可用: {}", last_err))
    }

    pub async fn connect(broker: &str, client_id: &str) -> anyhow::Result<Self> {
        let stream = tokio::time::timeout(Duration::from_secs(8), TcpStream::connect(broker))
            .await
            .map_err(|_| anyhow::anyhow!("连接超时"))??;

        let mut client = Self {
            stream,
            client_id: client_id.to_string(),
        };
        client.send_connect().await?;
        client.wait_connack().await?;
        Ok(client)
    }

    async fn send_connect(&mut self) -> anyhow::Result<()> {
        // 可变头
        let mut vh = Vec::new();
        vh.extend_from_slice(&encode_utf8_str("MQTT"));
        vh.push(0x04); // 协议级别 3.1.1
        vh.push(0x02); // clean session
        vh.extend_from_slice(&KEEPALIVE_SECS.to_be_bytes());
        // payload: client id
        let payload = encode_utf8_str(&self.client_id);

        let mut body = vh;
        body.extend_from_slice(&payload);
        let mut packet = vec![0x10];
        packet.extend_from_slice(&encode_remaining_len(body.len()));
        packet.extend_from_slice(&body);
        self.stream.write_all(&packet).await?;
        self.stream.flush().await?;
        Ok(())
    }

    async fn wait_connack(&mut self) -> anyhow::Result<()> {
        let (fixed, body) = read_packet(&mut self.stream).await?;
        if fixed >> 4 != 0x02 {
            return Err(anyhow::anyhow!("期望 CONNACK，收到 0x{:02x}", fixed));
        }
        if body.len() < 2 {
            return Err(anyhow::anyhow!("CONNACK 报文过短"));
        }
        let code = body[1];
        if code != 0 {
            return Err(anyhow::anyhow!("MQTT 连接被拒绝: code={}", code));
        }
        Ok(())
    }

    /// 订阅主题（QoS0）
    pub async fn subscribe(&mut self, topic: &str) -> anyhow::Result<()> {
        let mut body = Vec::new();
        body.extend_from_slice(&[0x00, 0x01]); // packet id = 1
        body.extend_from_slice(&encode_utf8_str(topic));
        body.push(0x00); // QoS0

        let mut packet = vec![0x82];
        packet.extend_from_slice(&encode_remaining_len(body.len()));
        packet.extend_from_slice(&body);
        self.stream.write_all(&packet).await?;
        self.stream.flush().await?;

        // 等待 SUBACK（忽略其它报文）
        loop {
            let (fixed, _) = read_packet(&mut self.stream).await?;
            if fixed >> 4 == 0x09 {
                return Ok(());
            }
            if fixed >> 4 == 0x0d {
                return Err(anyhow::anyhow!("MQTT 服务端关闭连接"));
            }
        }
    }

    /// 发布消息（QoS0，可选 retained）
    pub async fn publish(&mut self, topic: &str, payload: &[u8], retain: bool) -> anyhow::Result<()> {
        let mut body = Vec::new();
        body.extend_from_slice(&encode_utf8_str(topic));
        body.extend_from_slice(payload);

        let mut packet = vec![0x30 | if retain { 0x01 } else { 0x00 }];
        packet.extend_from_slice(&encode_remaining_len(body.len()));
        packet.extend_from_slice(&body);
        self.stream.write_all(&packet).await?;
        self.stream.flush().await?;
        Ok(())
    }

    /// 发送心跳
    pub async fn ping(&mut self) -> anyhow::Result<()> {
        self.stream.write_all(&[0xC0, 0x00]).await?;
        self.stream.flush().await?;
        Ok(())
    }

    /// 读取一条 PUBLISH 消息（忽略其它控制报文）。
    /// 超时返回 Ok(None)，调用方应发送心跳后继续。
    pub async fn read_publish(&mut self, timeout: Duration) -> anyhow::Result<Option<(String, Vec<u8>)>> {
        let fut = read_packet(&mut self.stream);
        let result = tokio::time::timeout(timeout, fut).await;
        match result {
            Ok(Ok((fixed, body))) => {
                let kind = fixed >> 4;
                match kind {
                    0x03 => {
                        let (topic, payload) = parse_publish(&body)?;
                        Ok(Some((topic, payload)))
                    }
                    // CONNACK / SUBACK / PINGRESP / 其它：忽略
                    _ => Ok(None),
                }
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Ok(None),
        }
    }
}

// ======================== 公共信令协调 ========================

/// 房间 topic
pub fn room_topic(room: &str) -> String {
    format!("ztylink/{}", room)
}

/// 从 PUBLISH payload 解析 SignalPeer 消息
fn parse_peer_payload(payload: &[u8]) -> anyhow::Result<(String, SignalPeer)> {
    #[derive(Deserialize)]
    struct Wire {
        #[serde(rename = "type")]
        ty: String,
        id: String,
        name: String,
        #[serde(rename = "pub")]
        pub_addr: String,
        #[serde(rename = "lan")]
        lan_addr: String,
        nat: String,
    }
    let w: Wire = serde_json::from_slice(payload)?;
    Ok((
        w.ty,
        SignalPeer::new(w.id, w.name, w.pub_addr, w.lan_addr, w.nat),
    ))
}

fn encode_peer_payload(ty: &str, peer: &SignalPeer) -> Vec<u8> {
    #[derive(Serialize)]
    struct Wire<'a> {
        #[serde(rename = "type")]
        ty: &'a str,
        id: &'a str,
        name: &'a str,
        #[serde(rename = "pub")]
        pub_addr: &'a str,
        #[serde(rename = "lan")]
        lan_addr: &'a str,
        nat: &'a str,
    }
    let w = Wire {
        ty,
        id: &peer.id,
        name: &peer.name,
        pub_addr: &peer.pub_addr,
        lan_addr: &peer.lan_addr,
        nat: &peer.nat,
    };
    serde_json::to_vec(&w).unwrap_or_default()
}

/// 房主：发布 host（retained），等待玩家 guest 消息（超时上限），返回玩家信息。
/// 收到 guest 后重发 host（触发玩家打洞）。
pub async fn wait_guest_via_mqtt(
    room: &str,
    me: &SignalPeer,
    timeout: Duration,
) -> anyhow::Result<SignalPeer> {
    let client_id = format!("zty-{}-{}", me.id, "h");
    let topic = room_topic(room);
    let payload = encode_peer_payload("host", me);

    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let mut client = MqttClient::connect_public(&client_id).await?;
        client.subscribe(&topic).await?;
        // 发布 host（retained：新订阅者立即能收到）
        client.publish(&topic, &payload, true).await?;

        tracing::info!("MQTT 公共信令已连接，等待玩家加入房间 {}", room);
        loop {
            if tokio::time::Instant::now() >= deadline {
                return Err(anyhow::anyhow!("等待玩家加入超时（{} 秒）", timeout.as_secs()));
            }
            match client.read_publish(Duration::from_secs(15)).await {
                Ok(Some((_, msg))) => {
                    match parse_peer_payload(&msg) {
                        Ok((ty, guest)) if ty == "guest" && guest.id != me.id => {
                            tracing::info!("MQTT 收到玩家加入：{} @ {}", guest.name, guest.pub_addr);
                            // 重发 host（触发玩家打洞）
                            let _ = client.publish(&topic, &payload, true).await;
                            return Ok(guest);
                        }
                        _ => { /* 忽略自己或未知消息 */ }
                    }
                }
                Ok(None) => {
                    // 15s 无消息：心跳
                    let _ = client.ping().await;
                }
                Err(_) => {
                    tracing::warn!("MQTT 连接中断，重连中…");
                    break; // 重连
                }
            }
        }
    }
}

/// 玩家：订阅房间，等待房主 host 消息；收到后发布自己的 guest 消息，
/// 再等待房主重发的 host（表示房主已知玩家地址，可以开始打洞），返回房主信息。
pub async fn wait_host_via_mqtt(
    room: &str,
    me: &SignalPeer,
    timeout: Duration,
) -> anyhow::Result<SignalPeer> {
    let client_id = format!("zty-{}-{}", me.id, "g");
    let topic = room_topic(room);
    let guest_payload = encode_peer_payload("guest", me);

    let deadline = tokio::time::Instant::now() + timeout;
    let mut seen_host = false;

    loop {
        let mut client = MqttClient::connect_public(&client_id).await?;
        client.subscribe(&topic).await?;
        // 订阅后立即发布 guest（房主可能还未发布 host，先让房主知道我们）
        client.publish(&topic, &guest_payload, false).await?;

        tracing::info!("MQTT 公共信令已连接，等待房主信息（房间 {}）", room);
        loop {
            if tokio::time::Instant::now() >= deadline {
                return Err(anyhow::anyhow!("等待房主超时（{} 秒），请确认房间号与房主状态", timeout.as_secs()));
            }
            match client.read_publish(Duration::from_secs(15)).await {
                Ok(Some((_, msg))) => {
                    match parse_peer_payload(&msg) {
                        Ok((ty, host)) if ty == "host" && host.id != me.id => {
                            if seen_host {
                                tracing::info!("MQTT 收到房主确认：{} @ {}", host.name, host.pub_addr);
                                return Ok(host);
                            }
                            // 第一次收到 host：再发一次 guest 确保房主收到，然后等房主确认
                            seen_host = true;
                            let _ = client.publish(&topic, &guest_payload, false).await;
                            tracing::info!("MQTT 收到房主：{} @ {}", host.name, host.pub_addr);
                        }
                        _ => { /* 忽略自己或未知消息 */ }
                    }
                }
                Ok(None) => {
                    let _ = client.ping().await;
                }
                Err(_) => {
                    tracing::warn!("MQTT 连接中断，重连中…");
                    break;
                }
            }
        }
    }
}
