//! 联机模块核心类型定义
//! 包含 NAT 类型、连接阶段、角色、加密上下文、全局状态等

pub mod auth;
pub mod cloud_relay;
pub mod discovery;
pub mod ice;
pub mod kcp_transport;
pub mod mqtt_signal;
pub mod punch;
pub mod protocol;
pub mod proxy;
pub mod relay;
pub mod signaling;
pub mod stun;
pub mod tunnel;
pub mod turn;
pub mod udp_signal;
pub mod upnp;

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use aes_gcm::aead::Aead;
use hmac::{Hmac, Mac};
use parking_lot::Mutex;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

// ======================== NAT 类型（5 级分类） ========================

/// NAT 类型枚举
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum NatType {
    /// 未知 - 尚未检测
    Unknown,
    /// 全锥形 NAT - 任何外部主机都可以通过映射端口访问
    FullCone,
    /// 受限锥形 NAT - 只有内部主机曾发过包的 IP 才能访问
    RestrictedCone,
    /// 端口受限锥形 NAT - 只有内部主机曾发过包的 IP:Port 才能访问
    PortRestrictedCone,
    /// 对称 NAT - 每个目标分配不同映射端口，打洞困难，需中继
    Symmetric,
}

impl NatType {
    /// 是否可以尝试 TCP 打洞（锥型 NAT）
    pub fn can_punch(&self) -> bool {
        matches!(self, NatType::FullCone | NatType::RestrictedCone | NatType::PortRestrictedCone)
    }
}

impl std::fmt::Display for NatType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NatType::Unknown => write!(f, "Unknown"),
            NatType::FullCone => write!(f, "FullCone"),
            NatType::RestrictedCone => write!(f, "RestrictedCone"),
            NatType::PortRestrictedCone => write!(f, "PortRestrictedCone"),
            NatType::Symmetric => write!(f, "Symmetric"),
        }
    }
}

// ======================== 连接阶段 ========================

/// P2P 连接建立阶段
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum LinkPhase {
    /// 空闲
    Idle,
    /// 正在连接云中继
    ConnectingRelay,
    /// 等待对端出现
    WaitingPeer,
    /// 正在检测 NAT 类型
    NatDetecting,
    /// 正在 UPnP 端口映射
    UpnpMapping,
    /// 正在打洞
    Punching,
    /// 正在建立隧道连接
    Connecting,
    /// 隧道已就绪（P2P 直连）
    TunnelReady,
    /// 中继模式工作中
    Relaying,
    /// 连接失败
    Failed(String),
    /// 已断开
    Disconnected,
}

// ======================== 角色 ========================

/// 联机会话角色
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum LinkRole {
    /// 房主 - 开放 Minecraft 端口供他人连接
    Host,
    /// 加入者 - 连接房主的 Minecraft 服务器
    Guest,
}

// ======================== 连接方式 ========================

/// 连接方式
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum LinkMode {
    /// 云中继 - 双方都通过出站连接到云中继服务器
    CloudRelay,
    /// 直连 P2P - 通过 TCP 打洞或直连 IP 建立
    DirectP2P,
    /// UPnP P2P - 通过 UPnP 自动端口映射实现直连
    UpnpP2P,
}

// ======================== Guest 标识 ========================

/// Guest 连接唯一标识
pub type GuestId = String;

// ======================== 社区节点 ========================

/// 社区节点类型
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum CommunityNodeType {
    /// STUN 服务器（仅 NAT 探测，不中继流量）
    Stun,
    /// TURN 服务器（中继流量，需要认证）
    Turn,
}

/// 社区节点信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommunityNode {
    /// 节点名称
    pub name: String,
    /// 服务器地址 (host:port)
    pub addr: String,
    /// 节点类型
    pub node_type: CommunityNodeType,
    /// 用户名（TURN 认证用）
    pub username: String,
    /// 密码（TURN 认证用）
    pub password: String,
    /// 是否存活
    pub alive: bool,
    /// 延迟（毫秒）
    pub latency_ms: u64,
    /// 来源（"builtin" 或 "user"）
    pub source: String,
}

