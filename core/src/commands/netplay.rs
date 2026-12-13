//! 联机功能的 Tauri 命令（ZTY-Link 新契约）
//!
//! 替换旧"自研联机"命令层。三条信令通路：
//! - public：公共 MQTT 信令（免服务器，开箱即用）
//! - udp   ：自建/本机 UDP 信令 + TCP 中继兜底（"一键开服"）
//! - manual：手动直连（房主把地址发给玩家）

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::net::UdpSocket;
use tokio::sync::watch;

use crate::managers::netplay::{
    LinkMode, LinkPhase, LinkRole, LinkSession, NatType, NetplayState, PeerInfo,
    mqtt_signal, punch, stun, tunnel, udp_signal, upnp,
    generate_room_code, get_local_addrs, get_local_ipv6_addrs, get_local_id,
    P2P_PORT_OFFSET, DEFAULT_LOCAL_TUNNEL_PORT,
};

/// 公共 STUN 服务器（与 stun.rs 内置列表一致，供固定端口探测）
const STUN_SERVERS: &[&str] = &[
    "stun.l.google.com:19302",
    "stun1.l.google.com:19302",
    "stun2.l.google.com:19302",
    "stun3.l.google.com:19302",
];

/// 初始化联机状态
pub fn init_netplay_state() -> NetplayState {
    NetplayState::new()
}

