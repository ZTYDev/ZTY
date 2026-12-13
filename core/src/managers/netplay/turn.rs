//! TURN 协议客户端（RFC 5766 / RFC 6062 简化实现）
//! 支持连接公共 TURN 服务器，分配中继地址，通过 TURN 转发数据
//! 
//! 流程:
//! 1. Allocate → 获取中继地址 (XOR-RELAYED-ADDRESS)
//! 2. CreatePermission → 允许对端发数据到本机中继地址
//! 3. ChannelBind → 建立高效数据通道
//! 4. 通过 ChannelData / Send+Data Indication 双向转发
//!
//! 认证: 长期凭证机制 (Long-Term Credential)
//! 首次请求 → 401 + REALM + NONCE
//! 后续请求 → USERNAME + REALM + NONCE + MESSAGE-INTEGRITY (HMAC-SHA1)

use std::net::{SocketAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::CryptoCtx;

// ======================== STUN/TURN 常量 ========================

const STUN_MAGIC_COOKIE: u32 = 0x2112A442;

// 消息类型
const MSG_ALLOCATE_REQUEST: u16 = 0x0003;
const MSG_ALLOCATE_SUCCESS: u16 = 0x0103;
const MSG_ALLOCATE_ERROR: u16 = 0x0113;
const MSG_REFRESH_REQUEST: u16 = 0x0004;
const MSG_REFRESH_SUCCESS: u16 = 0x0104;
const MSG_CREATE_PERMISSION_REQUEST: u16 = 0x0008;
const MSG_CREATE_PERMISSION_SUCCESS: u16 = 0x0108;
const MSG_CHANNEL_BIND_REQUEST: u16 = 0x0009;
const MSG_CHANNEL_BIND_SUCCESS: u16 = 0x0109;
const MSG_SEND_INDICATION: u16 = 0x0016;
const MSG_DATA_INDICATION: u16 = 0x0017;

// 属性类型
const ATTR_USERNAME: u16 = 0x0006;
const ATTR_MESSAGE_INTEGRITY: u16 = 0x0008;
const ATTR_LIFETIME: u16 = 0x000D;
const ATTR_XOR_PEER_ADDRESS: u16 = 0x0012;
const ATTR_CHANNEL_NUMBER: u16 = 0x000C;
const ATTR_DATA: u16 = 0x0013;
const ATTR_REALM: u16 = 0x0014;
const ATTR_NONCE: u16 = 0x0015;
const ATTR_REQUESTED_TRANSPORT: u16 = 0x0019;
const ATTR_XOR_RELAYED_ADDRESS: u16 = 0x0016;
const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;
const ATTR_FINGERPRINT: u16 = 0x8028;

// 传输协议号
const TRANSPORT_UDP: u32 = 17;

// ChannelData 前缀 (0x4000 - 0x7FFF)
const CHANNEL_DATA_PREFIX: u16 = 0x4000;

// ======================== STUN 消息编解码 ========================

/// 构建 STUN/TURN 消息
fn build_stun_message(msg_type: u16, attrs: &[Vec<u8>], transaction_id: [u8; 12]) -> Vec<u8> {
    let mut attrs_data = Vec::new();
    for attr in attrs {
        attrs_data.extend_from_slice(attr);
    }

    let msg_len = attrs_data.len() as u16;
    let mut msg = Vec::with_capacity(20 + attrs_data.len());
    msg.extend_from_slice(&msg_type.to_be_bytes());
    msg.extend_from_slice(&msg_len.to_be_bytes());
    msg.extend_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    msg.extend_from_slice(&transaction_id);
    msg.extend_from_slice(&attrs_data);
    msg
}

/// 构建 STUN/TURN 消息用于 MESSAGE-INTEGRITY 计算
/// 根据 RFC 5389 §15.4: MESSAGE-INTEGRITY 的 HMAC 覆盖整个消息,
/// 且消息头中的长度字段必须包含 MESSAGE-INTEGRITY 属性本身的字节数
/// (4 字节属性头 + 20 字节 HMAC 值 = 24 字节)
/// 因此此函数构造的消息长度字段 = attrs_data.len() + 24
fn build_stun_message_for_integrity(
    msg_type: u16,
    attrs: &[Vec<u8>],
    transaction_id: [u8; 12],
) -> Vec<u8> {
    let mut attrs_data = Vec::new();
    for attr in attrs {
        attrs_data.extend_from_slice(attr);
    }

    // MESSAGE-INTEGRITY 属性总长度: 4 (TLV 头) + 20 (HMAC-SHA1 输出) = 24 字节
    const MESSAGE_INTEGRITY_ATTR_LEN: usize = 4 + 20;
    let msg_len = (attrs_data.len() + MESSAGE_INTEGRITY_ATTR_LEN) as u16;
    let mut msg = Vec::with_capacity(20 + attrs_data.len());
    msg.extend_from_slice(&msg_type.to_be_bytes());
    msg.extend_from_slice(&msg_len.to_be_bytes());
    msg.extend_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    msg.extend_from_slice(&transaction_id);
    msg.extend_from_slice(&attrs_data);
    msg
}

/// 添加属性 (Type + Length + Value + Padding)
fn add_attr(attr_type: u16, value: &[u8]) -> Vec<u8> {
    let mut attr = Vec::with_capacity(4 + value.len() + 4);
    attr.extend_from_slice(&attr_type.to_be_bytes());
    attr.extend_from_slice(&(value.len() as u16).to_be_bytes());
    attr.extend_from_slice(value);
    // Padding to 4-byte boundary
    let padding = (4 - (value.len() % 4)) % 4;
    attr.extend(std::iter::repeat(0u8).take(padding));
    attr
}

/// XOR 编码地址（RFC 5389）
fn encode_xor_addr(addr: SocketAddr, transaction_id: &[u8; 12]) -> Vec<u8> {
    let mut result = Vec::with_capacity(8);
    match addr {
        SocketAddr::V4(v4) => {
            result.push(0); // Reserved
            result.push(1); // IPv4 family
            let port = addr.port() ^ (STUN_MAGIC_COOKIE >> 16) as u16;
            result.extend_from_slice(&port.to_be_bytes());
            let ip = u32::from(*v4.ip()) ^ STUN_MAGIC_COOKIE;
            result.extend_from_slice(&ip.to_be_bytes());
        }
        SocketAddr::V6(v6) => {
            result.push(0); // Reserved
            result.push(2); // IPv6 family
            let port = addr.port() ^ (STUN_MAGIC_COOKIE >> 16) as u16;
            result.extend_from_slice(&port.to_be_bytes());
            let ip_bytes = v6.ip().octets();
            let magic_bytes = STUN_MAGIC_COOKIE.to_be_bytes();
            for i in 0..16 {
                let xor_val = if i < 4 { magic_bytes[i] }
                else if i < 8 { transaction_id[i - 4] }
                else if i < 12 { transaction_id[i - 4] }
                else { transaction_id[i - 4] };
                result.push(ip_bytes[i] ^ xor_val);
            }
        }
    }
    result
}

/// 解析 XOR 编码地址
fn decode_xor_addr(family: u8, port_bytes: &[u8], addr_bytes: &[u8], transaction_id: &[u8; 12]) -> Option<SocketAddr> {
    let xored_port = u16::from_be_bytes([port_bytes[0], port_bytes[1]]);
    let port = xored_port ^ (STUN_MAGIC_COOKIE >> 16) as u16;

    match family {
        1 => {
            if addr_bytes.len() < 4 { return None; }
            let xored_ip = u32::from_be_bytes([addr_bytes[0], addr_bytes[1], addr_bytes[2], addr_bytes[3]]);
            let ip = xored_ip ^ STUN_MAGIC_COOKIE;
            Some(SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::from(ip)), port))
        }
        2 => {
            if addr_bytes.len() < 16 { return None; }
            let magic_bytes = STUN_MAGIC_COOKIE.to_be_bytes();
            let mut ip_octets = [0u8; 16];
            for i in 0..16 {
                let xor_val = if i < 4 { magic_bytes[i] }
                else { transaction_id[i - 4] };
                ip_octets[i] = addr_bytes[i] ^ xor_val;
            }
            Some(SocketAddr::new(std::net::IpAddr::V6(Ipv6Addr::from(ip_octets)), port))
        }
        _ => None,
    }
}

