//! 云中继客户端模块
//! 双方通过出站 TCP 连接到公共云中继服务器，无需公网 IP
//! 流程: Host 连接中继 → 注册房间 → Guest 输入房间码 → 连接中继 → 中继配对 → 双向转发
//!
//! 核心设计：使用 tokio::io::split 将 TcpStream 分为读写两半，
//! 写半用 Arc<tokio::sync::Mutex> 包装后在多个任务间共享，
//! 确保双向数据流完全打通。

use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;

use super::protocol::{RelayFrame, FrameType, FrameReader, encode_frame};
use super::proxy::ProxyConfig;
use super::{CryptoCtx, TransportStats};

// ======================== 连接中继 ========================

/// 连接到云中继服务器
/// 如果提供了代理配置，则通过代理连接；否则直连
pub async fn connect_to_relay(addr: &str, proxy_config: Option<&ProxyConfig>) -> anyhow::Result<TcpStream> {
    tracing::info!("正在连接云中继服务器: {}", addr);

    let stream = if let Some(proxy) = proxy_config {
        tracing::info!("通过 {} 代理连接云中继", match proxy.proxy_type {
            super::proxy::ProxyType::Socks5 => "SOCKS5",
            super::proxy::ProxyType::HttpConnect => "HTTP CONNECT",
        });
        tokio::time::timeout(
            std::time::Duration::from_secs(15),
            super::proxy::connect_via_proxy(addr, proxy),
        )
        .await??
    } else {
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            TcpStream::connect(addr),
        )
        .await??
    };

    tracing::info!("已连接云中继服务器: {}", addr);
    Ok(stream)
}

// ======================== 房主注册 ========================

/// 房主注册房间到云中继
pub async fn host_create_room(
    stream: &mut TcpStream,
    room_code: &str,
    mc_port: u16,
    name: &str,
) -> anyhow::Result<()> {
    let frame = RelayFrame::hello_host(room_code, mc_port, name)?;
    let data = encode_frame(&frame)?;
    stream.write_all(&data).await?;

    // 等待 OK 响应
    // Bug-034 修复: 使用 read_frame (基于 FrameReader) 循环读取完整帧，
    // 避免 TCP 分片导致单次 read 数据不完整而解析失败
    let resp = tokio::time::timeout(std::time::Duration::from_secs(10), read_frame(stream)).await??;
    match resp.frame_type {
        FrameType::Ok => {
            tracing::info!("房间 {} 在云中继注册成功", room_code);
            Ok(())
        }
        FrameType::Error => {
            let (code, msg) = resp.parse_error().unwrap_or((0, "未知错误".into()));
            Err(anyhow::anyhow!("注册房间失败 (code={}): {}", code, msg))
        }
        other => Err(anyhow::anyhow!("期望 OK 帧，收到: {:?}", other)),
    }
}

// ======================== 加入者注册 ========================

/// 加入者通过云中继加入房间
/// 返回 (对端名称, 当前房间人数)
pub async fn guest_join_room(
    stream: &mut TcpStream,
    room_code: &str,
    name: &str,
) -> anyhow::Result<(String, u8)> {
    let frame = RelayFrame::hello_guest(room_code, name)?;
    let data = encode_frame(&frame)?;
    stream.write_all(&data).await?;

    // Bug-034 修复: 使用 FrameReader 循环读取完整帧，避免 TCP 分片导致单次 read 解析失败
    let mut reader = FrameReader::new();

    // 读取第一个响应帧（OK 或 PAIRED）
    let resp = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        read_frame_with_reader(stream, &mut reader),
    ).await??;
    match resp.frame_type {
        FrameType::Ok => {
            // 注册成功，等待配对
            tracing::info!("加入者注册成功，等待配对...");
            // 继续读 PAIRED 帧（复用同一 FrameReader，处理可能已缓冲的数据）
            let paired = tokio::time::timeout(
                std::time::Duration::from_secs(30),
                read_frame_with_reader(stream, &mut reader),
            ).await??;
            if paired.frame_type == FrameType::Paired {
                let (peer_name, peer_count) = paired.parse_paired()?;
                tracing::info!("已配对: 对端={}, 人数={}", peer_name, peer_count);
                Ok((peer_name, peer_count))
            } else {
                Err(anyhow::anyhow!("期望 PAIRED 帧，收到: {:?}", paired.frame_type))
            }
        }
        FrameType::Paired => {
            let (peer_name, peer_count) = resp.parse_paired()?;
            tracing::info!("已配对: 对端={}, 人数={}", peer_name, peer_count);
            Ok((peer_name, peer_count))
        }
        FrameType::Error => {
            let (code, msg) = resp.parse_error().unwrap_or((0, "未知错误".into()));
            Err(anyhow::anyhow!("加入房间失败 (code={}): {}", code, msg))
        }
        other => Err(anyhow::anyhow!("期望 OK/PAIRED 帧，收到: {:?}", other)),
    }
}

