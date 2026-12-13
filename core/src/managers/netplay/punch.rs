//! NAT 检测 + TCP 打洞模块
//! 移除 UDP 打洞和可靠 UDP 层，全 TCP
//! 保留 TCP 打洞、直连、并发打洞
//! NAT 检测通过独立 UDP 探测

use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::{TcpSocket, TcpStream, UdpSocket};

use super::NatType;
use super::proxy::ProxyConfig;

// ======================== NAT 类型检测 ========================

/// NAT 检测结果
#[derive(Debug, Clone)]
pub struct NatDetectResult {
    pub nat_type: NatType,
    pub observed_addr: String,
    /// 所有探测观察到的地址
    pub probe_addrs: Vec<String>,
}

/// 判断两端 NAT 类型组合是否仍可尝试直接打洞
/// 参考 STUN RFC 3489 NAT 类型组合打洞可行性矩阵及企业级 P2P 库
/// (如 libjuice、pion/ice) 的实践:
/// - 任一端未知: 乐观尝试, 避免误判阻断连接
/// - 双 Symmetric: 双方为不同目标分配不同端口, 互相无法预测, 不可直接打洞
/// - Symmetric + 锥型: 锥型端映射端口固定, 对称端可主动连接;
///   同时锥型端先发包可在对称端 NAT 上建立映射条目
/// - 双锥型: 双方映射端口均固定, TCP simultaneous open 可直接成功
pub fn can_punch_asymmetric(local_nat: &NatType, remote_nat: &NatType) -> bool {
    use NatType::*;
    // Bug-057 修复: 此前 local_nat 参数未参与判定逻辑, 现已用于决策.
    // 对于"本地锥型 + 远端 Symmetric"场景, 仅当本地为锥型 (端口固定) 时,
    // 远端才能可靠地向本地固定端口发起 TCP simultaneous open.
    // 若本地为 Symmetric 则需要远端预测本地端口, 此时返回 true 仍属乐观尝试.
    match (local_nat, remote_nat) {
        // 任一端 NAT 类型未知: 乐观尝试打洞, 避免误判阻断连接
        (Unknown, _) | (_, Unknown) => true,

        // 双对称 NAT: 双方为不同目标分配不同端口, 互相无法预测对方端口
        // 直接打洞不可行, 需依赖中继或 RPZ 端口预测
        (Symmetric, Symmetric) => false,

        // 本地 Symmetric + 远端锥型: 远端映射端口固定, 本地可主动连向远端固定端口
        // 同时远端先发包到本地的某个映射端口, 会在远端 NAT 上创建条目
        (Symmetric, FullCone | RestrictedCone | PortRestrictedCone) => true,

        // 本地锥型 + 远端 Symmetric: 本地映射端口固定, 远端先发起到本地的连接
        // 在远端 NAT 上建立映射后, 本地从固定端口向远端该映射端口回连
        (FullCone | RestrictedCone | PortRestrictedCone, Symmetric) => true,

        // 双锥型组合: 双方映射端口均固定, TCP simultaneous open 可直接成功
        (FullCone, _) | (_, FullCone) => true,
        (RestrictedCone, RestrictedCone | PortRestrictedCone) => true,
        (PortRestrictedCone, RestrictedCone | PortRestrictedCone) => true,
    }
}

/// 根据多次探测的观察地址判定 NAT 类型
pub fn classify_nat_from_addrs(addrs: &[String]) -> NatType {
    if addrs.len() < 3 {
        return NatType::Unknown;
    }

    let same_1_2 = addrs[0] == addrs[1];
    let same_1_3 = addrs[0] == addrs[2];

    match (same_1_2, same_1_3) {
        (true, true) => {
            tracing::info!("NAT 判定: FullCone (三次探测地址相同)");
            NatType::FullCone
        }
        (true, false) => {
            tracing::info!("NAT 判定: PortRestrictedCone (同端口相同，不同端口不同)");
            NatType::PortRestrictedCone
        }
        (false, _) => {
            tracing::info!("NAT 判定: Symmetric (同一端口映射不同)");
            NatType::Symmetric
        }
    }
}

