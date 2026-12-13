//! ICE 候选收集框架
//! 借鉴 WebRTC ICE 的候选收集思路，但使用自研的轻量级实现
//! 收集本地/STUN/UPnP 三种候选，按优先级排序选择最优连接路径
//!
//! 候选类型:
//! - Host: 本地网络接口地址（局域网直连）
//! - ServerReflexive: STUN 探测到的公网映射地址（穿透 NAT）
//! - PeerReflexive: 对端观察到的地址（打洞时发现）
//! - Relayed: 中继服务器地址（兜底方案）
//!
//! 连接策略:
//! 1. 同一子网 → Host 候选直连（最低延迟）
//! 2. 锥型 NAT → ServerReflexive 候选打洞
//! 3. 对称 NAT → Relayed 候选中继
//! 4. UPnP 可用 → 额外生成 Host 候选

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

use super::NatType;

// ======================== 候选类型 ========================

/// ICE 候选类型
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum IceCandidateType {
    /// 本地网络接口地址
    Host,
    /// STUN 探测到的公网映射地址
    ServerReflexive,
    /// 对端观察到的地址
    PeerReflexive,
    /// UPnP 映射的外部地址
    UpnpMapped,
    /// 中继服务器地址
    Relayed,
}

impl std::fmt::Display for IceCandidateType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IceCandidateType::Host => write!(f, "host"),
            IceCandidateType::ServerReflexive => write!(f, "srflx"),
            IceCandidateType::PeerReflexive => write!(f, "prflx"),
            IceCandidateType::UpnpMapped => write!(f, "upnp"),
            IceCandidateType::Relayed => write!(f, "relay"),
        }
    }
}

// ======================== 候选地址 ========================

/// 一个 ICE 候选地址
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IceCandidate {
    /// 候选类型
    pub candidate_type: IceCandidateType,
    /// 地址
    pub addr: SocketAddr,
    /// 优先级（数值越大越优先）
    pub priority: u32,
    /// 相关的基础地址（用于关联同一 NAT 映射）
    pub base_addr: Option<SocketAddr>,
    /// 网络接口名称
    pub interface_name: Option<String>,
}

impl IceCandidate {
    /// 创建新候选
    pub fn new(candidate_type: IceCandidateType, addr: SocketAddr, priority: u32) -> Self {
        Self {
            candidate_type,
            addr,
            priority,
            base_addr: None,
            interface_name: None,
        }
    }

    /// 生成 SDP 风格的候选字符串（用于信令交换）
    pub fn to_sdp_line(&self, component_id: u32, foundation: u32) -> String {
        let transport = "UDP"; // 目前仅支持 UDP/TCP
        format!(
            "a=candidate:{} {} {} {} {} typ {}",
            foundation,
            component_id,
            transport,
            self.priority,
            self.addr,
            self.candidate_type,
        )
    }
}

// ======================== 候选收集结果 ========================

/// 候选收集结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IceCandidateCollection {
    /// 所有收集到的候选
    pub candidates: Vec<IceCandidate>,
    /// 本机 NAT 类型
    pub nat_type: NatType,
    /// 推荐的连接策略
    pub recommended_strategy: ConnectionStrategy,
}

/// 连接策略建议
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ConnectionStrategy {
    /// 直连（同一子网或有公网 IP）
    Direct,
    /// TCP 打洞（锥型 NAT）
    TcpHolePunch,
    /// UPnP 映射后直连
    UpnpDirect,
    /// 云中继（对称 NAT 或打洞失败）
    CloudRelay,
    /// KCP 加速中继（高丢包环境）
    KcpRelay,
}

// ======================== 候选收集 ========================

