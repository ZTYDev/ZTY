//! 信令模块：WebSocket 信令服务器 + 客户端
//! 用于局域网/直连场景下的地址交换和 NAT 检测
//! 信令服务器绑定 [::] 双栈
//! NAT 探测使用独立 UDP socket（不再复用 WebSocket 连接）
//!
//! 模块分区:
//!   - [公共类型] SignalMsg, verify_server_signature
//!   - [服务器端] ServerState, ClientRecord, start_signaling_server,
//!                run_nat_udp_probe, handle_signaling_client, handle_signal_message
//!   - [客户端]   SignalClient

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ed25519_dalek::{SigningKey, VerifyingKey, Signer, Verifier, Signature};
use futures_util::{SinkExt, StreamExt};
use base64::Engine;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::watch;
use tokio_tungstenite::{tungstenite, WebSocketStream};
use tungstenite::Message;

use super::NatType;

// ======================== 公共类型 ========================

/// 信令消息（JSON 格式，通过 WebSocket 传输）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd")]
pub enum SignalMsg {
    /// 服务器公钥（连接建立后服务器首先发送）
    ServerKey {
        /// Ed25519 验证公钥 (base64 编码)
        public_key: String,
    },
    /// 注册到信令服务器
    Register {
        id: String,
        name: String,
        mc_port: u16,
        room_code: String,
        local_addrs: Vec<String>,
        ipv6_addrs: Vec<String>,
        /// Bug-021 修复: 客户端自报的 NAT 类型, 替代之前服务器硬编码 "Unknown"
        nat_type: String,
    },
    /// 注册确认 - 告知客户端被观察到的地址
    RegisterAck {
        observed_addr: String,
        /// 服务器签名（base64 编码，对 observed_addr 签名）
        signature: Option<String>,
    },
    /// Bug-021 修复: 更新 NAT 类型（注册后检测到 NAT 类型时发送）
    UpdateNatType {
        id: String,
        nat_type: String,
    },
    /// NAT 探测请求（独立 UDP，通过信令通知对方）
    UdpNatProbe {
        id: String,
        probe_seq: u32,
        udp_port: u16,
    },
    /// NAT 探测响应
    UdpNatProbeResp {
        observed_addr: String,
        probe_seq: u32,
        /// 服务器签名
        signature: Option<String>,
        /// NP-16 修复: 数据来源标记 ("udp" 或 "ws")
        source: String,
    },
    /// 打洞请求
    PunchReq {
        from_id: String,
        room_code: String,
        from_addr: String,
        from_local: String,
        nat_type: String,
        nonce_prefix: String,
    },
    /// 打洞确认
    PunchAck {
        from_id: String,
        to_id: String,
        addr: String,
        local_addr: String,
        nat_type: String,
        nonce_prefix: String,
        /// 服务器签名
        signature: Option<String>,
    },
    /// 心跳
    Ping,
    /// 心跳回复
    Pong,
    /// 错误
    Error {
        message: String,
    },
}

// ======================== 服务器端 ========================

/// 服务器端的客户端注册记录
#[derive(Debug, Clone)]
struct ClientRecord {
    name: String,
    mc_port: u16,
    observed_addr: String,
    local_addrs: Vec<String>,
    ipv6_addrs: Vec<String>,
    room_code: Option<String>,
    /// 注册时间戳（UNIX 秒数）
    registered_at_secs: u64,
    /// Bug-021 修复: 客户端自报的 NAT 类型, 用于 PunchAck 中返回给请求方
    nat_type: super::NatType,
}

/// 服务器端状态
struct ServerState {
    clients: HashMap<String, ClientRecord>,
    rooms: HashMap<String, String>,
    /// NAT UDP 探测记录: id -> [观察到的地址列表]
    nat_probes: HashMap<String, Vec<(u32, String)>>,
    /// Ed25519 签名密钥（服务器启动时生成）
    signing_key: SigningKey,
}

