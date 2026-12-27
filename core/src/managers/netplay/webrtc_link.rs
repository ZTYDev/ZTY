use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::Duration;

use bytes::Bytes;
use parking_lot::Mutex;
use rand::Rng;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use webrtc::api::interceptor_registry::register_default_interceptors;
use webrtc::api::media_engine::MediaEngine;
use webrtc::api::{API, APIBuilder};
use webrtc::data_channel::data_channel_message::DataChannelMessage;
use webrtc::data_channel::RTCDataChannel;
use webrtc::ice_transport::ice_candidate::{RTCIceCandidate, RTCIceCandidateInit};
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::interceptor::registry::Registry;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::peer_connection::RTCPeerConnection;

use super::bridge::Stream;
use super::framing::{self, PKT_CLOSE, PKT_DATA, PKT_OPEN};
use super::game_port::GameTarget;
use super::ws_signal::{WsSender, WsSignalClient};
use super::{LinkMode, LinkPhase, LinkRole, LinkSession, NetplayState, DEFAULT_LOCAL_TUNNEL_PORT};

const ICE_TIMEOUT: Duration = Duration::from_secs(30);
const CHANNEL_CHUNK: usize = 16 * 1024;

struct PeerLink {
    streams: Mutex<HashMap<u16, Arc<Stream>>>,
    tx: mpsc::UnboundedSender<Vec<u8>>,
    rx: Mutex<Option<mpsc::UnboundedReceiver<Vec<u8>>>>,
    connected: AtomicBool,
}

impl PeerLink {
    fn new() -> Arc<Self> {
        let (tx, rx) = mpsc::unbounded_channel();
        Arc::new(Self {
            streams: Mutex::new(HashMap::new()),
            tx,
            rx: Mutex::new(Some(rx)),
            connected: AtomicBool::new(false),
        })
    }

    fn send(&self, kind: u8, sid: u16, payload: &[u8]) {
        if kind == PKT_DATA && payload.len() > CHANNEL_CHUNK {
            for chunk in payload.chunks(CHANNEL_CHUNK) {
                let _ = self.tx.send(framing::pack(kind, sid, chunk));
            }
        } else {
            let _ = self.tx.send(framing::pack(kind, sid, payload));
        }
    }

    fn write_data(&self, sid: u16, data: &[u8]) {
        let stream = self.streams.lock().get(&sid).cloned();
        if let Some(stream) = stream {
            stream.write(data.to_vec());
        }
    }

    fn close_stream(&self, sid: u16) {
        self.streams.lock().remove(&sid);
    }
}

fn start_writer(link: &Arc<PeerLink>, dc: Arc<RTCDataChannel>) {
    if link.connected.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(mut rx) = link.rx.lock().take() else {
        return;
    };
    tokio::spawn(async move {
        while let Some(frame) = rx.recv().await {
            if dc.send(&Bytes::from(frame)).await.is_err() {
                break;
            }
        }
    });
}

fn build_api() -> anyhow::Result<API> {
    let mut media = MediaEngine::default();
    media.register_default_codecs()?;
    let mut registry = Registry::new();
    registry = register_default_interceptors(registry, &mut media)?;
    Ok(APIBuilder::new()
        .with_media_engine(media)
        .with_interceptor_registry(registry)
        .build())
}

fn ice_servers() -> Vec<RTCIceServer> {
    vec![RTCIceServer {
        urls: vec![
            "stun:stun.miwifi.com:3478".to_string(),
            "stun:stun.qq.com:3478".to_string(),
            "stun:stun.l.google.com:19302".to_string(),
        ],
        ..Default::default()
    }]
}

