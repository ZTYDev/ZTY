//! UDP 内置信令服务器 + TCP 中继兜底（ZTY-Link 风格）
//!
//! 本机一键开服：一个端口同时提供
//! - UDP 信令：房间创建 / 加入 / 保活 / 清理 / 地址交换（打洞协调）
//! - TCP 中继：打洞失败时的兜底转发（服务器把同房间的两条 TCP 流双向桥接）
//!
//! UDP 消息协议（JSON datagram）：
//!   {"type":"create","room":"...","name":"...","addr":"ip:port"}  房主注册
//!   {"type":"join",  "room":"...","name":"...","addr":"ip:port"}  玩家加入
//!   {"type":"ping",  "room":"...","name":"...","addr":"ip:port"}  保活
//!   {"type":"bye",   "room":"...","name":"...","addr":"ip:port"}  退出
//! 服务器回包：
//!   {"type":"created","room":"..."}                                创建成功
//!   {"type":"host","name":"...","addr":"..."}                      玩家收到（房主地址）
//!   {"type":"guest","name":"...","addr":"..."}                     房主收到（玩家地址）
//!   {"type":"error","msg":"..."}                                   错误
//!
//! 保活：房主/玩家每 15 秒发 ping，60 秒无心跳自动清理房间。

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::watch;

/// 默认信令端口（ZTY-Link 与 Python 版一致）
pub const DEFAULT_SIGNAL_PORT: u16 = 42339;
/// 中继端口偏移（UDP 信令端口 + 1）
pub const RELAY_PORT_OFFSET: u16 = 1;
/// 心跳超时（秒）
const HEARTBEAT_TIMEOUT_SECS: u64 = 60;
/// 心跳间隔（秒）
const HEARTBEAT_INTERVAL_SECS: u64 = 15;

/// 信令服务器共享状态（供命令层查询房间数等）
#[derive(Clone)]
pub struct SignalServerState {
    rooms: Arc<Mutex<HashMap<String, RoomEntry>>>,
    /// 已配对的中继流数（统计用）
    pub relay_pairs: Arc<std::sync::atomic::AtomicUsize>,
}

struct RoomEntry {
    host: Peer,
    /// 房主 UDP socket 地址（用于把玩家加入信息通知房主）
    host_sock: SocketAddr,
    last_seen: Instant,
}

#[derive(Debug, Clone)]
pub struct Peer {
    pub name: String,
    pub addr: String,
}

impl SignalServerState {
    pub fn new() -> Self {
        Self {
            rooms: Arc::new(Mutex::new(HashMap::new())),
            relay_pairs: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    /// 当前房间数
    pub fn room_count(&self) -> usize {
        self.rooms.lock().len()
    }
}

// ======================== UDP 信令消息 ========================

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
enum UdpMsg {
    create { room: String, name: String, addr: String },
    join { room: String, name: String, addr: String },
    ping { room: String, name: String, addr: String },
    bye { room: String, name: String, addr: String },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type")]
enum UdpResp {
    created { room: String },
    host { name: String, addr: String },
    guest { name: String, addr: String },
    error { msg: String },
}

/// 启动 UDP 信令服务器（长期运行直到 shutdown）
pub async fn run_udp_signal_server(
    port: u16,
    state: &SignalServerState,
    mut shutdown: watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let socket = UdpSocket::bind(format!("0.0.0.0:{}", port)).await?;
    tracing::info!("内置信令/中继服务器已启动：0.0.0.0:{} (UDP)", port);

    let state_ref = state.clone();
    // 清理任务：定期移除心跳超时的房间
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            let mut rooms = state_ref.rooms.lock();
            let now = Instant::now();
            let before = rooms.len();
            rooms.retain(|_, r| now.duration_since(r.last_seen).as_secs() < HEARTBEAT_TIMEOUT_SECS);
            if rooms.len() != before {
                tracing::info!("信令服务器清理过期房间：{} -> {}", before, rooms.len());
            }
        }
    });