impl ServerState {
    fn new() -> Self {
        let mut rng = rand::thread_rng();
        let signing_key = SigningKey::generate(&mut rng);
        Self {
            clients: HashMap::new(),
            rooms: HashMap::new(),
            nat_probes: HashMap::new(),
            signing_key,
        }
    }

    /// 对消息内容签名，返回 base64 编码的签名
    fn sign_message(&self, data: &[u8]) -> String {
        let signature = self.signing_key.sign(data);
        base64::engine::general_purpose::STANDARD.encode(signature.to_bytes())
    }
}

// ======================== 签名验证 ========================

/// 验证服务器签名
/// `public_key_b64` - base64 编码的 Ed25519 验证公钥
/// `data` - 原始数据
/// `signature_b64` - base64 编码的签名
pub fn verify_server_signature(
    public_key_b64: &str,
    data: &[u8],
    signature_b64: &str,
) -> anyhow::Result<()> {
    let pk_bytes = base64::engine::general_purpose::STANDARD.decode(public_key_b64)?;
    let pk_array: [u8; 32] = pk_bytes.try_into().map_err(|_| anyhow::anyhow!("公钥长度错误 (期望 32 字节)"))?;
    let verifying_key = VerifyingKey::from_bytes(&pk_array)?;
    let sig_bytes = base64::engine::general_purpose::STANDARD.decode(signature_b64)?;
    let sig_array: [u8; 64] = sig_bytes.try_into().map_err(|_| anyhow::anyhow!("签名长度错误 (期望 64 字节)"))?;
    let signature = Signature::from_bytes(&sig_array);
    verifying_key.verify(data, &signature)?;
    Ok(())
}

// ======================== 信令服务器 ========================

/// 启动信令服务器（房主端调用）
/// 绑定 [::] 双栈，同时支持 IPv4 和 IPv6
///
/// Bug-021 修复: 新增 `host_nat_type` 参数, 房主自报 NAT 类型,
/// 替代 PunchAck 中硬编码的 "Unknown".
pub async fn start_signaling_server(
    port: u16,
    host_id: String,
    host_name: String,
    host_mc_port: u16,
    room_code: String,
    host_nat_type: super::NatType,
    mut shutdown_rx: watch::Receiver<bool>,
) -> anyhow::Result<u16> {
    // 绑定双栈 [::]
    let addr = format!("[::]:{}", port);
    let listener = TcpListener::bind(&addr).await?;
    let actual_port = listener.local_addr()?.port();
    tracing::info!("信令服务器启动: 双栈绑定 [::]:{}", actual_port);

    let server_state = Arc::new(Mutex::new(ServerState::new()));

    // 预注册房主自己
    {
        let mut state = server_state.lock();
        state.clients.insert(
            host_id.clone(),
            ClientRecord {
                name: host_name,
                mc_port: host_mc_port,
                observed_addr: String::new(),
                local_addrs: super::get_local_addrs(),
                ipv6_addrs: super::get_local_ipv6_addrs(),
                room_code: Some(room_code.clone()),
                registered_at_secs: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
                nat_type: host_nat_type,
            },
        );
        state.rooms.insert(room_code, host_id);
    }

    // 启动 UDP NAT 探测服务（使用 std::thread 避免 Send 约束）
    // Bug N-05 修复(方案B): 传入 shutdown_rx 使探测线程能响应关闭信号,
    // 并保留 JoinHandle 以便在关闭时等待线程退出, 避免线程泄漏.
    let udp_port = actual_port + 1;
    let udp_state = server_state.clone();
    let udp_shutdown_rx = shutdown_rx.clone();
    let udp_handle: std::thread::JoinHandle<()> = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("创建 UDP 运行时失败");
        rt.block_on(async move {
            if let Err(e) = run_nat_udp_probe(udp_port, udp_state, udp_shutdown_rx).await {
                tracing::warn!("UDP NAT 探测服务错误: {}", e);
            }
        });
    });

    // 清理定时器
    let cleanup_state = server_state.clone();
    let cleanup_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            let mut state = cleanup_state.lock();
            let now_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let timeout_secs: u64 = 120;
            let host_ids: Vec<String> = state.rooms.values().cloned().collect();
            state.clients.retain(|id, record| {
                if host_ids.iter().any(|h| h == id) {
                    return true;
                }
                now_secs.saturating_sub(record.registered_at_secs) < timeout_secs
            });
            let active_ids: Vec<String> = state.clients.keys().cloned().collect();
            // NP-08 修复: 清理房间映射, 移除房主已断开的房间, 避免内存泄漏
            state.rooms.retain(|_room_code, host_id| active_ids.contains(host_id));
            state.nat_probes.retain(|id, _| active_ids.contains(id));
        }
    });

    // 接受连接
    loop {
        tokio::select! {
            accept_result = listener.accept() => {
                match accept_result {
                    Ok((stream, peer_addr)) => {
                        tracing::info!("信令客户端连接: {}", peer_addr);
                        let state = server_state.clone();
                        tokio::spawn(handle_signaling_client(stream, state));
                    }
                    Err(e) => {
                        tracing::error!("信令服务器接受连接失败: {}", e);
                    }
                }
            }
            _ = shutdown_rx.changed() => {
                tracing::info!("信令服务器收到关闭信号");
                cleanup_handle.abort();
                // Bug N-05 修复(方案B): 等待 UDP NAT 探测线程退出, 设置 5 秒超时
                // 使用 spawn_blocking 包装阻塞的 join(), 避免阻塞 tokio 运行时
                // 超时后记录警告并放弃等待, 避免线程泄漏
                match tokio::time::timeout(
                    Duration::from_secs(5),
                    tokio::task::spawn_blocking(move || udp_handle.join()),
                ).await {
                    Ok(Ok(Ok(()))) => tracing::info!("UDP NAT 探测线程已正常退出"),
                    Ok(Ok(Err(e))) => tracing::warn!("UDP NAT 探测线程 join 失败: {:?}", e),
                    Ok(Err(e)) => tracing::warn!("UDP NAT 探测线程 join 任务失败: {}", e),
                    Err(_) => tracing::warn!("UDP NAT 探测线程退出超时 (5s), 可能存在泄漏"),
                }
                break;
            }
        }
    }

    Ok(actual_port)
}