async fn new_pc(
    api: &API,
    sender: WsSender,
    target: Arc<Mutex<String>>,
) -> anyhow::Result<Arc<RTCPeerConnection>> {
    let config = RTCConfiguration {
        ice_servers: ice_servers(),
        ..Default::default()
    };
    let pc = Arc::new(api.new_peer_connection(config).await?);
    pc.on_ice_candidate(Box::new(move |candidate: Option<RTCIceCandidate>| {
        let sender = sender.clone();
        let target = target.clone();
        Box::pin(async move {
            let Some(candidate) = candidate else {
                return;
            };
            let Ok(init) = candidate.to_json() else {
                return;
            };
            let target = target.lock().clone();
            if target.is_empty() {
                return;
            }
            sender.send(&json!({
                "type": "ice_candidate",
                "target_id": target,
                "candidate": {
                    "candidate": init.candidate,
                    "sdpMid": init.sdp_mid,
                    "sdpMLineIndex": init.sdp_mline_index,
                },
            }));
        })
    }));
    Ok(pc)
}

fn ice_from_message(message: &Value) -> Option<RTCIceCandidateInit> {
    let candidate = message.get("candidate")?;
    if let Some(text) = candidate.as_str() {
        return Some(RTCIceCandidateInit {
            candidate: text.to_string(),
            ..Default::default()
        });
    }
    Some(RTCIceCandidateInit {
        candidate: candidate.get("candidate")?.as_str()?.to_string(),
        sdp_mid: candidate
            .get("sdpMid")
            .and_then(|v| v.as_str())
            .map(|v| v.to_string()),
        sdp_mline_index: candidate
            .get("sdpMLineIndex")
            .and_then(|v| v.as_u64())
            .map(|v| v as u16),
        username_fragment: None,
    })
}

fn message_text<'a>(message: &'a Value, key: &str) -> &'a str {
    message.get(key).and_then(|v| v.as_str()).unwrap_or("")
}

fn alloc_sid(prefix: u16, counter: &AtomicU16) -> u16 {
    prefix | (counter.fetch_add(1, Ordering::Relaxed) & 0xFF)
}

struct HostCtx {
    state: NetplayState,
    api: API,
    sender: WsSender,
    peers: Mutex<HashMap<String, Arc<PeerLink>>>,
    pcs: Mutex<HashMap<String, Arc<RTCPeerConnection>>>,
    pending_ice: Mutex<HashMap<String, Vec<RTCIceCandidateInit>>>,
    game_target: GameTarget,
}

impl HostCtx {
    fn on_frame(self: &Arc<Self>, link: &Arc<PeerLink>, data: &[u8]) {
        let Some((kind, sid, payload)) = framing::parse(data) else {
            return;
        };
        match kind {
            PKT_OPEN => self.ensure_upstream(link, sid),
            PKT_DATA => {
                let stream = {
                    let mut streams = link.streams.lock();
                    let stream = streams
                        .entry(sid)
                        .or_insert_with(Stream::new)
                        .clone();
                    stream.write(payload.to_vec());
                    stream
                };
                if !stream.is_attached() {
                    self.ensure_upstream(link, sid);
                }
            }
            PKT_CLOSE => link.close_stream(sid),
            _ => {}
        }
    }

    fn ensure_upstream(self: &Arc<Self>, link: &Arc<PeerLink>, sid: u16) {
        let stream = {
            let mut streams = link.streams.lock();
            let stream = streams.entry(sid).or_insert_with(Stream::new).clone();
            if stream.is_attached() || !stream.begin_connect() {
                return;
            }
            stream
        };
        let host = self.clone();
        let link = link.clone();
        tokio::spawn(async move { host.open_upstream(link, sid, stream).await });
    }