/// 返回内置的知名公共 STUN/TURN 服务器列表
pub fn default_community_nodes() -> Vec<CommunityNode> {
    vec![
        CommunityNode {
            name: "Google STUN".into(),
            addr: "stun.l.google.com:19302".into(),
            node_type: CommunityNodeType::Stun,
            username: String::new(),
            password: String::new(),
            alive: false,
            latency_ms: 0,
            source: "builtin".into(),
        },
        CommunityNode {
            name: "Cloudflare STUN".into(),
            addr: "stun.cloudflare.com:3478".into(),
            node_type: CommunityNodeType::Stun,
            username: String::new(),
            password: String::new(),
            alive: false,
            latency_ms: 0,
            source: "builtin".into(),
        },
        CommunityNode {
            name: "Twilio STUN".into(),
            addr: "global.stun.twilio.com:3478".into(),
            node_type: CommunityNodeType::Stun,
            username: String::new(),
            password: String::new(),
            alive: false,
            latency_ms: 0,
            source: "builtin".into(),
        },
        CommunityNode {
            name: "Metered TURN Free".into(),
            addr: "relay.metered.ca:80".into(),
            node_type: CommunityNodeType::Turn,
            username: String::new(),
            password: String::new(),
            alive: false,
            latency_ms: 0,
            source: "builtin".into(),
        },
        CommunityNode {
            name: "Metered TURN SSL".into(),
            addr: "relay.metered.ca:443".into(),
            node_type: CommunityNodeType::Turn,
            username: String::new(),
            password: String::new(),
            alive: false,
            latency_ms: 0,
            source: "builtin".into(),
        },
        CommunityNode {
            name: "STUN Protocol".into(),
            addr: "stun.stunprotocol.org:3478".into(),
            node_type: CommunityNodeType::Stun,
            username: String::new(),
            password: String::new(),
            alive: false,
            latency_ms: 0,
            source: "builtin".into(),
        },
        // 国内可用 STUN 服务器（中国大陆访问更快更稳定）
        CommunityNode {
            name: "小米 STUN".into(),
            addr: "stun.miwifi.com:3478".into(),
            node_type: CommunityNodeType::Stun,
            username: String::new(),
            password: String::new(),
            alive: false,
            latency_ms: 0,
            source: "builtin".into(),
        },
        CommunityNode {
            name: "腾讯 STUN".into(),
            addr: "stun.qq.com:3478".into(),
            node_type: CommunityNodeType::Stun,
            username: String::new(),
            password: String::new(),
            alive: false,
            latency_ms: 0,
            source: "builtin".into(),
        },
        CommunityNode {
            name: "Syncthing STUN".into(),
            addr: "stun.syncthing.net:3478".into(),
            node_type: CommunityNodeType::Stun,
            username: String::new(),
            password: String::new(),
            alive: false,
            latency_ms: 0,
            source: "builtin".into(),
        },
        CommunityNode {
            name: "B站 STUN".into(),
            addr: "stun.chat.bilibili.com:3478".into(),
            node_type: CommunityNodeType::Stun,
            username: String::new(),
            password: String::new(),
            alive: false,
            latency_ms: 0,
            source: "builtin".into(),
        },
    ]
}

// ======================== 社区节点持久化 ========================

/// 社区节点持久化文件路径（位于应用数据目录下）
fn community_nodes_file_path() -> std::path::PathBuf {
    crate::utils::get_app_base_dir().join("community_nodes.json")
}

/// 从磁盘加载用户自定义社区节点
/// 仅返回 source == "user" 的节点；内置节点由 default_community_nodes() 提供
fn load_custom_community_nodes() -> Vec<CommunityNode> {
    let path = community_nodes_file_path();
    match std::fs::read_to_string(&path) {
        Ok(content) => match serde_json::from_str::<Vec<CommunityNode>>(&content) {
            Ok(nodes) => nodes.into_iter().filter(|n| n.source == "user").collect(),
            Err(e) => {
                tracing::warn!("社区节点文件解析失败，忽略自定义节点: {}", e);
                Vec::new()
            }
        },
        Err(_) => Vec::new(),
    }
}

