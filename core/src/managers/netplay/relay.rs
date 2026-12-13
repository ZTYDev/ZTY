//! 本地中继服务器模块
//! 房主有公网 IP 时作为备选连接方式
//! 绑定 [::] 双栈
//! 支持多 Guest 并发中继
//! 中继流量加密+压缩

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::{CryptoCtx, GuestId, TransportStats};

// ======================== 中继会话 ========================

/// 中继会话记录
#[derive(Debug)]
struct RelaySession {
    guest_id: GuestId,
    crypto: CryptoCtx,
    created_at: std::time::Instant,
}

/// 中继服务器状态
struct RelayState {
    sessions: HashMap<GuestId, RelaySession>,
}

impl RelayState {
    fn new() -> Self {
        Self {
            sessions: HashMap::new(),
        }
    }
}

// ======================== 中继服务器 ========================

/// 启动中继服务器（房主端调用）
/// 绑定 [::] 双栈，为每个连接的加入者创建到本地 Minecraft 服务器的双向加密转发
pub async fn start_relay_server(
    port: u16,
    minecraft_port: u16,
    room_code: String,
    mut shutdown_rx: watch::Receiver<bool>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<u16> {
    let addr = format!("[::]:{}", port);
    let listener = TcpListener::bind(&addr).await?;
    let actual_port = listener.local_addr()?.port();
    tracing::info!("中继服务器启动: 双栈绑定 [::]:{}, 转发到 Minecraft 端口 {}", actual_port, minecraft_port);

    let state = Arc::new(Mutex::new(RelayState::new()));

    loop {
        tokio::select! {
            accept_result = listener.accept() => {
                match accept_result {
                    Ok((guest_stream, guest_addr)) => {
                        tracing::info!("中继: 加入者连接 {}", guest_addr);
                        let mc_port = minecraft_port;
                        let relay_state = state.clone();
                        let code = room_code.clone();
                        let stats_clone = stats.clone();
                        tokio::spawn(async move {
                            if let Err(e) = handle_relay_connection(guest_stream, mc_port, &code, relay_state, stats_clone).await {
                                tracing::error!("中继连接处理错误: {}", e);
                            }
                        });
                    }
                    Err(e) => {
                        tracing::error!("中继接受连接失败: {}", e);
                    }
                }
            }
            _ = shutdown_rx.changed() => {
                tracing::info!("中继服务器收到关闭信号");
                break;
            }
        }
    }

    Ok(actual_port)
}

/// 处理一个中继连接（加密模式）
async fn handle_relay_connection(
    mut guest_stream: TcpStream,
    minecraft_port: u16,
    room_code: &str,
    state: Arc<Mutex<RelayState>>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<()> {
    // NP-01 修复: 交换随机 nonce 前缀, 替代硬编码值
    // Guest 先发送其 nonce (4 字节), Host 读取后发送自己的 nonce
    let local_nonce = CryptoCtx::generate_nonce_prefix();
    let mut guest_nonce = [0u8; 4];
    guest_stream.read_exact(&mut guest_nonce).await?;
    guest_stream.write_all(&local_nonce).await?;
    let device_id = super::get_local_id();
    let crypto = CryptoCtx::from_room_code(room_code, &device_id, local_nonce, guest_nonce);

    let guest_id = generate_guest_id();
    {
        let mut s = state.lock();
        s.sessions.insert(guest_id.clone(), RelaySession {
            guest_id: guest_id.clone(),
            crypto: crypto.clone(),
            created_at: std::time::Instant::now(),
        });
        tracing::info!("中继会话 {} 已注册，当前会话数: {}", guest_id, s.sessions.len());
    }

    // 连接到本地 Minecraft 服务器
    let mc_addr_v4 = format!("127.0.0.1:{}", minecraft_port);
    let mc_addr_v6 = format!("[::1]:{}", minecraft_port);

    let mc_stream = match TcpStream::connect(&mc_addr_v4).await {
        Ok(s) => {
            tracing::info!("中继: 已连接到本地 Minecraft (IPv4): {}", mc_addr_v4);
            s
        }
        Err(_) => {
            match TcpStream::connect(&mc_addr_v6).await {
                Ok(s) => {
                    tracing::info!("中继: 已连接到本地 Minecraft (IPv6): {}", mc_addr_v6);
                    s
                }
                Err(e) => {
                    tracing::error!("中继: 连接 Minecraft 失败: {}", e);
                    let mut s = state.lock();
                    s.sessions.remove(&guest_id);
                    return Err(anyhow::anyhow!("连接 Minecraft 失败: {}", e));
                }
            }
        }
    };

    let result = super::tunnel::relay_tcp_encrypted(guest_stream, mc_stream, crypto, Some(stats)).await;
    // 房主中继端不复用连接 (每个 Guest 独立), 忽略返回的流
    if let Err(e) = result {
        tracing::debug!("中继转发结束 (错误): {}", e);
    }

    {
        let mut s = state.lock();
        s.sessions.remove(&guest_id);
        tracing::info!("中继会话 {} 已结束，当前会话数: {}", guest_id, s.sessions.len());
    }

    Ok(())
}

// ======================== 加密 TCP 双向转发 ========================
// 注: relay_tcp_encrypted 已统一到 super::tunnel::relay_tcp_encrypted
// 房主中继端不复用 P2P 流, 每次连接独立处理

// ======================== TCP 双向转发（裸 TCP） ========================

/// TCP 双向数据转发（裸 TCP 透传，无加密）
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

// ======================== 加入者连接中继 ========================

/// 加入者连接到房主的中继服务器，在本地开放隧道端口
///
/// Bug-017 修复: 当 MC 断开后, 通过 channel 回收中继流并存回 relay_conn,
/// 避免每次 MC 重连都需要重新连接中继服务器.
pub async fn connect_to_relay(
    relay_addr: SocketAddr,
    local_listen_port: u16,
    room_code: String,
    mut shutdown_rx: watch::Receiver<bool>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<u16> {
    let mut relay_stream = TcpStream::connect(relay_addr).await?;
    tracing::info!("已连接到中继服务器: {}", relay_addr);

    // NP-01 修复: 交换随机 nonce 前缀, 替代硬编码值
    // Guest 先发送其 nonce (4 字节), 然后读取 Host 的 nonce
    let local_nonce = CryptoCtx::generate_nonce_prefix();
    relay_stream.write_all(&local_nonce).await?;
    let mut host_nonce = [0u8; 4];
    relay_stream.read_exact(&mut host_nonce).await?;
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
    tracing::info!("中继本地隧道端口: {}", actual_port);

    let relay_conn = Arc::new(tokio::sync::Mutex::new(Some((relay_stream, crypto.clone()))));
    // Channel 用于 relay 任务完成后回收中继流 (Bug-017 修复)
    let (relay_return_tx, mut relay_return_rx) = tokio::sync::mpsc::channel::<Option<(TcpStream, CryptoCtx)>>(8);
    let code = room_code.clone();

    loop {
        tokio::select! {
            accept_result = listener.accept() => {
                match accept_result {
                    Ok((local_stream, _addr)) => {
                        tracing::info!("Minecraft 客户端已连接到本地中继隧道端口");

                        let existing = {
                            let mut guard = relay_conn.lock().await;
                            guard.take()
                        };

                        if let Some((mut relay, relay_crypto)) = existing {
                            let return_tx = relay_return_tx.clone();
                            let stats_clone = stats.clone();
                            tokio::spawn(async move {
                                // NP-15 修复: 复用前 drain 接收缓冲区残留数据
                                if !super::tunnel::drain_p2p_buffer(&mut relay).await {
                                    tracing::warn!("NP-15: 中继连接 drain 失败 (对端已关闭), 放弃复用");
                                    let _ = return_tx.send(None).await;
                                    return;
                                }
                                let result = super::tunnel::relay_tcp_encrypted(local_stream, relay, relay_crypto.clone(), Some(stats_clone)).await;
                                let recovered = result.ok().flatten().map(|s| (s, relay_crypto));
                                let _ = return_tx.send(recovered).await;
                            });
                        } else {
                            match TcpStream::connect(relay_addr).await {
                                Ok(mut new_relay) => {
                                    // NP-01 修复: 重连时必须重新交换 nonce, 因为新连接需要新的随机前缀
                                    // 复用旧的 nonce 会导致 AES-GCM Nonce 重用, 密码学安全性被破坏
                                    let new_local_nonce = CryptoCtx::generate_nonce_prefix();
                                    if let Err(e) = new_relay.write_all(&new_local_nonce).await {
                                        tracing::error!("重连后发送 nonce 失败: {}", e);
                                        continue;
                                    }
                                    let mut new_host_nonce = [0u8; 4];
                                    if let Err(e) = new_relay.read_exact(&mut new_host_nonce).await {
                                        tracing::error!("重连后读取 Host nonce 失败: {}", e);
                                        continue;
                                    }
                                    let new_device_id = super::get_local_id();
                                    let new_crypto = CryptoCtx::from_room_code(&code, &new_device_id, new_local_nonce, new_host_nonce);
                                    let return_tx = relay_return_tx.clone();
                                    let stats_clone = stats.clone();
                                    tokio::spawn(async move {
                                        let crypto_clone = new_crypto.clone();
                                        let result = super::tunnel::relay_tcp_encrypted(local_stream, new_relay, new_crypto, Some(stats_clone)).await;
                                        let recovered = result.ok().flatten().map(|s| (s, crypto_clone));
                                        let _ = return_tx.send(recovered).await;
                                    });
                                }
                                Err(e) => {
                                    tracing::error!("重新连接中继服务器失败: {}", e);
                                }
                            }
                        }
                    }
                    Err(e) => {
                        tracing::error!("本地中继隧道接受连接失败: {}", e);
                    }
                }
            }
            // 回收 relay 任务返回的中继流, 存回连接池供下次复用
            recovered = relay_return_rx.recv() => {
                if let Some(Some((stream, crypto))) = recovered {
                    tracing::info!("中继连接已回收, 存入连接池");
                    let mut guard = relay_conn.lock().await;
                    *guard = Some((stream, crypto));
                }
            }
            _ = shutdown_rx.changed() => {
                tracing::info!("中继隧道收到关闭信号");
                break;
            }
        }
    }

    Ok(actual_port)
}

// ======================== Guest ID 生成 ========================

/// 生成 UUID v4 格式的 Guest ID
fn generate_guest_id() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let mut bytes = [0u8; 16];
    rng.fill(&mut bytes);
    // UUID v4 format
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!("{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5], bytes[6], bytes[7],
        bytes[8], bytes[9], bytes[10], bytes[11],
        bytes[12], bytes[13], bytes[14], bytes[15])
}
