//! STUN 客户端 - RFC 5389 标准 NAT 检测
//! 通过 STUN 服务器探测公网映射地址，精确分类 NAT 类型
//!
//! STUN 消息格式（RFC 5389）：
//! [2字节 类型][2字节 长度][4字节 Magic Cookie][12字节 事务ID][属性...]
//!
//! Binding Request:  type=0x0001
//! Binding Response: type=0x0101
//!
//! 属性:
//!   MAPPED-ADDRESS:     0x0001 (旧版)
//!   XOR-MAPPED-ADDRESS: 0x0020 (推荐)
//!
//! XOR-MAPPED-ADDRESS 编码:
//!   [1字节 保留0][1字节 family(1=IPv4,2=IPv6)][2字节 xor_port][4/16字节 xor_addr]
//!   xor_port = port ^ 0x2119
//!   xor_addr = addr ^ magic_cookie

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use rand::RngCore;
use tokio::net::UdpSocket;

use super::NatType;

// ======================== 常量 ========================

/// STUN Magic Cookie (RFC 5389)
const STUN_MAGIC_COOKIE: u32 = 0x2112A442;

/// STUN Binding Request 消息类型
const STUN_BINDING_REQUEST: u16 = 0x0001;

/// STUN Binding Response 消息类型
const STUN_BINDING_RESPONSE: u16 = 0x0101;

/// XOR-MAPPED-ADDRESS 属性类型
const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

/// MAPPED-ADDRESS 属性类型（旧版，作为备选）
const ATTR_MAPPED_ADDRESS: u16 = 0x0001;

/// STUN 消息头大小
const STUN_HEADER_SIZE: usize = 20;

/// STUN 接收超时
const STUN_RECV_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// 公共 STUN 服务器列表
const STUN_SERVERS: &[&str] = &[
    "stun.l.google.com:19302",
    "stun1.l.google.com:19302",
    "stun2.l.google.com:19302",
    "stun3.l.google.com:19302",
    "stun4.l.google.com:19302",
    "stun.stunprotocol.org:3478",
    "stun.voip.eutelia.it:3478",
    "stun.sonetel.com:3478",
];

// ======================== STUN 消息构建 ========================

/// 构建 STUN Binding 请求
/// 格式: [2字节 类型=0x0001][2字节 长度=0x0000][4字节 Magic Cookie][12字节 事务ID]
fn build_binding_request() -> Vec<u8> {
    let mut msg = Vec::with_capacity(STUN_HEADER_SIZE);
    // 消息类型：Binding Request (0x0001)
    msg.extend_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    // 消息长度：0（无属性）
    msg.extend_from_slice(&0u16.to_be_bytes());
    // Magic Cookie
    msg.extend_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    // 事务 ID：12 字节随机数
    let mut txn_id = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut txn_id);
    msg.extend_from_slice(&txn_id);
    msg
}

// ======================== STUN 响应解析 ========================

/// 解析 STUN Binding 响应，提取映射地址
/// 优先使用 XOR-MAPPED-ADDRESS (0x0020)，备选 MAPPED-ADDRESS (0x0001)
fn parse_binding_response(data: &[u8], txn_id: &[u8; 12]) -> anyhow::Result<SocketAddr> {
    if data.len() < STUN_HEADER_SIZE {
        return Err(anyhow::anyhow!("STUN 响应太短: {} 字节", data.len()));
    }

    // 验证消息类型
    let msg_type = u16::from_be_bytes([data[0], data[1]]);
    if msg_type != STUN_BINDING_RESPONSE {
        return Err(anyhow::anyhow!("非 Binding Response: 0x{:04X}", msg_type));
    }

    // 验证 Magic Cookie
    let cookie = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    if cookie != STUN_MAGIC_COOKIE {
        return Err(anyhow::anyhow!("Magic Cookie 不匹配: 0x{:08X}", cookie));
    }

    // 验证事务 ID
    if &data[8..20] != txn_id {
        return Err(anyhow::anyhow!("事务 ID 不匹配"));
    }

    let msg_len = u16::from_be_bytes([data[2], data[3]]) as usize;
    if data.len() < STUN_HEADER_SIZE + msg_len {
        return Err(anyhow::anyhow!("消息不完整"));
    }

    // 遍历属性，优先找 XOR-MAPPED-ADDRESS
    let mut xor_mapped: Option<SocketAddr> = None;
    let mut mapped: Option<SocketAddr> = None;

    let mut offset = STUN_HEADER_SIZE;
    while offset + 4 <= STUN_HEADER_SIZE + msg_len {
        let attr_type = u16::from_be_bytes([data[offset], data[offset + 1]]);
        let attr_len = u16::from_be_bytes([data[offset + 2], data[offset + 3]]) as usize;

        if offset + 4 + attr_len > data.len() {
            break;
        }

        let attr_data = &data[offset + 4..offset + 4 + attr_len];

        match attr_type {
            ATTR_XOR_MAPPED_ADDRESS => {
                // Bug N-01 修复(方案B): 传递 txn_id 用于完整的 IPv6 XOR 解码
                if let Ok(addr) = parse_xor_mapped_address(attr_data, txn_id) {
                    xor_mapped = Some(addr);
                }
            }
            ATTR_MAPPED_ADDRESS => {
                if let Ok(addr) = parse_mapped_address(attr_data) {
                    mapped = Some(addr);
                }
            }
            _ => {}
        }

        // 属性按 4 字节对齐
        offset += 4 + attr_len;
        // 补齐到 4 字节边界
        while offset % 4 != 0 {
            offset += 1;
        }
    }

    // 优先返回 XOR-MAPPED-ADDRESS
    if let Some(addr) = xor_mapped {
        return Ok(addr);
    }
    if let Some(addr) = mapped {
        return Ok(addr);
    }

    Err(anyhow::anyhow!("未找到映射地址属性"))
}