/// UDP NAT 探测服务
/// 在独立 UDP 端口上监听，记录观察到的客户端地址
/// Bug N-05 修复(方案B): 接受 shutdown_rx 参数, 使用 tokio::select! 响应关闭信号,
/// 避免 disconnect 时探测线程持续运行导致泄漏.
async fn run_nat_udp_probe(
    port: u16,
    state: Arc<Mutex<ServerState>>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let addr = format!("[::]:{}", port);
    let socket = UdpSocket::bind(&addr).await?;
    tracing::info!("UDP NAT 探测服务启动: {}", addr);

    let mut buf = [0u8; 256];
    loop {
        tokio::select! {
            // 响应关闭信号
            _ = shutdown_rx.changed() => {
                tracing::info!("UDP NAT 探测服务收到关闭信号, 退出");
                break;
            }
            // 接收 UDP 数据
            recv_result = socket.recv_from(&mut buf) => {
                match recv_result {
                    Ok((len, from_addr)) => {
                        // 探测消息格式: "NAT_PROBE:<id>:<seq>"
                        let msg = String::from_utf8_lossy(&buf[..len]);
                        if let Some(rest) = msg.strip_prefix("NAT_PROBE:") {
                            let parts: Vec<&str> = rest.split(':').collect();
                            if parts.len() >= 2 {
                                let id = parts[0].to_string();
                                let seq: u32 = parts[1].parse().unwrap_or(0);

                                let mut s = state.lock();
                                let probes = s.nat_probes.entry(id).or_insert_with(Vec::new);
                                probes.push((seq, from_addr.to_string()));
                                drop(s);

                                // 回复观察到的地址
                                let resp = format!("NAT_PROBE_ACK:{}:{}:{}", parts[0], seq, from_addr);
                                let _ = socket.send_to(resp.as_bytes(), from_addr).await;
                            }
                        }
                    }
                    Err(e) => {
                        tracing::debug!("UDP NAT 探测接收错误: {}", e);
                    }
                }
            }
        }
    }
    tracing::info!("UDP NAT 探测服务已退出");
    Ok(())
}