// ==================== 命令返回类型 ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetplayStatus {
    pub active: bool,
    pub role: Option<String>,
    pub phase: Option<String>,
    pub room_code: Option<String>,
    pub local_tunnel_port: Option<u16>,
    pub minecraft_port: Option<u16>,
    pub peer_name: Option<String>,
    pub sig_mode: Option<String>,
    pub link_mode: Option<String>,
    pub nat_type: Option<String>,
    pub connected_guests: Option<u32>,
    pub server_running: bool,
    pub server_port: u16,
    pub server_rooms: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetplayLogs {
    pub seq: u64,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateRoomResult {
    pub success: bool,
    pub room_code: String,
    pub p2p_listen_port: u16,
    pub signal_port: u16,
    pub link_mode: String,
    pub upnp_external_addr: Option<String>,
    pub public_addr: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JoinRoomResult {
    pub success: bool,
    pub local_port: u16,
    pub link_mode: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerStatus {
    pub running: bool,
    pub port: u16,
    pub rooms: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NatInfo {
    pub nat_type: String,
    pub public_addr: Option<String>,
    pub stun_server: String,
}

// ==================== 辅助函数 ====================

fn role_str(role: &LinkRole) -> String {
    match role {
        LinkRole::Host => "Host".into(),
        LinkRole::Guest => "Guest".into(),
    }
}

fn phase_str(phase: &LinkPhase) -> String {
    match phase {
        LinkPhase::Idle => "Idle".into(),
        LinkPhase::ConnectingRelay => "ConnectingRelay".into(),
        LinkPhase::WaitingPeer => "WaitingPeer".into(),
        LinkPhase::NatDetecting => "NatDetecting".into(),
        LinkPhase::UpnpMapping => "UpnpMapping".into(),
        LinkPhase::Punching => "Punching".into(),
        LinkPhase::Connecting => "Connecting".into(),
        LinkPhase::TunnelReady => "TunnelReady".into(),
        LinkPhase::Relaying => "Relaying".into(),
        LinkPhase::Failed(msg) => format!("Failed({})", msg),
        LinkPhase::Disconnected => "Disconnected".into(),
    }
}

fn parse_sockaddr(s: &str) -> Option<SocketAddr> {
    if s.is_empty() {
        return None;
    }
    s.parse::<SocketAddr>().ok()
}

/// 本机局域网 IPv4（优先第一个）
fn lan_ip() -> String {
    get_local_addrs().first().cloned().unwrap_or_else(|| "127.0.0.1".into())
}

/// 探测 NAT 类型（尽力而为，失败返回 Unknown）
async fn probe_nat() -> (NatType, Option<String>) {
    match stun::detect_nat_type().await {
        Ok((nt, addr)) => (nt, addr.map(|a| a.to_string())),
        Err(_) => (NatType::Unknown, None),
    }
}

/// 向对端公网地址发 UDP hello（在 NAT 上建立预映射，best effort）
async fn send_udp_hello(addr: &str) {
    if let Some(target) = parse_sockaddr(addr) {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0").await {
            let _ = sock.send_to(b"zty-hello", target).await;
        }
    }
}

/// 打洞成功后建立玩家侧隧道
async fn guest_tunnel_task(
    state: NetplayState,
    stream: tokio::net::TcpStream,
    local_port: u16,
    room_code: String,
    peer_name: String,
    minecraft_port: u16,
    shutdown_rx: watch::Receiver<bool>,
) {
    state.log(format!("P2P 打洞成功，正在与 {} 建立加密隧道…", peer_name));
    // 更新会话状态
    if let Some(session) = state.session.lock().as_mut() {
        session.phase = LinkPhase::TunnelReady;
        session.remote_peer_info = Some(PeerInfo {
            id: peer_name.clone(),
            name: peer_name.clone(),
            observed_addr: None,
            local_addrs: Vec::new(),
            ipv6_addrs: Vec::new(),
            nat_type: NatType::Unknown,
        });
    }
    let stats = state.transport_stats.clone();
    let result = tunnel::run_guest_tunnel_with_stream(
        stream,
        local_port,
        room_code,
        peer_name,
        minecraft_port,
        shutdown_rx,
        stats,
    )
    .await;
    match result {
        Ok(_) => state.log("隧道已关闭（连接结束）"),
        Err(e) => state.log(format!("隧道异常结束：{}", e)),
    }
    if let Some(session) = state.session.lock().as_mut() {
        session.phase = LinkPhase::Disconnected;
    }
}

// ==================== 状态与日志 ====================

/// 获取联机状态快照（含信令服务器状态）
#[tauri::command]
pub fn netplay_get_status(state: State<'_, NetplayState>) -> NetplayStatus {
    let session = state.session.lock().clone();
    let server_running = state.signal_server_handle.lock().is_some();
    let server_port = *state.signal_server_port.lock();
    let server_rooms = state.signal_server_state.room_count();

    match session {
        Some(s) => NetplayStatus {
            active: true,
            role: Some(role_str(&s.role)),
            phase: Some(phase_str(&s.phase)),
            room_code: Some(s.room_code.clone()),
            local_tunnel_port: Some(s.local_tunnel_port),
            minecraft_port: Some(s.minecraft_port),
            peer_name: s.remote_peer_info.as_ref().map(|p| p.name.clone()),
            sig_mode: s.signal_addr.clone(),
            link_mode: Some(match s.link_mode {
                LinkMode::CloudRelay => "CloudRelay".into(),
                LinkMode::DirectP2P => "DirectP2P".into(),
                LinkMode::UpnpP2P => "UpnpP2P".into(),
            }),
            nat_type: None,
            connected_guests: Some(s.connected_guests),
            server_running,
            server_port,
            server_rooms,
        },
        None => NetplayStatus {
            active: false,
            role: None,
            phase: None,
            room_code: None,
            local_tunnel_port: None,
            minecraft_port: None,
            peer_name: None,
            sig_mode: None,
            link_mode: None,
            nat_type: None,
            connected_guests: None,
            server_running,
            server_port,
            server_rooms,
        },
    }
}

/// 拉取运行日志
#[tauri::command]
pub fn netplay_get_logs(state: State<'_, NetplayState>) -> NetplayLogs {
    let seq = state.log_seq.load(std::sync::atomic::Ordering::Relaxed);
    let lines = state.logs.lock().iter().cloned().collect();
    NetplayLogs { seq, lines }
}

// ==================== 开房 ====================

#[tauri::command]
pub async fn netplay_create_room(
    state: State<'_, NetplayState>,
    minecraft_port: u16,
    peer_name: String,
    sig_mode: String,
    signal_host: String,
) -> Result<CreateRoomResult, String> {
    if state.session.lock().is_some() {
        return Err("当前已有联机会话，请先断开".into());
    }
    let p2p_port = minecraft_port
        .checked_add(P2P_PORT_OFFSET)
        .ok_or_else(|| format!("Minecraft 端口 {} 过大", minecraft_port))?;
    let name = if peer_name.trim().is_empty() {
        "房主".to_string()
    } else {
        peer_name.trim().to_string()
    };
    let room_code = generate_room_code();
    let sig_mode = sig_mode.to_lowercase();

    // 1. shutdown 通道
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    *state.shutdown_tx.lock() = Some(shutdown_tx);

    // 2. 房主隧道：监听 p2p_port → 转发本机 minecraft_port
    let stats = state.transport_stats.clone();
    let code = room_code.clone();
    let mc_port = minecraft_port;
    let t_handle = tokio::spawn(async move {
        let _ = tunnel::run_host_tunnel(
            SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), p2p_port),
            mc_port,
            code,
            shutdown_rx,
            stats,
        )
        .await;
    });
    *state.tunnel_handle.lock() = Some(t_handle);
    state.log(format!("房主隧道已启动：P2P 端口 {} → 本机 Minecraft {}", p2p_port, minecraft_port));

    // 3. UPnP / STUN 探测公网地址（manual 模式跳过 STUN，仅尝试 UPnP）
    let mut upnp_external: Option<String> = None;
    let mut public_addr: Option<String> = None;
    let mut nat_type = NatType::Unknown;
    if sig_mode != "manual" {
        if upnp::is_upnp_available().await {
            match tokio::time::timeout(
                Duration::from_secs(5),
                upnp::try_map_port(p2p_port, p2p_port, upnp::UpnpProtocol::Tcp),
            )
            .await
            {
                Ok(Ok(addr)) => {
                    upnp_external = Some(addr.to_string());
                    *state.upnp_mapped_ports.lock() = vec![p2p_port];
                    state.log(format!("UPnP 映射成功：{}", addr));
                }
                _ => state.log("UPnP 映射不可用（不影响 P2P 打洞）"),
            }
        }
        let (nt, _) = probe_nat().await;
        nat_type = nt.clone();
        if let Ok(addr) = stun::stun_binding(STUN_SERVERS[0], p2p_port).await {
            public_addr = Some(addr.to_string());
            state.log(format!("STUN 探测公网地址：{}（{}）", addr, nt));
        }
    }

    // 4. 本机信息
    let local_id = get_local_id();
    let lan = lan_ip();
    let lan_addr = format!("{}:{}", lan, p2p_port);
    let pub_addr = upnp_external.clone().or_else(|| public_addr.clone()).unwrap_or_else(|| lan_addr.clone());
    let nat_str = nat_type.to_string();

    // 5. 等待玩家任务（按信令模式）
    match sig_mode.as_str() {
        "public" => {
            let st = state.inner().clone();
            let me = mqtt_signal::SignalPeer::new(local_id.clone(), name.clone(), pub_addr.clone(), lan_addr, nat_str);
            let code2 = room_code.clone();
            let mc2 = minecraft_port;
            let st2 = st.clone();
            let nt2 = nat_type.clone();
            let h = tokio::spawn(async move {
                match mqtt_signal::wait_guest_via_mqtt(&code2, &me, Duration::from_secs(180)).await {
                    Ok(guest) => {
                        st.log(format!("玩家 {} 已通过公共信令加入（{}），开始打洞…", guest.name, guest.pub_addr));
                        if let Some(session) = st.session.lock().as_mut() {
                            session.phase = LinkPhase::Punching;
                            session.remote_peer_info = Some(PeerInfo {
                                id: guest.id.clone(),
                                name: guest.name.clone(),
                                observed_addr: Some(guest.pub_addr.clone()),
                                local_addrs: vec![guest.lan_addr.clone()],
                                ipv6_addrs: Vec::new(),
                                nat_type: NatType::Unknown,
                            });
                        }
                        // UDP hello 预映射 + 反向打洞（simultaneous open 提升成功率）
                        send_udp_hello(&guest.pub_addr).await;
                        send_udp_hello(&guest.lan_addr).await;
                        match punch::concurrent_punch(
                            SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0),
                            parse_sockaddr(&guest.pub_addr).unwrap_or_else(|| SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
                            parse_sockaddr(&guest.lan_addr).unwrap_or_else(|| SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
                            None,
                            &nt2,
                            &nt2,
                        )
                        .await
                        {
                            punch::ConcurrentPunchResult::TcpSuccess(stream) => {
                                st.log("反向打洞成功，接入房主隧道…");
                                let stats3 = st.transport_stats.clone();
                                let _ = tunnel::handle_host_p2p_stream(stream, mc2, &code2, stats3).await;
                            }
                            punch::ConcurrentPunchResult::AllFailed(e) => {
                                st.log(format!("反向打洞失败（玩家侧可能已直接连入）：{}", e));
                            }
                        }
                    }
                    Err(e) => {
                        st.log(format!("等待玩家超时/失败：{}", e));
                        *st.session.lock() = None;
                    }
                }
                let _ = st2;
            });
            *state.signal_handle.lock() = Some(h);
        }
        "udp" => {
            let st = state.inner().clone();
            let host = if signal_host.trim().is_empty() {
                "127.0.0.1".to_string()
            } else {
                signal_host.trim().to_string()
            };
            let server_addr = if host.contains(':') {
                host.clone()
            } else {
                format!("{}:{}", host, udp_signal::DEFAULT_SIGNAL_PORT)
            };
            // 向信令服务器注册房间
            let sock = UdpSocket::bind("0.0.0.0:0").await.map_err(|e| format!("UDP 绑定失败: {}", e))?;
            let reg = serde_json::json!({
                "type": "create", "room": room_code, "name": name,
                "addr": format!("{}:{}", lan, p2p_port)
            });
            sock.send_to(reg.to_string().as_bytes(), &server_addr)
                .await
                .map_err(|e| format!("信令服务器不可达（{}）：{}", server_addr, e))?;
            let mut buf = [0u8; 2048];
            let (n, _) = tokio::time::timeout(Duration::from_secs(5), sock.recv_from(&mut buf))
                .await
                .map_err(|_| format!("信令服务器响应超时（{}）", server_addr))
                .and_then(|r| r.map_err(|e| format!("UDP 接收失败: {}", e)))?;
            let resp: serde_json::Value = serde_json::from_slice(&buf[..n]).map_err(|e| format!("信令响应解析失败: {}", e))?;
            if resp.get("type").and_then(|v| v.as_str()) != Some("created") {
                return Err(resp.get("msg").and_then(|v| v.as_str()).unwrap_or("注册房间失败").to_string());
            }
            state.log(format!("已注册房间到内置信令服务器：{}", server_addr));

            // 房主监听任务：等待玩家加入通知 + 保活
            let st2 = st.clone();
            let code3 = room_code.clone();
            let mc3 = minecraft_port;
            let nt3 = nat_type.clone();
            let h = tokio::spawn(async move {
                let sock = match UdpSocket::bind("0.0.0.0:0").await { Ok(s) => s, Err(_) => return };
                let _ = sock.connect(&server_addr).await; // connected 模式便于保活
                let mut buf = [0u8; 2048];
                loop {
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(12)) => {
                            let ping = serde_json::json!({"type":"ping","room":code3,"name":"","addr":""}).to_string();
                            let _ = sock.send(ping.as_bytes()).await;
                        }
                        r = sock.recv(&mut buf) => {
                            if let Ok(n) = r {
                                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf[..n]) {
                                    if v.get("type").and_then(|x| x.as_str()) == Some("guest") {
                                        let guest_addr = v.get("addr").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                        let guest_name = v.get("name").and_then(|x| x.as_str()).unwrap_or("玩家").to_string();
                                        st2.log(format!("玩家 {} 已加入（{}），开始打洞…", guest_name, guest_addr));
                                        send_udp_hello(&guest_addr).await;
                                        match punch::concurrent_punch(
                                            SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0),
                                            parse_sockaddr(&guest_addr).unwrap_or_else(|| SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
                                            parse_sockaddr(&guest_addr).unwrap_or_else(|| SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
                                            None, &nt3, &nt3,
                                        ).await {
                                            punch::ConcurrentPunchResult::TcpSuccess(stream) => {
                                                st2.log("反向打洞成功，接入房主隧道…");
                                                let stats4 = st2.transport_stats.clone();
                                                let _ = tunnel::handle_host_p2p_stream(stream, mc3, &code3, stats4).await;
                                            }
                                            punch::ConcurrentPunchResult::AllFailed(e) => {
                                                st2.log(format!("反向打洞失败（将由中继兜底）：{}", e));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            });
            *state.signal_handle.lock() = Some(h);

            // 中继兜底：房主侧桥接 中继流 <-> 本机 minecraft_port
            let st3 = state.inner().clone();
            let host2 = host.clone();
            let code4 = room_code.clone();
            let mc4 = minecraft_port;
            let h2 = tokio::spawn(async move {
                st3.log("中继兜底已就绪（打洞失败时自动使用）");
                let _ = udp_signal::run_relay_peer(&host2, &code4, mc4, true, 0).await;
                st3.log("中继兜底通道已关闭");
            });
            *state.relay_handle.lock() = Some(h2);
        }
        "manual" => {
            state.log("手动模式：等待玩家使用房主地址直连");
        }
        other => return Err(format!("未知信令模式：{}", other)),
    }

    // 6. 建立会话
    *state.session.lock() = Some(LinkSession {
        role: LinkRole::Host,
        phase: LinkPhase::WaitingPeer,
        room_code: room_code.clone(),
        my_peer_info: PeerInfo {
            id: local_id,
            name: name.clone(),
            observed_addr: pub_addr.clone().into(),
            local_addrs: get_local_addrs(),
            ipv6_addrs: get_local_ipv6_addrs(),
            nat_type,
        },
        remote_peer_info: None,
        local_tunnel_port: p2p_port,
        minecraft_port,
        signal_addr: Some(sig_mode.clone()),
        link_mode: if upnp_external.is_some() { LinkMode::UpnpP2P } else { LinkMode::DirectP2P },
        relay_server_addr: if sig_mode == "udp" { Some(host_sig_port(&signal_host)) } else { None },
        connected_guests: 0,
        upnp_mapped_ports: if upnp_external.is_some() { vec![p2p_port] } else { Vec::new() },
    });

    state.log(format!("房间 {} 创建成功（模式：{}）", room_code, sig_mode));
    Ok(CreateRoomResult {
        success: true,
        room_code,
        p2p_listen_port: p2p_port,
        signal_port: udp_signal::DEFAULT_SIGNAL_PORT,
        link_mode: sig_mode,
        upnp_external_addr: upnp_external,
        public_addr: pub_addr.into(),
        message: format!("房间创建成功，等待玩家加入（P2P 端口 {}）", p2p_port),
    })
}

/// 构造信令服务器地址串（供会话记录）
fn host_sig_port(host: &str) -> String {
    let host = host.trim();
    if host.is_empty() {
        "127.0.0.1:42339".to_string()
    } else if host.contains(':') {
        host.to_string()
    } else {
        format!("{}:42339", host)
    }
}

// ==================== 加入 ====================

#[tauri::command]
pub async fn netplay_join_room(
    state: State<'_, NetplayState>,
    room_code: String,
    sig_mode: String,
    signal_host: String,
    peer_name: String,
    local_port: u16,
    manual_peer: String,
) -> Result<JoinRoomResult, String> {
    if state.session.lock().is_some() {
        return Err("当前已有联机会话，请先断开".into());
    }
    let room_code = room_code.trim().to_uppercase();
    if room_code.len() < 4 {
        return Err("房间码无效（至少 4 位）".into());
    }
    let local_port = if local_port == 0 { DEFAULT_LOCAL_TUNNEL_PORT } else { local_port };
    let name = if peer_name.trim().is_empty() { "玩家".to_string() } else { peer_name.trim().to_string() };
    let sig_mode = sig_mode.to_lowercase();
    let minecraft_port = local_port.saturating_sub(0); // 玩家侧本地端口即隧道出口

    // shutdown 通道
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    *state.shutdown_tx.lock() = Some(shutdown_tx);

    let local_id = get_local_id();
    let lan = lan_ip();
    let lan_addr = format!("{}:{}", lan, local_port);
    let (nat_type, _) = probe_nat().await;
    let nat_str = nat_type.to_string();
    let nat_clone = nat_type.clone();

    // 建立会话（Connecting）
    *state.session.lock() = Some(LinkSession {
        role: LinkRole::Guest,
        phase: LinkPhase::Connecting,
        room_code: room_code.clone(),
        my_peer_info: PeerInfo {
            id: local_id.clone(),
            name: name.clone(),
            observed_addr: None,
            local_addrs: get_local_addrs(),
            ipv6_addrs: get_local_ipv6_addrs(),
            nat_type,
        },
        remote_peer_info: None,
        local_tunnel_port: local_port,
        minecraft_port,
        signal_addr: Some(sig_mode.clone()),
        link_mode: LinkMode::DirectP2P,
        relay_server_addr: None,
        connected_guests: 0,
        upnp_mapped_ports: Vec::new(),
    });

    match sig_mode.as_str() {
        "public" => {
            let me = mqtt_signal::SignalPeer::new(local_id, name.clone(), String::new(), lan_addr, nat_str);
            state.log(format!("正在通过公共信令等待房主（房间 {}）…", room_code));
            let host = mqtt_signal::wait_host_via_mqtt(&room_code, &me, Duration::from_secs(90))
                .await
                .map_err(|e| {
                    *state.session.lock() = None;
                    format!("公共信令失败：{}", e)
                })?;
            state.log(format!("已获取房主信息：{} @ {}", host.name, host.pub_addr));

            let st = state.inner().clone();
            let code = room_code.clone();
            let local_p = local_port;
            let mc = minecraft_port;
            let nt = nat_clone.clone();
            let h = tokio::spawn(async move {
                // UDP 预映射 + 打洞（3 次重试 3/6/9s）
                send_udp_hello(&host.pub_addr).await;
                match punch::concurrent_punch(
                    SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0),
                    parse_sockaddr(&host.pub_addr).unwrap_or_else(|| SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
                    parse_sockaddr(&host.lan_addr).unwrap_or_else(|| SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
                    None,
                    &nt,
                    &nt,
                )
                .await
                {
                    punch::ConcurrentPunchResult::TcpSuccess(stream) => {
                        guest_tunnel_task(st, stream, local_p, code, host.name, mc, shutdown_rx).await;
                    }
                    punch::ConcurrentPunchResult::AllFailed(e) => {
                        st.log(format!("P2P 打洞失败：{}", e));
                        st.log("公共信令模式无公共中继兜底，建议改用「自建信令」模式（可中继）");
                        if let Some(session) = st.session.lock().as_mut() {
                            session.phase = LinkPhase::Failed(format!("打洞失败：{}", e));
                        }
                    }
                }
            });
            *state.signal_handle.lock() = Some(h);
        }
        "udp" => {
            let host = if signal_host.trim().is_empty() {
                "127.0.0.1".to_string()
            } else {
                signal_host.trim().to_string()
            };
            let server_addr = host_sig_port(&host);
            state.log(format!("正在通过内置信令服务器加入（{}，房间 {}）…", server_addr, room_code));

            // 发送 join，等待房主地址
            let sock = UdpSocket::bind("0.0.0.0:0").await.map_err(|e| format!("UDP 绑定失败: {}", e))?;
            let join = serde_json::json!({
                "type": "join", "room": room_code, "name": name,
                "addr": format!("{}:{}", lan, local_port)
            });
            sock.send_to(join.to_string().as_bytes(), &server_addr)
                .await
                .map_err(|e| format!("信令服务器不可达（{}）：{}", server_addr, e))?;
            let mut buf = [0u8; 2048];
            let (n, _) = tokio::time::timeout(Duration::from_secs(5), sock.recv_from(&mut buf))
                .await
                .map_err(|_| format!("信令服务器响应超时（{}）", server_addr))
                .and_then(|r| r.map_err(|e| format!("UDP 接收失败: {}", e)))?;
            let resp: serde_json::Value = serde_json::from_slice(&buf[..n]).map_err(|e| format!("信令响应解析失败: {}", e))?;
            let ty = resp.get("type").and_then(|v| v.as_str());
            if ty == Some("error") {
                *state.session.lock() = None;
                return Err(resp.get("msg").and_then(|v| v.as_str()).unwrap_or("加入失败").to_string());
            }
            let host_addr = resp.get("addr").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let host_name = resp.get("name").and_then(|v| v.as_str()).unwrap_or("房主").to_string();
            if host_addr.is_empty() {
                *state.session.lock() = None;
                return Err("信令响应中没有房主地址".into());
            }
            state.log(format!("已获取房主信息：{} @ {}（开始打洞…）", host_name, host_addr));

            let st = state.inner().clone();
            let code = room_code.clone();
            let local_p = local_port;
            let mc = minecraft_port;
            let nt = nat_clone.clone();
            let host2 = host.clone();
            let h = tokio::spawn(async move {
                send_udp_hello(&host_addr).await;
                match punch::concurrent_punch(
                    SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0),
                    parse_sockaddr(&host_addr).unwrap_or_else(|| SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
                    parse_sockaddr(&host_addr).unwrap_or_else(|| SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
                    None, &nt, &nt,
                )
                .await
                {
                    punch::ConcurrentPunchResult::TcpSuccess(stream) => {
                        guest_tunnel_task(st, stream, local_p, code, host_name, mc, shutdown_rx).await;
                    }
                    punch::ConcurrentPunchResult::AllFailed(e) => {
                        st.log(format!("P2P 打洞失败：{}，切换到中继兜底…", e));
                        if let Some(session) = st.session.lock().as_mut() {
                            session.phase = LinkPhase::ConnectingRelay;
                        }
                        // 中继兜底：本地监听 local_port，桥接到中继服务器
                        let _ = udp_signal::run_relay_peer(&host2, &code, mc, false, local_p).await;
                        st.log("中继兜底通道已关闭");
                        if let Some(session) = st.session.lock().as_mut() {
                            session.phase = LinkPhase::Disconnected;
                        }
                    }
                }
            });
            *state.signal_handle.lock() = Some(h);
        }
        "manual" => {
            let peer = manual_peer.trim().to_string();
            if peer.is_empty() {
                *state.session.lock() = None;
                return Err("手动模式必须填写房主地址（ip:端口）".into());
            }
            state.log(format!("手动直连：{}", peer));
            let st = state.inner().clone();
            let code = room_code.clone();
            let local_p = local_port;
            let mc = minecraft_port;
            let h = tokio::spawn(async move {
                match punch::try_direct_connect_multi(
                    &[peer.clone()],
                    15000,
                )
                .await
                {
                    Ok(stream) => {
                        guest_tunnel_task(st, stream, local_p, code, "手动直连".into(), mc, shutdown_rx).await;
                    }
                    Err(e) => {
                        st.log(format!("手动直连失败：{}", e));
                        if let Some(session) = st.session.lock().as_mut() {
                            session.phase = LinkPhase::Failed(format!("直连失败：{}", e));
                        }
                    }
                }
            });
            *state.signal_handle.lock() = Some(h);
        }
        other => {
            *state.session.lock() = None;
            return Err(format!("未知信令模式：{}", other));
        }
    }

    Ok(JoinRoomResult {
        success: true,
        local_port,
        link_mode: sig_mode,
        message: format!("正在连接房间 {}…", room_code),
    })
}

// ==================== 断开 ====================

/// 断开当前联机会话
#[tauri::command]
pub async fn netplay_disconnect(state: State<'_, NetplayState>) -> Result<String, String> {
    if let Some(tx) = state.shutdown_tx.lock().take() {
        let _ = tx.send(true);
    }
    if let Some(h) = state.tunnel_handle.lock().take() {
        h.abort();
    }
    if let Some(h) = state.signal_handle.lock().take() {
        h.abort();
    }
    if let Some(h) = state.relay_handle.lock().take() {
        h.abort();
    }
    if let Some(h) = state.cloud_relay_handle.lock().take() {
        h.abort();
    }
    // 清理 UPnP 映射
    let ports = state.upnp_mapped_ports.lock().clone();
    for port in ports {
        let _ = upnp::unmap_port(port, upnp::UpnpProtocol::Tcp).await;
    }
    state.upnp_mapped_ports.lock().clear();
    *state.session.lock() = None;
    state.log("联机会话已断开");
    Ok("已断开".into())
}

// ==================== 内置信令/中继服务器 ====================

/// 启动内置信令服务器（UDP 信令 + TCP 中继）
#[tauri::command]
pub async fn netplay_server_start(state: State<'_, NetplayState>, port: u16) -> Result<ServerStatus, String> {
    let port = if port == 0 { udp_signal::DEFAULT_SIGNAL_PORT } else { port };
    if state.signal_server_handle.lock().is_some() {
        return Ok(ServerStatus {
            running: true,
            port: *state.signal_server_port.lock(),
            rooms: state.signal_server_state.room_count(),
        });
    }

    let (tx, rx) = watch::channel(false);
    let rx2 = rx.clone();
    *state.signal_server_shutdown.lock() = Some(tx);

    let st = state.signal_server_state.clone();
    let h1 = tokio::spawn(async move {
        let _ = udp_signal::run_udp_signal_server(port, &st, rx).await;
    });
    let st2 = state.signal_server_state.clone();
    let relay_port = port + udp_signal::RELAY_PORT_OFFSET;
    let h2 = tokio::spawn(async move {
        let _ = udp_signal::run_relay_server(relay_port, &st2, rx2).await;
    });
    *state.signal_server_handle.lock() = Some(h1);
    *state.relay_server_handle.lock() = Some(h2);
    *state.signal_server_port.lock() = port;

    state.log(format!("内置信令/中继服务器已启动：UDP {}（信令）/ TCP {}（中继）", port, relay_port));
    Ok(ServerStatus {
        running: true,
        port,
        rooms: 0,
    })
}

/// 停止内置信令服务器
#[tauri::command]
pub fn netplay_server_stop(state: State<'_, NetplayState>) -> Result<bool, String> {
    if let Some(tx) = state.signal_server_shutdown.lock().take() {
        let _ = tx.send(true);
    }
    if let Some(h) = state.signal_server_handle.lock().take() {
        h.abort();
    }
    if let Some(h) = state.relay_server_handle.lock().take() {
        h.abort();
    }
    state.log("内置信令/中继服务器已停止");
    Ok(true)
}

/// 查询信令服务器状态
#[tauri::command]
pub fn netplay_get_server_status(state: State<'_, NetplayState>) -> ServerStatus {
    ServerStatus {
        running: state.signal_server_handle.lock().is_some(),
        port: *state.signal_server_port.lock(),
        rooms: state.signal_server_state.room_count(),
    }
}

// ==================== 本机信息 ====================

/// 获取本机局域网 IP 列表
#[tauri::command]
pub fn netplay_get_local_ips() -> Vec<String> {
    get_local_addrs()
}

/// 探测 NAT 类型与公网地址
#[tauri::command]
pub async fn netplay_detect_nat() -> Result<NatInfo, String> {
    let (nt, _) = stun::detect_nat_type().await.map_err(|e| format!("NAT 探测失败: {}", e))?;
    let addr = stun::stun_binding(STUN_SERVERS[0], 0).await.ok();
    Ok(NatInfo {
        nat_type: nt.to_string(),
        public_addr: addr.map(|a| a.to_string()),
        stun_server: STUN_SERVERS[0].to_string(),
    })
}
