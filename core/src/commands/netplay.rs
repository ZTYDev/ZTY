use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::sync::watch;

use crate::managers::netplay::{
    easytier, game_port, generate_room_code, get_local_addrs, mclink, webrtc_link, ws_signal,
    LinkMode, LinkRole, LinkSession, NetplayState, DEFAULT_WS_PORT,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetplayStatus {
    pub active: bool,
    pub role: Option<String>,
    pub phase: Option<String>,
    pub room_code: Option<String>,
    pub local_tunnel_port: Option<u16>,
    pub minecraft_port: Option<u16>,
    pub peer_name: Option<String>,
    pub mode: Option<String>,
    pub relay: bool,
    pub peer_addr: Option<String>,
    pub game_port_ready: bool,
    pub server_running: bool,
    pub server_port: u16,
    pub server_rooms: u64,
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
    pub signal_server: Option<String>,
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
    pub tls_port: u16,
    pub rooms: u64,
    pub fingerprint: Option<String>,
}

pub fn init_netplay_state() -> NetplayState {
    NetplayState::new()
}

fn start_shutdown(state: &NetplayState) -> watch::Receiver<bool> {
    state.stop_all();
    let (tx, rx) = watch::channel(false);
    *state.shutdown_tx.lock() = Some(tx);
    rx
}

async fn refresh_host_game_port(
    state: &NetplayState,
    session: &LinkSession,
) -> Option<game_port::GamePortStatus> {
    if session.role != LinkRole::Host {
        return None;
    }
    let target = {
        let mut guard = state.game_target.lock();
        guard
            .get_or_insert_with(|| game_port::GameTarget::new(session.minecraft_port))
            .clone()
    };
    let status = target.resolve_cached().await;
    state
        .game_port_ready
        .store(status.listening, std::sync::atomic::Ordering::Relaxed);
    Some(status)
}

#[tauri::command]
pub async fn netplay_get_status(state: State<'_, NetplayState>) -> Result<NetplayStatus, String> {
    let state = state.inner().clone();
    let session = state.session.lock().clone();
    let host_game_status = match session.as_ref() {
        Some(current) => refresh_host_game_port(&state, current).await,
        None => None,
    };
    let resolved_game_port = host_game_status.map(|status| status.port);
    let server_running = state.ws_handle.lock().is_some() || state.ws_tls_handle.lock().is_some();
    let server_port = *state.ws_port.lock();
    let server_rooms = state.ws_rooms.load(std::sync::atomic::Ordering::Relaxed);
    let status = match session {
        Some(s) => NetplayStatus {
            active: true,
            role: Some(s.role.as_str().to_string()),
            phase: Some(s.phase.as_str()),
            room_code: Some(s.room_code),
            local_tunnel_port: Some(s.local_tunnel_port),
            minecraft_port: Some(
                if s.role == LinkRole::Host {
                    resolved_game_port.unwrap_or(s.minecraft_port)
                } else {
                    s.minecraft_port
                },
            ),
            peer_name: None,
            mode: Some(s.mode.as_str().to_string()),
            relay: s.relay,
            peer_addr: s.peer_addr,
            game_port_ready: state.game_port_ready.load(std::sync::atomic::Ordering::Relaxed),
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
            mode: None,
            relay: false,
            peer_addr: None,
            game_port_ready: false,
            server_running,
            server_port,
            server_rooms,
        },
    };
    Ok(status)
}

#[tauri::command]
pub fn netplay_get_logs(state: State<'_, NetplayState>) -> NetplayLogs {
    let seq = state
        .log_seq
        .load(std::sync::atomic::Ordering::Relaxed);
    let lines = state.logs.lock().iter().cloned().collect();
    NetplayLogs { seq, lines }
}

#[tauri::command]
pub async fn netplay_create_room(
    state: State<'_, NetplayState>,
    minecraft_port: u16,
    peer_name: String,
    mode: String,
    signal_server: Option<String>,
    peers: Option<String>,
    tls_fingerprint: Option<String>,
) -> Result<CreateRoomResult, String> {
    if state.session.lock().is_some() {
        return Err("当前已有联机会话，请先断开".into());
    }
    let name = if peer_name.trim().is_empty() {
        "房主".to_string()
    } else {
        peer_name.trim().to_string()
    };
    let link_mode = LinkMode::parse(&mode);
    let room_code = generate_room_code();
    let shutdown = start_shutdown(&state);
    *state.game_target.lock() = Some(game_port::GameTarget::new(minecraft_port));
    let inner = state.inner().clone();

    match link_mode {
        LinkMode::Mclink => {
            mclink::start_host(
                inner,
                minecraft_port,
                room_code.clone(),
                name,
                shutdown,
            )
            .await?;
        }
        LinkMode::Webrtc => {
            let url = signal_server
                .as_deref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "WebRTC 模式请填写 WebSocket 信令服务器地址".to_string())?;
            webrtc_link::start_host(
                inner,
                minecraft_port,
                room_code.clone(),
                name,
                url,
                tls_fingerprint,
                shutdown,
            )
            .await?;
        }
        LinkMode::Easytier => {
            easytier::start_host(
                inner,
                minecraft_port,
                room_code.clone(),
                name,
                peers,
                shutdown,
            )
            .await?;
        }
    }

    let session = state.session.lock().clone();
    let game_status = match session.as_ref() {
        Some(current) => refresh_host_game_port(&state, current).await,
        None => None,
    };
    let (listen_port, message) = if link_mode == LinkMode::Easytier {
        (
            easytier::EASYTIER_GAME_PORT,
            format!("房间 {} 创建成功", room_code),
        )
    } else {
        let status = game_status.unwrap_or(game_port::GamePortStatus {
            port: minecraft_port,
            listening: false,
        });
        let message = if status.listening {
            format!("房间 {} 已创建，游戏端口 {} 已就绪", room_code, status.port)
        } else {
            format!(
                "房间 {} 已创建，但游戏端口 {} 尚未监听；请先在游戏中对局域网开放，或填写正确的服务器端口",
                room_code, status.port
            )
        };
        (status.port, message)
    };

    Ok(CreateRoomResult {
        success: true,
        room_code: room_code.clone(),
        p2p_listen_port: listen_port,
        signal_port: DEFAULT_WS_PORT,
        link_mode: link_mode.as_str().to_string(),
        signal_server: signal_server.filter(|s| !s.trim().is_empty()),
        message,
    })
}

