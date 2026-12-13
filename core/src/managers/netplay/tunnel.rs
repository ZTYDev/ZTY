//! TCP 隧道建立和数据转发模块
//! 打洞成功后，建立加密 TCP 数据通道
//! 房间码派生 AES-256-GCM 密钥加密隧道流量，加 HMAC 消息认证
//! 支持 zstd 压缩
//! 多 Guest 支持
//! IPv6 双栈监听

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::{CryptoCtx, GuestId, encode_encrypted_frame, decode_encrypted_frame, TransportStats};
use super::protocol::compress_and_encrypt;

use base64::Engine;

// ======================== 隧道握手协议 ========================

/// 隧道握手消息
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TunnelHandshake {
    /// 握手 - 交换信息和加密参数
    Hello {
        room_code: String,
        peer_name: String,
        minecraft_port: u16,
        /// 本端 nonce 前缀（4 字节，base64 编码）
        nonce_prefix_b64: String,
    },
    /// 握手确认
    HelloAck {
        success: bool,
        message: String,
        /// 对端 nonce 前缀（4 字节，base64 编码）
        nonce_prefix_b64: String,
    },
}

/// 握手超时
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Bug-034 修复: 读取完整的 JSON 握手消息。
/// TCP 是流协议，单次 read() 可能只返回部分 JSON 数据（TCP 分段），
/// 直接对不完整的数据调用 serde_json::from_slice 会失败。
/// 此函数循环读取并累积字节，直到 JSON 反序列化成功；
/// 利用 serde_json::Error::is_eof() 区分"数据不完整"（继续读）与"真正的解析错误"（立即失败），
/// 并设置最大缓冲区大小防止恶意端无限发送导致内存耗尽。
async fn read_json_handshake(
    stream: &mut TcpStream,
) -> anyhow::Result<TunnelHandshake> {
    const MAX_HANDSHAKE_SIZE: usize = 64 * 1024;
    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    let mut read_buf = vec![0u8; 4096];
    loop {
        let n = tokio::time::timeout(HANDSHAKE_TIMEOUT, stream.read(&mut read_buf))
            .await
            .map_err(|_| anyhow::anyhow!("握手读取超时"))??;
        if n == 0 {
            return Err(anyhow::anyhow!("握手阶段对端已关闭连接"));
        }
        buf.extend_from_slice(&read_buf[..n]);
        if buf.len() > MAX_HANDSHAKE_SIZE {
            return Err(anyhow::anyhow!(
                "握手消息超过最大长度限制 {} 字节",
                MAX_HANDSHAKE_SIZE
            ));
        }
        match serde_json::from_slice::<TunnelHandshake>(&buf) {
            Ok(hs) => return Ok(hs),
            // is_eof() 为 true 表示输入意外结束（数据不完整），需要继续读取
            Err(e) if e.is_eof() => continue,
            Err(e) => return Err(anyhow::anyhow!("握手 JSON 解析失败: {}", e)),
        }
    }
}

// ======================== 房主端隧道（多 Guest） ========================

/// 房主端 Guest 连接记录
struct GuestConnection {
    guest_id: GuestId,
    crypto: CryptoCtx,
}

/// 房主端隧道状态
struct HostTunnelState {
    guests: HashMap<GuestId, GuestConnection>,
}