/// 将用户自定义社区节点保存到磁盘（仅保存 source == "user" 的节点）
/// 内置节点由代码硬编码，无需持久化
pub fn save_custom_community_nodes(nodes: &[CommunityNode]) {
    let custom: Vec<CommunityNode> = nodes
        .iter()
        .filter(|n| n.source == "user")
        .cloned()
        .collect();
    let path = community_nodes_file_path();
    match serde_json::to_string_pretty(&custom) {
        Ok(json) => {
            if let Err(e) = crate::utils::atomic_write(&path, json.as_bytes()) {
                tracing::warn!("保存社区节点文件失败: {}", e);
            }
        }
        Err(e) => tracing::warn!("序列化社区节点失败: {}", e),
    }
}

// ======================== 对端信息 ========================

/// 远程对端信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerInfo {
    /// 对端唯一标识
    pub id: String,
    /// 对端显示名称
    pub name: String,
    /// 信令服务器观察到的公网地址
    pub observed_addr: Option<String>,
    /// 对端报告的局域网 IPv4 地址列表
    pub local_addrs: Vec<String>,
    /// 对端报告的局域网 IPv6 地址列表
    pub ipv6_addrs: Vec<String>,
    /// 对端的 NAT 类型
    pub nat_type: NatType,
}

// ======================== 房间信息 ========================

/// 房间信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomInfo {
    /// 房间码
    pub room_code: String,
    /// 房主信息
    pub host_peer_info: PeerInfo,
    /// Minecraft 端口
    pub minecraft_port: u16,
}

// ======================== 局域网发现对端 ========================

/// 局域网发现的远程对端信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemotePeer {
    pub peer_id: String,
    pub display_name: String,
    pub addr: String,
    pub minecraft_port: u16,
    pub discovered_at: u64,
    /// MAC 地址（用于去重）
    pub mac_hint: Option<String>,
    /// 是否支持 IPv6
    pub ipv6_capable: bool,
}

// ======================== 加密上下文 ========================

/// AES-256-GCM 密钥派生迭代次数
const PBKDF2_ITERATIONS: u32 = 100_000;

/// HMAC-SHA256 类型别名
type HmacSha256 = Hmac<Sha256>;

/// 加密上下文 - 由房间码派生的 AES-256-GCM 密钥和 HMAC 密钥
#[derive(Clone)]
pub struct CryptoCtx {
    /// AES-256-GCM 加密器
    cipher: Aes256Gcm,
    /// HMAC-SHA256 密钥（用于消息认证）
    hmac_key: [u8; 32],
    /// 本端 nonce 前缀（4 字节）
    local_nonce_prefix: [u8; 4],
    /// 对端 nonce 前缀（4 字节）
    remote_nonce_prefix: [u8; 4],
    /// 本端发送计数器
    local_counter: Arc<Mutex<u64>>,
    /// 对端接收计数器（用于验证 nonce 递增）
    remote_counter: Arc<Mutex<u64>>,
}

impl std::fmt::Debug for CryptoCtx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CryptoCtx")
            .field("local_nonce_prefix", &hex::encode(self.local_nonce_prefix))
            .field("remote_nonce_prefix", &hex::encode(self.remote_nonce_prefix))
            .finish_non_exhaustive()
    }
}

impl CryptoCtx {
    /// 从房间码和设备 ID 派生加密上下文
    /// 使用标准 PBKDF2-HMAC-SHA256 从房间码和设备 ID 派生密钥
    /// device_id 确保不同设备的密钥不同，即使使用相同房间码
    pub fn from_room_code(room_code: &str, device_id: &str, local_nonce_prefix: [u8; 4], remote_nonce_prefix: [u8; 4]) -> Self {
        let salt = format!("zty-netplay-{}-{}", room_code, device_id);

        // PBKDF2-HMAC-SHA256, 100000 iterations, 派生 64 字节
        // 输出缓冲区 64 字节足够，不会溢出，但仍然检查结果
        let mut key_material = [0u8; 64]; // 前 32 字节给 AES, 后 32 字节给 HMAC
        if let Err(e) = pbkdf2::pbkdf2::<HmacSha256>(room_code.as_bytes(), salt.as_bytes(), PBKDF2_ITERATIONS, &mut key_material) {
            // PBKDF2 仅在输出缓冲区过小时失败，64 字节不应触发此错误
            tracing::error!("PBKDF2 密钥派生失败（不应发生）: {}", e);
        }

        let aes_key: [u8; 32] = key_material[..32].try_into().expect("长度正确");
        let hmac_key: [u8; 32] = key_material[32..64].try_into().expect("长度正确");

        let cipher = Aes256Gcm::new_from_slice(&aes_key)
            .expect("AES-256-GCM 密钥长度正确");

        Self {
            cipher,
            hmac_key,
            local_nonce_prefix,
            remote_nonce_prefix,
            local_counter: Arc::new(Mutex::new(0)),
            remote_counter: Arc::new(Mutex::new(0)),
        }
    }