#[tauri::command]
pub async fn netplay_join_room(
    state: State<'_, NetplayState>,
    room_code: String,
    peer_name: String,
    local_port: u16,
    mode: String,
    signal_server: Option<String>,
    peers: Option<String>,
    tls_fingerprint: Option<String>,
) -> Result<JoinRoomResult, String> {
    if state.session.lock().is_some() {
        return Err("当前已有联机会话，请先断开".into());
    }
    let room_code = room_code.trim().to_uppercase();
    if room_code.len() < 4 {
        return Err("房间号无效（至少 4 位）".into());
    }
    let name = if peer_name.trim().is_empty() {
        "玩家".to_string()
    } else {
        peer_name.trim().to_string()
    };
    let link_mode = LinkMode::parse(&mode);
    let shutdown = start_shutdown(&state);
    let inner = state.inner().clone();

    let local = match link_mode {
        LinkMode::Mclink => {
            mclink::start_guest(inner, room_code.clone(), local_port, name, shutdown).await?
        }
        LinkMode::Webrtc => {
            let url = signal_server
                .as_deref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "WebRTC 模式请填写 WebSocket 信令服务器地址".to_string())?;
            webrtc_link::start_guest(
                inner,
                room_code.clone(),
                local_port,
                name,
                url,
                tls_fingerprint,
                shutdown,
            )
            .await?
        }
        LinkMode::Easytier => {
            easytier::start_guest(inner, room_code.clone(), local_port, name, peers, shutdown)
                .await?
        }
    };

    Ok(JoinRoomResult {
        success: true,
        local_port: local,
        link_mode: link_mode.as_str().to_string(),
        message: format!("正在连接房间 {}…", room_code),
    })
}