/// 解析 XOR-MAPPED-ADDRESS 属性
/// 编码: [1字节 保留0][1字节 family][2字节 xor_port][4/16字节 xor_addr]
/// xor_port = port ^ (magic_cookie >> 16)
/// xor_addr (IPv4) = addr ^ magic_cookie
/// xor_addr (IPv6) = addr ^ (magic_cookie || txn_id)  [RFC 5389]
/// Bug N-01 修复(方案B): 严格遵循 RFC 5389 规范, IPv6 地址 16 字节全部与
/// 魔法 cookie (4 字节) + 事务 ID (12 字节) 拼接后做 XOR.
fn parse_xor_mapped_address(data: &[u8], txn_id: &[u8; 12]) -> anyhow::Result<SocketAddr> {
    if data.len() < 4 {
        return Err(anyhow::anyhow!("XOR-MAPPED-ADDRESS 属性太短"));
    }

    let family = data[1];
    let xor_port = u16::from_be_bytes([data[2], data[3]]);
    let port = xor_port ^ (STUN_MAGIC_COOKIE >> 16) as u16;

    match family {
        0x01 => {
            // IPv4
            if data.len() < 8 {
                return Err(anyhow::anyhow!("IPv4 XOR-MAPPED-ADDRESS 数据不完整"));
            }
            let xor_addr = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
            let addr = xor_addr ^ STUN_MAGIC_COOKIE;
            let ip = Ipv4Addr::from(addr);
            Ok(SocketAddr::new(IpAddr::V4(ip), port))
        }
        0x02 => {
            // IPv6
            if data.len() < 20 {
                return Err(anyhow::anyhow!("IPv6 XOR-MAPPED-ADDRESS 数据不完整"));
            }
            // Bug N-01 修复: IPv6 XOR 使用 magic_cookie (4字节) + txn_id (12字节) = 16 字节
            let mut addr_bytes = [0u8; 16];
            addr_bytes.copy_from_slice(&data[4..20]);
            // 构造 XOR key: magic_cookie (4 字节) + txn_id (12 字节) = 16 字节
            let mut xor_key = [0u8; 16];
            xor_key[0..4].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
            xor_key[4..16].copy_from_slice(txn_id);
            for i in 0..16 {
                addr_bytes[i] ^= xor_key[i];
            }
            let ip = Ipv6Addr::from(addr_bytes);
            // Bug N-01 修复: 验证地址合法性 (不应为 ::)
            if ip.is_unspecified() {
                return Err(anyhow::anyhow!("IPv6 地址解析结果为 :: (未指定地址), 可能解码错误"));
            }
            Ok(SocketAddr::new(IpAddr::V6(ip), port))
        }
        _ => Err(anyhow::anyhow!("未知地址族: {}", family)),
    }
}

/// 解析 MAPPED-ADDRESS 属性（旧版，非 XOR）
/// 编码: [1字节 保留0][1字节 family][2字节 port][4/16字节 addr]
fn parse_mapped_address(data: &[u8]) -> anyhow::Result<SocketAddr> {
    if data.len() < 4 {
        return Err(anyhow::anyhow!("MAPPED-ADDRESS 属性太短"));
    }

    let family = data[1];
    let port = u16::from_be_bytes([data[2], data[3]]);

    match family {
        0x01 => {
            if data.len() < 8 {
                return Err(anyhow::anyhow!("IPv4 MAPPED-ADDRESS 数据不完整"));
            }
            let addr = Ipv4Addr::new(data[4], data[5], data[6], data[7]);
            Ok(SocketAddr::new(IpAddr::V4(addr), port))
        }
        0x02 => {
            if data.len() < 20 {
                return Err(anyhow::anyhow!("IPv6 MAPPED-ADDRESS 数据不完整"));
            }
            let mut addr_bytes = [0u8; 16];
            addr_bytes.copy_from_slice(&data[4..20]);
            let addr = Ipv6Addr::from(addr_bytes);
            Ok(SocketAddr::new(IpAddr::V6(addr), port))
        }
        _ => Err(anyhow::anyhow!("未知地址族: {}", family)),
    }
}

