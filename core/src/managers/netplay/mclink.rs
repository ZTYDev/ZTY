use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::Duration;

use base64::Engine;
use parking_lot::Mutex;
use rand::Rng;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, watch};

use super::bridge::Stream;
use super::framing::{self, PKT_CLOSE, PKT_DATA, PKT_OPEN, PKT_PUNCH};
use super::game_port::GameTarget;
use super::mqtt::MqttClient;
use super::stun;
use super::{
    LinkMode, LinkPhase, LinkRole, LinkSession, NetplayState, DEFAULT_LOCAL_TUNNEL_PORT,
};

const STUN_SERVERS: [&str; 3] = [
    "stun.miwifi.com:3478",
    "stun.qq.com:3478",
    "stun.chat.bilibili.com:3478",
];

const PUNCH_INTERVAL: Duration = Duration::from_millis(300);
const PUNCH_TIMEOUT: Duration = Duration::from_secs(8);
const RELAY_CHUNK: usize = 180_000;

type MqttRx = mpsc::UnboundedReceiver<(String, Vec<u8>)>;

struct PeerRoute {
    addr: Option<SocketAddr>,
    cid: Mutex<String>,
    direct: AtomicBool,
}

impl PeerRoute {
    fn new(addr: Option<SocketAddr>, cid: String) -> Self {
        Self {
            addr,
            cid: Mutex::new(cid),
            direct: AtomicBool::new(false),
        }
    }
}

struct StreamEntry {
    stream: Arc<Stream>,
}

pub struct MclinkTunnel {
    state: NetplayState,
    role: LinkRole,
    cid: String,
    topic: String,
    peer_name: String,
    game_target: GameTarget,
    my_ext: Option<String>,
    mqtt: MqttClient,
    mqtt_rx: Mutex<Option<MqttRx>>,
    udp: Arc<UdpSocket>,
    peers: Mutex<HashMap<SocketAddr, Arc<PeerRoute>>>,
    routes_by_cid: Mutex<HashMap<String, Arc<PeerRoute>>>,
    host_route: Mutex<Option<Arc<PeerRoute>>>,
    streams: Mutex<HashMap<u16, StreamEntry>>,
    use_relay: AtomicBool,
    sid_prefix: u16,
    sid_counter: AtomicU16,
    shutdown: watch::Receiver<bool>,
}

fn sanitize_room(room: &str) -> String {
    room.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}

fn new_cid() -> String {
    let suffix: String = (0..8)
        .map(|_| {
            let mut rng = rand::thread_rng();
            "0123456789abcdef".as_bytes()[rng.gen_range(0..16)] as char
        })
        .collect();
    format!("g{}", suffix)
}

async fn detect_stun(socket: &UdpSocket) -> Option<String> {
    let mut buf = [0u8; 2048];
    for server in STUN_SERVERS {
        let Ok(mut addrs) = tokio::net::lookup_host(server).await else {
            continue;
        };
        let Some(addr) = addrs.next() else {
            continue;
        };
        let (request, txid) = stun::build_request();
        if socket.send_to(&request, addr).await.is_err() {
            continue;
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            match tokio::time::timeout(remaining, socket.recv_from(&mut buf)).await {
                Ok(Ok((n, _))) => {
                    if let Some(mapped) = stun::parse_response(&buf[..n], &txid) {
                        return Some(format!("{}:{}", mapped.ip(), mapped.port()));
                    }
                }
                _ => break,
            }
        }
    }
    None
}

impl MclinkTunnel {
    fn own_topic(&self) -> String {
        format!("{}/g/{}", self.topic, self.cid)
    }

    fn host_topic(&self) -> String {
        format!("{}/host", self.topic)
    }

    fn alloc_sid(&self) -> u16 {
        let counter = self.sid_counter.fetch_add(1, Ordering::Relaxed) & 0xFF;
        self.sid_prefix | counter
    }