    let mut buf = vec![0u8; 2048];
    loop {
        tokio::select! {
            recv = socket.recv_from(&mut buf) => {
                match recv {
                    Ok((n, from)) => {
                        if let Err(e) = handle_datagram(&socket, &buf[..n], from, state).await {
                            tracing::warn!("信令消息处理错误: {}", e);
                        }
                    }
                    Err(e) => {
                        tracing::error!("UDP 接收错误: {}", e);
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
            _ = shutdown.changed() => {
                tracing::info!("内置信令服务器收到关闭信号");
                break;
            }
        }
    }
    Ok(())
}

async fn handle_datagram(
    socket: &UdpSocket,
    data: &[u8],
    from: SocketAddr,
    state: &SignalServerState,
) -> anyhow::Result<()> {
    let msg: UdpMsg = match serde_json::from_slice(data) {
        Ok(m) => m,
        Err(_) => return Ok(()), // 忽略无法解析的报文（含打洞 hello 包）
    };

    match msg {
        UdpMsg::create { room, name, addr } => {
            // 先在锁内登记房间，锁外发送响应（避免 guard 跨 await 导致 future 非 Send）
            let existed = {
                let mut rooms = state.rooms.lock();
                if rooms.contains_key(&room) {
                    true
                } else {
                    tracing::info!("房间创建：{}（房主 {} @ {}）", room, name, addr);
                    rooms.insert(
                        room.clone(),
                        RoomEntry {
                            host: Peer { name, addr },
                            host_sock: from,
                            last_seen: Instant::now(),
                        },
                    );
                    false
                }
            };
            let resp = if existed {
                UdpResp::error { msg: format!("房间 {} 已存在", room) }
            } else {
                UdpResp::created { room: room.clone() }
            };
            let _ = socket.send_to(serde_json::to_vec(&resp)?.as_slice(), from).await;
        }
        UdpMsg::join { room, name, addr } => {
            // 锁内构造响应（复制所需数据），锁外发送
            let (resp, guest_notify) = {
                let mut rooms = state.rooms.lock();
                match rooms.get_mut(&room) {
                    Some(entry) => {
                        let host = entry.host.clone();
                        let host_sock = entry.host_sock;
                        (
                            UdpResp::host { name: host.name.clone(), addr: host.addr.clone() },
                            Some((host_sock, UdpResp::guest { name: name.clone(), addr: addr.clone() })),
                        )
                    }
                    None => (
                        UdpResp::error { msg: format!("房间 {} 不存在", room) },
                        None,
                    ),
                }
            };
            let _ = socket.send_to(serde_json::to_vec(&resp)?.as_slice(), from).await;
            if let Some((host_sock, gn)) = guest_notify {
                // 通知房主：玩家地址（供房主向玩家发 UDP hello 预映射 / 反向打洞）
                let _ = socket.send_to(serde_json::to_vec(&gn)?.as_slice(), host_sock).await;
                tracing::info!("玩家加入：{}（玩家 {} @ {}）", room, name, addr);
            }
        }
        UdpMsg::ping { room, .. } => {
            let mut rooms = state.rooms.lock();
            let now = Instant::now();
            if let Some(entry) = rooms.get_mut(&room) {
                entry.last_seen = now;
            }
        }
        UdpMsg::bye { room, .. } => {
            state.rooms.lock().remove(&room);
            tracing::info!("房间退出：{}", room);
        }
    }
    Ok(())
}

// ======================== TCP 中继兜底 ========================

/// 中继会话等待队列：room -> 等待配对的第一条流（Arc 便于锁外取用）
type RelayQueue = Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<Option<TcpStream>>>>>>;

/// 启动 TCP 中继服务器（port 端口，与 UDP 信令端口 +1 错开）
pub async fn run_relay_server(
    port: u16,
    state: &SignalServerState,
    mut shutdown: watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let listener = TcpListener::bind(format!("0.0.0.0:{}", port)).await?;
    tracing::info!("TCP 中继兜底已启动：0.0.0.0:{}", port);

    let queue: RelayQueue = Arc::new(Mutex::new(HashMap::new()));
    loop {
        tokio::select! {
            accept = listener.accept() => {
                match accept {
                    Ok((stream, _addr)) => {
                        let q = queue.clone();
                        let st = state.clone();
                        tokio::spawn(async move {
                            if let Err(e) = handle_relay_conn(stream, q, st).await {
                                tracing::warn!("中继连接错误: {}", e);
                            }
                        });
                    }
                    Err(e) => {
                        tracing::error!("中继 accept 错误: {}", e);
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
            _ = shutdown.changed() => {
                tracing::info!("TCP 中继收到关闭信号");
                break;
            }
        }
    }
    Ok(())
}

/// 处理一条中继连接：读取首行 JSON 注册房间，等待配对后桥接
async fn handle_relay_conn(
    mut stream: TcpStream,
    queue: RelayQueue,
    state: SignalServerState,
) -> anyhow::Result<()> {
    // 读取首行（JSON + \n）
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = stream.read(&mut byte).await?;
        if n == 0 {
            return Err(anyhow::anyhow!("中继客户端未发送注册信息即断开"));
        }
        buf.push(byte[0]);
        if byte[0] == b'\n' {
            break;
        }
        if buf.len() > 4096 {
            return Err(anyhow::anyhow!("中继注册信息过长"));
        }
    }

    #[derive(Deserialize)]
    struct RelayReg {
        #[serde(rename = "type")]
        ty: String,
        room: String,
    }
    let reg: RelayReg = serde_json::from_slice(&buf)?;
    if reg.ty != "relay" {
        return Err(anyhow::anyhow!("非中继注册消息"));
    }
    let room = reg.room;

    // 尝试配对：先在锁内取槽位（Arc 克隆），锁外 await 取流
    let slot: Option<Arc<tokio::sync::Mutex<Option<TcpStream>>>> = {
        let map = queue.lock();
        map.get(&room).cloned()
    };

    let first: Option<TcpStream> = match slot {
        Some(slot) => {
            // 已有等待连接：取走并配对
            let take = slot.lock().await.take();
            if take.is_some() {
                queue.lock().remove(&room);
            }
            take
        }
        None => {
            // 新等待连接：锁内登记并取出槽位 Arc（锁外 await 存流）
            let slot: Option<Arc<tokio::sync::Mutex<Option<TcpStream>>>> = {
                let mut map = queue.lock();
                if map.contains_key(&room) {
                    map.get(&room).cloned()
                } else {
                    map.insert(room.clone(), Arc::new(tokio::sync::Mutex::new(None)));
                    map.get(&room).cloned()
                }
            };
            // 锁已释放：存流等待配对（极窄竞态下可能覆盖并发流的登记，客户端可重连兜底）
            if let Some(slot) = slot {
                let mut guard = slot.lock().await;
                *guard = Some(stream);
            }
            return Ok(());
        }
    };

    match first {
        Some(other) => {
            tracing::info!("中继配对成功：房间 {}", room);
            state.relay_pairs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // 双向桥接
            let (mut a, mut b) = (stream, other);
            let (mut a_r, mut a_w) = a.split();
            let (mut b_r, mut b_w) = b.split();
            let _ = tokio::join!(
                tokio::io::copy(&mut a_r, &mut b_w),
                tokio::io::copy(&mut b_r, &mut a_w),
            );
            Ok(())
        }
        None => {
            // 竞态：对方已断开
            Err(anyhow::anyhow!("中继配对失败：对端未连接"))
        }
    }
}

// ======================== 中继客户端（命令层使用） ========================

/// 玩家/房主连接到中继服务器的入口。
/// - 房主(is_host=true)：注册后桥接 中继流 <-> 本机 minecraft_port
/// - 玩家(is_host=false)：注册后监听 local_listen_port，accept 后桥接 <-> 中继流
///
/// 返回实际本地端口（玩家侧可能端口被占用会自动 +1 递增探测）。
pub async fn run_relay_peer(
    server_addr: &str,
    room: &str,
    minecraft_port: u16,
    is_host: bool,
    local_listen_port: u16,
) -> anyhow::Result<u16> {
    // 连接中继服务器（TCP 端口 = 信令端口 + 1；若 server_addr 已含端口则直接使用）
    let addr = if server_addr.contains(':') {
        server_addr.to_string()
    } else {
        format!("{}:{}", server_addr, DEFAULT_SIGNAL_PORT + RELAY_PORT_OFFSET)
    };

    let stream = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(&addr))
        .await
        .map_err(|_| anyhow::anyhow!("连接中继服务器超时"))??;

    let mut stream = stream;
    // 注册消息
    #[derive(Serialize)]
    struct Reg<'a> {
        #[serde(rename = "type")]
        ty: &'a str,
        room: &'a str,
    }
    let reg = Reg { ty: "relay", room };
    stream.write_all(&serde_json::to_vec(&reg)?).await?;
    stream.write_all(b"\n").await?;
    stream.flush().await?;

    if is_host {
        // 房主：桥接 中继流 <-> 127.0.0.1:minecraft_port
        let mc = tokio::time::timeout(
            Duration::from_secs(10),
            TcpStream::connect(format!("127.0.0.1:{}", minecraft_port)),
        )
        .await
        .map_err(|_| anyhow::anyhow!("连接本机 Minecraft 端口超时"))??;
        let (mut s1, mut s2) = (stream, mc);
        let (mut a_r, mut a_w) = s1.split();
        let (mut b_r, mut b_w) = s2.split();
        let _ = tokio::join!(
            tokio::io::copy(&mut a_r, &mut b_w),
            tokio::io::copy(&mut b_r, &mut a_w),
        );
        Ok(0)
    } else {
        // 玩家：本地监听，accept 后桥接 <-> 中继流
        let mut actual_port = local_listen_port;
        let listener = loop {
            match TcpListener::bind(format!("0.0.0.0:{}", actual_port)).await {
                Ok(l) => break l,
                Err(_) => {
                    actual_port += 1;
                    if actual_port > 65535 {
                        return Err(anyhow::anyhow!("本地端口全部被占用"));
                    }
                }
            }
        };
        let (accepted, _) = tokio::time::timeout(
            Duration::from_secs(180),
            listener.accept(),
        )
        .await
        .map_err(|_| anyhow::anyhow!("等待本机 Minecraft 连接超时"))??;
        let (mut s1, mut s2) = (accepted, stream);
        let (mut a_r, mut a_w) = s1.split();
        let (mut b_r, mut b_w) = s2.split();
        let _ = tokio::join!(
            tokio::io::copy(&mut a_r, &mut b_w),
            tokio::io::copy(&mut b_r, &mut a_w),
        );
        Ok(actual_port)
    }
}