/// 处理单个信令客户端连接
async fn handle_signaling_client(
    stream: TcpStream,
    state: Arc<Mutex<ServerState>>,
) {
    let peer_addr = match stream.peer_addr() {
        Ok(a) => a.to_string(),
        Err(_) => "unknown".to_string(),
    };

    let ws_stream = match tokio_tungstenite::accept_async(stream).await {
        Ok(ws) => ws,
        Err(e) => {
            tracing::warn!("WebSocket 握手失败 ({}): {}", peer_addr, e);
            return;
        }
    };

    let (mut ws_sender, mut ws_receiver) = ws_stream.split();
    let observed_addr = peer_addr.clone();
    let client_id = Arc::new(Mutex::new(String::new()));

    // 首先发送服务器公钥
    {
        let public_key_b64 = {
            let s = state.lock();
            base64::engine::general_purpose::STANDARD.encode(
                s.signing_key.verifying_key().to_bytes()
            )
        };
        let key_msg = SignalMsg::ServerKey { public_key: public_key_b64 };
        let json = serde_json::to_string(&key_msg).unwrap_or_default();
        if ws_sender.send(Message::Text(json)).await.is_err() {
            return;
        }
    }

    while let Some(msg_result) = ws_receiver.next().await {
        match msg_result {
            Ok(Message::Text(text)) => {
                let signal_msg: SignalMsg = match serde_json::from_str(&text) {
                    Ok(m) => m,
                    Err(e) => {
                        tracing::warn!("信令消息解析失败: {}", e);
                        let _ = ws_sender
                            .send(Message::Text(
                                serde_json::to_string(&SignalMsg::Error {
                                    message: format!("消息格式错误: {}", e),
                                })
                                .unwrap_or_default(),
                            ))
                            .await;
                        continue;
                    }
                };

                // NP-16 修复: UdpNatProbe 需要异步等待 UDP 探测包到达
                let response = if let SignalMsg::UdpNatProbe { id, probe_seq, udp_port: _ } = &signal_msg {
                    Some(handle_udp_nat_probe_with_wait(&state, id.clone(), *probe_seq, observed_addr.to_string()).await)
                } else {
                    handle_signal_message(signal_msg, &state, &observed_addr, &client_id)
                };
                match response {
                    Some(msg) => {
                        let json = serde_json::to_string(&msg).unwrap_or_default();
                        if ws_sender.send(Message::Text(json)).await.is_err() {
                            break;
                        }
                    }
                    None => {}
                }
            }
            Ok(Message::Ping(data)) => {
                let _ = ws_sender.send(Message::Pong(data)).await;
            }
            Ok(Message::Close(_)) => {
                tracing::info!("信令客户端断开: {}", peer_addr);
                break;
            }
            Err(e) => {
                tracing::warn!("信令 WebSocket 错误: {}", e);
                break;
            }
            _ => {}
        }
    }

    // 清理
    let id = client_id.lock().clone();
    if !id.is_empty() {
        let mut state = state.lock();
        state.clients.remove(&id);
        state.nat_probes.remove(&id);
        tracing::info!("客户端 {} 已从信令服务器注销", id);
    }
}