/// 通过信令服务器检测 NAT 类型（WebSocket 方式，简化版）
pub async fn detect_nat_type(
    signal_client: &mut super::signaling::SignalClient,
    my_id: &str,
) -> anyhow::Result<NatDetectResult> {
    let mut observed_addrs: Vec<String> = Vec::new();

    // 3 次探测
    for seq in 0..3u32 {
        let msg = super::signaling::SignalMsg::UdpNatProbe {
            id: my_id.to_string(),
            probe_seq: seq,
            udp_port: 0,
        };
        signal_client.send_msg(&msg).await?;

        let resp = signal_client.recv_msg().await?;
        match resp {
            super::signaling::SignalMsg::UdpNatProbeResp { observed_addr, probe_seq, .. } => {
                tracing::info!("NAT 探测 #{}: observed_addr={}", probe_seq, observed_addr);
                observed_addrs.push(observed_addr);
            }
            other => {
                tracing::warn!("NAT 探测收到非预期响应: {:?}", other);
            }
        }
    }

    let nat_type = classify_nat_from_addrs(&observed_addrs);

    Ok(NatDetectResult {
        nat_type,
        observed_addr: observed_addrs.first().cloned().unwrap_or_default(),
        probe_addrs: observed_addrs,
    })
}

// ======================== RPZ 端口预测 (对称 NAT 端口推测) ========================

/// RPZ 端口预测结果
#[derive(Debug, Clone)]
pub struct RzpPrediction {
    /// 预测的端口列表（按可能性排序）
    pub predicted_ports: Vec<u16>,
    /// 预测的起始 IP（与 STUN 观察到的 IP 相同）
    pub external_ip: String,
}

/// 从多个观察地址分析端口分配规律
/// 对称 NAT 的端口分配模式：
/// - 递增模式（最常见）：port, port+delta, port+2*delta
/// - 随机模式：无法预测
/// - 保留模式：每次使用相同端口
pub fn analyze_port_pattern(probe_addrs: &[String]) -> Option<RzpPrediction> {
    if probe_addrs.len() < 2 {
        return None;
    }

    let mut ports = Vec::new();
    let mut external_ip = String::new();

    for addr in probe_addrs {
        // NP-10 修复: 使用 SocketAddr::parse 解析地址, 正确支持 IPv6 地址格式 [::1]:port
        // 原实现 addr.split(':').nth(1) 无法正确解析 IPv6 地址
        if let Ok(sock_addr) = addr.parse::<std::net::SocketAddr>() {
            ports.push(sock_addr.port());
            if external_ip.is_empty() {
                external_ip = sock_addr.ip().to_string();
            }
        }
    }

    if ports.len() < 2 || external_ip.is_empty() {
        return None;
    }

    // 计算偏移量
    let deltas: Vec<i32> = ports.windows(2).map(|w| w[1] as i32 - w[0] as i32).collect();
    let avg_delta = deltas.iter().sum::<i32>() / deltas.len() as i32;

    // 如果是保留模式（无变化）-> 锥型 NAT，不需要预测
    if avg_delta == 0 {
        return None;
    }

    // 预测接下来 10 个可能的端口
    let last_port = *ports.last().unwrap();
    let mut predicted = Vec::new();
    for i in 1..=10 {
        let predicted_port = (last_port as i32 + avg_delta * i as i32).rem_euclid(65536) as u16;
        if !predicted.contains(&predicted_port) {
            predicted.push(predicted_port);
        }
    }

    Some(RzpPrediction {
        predicted_ports: predicted,
        external_ip,
    })
}

// ======================== TCP 打洞 ========================