    /// 加密一段明文
    /// 返回: [12字节nonce][密文][16字节tag]
    pub fn encrypt(&self, plaintext: &[u8]) -> anyhow::Result<Vec<u8>> {
        let nonce = self.next_local_nonce();
        let nonce_obj = Nonce::from_slice(&nonce);

        let ciphertext = self.cipher
            .encrypt(nonce_obj, plaintext)
            .map_err(|e| anyhow::anyhow!("AES-GCM 加密失败: {}", e))?;

        // nonce(12) + ciphertext+tag
        let mut out = Vec::with_capacity(12 + ciphertext.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// 解密一段密文
    /// 输入: [12字节nonce][密文][16字节tag]
    pub fn decrypt(&self, data: &[u8]) -> anyhow::Result<Vec<u8>> {
        if data.len() < 12 + 16 {
            return Err(anyhow::anyhow!("密文太短"));
        }
        let nonce = &data[..12];
        let ciphertext = &data[12..];

        // 验证 nonce 前缀匹配
        if nonce[..4] != self.remote_nonce_prefix {
            return Err(anyhow::anyhow!("nonce 前缀不匹配"));
        }

        // 验证 nonce 递增（防重放）
        let counter_bytes = &nonce[4..12];
        let counter = u64::from_be_bytes(counter_bytes.try_into().unwrap_or([0u8; 8]));
        {
            let mut rc = self.remote_counter.lock();
            if counter < *rc {
                return Err(anyhow::anyhow!("nonce 计数器回退，可能是重放攻击"));
            }
            *rc = counter + 1;
        }

        let nonce_obj = Nonce::from_slice(nonce);
        let plaintext = self.cipher
            .decrypt(nonce_obj, ciphertext)
            .map_err(|e| anyhow::anyhow!("AES-GCM 解密失败: {}", e))?;

        Ok(plaintext)
    }

    /// 计算 HMAC 消息认证码
    pub fn compute_hmac(&self, data: &[u8]) -> [u8; 32] {
        let mut mac = <HmacSha256 as hmac::Mac>::new_from_slice(&self.hmac_key)
            .expect("HMAC 密钥长度正确");
        mac.update(data);
        let result = mac.finalize();
        let mut out = [0u8; 32];
        out.copy_from_slice(&result.into_bytes());
        out
    }

    /// 验证 HMAC
    pub fn verify_hmac(&self, data: &[u8], expected: &[u8]) -> bool {
        let mut mac = <HmacSha256 as hmac::Mac>::new_from_slice(&self.hmac_key)
            .expect("HMAC 密钥长度正确");
        mac.update(data);
        mac.verify_slice(expected).is_ok()
    }

    /// 生成本端 nonce 前缀（4 字节随机）
    pub fn generate_nonce_prefix() -> [u8; 4] {
        let mut prefix = [0u8; 4];
        rand::thread_rng().fill_bytes(&mut prefix);
        prefix
    }

    /// 构造下一个本端 nonce: [4字节前缀][8字节计数器]
    fn next_local_nonce(&self) -> [u8; 12] {
        let counter = {
            let mut c = self.local_counter.lock();
            let v = *c;
            *c += 1;
            v
        };

        let mut nonce = [0u8; 12];
        nonce[..4].copy_from_slice(&self.local_nonce_prefix);
        nonce[4..].copy_from_slice(&counter.to_be_bytes());
        nonce
    }
}

// ======================== 加密帧协议 ========================

/// 加密帧格式: [4字节长度][12字节nonce][密文][16字节tag][32字节HMAC]
/// 长度字段 = nonce长度 + 密文长度 + tag长度 + hmac长度
/// HMAC 覆盖范围: nonce + 密文 + tag

/// 加密帧额外开销字节数 (12 nonce + 16 tag + 32 hmac)
pub const CRYPTO_OVERHEAD: usize = 12 + 16 + 32;

/// 将明文封装为加密帧: [4字节大端长度][加密数据][32字节HMAC]
pub fn encode_encrypted_frame(crypto: &CryptoCtx, plaintext: &[u8]) -> anyhow::Result<Vec<u8>> {
    let encrypted = crypto.encrypt(plaintext)?;
    // HMAC 覆盖加密后的数据（nonce + ciphertext + tag）
    let hmac = crypto.compute_hmac(&encrypted);

    let payload_len = (encrypted.len() + hmac.len()) as u32;
    let mut frame = Vec::with_capacity(4 + encrypted.len() + hmac.len());
    frame.extend_from_slice(&payload_len.to_be_bytes());
    frame.extend_from_slice(&encrypted);
    frame.extend_from_slice(&hmac);
    Ok(frame)
}

/// 从缓冲区读取一个加密帧，返回 (明文, 消耗字节数)
pub fn decode_encrypted_frame(crypto: &CryptoCtx, buf: &[u8]) -> anyhow::Result<(Vec<u8>, usize)> {
    if buf.len() < 4 {
        return Err(anyhow::anyhow!("缓冲区不足 4 字节"));
    }
    let payload_len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    // NP-05 修复: 限制加密帧最大长度 (1MB), 防止恶意端声明超大长度导致缓冲区无限增长 DoS
    const MAX_ENCRYPTED_FRAME_SIZE: usize = 1024 * 1024;
    if payload_len > MAX_ENCRYPTED_FRAME_SIZE {
        return Err(anyhow::anyhow!(
            "加密帧声明载荷过大: {} 字节 (上限 {}), 可能是攻击或数据损坏",
            payload_len, MAX_ENCRYPTED_FRAME_SIZE
        ));
    }
    if buf.len() < 4 + payload_len {
        return Err(anyhow::anyhow!("缓冲区不完整，需要 {} 字节", 4 + payload_len));
    }

    let payload = &buf[4..4 + payload_len];
    if payload.len() < 32 {
        return Err(anyhow::anyhow!("载荷太短，无法包含 HMAC"));
    }

    let encrypted_len = payload.len() - 32;
    let encrypted = &payload[..encrypted_len];
    let received_hmac = &payload[encrypted_len..];

    // 验证 HMAC
    if !crypto.verify_hmac(encrypted, received_hmac) {
        let expected_mac = crypto.compute_hmac(encrypted);
        return Err(anyhow::anyhow!(
            "HMAC 验证失败: 数据可能被篡改或密钥不匹配 (expected={:?}, got={:?})",
            hex::encode(&expected_mac[..4]),
            hex::encode(&received_hmac[..4.min(received_hmac.len())])
        ));
    }

    // 解密
    let plaintext = crypto.decrypt(encrypted)?;
    Ok((plaintext, 4 + payload_len))
}

// ======================== 联机会话 ========================

/// 联机会话信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkSession {
    pub role: LinkRole,
    pub phase: LinkPhase,
    pub room_code: String,
    pub my_peer_info: PeerInfo,
    /// 远程对端信息（房主模式下可以有多个，此处保留主要对端）
    pub remote_peer_info: Option<PeerInfo>,
    pub local_tunnel_port: u16,
    pub minecraft_port: u16,
    /// 信令服务器地址（Guest 使用）
    pub signal_addr: Option<String>,
    /// 连接方式
    pub link_mode: LinkMode,
    /// 云中继服务器地址
    pub relay_server_addr: Option<String>,
    /// 已连接的 Guest 数量（房主模式）
    pub connected_guests: u32,
    /// UPnP 已映射的端口列表
    pub upnp_mapped_ports: Vec<u16>,
}

// ======================== 全局状态 ========================

/// 联机管理器的全局状态
#[derive(Clone)]
pub struct NetplayState {
    pub session: Arc<Mutex<Option<LinkSession>>>,
    pub discovered_peers: Arc<Mutex<Vec<RemotePeer>>>,
    pub tunnel_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    pub relay_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    pub signal_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    pub discovery_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    pub cloud_relay_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    pub shutdown_tx: Arc<Mutex<Option<tokio::sync::watch::Sender<bool>>>>,
    /// 云中继服务器 URL
    pub relay_server_url: Arc<Mutex<Option<String>>>,
    /// UPnP 映射的端口
    pub upnp_mapped_ports: Arc<Mutex<Vec<u16>>>,
    /// 代理配置（SOCKS5 / HTTP CONNECT）
    pub proxy_config: Arc<Mutex<Option<proxy::ProxyConfig>>>,
    /// 连接建立时间（用于计算 uptime）
    pub connected_at: Arc<Mutex<Option<std::time::Instant>>>,
    /// 社区节点列表
    pub community_nodes: Arc<Mutex<Vec<CommunityNode>>>,
    /// Phase 4 stub #10 修复: 传输层实时统计 (原子计数器, 无需锁)
    pub transport_stats: Arc<TransportStats>,
    /// NP-22 修复: KCP per-tunnel 统计 (仅 KCP 隧道模式使用)
    pub kcp_stats: Arc<kcp_transport::KcpStatsAtomic>,
    // ---- ZTY-Link 新方案字段 ----
    /// 运行日志环形缓冲（供前端轮询显示）
    pub logs: Arc<Mutex<VecDeque<String>>>,
    /// 日志序号（前端增量拉取）
    pub log_seq: Arc<AtomicU64>,
    /// 内置信令/中继服务器共享状态
    pub signal_server_state: Arc<udp_signal::SignalServerState>,
    /// UDP 信令服务器任务
    pub signal_server_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    /// TCP 中继服务器任务
    pub relay_server_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    /// 信令服务器实际端口
    pub signal_server_port: Arc<Mutex<u16>>,
    /// 信令/中继服务器关闭通道（server_start 创建，server_stop 触发）
    pub signal_server_shutdown: Arc<Mutex<Option<tokio::sync::watch::Sender<bool>>>>,
    /// Tauri 句柄: 用于把日志实时推送到前端 (避免前端高频轮询)
    pub app_handle: Arc<Mutex<Option<tauri::AppHandle>>>,
}

/// Phase 4 stub #10 修复: 传输层实时统计
/// 在 tunnel/relay/cloud_relay 转发时累加, get_link_quality 时读取.
#[derive(Debug, Default)]
pub struct TransportStats {
    /// 发送字节数 (TCP→对端)
    pub bytes_sent: std::sync::atomic::AtomicU64,
    /// 接收字节数 (对端→TCP)
    pub bytes_received: std::sync::atomic::AtomicU64,
    /// 发送数据包数
    pub packets_sent: std::sync::atomic::AtomicU64,
    /// 接收数据包数
    pub packets_received: std::sync::atomic::AtomicU64,
    /// 最近一次 ping 延迟 (毫秒)
    pub last_latency_ms: std::sync::atomic::AtomicU64,
    /// ping 总次数 (用于计算平均延迟)
    pub ping_count: std::sync::atomic::AtomicU64,
    /// ping 延迟总和 (毫秒, 用于计算平均延迟)
    pub ping_total_ms: std::sync::atomic::AtomicU64,
}

impl NetplayState {
    pub fn new() -> Self {
        Self {
            session: Arc::new(Mutex::new(None)),
            discovered_peers: Arc::new(Mutex::new(Vec::new())),
            tunnel_handle: Arc::new(Mutex::new(None)),
            relay_handle: Arc::new(Mutex::new(None)),
            signal_handle: Arc::new(Mutex::new(None)),
            discovery_handle: Arc::new(Mutex::new(None)),
            cloud_relay_handle: Arc::new(Mutex::new(None)),
            shutdown_tx: Arc::new(Mutex::new(None)),
            relay_server_url: Arc::new(Mutex::new(None)),
            upnp_mapped_ports: Arc::new(Mutex::new(Vec::new())),
            proxy_config: Arc::new(Mutex::new(None)),
            connected_at: Arc::new(Mutex::new(None)),
            community_nodes: Arc::new(Mutex::new({
                // 合并内置节点与磁盘上的用户自定义节点，确保自定义节点不丢失
                let mut nodes = default_community_nodes();
                let custom = load_custom_community_nodes();
                // 去重：仅添加与内置节点地址不同的自定义节点
                for cn in custom {
                    if !nodes.iter().any(|n| n.addr == cn.addr) {
                        nodes.push(cn);
                    }
                }
                nodes
            })),
            transport_stats: Arc::new(TransportStats::default()),
            kcp_stats: Arc::new(kcp_transport::KcpStatsAtomic::new()),
            logs: Arc::new(Mutex::new(VecDeque::new())),
            log_seq: Arc::new(AtomicU64::new(0)),
            signal_server_state: Arc::new(udp_signal::SignalServerState::new()),
            signal_server_handle: Arc::new(Mutex::new(None)),
            relay_server_handle: Arc::new(Mutex::new(None)),
            signal_server_port: Arc::new(Mutex::new(udp_signal::DEFAULT_SIGNAL_PORT)),
            signal_server_shutdown: Arc::new(Mutex::new(None)),
            app_handle: Arc::new(Mutex::new(None)),
        }
    }