/// NP-16 修复: 异步处理 UdpNatProbe, 设置 2 秒等待窗口
///
/// WebSocket 消息通常比 UDP 探测包更快到达, 直接在 WebSocket 消息到达时查询
/// nat_probes 往往找不到 UDP 结果, 导致回退到 WebSocket 观察地址 (不准确).
/// 本函数在 2 秒窗口内以 100ms 间隔轮询 nat_probes, 优先使用 UDP 观察地址.
async fn handle_udp_nat_probe_with_wait(
    state: &Arc<Mutex<ServerState>>,
    id: String,
    probe_seq: u32,
    ws_observed_addr: String,
) -> SignalMsg {
    let wait_deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    let poll_interval = Duration::from_millis(100);

    loop {
        // 检查 nat_probes 中是否已有该探测序列的结果
        let udp_observed = {
            let s = state.lock();
            s.nat_probes.get(&id)
                .and_then(|probes| probes.iter().find(|(seq, _)| *seq == probe_seq))
                .map(|(_, addr)| addr.clone())
        };

        if let Some(udp_addr) = udp_observed {
            tracing::info!("NAT 探测 #{}: 使用 UDP 观察地址 {}", probe_seq, udp_addr);
            let signature = {
                let s = state.lock();
                Some(s.sign_message(udp_addr.as_bytes()))
            };
            return SignalMsg::UdpNatProbeResp {
                observed_addr: udp_addr,
                probe_seq,
                signature,
                source: "udp".into(),
            };
        }

        // 未找到, 检查是否超时
        let now = tokio::time::Instant::now();
        if now >= wait_deadline {
            // 超时, 回退到 WebSocket 观察地址
            tracing::warn!("NAT 探测 #{}: UDP 未到达, 回退到 WebSocket 地址 {}", probe_seq, ws_observed_addr);
            let signature = {
                let s = state.lock();
                Some(s.sign_message(ws_observed_addr.as_bytes()))
            };
            return SignalMsg::UdpNatProbeResp {
                observed_addr: ws_observed_addr,
                probe_seq,
                signature,
                source: "ws".into(),
            };
        }

        // 等待下一次轮询
        tokio::time::sleep(poll_interval).await;
    }
}

/// 处理一条信令消息
fn handle_signal_message(
    msg: SignalMsg,
    state: &Arc<Mutex<ServerState>>,
    observed_addr: &str,
    client_id: &Arc<Mutex<String>>,
) -> Option<SignalMsg> {
    match msg {
        SignalMsg::Register {
            id,
            name,
            mc_port,
            room_code,
            local_addrs,
            ipv6_addrs,
            nat_type,
        } => {
            *client_id.lock() = id.clone();
            let parsed_nat = parse_nat_type(&nat_type);
            let mut s = state.lock();
            s.clients.insert(
                id.clone(),
                ClientRecord {
                    name,
                    mc_port,
                    observed_addr: observed_addr.to_string(),
                    local_addrs,
                    ipv6_addrs,
                    room_code: if room_code.is_empty() { None } else { Some(room_code) },
                    registered_at_secs: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                    nat_type: parsed_nat,
                },
            );
            tracing::info!("客户端注册: 观察地址={}, nat_type={}", observed_addr, nat_type);
            let signature = Some(s.sign_message(observed_addr.as_bytes()));
            Some(SignalMsg::RegisterAck {
                observed_addr: observed_addr.to_string(),
                signature,
            })
        }

        SignalMsg::UpdateNatType { id, nat_type } => {
            let parsed_nat = parse_nat_type(&nat_type);
            let mut s = state.lock();
            if let Some(record) = s.clients.get_mut(&id) {
                record.nat_type = parsed_nat;
                tracing::info!("客户端 {} 更新 NAT 类型: {}", id, nat_type);
                Some(SignalMsg::Pong)
            } else {
                Some(SignalMsg::Error { message: "未注册的客户端无法更新 NAT 类型".into() })
            }
        }

        SignalMsg::UdpNatProbe { .. } => {
            // NP-16 修复: UdpNatProbe 改由异步路径 handle_udp_nat_probe_with_wait 处理,
            // 此同步分支不应被调用. 若意外到达, 返回 None.
            tracing::warn!("UdpNatProbe 应由异步路径处理, 此分支不应被调用");
            None
        }

        SignalMsg::PunchReq {
            from_id,
            room_code,
            from_addr: _,
            from_local: _,
            nat_type: _,
            nonce_prefix,
        } => {
            let s = state.lock();
            let host_id = match s.rooms.get(&room_code) {
                Some(hid) => hid.clone(),
                None => return Some(SignalMsg::Error { message: "房间不存在".into() }),
            };

            let host_record = match s.clients.get(&host_id) {
                Some(r) => r.clone(),
                None => return Some(SignalMsg::Error { message: "房主不在线".into() }),
            };

            let addr = host_record.observed_addr.clone();
            // Bug-021 修复: 返回房主自报的 NAT 类型, 而非硬编码 "Unknown"
            let host_nat_type = host_record.nat_type.to_string();
            // 签名内容: addr + local_addr + nonce_prefix
            let sign_data = format!("{}:{}:{}", addr, host_record.local_addrs.first().cloned().unwrap_or_default(), nonce_prefix);
            let signature = Some(s.sign_message(sign_data.as_bytes()));
            Some(SignalMsg::PunchAck {
                from_id: host_id,
                to_id: from_id,
                addr,
                local_addr: host_record.local_addrs.first().cloned().unwrap_or_default(),
                nat_type: host_nat_type,
                nonce_prefix,
                signature,
            })
        }

        SignalMsg::PunchAck { .. } => None,
        SignalMsg::ServerKey { .. } => None,

        SignalMsg::Ping => Some(SignalMsg::Pong),

        _ => Some(SignalMsg::Error { message: "未知命令".into() }),
    }
}