/// 解析 STUN 响应中的属性
fn parse_stun_attributes(data: &[u8]) -> Vec<(u16, Vec<u8>)> {
    let mut attrs = Vec::new();
    if data.len() < 20 { return attrs; }

    let msg_len = u16::from_be_bytes([data[2], data[3]]) as usize;
    let mut offset = 20;

    while offset + 4 <= 20 + msg_len {
        let attr_type = u16::from_be_bytes([data[offset], data[offset + 1]]);
        let attr_len = u16::from_be_bytes([data[offset + 2], data[offset + 3]]) as usize;
        offset += 4;

        if offset + attr_len <= 20 + msg_len {
            let value = data[offset..offset + attr_len].to_vec();
            attrs.push((attr_type, value));
        }

        offset += attr_len;
        // Align to 4-byte boundary
        offset = (offset + 3) & !3;
    }

    attrs
}

/// 生成随机 Transaction ID (RFC 5389: 12 字节, 至少 96 位熵)
/// 使用 CSPRNG (rand::thread_rng) 保证不可预测性, 防止攻击者猜测
fn generate_transaction_id() -> [u8; 12] {
    use rand::RngCore;
    let mut id = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut id);
    id
}

// ======================== HMAC-SHA1 认证 ========================

/// 计算长期凭证的密钥: MD5(username:realm:password)
fn compute_auth_key(username: &str, realm: &str, password: &str) -> [u8; 16] {
    let input = format!("{}:{}:{}", username, realm, password);
    let digest = md5_compute(input.as_bytes());
    digest
}