    fn route_for_addr(&self, addr: SocketAddr) -> Arc<PeerRoute> {
        if self.role == LinkRole::Guest {
            let mut host = self.host_route.lock();
            if let Some(route) = host.as_ref() {
                return route.clone();
            }
            let route = Arc::new(PeerRoute::new(Some(addr), String::new()));
            *host = Some(route.clone());
            return route;
        }
        let mut peers = self.peers.lock();
        peers
            .entry(addr)
            .or_insert_with(|| Arc::new(PeerRoute::new(Some(addr), String::new())))
            .clone()
    }

    fn route_by_cid(&self, cid: &str) -> Option<Arc<PeerRoute>> {
        if self.role == LinkRole::Guest {
            return self.host_route.lock().clone();
        }
        if cid.is_empty() {
            return None;
        }
        self.routes_by_cid.lock().get(cid).cloned()
    }

    fn direct_addr(&self, route: Option<&Arc<PeerRoute>>) -> Option<SocketAddr> {
        if self.use_relay.load(Ordering::Relaxed) {
            return None;
        }
        match self.role {
            LinkRole::Guest => {
                let fallback = self.host_route.lock().clone();
                let target = route.cloned().or(fallback)?;
                if target.direct.load(Ordering::Relaxed) {
                    target.addr
                } else {
                    None
                }
            }
            LinkRole::Host => {
                let target = route?;
                if target.direct.load(Ordering::Relaxed) {
                    target.addr
                } else {
                    None
                }
            }
        }
    }

    async fn send_frame(
        &self,
        kind: u8,
        sid: u16,
        payload: &[u8],
        route: Option<Arc<PeerRoute>>,
    ) {
        if let Some(addr) = self.direct_addr(route.as_ref()) {
            let frame = framing::pack(kind, sid, payload);
            let _ = self.udp.send_to(&frame, addr).await;
            return;
        }
        self.send_relay(kind, sid, payload, route.as_ref());
    }

    fn send_relay(&self, kind: u8, sid: u16, payload: &[u8], route: Option<&Arc<PeerRoute>>) {
        let engine = base64::engine::general_purpose::STANDARD;
        let topic = match self.role {
            LinkRole::Guest => self.host_topic(),
            LinkRole::Host => {
                let Some(route) = route else {
                    return;
                };
                let cid = route.cid.lock().clone();
                if cid.is_empty() {
                    return;
                }
                format!("{}/g/{}", self.topic, cid)
            }
        };
        if kind == PKT_DATA && payload.len() > RELAY_CHUNK {
            for chunk in payload.chunks(RELAY_CHUNK) {
                self.publish_relay(&topic, &framing::pack(kind, sid, chunk), &engine);
            }
        } else {
            self.publish_relay(&topic, &framing::pack(kind, sid, payload), &engine);
        }
    }

    fn publish_relay(
        &self,
        topic: &str,
        frame: &[u8],
        engine: &base64::engine::general_purpose::GeneralPurpose,
    ) {
        let message = json!({
            "t": "r",
            "from": self.cid,
            "d": engine.encode(frame),
        });
        self.mqtt.publish(topic, message.to_string().as_bytes());
    }

    async fn on_datagram(self: &Arc<Self>, data: &[u8], addr: SocketAddr) {
        if stun::looks_like_response(data) {
            return;
        }
        let Some((kind, sid, payload)) = framing::parse(data) else {
            return;
        };
        let route = self.route_for_addr(addr);
        if !route.direct.load(Ordering::Relaxed) {
            route.direct.store(true, Ordering::Relaxed);
            if self.role == LinkRole::Guest {
                if let Some(host) = self.host_route.lock().as_ref() {
                    host.direct.store(true, Ordering::Relaxed);
                }
            }
            self.state.log(format!("P2P 打洞成功：{}", addr));
            self.state.mark_peer(Some(addr.to_string()), false);
        }
        if kind == PKT_PUNCH {
            let frame = framing::pack(PKT_PUNCH, 0, &[]);
            let _ = self.udp.send_to(&frame, addr).await;
            return;
        }
        self.handle_frame(kind, sid, payload.to_vec(), Some(route))
            .await;
    }