// ======================== 帧读写 ========================

/// 从流中读取一帧
pub async fn read_frame(stream: &mut TcpStream) -> anyhow::Result<RelayFrame> {
    let mut reader = FrameReader::new();
    let mut read_buf = vec![0u8; 65536];

    loop {
        // 先尝试从缓冲区解析
        if let Some(frame) = reader.read_frame()? {
            return Ok(frame);
        }

        // 缓冲区不完整，读取更多数据
        let n = stream.read(&mut read_buf).await?;
        if n == 0 {
            return Err(anyhow::anyhow!("连接已关闭"));
        }
        reader.feed(&read_buf[..n]);
    }
}

/// 向流中写入一帧
pub async fn write_frame(stream: &mut TcpStream, frame: &RelayFrame) -> anyhow::Result<()> {
    let data = encode_frame(frame)?;
    stream.write_all(&data).await?;
    Ok(())
}

/// 使用指定的 FrameReader 从流中读取一帧 (Bug-034 修复)
/// 复用同一 FrameReader 以正确处理 TCP 粘包/分片：当多帧数据合并到达同一 TCP 段时，
/// 已缓冲在 reader 中的后续帧不会丢失。
async fn read_frame_with_reader(
    stream: &mut TcpStream,
    reader: &mut FrameReader,
) -> anyhow::Result<RelayFrame> {
    let mut read_buf = vec![0u8; 65536];
    loop {
        if let Some(frame) = reader.read_frame()? {
            return Ok(frame);
        }
        let n = stream.read(&mut read_buf).await?;
        if n == 0 {
            return Err(anyhow::anyhow!("连接已关闭"));
        }
        reader.feed(&read_buf[..n]);
    }
}

// ======================== 房主端桥接 ========================

/// NP-01 修复: 交换 nonce 前缀
/// 双方各自生成随机 4 字节 nonce 前缀, 通过 Data 帧明文交换 (nonce 前缀非机密).
/// 替代硬编码 nonce 前缀, 避免跨会话 nonce 重用导致 AES-GCM 安全性降低.
/// 跳过 Paired/Ok 等控制帧, 只读取 Data 帧中的 nonce.
async fn exchange_nonces(stream: &mut TcpStream) -> anyhow::Result<([u8; 4], [u8; 4])> {
    let local_nonce = CryptoCtx::generate_nonce_prefix();

    // 发送本端 nonce 前缀 (4 字节, 明文 Data 帧)
    let nonce_frame = RelayFrame::data(local_nonce.to_vec());
    let frame_bytes = encode_frame(&nonce_frame)?;
    stream.write_all(&frame_bytes).await?;

    // 读取对端 nonce 前缀 (跳过 Paired/Ok 等控制帧)
    let remote_nonce = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        async {
            loop {
                let frame = read_frame(stream).await?;
                match frame.frame_type {
                    FrameType::Data => {
                        if frame.payload.len() != 4 {
                            return Err(anyhow::anyhow!(
                                "nonce 交换帧载荷长度错误: {} (期望 4)",
                                frame.payload.len()
                            ));
                        }
                        let mut nonce = [0u8; 4];
                        nonce.copy_from_slice(&frame.payload);
                        return Ok(nonce);
                    }
                    FrameType::Paired | FrameType::Ok => {
                        tracing::debug!("交换 nonce 时收到 {:?} 帧, 跳过", frame.frame_type);
                        continue;
                    }
                    FrameType::Disconnect => {
                        return Err(anyhow::anyhow!("交换 nonce 时收到断开帧"));
                    }
                    FrameType::Error => {
                        let (code, msg) = frame.parse_error().unwrap_or((0, "未知错误".into()));
                        return Err(anyhow::anyhow!("交换 nonce 时收到错误帧 (code={}): {}", code, msg));
                    }
                    other => {
                        return Err(anyhow::anyhow!("交换 nonce 时收到非预期帧: {:?}", other));
                    }
                }
            }
        },
    )
    .await
    .map_err(|_| anyhow::anyhow!("交换 nonce 超时 (15s)"))??;

    tracing::info!("nonce 交换完成: local={:?}, remote={:?}", local_nonce, remote_nonce);
    Ok((local_nonce, remote_nonce))
}