// ======================== STUN Binding 请求 ========================

/// 发送 STUN Binding 请求并获取映射地址
/// `server` - STUN 服务器地址（如 "stun.l.google.com:19302"）
/// `local_port` - 本地绑定的 UDP 端口，0 表示自动分配
/// 最多重试 3 次，指数退避（1s, 2s, 4s）
pub async fn stun_binding(server: &str, local_port: u16) -> anyhow::Result<SocketAddr> {
    // 解析服务器地址
    let server_addr = resolve_stun_server(server).await?;

    // 绑定本地 UDP 端口
    let bind_addr = if local_port == 0 {
        "0.0.0.0:0".to_string()
    } else {
        format!("0.0.0.0:{}", local_port)
    };
    let socket = UdpSocket::bind(&bind_addr).await?;

    let retries: &[std::time::Duration] = &[
        std::time::Duration::from_secs(1),
        std::time::Duration::from_secs(2),
        std::time::Duration::from_secs(4),
    ];

    for (attempt, &delay) in retries.iter().enumerate() {
        // 构建 Binding Request
        let request = build_binding_request();
        // 保存事务 ID（最后 12 字节）
        let txn_id: [u8; 12] = request[8..20].try_into()?;

        // 发送请求
        socket.send_to(&request, server_addr).await?;

        // 接收响应
        let mut buf = [0u8; 576]; // STUN 消息最大 576 字节（RFC 5389 建议）
        let result = tokio::time::timeout(STUN_RECV_TIMEOUT, socket.recv_from(&mut buf)).await;

        match result {
            Ok(Ok((n, _from))) => {
                return parse_binding_response(&buf[..n], &txn_id);
            }
            Ok(Err(e)) => {
                tracing::warn!("STUN 接收错误 (服务器: {}, 第 {} 次尝试): {}", server, attempt + 1, e);
            }
            Err(_) => {
                tracing::warn!("STUN 请求超时 (服务器: {}, 第 {} 次尝试)", server, attempt + 1);
            }
        }

        // 退避等待
        if attempt < retries.len() - 1 {
            tokio::time::sleep(delay).await;
        }
    }

    Err(anyhow::anyhow!("STUN 请求失败，已重试 3 次（服务器: {}）", server))
}

/// 使用已绑定的 UDP socket 发送 STUN Binding 请求
/// 用于 NAT 检测时复用同一本地端口
/// 最多重试 3 次，指数退避（1s, 2s, 4s）
async fn stun_binding_with_socket(
    socket: &UdpSocket,
    server_addr: SocketAddr,
) -> anyhow::Result<SocketAddr> {
    let retries: &[std::time::Duration] = &[
        std::time::Duration::from_secs(1),
        std::time::Duration::from_secs(2),
        std::time::Duration::from_secs(4),
    ];

    for (attempt, &delay) in retries.iter().enumerate() {
        // 构建 Binding Request
        let request = build_binding_request();
        let txn_id: [u8; 12] = request[8..20].try_into()?;

        // 发送请求
        socket.send_to(&request, server_addr).await?;

        // 接收响应
        let mut buf = [0u8; 576];
        let result = tokio::time::timeout(STUN_RECV_TIMEOUT, socket.recv_from(&mut buf)).await;

        match result {
            Ok(Ok((n, _from))) => {
                return parse_binding_response(&buf[..n], &txn_id);
            }
            Ok(Err(e)) => {
                tracing::warn!("STUN 接收错误 (第 {} 次尝试): {}", attempt + 1, e);
            }
            Err(_) => {
                tracing::warn!("STUN 请求超时 (第 {} 次尝试)", attempt + 1);
            }
        }

        // 退避等待
        if attempt < retries.len() - 1 {
            tokio::time::sleep(delay).await;
        }
    }

    Err(anyhow::anyhow!("STUN 请求失败，已重试 3 次"))
}

// ======================== NAT 类型检测 ========================