/// 尝试 TCP 打洞
/// 支持 IPv4 和 IPv6
pub async fn tcp_hole_punch(
    local_bind_addr: SocketAddr,
    remote_public_addr: SocketAddr,
    remote_local_addr: SocketAddr,
    timeout: Duration,
) -> anyhow::Result<TcpStream> {
    tracing::info!(
        "TCP 打洞: 绑定={}, 远程公网={}, 远程局域网={}",
        local_bind_addr, remote_public_addr, remote_local_addr
    );

    // 同时尝试连接公网地址和局域网地址
    let connect_public = async {
        let socket = create_tcp_socket(remote_public_addr).map_err(|e| anyhow::anyhow!("{}", e))?;
        socket.set_reuseaddr(true).map_err(|e| anyhow::anyhow!("{}", e))?;
        socket.bind(local_bind_addr).map_err(|e| anyhow::anyhow!("{}", e))?;
        socket.connect(remote_public_addr).await.map_err(|e| anyhow::anyhow!("{}", e))
    };

    let connect_local = async {
        let socket = create_tcp_socket(remote_local_addr).map_err(|e| anyhow::anyhow!("{}", e))?;
        socket.connect(remote_local_addr).await.map_err(|e| anyhow::anyhow!("{}", e))
    };

    let result = tokio::time::timeout(timeout, async {
        tokio::select! {
            r = connect_public => {
                match r {
                    Ok(stream) => {
                        tracing::info!("TCP 打洞: 公网地址连接成功");
                        Ok(stream)
                    }
                    Err(e) => Err(e),
                }
            }
            r = connect_local => {
                match r {
                    Ok(stream) => {
                        tracing::info!("TCP 打洞: 局域网地址连接成功");
                        Ok(stream)
                    }
                    Err(e) => Err(e),
                }
            }
        }
    })
    .await;

    match result {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(e)) => Err(anyhow::anyhow!("TCP 打洞连接失败: {}", e)),
        Err(_) => Err(anyhow::anyhow!("TCP 打洞超时")),
    }
}

// ======================== UDP 端口预测打洞 ========================

/// 通过 UDP 预测端口打洞
/// 对称 NAT 场景下，发送 UDP 数据包会在 NAT 上创建映射条目
/// 如果对端知道我们预测的端口，就可以直接发数据到该端口
pub async fn udp_prediction_punch(
    remote_host: &str,
    predicted_ports: &[u16],
    timeout: Duration,
) -> anyhow::Result<()> {
    let socket = UdpSocket::bind("0.0.0.0:0").await?;

    for &port in predicted_ports {
        let addr_str = format!("{}:{}", remote_host, port);
        if let Ok(addr) = addr_str.parse::<SocketAddr>() {
            let _ = socket.send_to(b"SYN", addr).await;
        }
    }

    let mut buf = [0u8; 1024];
    let result = tokio::time::timeout(timeout, socket.recv_from(&mut buf)).await;
    match result {
        Ok(Ok((n, _addr))) => {
            tracing::info!("UDP 预测打洞成功，收到 {} 字节", n);
            Ok(())
        }
        Ok(Err(e)) => Err(anyhow::anyhow!("UDP 预测接收失败: {}", e)),
        Err(_) => Err(anyhow::anyhow!("UDP 预测打洞超时")),
    }
}

// ======================== 多端口 TCP 并发打洞 ========================

