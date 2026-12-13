//! 局域网对端发现模块
//! 通过 IPv4 UDP 广播 + IPv6 多播在同一局域网内发现其他 ZTY 实例
//! 支持 MAC 去重 + 发现消息包含 relay_server_url 字段

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use serde::{Deserialize, Serialize};
use crate::managers::netplay::RemotePeer;
use super::DISCOVERY_PORT;

/// 发现广播间隔（秒）
const BROADCAST_INTERVAL_SECS: u64 = 3;

/// 发现超时（秒）
const PEER_TIMEOUT_SECS: u64 = 15;

/// IPv6 局域网多播地址
const IPV6_MULTICAST_ADDR: &str = "ff02::1";

// ======================== 发现消息 ========================

/// 局域网发现消息
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum DiscoveryMsg {
    /// 探测广播
    Probe {
        sender_id: String,
        name: String,
        mc_port: u16,
        mac_hint: Option<String>,
        ipv6_capable: bool,
        /// 云中继服务器 URL（告诉其他人用哪个中继）
        relay_server_url: Option<String>,
    },
    /// 回复
    Echo {
        sender_id: String,
        name: String,
        mc_port: u16,
        addr: String,
        mac_hint: Option<String>,
        ipv6_capable: bool,
        /// 云中继服务器 URL
        relay_server_url: Option<String>,
    },
}

/// 将消息序列化为 JSON 字节
fn encode_msg(msg: &DiscoveryMsg) -> anyhow::Result<Vec<u8>> {
    Ok(serde_json::to_vec(msg)?)
}

/// 从字节反序列化消息
fn decode_msg(data: &[u8]) -> anyhow::Result<DiscoveryMsg> {
    Ok(serde_json::from_slice(data)?)
}

// ======================== MAC 地址获取 ========================

/// 获取本机首个非回环网卡的 MAC 地址
fn get_local_mac_hint() -> Option<String> {
    for adapter in default_net::get_interfaces() {
        if let Some(mac_addr) = &adapter.mac_addr {
            let mac = mac_addr.to_string();
            if !mac.is_empty() && mac != "00:00:00:00:00:00" {
                let has_real_ip = adapter.ipv4.iter().any(|ip| !ip.addr.is_loopback())
                    || adapter.ipv6.iter().any(|ip| !ip.addr.is_loopback());
                if has_real_ip {
                    return Some(mac);
                }
            }
        }
    }
    None
}

// ======================== 启动发现 ========================