// ======================== 客户端 ========================

/// 信令客户端 - 连接到房主的信令服务器
pub struct SignalClient {
    ws_sender: futures_util::stream::SplitSink<
        WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>,
        Message,
    >,
    ws_receiver: futures_util::stream::SplitStream<
        WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>,
    >,
    /// 服务器 Ed25519 验证公钥（base64 编码）
    server_public_key: Option<String>,
}

impl SignalClient {
    /// 连接到信令服务器
    pub async fn connect(signal_addr: &str) -> anyhow::Result<Self> {
        let url = format!("ws://{}", signal_addr);
        let (ws_stream, _) = tokio_tungstenite::connect_async(&url).await?;
        let (ws_sender, ws_receiver) = ws_stream.split();
        Ok(Self {
            ws_sender,
            ws_receiver,
            server_public_key: None,
        })
    }

    /// 注册到信令服务器
    ///
    /// Bug-021 修复: 新增 `nat_type` 参数, 将客户端自报的 NAT 类型
    /// 传给服务器, 用于 PunchAck 响应.
    pub async fn register(
        &mut self,
        id: &str,
        name: &str,
        mc_port: u16,
        room_code: &str,
        local_addrs: &[String],
        ipv6_addrs: &[String],
        nat_type: &NatType,
    ) -> anyhow::Result<String> {
        let msg = SignalMsg::Register {
            id: id.to_string(),
            name: name.to_string(),
            mc_port,
            room_code: room_code.to_string(),
            local_addrs: local_addrs.to_vec(),
            ipv6_addrs: ipv6_addrs.to_vec(),
            nat_type: nat_type.to_string(),
        };
        self.send_msg(&msg).await?;

        let resp = self.recv_msg().await?;
        match resp {
            SignalMsg::RegisterAck { observed_addr, .. } => Ok(observed_addr),
            SignalMsg::Error { message } => Err(anyhow::anyhow!("注册失败: {}", message)),
            other => Err(anyhow::anyhow!("期望 RegisterAck, 收到: {:?}", other)),
        }
    }

    /// Bug-021 修复: 注册后更新 NAT 类型
    /// 当客户端通过 STUN/UDP 探测检测到自身 NAT 类型后调用此方法
    pub async fn update_nat_type(
        &mut self,
        id: &str,
        nat_type: &NatType,
    ) -> anyhow::Result<()> {
        let msg = SignalMsg::UpdateNatType {
            id: id.to_string(),
            nat_type: nat_type.to_string(),
        };
        self.send_msg(&msg).await?;
        // 等待 Pong 确认
        let resp = self.recv_msg().await?;
        match resp {
            SignalMsg::Pong => Ok(()),
            SignalMsg::Error { message } => Err(anyhow::anyhow!("更新 NAT 类型失败: {}", message)),
            _ => Ok(()),
        }
    }