/// 计算 MD5 摘要 (RFC 5766 长期凭证机制要求: MD5(username:realm:password))
/// 使用 md-5 crate (RustCrypto) 实现标准 RFC 1321 MD5
/// 注意: MD5 在此场景下仅用于 STUN/TURN 长期凭证密钥派生 (RFC 5389 §15.4),
/// 不用于安全敏感的哈希用途
fn md5_compute(data: &[u8]) -> [u8; 16] {
    use md5::{Md5, Digest};
    let mut hasher = Md5::new();
    hasher.update(data);
    let result = hasher.finalize();
    let mut out = [0u8; 16];
    out.copy_from_slice(&result);
    out
}

/// 计算 MESSAGE-INTEGRITY (HMAC-SHA1)
fn compute_message_integrity(key: &[u8], message: &[u8]) -> [u8; 20] {
    use hmac::{Hmac, Mac};
    type HmacSha1 = Hmac<sha1::Sha1>;
    let mut mac = HmacSha1::new_from_slice(key).expect("HMAC key error");
    // MESSAGE-INTEGRITY 覆盖整个消息（含前4字节头部，长度字段设为包含 MESSAGE-INTEGRITY 属性的长度）
    mac.update(message);
    let result = mac.finalize().into_bytes();
    let mut integrity = [0u8; 20];
    integrity.copy_from_slice(&result[..20]);
    integrity
}

// ======================== TURN 客户端 ========================

/// Refresh 请求错误类型
#[derive(Debug)]
enum TurnRefreshError {
    /// 438 Stale Nonce - 需要重新获取 nonce 后重试
    StaleNonce,
    /// 其他错误
    Other(anyhow::Error),
}

/// TURN 客户端配置
#[derive(Debug, Clone)]
pub struct TurnConfig {
    /// TURN 服务器地址
    pub server_addr: String,
    /// 用户名
    pub username: String,
    /// 密码
    pub password: String,
    /// 本地绑定端口 (0 = 随机)
    pub local_port: u16,
}

/// TURN 分配结果
#[derive(Debug, Clone)]
pub struct TurnAllocation {
    /// 中继地址（对方连这个地址可达）
    pub relayed_addr: SocketAddr,
    /// 映射地址
    pub mapped_addr: SocketAddr,
    /// 分配生命周期（秒）
    pub lifetime: u32,
}

/// TURN 客户端
pub struct TurnClient {
    socket: UdpSocket,
    server_addr: SocketAddr,
    username: String,
    password: String,
    realm: String,
    nonce: String,
    auth_key: Option<[u8; 16]>,
    allocation: Option<TurnAllocation>,
    next_channel: u16,
}

impl TurnClient {
    /// 创建新的 TURN 客户端
    pub async fn new(config: &TurnConfig) -> anyhow::Result<Self> {
        let server_addr: SocketAddr = config.server_addr.parse()
            .map_err(|e| anyhow::anyhow!("TURN 服务器地址解析失败: {}", e))?;

        // Bug-015 修复: IPv6 服务器必须绑定 IPv6 本地地址, 否则 socket 无法连接
        let local_addr = if server_addr.is_ipv6() {
            "[::]:0"
        } else {
            "0.0.0.0:0"
        };
        let mut socket = UdpSocket::bind(local_addr).await?;

        if config.local_port > 0 {
            // 如果指定了端口，重新绑定
            let bind_addr = if server_addr.is_ipv6() {
                format!("[::]:{}", config.local_port)
            } else {
                format!("0.0.0.0:{}", config.local_port)
            };
            socket = UdpSocket::bind(bind_addr).await?;
        }

        Ok(Self {
            socket,
            server_addr,
            username: config.username.clone(),
            password: config.password.clone(),
            realm: String::new(),
            nonce: String::new(),
            auth_key: None,
            allocation: None,
            next_channel: CHANNEL_DATA_PREFIX,
        })
    }

    /// 发送 STUN/TURN 消息并等待响应
    async fn send_and_recv(&self, msg: Vec<u8>) -> anyhow::Result<Vec<u8>> {
        self.socket.send_to(&msg, self.server_addr).await?;

        let mut buf = vec![0u8; 65536];
        let timeout = Duration::from_secs(5);

        let result = tokio::time::timeout(timeout, self.socket.recv_from(&mut buf)).await?;
        let (len, _) = result?;

        Ok(buf[..len].to_vec())
    }