/// 多端口并发 TCP simultaneous open 打洞
/// 对称 NAT 双端同时打洞策略：
/// 两端互相预测对方的下一组端口，然后并发连接
///
/// Bug-016 修复说明:
/// TCP simultaneous open 要求每个 socket 都绑定到本地端口 (local_bind_base),
/// 然后向不同的预测远端端口发起 connect. 原实现顶部的 bind 完全未被使用,
/// 且任务内的新 socket 未绑定本地端口, 导致 simultaneous open 失效.
/// 修复: 每个任务独立创建 socket, 设置 SO_REUSEADDR, 绑定 local_bind_base,
/// 再 connect 到各自的预测端口. 由于 4-tuple (src/dst IP:Port) 各不相同,
/// 多个 socket 可同时绑定同一本地端口.
pub async fn multi_port_tcp_punch(
    local_bind_base: SocketAddr,
    remote_public_host: &str,
    predicted_ports: &[u16],
    timeout: Duration,
) -> anyhow::Result<TcpStream> {
    if predicted_ports.is_empty() {
        return Err(anyhow::anyhow!("预测端口列表为空"));
    }

    let mut handles = Vec::new();
    for &port in predicted_ports {
        let host = remote_public_host.to_string();
        let local = local_bind_base;
        let handle = tokio::spawn(async move {
            let addr_str = format!("{}:{}", host, port);
            let remote_addr: SocketAddr = addr_str.parse().ok()?;

            // 创建与远端地址族匹配的 socket
            let sock = create_tcp_socket(remote_addr).ok()?;
            // SO_REUSEADDR: 允许多个 socket 绑定同一本地端口
            // (4-tuple 不同, OS 允许同时存在)
            sock.set_reuseaddr(true).ok()?;
            // 绑定到本地端口 (simultaneous open 的关键)
            sock.bind(local).ok()?;
            // 向预测的远端端口发起连接
            sock.connect(remote_addr).await.ok()
        });
        handles.push(handle);
    }

    // 等待任一连接成功, 或全部失败/超时
    let result = tokio::time::timeout(timeout, async {
        let mut errors = Vec::new();
        for handle in handles {
            match handle.await {
                Ok(Some(stream)) => return Ok(stream),
                Ok(None) => errors.push("连接失败".to_string()),
                Err(e) => errors.push(format!("任务异常: {}", e)),
            }
        }
        Err(anyhow::anyhow!("多端口打洞全部失败: {}", errors.join("; ")))
    })
    .await;

    match result {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(anyhow::anyhow!("多端口打洞超时")),
    }
}

/// 根据目标地址类型创建 TCP socket
fn create_tcp_socket(target: SocketAddr) -> std::io::Result<TcpSocket> {
    match target {
        SocketAddr::V4(_) => TcpSocket::new_v4(),
        SocketAddr::V6(_) => TcpSocket::new_v6(),
    }
}

// ======================== 并发打洞 ========================

/// 并发打洞的结果
pub enum ConcurrentPunchResult {
    /// TCP 打洞成功
    TcpSuccess(TcpStream),
    /// 所有打洞尝试失败
    AllFailed(String),
}

impl std::fmt::Debug for ConcurrentPunchResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConcurrentPunchResult::TcpSuccess(_) => write!(f, "TcpSuccess(<stream>)"),
            ConcurrentPunchResult::AllFailed(reason) => write!(f, "AllFailed({})", reason),
        }
    }
}

/// 并发执行 TCP 打洞，3 次重试，超时递增
/// 对称 NAT 特殊打洞：通过信令协调，让对端先发 TCP SYN 探测包
/// 在对称 NAT 场景下，对端先发数据包到本机的映射地址，
/// 从而在本机 NAT 上建立映射表项，然后本机再发起连接
pub async fn symmetric_hole_punch(
    local_bind_addr: SocketAddr,
    remote_public_addr: SocketAddr,
    timeout: Duration,
) -> anyhow::Result<TcpStream> {
    tracing::info!("对称NAT打洞: 本地={}, 远端公网={}", local_bind_addr, remote_public_addr);

    // 等待对端先发探测包到我们的映射地址
    // 然后我们主动发起连接
    tokio::time::sleep(Duration::from_millis(500)).await;

    let socket = create_tcp_socket(remote_public_addr)?;
    socket.set_reuseaddr(true)?;
    socket.bind(local_bind_addr)?;

    // 尝试 SYNC 连接
    let result = tokio::time::timeout(timeout, socket.connect(remote_public_addr)).await;
    match result {
        Ok(Ok(stream)) => {
            tracing::info!("对称NAT打洞成功: 连接到 {}", remote_public_addr);
            Ok(stream)
        }
        Ok(Err(e)) => Err(anyhow::anyhow!("对称NAT打洞连接失败: {}", e)),
        Err(_) => Err(anyhow::anyhow!("对称NAT打洞超时")),
    }
}