    /// 发送打洞请求
    pub async fn punch_request(
        &mut self,
        from_id: &str,
        room_code: &str,
        from_addr: &str,
        from_local: &str,
        nat_type: &NatType,
        nonce_prefix: &str,
    ) -> anyhow::Result<(String, String, NatType, String)> {
        let msg = SignalMsg::PunchReq {
            from_id: from_id.to_string(),
            room_code: room_code.to_string(),
            from_addr: from_addr.to_string(),
            from_local: from_local.to_string(),
            nat_type: nat_type.to_string(),
            nonce_prefix: nonce_prefix.to_string(),
        };
        self.send_msg(&msg).await?;

        let resp = self.recv_msg().await?;
        match resp {
            SignalMsg::PunchAck {
                from_id: _,
                to_id: _,
                addr,
                local_addr,
                nat_type: nt,
                nonce_prefix: np,
                ..
            } => {
                let parsed_nat = parse_nat_type(&nt);
                Ok((addr, local_addr, parsed_nat, np))
            }
            SignalMsg::Error { message } => Err(anyhow::anyhow!("打洞请求失败: {}", message)),
            other => Err(anyhow::anyhow!("期望 PunchAck, 收到: {:?}", other)),
        }
    }

    /// 发送心跳
    pub async fn send_ping(&mut self) -> anyhow::Result<()> {
        self.send_msg(&SignalMsg::Ping).await
    }

    /// 发送消息
    pub async fn send_msg(&mut self, msg: &SignalMsg) -> anyhow::Result<()> {
        let json = serde_json::to_string(msg)?;
        self.ws_sender.send(Message::Text(json)).await?;
        Ok(())
    }

    /// 接收消息（带超时）
    /// 自动处理 ServerKey 消息并存储服务器公钥
    /// 如果消息包含签名且已有服务器公钥，则验证签名
    pub async fn recv_msg(&mut self) -> anyhow::Result<SignalMsg> {
        let msg = tokio::time::timeout(Duration::from_secs(15), async {
            while let Some(result) = self.ws_receiver.next().await {
                match result {
                    Ok(Message::Text(text)) => {
                        match serde_json::from_str::<SignalMsg>(&text) {
                            Ok(msg) => return Ok(msg),
                            Err(e) => {
                                tracing::warn!("信令客户端消息解析失败: {}", e);
                                continue;
                            }
                        }
                    }
                    Ok(Message::Pong(_)) => continue,
                    Ok(Message::Close(_)) => {
                        return Err(anyhow::anyhow!("连接已关闭"));
                    }
                    Err(e) => {
                        return Err(anyhow::anyhow!("WebSocket 错误: {}", e));
                    }
                    _ => continue,
                }
            }
            Err(anyhow::anyhow!("WebSocket 流结束"))
        })
        .await??;

        // 处理 ServerKey 消息
        match &msg {
            SignalMsg::ServerKey { public_key } => {
                self.server_public_key = Some(public_key.clone());
                tracing::info!("收到信令服务器公钥");
            }
            _ => {
                // 验证签名（如果有）
                if let Some(ref pk) = self.server_public_key {
                    if let Err(e) = self.verify_msg_signature(pk, &msg) {
                        tracing::error!("信令消息签名验证失败，丢弃消息: {}", e);
                        return Err(e);
                    }
                }
            }
        }

        Ok(msg)
    }