    /// 分配 TURN 中继地址
    pub async fn allocate(&mut self) -> anyhow::Result<TurnAllocation> {
        let tx_id = generate_transaction_id();

        // 第一次请求（无认证）→ 期望 401 错误获取 REALM 和 NONCE
        let transport_attr = add_attr(ATTR_REQUESTED_TRANSPORT, &TRANSPORT_UDP.to_be_bytes());
        let msg = build_stun_message(MSG_ALLOCATE_REQUEST, &[transport_attr], tx_id);

        let response = self.send_and_recv(msg).await?;
        let attrs = parse_stun_attributes(&response);
        let msg_type = u16::from_be_bytes([response[0], response[1]]);

        if msg_type == MSG_ALLOCATE_SUCCESS {
            // 无需认证（少见但可能）
            return self.parse_allocation_response(&response, &tx_id);
        }

        if msg_type != MSG_ALLOCATE_ERROR {
            return Err(anyhow::anyhow!("TURN Allocate 返回意外消息类型: 0x{:04X}", msg_type));
        }

        // 提取 REALM 和 NONCE
        for (attr_type, value) in &attrs {
            match *attr_type {
                ATTR_REALM => {
                    self.realm = String::from_utf8_lossy(value).to_string();
                }
                ATTR_NONCE => {
                    self.nonce = String::from_utf8_lossy(value).to_string();
                }
                _ => {}
            }
        }

        if self.realm.is_empty() || self.nonce.is_empty() {
            return Err(anyhow::anyhow!("TURN 服务器未返回 REALM 或 NONCE"));
        }

        // 计算认证密钥
        self.auth_key = Some(compute_auth_key(&self.username, &self.realm, &self.password));

        // 第二次请求（带认证）
        let tx_id2 = generate_transaction_id();
        let transport_attr = add_attr(ATTR_REQUESTED_TRANSPORT, &TRANSPORT_UDP.to_be_bytes());
        let lifetime_attr = add_attr(ATTR_LIFETIME, &600u32.to_be_bytes()); // 10分钟

        // 构建不含 MESSAGE-INTEGRITY 的消息，然后插入
        let username_attr = add_attr(ATTR_USERNAME, self.username.as_bytes());
        let realm_attr = add_attr(ATTR_REALM, self.realm.as_bytes());
        let nonce_attr = add_attr(ATTR_NONCE, self.nonce.as_bytes());

        // 先构建临时消息计算 MESSAGE-INTEGRITY
        // 注意: 必须使用 build_stun_message_for_integrity, 长度字段需包含 MESSAGE-INTEGRITY 属性 (24 字节)
        let temp_msg = build_stun_message_for_integrity(
            MSG_ALLOCATE_REQUEST,
            &[username_attr.clone(), realm_attr.clone(), nonce_attr.clone(), lifetime_attr.clone(), transport_attr.clone()],
            tx_id2,
        );

        let integrity = compute_message_integrity(self.auth_key.as_ref().unwrap(), &temp_msg);
        let integrity_attr = add_attr(ATTR_MESSAGE_INTEGRITY, &integrity);

        // 重新构建含 MESSAGE-INTEGRITY 的消息
        // 此时长度字段 = 原 attrs 长度 + 24 (integrity_attr) = 与 temp_msg 长度字段一致
        let msg = build_stun_message(
            MSG_ALLOCATE_REQUEST,
            &[username_attr, realm_attr, nonce_attr, lifetime_attr, transport_attr, integrity_attr],
            tx_id2,
        );

        let response = self.send_and_recv(msg).await?;
        let resp_type = u16::from_be_bytes([response[0], response[1]]);

        if resp_type == MSG_ALLOCATE_SUCCESS {
            self.parse_allocation_response(&response, &tx_id2)
        } else {
            let mut error_msg = String::from("未知错误");
            let resp_attrs = parse_stun_attributes(&response);
            for (attr_type, value) in &resp_attrs {
                if *attr_type == 0x000B {
                    // ERROR-CODE
                    error_msg = String::from_utf8_lossy(value).to_string();
                }
            }
            Err(anyhow::anyhow!("TURN Allocate 认证失败: {}", error_msg))
        }
    }

    /// 解析 Allocate 成功响应
    fn parse_allocation_response(&mut self, response: &[u8], tx_id: &[u8; 12]) -> anyhow::Result<TurnAllocation> {
        let attrs = parse_stun_attributes(response);
        let mut relayed_addr = None;
        let mut mapped_addr = None;
        let mut lifetime = 600u32;

        for (attr_type, value) in &attrs {
            match *attr_type {
                ATTR_XOR_RELAYED_ADDRESS => {
                    if value.len() >= 4 {
                        let family = value[1];
                        relayed_addr = decode_xor_addr(family, &value[2..4], &value[4..], tx_id);
                    }
                }
                ATTR_XOR_MAPPED_ADDRESS => {
                    if value.len() >= 4 {
                        let family = value[1];
                        mapped_addr = decode_xor_addr(family, &value[2..4], &value[4..], tx_id);
                    }
                }
                ATTR_LIFETIME => {
                    if value.len() >= 4 {
                        lifetime = u32::from_be_bytes([value[0], value[1], value[2], value[3]]);
                    }
                }
                _ => {}
            }
        }

        let relayed = relayed_addr.ok_or_else(|| anyhow::anyhow!("TURN 响应缺少 XOR-RELAYED-ADDRESS"))?;
        let mapped = mapped_addr.unwrap_or(relayed);

        let allocation = TurnAllocation {
            relayed_addr: relayed,
            mapped_addr: mapped,
            lifetime,
        };

        self.allocation = Some(allocation.clone());
        tracing::info!("TURN 分配成功: 中继地址={}, 映射地址={}, 生命周期={}s", relayed, mapped, lifetime);

        Ok(allocation)
    }