    async fn open_upstream(
        self: Arc<Self>,
        link: Arc<PeerLink>,
        sid: u16,
        stream: Arc<Stream>,
    ) {
        let target = self.game_target.resolve().await;
        if !target.listening {
            let message = format!(
                "本机游戏端口 {} 未监听，请先在游戏中对局域网开放，或填写正确的专用服务器端口",
                target.port
            );
            self.state.log(message.clone());
            link.close_stream(sid);
            link.send(PKT_CLOSE, sid, message.as_bytes());
            return;
        }
        match TcpStream::connect(("127.0.0.1", target.port)).await {
            Ok(connection) => {
                let (mut reader, writer) = connection.into_split();
                stream.attach(writer);
                self.state
                    .log(format!("玩家流 {} 已接入本机游戏端口 {}", sid, target.port));
                let link_writer = link.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    loop {
                        match reader.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => link_writer.send(PKT_DATA, sid, &buf[..n]),
                        }
                    }
                    link_writer.send(PKT_CLOSE, sid, &[]);
                    link_writer.close_stream(sid);
                });
            }
            Err(e) => {
                link.close_stream(sid);
                self.state
                    .log(format!("接入本机游戏端口 {} 失败：{}", target.port, e));
                link.send(PKT_CLOSE, sid, format!("连接游戏端口失败: {}", e).as_bytes());
            }
        }
    }

    fn attach_channel(self: &Arc<Self>, link: Arc<PeerLink>, dc: Arc<RTCDataChannel>) {
        let host = self.clone();
        let open_link = link.clone();
        let open_dc = dc.clone();
        dc.on_open(Box::new(move || {
            let host = host.clone();
            let link = open_link.clone();
            let dc = open_dc.clone();
            Box::pin(async move {
                start_writer(&link, dc);
                host.state.log("WebRTC 数据通道已打开");
                host.state.mark_peer(None, false);
            })
        }));
        let host = self.clone();
        let message_link = link.clone();
        dc.on_message(Box::new(move |message: DataChannelMessage| {
            let host = host.clone();
            let link = message_link.clone();
            Box::pin(async move {
                host.on_frame(&link, &message.data);
            })
        }));
    }

    async fn create_peer(self: &Arc<Self>, peer_id: String) {
        if self.peers.lock().contains_key(&peer_id) {
            return;
        }
        let target = Arc::new(Mutex::new(peer_id.clone()));
        let pc = match new_pc(&self.api, self.sender.clone(), target).await {
            Ok(pc) => pc,
            Err(e) => {
                self.state.log(format!("创建 WebRTC 连接失败：{}", e));
                return;
            }
        };
        let link = PeerLink::new();
        self.peers.lock().insert(peer_id.clone(), link.clone());
        self.pcs.lock().insert(peer_id.clone(), pc.clone());
        match pc.create_data_channel("mc", None).await {
            Ok(dc) => self.attach_channel(link, dc),
            Err(e) => {
                self.state.log(format!("创建数据通道失败：{}", e));
                return;
            }
        }
        match pc.create_offer(None).await {
            Ok(offer) => {
                if let Err(e) = pc.set_local_description(offer.clone()).await {
                    self.state.log(format!("设置本地描述失败：{}", e));
                    return;
                }
                self.sender.send(&json!({
                    "type": "offer",
                    "sdp": offer.sdp,
                    "target_id": peer_id,
                }));
            }
            Err(e) => self.state.log(format!("生成 WebRTC Offer 失败：{}", e)),
        }
    }

    async fn handle_answer(self: &Arc<Self>, message: &Value) {
        let peer_id = message_text(message, "sender_id").to_string();
        let sdp = message_text(message, "sdp").to_string();
        if peer_id.is_empty() || sdp.is_empty() {
            return;
        }
        let pc = self.pcs.lock().get(&peer_id).cloned();
        let Some(pc) = pc else {
            return;
        };
        if pc.remote_description().await.is_some() {
            return;
        }
        let Ok(answer) = RTCSessionDescription::answer(sdp) else {
            return;
        };
        if let Err(e) = pc.set_remote_description(answer).await {
            self.state.log(format!("设置远端描述失败：{}", e));
            return;
        }
        let pending = self.pending_ice.lock().remove(&peer_id).unwrap_or_default();
        for candidate in pending {
            let _ = pc.add_ice_candidate(candidate).await;
        }
        self.state.log(format!("已收到玩家 {} 的 WebRTC 应答", peer_id));
    }

    async fn handle_ice(self: &Arc<Self>, peer_id: &str, candidate: RTCIceCandidateInit) {
        let pc = self.pcs.lock().get(peer_id).cloned();
        let Some(pc) = pc else {
            return;
        };
        if pc.remote_description().await.is_some() {
            let _ = pc.add_ice_candidate(candidate).await;
        } else {
            self.pending_ice
                .lock()
                .entry(peer_id.to_string())
                .or_default()
                .push(candidate);
        }
    }
}