    async fn on_frame_from_relay(self: &Arc<Self>, value: &Value) {
        let Some(data) = value.get("d").and_then(|v| v.as_str()) else {
            return;
        };
        let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(data) else {
            return;
        };
        let Some((kind, sid, payload)) = framing::parse(&raw) else {
            return;
        };
        let from = value.get("from").and_then(|v| v.as_str()).unwrap_or("");
        let route = self.route_by_cid(from).or_else(|| {
            if self.role == LinkRole::Host && !from.is_empty() {
                let route = Arc::new(PeerRoute::new(None, from.to_string()));
                self.routes_by_cid
                    .lock()
                    .insert(from.to_string(), route.clone());
                Some(route)
            } else {
                None
            }
        });
        self.handle_frame(kind, sid, payload.to_vec(), route).await;
    }

    async fn handle_frame(
        self: &Arc<Self>,
        kind: u8,
        sid: u16,
        payload: Vec<u8>,
        route: Option<Arc<PeerRoute>>,
    ) {
        match kind {
            PKT_OPEN => {
                if self.role == LinkRole::Host {
                    if let Some(route) = route {
                        self.host_open(sid, route).await;
                    }
                }
            }
            PKT_DATA => {
                if self.role == LinkRole::Host {
                    let stream = {
                        let mut streams = self.streams.lock();
                        let entry = streams.entry(sid).or_insert_with(|| StreamEntry {
                            stream: Stream::new(),
                        });
                        let stream = entry.stream.clone();
                        stream.write(payload);
                        stream
                    };
                    if !stream.is_attached() {
                        if let Some(route) = route {
                            self.host_open(sid, route).await;
                        }
                    }
                } else if let Some(entry) = self.streams.lock().get(&sid) {
                    entry.stream.write(payload);
                }
            }
            PKT_CLOSE => {
                if !payload.is_empty() && self.role == LinkRole::Guest {
                    self.state.log(format!(
                        "房主侧连接游戏失败：{}",
                        String::from_utf8_lossy(&payload)
                    ));
                }
                self.streams.lock().remove(&sid);
            }
            _ => {}
        }
    }