    /// 创建权限（允许对端发数据到本机中继地址）
    pub async fn create_permission(&mut self, peer_addr: SocketAddr) -> anyhow::Result<()> {
        let tx_id = generate_transaction_id();
        let peer_addr_attr = add_attr(ATTR_XOR_PEER_ADDRESS, &encode_xor_addr(peer_addr, &tx_id));

        let username_attr = add_attr(ATTR_USERNAME, self.username.as_bytes());
        let realm_attr = add_attr(ATTR_REALM, self.realm.as_bytes());
        let nonce_attr = add_attr(ATTR_NONCE, self.nonce.as_bytes());

        let temp_msg = build_stun_message_for_integrity(
            MSG_CREATE_PERMISSION_REQUEST,
            &[username_attr.clone(), realm_attr.clone(), nonce_attr.clone(), peer_addr_attr.clone()],
            tx_id,
        );

        let integrity = compute_message_integrity(self.auth_key.as_ref().unwrap(), &temp_msg);
        let integrity_attr = add_attr(ATTR_MESSAGE_INTEGRITY, &integrity);

        let msg = build_stun_message(
            MSG_CREATE_PERMISSION_REQUEST,
            &[username_attr, realm_attr, nonce_attr, peer_addr_attr, integrity_attr],
            tx_id,
        );

        let response = self.send_and_recv(msg).await?;
        let resp_type = u16::from_be_bytes([response[0], response[1]]);

        if resp_type == MSG_CREATE_PERMISSION_SUCCESS {
            tracing::info!("TURN CreatePermission 成功: peer={}", peer_addr);
            Ok(())
        } else {
            Err(anyhow::anyhow!("TURN CreatePermission 失败"))
        }
    }

    /// 绑定 Channel（高效数据转发通道）
    pub async fn channel_bind(&mut self, peer_addr: SocketAddr) -> anyhow::Result<u16> {
        let channel = self.next_channel;
        self.next_channel += 1;
        if self.next_channel >= 0x7FFF {
            self.next_channel = CHANNEL_DATA_PREFIX;
        }

        let tx_id = generate_transaction_id();
        let channel_attr = add_attr(ATTR_CHANNEL_NUMBER, &channel.to_be_bytes());
        let peer_addr_attr = add_attr(ATTR_XOR_PEER_ADDRESS, &encode_xor_addr(peer_addr, &tx_id));

        let username_attr = add_attr(ATTR_USERNAME, self.username.as_bytes());
        let realm_attr = add_attr(ATTR_REALM, self.realm.as_bytes());
        let nonce_attr = add_attr(ATTR_NONCE, self.nonce.as_bytes());

        let temp_msg = build_stun_message_for_integrity(
            MSG_CHANNEL_BIND_REQUEST,
            &[username_attr.clone(), realm_attr.clone(), nonce_attr.clone(), channel_attr.clone(), peer_addr_attr.clone()],
            tx_id,
        );

        let integrity = compute_message_integrity(self.auth_key.as_ref().unwrap(), &temp_msg);
        let integrity_attr = add_attr(ATTR_MESSAGE_INTEGRITY, &integrity);

        let msg = build_stun_message(
            MSG_CHANNEL_BIND_REQUEST,
            &[username_attr, realm_attr, nonce_attr, channel_attr, peer_addr_attr, integrity_attr],
            tx_id,
        );

        let response = self.send_and_recv(msg).await?;
        let resp_type = u16::from_be_bytes([response[0], response[1]]);

        if resp_type == MSG_CHANNEL_BIND_SUCCESS {
            tracing::info!("TURN ChannelBind 成功: channel={}, peer={}", channel, peer_addr);
            Ok(channel)
        } else {
            Err(anyhow::anyhow!("TURN ChannelBind 失败"))
        }
    }

    /// 通过 ChannelData 发送数据（最高效方式）
    pub async fn send_channel_data(&self, channel: u16, data: &[u8]) -> anyhow::Result<()> {
        let mut msg = Vec::with_capacity(4 + data.len());
        msg.extend_from_slice(&channel.to_be_bytes());
        msg.extend_from_slice(&(data.len() as u16).to_be_bytes());
        msg.extend_from_slice(data);

        self.socket.send_to(&msg, self.server_addr).await?;
        Ok(())
    }

    /// 直接发送原始 UDP 数据到 TURN 服务器（用于已构建好的 ChannelData 消息）
    pub async fn send_channel_data_raw(&self, data: &[u8]) -> anyhow::Result<()> {
        self.socket.send_to(data, self.server_addr).await?;
        Ok(())
    }

    /// 通过 Send Indication 发送数据（不需要 ChannelBind）
    pub async fn send_indication(&self, peer_addr: SocketAddr, data: &[u8], tx_id: [u8; 12]) -> anyhow::Result<()> {
        let peer_addr_attr = add_attr(ATTR_XOR_PEER_ADDRESS, &encode_xor_addr(peer_addr, &tx_id));
        let data_attr = add_attr(ATTR_DATA, data);

        let msg = build_stun_message(MSG_SEND_INDICATION, &[peer_addr_attr, data_attr], tx_id);
        self.socket.send_to(&msg, self.server_addr).await?;
        Ok(())
    }