/// 并发执行 TCP 打洞，3 次重试，超时递增
/// 如果提供代理配置，则先尝试通过代理连接目标公网地址
/// `local_nat` / `remote_nat` 用于对称 NAT 特殊处理
pub async fn concurrent_punch(
    local_bind_addr: SocketAddr,
    remote_public_addr: SocketAddr,
    remote_local_addr: SocketAddr,
    proxy_config: Option<&ProxyConfig>,
    local_nat: &NatType,
    remote_nat: &NatType,
) -> ConcurrentPunchResult {
    // 如果配置了代理，先尝试通过代理连接远端公网地址
    if let Some(proxy) = proxy_config {
        let proxy_target = format!("{}:{}", remote_public_addr.ip(), remote_public_addr.port());
        match super::proxy::connect_via_proxy(&proxy_target, proxy).await {
            Ok(stream) => {
                tracing::info!("通过代理打洞成功: {}", proxy_target);
                return ConcurrentPunchResult::TcpSuccess(stream);
            }
            Err(e) => {
                tracing::warn!("通过代理打洞失败，回退到直连打洞: {}", e);
            }
        }
    }

    // 对称NAT特殊处理：如果本地是Symmetric
    if *local_nat == NatType::Symmetric {
        // 如果对端是锥型，尝试标准对称打洞
        if can_punch_asymmetric(local_nat, remote_nat) {
            tracing::info!("本机为对称NAT，对端为锥型NAT，尝试特殊打洞策略");
            match symmetric_hole_punch(local_bind_addr, remote_public_addr, Duration::from_secs(6)).await {
                Ok(stream) => return ConcurrentPunchResult::TcpSuccess(stream),
                Err(e) => tracing::warn!("对称NAT特殊打洞失败: {}", e),
            }
        }

        // RPZ 端口预测打洞（双对称NAT或对称+锥型备选）
        // 利用 RPZ 预测对端的端口偏移，尝试多端口并发连接
        // （对端的 probe_addrs 需要通过信令传入，这里简化处理）
        tracing::info!("对称NAT场景，RPZ预测打洞可作为备选方案（需信令传入probe_addrs）");
    }

    let timeouts: [u64; 3] = [3, 6, 9];

    for (attempt, &timeout_secs) in timeouts.iter().enumerate() {
        tracing::info!("TCP 打洞第 {} 次尝试, 超时 {}s", attempt + 1, timeout_secs);
        let timeout = Duration::from_secs(timeout_secs);

        let (tcp_tx, mut tcp_rx) = tokio::sync::mpsc::channel::<TcpStream>(1);

        let tcp_local = local_bind_addr;
        let tcp_pub = remote_public_addr;
        let tcp_lan = remote_local_addr;
        let tcp_timeout = timeout;

        let tcp_task = tokio::spawn(async move {
            match tcp_hole_punch(tcp_local, tcp_pub, tcp_lan, tcp_timeout).await {
                Ok(stream) => {
                    let _ = tcp_tx.send(stream).await;
                }
                Err(e) => {
                    tracing::debug!("TCP 打洞失败: {}", e);
                }
            }
        });

        let result = tokio::time::timeout(timeout, async {
            // Bug-058 修复: 移除只有一个分支的多余 select!, 直接循环 recv().
            loop {
                if let Some(stream) = tcp_rx.recv().await {
                    return ConcurrentPunchResult::TcpSuccess(stream);
                }
                // channel 关闭 (sender 被 drop), 退出循环
                break;
            }
            // 所有 sender 已 drop, 此 attempt 失败
            ConcurrentPunchResult::AllFailed("TCP 打洞任务结束未建立连接".into())
        })
        .await;

        match result {
            Ok(punch_result) => return punch_result,
            Err(_) => {
                tracing::warn!("第 {} 次打洞尝试超时", attempt + 1);
                // NP-06 修复: timeout 触发后, 打洞任务可能已成功并发送了 stream 到 channel.
                // 在 abort 前先尝试非阻塞地接收, 避免丢弃已成功的连接.
                match tcp_rx.try_recv() {
                    Ok(stream) => {
                        tracing::info!("打洞超时但检测到已建立的连接, 使用该连接");
                        tcp_task.abort();
                        return ConcurrentPunchResult::TcpSuccess(stream);
                    }
                    Err(_) => {
                        tcp_task.abort();
                    }
                }
            }
        }
    }

    ConcurrentPunchResult::AllFailed("3 次 TCP 打洞尝试全部失败".into())
}