    async fn host_open(self: &Arc<Self>, sid: u16, route: Arc<PeerRoute>) {
        let stream = {
            let mut streams = self.streams.lock();
            let entry = streams.entry(sid).or_insert_with(|| StreamEntry {
                stream: Stream::new(),
            });
            if entry.stream.is_attached() || !entry.stream.begin_connect() {
                return;
            }
            entry.stream.clone()
        };
        let target = self.game_target.resolve().await;
        if !target.listening {
            let message = format!(
                "本机游戏端口 {} 未监听，请先在游戏中对局域网开放，或填写正确的专用服务器端口",
                target.port
            );
            self.state.log(message.clone());
            self.streams.lock().remove(&sid);
            self.send_frame(
                PKT_CLOSE,
                sid,
                message.as_bytes(),
                Some(route),
            )
            .await;
            return;
        }
        match TcpStream::connect(("127.0.0.1", target.port)).await {
            Ok(connection) => {
                let (mut reader, writer) = connection.into_split();
                stream.attach(writer);
                self.state.log(format!(
                    "玩家流 {} 已接入本机游戏端口 {}",
                    sid, target.port
                ));
                let tunnel = self.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    loop {
                        match reader.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                tunnel
                                    .send_frame(PKT_DATA, sid, &buf[..n], Some(route.clone()))
                                    .await
                            }
                        }
                    }
                    tunnel.send_frame(PKT_CLOSE, sid, &[], Some(route)).await;
                    tunnel.streams.lock().remove(&sid);
                });
            }
            Err(e) => {
                self.streams.lock().remove(&sid);
                self.state
                    .log(format!("接入本机游戏端口 {} 失败：{}", target.port, e));
                let message = format!("连接游戏端口失败: {}", e);
                self.send_frame(PKT_CLOSE, sid, message.as_bytes(), Some(route))
                    .await;
            }
        }
    }

    async fn on_mqtt(self: &Arc<Self>, topic: &str, payload: &[u8]) {
        let Ok(value) = serde_json::from_slice::<Value>(payload) else {
            return;
        };
        let from = value.get("from").and_then(|v| v.as_str()).unwrap_or("");
        let kind = value.get("t").and_then(|v| v.as_str()).unwrap_or("");
        if from == self.cid {
            return;
        }
        if topic == self.own_topic() {
            if kind == "r" {
                self.on_frame_from_relay(&value).await;
            }
            return;
        }
        if self.role == LinkRole::Host && topic == self.host_topic() {
            match kind {
                "join" => self.on_join(&value),
                "create" => {
                    if !from.is_empty() {
                        let reply = json!({"t":"err","msg":"该房间已由其他房主占用","from":self.cid});
                        self.mqtt.publish(
                            &format!("{}/g/{}", self.topic, from),
                            reply.to_string().as_bytes(),
                        );
                    }
                }
                "r" => self.on_frame_from_relay(&value).await,
                _ => {}
            }
        }
    }

    fn on_join(&self, value: &Value) {
        let Some(from) = value.get("from").and_then(|v| v.as_str()) else {
            return;
        };
        if from.is_empty() {
            return;
        }
        let ext = value.get("ext").and_then(|v| v.as_str()).unwrap_or("");
        let addr = ext.parse::<SocketAddr>().ok();
        let route = Arc::new(PeerRoute::new(addr, from.to_string()));
        let mut reply = json!({"t":"ok","from":self.cid});
        if let Some(ext) = self.my_ext.as_ref() {
            reply["peer"] = Value::String(ext.clone());
        }
        self.mqtt.publish(
            &format!("{}/g/{}", self.topic, from),
            reply.to_string().as_bytes(),
        );
        if let Some(addr) = addr {
            self.peers.lock().insert(addr, route.clone());
        }
        self.routes_by_cid
            .lock()
            .insert(from.to_string(), route);
        self.state.log(format!(
            "玩家加入（{}，公网 {}）",
            from,
            if ext.is_empty() { "未知" } else { ext }
        ));
        self.state.set_phase(LinkPhase::Punching);
    }

    fn punch_targets(&self) -> Vec<(Arc<PeerRoute>, SocketAddr)> {
        if self.role == LinkRole::Guest {
            let host = self.host_route.lock().clone();
            return match host {
                Some(route) => route.addr.map(|a| vec![(route, a)]).unwrap_or_default(),
                None => Vec::new(),
            };
        }
        self.peers
            .lock()
            .values()
            .filter_map(|route| route.addr.map(|addr| (route.clone(), addr)))
            .collect()
    }

    async fn punch_loop(self: Arc<Self>) {
        let mut shutdown = self.shutdown.clone();
        let mut deadline: Option<tokio::time::Instant> = None;
        let frame = framing::pack(PKT_PUNCH, 0, &[]);
        loop {
            if *shutdown.borrow() {
                return;
            }
            let targets = self.punch_targets();
            if targets.is_empty() {
                tokio::select! {
                    _ = tokio::time::sleep(PUNCH_INTERVAL) => {}
                    _ = shutdown.changed() => return,
                }
                continue;
            }
            if deadline.is_none() {
                deadline = Some(tokio::time::Instant::now() + PUNCH_TIMEOUT);
                self.state.log("开始 UDP 打洞…");
                self.state.set_phase(LinkPhase::Punching);
            }
            let pending: Vec<_> = targets
                .into_iter()
                .filter(|(route, _)| !route.direct.load(Ordering::Relaxed))
                .collect();
            if pending.is_empty() {
                self.state.log("P2P 直连已建立");
                self.state.mark_peer(None, false);
                return;
            }
            for (_, addr) in &pending {
                let _ = self.udp.send_to(&frame, *addr).await;
            }
            if tokio::time::Instant::now() >= deadline.unwrap() {
                self.use_relay.store(true, Ordering::Relaxed);
                self.state
                    .log("打洞未成功（可能为对称型 NAT），自动切换 MQTT 中继模式");
                self.state.mark_peer(None, true);
                return;
            }
            tokio::select! {
                _ = tokio::time::sleep(PUNCH_INTERVAL) => {}
                _ = shutdown.changed() => return,
            }
        }
    }

    async fn guest_stream(self: Arc<Self>, connection: TcpStream) {
        let sid = self.alloc_sid();
        let (mut reader, writer) = connection.into_split();
        let stream = Stream::new();
        stream.attach(writer);
        self.streams.lock().insert(
            sid,
            StreamEntry {
                stream,
            },
        );
        self.send_frame(PKT_OPEN, sid, b"t", None).await;
        let opener = self.clone();
        tokio::spawn(async move {
            for _ in 0..12 {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if !opener.streams.lock().contains_key(&sid) {
                    break;
                }
                opener.send_frame(PKT_OPEN, sid, b"t", None).await;
            }
        });
        self.state
            .log(format!("新连接（流 {}），已请求房主接入游戏", sid));
        let mut buf = vec![0u8; 65536];
        loop {
            match reader.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if !self.streams.lock().contains_key(&sid) {
                        break;
                    }
                    self.send_frame(PKT_DATA, sid, &buf[..n], None).await;
                }
            }
        }
        self.send_frame(PKT_CLOSE, sid, &[], None).await;
        self.streams.lock().remove(&sid);
    }

    async fn accept_loop(self: Arc<Self>, listener: TcpListener) {
        let mut shutdown = self.shutdown.clone();
        loop {
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        return;
                    }
                }
                result = listener.accept() => {
                    let Ok((connection, _)) = result else { return };
                    let tunnel = self.clone();
                    tokio::spawn(async move { tunnel.guest_stream(connection).await });
                }
            }
        }
    }

    async fn receive_loop(self: Arc<Self>, mut rx: MqttRx) {
        let mut shutdown = self.shutdown.clone();
        loop {
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        return;
                    }
                }
                message = rx.recv() => {
                    match message {
                        Some((topic, payload)) => self.on_mqtt(&topic, &payload).await,
                        None => return,
                    }
                }
            }
        }
    }

    async fn udp_loop(self: Arc<Self>) {
        let mut shutdown = self.shutdown.clone();
        let mut buf = vec![0u8; 65536];
        loop {
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        return;
                    }
                }
                result = self.udp.recv_from(&mut buf) => {
                    match result {
                        Ok((n, addr)) => {
                            let data = buf[..n].to_vec();
                            self.on_datagram(&data, addr).await;
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {
                            tokio::time::sleep(Duration::from_millis(50)).await;
                        }
                        Err(_) => return,
                    }
                }
            }
        }
    }

    pub async fn run(self: Arc<Self>, listener: Option<TcpListener>) {
        if let Some(rx) = self.mqtt_rx.lock().take() {
            let tunnel = self.clone();
            self.state.add_handle(tokio::spawn(async move {
                tunnel.receive_loop(rx).await;
            }));
        }
        let tunnel = self.clone();
        self.state.add_handle(tokio::spawn(async move { tunnel.udp_loop().await }));
        let tunnel = self.clone();
        self.state
            .add_handle(tokio::spawn(async move { tunnel.punch_loop().await }));
        if let Some(listener) = listener {
            let tunnel = self.clone();
            self.state.add_handle(tokio::spawn(async move {
                tunnel.accept_loop(listener).await;
            }));
        }
    }

    async fn guest_wait_host(&self) -> Result<String, String> {
        let mut rx = self
            .mqtt_rx
            .lock()
            .take()
            .ok_or_else(|| "MQTT 接收通道已被占用".to_string())?;
        let join = json!({
            "t": "join",
            "from": self.cid,
            "pw": "",
            "ext": self.my_ext.clone().unwrap_or_default(),
            "name": self.peer_name,
        });
        let own_topic = self.own_topic();
        for attempt in 0..3 {
            self.mqtt
                .publish(&self.host_topic(), join.to_string().as_bytes());
            let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
            loop {
                let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero() {
                    break;
                }
                match tokio::time::timeout(remaining, rx.recv()).await {
                    Ok(Some((topic, payload))) => {
                        if topic != own_topic {
                            continue;
                        }
                        let Ok(value) = serde_json::from_slice::<Value>(&payload) else {
                            continue;
                        };
                        match value.get("t").and_then(|v| v.as_str()) {
                            Some("ok") => {
                                let peer = value
                                    .get("peer")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let addr = peer.parse::<SocketAddr>().ok();
                                let from = value
                                    .get("from")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                *self.host_route.lock() =
                                    Some(Arc::new(PeerRoute::new(addr, from)));
                                *self.mqtt_rx.lock() = Some(rx);
                                return Ok(peer);
                            }
                            Some("err") => {
                                let message = value
                                    .get("msg")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("房主拒绝加入")
                                    .to_string();
                                *self.mqtt_rx.lock() = Some(rx);
                                return Err(message);
                            }
                            _ => {}
                        }
                    }
                    _ => break,
                }
            }
            self.state.log(format!(
                "未收到房主回应，重试 {}/3（请确认房主已先创建房间）",
                attempt + 1
            ));
        }
        *self.mqtt_rx.lock() = Some(rx);
        Err("等待房主超时：请确认房间号一致且房主已先开始".to_string())
    }

    async fn host_wait_conflict(&self) -> Result<(), String> {
        let mut rx = self
            .mqtt_rx
            .lock()
            .take()
            .ok_or_else(|| "MQTT 接收通道已被占用".to_string())?;
        let create = json!({
            "t": "create",
            "from": self.cid,
            "ext": self.my_ext.clone().unwrap_or_default(),
            "name": self.peer_name,
        });
        self.mqtt
            .publish(&self.host_topic(), create.to_string().as_bytes());
        let own_topic = self.own_topic();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
        let mut result = Ok(());
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            match tokio::time::timeout(remaining, rx.recv()).await {
                Ok(Some((topic, payload))) => {
                    if topic != own_topic {
                        continue;
                    }
                    let Ok(value) = serde_json::from_slice::<Value>(&payload) else {
                        continue;
                    };
                    if value.get("t").and_then(|v| v.as_str()) == Some("err") {
                        result = Err(value
                            .get("msg")
                            .and_then(|v| v.as_str())
                            .unwrap_or("房间被占用")
                            .to_string());
                        break;
                    }
                }
                _ => break,
            }
        }
        *self.mqtt_rx.lock() = Some(rx);
        result
    }
}