    /// 接收数据（ChannelData 或 Data Indication）
    /// Bug N-06 修复(方案B): 动态缓冲区管理 - 数据包超过缓冲区时返回错误并记录,
    /// 不再静默返回旧数据. 使用 Vec<u8> 支持动态扩容, 最大 65535 字节.
    pub async fn recv_data(&self, buf: &mut [u8]) -> anyhow::Result<(usize, Option<SocketAddr>)> {
        // Bug N-06 修复: 使用动态缓冲区接收, 避免数据包超过 buf 时返回旧数据
        let mut recv_buf = vec![0u8; 65535]; // UDP 最大包大小
        let (len, _from) = self.socket.recv_from(&mut recv_buf).await?;

        if len < 4 { return Err(anyhow::anyhow!("数据太短")); }

        let msg_type_or_channel = u16::from_be_bytes([recv_buf[0], recv_buf[1]]);

        // ChannelData: channel number 在 0x4000-0x7FFF
        if msg_type_or_channel >= CHANNEL_DATA_PREFIX && msg_type_or_channel < 0x8000 {
            let data_len = u16::from_be_bytes([recv_buf[2], recv_buf[3]]) as usize;
            if data_len + 4 <= len {
                // Bug N-06 修复: 数据包超过 buf 时返回错误, 不静默返回旧数据
                if data_len > buf.len() {
                    tracing::error!(
                        "TURN ChannelData 数据包 ({}) 超过接收缓冲区 ({}), 丢弃",
                        data_len, buf.len()
                    );
                    return Err(anyhow::anyhow!(
                        "TURN 数据包大小 {} 超过缓冲区 {}", data_len, buf.len()
                    ));
                }
                buf[..data_len].copy_from_slice(&recv_buf[4..4 + data_len]);
                return Ok((data_len, None));
            }
        }

        // Data Indication
        if msg_type_or_channel == MSG_DATA_INDICATION && len >= 20 {
            let tx_id: [u8; 12] = recv_buf[8..20].try_into().unwrap_or([0u8; 12]);
            let attrs = parse_stun_attributes(&recv_buf[..len]);

            let mut peer_addr = None;
            let mut data_len = 0;

            for (attr_type, value) in &attrs {
                match *attr_type {
                    ATTR_XOR_PEER_ADDRESS => {
                        if value.len() >= 4 {
                            peer_addr = decode_xor_addr(value[1], &value[2..4], &value[4..], &tx_id);
                        }
                    }
                    ATTR_DATA => {
                        data_len = value.len();
                        // Bug N-06 修复: 数据包超过 buf 时返回错误
                        if data_len > buf.len() {
                            tracing::error!(
                                "TURN Data Indication 数据包 ({}) 超过接收缓冲区 ({}), 丢弃",
                                data_len, buf.len()
                            );
                            return Err(anyhow::anyhow!(
                                "TURN 数据包大小 {} 超过缓冲区 {}", data_len, buf.len()
                            ));
                        }
                        buf[..data_len].copy_from_slice(value);
                    }
                    _ => {}
                }
            }

            if data_len > 0 {
                return Ok((data_len, peer_addr));
            }
        }

        Err(anyhow::anyhow!("未识别的 TURN 数据包"))
    }

    /// 刷新分配 (RFC 5766 §7: Refresh Request)
    /// 必须使用与 Allocate 相同的 5-tuple (同一 socket), 否则服务器无法识别分配
    /// 此方法内部处理 401 认证挑战和 438 Stale Nonce 重试
    pub async fn refresh(&mut self) -> anyhow::Result<u32> {
        // 如果尚未认证 (auth_key 为 None), 先执行 401 握手
        if self.auth_key.is_none() {
            self.perform_auth_handshake(MSG_REFRESH_REQUEST, &[]).await?;
        }

        match self.send_refresh_request().await {
            Ok(lifetime) => Ok(lifetime),
            Err(TurnRefreshError::StaleNonce) => {
                // 438 Stale Nonce: 重新获取 nonce 后重试一次
                tracing::warn!("TURN Refresh 收到 438 Stale Nonce, 重新认证");
                self.perform_auth_handshake(MSG_REFRESH_REQUEST, &[]).await?;
                self.send_refresh_request().await.map_err(|e| anyhow::anyhow!("TURN Refresh 重试失败: {:?}", e))
            }
            Err(TurnRefreshError::Other(e)) => Err(e),
        }
    }