    /// 注入 Tauri 句柄, 之后日志会实时推送到前端
    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        *self.app_handle.lock() = Some(handle);
    }

    /// 写入一条运行日志（前端通过事件实时接收, 同时保留环形缓冲供首次拉取）
    pub fn log(&self, msg: impl AsRef<str>) {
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
            let _ = handle.emit(
                "netplay_log",
                serde_json::json!({ "seq": seq, "line": line }),
            );
        }
        tracing::info!("netplay: {}", msg.as_ref());
    }
}

// ======================== 工具函数 ========================

/// 生成 8 位字母数字房间码（去掉容易混淆的 0OI1）
/// 组合数 32^8 ≈ 1.1 万亿，远超 6 位数字的 83 万种
pub fn generate_room_code() -> String {
    use rand::Rng;
    const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::thread_rng();
    (0..8).map(|_| {
        let idx = rng.gen_range(0..CHARSET.len());
        CHARSET[idx] as char
    }).collect()
}

/// 获取本机唯一标识
pub fn get_local_id() -> String {
    use std::hash::{Hash, Hasher};
    use std::collections::hash_map::DefaultHasher;

    let hostname = hostname::get()
        .map(|h| h.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut hasher = DefaultHasher::new();
    hostname.hash(&mut hasher);
    format!("{:08x}", hasher.finish())
}

/// 获取本机局域网 IPv4 地址列表
pub fn get_local_addrs() -> Vec<String> {
    let mut addrs = Vec::new();
    for adapter in default_net::get_interfaces() {
        for ipv4 in &adapter.ipv4 {
            let addr = ipv4.addr.to_string();
            // 过滤掉 127.x.x.x
            if !addr.starts_with("127.") {
                addrs.push(addr);
            }
        }
    }
    addrs
}

/// 获取本机局域网 IPv6 地址列表
pub fn get_local_ipv6_addrs() -> Vec<String> {
    let mut addrs = Vec::new();
    for adapter in default_net::get_interfaces() {
        for ipv6 in &adapter.ipv6 {
            let addr = ipv6.addr.to_string();
            // 过滤掉回环地址
            if !addr.starts_with("::1") && !addr.starts_with("fe80") {
                addrs.push(addr);
            }
        }
    }
    addrs
}

/// 获取本机所有可广播的 IPv4 地址
pub fn list_broadcast_addrs() -> Vec<std::net::Ipv4Addr> {
    let mut addrs = Vec::new();
    for adapter in default_net::get_interfaces() {
        for ipv4 in &adapter.ipv4 {
            addrs.push(ipv4.addr);
        }
    }
    addrs
}

/// 信令服务器默认端口
pub const SIGNAL_PORT: u16 = 29156;
/// 中继服务器默认端口
pub const RELAY_PORT: u16 = 29157;
/// 局域网发现端口
pub const DISCOVERY_PORT: u16 = 29155;
/// 房主 P2P 监听端口偏移量（加到 Minecraft 端口上）
pub const P2P_PORT_OFFSET: u16 = 10000;
/// 默认本地隧道端口
pub const DEFAULT_LOCAL_TUNNEL_PORT: u16 = 25566;
/// 云中继默认端口
pub const CLOUD_RELAY_PORT: u16 = 29158;