/// 启动局域网发现：双栈广播（IPv4 + IPv6 多播）+ 监听
///
/// Bug-020 修复: 使用 Arc<AtomicBool> 作为停止信号, 替代被立即 drop 的 std::mpsc::Sender.
/// 调用者通过返回的 stop_flag 设置 true 即可停止广播和监听线程.
pub fn start_discovery(
    local_id: String,
    local_name: String,
    minecraft_port: u16,
    relay_server_url: Option<String>,
) -> anyhow::Result<(
    std::thread::JoinHandle<()>,
    std::thread::JoinHandle<()>,
    Arc<AtomicBool>,
)> {
    let mac_hint = get_local_mac_hint();

    let probe_msg = DiscoveryMsg::Probe {
        sender_id: local_id.clone(),
        name: local_name.clone(),
        mc_port: minecraft_port,
        mac_hint: mac_hint.clone(),
        ipv6_capable: true,
        relay_server_url: relay_server_url.clone(),
    };
    let probe_bytes = encode_msg(&probe_msg)?;

    // IPv4 广播 socket
    let broadcast_socket = UdpSocket::bind("0.0.0.0:0")?;
    broadcast_socket.set_broadcast(true)?;
    broadcast_socket.set_read_timeout(Some(Duration::from_millis(500)))?;

    // IPv6 多播 socket
    let ipv6_multicast_socket = UdpSocket::bind(format!("[::]:0")).ok();
    if let Some(ref sock) = ipv6_multicast_socket {
        sock.set_multicast_loop_v6(true).ok();
        sock.set_read_timeout(Some(Duration::from_millis(500))).ok();
    }

    // 监听 socket（双栈）
    let listen_socket = match UdpSocket::bind(format!("[::]:{}", DISCOVERY_PORT)) {
        Ok(s) => {
            s.set_read_timeout(Some(Duration::from_millis(1000)))?;
            Some(s)
        }
        Err(_) => {
            let listen_addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT);
            match UdpSocket::bind(listen_addr) {
                Ok(s) => {
                    s.set_read_timeout(Some(Duration::from_millis(1000)))?;
                    Some(s)
                }
                Err(e) => {
                    tracing::warn!("无法绑定发现监听端口: {}", e);
                    None
                }
            }
        }
    };

    // Bug-020 修复: 使用 Arc<AtomicBool> 共享停止信号
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_flag_bcast = stop_flag.clone();
    let stop_flag_listen = stop_flag.clone();

    // 广播线程
    let probe_id = local_id;
    let probe_name = local_name;
    let bcast_handle = std::thread::Builder::new()
        .name("zty-netplay-broadcast".into())
        .spawn(move || {
            let broadcast_addr = SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT);
            loop {
                if stop_flag_bcast.load(Ordering::SeqCst) {
                    break;
                }

                if let Err(e) = broadcast_socket.send_to(&probe_bytes, broadcast_addr) {
                    tracing::debug!("IPv4 广播发送失败: {}", e);
                }
                for local_ip in super::list_broadcast_addrs() {
                    let octets = local_ip.octets();
                    let directed_bcast = Ipv4Addr::new(octets[0], octets[1], octets[2], 255);
                    let bcast = SocketAddrV4::new(directed_bcast, DISCOVERY_PORT);
                    let _ = broadcast_socket.send_to(&probe_bytes, bcast);
                }

                if let Some(ref sock) = ipv6_multicast_socket {
                    let mcast_addrs = get_ipv6_multicast_targets();
                    for target in mcast_addrs {
                        if let Err(e) = sock.send_to(&probe_bytes, target) {
                            tracing::debug!("IPv6 多播发送失败: {}", e);
                        }
                    }
                }

                std::thread::sleep(Duration::from_secs(BROADCAST_INTERVAL_SECS));
            }
            tracing::info!("广播线程退出");
        })?;

    // 监听线程
    let listen_id = probe_id;
    let listen_name = probe_name;
    let listen_port = minecraft_port;
    let listen_mac = mac_hint;
    let listen_relay = relay_server_url;
    let listen_handle = std::thread::Builder::new()
        .name("zty-netplay-listen".into())
        .spawn(move || {
            let mut known_peers: Vec<RemotePeer> = Vec::new();
            let mut buf = [0u8; 4096];

            let listen = match listen_socket {
                Some(s) => s,
                None => {
                    tracing::warn!("无可用监听 socket，监听线程退出");
                    return;
                }
            };

            loop {
                if stop_flag_listen.load(Ordering::SeqCst) {
                    break;
                }
                match listen.recv_from(&mut buf) {
                    Ok((len, from_addr)) => {
                        if let Ok(msg) = decode_msg(&buf[..len]) {
                            match msg {
                                DiscoveryMsg::Probe { sender_id, name, mc_port, mac_hint, ipv6_capable: _, relay_server_url: _ } => {
                                    if sender_id == listen_id {
                                        continue;
                                    }
                                    if let Some(ref mac) = mac_hint {
                                        if let Some(ref my_mac) = listen_mac {
                                            if mac == my_mac {
                                                continue;
                                            }
                                        }
                                    }
                                    tracing::info!("收到探测: {} ({}) 端口 {}", name, sender_id, mc_port);
                                    let echo = DiscoveryMsg::Echo {
                                        sender_id: listen_id.clone(),
                                        name: listen_name.clone(),
                                        mc_port: listen_port,
                                        addr: from_addr.to_string(),
                                        mac_hint: listen_mac.clone(),
                                        ipv6_capable: true,
                                        relay_server_url: listen_relay.clone(),
                                    };
                                    if let Ok(echo_bytes) = encode_msg(&echo) {
                                        let _ = listen.send_to(&echo_bytes, from_addr);
                                    }

                                    let now = std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .unwrap_or_default()
                                        .as_secs();
                                    update_known_peer(
                                        &mut known_peers,
                                        RemotePeer {
                                            peer_id: sender_id,
                                            display_name: name,
                                            addr: from_addr.to_string(),
                                            minecraft_port: mc_port,
                                            discovered_at: now,
                                            mac_hint,
                                            ipv6_capable: true,
                                        },
                                    );
                                }
                                DiscoveryMsg::Echo { sender_id, name, mc_port, addr, mac_hint, ipv6_capable: _, relay_server_url: _ } => {
                                    if sender_id == listen_id {
                                        continue;
                                    }
                                    if let Some(ref mac) = mac_hint {
                                        if let Some(ref my_mac) = listen_mac {
                                            if mac == my_mac {
                                                continue;
                                            }
                                        }
                                    }
                                    tracing::info!("收到回复: {} ({}) 地址 {} 端口 {}", name, sender_id, addr, mc_port);

                                    let now = std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .unwrap_or_default()
                                        .as_secs();
                                    update_known_peer(
                                        &mut known_peers,
                                        RemotePeer {
                                            peer_id: sender_id,
                                            display_name: name,
                                            addr,
                                            minecraft_port: mc_port,
                                            discovered_at: now,
                                            mac_hint,
                                            ipv6_capable: true,
                                        },
                                    );
                                }
                            }
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => {
                        tracing::debug!("监听错误: {}", e);
                    }
                }

                let now_secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                known_peers.retain(|p| now_secs - p.discovered_at < PEER_TIMEOUT_SECS);
            }
            tracing::info!("监听线程退出");
        })?;

    Ok((bcast_handle, listen_handle, stop_flag))
}

/// 更新已知 peer 列表
fn update_known_peer(peers: &mut Vec<RemotePeer>, new_peer: RemotePeer) {
    if let Some(existing) = peers.iter_mut().find(|p| p.peer_id == new_peer.peer_id) {
        existing.display_name = new_peer.display_name;
        existing.addr = new_peer.addr;
        existing.minecraft_port = new_peer.minecraft_port;
        existing.discovered_at = new_peer.discovered_at;
        if new_peer.mac_hint.is_some() {
            existing.mac_hint = new_peer.mac_hint;
        }
    } else {
        peers.push(new_peer);
    }
}

// ======================== 一次性扫描 ========================

/// 一次性扫描局域网对端（阻塞调用）
///
/// Bug-036: 此函数使用阻塞的 `std::thread::sleep` 和同步 `recv_from`，
/// 在异步上下文中调用会阻塞 tokio 运行时。已标记为 `#[deprecated]`，
/// 新代码应使用 [`scan_lan_peers_async`]。当确需在同步上下文中调用时，
/// 调用者必须使用 `tokio::task::spawn_blocking` 包装本函数以避免阻塞运行时。
#[deprecated(note = "使用 scan_lan_peers_async 替代，避免阻塞 tokio 运行时")]
#[allow(deprecated)]
pub fn scan_lan_peers(
    local_id: String,
    local_name: String,
    minecraft_port: u16,
    timeout_secs: u64,
    relay_server_url: Option<String>,
) -> anyhow::Result<Vec<RemotePeer>> {
    let mac_hint = get_local_mac_hint();

    let probe_msg = DiscoveryMsg::Probe {
        sender_id: local_id.clone(),
        name: local_name.clone(),
        mc_port: minecraft_port,
        mac_hint: mac_hint.clone(),
        ipv6_capable: true,
        relay_server_url: relay_server_url.clone(),
    };
    let probe_bytes = encode_msg(&probe_msg)?;

    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(500)))?;

    let ipv6_socket = UdpSocket::bind("[::]:0").ok();
    if let Some(ref s) = ipv6_socket {
        s.set_multicast_loop_v6(true).ok();
        s.set_read_timeout(Some(Duration::from_millis(500))).ok();
    }

    let broadcast_addr = SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT);
    socket.send_to(&probe_bytes, broadcast_addr)?;

    for local_ip in super::list_broadcast_addrs() {
        let octets = local_ip.octets();
        let directed_bcast = Ipv4Addr::new(octets[0], octets[1], octets[2], 255);
        let bcast = SocketAddrV4::new(directed_bcast, DISCOVERY_PORT);
        let _ = socket.send_to(&probe_bytes, bcast);
    }

    if let Some(ref s) = ipv6_socket {
        let mcast_addrs = get_ipv6_multicast_targets();
        for target in mcast_addrs {
            if let Err(e) = s.send_to(&probe_bytes, target) {
                tracing::debug!("IPv6 多播发送失败: {}", e);
            }
        }
    }

    let mut peers: Vec<RemotePeer> = Vec::new();
    let start = Instant::now();
    let deadline = start + Duration::from_secs(timeout_secs);
    let mut buf = [0u8; 4096];

    while Instant::now() < deadline {
        let mut got_data = false;

        match socket.recv_from(&mut buf) {
            Ok((len, from_addr)) => {
                got_data = true;
                process_discovery_response(
                    &buf[..len], from_addr.to_string(), &local_id, &local_name,
                    minecraft_port, &mac_hint, &mut peers, &socket, &probe_bytes,
                    &relay_server_url,
                );
            }
            Err(_) => {}
        }

        if let Some(ref s) = ipv6_socket {
            match s.recv_from(&mut buf) {
                Ok((len, from_addr)) => {
                    got_data = true;
                    process_discovery_response(
                        &buf[..len], from_addr.to_string(), &local_id, &local_name,
                        minecraft_port, &mac_hint, &mut peers, s, &probe_bytes,
                        &relay_server_url,
                    );
                }
                Err(_) => {}
            }
        }

        if !got_data {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    Ok(peers)
}

/// 一次性扫描局域网对端（异步版本）
///
/// Bug-036 修复: 原同步 `scan_lan_peers` 使用 `std::thread::sleep` 和同步 `recv_from`，
/// 在异步上下文中调用会阻塞 tokio 运行时。本异步版本使用 `tokio::net::UdpSocket`、
/// `tokio::time::sleep` 和 `tokio::time::timeout`，可安全地在异步上下文中直接 await。
pub async fn scan_lan_peers_async(
    local_id: String,
    local_name: String,
    minecraft_port: u16,
    timeout_secs: u64,
    relay_server_url: Option<String>,
) -> anyhow::Result<Vec<RemotePeer>> {
    let mac_hint = get_local_mac_hint();

    let probe_msg = DiscoveryMsg::Probe {
        sender_id: local_id.clone(),
        name: local_name.clone(),
        mc_port: minecraft_port,
        mac_hint: mac_hint.clone(),
        ipv6_capable: true,
        relay_server_url: relay_server_url.clone(),
    };
    let probe_bytes = encode_msg(&probe_msg)?;

    // 绑定 IPv4 广播 socket
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
    socket.set_broadcast(true)?;

    // 绑定 IPv6 socket（可选）
    let ipv6_socket = tokio::net::UdpSocket::bind("[::]:0").await.ok();
    if let Some(ref s) = ipv6_socket {
        s.set_multicast_loop_v6(true).ok();
    }

    // 发送 IPv4 广播
    let broadcast_addr = SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT);
    socket.send_to(&probe_bytes, broadcast_addr).await?;

    for local_ip in super::list_broadcast_addrs() {
        let octets = local_ip.octets();
        let directed_bcast = Ipv4Addr::new(octets[0], octets[1], octets[2], 255);
        let bcast = SocketAddrV4::new(directed_bcast, DISCOVERY_PORT);
        let _ = socket.send_to(&probe_bytes, bcast).await;
    }

    // 发送 IPv6 多播
    if let Some(ref s) = ipv6_socket {
        let mcast_addrs = get_ipv6_multicast_targets();
        for target in mcast_addrs {
            if let Err(e) = s.send_to(&probe_bytes, &target).await {
                tracing::debug!("IPv6 多播发送失败: {}", e);
            }
        }
    }

    let mut peers: Vec<RemotePeer> = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut buf = [0u8; 4096];

    while tokio::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let mut got_data = false;

        // IPv4 接收（带超时，避免无限阻塞）
        match tokio::time::timeout(remaining, socket.recv_from(&mut buf)).await {
            Ok(Ok((len, from_addr))) => {
                got_data = true;
                process_discovery_response_async(
                    &buf[..len], from_addr.to_string(), &local_id, &local_name,
                    minecraft_port, &mac_hint, &mut peers, &socket, &relay_server_url,
                ).await;
            }
            Ok(Err(e)) => {
                tracing::debug!("IPv4 接收错误: {}", e);
            }
            Err(_) => { break; } // 超时到达 deadline
        }

        // IPv6 接收（带短超时）
        if let Some(ref s) = ipv6_socket {
            let v6_remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if v6_remaining.is_zero() {
                break;
            }
            match tokio::time::timeout(v6_remaining, s.recv_from(&mut buf)).await {
                Ok(Ok((len, from_addr))) => {
                    got_data = true;
                    process_discovery_response_async(
                        &buf[..len], from_addr.to_string(), &local_id, &local_name,
                        minecraft_port, &mac_hint, &mut peers, s, &relay_server_url,
                    ).await;
                }
                Ok(Err(e)) => {
                    tracing::debug!("IPv6 接收错误: {}", e);
                }
                Err(_) => {}
            }
        }

        if !got_data {
            // 无数据时短暂让出，避免忙轮询
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    Ok(peers)
}

/// 处理发现消息的响应（异步版本，使用 tokio UdpSocket 发送回复）
async fn process_discovery_response_async(
    data: &[u8],
    from_addr: String,
    local_id: &str,
    local_name: &str,
    minecraft_port: u16,
    mac_hint: &Option<String>,
    peers: &mut Vec<RemotePeer>,
    reply_socket: &tokio::net::UdpSocket,
    relay_server_url: &Option<String>,
) {
    if let Ok(msg) = decode_msg(data) {
        match msg {
            DiscoveryMsg::Echo { sender_id, name, mc_port, addr, mac_hint: echo_mac, ipv6_capable: _, relay_server_url: _ } => {
                if sender_id != local_id {
                    if let Some(ref echo_mac) = echo_mac {
                        if let Some(ref my_mac) = mac_hint {
                            if echo_mac == my_mac {
                                return;
                            }
                        }
                    }
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    update_known_peer(
                        peers,
                        RemotePeer {
                            peer_id: sender_id,
                            display_name: name,
                            addr,
                            minecraft_port: mc_port,
                            discovered_at: now,
                            mac_hint: echo_mac,
                            ipv6_capable: true,
                        },
                    );
                }
            }
            DiscoveryMsg::Probe { sender_id, name, mc_port, mac_hint: probe_mac, ipv6_capable: _, relay_server_url: _ } => {
                if sender_id != local_id {
                    if let Some(ref probe_mac) = probe_mac {
                        if let Some(ref my_mac) = mac_hint {
                            if probe_mac == my_mac {
                                return;
                            }
                        }
                    }
                    let echo = DiscoveryMsg::Echo {
                        sender_id: local_id.to_string(),
                        name: local_name.to_string(),
                        mc_port: minecraft_port,
                        addr: from_addr.clone(),
                        mac_hint: mac_hint.clone(),
                        ipv6_capable: true,
                        relay_server_url: relay_server_url.clone(),
                    };
                    if let Ok(echo_bytes) = encode_msg(&echo) {
                        if let Ok(addr) = from_addr.parse::<std::net::SocketAddr>() {
                            let _ = reply_socket.send_to(&echo_bytes, addr).await;
                        }
                    }

                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    update_known_peer(
                        peers,
                        RemotePeer {
                            peer_id: sender_id,
                            display_name: name,
                            addr: from_addr,
                            minecraft_port: mc_port,
                            discovered_at: now,
                            mac_hint: probe_mac,
                            ipv6_capable: true,
                        },
                    );
                }
            }
        }
    }
}
fn process_discovery_response(
    data: &[u8],
    from_addr: String,
    local_id: &str,
    local_name: &str,
    minecraft_port: u16,
    mac_hint: &Option<String>,
    peers: &mut Vec<RemotePeer>,
    reply_socket: &UdpSocket,
    _probe_bytes: &[u8],
    relay_server_url: &Option<String>,
) {
    if let Ok(msg) = decode_msg(data) {
        match msg {
            DiscoveryMsg::Echo { sender_id, name, mc_port, addr, mac_hint: echo_mac, ipv6_capable: _, relay_server_url: _ } => {
                if sender_id != local_id {
                    if let Some(ref echo_mac) = echo_mac {
                        if let Some(ref my_mac) = mac_hint {
                            if echo_mac == my_mac {
                                return;
                            }
                        }
                    }
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    update_known_peer(
                        peers,
                        RemotePeer {
                            peer_id: sender_id,
                            display_name: name,
                            addr,
                            minecraft_port: mc_port,
                            discovered_at: now,
                            mac_hint: echo_mac,
                            ipv6_capable: true,
                        },
                    );
                }
            }
            DiscoveryMsg::Probe { sender_id, name, mc_port, mac_hint: probe_mac, ipv6_capable: _, relay_server_url: _ } => {
                if sender_id != local_id {
                    if let Some(ref probe_mac) = probe_mac {
                        if let Some(ref my_mac) = mac_hint {
                            if probe_mac == my_mac {
                                return;
                            }
                        }
                    }
                    let echo = DiscoveryMsg::Echo {
                        sender_id: local_id.to_string(),
                        name: local_name.to_string(),
                        mc_port: minecraft_port,
                        addr: from_addr.clone(),
                        mac_hint: mac_hint.clone(),
                        ipv6_capable: true,
                        relay_server_url: relay_server_url.clone(),
                    };
                    if let Ok(echo_bytes) = encode_msg(&echo) {
                        if let Ok(addr) = from_addr.parse::<std::net::SocketAddr>() {
                            let _ = reply_socket.send_to(&echo_bytes, addr);
                        }
                    }

                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    update_known_peer(
                        peers,
                        RemotePeer {
                            peer_id: sender_id,
                            display_name: name,
                            addr: from_addr,
                            minecraft_port: mc_port,
                            discovered_at: now,
                            mac_hint: probe_mac,
                            ipv6_capable: true,
                        },
                    );
                }
            }
        }
    }
}

// ======================== IPv6 多播目标 ========================

fn get_ipv6_multicast_targets() -> Vec<String> {
    let mut targets = Vec::new();
    targets.push(format!("[{}%0]:{}", IPV6_MULTICAST_ADDR, DISCOVERY_PORT));
    // NP-19 修复: 使用 adapter.index (OS 接口索引) 作为 scope_id,
    // 而非枚举序号 idx+1. Windows 上 scope_id 必须匹配 OS 接口索引才能正确发送多播.
    for adapter in default_net::get_interfaces() {
        if !adapter.ipv6.is_empty() {
            targets.push(format!("[{}%{}]:{}", IPV6_MULTICAST_ADDR, adapter.index, DISCOVERY_PORT));
        }
    }
    targets
}