    /// 执行 401 认证握手 (发送无认证请求, 解析 REALM/NONCE, 计算 auth_key)
    async fn perform_auth_handshake(&mut self, msg_type: u16, extra_attrs: &[Vec<u8>]) -> anyhow::Result<()> {
        let tx_id = generate_transaction_id();
        let mut attrs = extra_attrs.to_vec();
        attrs.push(add_attr(ATTR_LIFETIME, &600u32.to_be_bytes()));
        let msg = build_stun_message(msg_type, &attrs, tx_id);

        let response = self.send_and_recv(msg).await?;
        let resp_type = u16::from_be_bytes([response[0], response[1]]);

        if resp_type != MSG_ALLOCATE_ERROR && resp_type != 0x0114 {
            // 非 401 错误响应, 可能服务器未启用认证
            let resp_attrs = parse_stun_attributes(&response);
            for (attr_type, value) in &resp_attrs {
                if *attr_type == ATTR_REALM {
                    self.realm = String::from_utf8_lossy(value).to_string();
                } else if *attr_type == ATTR_NONCE {
                    self.nonce = String::from_utf8_lossy(value).to_string();
                }
            }
        } else {
            // 解析 401 响应中的 REALM 和 NONCE
            let resp_attrs = parse_stun_attributes(&response);
            for (attr_type, value) in &resp_attrs {
                if *attr_type == ATTR_REALM {
                    self.realm = String::from_utf8_lossy(value).to_string();
                } else if *attr_type == ATTR_NONCE {
                    self.nonce = String::from_utf8_lossy(value).to_string();
                }
            }
        }

        if self.realm.is_empty() || self.nonce.is_empty() {
            return Err(anyhow::anyhow!("TURN 认证握手: 服务器未返回 REALM 或 NONCE"));
        }

        self.auth_key = Some(compute_auth_key(&self.username, &self.realm, &self.password));
        Ok(())
    }

    /// 发送已认证的 Refresh 请求
    async fn send_refresh_request(&mut self) -> Result<u32, TurnRefreshError> {
        let tx_id = generate_transaction_id();
        let lifetime_attr = add_attr(ATTR_LIFETIME, &600u32.to_be_bytes());

        let username_attr = add_attr(ATTR_USERNAME, self.username.as_bytes());
        let realm_attr = add_attr(ATTR_REALM, self.realm.as_bytes());
        let nonce_attr = add_attr(ATTR_NONCE, self.nonce.as_bytes());

        let temp_msg = build_stun_message_for_integrity(
            MSG_REFRESH_REQUEST,
            &[username_attr.clone(), realm_attr.clone(), nonce_attr.clone(), lifetime_attr.clone()],
            tx_id,
        );

        let integrity = compute_message_integrity(self.auth_key.as_ref().ok_or_else(|| {
            TurnRefreshError::Other(anyhow::anyhow!("auth_key 未初始化"))
        })?, &temp_msg);
        let integrity_attr = add_attr(ATTR_MESSAGE_INTEGRITY, &integrity);

        let msg = build_stun_message(
            MSG_REFRESH_REQUEST,
            &[username_attr, realm_attr, nonce_attr, lifetime_attr, integrity_attr],
            tx_id,
        );

        let response = self.send_and_recv(msg).await.map_err(TurnRefreshError::Other)?;
        let resp_type = u16::from_be_bytes([response[0], response[1]]);

        if resp_type == MSG_REFRESH_SUCCESS {
            let attrs = parse_stun_attributes(&response);
            for (attr_type, value) in &attrs {
                if *attr_type == ATTR_LIFETIME && value.len() >= 4 {
                    let lifetime = u32::from_be_bytes([value[0], value[1], value[2], value[3]]);
                    if let Some(ref mut alloc) = self.allocation {
                        alloc.lifetime = lifetime;
                    }
                    return Ok(lifetime);
                }
            }
            Ok(600)
        } else {
            // 检查是否为 438 Stale Nonce (错误码 438)
            let resp_attrs = parse_stun_attributes(&response);
            let mut error_code = 0u16;
            for (attr_type, value) in &resp_attrs {
                if *attr_type == 0x000B && value.len() >= 4 {
                    // ERROR-CODE: 前 2 字节保留, 后 2 字节为 Class*100 + Number
                    error_code = u16::from_be_bytes([value[2], value[3]]);
                }
            }
            if error_code == 438 {
                return Err(TurnRefreshError::StaleNonce);
            }
            Err(TurnRefreshError::Other(anyhow::anyhow!("TURN Refresh 失败, 错误码: {}", error_code)))
        }
    }

    /// 获取中继地址
    pub fn relayed_addr(&self) -> Option<SocketAddr> {
        self.allocation.as_ref().map(|a| a.relayed_addr)
    }

    /// 获取 UDP socket 的本地地址
    pub async fn local_addr(&self) -> anyhow::Result<SocketAddr> {
        Ok(self.socket.local_addr()?)
    }

    /// 获取 socket 引用（用于 select/recv 等操作）
    pub fn socket(&self) -> &UdpSocket {
        &self.socket
    }

    /// 获取 TURN 服务器地址
    pub fn server_addr(&self) -> SocketAddr {
        self.server_addr
    }
}

// ======================== TURN 隧道桥接 ========================