pub async fn start_host(
    state: NetplayState,
    mc_port: u16,
    room: String,
    peer_name: String,
    signal_url: String,
    tls_fingerprint: Option<String>,
    shutdown: watch::Receiver<bool>,
) -> Result<(), String> {
    if room.trim().is_empty() {
        return Err("请填写房间号".into());
    }
    if mc_port == 0 {
        return Err("请填写 Minecraft 端口".into());
    }
    if !signal_url.starts_with("ws://") && !signal_url.starts_with("wss://") {
        return Err("WebRTC 模式需要 WebSocket 信令服务器地址（ws:// 或 wss://）".into());
    }
    let mut client = WsSignalClient::connect(
        &signal_url,
        room.trim(),
        &peer_name,
        tls_fingerprint.as_deref(),
    )
    .await
    .map_err(|e| format!("连接信令服务器失败: {}", e))?;
    let api = build_api().map_err(|e| format!("初始化 WebRTC 失败: {}", e))?;
    let sender = client.sender();

    let ctx = Arc::new(HostCtx {
        state: state.clone(),
        api,
        sender,
        peers: Mutex::new(HashMap::new()),
        pcs: Mutex::new(HashMap::new()),
        pending_ice: Mutex::new(HashMap::new()),
        game_target: GameTarget::new(mc_port),
    });

    *state.session.lock() = Some(LinkSession {
        role: LinkRole::Host,
        phase: LinkPhase::WaitingPeer,
        room_code: room.clone(),
        minecraft_port: mc_port,
        local_tunnel_port: mc_port,
        mode: LinkMode::Webrtc,
        peer_addr: None,
        relay: false,
    });
    state.log(format!(
        "房间 {} 已创建（WebRTC 信令 {}），等待玩家加入",
        room, signal_url
    ));

    let mut shutdown_loop = shutdown.clone();
    state.add_handle(tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown_loop.changed() => {
                    if *shutdown_loop.borrow() {
                        return;
                    }
                }
                message = client.next(Duration::from_secs(1)) => {
                    let Some(message) = message else { continue };
                    let kind = message.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    match kind {
                        "existing_peers" => {
                            if let Some(peers) = message.get("peers").and_then(|v| v.as_array()) {
                                for peer in peers {
                                    let id = peer.get("client_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                    if !id.is_empty() {
                                        ctx.create_peer(id).await;
                                    }
                                }
                            }
                        }
                        "user_joined" => {
                            let id = message_text(&message, "client_id").to_string();
                            if !id.is_empty() {
                                ctx.state.log(format!("玩家 {} 加入，正在建立 WebRTC 连接", id));
                                ctx.create_peer(id).await;
                            }
                        }
                        "answer" => ctx.handle_answer(&message).await,
                        "ice_candidate" => {
                            let peer_id = message_text(&message, "sender_id").to_string();
                            if let Some(candidate) = ice_from_message(&message) {
                                ctx.handle_ice(&peer_id, candidate).await;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }));
    Ok(())
}

struct GuestCtx {
    state: NetplayState,
    link: Arc<PeerLink>,
    pc: Arc<RTCPeerConnection>,
    pending_ice: Mutex<Vec<RTCIceCandidateInit>>,
    sid_prefix: u16,
    sid_counter: AtomicU16,
}

impl GuestCtx {
    fn on_frame(self: &Arc<Self>, data: &[u8]) {
        let Some((kind, sid, payload)) = framing::parse(data) else {
            return;
        };
        match kind {
            PKT_DATA => self.link.write_data(sid, payload),
            PKT_CLOSE => {
                if !payload.is_empty() {
                    self.state.log(format!(
                        "房主侧连接游戏失败：{}",
                        String::from_utf8_lossy(payload)
                    ));
                }
                self.link.close_stream(sid);
            }
            _ => {}
        }
    }

    async fn accept_loop(self: Arc<Self>, listener: TcpListener, mut shutdown: watch::Receiver<bool>) {
        loop {
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        return;
                    }
                }
                result = listener.accept() => {
                    let Ok((connection, _)) = result else { return };
                    let guest = self.clone();
                    tokio::spawn(async move {
                        let sid = alloc_sid(guest.sid_prefix, &guest.sid_counter);
                        let (mut reader, writer) = connection.into_split();
                        let stream = Stream::new();
                        stream.attach(writer);
                        guest.link.streams.lock().insert(sid, stream);
                        guest.link.send(PKT_OPEN, sid, b"t");
                        let opener = guest.clone();
                        tokio::spawn(async move {
                            for _ in 0..12 {
                                tokio::time::sleep(Duration::from_millis(500)).await;
                                if !opener.link.streams.lock().contains_key(&sid) {
                                    break;
                                }
                                opener.link.send(PKT_OPEN, sid, b"t");
                            }
                        });
                        guest.state.log(format!("新连接（流 {}），已请求房主接入游戏", sid));
                        let mut buf = vec![0u8; 65536];
                        loop {
                            match reader.read(&mut buf).await {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    if !guest.link.streams.lock().contains_key(&sid) {
                                        break;
                                    }
                                    guest.link.send(PKT_DATA, sid, &buf[..n]);
                                }
                            }
                        }
                        guest.link.send(PKT_CLOSE, sid, &[]);
                        guest.link.close_stream(sid);
                    });
                }
            }
        }
    }
}