#[tauri::command]
pub fn netplay_disconnect(state: State<'_, NetplayState>) -> Result<String, String> {
    state.stop_all();
    state.log("联机会话已断开");
    Ok("已断开".into())
}

#[tauri::command]
pub async fn netplay_server_start(
    state: State<'_, NetplayState>,
    port: u16,
) -> Result<ServerStatus, String> {
    if state.ws_handle.lock().is_some() {
        return Ok(ServerStatus {
            running: true,
            port: *state.ws_port.lock(),
            tls_port: *state.ws_tls_port.lock(),
            rooms: state.ws_rooms.load(std::sync::atomic::Ordering::Relaxed),
            fingerprint: state.ws_fingerprint.lock().clone(),
        });
    }
    let port = if port == 0 { DEFAULT_WS_PORT } else { port };
    let tls_port = port
        .checked_add(1)
        .ok_or_else(|| "信令端口过大，无法分配 TLS 端口".to_string())?;
    let (acceptor, fingerprint) = ws_signal::ensure_server_tls()?;

    let (tx, rx) = watch::channel(false);
    let (tls_tx, tls_rx) = watch::channel(false);
    *state.ws_shutdown.lock() = Some(tx);
    *state.ws_tls_shutdown.lock() = Some(tls_tx);

    let rooms = state.ws_rooms.clone();
    let handle = tokio::spawn(async move {
        let _ = ws_signal::run_server(port, None, rooms, rx).await;
    });
    let rooms_tls = state.ws_rooms.clone();
    let tls_handle = tokio::spawn(async move {
        let _ = ws_signal::run_server(tls_port, Some(acceptor), rooms_tls, tls_rx).await;
    });
    *state.ws_handle.lock() = Some(handle);
    *state.ws_tls_handle.lock() = Some(tls_handle);
    *state.ws_port.lock() = port;
    *state.ws_tls_port.lock() = tls_port;
    *state.ws_fingerprint.lock() = Some(fingerprint.clone());

    state.log(format!(
        "WebRTC 信令服务器已启动：ws://0.0.0.0:{} 与 wss://0.0.0.0:{}（TLS 指纹 {}）",
        port, tls_port, fingerprint
    ));
    Ok(ServerStatus {
        running: true,
        port,
        tls_port,
        rooms: 0,
        fingerprint: Some(fingerprint),
    })
}

#[tauri::command]
pub fn netplay_server_stop(state: State<'_, NetplayState>) -> Result<bool, String> {
    if let Some(tx) = state.ws_shutdown.lock().take() {
        let _ = tx.send(true);
    }
    if let Some(tx) = state.ws_tls_shutdown.lock().take() {
        let _ = tx.send(true);
    }
    if let Some(handle) = state.ws_handle.lock().take() {
        handle.abort();
    }
    if let Some(handle) = state.ws_tls_handle.lock().take() {
        handle.abort();
    }
    *state.ws_fingerprint.lock() = None;
    state
        .ws_rooms
        .store(0, std::sync::atomic::Ordering::Relaxed);
    state.log("WebRTC 信令服务器已停止");
    Ok(true)
}

#[tauri::command]
pub fn netplay_get_server_status(state: State<'_, NetplayState>) -> ServerStatus {
    ServerStatus {
        running: state.ws_handle.lock().is_some() || state.ws_tls_handle.lock().is_some(),
        port: *state.ws_port.lock(),
        tls_port: *state.ws_tls_port.lock(),
        rooms: state.ws_rooms.load(std::sync::atomic::Ordering::Relaxed),
        fingerprint: state.ws_fingerprint.lock().clone(),
    }
}

#[tauri::command]
pub fn netplay_get_local_ips() -> Vec<String> {
    get_local_addrs()
}