/// 运行 TURN 中继隧道
/// 本地 Minecraft 数据 ↔ TURN 中继 ↔ 远端
///
/// Bug-013 修复说明:
/// TURN 分配 (Allocation) 绑定到 5-tuple (源 IP/Port + 目的 IP/Port + 协议),
/// Refresh 请求必须从同一 socket 发出, 否则服务器无法识别分配.
/// 因此移除了独立的 refresh_client, 改为在同一个 select! 循环中处理刷新定时器.
pub async fn run_turn_relay_tunnel(
    turn_config: TurnConfig,
    mc_port: u16,
    peer_relayed_addr: SocketAddr,
    room_code: String,
    crypto: CryptoCtx,
    mut shutdown_rx: tokio::sync::watch::Receiver<bool>,
) -> anyhow::Result<()> {
    // 1. 建立 TURN 分配
    let mut client = TurnClient::new(&turn_config).await?;
    let allocation = client.allocate().await?;
    tracing::info!("TURN 中继地址: {}", allocation.relayed_addr);

    // 2. 创建权限
    client.create_permission(peer_relayed_addr).await?;

    // 3. 绑定 Channel
    let channel = client.channel_bind(peer_relayed_addr).await?;

    // 4. 连接本地 Minecraft 服务器
    let mc_stream = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::net::TcpStream::connect(format!("127.0.0.1:{}", mc_port)),
    ).await??;

    tracing::info!("已连接本地 Minecraft 服务器: 127.0.0.1:{}", mc_port);

    let (mut mc_read, mut mc_write) = tokio::io::split(mc_stream);

    // 5. 双向转发 + 刷新定时器, 在同一 select! 中处理
    // Refresh 必须使用同一 client (同一 socket), 否则服务器无法识别分配
    let refresh_interval = Duration::from_secs(
        (allocation.lifetime as u64 / 2).max(60).min(300),
    );
    let mut refresh_timer = tokio::time::interval(refresh_interval);
    // 第一次 tick 立即返回, 跳过以避免立即刷新
    refresh_timer.tick().await;

    let mut mc_buf = vec![0u8; 65536];
    let mut turn_buf = vec![0u8; 65536];

    let tunnel_result: anyhow::Result<()> = async {
        loop {
            tokio::select! {
                // 关闭信号
                _ = shutdown_rx.changed(), if *shutdown_rx.borrow() => {
                    tracing::info!("TURN 隧道收到关闭信号");
                    break;
                }
                // MC → TURN
                mc_result = mc_read.read(&mut mc_buf) => {
                    match mc_result {
                        Ok(0) => {
                            tracing::info!("MC→TURN: 连接关闭");
                            break;
                        }
                        Ok(n) => {
                            if let Ok(encrypted) = crypto.encrypt(&mc_buf[..n]) {
                                let channel_bytes = channel.to_be_bytes();
                                let len_bytes = (encrypted.len() as u16).to_be_bytes();
                                let mut msg = Vec::with_capacity(4 + encrypted.len());
                                msg.extend_from_slice(&channel_bytes);
                                msg.extend_from_slice(&len_bytes);
                                msg.extend_from_slice(&encrypted);
                                if client.send_channel_data_raw(&msg).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Err(e) => {
                            tracing::warn!("MC→TURN: 读取错误: {}", e);
                            break;
                        }
                    }
                }
                // TURN → MC
                turn_result = client.recv_data(&mut turn_buf) => {
                    match turn_result {
                        Ok((n, _peer)) => {
                            if let Ok(decrypted) = crypto.decrypt(&turn_buf[..n]) {
                                if mc_write.write_all(&decrypted).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Err(e) => {
                            tracing::warn!("TURN→MC: 接收错误: {}", e);
                            break;
                        }
                    }
                }
                // 刷新定时器
                _ = refresh_timer.tick() => {
                    match client.refresh().await {
                        Ok(lifetime) => {
                            tracing::debug!("TURN Refresh 成功, 新生命周期: {}s", lifetime);
                        }
                        Err(e) => {
                            tracing::error!("TURN Refresh 失败, 隧道可能中断: {}", e);
                            // 不立即 break, 给数据通道一个机会自然失败
                        }
                    }
                }
            }
        }
        Ok(())
    }.await;

    let _ = tunnel_result;
    tracing::info!("TURN 隧道结束");
    Ok(())
}

/// 快速检测 TURN 服务器是否可用
pub async fn check_turn_server(addr: &str, username: &str, password: &str) -> anyhow::Result<bool> {
    let config = TurnConfig {
        server_addr: addr.to_string(),
        username: username.to_string(),
        password: password.to_string(),
        local_port: 0,
    };

    let result = tokio::time::timeout(Duration::from_secs(8), async {
        let mut client = TurnClient::new(&config).await?;
        let _allocation = client.allocate().await?;
        anyhow::Ok(())
    }).await;

    match result {
        Ok(Ok(_)) => Ok(true),
        Ok(Err(e)) => {
            tracing::warn!("TURN 服务器 {} 不可用: {}", addr, e);
            Ok(false)
        }
        Err(_) => {
            tracing::warn!("TURN 服务器 {} 连接超时", addr);
            Ok(false)
        }
    }
}