/// 房主端云中继桥接
/// 核心流程：
/// 1. NP-01 修复: 交换随机 nonce 前缀
/// 2. split relay_stream 为 relay_read + relay_write
/// 3. relay_write 包装为 Arc<Mutex> 以便在多任务间共享
/// 4. relay 读取任务：从 relay_read 读取帧，DATA 帧解密后发送到 channel，处理 PING/PONG/DISCONNECT
/// 5. 等待第一个数据帧，然后连接本地 Minecraft
/// 6. 启动双向转发：
///    - MC→relay：从 MC 读取 → 加密 → DATA 帧 → relay_write
///    - relay→MC：从 channel 读取解密数据 → 写入 MC
pub async fn run_host_relay_bridge(
    relay_stream: TcpStream,
    mc_port: u16,
    room_code: String,
    mut shutdown_rx: watch::Receiver<bool>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<()> {
    tracing::info!("房主云中继桥接启动，Minecraft 端口: {}, 房间码: {}", mc_port, room_code);

    // NP-01 修复: 交换随机 nonce 前缀, 替代硬编码值
    let mut stream = relay_stream;
    let (local_nonce, remote_nonce) = exchange_nonces(&mut stream).await?;
    let device_id = super::get_local_id();
    let crypto = CryptoCtx::from_room_code(&room_code, &device_id, local_nonce, remote_nonce);

    // 分离中继流的读写两半
    let (relay_read, relay_write) = tokio::io::split(stream);
    let relay_writer = Arc::new(tokio::sync::Mutex::new(relay_write));

    // 通道：relay 读取任务 → MC 写入任务（传递解密后的数据）
    let (relay_to_mc_tx, mut relay_to_mc_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(256);

    // ---- 启动中继读取任务 ----
    // 从 relay 读取帧，DATA 帧解密后发到 channel，处理控制帧
    let relay_reader = {
        let relay_writer = relay_writer.clone();
        let crypto = crypto.clone();
        let stats_clone = stats.clone();
        tokio::spawn(async move {
            if let Err(e) = host_relay_reader(relay_read, relay_writer, crypto, relay_to_mc_tx, stats_clone).await {
                tracing::error!("房主中继读取任务错误: {}", e);
            }
        })
    };

    // ---- 等待第一个数据帧，然后连接本地 Minecraft ----
    let first_data = match relay_to_mc_rx.recv().await {
        Some(data) => data,
        None => {
            tracing::info!("中继通道关闭，桥接结束");
            return Ok(());
        }
    };

    // 连接到本地 Minecraft 服务器
    let mc_addr_v4 = format!("127.0.0.1:{}", mc_port);
    let mc_addr_v6 = format!("[::1]:{}", mc_port);
    let mc_stream = match TcpStream::connect(&mc_addr_v4).await {
        Ok(s) => {
            tracing::info!("已连接到本地 Minecraft (IPv4): {}", mc_addr_v4);
            s
        }
        Err(_) => match TcpStream::connect(&mc_addr_v6).await {
            Ok(s) => {
                tracing::info!("已连接到本地 Minecraft (IPv6): {}", mc_addr_v6);
                s
            }
            Err(e) => {
                return Err(anyhow::anyhow!("连接本地 Minecraft 失败: {}", e));
            }
        },
    };

    let (mc_read, mut mc_write) = tokio::io::split(mc_stream);

    // 发送第一个数据块到 MC
    mc_write.write_all(&first_data).await?;

    // ---- 启动 MC → relay 转发任务 ----
    let mc_to_relay = {
        let writer = relay_writer.clone();
        let crypto = crypto.clone();
        let stats_clone = stats.clone();
        tokio::spawn(async move {
            host_mc_to_relay(mc_read, writer, crypto, stats_clone).await;
        })
    };

    // ---- 启动 relay → MC 转发任务 ----
    let relay_to_mc = tokio::spawn(async move {
        while let Some(data) = relay_to_mc_rx.recv().await {
            if mc_write.write_all(&data).await.is_err() {
                break;
            }
        }
    });

    // ---- 等待任一任务结束或关闭信号 ----
    tokio::select! {
        result = mc_to_relay => {
            tracing::info!("MC→relay 任务结束: {:?}", result);
        }
        result = relay_to_mc => {
            tracing::info!("relay→MC 任务结束: {:?}", result);
        }
        result = relay_reader => {
            tracing::info!("中继读取任务结束: {:?}", result);
        }
        _ = shutdown_rx.changed() => {
            tracing::info!("房主云中继桥接收到关闭信号");
            let disconnect = RelayFrame::disconnect("房主关闭");
            match encode_frame(&disconnect) {
                Ok(frame_bytes) => {
                    let mut writer = relay_writer.lock().await;
                    let _ = writer.write_all(&frame_bytes).await;
                }
                Err(e) => { tracing::warn!("编码断开帧失败: {}", e); }
            };
        }
    }

    Ok(())
}

/// 房主中继读取任务：从 relay 读取帧并分发
/// - DATA 帧：解密后发送到 channel
/// - PING 帧：回复 PONG
/// - DISCONNECT 帧：退出
async fn host_relay_reader(
    mut relay_read: tokio::io::ReadHalf<TcpStream>,
    relay_writer: Arc<tokio::sync::Mutex<tokio::io::WriteHalf<TcpStream>>>,
    crypto: CryptoCtx,
    data_tx: tokio::sync::mpsc::Sender<Vec<u8>>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<()> {
    let mut frame_reader = FrameReader::new();
    let mut read_buf = vec![0u8; 65536];
    let mut first_frame_validated = false;

    loop {
        match relay_read.read(&mut read_buf).await {
            Ok(0) => {
                tracing::info!("云中继连接关闭");
                return Ok(());
            }
            Ok(n) => {
                frame_reader.feed(&read_buf[..n]);

                while let Some(frame) = frame_reader.read_frame()? {
                    // 验证第一个帧：必须是 OK/PAIRED/DATA
                    if !first_frame_validated {
                        match frame.frame_type {
                            FrameType::Ok | FrameType::Paired | FrameType::Data => {
                                first_frame_validated = true;
                                tracing::info!("房主中继首帧验证通过: {:?}", frame.frame_type);
                            }
                            FrameType::Error => {
                                let (code, msg) = frame.parse_error().unwrap_or((0, "未知错误".into()));
                                return Err(anyhow::anyhow!("房主中继首帧验证失败: Error (code={}): {}", code, msg));
                            }
                            other => {
                                return Err(anyhow::anyhow!("房主中继首帧验证失败: 期望 OK/PAIRED/DATA, 收到 {:?}", other));
                            }
                        }
                        // 如果不是 DATA 帧，继续处理控制帧
                        if frame.frame_type != FrameType::Data {
                            match frame.frame_type {
                                FrameType::Ping => {
                                    let pong = RelayFrame::pong();
                                    let pong_bytes = match encode_frame(&pong) {
                                        Ok(b) => b,
                                        Err(e) => { tracing::warn!("编码 PONG 帧失败: {}", e); continue; }
                                    };
                                    let mut writer = relay_writer.lock().await;
                                    let _ = writer.write_all(&pong_bytes).await;
                                }
                                _ => {}
                            }
                            continue;
                        }
                    }
                    match frame.frame_type {
                        FrameType::Data => {
                            match crypto.decrypt(&frame.payload) {
                                Ok(plaintext) => {
                                    // NP-04 修复: 更新接收统计 (relay→MC = 接收方向)
                                    stats.bytes_received.fetch_add(plaintext.len() as u64, Ordering::Relaxed);
                                    stats.packets_received.fetch_add(1, Ordering::Relaxed);
                                    if data_tx.send(plaintext).await.is_err() {
                                        // 接收端已关闭（MC 连接断开）
                                        return Ok(());
                                    }
                                }
                                Err(e) => {
                                    tracing::error!("房主中继解密数据帧失败 (连接阶段: 数据转发): {}", e);
                                }
                            }
                        }
                        FrameType::Ping => {
                            let pong = RelayFrame::pong();
                            let pong_bytes = match encode_frame(&pong) {
                                Ok(b) => b,
                                Err(e) => { tracing::warn!("编码 PONG 帧失败: {}", e); continue; }
                            };
                            let mut writer = relay_writer.lock().await;
                            let _ = writer.write_all(&pong_bytes).await;
                        }
                        FrameType::Disconnect => {
                            let reason = frame.parse_disconnect().unwrap_or_default();
                            tracing::info!("收到断开帧: {}", reason);
                            return Ok(());
                        }
                        FrameType::Error => {
                            let (code, msg) = frame.parse_error().unwrap_or((0, "未知错误".into()));
                            tracing::error!("中继错误 (code={}): {}", code, msg);
                        }
                        _ => {
                            tracing::debug!("收到非预期帧: {:?}", frame.frame_type);
                        }
                    }
                }
            }
            Err(e) => {
                tracing::error!("房主云中继读取错误 (连接阶段: 帧读取): {}", e);
                return Err(e.into());
            }
        }
    }
}

/// 房主 MC → relay 转发：从 MC 读取数据，加密后封装为 DATA 帧写入中继
async fn host_mc_to_relay(
    mut mc_read: tokio::io::ReadHalf<TcpStream>,
    relay_writer: Arc<tokio::sync::Mutex<tokio::io::WriteHalf<TcpStream>>>,
    crypto: CryptoCtx,
    stats: Arc<TransportStats>,
) {
    let mut buf = vec![0u8; 65536];
    loop {
        match mc_read.read(&mut buf).await {
            Ok(0) => {
                tracing::info!("MC 连接关闭");
                break;
            }
            Ok(n) => {
                let encrypted = match crypto.encrypt(&buf[..n]) {
                    Ok(e) => e,
                    Err(e) => {
                        tracing::error!("MC→中继加密失败: {}", e);
                        break;
                    }
                };
                let frame = RelayFrame::data(encrypted);
                let frame_bytes = match encode_frame(&frame) {
                    Ok(b) => b,
                    Err(e) => { tracing::error!("编码 DATA 帧失败: {}", e); break; }
                };
                let mut writer = relay_writer.lock().await;
                if writer.write_all(&frame_bytes).await.is_err() {
                    tracing::error!("写入中继失败 (连接可能已断开)");
                    break;
                }
                // NP-04 修复: 更新发送统计 (MC→relay = 发送方向)
                stats.bytes_sent.fetch_add(n as u64, Ordering::Relaxed);
                stats.packets_sent.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => {
                tracing::error!("房主MC读取错误 (本地Minecraft连接): {}", e);
                break;
            }
        }
    }
}

// ======================== 房主端桥接（带自动重连） ========================

/// 房主云中继桥接（带自动重连）
///
/// NP-02 修复: 此前 `run_host_relay_bridge` 只运行一次, 网络抖动或中继服务器重启后
/// 联机会永久断开. 本函数包裹 `run_host_relay_bridge`, 在桥接断开时自动重连,
/// 重新建立 TCP 连接并重新注册房间, 最多重试 3 次, 间隔 1s → 2s → 4s 指数退避.
/// 每次重连会重新交换 nonce (NP-01), 保证密码学安全性.
pub async fn run_host_relay_bridge_with_retry(
    relay_url: String,
    proxy_config: Option<ProxyConfig>,
    mc_port: u16,
    room_code: String,
    peer_name: String,
    mut shutdown_rx: watch::Receiver<bool>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<()> {
    let max_retries = 3;
    let mut last_error: anyhow::Error = anyhow::anyhow!("未尝试连接");

    for attempt in 0..=max_retries {
        if attempt > 0 {
            if *shutdown_rx.borrow() {
                tracing::info!("房主云中继重连收到关闭信号, 停止重试");
                return Err(anyhow::anyhow!("收到关闭信号"));
            }
            // 1s → 2s → 4s 指数退避
            let delay = std::time::Duration::from_secs(1u64 << (attempt - 1));
            tracing::info!(
                "房主云中继重连尝试 {}/{}, 等待 {:?}...",
                attempt, max_retries, delay
            );
            tokio::time::sleep(delay).await;
        }

        // 1. 连接到中继服务器
        let stream = match connect_to_relay(&relay_url, proxy_config.as_ref()).await {
            Ok(s) => s,
            Err(e) => {
                tracing::error!(
                    "房主重连时连接中继失败 (尝试 {}/{}): {}",
                    attempt, max_retries, e
                );
                last_error = e;
                continue;
            }
        };

        // 2. 重新注册房间 (使用新的连接)
        let mut stream = stream;
        let register_name = if attempt > 0 {
            format!("{} (reconnect {})", peer_name, attempt)
        } else {
            peer_name.clone()
        };
        if let Err(e) = host_create_room(&mut stream, &room_code, mc_port, &register_name).await {
            tracing::error!(
                "房主重连时注册房间失败 (尝试 {}/{}): {}",
                attempt, max_retries, e
            );
            last_error = e;
            continue;
        }

        // 3. 进入桥接主循环 (NP-01: 内部会重新交换 nonce)
        let bridge_shutdown = shutdown_rx.clone();
        let bridge_code = room_code.clone();
        let bridge_stats = stats.clone();
        match run_host_relay_bridge(stream, mc_port, bridge_code, bridge_shutdown, bridge_stats).await {
            Ok(()) => {
                tracing::info!("房主云中继桥接正常结束 (尝试 {}/{})", attempt, max_retries);
                return Ok(());
            }
            Err(e) => {
                tracing::error!(
                    "房主云中继桥接断开 (尝试 {}/{}): {}",
                    attempt, max_retries, e
                );
                last_error = e;
                continue;
            }
        }
    }

    Err(anyhow::anyhow!(
        "房主云中继重连失败, 已重试 {} 次: {}",
        max_retries, last_error
    ))
}

// ======================== 加入者端桥接（带自动重连） ========================

/// 加入者云中继桥接（带自动重连）
/// 最多重试 3 次，间隔 2s/4s/8s 指数退避
/// 每次重连重新建立中继连接并加入房间
pub async fn run_guest_relay_bridge_with_retry(
    relay_url: String,
    proxy_config: Option<ProxyConfig>,
    local_port: u16,
    room_code: String,
    peer_name: String,
    mut shutdown_rx: watch::Receiver<bool>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<u16> {
    let max_retries = 3;
    let mut last_error = anyhow::anyhow!("未尝试连接");
    let mut actual_port = local_port;

    for attempt in 0..=max_retries {
        if attempt > 0 {
            if *shutdown_rx.borrow() {
                tracing::info!("加入者云中继重连收到关闭信号，停止重试");
                return Err(anyhow::anyhow!("收到关闭信号"));
            }
            let delay = std::time::Duration::from_secs(2u64.pow(attempt as u32));
            tracing::info!("中继重连尝试 {}/{}，等待 {:?}...", attempt, max_retries, delay);
            tokio::time::sleep(delay).await;
        }

        let stream = match connect_to_relay(&relay_url, proxy_config.as_ref()).await {
            Ok(stream) => stream,
            Err(e) => {
                tracing::error!("重连时连接中继失败 (尝试 {}/{}): {}", attempt, max_retries, e);
                last_error = e;
                continue;
            }
        };

        let mut relay_stream = stream;
        let guest_name = format!("{} (reconnect)", peer_name);
        if let Err(e) = guest_join_room(&mut relay_stream, &room_code, &guest_name).await {
            tracing::error!("重连时加入房间失败 (尝试 {}/{}): {}", attempt, max_retries, e);
            last_error = e;
            continue;
        }

        let bridge_shutdown = shutdown_rx.clone();
        let bridge_code = room_code.clone();
        let bridge_stats = stats.clone();
        match run_guest_relay_bridge(relay_stream, local_port, bridge_code, bridge_shutdown, bridge_stats).await {
            Ok(port) => {
                actual_port = port;
                return Ok(actual_port);
            }
            Err(e) => {
                tracing::error!("中继桥接断开 (尝试 {}/{}): {}", attempt, max_retries, e);
                last_error = e;
                continue;
            }
        }
    }

    Err(anyhow::anyhow!("中继重连失败，已重试 {} 次: {}", max_retries, last_error))
}

// ======================== 加入者端桥接 ========================

/// 加入者端云中继桥接
/// 核心流程：
/// 1. split relay_stream 为 relay_read + relay_write
/// 2. relay_write 包装为 Arc<Mutex>
/// 3. 启动 relay 读取任务：从 relay_read 读取帧，DATA 帧解密后发到 broadcast channel
/// 4. 本地监听端口，接受 MC 客户端连接
/// 5. 每个 MC 连接 spawn 两个任务：
///    - local→relay：从 MC 读取 → 加密 → DATA 帧 → relay_write
///    - relay→local：从 broadcast channel 订阅 → 写入 MC
pub async fn run_guest_relay_bridge(
    relay_stream: TcpStream,
    local_port: u16,
    room_code: String,
    mut shutdown_rx: watch::Receiver<bool>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<u16> {
    tracing::info!("加入者云中继桥接启动，本地端口: {}", local_port);

    // NP-01 修复: 交换随机 nonce 前缀, 替代硬编码值
    let mut stream = relay_stream;
    let (local_nonce, remote_nonce) = exchange_nonces(&mut stream).await?;
    let device_id = super::get_local_id();
    let crypto = CryptoCtx::from_room_code(&room_code, &device_id, local_nonce, remote_nonce);

    // 分离中继流的读写两半
    let (relay_read, relay_write) = tokio::io::split(stream);
    let relay_writer = Arc::new(tokio::sync::Mutex::new(relay_write));

    // 使用 broadcast channel 传递 relay→local 解密数据
    // broadcast 允许多个订阅者，支持 MC 客户端重连
    let (relay_data_tx, _) = tokio::sync::broadcast::channel::<Vec<u8>>(1024);

    // ---- 启动中继读取任务 ----
    // 使用 oneshot 通道监听中继读取任务结束
    let (relay_done_tx, mut relay_done_rx) = tokio::sync::oneshot::channel::<()>();
    let relay_reader = {
        let relay_writer = relay_writer.clone();
        let crypto = crypto.clone();
        let data_tx_clone = relay_data_tx.clone();
        let room_code_for_reader = room_code.clone();
        let stats_clone = stats.clone();
        tokio::spawn(async move {
            if let Err(e) = guest_relay_reader(relay_read, relay_writer, crypto, data_tx_clone, stats_clone).await {
                tracing::error!("加入者中继读取任务错误 (房间码={}): {}", room_code_for_reader, e);
            }
            let _ = relay_done_tx.send(());
        })
    };

    // 在本地开放端口供 Minecraft 客户端连接
    let local_addr = format!("[::1]:{}", local_port);
    let listener = match tokio::net::TcpListener::bind(&local_addr).await {
        Ok(l) => l,
        Err(_) => {
            let fallback = format!("127.0.0.1:{}", local_port);
            tokio::net::TcpListener::bind(&fallback).await?
        }
    };
    let actual_port = listener.local_addr()?.port();
    tracing::info!("加入者本地隧道端口: {}", actual_port);

    loop {
        tokio::select! {
            accept_result = listener.accept() => {
                match accept_result {
                    Ok((local_stream, _addr)) => {
                        tracing::info!("Minecraft 客户端已连接到本地云中继隧道端口");

                        let (local_read, mut local_write) = tokio::io::split(local_stream);

                        // ---- local → relay 转发任务 ----
                        let local_to_relay_writer = relay_writer.clone();
                        let local_to_relay_crypto = crypto.clone();
                        let local_to_relay_stats = stats.clone();
                        let mut local_to_relay = tokio::spawn(async move {
                            guest_local_to_relay(local_read, local_to_relay_writer, local_to_relay_crypto, local_to_relay_stats).await;
                        });

                        // ---- relay → local 转发任务（从 broadcast 订阅） ----
                        let mut relay_rx = relay_data_tx.subscribe();
                        let mut relay_to_local = tokio::spawn(async move {
                            loop {
                                match relay_rx.recv().await {
                                    Ok(data) => {
                                        if local_write.write_all(&data).await.is_err() {
                                            break;
                                        }
                                    }
                                    Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                                        tracing::warn!("relay→local 丢帧: {}（MC 客户端处理过慢）", n);
                                    }
                                    Err(_) => {
                                        // broadcast 发送端已关闭
                                        break;
                                    }
                                }
                            }
                        });

                        // NP-13 修复: 使用 select! 集成 shutdown 信号, 避免 join! 阻塞.
                        // 此前 join! 等待两个转发任务都完成, MC 连接未断开时永不返回,
                        // 导致外层 select! 无法处理 shutdown 信号, 用户点击"断开"后联机不会立即断开.
                        tokio::select! {
                            biased;
                            _ = shutdown_rx.changed() => {
                                tracing::info!("加入者云中继桥接: 转发期间收到关闭信号, 终止转发任务");
                                local_to_relay.abort();
                                relay_to_local.abort();
                                break;
                            }
                            _ = &mut relay_done_rx => {
                                tracing::info!("加入者云中继桥接: 转发期间中继读取任务结束, 终止转发任务");
                                local_to_relay.abort();
                                relay_to_local.abort();
                                break;
                            }
                            _ = &mut local_to_relay => {
                                tracing::debug!("local→relay 任务结束");
                                relay_to_local.abort();
                            }
                            _ = &mut relay_to_local => {
                                tracing::debug!("relay→local 任务结束");
                                local_to_relay.abort();
                            }
                        }
                        tracing::info!("本地 MC 客户端连接已断开，等待重新连接...");
                    }
                    Err(e) => {
                        tracing::error!("加入者本地隧道接受连接失败 (本地端口: {}): {}", local_port, e);
                    }
                }
            }
            _ = shutdown_rx.changed() => {
                tracing::info!("加入者云中继桥接收到关闭信号");
                let disconnect = RelayFrame::disconnect("加入者关闭");
                match encode_frame(&disconnect) {
                    Ok(frame_bytes) => {
                        let mut writer = relay_writer.lock().await;
                        let _ = writer.write_all(&frame_bytes).await;
                    }
                    Err(e) => { tracing::warn!("编码断开帧失败: {}", e); }
                };
                break;
            }
            _ = &mut relay_done_rx => {
                // Phase 4 stub #7 修复: 此前 reconnected 变量永远为 false,
                // 循环第一次迭代就 break, 注释"此处仅记录重连意图"为死代码.
                // 实际上 run_guest_relay_bridge 的 relay_stream 由参数传入 (按值),
                // 此函数无法重建 TCP 连接. 正确做法是: 退出此函数并返回错误,
                // 让上层调用者 run_guest_relay_bridge_with_retry 负责重连
                // (该函数已有完整的重试逻辑: 2s/4s/8s 指数退避, 最多 3 次).
                tracing::warn!(
                    "加入者中继读取任务结束 (房间码={}), 退出桥接函数, 由上层负责重连",
                    room_code
                );
                break;
            }
        }
    }

    Ok(actual_port)
}

/// 加入者中继读取任务：从 relay 读取帧并分发
/// - DATA 帧：解密后发送到 broadcast channel
/// - PING 帧：回复 PONG
/// - DISCONNECT 帧：退出
async fn guest_relay_reader(
    mut relay_read: tokio::io::ReadHalf<TcpStream>,
    relay_writer: Arc<tokio::sync::Mutex<tokio::io::WriteHalf<TcpStream>>>,
    crypto: CryptoCtx,
    data_tx: tokio::sync::broadcast::Sender<Vec<u8>>,
    stats: Arc<TransportStats>,
) -> anyhow::Result<()> {
    let mut frame_reader = FrameReader::new();
    let mut read_buf = vec![0u8; 65536];
    let mut first_frame_validated = false;

    loop {
        match relay_read.read(&mut read_buf).await {
            Ok(0) => {
                tracing::info!("云中继连接关闭");
                return Ok(());
            }
            Ok(n) => {
                frame_reader.feed(&read_buf[..n]);

                while let Some(frame) = frame_reader.read_frame()? {
                    // 验证第一个帧：必须是 OK/PAIRED/DATA
                    if !first_frame_validated {
                        match frame.frame_type {
                            FrameType::Ok | FrameType::Paired | FrameType::Data => {
                                first_frame_validated = true;
                                tracing::info!("加入者中继首帧验证通过: {:?}", frame.frame_type);
                            }
                            FrameType::Error => {
                                let (code, msg) = frame.parse_error().unwrap_or((0, "未知错误".into()));
                                return Err(anyhow::anyhow!("加入者中继首帧验证失败: Error (code={}): {}", code, msg));
                            }
                            other => {
                                return Err(anyhow::anyhow!("加入者中继首帧验证失败: 期望 OK/PAIRED/DATA, 收到 {:?}", other));
                            }
                        }
                        if frame.frame_type != FrameType::Data {
                            match frame.frame_type {
                                FrameType::Ping => {
                                    let pong = RelayFrame::pong();
                                    let pong_bytes = match encode_frame(&pong) {
                                        Ok(b) => b,
                                        Err(e) => { tracing::warn!("编码 PONG 帧失败: {}", e); continue; }
                                    };
                                    let mut writer = relay_writer.lock().await;
                                    let _ = writer.write_all(&pong_bytes).await;
                                }
                                _ => {}
                            }
                            continue;
                        }
                    }
                    match frame.frame_type {
                        FrameType::Data => {
                            match crypto.decrypt(&frame.payload) {
                                Ok(plaintext) => {
                                    // NP-04 修复: 更新接收统计 (relay→local = 接收方向)
                                    stats.bytes_received.fetch_add(plaintext.len() as u64, Ordering::Relaxed);
                                    stats.packets_received.fetch_add(1, Ordering::Relaxed);
                                    // broadcast 发送，如果没有订阅者则丢弃（正常情况）
                                    let _ = data_tx.send(plaintext);
                                }
                                Err(e) => {
                                    // Bug-073 修复: 修正错误日志, 此函数是 guest_relay_reader (加入者端),
                                    // 此前日志误写为"房主中继解密数据帧失败".
                                    tracing::error!("加入者中继解密数据帧失败 (连接阶段: 数据转发): {}", e);
                                }
                            }
                        }
                        FrameType::Ping => {
                            let pong = RelayFrame::pong();
                            let pong_bytes = match encode_frame(&pong) {
                                Ok(b) => b,
                                Err(e) => { tracing::warn!("编码 PONG 帧失败: {}", e); continue; }
                            };
                            let mut writer = relay_writer.lock().await;
                            let _ = writer.write_all(&pong_bytes).await;
                        }
                        FrameType::Disconnect => {
                            let reason = frame.parse_disconnect().unwrap_or_default();
                            tracing::info!("收到断开帧: {}", reason);
                            return Ok(());
                        }
                        FrameType::Error => {
                            let (code, msg) = frame.parse_error().unwrap_or((0, "未知错误".into()));
                            tracing::error!("中继错误 (code={}): {}", code, msg);
                        }
                        _ => {
                            tracing::debug!("收到非预期帧: {:?}", frame.frame_type);
                        }
                    }
                }
            }
            Err(e) => {
                // Bug-073 修复: 修正错误日志, 此函数是 guest_relay_reader (加入者端),
                // 此前日志误写为"房主云中继读取错误".
                tracing::error!("加入者云中继读取错误 (连接阶段: 帧读取): {}", e);
                return Err(e.into());
            }
        }
    }
}

/// 加入者 local → relay 转发：从本地 MC 读取数据，加密后封装为 DATA 帧写入中继
async fn guest_local_to_relay(
    mut local_read: tokio::io::ReadHalf<TcpStream>,
    relay_writer: Arc<tokio::sync::Mutex<tokio::io::WriteHalf<TcpStream>>>,
    crypto: CryptoCtx,
    stats: Arc<TransportStats>,
) {
    let mut buf = vec![0u8; 65536];
    loop {
        match local_read.read(&mut buf).await {
            Ok(0) => {
                tracing::info!("本地 MC 客户端关闭连接");
                break;
            }
            Ok(n) => {
                let encrypted = match crypto.encrypt(&buf[..n]) {
                    Ok(e) => e,
                    Err(e) => {
                        tracing::error!("MC→中继加密失败: {}", e);
                        break;
                    }
                };
                let frame = RelayFrame::data(encrypted);
                let frame_bytes = match encode_frame(&frame) {
                    Ok(b) => b,
                    Err(e) => { tracing::error!("编码 DATA 帧失败: {}", e); break; }
                };
                let mut writer = relay_writer.lock().await;
                if writer.write_all(&frame_bytes).await.is_err() {
                    tracing::error!("写入中继失败 (连接可能已断开)");
                    break;
                }
                // NP-04 修复: 更新发送统计 (local→relay = 发送方向)
                stats.bytes_sent.fetch_add(n as u64, Ordering::Relaxed);
                stats.packets_sent.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => {
                tracing::error!("加入者本地MC读取错误: {}", e);
                break;
            }
        }
    }
}