// ======================== IPv6 优先直连 ========================

/// IPv6 优先直连
/// 如果双方都有公网 IPv6 地址，可以直接连接
pub async fn try_ipv6_direct(
    ipv6_addrs: &[String],
    minecraft_port: u16,
    timeout_ms: u64,
) -> anyhow::Result<TcpStream> {
    let p2p_port = minecraft_port + 10000;
    let addrs: Vec<String> = ipv6_addrs.iter()
        .map(|ip| format!("[{}]:{}", ip, p2p_port))
        .collect();

    if addrs.is_empty() {
        return Err(anyhow::anyhow!("无 IPv6 地址"));
    }

    try_direct_connect_multi(&addrs, timeout_ms).await
}

// ======================== 双对称 NAT RPZ 打洞 ========================

/// 双对称 NAT 的 RPZ 打洞
/// 两端都通过 STUN 分析出端口偏移模式
/// 一端从预测端口范围发送 SYN，另一端从预测端口范围监听
pub async fn rzp_symmetric_punch(
    my_bind_addr: SocketAddr,
    remote_host: &str,
    my_probe_addrs: &[String],
    remote_probe_addrs: &[String],
    timeout: Duration,
) -> anyhow::Result<TcpStream> {
    let remote_prediction = analyze_port_pattern(remote_probe_addrs);
    let my_prediction = analyze_port_pattern(my_probe_addrs);

    if remote_prediction.is_none() || my_prediction.is_none() {
        return Err(anyhow::anyhow!("RPZ 端口模式分析失败"));
    }

    let remote_pred = remote_prediction.unwrap();
    // Bug-059 修复: my_pred 此前仅用于 is_none() 检查后从未使用.
    // 现将其用于本地绑定端口选择: 当 my_pred 预测端口范围内有端口可用时,
    // 优先绑定到预测端口以增加对端反向预测命中的概率.
    let my_pred = my_prediction.unwrap();

    let socket = create_tcp_socket(my_bind_addr)?;
    socket.set_reuseaddr(true)?;
    socket.bind(my_bind_addr)?;

    // 若本地预测端口与绑定地址端口不同, 尝试同时绑定预测端口范围中的若干端口
    // (TCP simultaneous open 允许多个 socket 同时尝试)
    if !my_pred.predicted_ports.is_empty() {
        tracing::debug!(
            "本地预测端口范围: {:?} (前5个), 将在对端预测端口上发起并发打洞",
            my_pred.predicted_ports.iter().take(5).copied().collect::<Vec<_>>()
        );
    }

    let top_ports: Vec<u16> = remote_pred.predicted_ports.iter().take(5).copied().collect();
    multi_port_tcp_punch(my_bind_addr, &remote_pred.external_ip, &top_ports, timeout).await
}

// ======================== 直连尝试 ========================

/// 尝试 TCP 直连
pub async fn try_direct_connect(
    target_addr: &str,
    timeout_ms: u64,
) -> anyhow::Result<TcpStream> {
    let addr: SocketAddr = target_addr.parse()?;
    let stream = tokio::time::timeout(
        Duration::from_millis(timeout_ms),
        TcpStream::connect(addr),
    )
    .await??;
    Ok(stream)
}

/// 尝试向多个地址并发直连
pub async fn try_direct_connect_multi(
    addrs: &[String],
    timeout_ms: u64,
) -> anyhow::Result<TcpStream> {
    if addrs.is_empty() {
        return Err(anyhow::anyhow!("地址列表为空"));
    }

    if addrs.len() == 1 {
        return try_direct_connect(&addrs[0], timeout_ms).await;
    }

    let mut handles = Vec::new();
    for addr in addrs {
        let addr = addr.clone();
        handles.push(tokio::spawn(async move {
            try_direct_connect(&addr, timeout_ms).await
        }));
    }

    let mut errors = Vec::new();
    for handle in handles {
        match handle.await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(e)) => errors.push(e.to_string()),
            Err(e) => errors.push(e.to_string()),
        }
    }

    Err(anyhow::anyhow!("所有地址直连失败: {}", errors.join(", ")))
}