pub async fn start_host(
    state: NetplayState,
    mc_port: u16,
    room: String,
    peer_name: String,
    shutdown: watch::Receiver<bool>,
) -> Result<(), String> {
    if room.trim().is_empty() {
        return Err("请填写房间号".into());
    }
    if mc_port == 0 {
        return Err("请填写 Minecraft 端口".into());
    }
    let room_key = sanitize_room(&room);
    if room_key.is_empty() {
        return Err("房间号不能全为特殊字符".into());
    }
    let udp = Arc::new(
        UdpSocket::bind("0.0.0.0:0")
            .await
            .map_err(|e| format!("UDP 绑定失败: {}", e))?,
    );
    let my_ext = detect_stun(&udp).await;
    if let Some(ext) = my_ext.as_ref() {
        state.log(format!("本机公网映射：{}", ext));
    } else {
        state.log("未能通过 STUN 获取公网地址，跨网将走 MQTT 中继（仍可联机）");
    }
    let cid = new_cid();
    let (mqtt, rx) = tokio::time::timeout(
        Duration::from_secs(15),
        MqttClient::connect_public(&format!("zty-{}", cid)),
    )
    .await
    .map_err(|_| "连接公共信令服务器超时".to_string())?
    .map_err(|e| format!("连接公共信令服务器失败: {}", e))?;
    let topic = format!("mclink-p2p/{}", room_key);
    mqtt.subscribe(&format!("{}/host", topic));
    mqtt.subscribe(&format!("{}/g/{}", topic, cid));

    let tunnel = Arc::new(MclinkTunnel {
        state: state.clone(),
        role: LinkRole::Host,
        cid,
        topic,
        peer_name,
        game_target: GameTarget::new(mc_port),
        my_ext,
        mqtt,
        mqtt_rx: Mutex::new(Some(rx)),
        udp,
        peers: Mutex::new(HashMap::new()),
        routes_by_cid: Mutex::new(HashMap::new()),
        host_route: Mutex::new(None),
        streams: Mutex::new(HashMap::new()),
        use_relay: AtomicBool::new(false),
        sid_prefix: rand::thread_rng().gen_range(1..=255u16) << 8,
        sid_counter: AtomicU16::new(0),
        shutdown,
    });

    tunnel.host_wait_conflict().await?;

    *state.session.lock() = Some(LinkSession {
        role: LinkRole::Host,
        phase: LinkPhase::WaitingPeer,
        room_code: room.clone(),
        minecraft_port: mc_port,
        local_tunnel_port: mc_port,
        mode: LinkMode::Mclink,
        peer_addr: None,
        relay: false,
    });
    state.log(format!(
        "房间 {} 已创建（公共 MQTT 信令），把房间号发给好友",
        room
    ));
    let runner = tunnel.clone();
    state.add_handle(tokio::spawn(async move { runner.run(None).await }));
    Ok(())
}