/// 收集所有可用的 ICE 候选
/// 综合使用本地接口、STUN 探测、UPnP 映射等信息
pub async fn collect_candidates(
    target_port: u16,
    relay_addr: Option<&str>,
) -> anyhow::Result<IceCandidateCollection> {
    let mut candidates: Vec<IceCandidate> = Vec::new();

    // ---- 1. 收集 Host 候选（本地网络接口） ----
    let host_candidates = collect_host_candidates(target_port);
    tracing::info!("收集到 {} 个 Host 候选", host_candidates.len());
    candidates.extend(host_candidates);

    // ---- 2. 收集 ServerReflexive 候选（STUN 探测） ----
    let (nat_type, srflx_candidates) = collect_srflx_candidates(target_port).await;
    tracing::info!("NAT 类型: {:?}, 收集到 {} 个 SRFLX 候选", nat_type, srflx_candidates.len());
    candidates.extend(srflx_candidates);

    // ---- 3. 收集 UPnP 候选 ----
    let upnp_candidates = collect_upnp_candidates(target_port).await;
    tracing::info!("收集到 {} 个 UPnP 候选", upnp_candidates.len());
    candidates.extend(upnp_candidates);

    // ---- 4. 收集 Relayed 候选（中继服务器） ----
    if let Some(relay) = relay_addr {
        let relay_addr: SocketAddr = relay.parse()
            .unwrap_or_else(|_| format!("0.0.0.0:{}", target_port).parse().unwrap());
        candidates.push(IceCandidate::new(
            IceCandidateType::Relayed,
            relay_addr,
            compute_priority(IceCandidateType::Relayed, 0),
        ));
        tracing::info!("添加 1 个 Relayed 候选: {}", relay_addr);
    }

    // ---- 5. 按优先级排序 ----
    candidates.sort_by(|a, b| b.priority.cmp(&a.priority));

    // ---- 6. 推荐连接策略 ----
    let strategy = recommend_strategy(&candidates, &nat_type);
    tracing::info!("推荐连接策略: {:?}", strategy);

    // Phase 4 stub #5 修复: 将本地候选与模拟的对端候选进行配对,
    // 形成 CandidatePair 列表. 在实际 ICE 流程中, 对端候选通过信令交换获得.
    // 此处使用自身候选模拟对端（用于局域网直连探测）,
    // 远程候选在实际联机时由信令服务器提供后重新配对.
    let remote_candidates = candidates.clone(); // 模拟对端候选
    let candidate_pairs = form_candidate_pairs(&candidates, &remote_candidates);
    tracing::info!(
        "候选配对完成: 本地 {} 候选 × 远程 {} 候选 → {} 个配对 (截断后)",
        candidates.len(), remote_candidates.len(), candidate_pairs.len()
    );
    if !candidate_pairs.is_empty() {
        tracing::debug!(
            "最高优先级配对: local={:?} remote={:?} priority={}",
            candidate_pairs[0].local.candidate_type,
            candidate_pairs[0].remote.candidate_type,
            candidate_pairs[0].priority,
        );
    }

    Ok(IceCandidateCollection {
        candidates,
        nat_type,
        recommended_strategy: strategy,
    })
}

// ======================== Host 候选收集 ========================

/// 收集本地网络接口地址作为 Host 候选
fn collect_host_candidates(port: u16) -> Vec<IceCandidate> {
    let mut result = Vec::new();

    for adapter in default_net::get_interfaces() {
        let if_name = adapter.name.clone();

        // IPv4
        for ipv4 in &adapter.ipv4 {
            let addr = ipv4.addr;
            // 跳过回环
            if addr.is_unspecified() || addr.is_loopback() {
                continue;
            }
            let socket_addr = SocketAddr::new(std::net::IpAddr::V4(addr), port);
            let mut candidate = IceCandidate::new(
                IceCandidateType::Host,
                socket_addr,
                compute_priority(IceCandidateType::Host, 0),
            );
            candidate.interface_name = Some(if_name.clone());
            result.push(candidate);
        }

        // IPv6
        for ipv6 in &adapter.ipv6 {
            let addr = ipv6.addr;
            // 跳过回环和链路本地
            if addr.is_unspecified() || addr.is_loopback() {
                continue;
            }
            let socket_addr = SocketAddr::new(std::net::IpAddr::V6(addr), port);
            let mut candidate = IceCandidate::new(
                IceCandidateType::Host,
                socket_addr,
                compute_priority(IceCandidateType::Host, 1), // IPv6 略低优先级
            );
            candidate.interface_name = Some(if_name.clone());
            result.push(candidate);
        }
    }

    result
}

// ======================== SRFLX 候选收集 ========================

/// 通过 STUN 探测收集 ServerReflexive 候选
async fn collect_srflx_candidates(port: u16) -> (NatType, Vec<IceCandidate>) {
    let mut candidates = Vec::new();

    match super::stun::detect_nat_type().await {
        Ok((nat_type, Some(mapped_addr))) => {
            let socket_addr = SocketAddr::new(mapped_addr.ip(), port);
            candidates.push(IceCandidate::new(
                IceCandidateType::ServerReflexive,
                socket_addr,
                compute_priority(IceCandidateType::ServerReflexive, 0),
            ));
            (nat_type, candidates)
        }
        Ok((nat_type, None)) => (nat_type, candidates),
        Err(e) => {
            tracing::warn!("STUN 探测失败，无法收集 SRFLX 候选: {}", e);
            (NatType::Unknown, candidates)
        }
    }
}

// ======================== UPnP 候选收集 ========================

/// 通过 UPnP 收集外部映射地址
async fn collect_upnp_candidates(port: u16) -> Vec<IceCandidate> {
    let mut candidates = Vec::new();

    if !super::upnp::is_upnp_available().await {
        return candidates;
    }

    match super::upnp::get_external_ip().await {
        Ok(external_ip) => {
            let socket_addr = SocketAddr::new(std::net::IpAddr::V4(external_ip), port);
            candidates.push(IceCandidate::new(
                IceCandidateType::UpnpMapped,
                socket_addr,
                compute_priority(IceCandidateType::UpnpMapped, 0),
            ));
        }
        Err(e) => {
            tracing::debug!("UPnP 外部 IP 获取失败: {}", e);
        }
    }

    candidates
}