/// 完整 NAT 检测（RFC 3489 经典方法 + RFC 5389 改进）
/// 返回 (NatType, 公网地址)
///
/// 检测流程:
/// 1. 从端口 A 发 STUN Binding 到服务器 1 → 得到 mapped_addr_1
/// 2. 从端口 A 发到 STUN 服务器 2 → 得到 mapped_addr_2
///    如果 mapped_addr_1 != mapped_addr_2 → Symmetric（对称型）
/// 3. 从端口 B 发 STUN Binding → 得到 mapped_addr_3
///    如果 mapped_addr_1.ip != mapped_addr_3.ip → Symmetric
///    如果 mapped_addr_1 == mapped_addr_3 → FullCone（完全锥形）
///    否则 → PortRestrictedCone（端口受限锥形）
pub async fn detect_nat_type() -> anyhow::Result<(NatType, Option<SocketAddr>)> {
    // ---- 第一步：从端口 A 发送到 STUN 服务器 1 ----
    let server1_addr = resolve_stun_server(STUN_SERVERS[0]).await?;
    let server2_addr = resolve_stun_server(STUN_SERVERS[1]).await?;

    // 绑定端口 A
    let socket_a = UdpSocket::bind("0.0.0.0:0").await?;
    let local_port_a = socket_a.local_addr()?.port();

    let addr1 = match stun_binding_with_socket(&socket_a, server1_addr).await {
        Ok(addr) => addr,
        Err(e) => {
            tracing::warn!("STUN 服务器 1 探测失败: {}", e);
            return Ok((NatType::Unknown, None));
        }
    };
    tracing::info!("NAT 探测 #1 (端口 {} → 服务器 1): {}", local_port_a, addr1);

    // ---- 第二步：从端口 A 发送到 STUN 服务器 2 ----
    let addr2 = match stun_binding_with_socket(&socket_a, server2_addr).await {
        Ok(addr) => addr,
        Err(e) => {
            tracing::warn!("STUN 服务器 2 探测失败: {}, 使用服务器 1 重试", e);
            // 重试：用同一个 socket 再发给服务器 1
            match stun_binding_with_socket(&socket_a, server1_addr).await {
                Ok(addr) => addr,
                Err(e2) => {
                    tracing::warn!("STUN 服务器 1 重试也失败: {}", e2);
                    return Ok((NatType::Unknown, Some(addr1)));
                }
            }
        }
    };
    tracing::info!("NAT 探测 #2 (端口 {} → 服务器 2): {}", local_port_a, addr2);

    // 如果两次映射地址不同 → Symmetric（对称型 NAT）
    if addr1 != addr2 {
        tracing::info!("NAT 判定: Symmetric（同端口不同目标映射不同）");
        return Ok((NatType::Symmetric, Some(addr1)));
    }

    // ---- 第三步：从不同端口 B 发送到 STUN 服务器 1 ----
    let socket_b = UdpSocket::bind("0.0.0.0:0").await?;
    let local_port_b = socket_b.local_addr()?.port();

    let addr3 = match stun_binding_with_socket(&socket_b, server1_addr).await {
        Ok(addr) => addr,
        Err(e) => {
            tracing::warn!("STUN 端口 B 探测失败: {}", e);
            // 无法判断，保守估计为 PortRestrictedCone
            return Ok((NatType::PortRestrictedCone, Some(addr1)));
        }
    };
    tracing::info!("NAT 探测 #3 (端口 {} → 服务器 1): {}", local_port_b, addr3);

    // 如果 IP 不同 → Symmetric
    if addr1.ip() != addr3.ip() {
        tracing::info!("NAT 判定: Symmetric（不同端口映射 IP 不同）");
        return Ok((NatType::Symmetric, Some(addr1)));
    }

    // 如果端口和 IP 都相同 → FullCone（完全锥形）
    if addr1 == addr3 {
        tracing::info!("NAT 判定: FullCone（不同端口映射相同）");
        return Ok((NatType::FullCone, Some(addr1)));
    }

    // 否则 → PortRestrictedCone（端口受限锥形）
    // 注：区分 RestrictedCone 和 PortRestrictedCone 需要 STUN 服务器
    // 支持 Change Request（RFC 3489），大多数公共 STUN 服务器不支持，
    // 所以统一归为 PortRestrictedCone
    tracing::info!("NAT 判定: PortRestrictedCone（不同端口映射端口不同）");
    Ok((NatType::PortRestrictedCone, Some(addr1)))
}

// ======================== 工具函数 ========================

/// 解析 STUN 服务器地址（DNS 解析 + 端口）
async fn resolve_stun_server(server: &str) -> anyhow::Result<SocketAddr> {
    // 尝试直接解析
    if let Ok(addr) = server.parse::<SocketAddr>() {
        return Ok(addr);
    }

    // DNS 解析
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host(server)
        .await?
        .collect();

    addrs.into_iter().next()
        .ok_or_else(|| anyhow::anyhow!("无法解析 STUN 服务器: {}", server))
}