pub async fn start_guest(
    state: NetplayState,
    room: String,
    local_port: u16,
    peer_name: String,
    shutdown: watch::Receiver<bool>,
) -> Result<u16, String> {
    if room.trim().is_empty() {
        return Err("请填写房间号".into());
    }
    let room_key = sanitize_room(&room);
    if room_key.is_empty() {
        return Err("房间号不能全为特殊字符".into());
    }
    let port = if local_port == 0 {
        DEFAULT_LOCAL_TUNNEL_PORT
    } else {
        local_port
    };
    let listener = TcpListener::bind(("0.0.0.0", port))
        .await
        .map_err(|e| format!("本地端口 {} 监听失败: {}", port, e))?;
    let udp = Arc::new(
        UdpSocket::bind("0.0.0.0:0")
            .await
            .map_err(|e| format!("UDP 绑定失败: {}", e))?,
    );
    let my_ext = detect_stun(&udp).await;
    if let Some(ext) = my_ext.as_ref() {
        state.log(format!("本机公网映射：{}", ext));
    } else {
        state.log("未能通过 STUN 获取公网地址，将依赖房主侧打洞或走 MQTT 中继");
    }
    let cid = new_cid();
    let (mqtt, rx) = tokio::time::timeout(
        Duration::from_secs(15),
        MqttClient::connect_public(&format!("zty-{}", cid)),
    )
    .await
    .map_err(|_| "连接公共信令服务器超时".to_string())?
    .map_err(|e| format!("连接公共信令服务器失败: {}", e))?;
    let topic = format!("mclink-p2p/{}", room_key);
    mqtt.subscribe(&format!("{}/g/{}", topic, cid));

    let tunnel = Arc::new(MclinkTunnel {
        state: state.clone(),
        role: LinkRole::Guest,
        cid,
        topic,
        peer_name,
        game_target: GameTarget::new(0),
        my_ext,
        mqtt,
        mqtt_rx: Mutex::new(Some(rx)),
        udp,
        peers: Mutex::new(HashMap::new()),
        routes_by_cid: Mutex::new(HashMap::new()),
        host_route: Mutex::new(None),
        streams: Mutex::new(HashMap::new()),
        use_relay: AtomicBool::new(false),
        sid_prefix: rand::thread_rng().gen_range(1..=255u16) << 8,
        sid_counter: AtomicU16::new(0),
        shutdown,
    });

    state.set_phase(LinkPhase::Connecting);
    let peer = tunnel.guest_wait_host().await?;
    state.log(if peer.is_empty() {
        "已加入房间（房主未暴露公网地址，将走中继）".to_string()
    } else {
        format!("已加入房间，房主公网映射：{}", peer)
    });

    *state.session.lock() = Some(LinkSession {
        role: LinkRole::Guest,
        phase: LinkPhase::Punching,
        room_code: room,
        minecraft_port: port,
        local_tunnel_port: port,
        mode: LinkMode::Mclink,
        peer_addr: if peer.is_empty() { None } else { Some(peer) },
        relay: false,
    });
    state.log(format!(
        "本地端口 0.0.0.0:{} 已监听，Minecraft 中连接 127.0.0.1:{}",
        port, port
    ));
    let runner = tunnel.clone();
    state.add_handle(tokio::spawn(async move { runner.run(Some(listener)).await }));
    Ok(port)
}