    /// 验证消息签名（如果存在）
    /// 返回错误时调用方应丢弃该消息
    fn verify_msg_signature(&self, public_key: &str, msg: &SignalMsg) -> anyhow::Result<()> {
        match msg {
            SignalMsg::RegisterAck { observed_addr, signature } => {
                if let Some(sig) = signature {
                    verify_server_signature(public_key, observed_addr.as_bytes(), sig)
                        .map_err(|e| anyhow::anyhow!("RegisterAck 签名验证失败: {}", e))?;
                }
            }
            SignalMsg::UdpNatProbeResp { observed_addr, probe_seq: _, signature, source: _ } => {
                if let Some(sig) = signature {
                    verify_server_signature(public_key, observed_addr.as_bytes(), sig)
                        .map_err(|e| anyhow::anyhow!("UdpNatProbeResp 签名验证失败: {}", e))?;
                }
            }
            SignalMsg::PunchAck { addr, local_addr, nonce_prefix, signature, .. } => {
                if let Some(sig) = signature {
                    let sign_data = format!("{}:{}:{}", addr, local_addr, nonce_prefix);
                    verify_server_signature(public_key, sign_data.as_bytes(), sig)
                        .map_err(|e| anyhow::anyhow!("PunchAck 签名验证失败: {}", e))?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// ======================== 独立 UDP NAT 探测 ========================

/// 通过独立 UDP socket 进行 NAT 检测
/// 向信令服务器发送 UDP 探测包，服务器记录观察到的地址
/// 从不同端口发 3 次，比较观察到的地址判定 NAT 类型
pub async fn detect_nat_via_udp(
    signal_host: &str,
    signal_udp_port: u16,
    my_id: &str,
) -> anyhow::Result<super::punch::NatDetectResult> {
    let mut observed_addrs: Vec<String> = Vec::new();
    let target_addr = format!("{}:{}", signal_host, signal_udp_port);

    // 从 3 个不同的本地端口发送探测
    for seq in 0..3u32 {
        let bind_addr = format!("[::]:0");
        let socket = match UdpSocket::bind(&bind_addr).await {
            Ok(s) => s,
            Err(_) => {
                let fallback = "0.0.0.0:0";
                UdpSocket::bind(fallback).await?
            }
        };

        let probe_msg = format!("NAT_PROBE:{}:{}", my_id, seq);
        socket.send_to(probe_msg.as_bytes(), &target_addr).await?;

        // 等待回复
        let mut buf = [0u8; 256];
        let result = tokio::time::timeout(Duration::from_secs(5), socket.recv_from(&mut buf)).await;

        match result {
            Ok(Ok((len, _))) => {
                let resp = String::from_utf8_lossy(&buf[..len]);
                // 格式: "NAT_PROBE_ACK:<id>:<seq>:<observed_addr>"
                let parts: Vec<&str> = resp.split(':').collect();
                if parts.len() >= 4 {
                    let observed = parts[3..].join(":");
                    observed_addrs.push(observed);
                    tracing::info!("UDP NAT 探测 #{}: observed_addr={}", seq, observed_addrs.last().unwrap());
                }
            }
            Ok(Err(e)) => {
                tracing::warn!("UDP NAT 探测 #{} 接收失败: {}", seq, e);
            }
            Err(_) => {
                tracing::warn!("UDP NAT 探测 #{} 超时", seq);
            }
        }
    }

    // 判定 NAT 类型
    let nat_type = if observed_addrs.len() >= 3 {
        super::punch::classify_nat_from_addrs(&observed_addrs)
    } else if observed_addrs.len() >= 2 {
        if observed_addrs[0] == observed_addrs[1] {
            NatType::PortRestrictedCone
        } else {
            NatType::Symmetric
        }
    } else {
        NatType::Unknown
    };

    tracing::info!("UDP NAT 检测完成: {} (观测到 {} 个地址)", nat_type, observed_addrs.len());

    Ok(super::punch::NatDetectResult {
        nat_type,
        observed_addr: observed_addrs.first().cloned().unwrap_or_default(),
        probe_addrs: observed_addrs,
    })
}

// ======================== 工具函数 ========================

/// 解析 NAT 类型字符串
pub fn parse_nat_type(s: &str) -> NatType {
    match s {
        "FullCone" => NatType::FullCone,
        "RestrictedCone" => NatType::RestrictedCone,
        "PortRestrictedCone" => NatType::PortRestrictedCone,
        "Symmetric" => NatType::Symmetric,
        _ => NatType::Unknown,
    }
}
