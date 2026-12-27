pub mod bridge;
pub mod easytier;
pub mod framing;
pub mod game_port;
pub mod mclink;
pub mod mqtt;
pub mod stun;
pub mod webrtc_link;
pub mod ws_signal;

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use parking_lot::Mutex;

#[derive(Debug, Clone, PartialEq)]
pub enum LinkPhase {
    Idle,
    WaitingPeer,
    Punching,
    Connecting,
    TunnelReady,
    Relaying,
    Failed(String),
    Disconnected,
}

impl LinkPhase {
    pub fn as_str(&self) -> String {
        match self {
            LinkPhase::Idle => "Idle".into(),
            LinkPhase::WaitingPeer => "WaitingPeer".into(),
            LinkPhase::Punching => "Punching".into(),
            LinkPhase::Connecting => "Connecting".into(),
            LinkPhase::TunnelReady => "TunnelReady".into(),
            LinkPhase::Relaying => "Relaying".into(),
            LinkPhase::Failed(msg) => format!("Failed({})", msg),
            LinkPhase::Disconnected => "Disconnected".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LinkRole {
    Host,
    Guest,
}

impl LinkRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            LinkRole::Host => "Host",
            LinkRole::Guest => "Guest",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LinkMode {
    Mclink,
    Webrtc,
    Easytier,
}

impl LinkMode {
    pub fn parse(value: &str) -> Self {
        if value.eq_ignore_ascii_case("webrtc") {
            LinkMode::Webrtc
        } else if value.eq_ignore_ascii_case("easytier") {
            LinkMode::Easytier
        } else {
            LinkMode::Mclink
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            LinkMode::Mclink => "Mclink",
            LinkMode::Webrtc => "Webrtc",
            LinkMode::Easytier => "Easytier",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LinkSession {
    pub role: LinkRole,
    pub phase: LinkPhase,
    pub room_code: String,
    pub minecraft_port: u16,
    pub local_tunnel_port: u16,
    pub mode: LinkMode,
    pub peer_addr: Option<String>,
    pub relay: bool,
}

#[derive(Clone)]
pub struct NetplayState {
    pub session: Arc<Mutex<Option<LinkSession>>>,
    pub handles: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>,
    pub shutdown_tx: Arc<Mutex<Option<tokio::sync::watch::Sender<bool>>>>,
    pub logs: Arc<Mutex<VecDeque<String>>>,
    pub log_seq: Arc<AtomicU64>,
    pub game_port_ready: Arc<AtomicBool>,
    pub game_target: Arc<Mutex<Option<game_port::GameTarget>>>,
    pub progress_seq: Arc<Mutex<Option<u64>>>,
    pub app_handle: Arc<Mutex<Option<tauri::AppHandle>>>,
    pub ws_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    pub ws_shutdown: Arc<Mutex<Option<tokio::sync::watch::Sender<bool>>>>,
    pub ws_tls_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    pub ws_tls_shutdown: Arc<Mutex<Option<tokio::sync::watch::Sender<bool>>>>,
    pub ws_port: Arc<Mutex<u16>>,
    pub ws_tls_port: Arc<Mutex<u16>>,
    pub ws_fingerprint: Arc<Mutex<Option<String>>>,
    pub ws_rooms: Arc<AtomicU64>,
}

impl NetplayState {
    pub fn new() -> Self {
        Self {
            session: Arc::new(Mutex::new(None)),
            handles: Arc::new(Mutex::new(Vec::new())),
            shutdown_tx: Arc::new(Mutex::new(None)),
            logs: Arc::new(Mutex::new(VecDeque::new())),
            log_seq: Arc::new(AtomicU64::new(0)),
            game_port_ready: Arc::new(AtomicBool::new(false)),
            game_target: Arc::new(Mutex::new(None)),
            progress_seq: Arc::new(Mutex::new(None)),
            app_handle: Arc::new(Mutex::new(None)),
            ws_handle: Arc::new(Mutex::new(None)),
            ws_shutdown: Arc::new(Mutex::new(None)),
            ws_tls_handle: Arc::new(Mutex::new(None)),
            ws_tls_shutdown: Arc::new(Mutex::new(None)),
            ws_port: Arc::new(Mutex::new(DEFAULT_WS_PORT)),
            ws_tls_port: Arc::new(Mutex::new(DEFAULT_WS_PORT + 1)),
            ws_fingerprint: Arc::new(Mutex::new(None)),
            ws_rooms: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        *self.app_handle.lock() = Some(handle);
    }

    pub fn log(&self, msg: impl AsRef<str>) {
        *self.progress_seq.lock() = None;
        let seq = self.log_seq.fetch_add(1, Ordering::Relaxed);
        let line = format!("[{:06}] {}", seq, msg.as_ref());
        {
            let mut logs = self.logs.lock();
            logs.push_back(line.clone());
            while logs.len() > 300 {
                logs.pop_front();
            }
        }
        if let Some(handle) = self.app_handle.lock().as_ref() {
            use tauri::Emitter;
            let _ = handle.emit("netplay_log", serde_json::json!({ "seq": seq, "line": line }));
        }
        tracing::info!("netplay: {}", msg.as_ref());
    }

    pub fn log_progress(&self, msg: impl AsRef<str>) {
        let text = msg.as_ref();
        let slot = *self.progress_seq.lock();
        match slot {
            Some(seq) => {
                let prefix = format!("[{:06}] ", seq);
                let line = format!("{}{}", prefix, text);
                {
                    let mut logs = self.logs.lock();
                    match logs.iter().position(|l| l.starts_with(&prefix)) {
                        Some(index) => logs[index] = line.clone(),
                        None => logs.push_back(line.clone()),
                    }
                }
                if let Some(handle) = self.app_handle.lock().as_ref() {
                    use tauri::Emitter;
                    let _ = handle.emit(
                        "netplay_log_replace",
                        serde_json::json!({ "seq": seq, "line": line }),
                    );
                }
                tracing::debug!("netplay: {}", text);
            }
            None => {
                let seq = self.log_seq.fetch_add(1, Ordering::Relaxed);
                let line = format!("[{:06}] {}", seq, text);
                {
                    let mut logs = self.logs.lock();
                    logs.push_back(line.clone());
                    while logs.len() > 300 {
                        logs.pop_front();
                    }
                }
                *self.progress_seq.lock() = Some(seq);
                if let Some(handle) = self.app_handle.lock().as_ref() {
                    use tauri::Emitter;
                    let _ = handle.emit(
                        "netplay_log",
                        serde_json::json!({ "seq": seq, "line": line }),
                    );
                }
                tracing::info!("netplay: {}", text);
            }
        }
    }

    pub fn end_progress(&self) {
        *self.progress_seq.lock() = None;
    }

    pub fn set_phase(&self, phase: LinkPhase) {
        if let Some(session) = self.session.lock().as_mut() {
            session.phase = phase;
        }
    }

    pub fn mark_peer(&self, addr: Option<String>, relay: bool) {
        if let Some(session) = self.session.lock().as_mut() {
            session.relay = relay;
            if addr.is_some() {
                session.peer_addr = addr;
            }
            session.phase = if relay { LinkPhase::Relaying } else { LinkPhase::TunnelReady };
        }
    }

    pub fn add_handle(&self, handle: tokio::task::JoinHandle<()>) {
        self.handles.lock().push(handle);
    }

    pub fn stop_all(&self) {
        self.end_progress();
        if let Some(tx) = self.shutdown_tx.lock().take() {
            let _ = tx.send(true);
        }
        for handle in self.handles.lock().drain(..) {
            handle.abort();
        }
        self.game_port_ready.store(false, Ordering::Relaxed);
        *self.game_target.lock() = None;
        *self.session.lock() = None;
    }
}

impl Default for NetplayState {
    fn default() -> Self {
        Self::new()
    }
}

pub const DEFAULT_LOCAL_TUNNEL_PORT: u16 = 25566;
pub const DEFAULT_WS_PORT: u16 = 8765;

pub fn generate_room_code() -> String {
    use rand::Rng;
    const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::thread_rng();
    (0..8)
        .map(|_| {
            let idx = rng.gen_range(0..CHARSET.len());
            CHARSET[idx] as char
        })
        .collect()
}

pub fn get_local_id() -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let hostname = hostname::get()
        .map(|h| h.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut hasher = DefaultHasher::new();
    hostname.hash(&mut hasher);
    format!("{:08x}", hasher.finish())
}

pub fn get_local_addrs() -> Vec<String> {
    let mut addrs = Vec::new();
    for adapter in default_net::get_interfaces() {
        for ipv4 in &adapter.ipv4 {
            let addr = ipv4.addr.to_string();
            if !addr.starts_with("127.") {
                addrs.push(addr);
            }
        }
    }
    addrs
}

pub fn get_local_ipv6_addrs() -> Vec<String> {
    let mut addrs = Vec::new();
    for adapter in default_net::get_interfaces() {
        for ipv6 in &adapter.ipv6 {
            let addr = ipv6.addr.to_string();
            if !addr.starts_with("::1") && !addr.starts_with("fe80") {
                addrs.push(addr);
            }
        }
    }
    addrs
}