/// 房主端隧道：监听 P2P 端口（双栈 [::]），将数据加密转发到本地 Minecraft 端口
pub async fn run_host_tunnel(
    listen_addr: SocketAddr,
    minecraft_port: u16,
    room_code: String,
    mut shutdown_rx: watch::Receiver<bool>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<()> {
    let bind_addr = if listen_addr.ip().is_unspecified() && listen_addr.is_ipv4() {
        format!("[::]:{}", listen_addr.port())
    } else {
        listen_addr.to_string()
    };

    let listener = TcpListener::bind(&bind_addr).await?;
    tracing::info!("房主隧道监听: {}, 转发到 Minecraft 端口 {}", bind_addr, minecraft_port);

    let state = Arc::new(Mutex::new(HostTunnelState {
        guests: HashMap::new(),
    }));

    loop {
        tokio::select! {
            accept_result = listener.accept() => {
                match accept_result {
                    Ok((p2p_stream, peer_addr)) => {
                        tracing::info!("收到 P2P 连接: {}", peer_addr);
                        let mc_port = minecraft_port;
                        let code = room_code.clone();
                        let tunnel_state = state.clone();
                        let stats_clone = stats.clone();
                        tokio::spawn(async move {
                            if let Err(e) = handle_host_connection(p2p_stream, mc_port, &code, tunnel_state, stats_clone).await {
                                tracing::error!("房主隧道连接处理错误: {}", e);
                            }
                        });
                    }
                    Err(e) => {
                        tracing::error!("接受连接失败: {}", e);
                    }
                }
            }
            _ = shutdown_rx.changed() => {
                tracing::info!("房主隧道收到关闭信号");
                break;
            }
        }
    }
    Ok(())
}

/// 供房主反向打洞使用：把已建立的 P2P 连接直接接入房主隧道处理逻辑
/// （等价于 run_host_tunnel accept 到一条连接后的处理）
pub async fn handle_host_p2p_stream(
    stream: TcpStream,
    minecraft_port: u16,
    room_code: &str,
    stats: Arc<TransportStats>,
) -> anyhow::Result<()> {
    let state = Arc::new(Mutex::new(HostTunnelState {
        guests: HashMap::new(),
    }));
    handle_host_connection(stream, minecraft_port, room_code, state, stats).await
}

/// 处理房主端的一个 P2P 连接（加密模式）
async fn handle_host_connection(
    p2p_stream: TcpStream,
    minecraft_port: u16,
    room_code: &str,
    tunnel_state: Arc<Mutex<HostTunnelState>>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<()> {
    let mut stream = p2p_stream;

    // Bug-034 修复: 读取完整 JSON 握手消息（循环读取直到反序列化成功，处理 TCP 分段）
    let handshake: TunnelHandshake = read_json_handshake(&mut stream).await?;
    let (guest_nonce, guest_id, local_nonce) = match handshake {
        TunnelHandshake::Hello {
            room_code: rc,
            peer_name,
            minecraft_port: _,
            nonce_prefix_b64,
        } => {
            if rc != room_code {
                let reject = TunnelHandshake::HelloAck {
                    success: false,
                    message: "房间码不匹配".into(),
                    nonce_prefix_b64: String::new(),
                };
                let data = serde_json::to_vec(&reject)?;
                stream.write_all(&data).await?;
                return Err(anyhow::anyhow!("房间码不匹配"));
            }

            let guest_np = base64::engine::general_purpose::STANDARD.decode(&nonce_prefix_b64)
                .map_err(|e| anyhow::anyhow!("nonce 前缀解码失败: {}", e))?;
            let guest_nonce: [u8; 4] = guest_np.try_into()
                .map_err(|_| anyhow::anyhow!("nonce 前缀长度错误"))?;

            tracing::info!("对端 {} 握手成功", peer_name);

            let local_nonce = CryptoCtx::generate_nonce_prefix();
            let local_np_b64 = base64::engine::general_purpose::STANDARD.encode(local_nonce);

            let ack = TunnelHandshake::HelloAck {
                success: true,
                message: "OK".into(),
                nonce_prefix_b64: local_np_b64,
            };
            let data = serde_json::to_vec(&ack)?;
            stream.write_all(&data).await?;

            (guest_nonce, peer_name, local_nonce)
        }
        _ => {
            return Err(anyhow::anyhow!("期望握手帧"));
        }
    };

    let device_id = super::get_local_id();
    let crypto = CryptoCtx::from_room_code(room_code, &device_id, local_nonce, guest_nonce);

    let guest_conn = GuestConnection {
        guest_id: guest_id.clone(),
        crypto: crypto.clone(),
    };
    {
        let mut state = tunnel_state.lock();
        state.guests.insert(guest_id.clone(), guest_conn);
        tracing::info!("Guest {} 已注册，当前 Guest 数: {}", guest_id, state.guests.len());
    }

    // 连接到本地 Minecraft 服务器
    let mc_addr_v4 = format!("127.0.0.1:{}", minecraft_port);
    let mc_addr_v6 = format!("[::1]:{}", minecraft_port);

    let mc_stream = match TcpStream::connect(&mc_addr_v4).await {
        Ok(s) => {
            tracing::info!("已连接到本地 Minecraft (IPv4): {}", mc_addr_v4);
            s
        }
        Err(_) => {
            match TcpStream::connect(&mc_addr_v6).await {
                Ok(s) => {
                    tracing::info!("已连接到本地 Minecraft (IPv6): {}", mc_addr_v6);
                    s
                }
                Err(e) => {
                    tracing::error!("连接本地 Minecraft 失败: {}", e);
                    let mut state = tunnel_state.lock();
                    state.guests.remove(&guest_id);
                    return Err(anyhow::anyhow!("连接 Minecraft 失败: {}", e));
                }
            }
        }
    };

    let result = relay_tcp_encrypted(stream, mc_stream, crypto, Some(stats.clone())).await;
    // 房主端不复用 P2P 连接 (每个 Guest 独立), 忽略返回的流
    if let Err(e) = result {
        tracing::debug!("房主隧道转发结束 (错误): {}", e);
    }

    {
        let mut state = tunnel_state.lock();
        state.guests.remove(&guest_id);
        tracing::info!("Guest {} 已断开，当前 Guest 数: {}", guest_id, state.guests.len());
    }

    Ok(())
}

// ======================== 加入者端隧道 ========================

/// 加入者端隧道：连接房主的 P2P 端口，在本地开放端口供 Minecraft 客户端连接
///
/// Bug-017 修复: 当 MC 断开后, 通过 channel 回收 P2P 流并存回 p2p_conn,
/// 避免每次 MC 重连都需要重新打洞.
pub async fn run_guest_tunnel(
    host_addr: SocketAddr,
    local_listen_port: u16,
    room_code: String,
    peer_name: String,
    minecraft_port: u16,
    mut shutdown_rx: watch::Receiver<bool>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<u16> {
    let mut p2p_stream = TcpStream::connect(host_addr).await?;
    tracing::info!("已连接到房主 P2P 端口: {}", host_addr);

    let local_nonce = CryptoCtx::generate_nonce_prefix();
    let local_np_b64 = base64::engine::general_purpose::STANDARD.encode(local_nonce);

    let handshake = TunnelHandshake::Hello {
        room_code: room_code.clone(),
        peer_name,
        minecraft_port,
        nonce_prefix_b64: local_np_b64,
    };
    let data = serde_json::to_vec(&handshake)?;
    p2p_stream.write_all(&data).await?;

    // Bug-034 修复: 读取完整 JSON 握手确认消息（循环读取直到反序列化成功，处理 TCP 分段）
    let ack: TunnelHandshake = read_json_handshake(&mut p2p_stream).await?;
    let host_nonce = match ack {
        TunnelHandshake::HelloAck { success: true, nonce_prefix_b64, .. } => {
            tracing::info!("房主确认握手成功");
            let host_np_bytes = base64::engine::general_purpose::STANDARD.decode(&nonce_prefix_b64)
                .map_err(|e| anyhow::anyhow!("房主 nonce 前缀解码失败: {}", e))?;
            let host_np: [u8; 4] = host_np_bytes.try_into()
                .map_err(|_| anyhow::anyhow!("房主 nonce 前缀长度错误"))?;
            host_np
        }
        TunnelHandshake::HelloAck { success: false, message, .. } => {
            return Err(anyhow::anyhow!("握手被拒绝: {}", message));
        }
        _ => {
            return Err(anyhow::anyhow!("期望握手确认帧"));
        }
    };

    let device_id = super::get_local_id();
    let crypto = CryptoCtx::from_room_code(&room_code, &device_id, local_nonce, host_nonce);

    // 在本地开放端口
    let local_addr = format!("[::1]:{}", local_listen_port);
    let listener = match TcpListener::bind(&local_addr).await {
        Ok(l) => l,
        Err(_) => {
            let fallback = format!("127.0.0.1:{}", local_listen_port);
            TcpListener::bind(&fallback).await?
        }
    };
    let actual_port = listener.local_addr()?.port();
    tracing::info!("本地隧道端口: {}", actual_port);

    let p2p_conn = Arc::new(tokio::sync::Mutex::new(Some((p2p_stream, crypto.clone()))));
    // Channel 用于 relay 任务完成后回收 P2P 流
    let (p2p_return_tx, mut p2p_return_rx) = tokio::sync::mpsc::channel::<Option<(TcpStream, CryptoCtx)>>(8);
    let host = host_addr;
    let code = room_code.clone();
    let mc_port = minecraft_port;

    loop {
        tokio::select! {
            accept_result = listener.accept() => {
                match accept_result {
                    Ok((local_stream, _addr)) => {
                        tracing::info!("Minecraft 客户端已连接到本地隧道端口");

                        let existing = {
                            let mut guard = p2p_conn.lock().await;
                            guard.take()
                        };

                        if let Some((mut existing_p2p, existing_crypto)) = existing {
                            tracing::info!("复用已有加密 P2P 连接");
                            let return_tx = p2p_return_tx.clone();
                            let stats_clone = stats.clone();
                            tokio::spawn(async move {
                                // NP-15 修复: 复用前 drain 接收缓冲区残留数据
                                if !drain_p2p_buffer(&mut existing_p2p).await {
                                    tracing::warn!("NP-15: P2P 连接 drain 失败 (对端已关闭), 放弃复用");
                                    let _ = return_tx.send(None).await;
                                    return;
                                }
                                let result = relay_tcp_encrypted(local_stream, existing_p2p, existing_crypto.clone(), Some(stats_clone)).await;
                                let recovered = result.ok().flatten().map(|s| (s, existing_crypto));
                                let _ = return_tx.send(recovered).await;
                            });
                        } else {
                            match TcpStream::connect(host).await {
                                Ok(new_p2p_stream) => {
                                    match do_handshake(new_p2p_stream, &code, mc_port).await {
                                        Ok((confirmed_p2p, new_crypto)) => {
                                            let return_tx = p2p_return_tx.clone();
                                            let stats_clone = stats.clone();
                                            tokio::spawn(async move {
                                                let crypto_clone = new_crypto.clone();
                                                let result = relay_tcp_encrypted(local_stream, confirmed_p2p, new_crypto, Some(stats_clone)).await;
                                                let recovered = result.ok().flatten().map(|s| (s, crypto_clone));
                                                let _ = return_tx.send(recovered).await;
                                            });
                                        }
                                        Err(e) => {
                                            tracing::warn!("新 P2P 连接握手失败: {}", e);
                                        }
                                    }
                                }
                                Err(e) => {
                                    tracing::error!("连接房主 P2P 端口失败: {}", e);
                                }
                            }
                        }
                    }
                    Err(e) => {
                        tracing::error!("本地隧道接受连接失败: {}", e);
                    }
                }
            }
            // 回收 relay 任务返回的 P2P 流, 存回连接池供下次复用
            recovered = p2p_return_rx.recv() => {
                if let Some(Some((stream, crypto))) = recovered {
                    tracing::info!("P2P 连接已回收, 存入连接池");
                    let mut guard = p2p_conn.lock().await;
                    *guard = Some((stream, crypto));
                }
            }
            _ = shutdown_rx.changed() => {
                tracing::info!("加入者隧道收到关闭信号");
                break;
            }
        }
    }

    Ok(actual_port)
}

/// 使用已打洞成功的连接建立隧道（Guest 端）
pub async fn run_guest_tunnel_with_stream(
    p2p_stream: TcpStream,
    local_listen_port: u16,
    room_code: String,
    peer_name: String,
    minecraft_port: u16,
    mut shutdown_rx: watch::Receiver<bool>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<u16> {
    let mut stream = p2p_stream;

    let local_nonce = CryptoCtx::generate_nonce_prefix();
    let local_np_b64 = base64::engine::general_purpose::STANDARD.encode(local_nonce);

    let handshake = TunnelHandshake::Hello {
        room_code: room_code.clone(),
        peer_name,
        minecraft_port,
        nonce_prefix_b64: local_np_b64,
    };
    let data = serde_json::to_vec(&handshake)?;
    stream.write_all(&data).await?;

    // Bug-034 修复: 读取完整 JSON 握手确认消息（循环读取直到反序列化成功，处理 TCP 分段）
    let ack: TunnelHandshake = read_json_handshake(&mut stream).await?;
    let host_nonce = match ack {
        TunnelHandshake::HelloAck { success: true, nonce_prefix_b64, .. } => {
            tracing::info!("房主确认握手成功");
            let host_np_bytes = base64::engine::general_purpose::STANDARD.decode(&nonce_prefix_b64)
                .map_err(|e| anyhow::anyhow!("房主 nonce 前缀解码失败: {}", e))?;
            let host_np: [u8; 4] = host_np_bytes.try_into()
                .map_err(|_| anyhow::anyhow!("房主 nonce 前缀长度错误"))?;
            host_np
        }
        TunnelHandshake::HelloAck { success: false, message, .. } => {
            return Err(anyhow::anyhow!("握手被拒绝: {}", message));
        }
        _ => {
            return Err(anyhow::anyhow!("期望握手确认帧"));
        }
    };

    let device_id = super::get_local_id();
    let crypto = CryptoCtx::from_room_code(&room_code, &device_id, local_nonce, host_nonce);

    let local_addr = format!("[::1]:{}", local_listen_port);
    let listener = match TcpListener::bind(&local_addr).await {
        Ok(l) => l,
        Err(_) => {
            let fallback = format!("127.0.0.1:{}", local_listen_port);
            TcpListener::bind(&fallback).await?
        }
    };
    let actual_port = listener.local_addr()?.port();

    let p2p_conn = Arc::new(tokio::sync::Mutex::new(Some((stream, crypto.clone()))));
    // Channel 用于 relay 任务完成后回收 P2P 流 (Bug-017 修复)
    let (p2p_return_tx, mut p2p_return_rx) = tokio::sync::mpsc::channel::<Option<(TcpStream, CryptoCtx)>>(8);

    loop {
        tokio::select! {
            accept_result = listener.accept() => {
                match accept_result {
                    Ok((local_stream, _addr)) => {
                        tracing::info!("Minecraft 客户端已连接到本地隧道端口");

                        let existing = {
                            let mut guard = p2p_conn.lock().await;
                            guard.take()
                        };

                        if let Some((mut existing_p2p, existing_crypto)) = existing {
                            let return_tx = p2p_return_tx.clone();
                            let stats_clone = stats.clone();
                            tokio::spawn(async move {
                                // NP-15 修复: 复用前 drain 接收缓冲区残留数据
                                if !drain_p2p_buffer(&mut existing_p2p).await {
                                    tracing::warn!("NP-15: P2P 连接 drain 失败 (对端已关闭), 放弃复用");
                                    let _ = return_tx.send(None).await;
                                    return;
                                }
                                let result = relay_tcp_encrypted(local_stream, existing_p2p, existing_crypto.clone(), Some(stats_clone)).await;
                                let recovered = result.ok().flatten().map(|s| (s, existing_crypto));
                                let _ = return_tx.send(recovered).await;
                            });
                        } else {
                            tracing::warn!("P2P 连接已被使用，新 Minecraft 连接需要重新打洞");
                        }
                    }
                    Err(e) => {
                        tracing::error!("本地隧道接受连接失败: {}", e);
                    }
                }
            }
            // 回收 relay 任务返回的 P2P 流, 存回连接池供下次复用
            recovered = p2p_return_rx.recv() => {
                if let Some(Some((stream, crypto))) = recovered {
                    tracing::info!("P2P 连接已回收, 存入连接池");
                    let mut guard = p2p_conn.lock().await;
                    *guard = Some((stream, crypto));
                }
            }
            _ = shutdown_rx.changed() => {
                tracing::info!("加入者隧道收到关闭信号");
                break;
            }
        }
    }

    Ok(actual_port)
}

/// 执行 P2P 握手
async fn do_handshake(
    mut stream: TcpStream,
    room_code: &str,
    minecraft_port: u16,
) -> anyhow::Result<(TcpStream, CryptoCtx)> {
    let local_nonce = CryptoCtx::generate_nonce_prefix();
    let local_np_b64 = base64::engine::general_purpose::STANDARD.encode(local_nonce);

    let hs = TunnelHandshake::Hello {
        room_code: room_code.to_string(),
        peer_name: String::new(),
        minecraft_port,
        nonce_prefix_b64: local_np_b64,
    };
    let data = serde_json::to_vec(&hs)?;
    stream.write_all(&data).await?;

    // Bug-034 修复: 读取完整 JSON 握手确认消息（循环读取直到反序列化成功，处理 TCP 分段）
    let ack: TunnelHandshake = read_json_handshake(&mut stream).await?;
    match ack {
        TunnelHandshake::HelloAck { success: true, nonce_prefix_b64, .. } => {
            let host_np_bytes = base64::engine::general_purpose::STANDARD.decode(&nonce_prefix_b64)?;
            let host_np: [u8; 4] = host_np_bytes.try_into()
                .map_err(|_| anyhow::anyhow!("nonce 前缀长度错误"))?;
            let device_id = super::get_local_id();
            let crypto = CryptoCtx::from_room_code(room_code, &device_id, local_nonce, host_np);
            Ok((stream, crypto))
        }
        TunnelHandshake::HelloAck { success: false, message, .. } => {
            Err(anyhow::anyhow!("握手被拒: {}", message))
        }
        _ => Err(anyhow::anyhow!("期望握手确认帧")),
    }
}

// ======================== TCP 双向转发 ========================

/// TCP 双向数据转发（裸 TCP 透传模式）
pub async fn relay_tcp(stream_a: TcpStream, stream_b: TcpStream) -> anyhow::Result<()> {
    let (mut ra, mut wa) = tokio::io::split(stream_a);
    let (mut rb, mut wb) = tokio::io::split(stream_b);

    let a_to_b = tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        loop {
            match ra.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if wb.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    let b_to_a = tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        loop {
            match rb.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if wa.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    let _ = tokio::join!(a_to_b, b_to_a);
    Ok(())
}

// ======================== 加密 TCP 双向转发 ========================

/// NP-15 修复: 排空 P2P 流接收缓冲区中的残留数据
///
/// 当 P2P 连接被复用时, 上一次会话可能在接收缓冲区中留下了未处理的数据
/// (例如对端在 MC 断开后又发送了加密帧). 这些残留数据若不清除, 会在新一轮
/// relay 时被当作新数据解密, 引发 Nonce 计数器不匹配或解密失败.
///
/// 本函数以短超时 (50ms) 循环读取流, 丢弃所有已到达但未被消费的数据,
/// 直到读取超时 (说明缓冲区已空) 或对端关闭连接.
///
/// 返回 true 表示流仍可复用 (缓冲区已清空), false 表示对端已关闭不可复用.
pub async fn drain_p2p_buffer(stream: &mut TcpStream) -> bool {
    let mut buf = [0u8; 4096];
    loop {
        match tokio::time::timeout(
            Duration::from_millis(50),
            stream.read(&mut buf),
        ).await {
            Ok(Ok(0)) => {
                tracing::debug!("NP-15: drain 时对端已关闭, 流不可复用");
                return false;
            }
            Ok(Ok(n)) => {
                tracing::debug!("NP-15: 丢弃 P2P 流 {} 字节残留数据", n);
                // 继续循环, 直到超时或对端关闭
            }
            Ok(Err(_)) => {
                tracing::debug!("NP-15: drain 时读取错误, 流不可复用");
                return false;
            }
            Err(_) => {
                // 超时, 说明缓冲区已空, 流可复用
                tracing::debug!("NP-15: drain 完成, 缓冲区已空");
                return true;
            }
        }
    }
}

/// TCP 双向加密数据转发
/// A 端（P2P 连接）: 加密帧格式
/// B 端（Minecraft 连接）: 裸 TCP
///
/// Bug-017 修复: 当 Minecraft 端断开但 P2P 端仍存活时, 返回 P2P 流以供复用,
/// 避免每次 MC 重连都需要重新打洞.
/// 实现方式: 在 split 前通过 try_clone() 创建 P2P 流的副本 (独立 fd, 同一 socket),
/// split 消耗原流, 副本保留用于恢复. tokio 1.40 已移除 ReadHalf::unite().
pub async fn relay_tcp_encrypted(
    p2p_stream: TcpStream,
    mc_stream: TcpStream,
    crypto: CryptoCtx,
    stats: Option<Arc<TransportStats>>,
) -> anyhow::Result<Option<TcpStream>> {
    // 在 split 前克隆 P2P 流用于潜在恢复 (Bug-017 修复)
    // tokio 1.52 移除了 TcpStream::try_clone(), 改用 into_std()/from_std() 转换:
    // 1. into_std() 将 tokio TcpStream 转为 std TcpStream (消耗原流)
    // 2. std TcpStream 的 try_clone() 复制 fd (同一 socket)
    // 3. from_std() 将两个 std 流都转回 tokio 流
    let (p2p_stream, recovery_stream) = match p2p_stream.into_std() {
        Ok(std_stream) => {
            // std::net::TcpStream::try_clone() 同步复制 fd
            // TcpStream::from_std() 在 tokio 1.52 返回 Result
            let recovery = std_stream.try_clone()
                .ok()
                .and_then(|s| TcpStream::from_std(s).ok());
            let p2p = TcpStream::from_std(std_stream)
                .map_err(|e| anyhow::anyhow!("from_std 转换失败: {}", e))?;
            (p2p, recovery)
        }
        Err(e) => {
            return Err(anyhow::anyhow!("P2P 流转换为 std 失败: {}", e));
        }
    };

    let (mut p2p_read, mut p2p_write) = tokio::io::split(p2p_stream);
    let (mut mc_read, mut mc_write) = tokio::io::split(mc_stream);

    let crypto_write = crypto.clone();
    let crypto_read = crypto.clone();

    let mut mc_buf = vec![0u8; 8192];
    let mut p2p_recv_buf = Vec::with_capacity(65536);
    let mut p2p_read_buf = vec![0u8; 65536];

    let mut p2p_alive = true;

    loop {
        tokio::select! {
            // MC → 加密 → P2P
            mc_result = mc_read.read(&mut mc_buf) => {
                match mc_result {
                    Ok(0) => {
                        // MC 端关闭, P2P 可能仍存活 → 退出循环, 返回 P2P 流
                        tracing::debug!("MC→P2P: MC 端关闭, 尝试保留 P2P 连接");
                        break;
                    }
                    Ok(n) => {
                        match encode_encrypted_frame(&crypto_write, &mc_buf[..n]) {
                            Ok(frame) => {
                                if p2p_write.write_all(&frame).await.is_err() {
                                    p2p_alive = false;
                                    break;
                                }
                                // NP-04 修复: 更新 TransportStats (MC→P2P = 发送方向)
                                if let Some(ref s) = stats {
                                    s.bytes_sent.fetch_add(n as u64, Ordering::Relaxed);
                                    s.packets_sent.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                            Err(e) => {
                                tracing::error!("加密帧编码失败: {}", e);
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            // P2P → 解密 → MC
            p2p_result = p2p_read.read(&mut p2p_read_buf) => {
                match p2p_result {
                    Ok(0) => {
                        // P2P 端关闭, 无法复用
                        p2p_alive = false;
                        break;
                    }
                    Ok(n) => {
                        p2p_recv_buf.extend_from_slice(&p2p_read_buf[..n]);
                        while !p2p_recv_buf.is_empty() {
                            match decode_encrypted_frame(&crypto_read, &p2p_recv_buf) {
                                Ok((plaintext, consumed)) => {
                                    if mc_write.write_all(&plaintext).await.is_err() {
                                        // MC 写入失败, MC 端实际已断开
                                        // P2P 仍可能存活, 退出循环尝试复用
                                        p2p_recv_buf.drain(..consumed);
                                        break;
                                    }
                                    // NP-04 修复: 更新 TransportStats (P2P→MC = 接收方向)
                                    if let Some(ref s) = stats {
                                        s.bytes_received.fetch_add(plaintext.len() as u64, Ordering::Relaxed);
                                        s.packets_received.fetch_add(1, Ordering::Relaxed);
                                    }
                                    p2p_recv_buf.drain(..consumed);
                                }
                                Err(_) => break,
                            }
                        }
                    }
                    Err(_) => {
                        p2p_alive = false;
                        break;
                    }
                }
            }
        }
    }

    // split 产生的 ReadHalf/WriteHalf 在此 drop, 释放对原流的引用
    // recovery_stream 是独立的 fd, 不受 split halves drop 的影响
    if p2p_alive {
        if let Some(stream) = recovery_stream {
            tracing::info!("P2P 连接已保留, 可复用于下次 MC 连接");
            return Ok(Some(stream));
        }
    }
    Ok(None)
}