pub async fn start_guest(
    state: NetplayState,
    room: String,
    local_port: u16,
    peer_name: String,
    signal_url: String,
    tls_fingerprint: Option<String>,
    shutdown: watch::Receiver<bool>,
) -> Result<u16, String> {
    if room.trim().is_empty() {
        return Err("请填写房间号".into());
    }
    if !signal_url.starts_with("ws://") && !signal_url.starts_with("wss://") {
        return Err("WebRTC 模式需要 WebSocket 信令服务器地址（ws:// 或 wss://）".into());
    }
    let port = if local_port == 0 {
        DEFAULT_LOCAL_TUNNEL_PORT
    } else {
        local_port
    };
    let listener = TcpListener::bind(("0.0.0.0", port))
        .await
        .map_err(|e| format!("本地端口 {} 监听失败: {}", port, e))?;
    let mut client = WsSignalClient::connect(
        &signal_url,
        room.trim(),
        &peer_name,
        tls_fingerprint.as_deref(),
    )
    .await
    .map_err(|e| format!("连接信令服务器失败: {}", e))?;
    let api = build_api().map_err(|e| format!("初始化 WebRTC 失败: {}", e))?;
    let sender = client.sender();
    let target = Arc::new(Mutex::new(String::new()));
    let pc = new_pc(&api, sender.clone(), target.clone())
        .await
        .map_err(|e| format!("创建 WebRTC 连接失败: {}", e))?;
    let link = PeerLink::new();

    let guest = Arc::new(GuestCtx {
        state: state.clone(),
        link: link.clone(),
        pc: pc.clone(),
        pending_ice: Mutex::new(Vec::new()),
        sid_prefix: rand::thread_rng().gen_range(1..=255u16) << 8,
        sid_counter: AtomicU16::new(0),
    });

    {
        let guest_arc = guest.clone();
        pc.on_data_channel(Box::new(move |dc: Arc<RTCDataChannel>| {
            let open_guest = guest_arc.clone();
            let dc_open = dc.clone();
            dc.on_open(Box::new(move || {
                let guest = open_guest.clone();
                let dc = dc_open.clone();
                Box::pin(async move {
                    start_writer(&guest.link, dc);
                    guest.state.log("WebRTC 数据通道已打开");
                    guest.state.mark_peer(None, false);
                })
            }));
            let msg_guest = guest_arc.clone();
            dc.on_message(Box::new(move |message: DataChannelMessage| {
                let guest = msg_guest.clone();
                Box::pin(async move {
                    guest.on_frame(&message.data);
                })
            }));
            Box::pin(async {})
        }));
    }

    *state.session.lock() = Some(LinkSession {
        role: LinkRole::Guest,
        phase: LinkPhase::Connecting,
        room_code: room.clone(),
        minecraft_port: port,
        local_tunnel_port: port,
        mode: LinkMode::Webrtc,
        peer_addr: None,
        relay: false,
    });
    state.log(format!(
        "本地端口 0.0.0.0:{} 已监听，正在等待房主 WebRTC Offer（{}）",
        port, signal_url
    ));

    let accept_ctx = guest.clone();
    let accept_shutdown = shutdown.clone();
    state.add_handle(tokio::spawn(async move {
        accept_ctx.accept_loop(listener, accept_shutdown).await;
    }));

    let timeout_state = state.clone();
    let timeout_link = link.clone();
    state.add_handle(tokio::spawn(async move {
        tokio::time::sleep(ICE_TIMEOUT).await;
        if !timeout_link.connected.load(Ordering::SeqCst) {
            timeout_state.log("WebRTC 连接超时（ICE 未打通），请改用 MCLink 模式（支持中继兜底）");
            timeout_state.set_phase(LinkPhase::Failed("WebRTC 连接超时".into()));
        }
    }));

    let mut shutdown_loop = shutdown.clone();
    let loop_state = state.clone();
    state.add_handle(tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown_loop.changed() => {
                    if *shutdown_loop.borrow() {
                        return;
                    }
                }
                message = client.next(Duration::from_secs(1)) => {
                    let Some(message) = message else { continue };
                    let kind = message.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    match kind {
                        "offer" => {
                            let host_id = message_text(&message, "sender_id").to_string();
                            let sdp = message_text(&message, "sdp").to_string();
                            if host_id.is_empty() || sdp.is_empty() {
                                continue;
                            }
                            *target.lock() = host_id.clone();
                            let Ok(offer) = RTCSessionDescription::offer(sdp) else {
                                continue;
                            };
                            if let Err(e) = pc.set_remote_description(offer).await {
                                loop_state.log(format!("设置远端 Offer 失败：{}", e));
                                continue;
                            }
                            let pending = std::mem::take(&mut *guest.pending_ice.lock());
                            for candidate in pending {
                                let _ = pc.add_ice_candidate(candidate).await;
                            }
                            match pc.create_answer(None).await {
                                Ok(answer) => {
                                    if let Err(e) = pc.set_local_description(answer.clone()).await {
                                        loop_state.log(format!("设置本地应答失败：{}", e));
                                        continue;
                                    }
                                    sender.send(&json!({
                                        "type": "answer",
                                        "sdp": answer.sdp,
                                        "target_id": host_id,
                                    }));
                                    loop_state.log("已收到房主 Offer，正在建立 WebRTC 连接");
                                }
                                Err(e) => loop_state.log(format!("生成 WebRTC 应答失败：{}", e)),
                            }
                        }
                        "ice_candidate" => {
                            if let Some(candidate) = ice_from_message(&message) {
                                if pc.remote_description().await.is_some() {
                                    let _ = pc.add_ice_candidate(candidate).await;
                                } else {
                                    guest.pending_ice.lock().push(candidate);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }));

    Ok(port)
}