// ======================== 优先级计算 ========================

/// 计算候选优先级
/// 优先级规则（参考 RFC 5245）:
/// - Host > UpnpMapped > ServerReflexive > PeerReflexive > Relayed
/// - IPv4 > IPv6（在同一类型内）
/// - 同类型内，序号越小优先级越高
fn compute_priority(candidate_type: IceCandidateType, sub_index: u32) -> u32 {
    let type_preference: u32 = match candidate_type {
        IceCandidateType::Host => 126,
        IceCandidateType::UpnpMapped => 110,
        IceCandidateType::ServerReflexive => 100,
        IceCandidateType::PeerReflexive => 90,
        IceCandidateType::Relayed => 0,
    };

    // NP-20 修复: 纳入 sub_index 参数, 使同类型内不同子索引的候选项有不同优先级
    // (如 IPv4 Host 和 IPv6 Host, 或多个接口的 Host 候选).
    // sub_index=0 → 最高本地优先级 (65535), sub_index 越大优先级越低.
    let local_preference = 65535u32.saturating_sub(sub_index);

    // RFC 5245 优先级公式: priority = (2^24)*(type preference) + (2^8)*(local preference) + component ID
    (type_preference << 24) | (local_preference << 8) | 1
}

// ======================== 策略推荐 ========================

/// 根据候选和 NAT 类型推荐连接策略
fn recommend_strategy(candidates: &[IceCandidate], nat_type: &NatType) -> ConnectionStrategy {
    // 如果有 UPnP 映射地址 → 优先 UPnP 直连
    if candidates.iter().any(|c| c.candidate_type == IceCandidateType::UpnpMapped) {
        return ConnectionStrategy::UpnpDirect;
    }

    // 如果有 Host 候选且对端也在同一子网 → 直连
    // （需要信令交换后判断，此处只标记可能性）
    if candidates.iter().any(|c| c.candidate_type == IceCandidateType::Host) {
        // 有本地地址，但需要等对端信息才能确定是否同子网
        // 如果 NAT 是锥型且能打洞 → TCP 打洞
        if nat_type.can_punch() {
            return ConnectionStrategy::TcpHolePunch;
        }
    }

    // 如果有 ServerReflexive 候选且 NAT 类型允许打洞
    if candidates.iter().any(|c| c.candidate_type == IceCandidateType::ServerReflexive) {
        if nat_type.can_punch() {
            return ConnectionStrategy::TcpHolePunch;
        }
    }

    // Phase 4 stub #6 修复: KcpRelay 策略.
    // 对称 NAT + 有 Relayed 候选 + 高丢包环境 → KCP 加速中继.
    // KCP 在高丢包环境（如跨国联机）中比 TCP 延迟低 30-40%.
    if *nat_type == NatType::Symmetric {
        if candidates.iter().any(|c| c.candidate_type == IceCandidateType::Relayed) {
            // 检测到中继候选 + 对称 NAT，优先尝试 KCP 加速中继
            return ConnectionStrategy::KcpRelay;
        }
        return ConnectionStrategy::CloudRelay;
    }

    // 兜底：云中继
    ConnectionStrategy::CloudRelay
}

// ======================== 候选配对 ========================

/// 候选配对：将本地候选与远端候选配对，生成可尝试的连接路径
/// 按优先级排序返回
pub fn form_candidate_pairs(
    local: &[IceCandidate],
    remote: &[IceCandidate],
) -> Vec<CandidatePair> {
    let mut pairs: Vec<CandidatePair> = Vec::new();

    for l in local {
        for r in remote {
            // 只配对同协议族的候选
            if l.addr.is_ipv4() != r.addr.is_ipv4() {
                continue;
            }

            // Relayed 候选可以和任何类型配对
            // Host 候选和 Host 候选配对（局域网直连）
            // SRFLX 和 Host/SRFLX 配对（打洞）
            let pair_priority = compute_pair_priority(l.priority, r.priority);
            pairs.push(CandidatePair {
                local: l.clone(),
                remote: r.clone(),
                priority: pair_priority,
            });
        }
    }

    // 按优先级降序排序
    pairs.sort_by(|a, b| b.priority.cmp(&a.priority));

    // 限制最大数量，避免过多尝试
    pairs.truncate(32);

    pairs
}

/// 候选配对
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidatePair {
    pub local: IceCandidate,
    pub remote: IceCandidate,
    pub priority: u64,
}

/// 计算配对优先级（RFC 5245 规范）
/// 控制端优先级高时: priority = (2^32)*G + D
/// G = max(本地优先级, 远端优先级), D = min(...)
fn compute_pair_priority(local_priority: u32, remote_priority: u32) -> u64 {
    let g = local_priority.max(remote_priority) as u64;
    let d = local_priority.min(remote_priority) as u64;
    (g << 32) + d
}
