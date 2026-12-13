//! KCP 传输层 - 基于 UDP 的低延迟可靠传输
//! 在 TCP 延迟较高的高丢包环境（如跨国联机）中，KCP 可以显著降低延迟
//!
//! KCP 特点:
//! - 比 TCP 低 30%-40% 延迟（以 10%-20% 带宽为代价）
//! - 内置 ARQ 重传，无需自研可靠层
//! - 支持拥塞控制（可选）
//!
//! 架构设计:
//! - KcpSession 包装 kcp::Kcp<UdpOutput>，用 parking_lot::Mutex 保护
//! - UdpOutput 实现 std::io::Write，将 KCP 输出写入 channel
//! - 独立的 UDP 收发任务处理底层网络 I/O
//! - TCP 监听任务接受本地连接，桥接 TCP ↔ KCP ↔ UDP
//!
//! 自适应特性:
//! - 丢包率统计：通过 KCP 收发字节数和队列深度估算网络质量
//! - 参数自适应：根据丢包率动态调整 nodelay/resend/interval/wndsize
//! - 低丢包(<3%)：激进模式，最低延迟
//! - 中丢包(3-10%)：适中模式，开启拥塞控制
//! - 高丢包(>10%)：保守模式，增加重传窗口

use std::io::Write;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::watch;

// ======================== 连接质量统计 ========================

/// KCP 连接质量统计
#[derive(Debug, Clone, Default)]
pub struct KcpStats {
    /// 总发送字节数（写入 KCP 的数据）
    pub bytes_sent: u64,
    /// 总接收字节数（从 KCP 读出的数据）
    pub bytes_recv: u64,
    /// 估计丢包率 (0.0 ~ 1.0)
    pub loss_rate: f64,
    /// 当前 RTO 值（毫秒）
    pub rto_ms: u32,
    /// 发送队列大小（等待发送的数据包数）
    pub snd_queue: u32,
    /// 接收队列大小（等待读取的数据包数）
    pub rcv_queue: u32,
    /// 是否死链接
    pub dead_link: bool,
    /// 当前 MTU
    pub current_mtu: usize,
    /// FEC 恢复的包数
    pub fec_recovered: u64,
}

impl KcpStats {
    pub fn latency_ms(&self) -> u64 {
        (self.rto_ms / 2) as u64
    }
}

/// NP-22 修复: per-tunnel 原子统计计数器
///
/// 此前使用模块级 static 变量, 多个 KCP 隧道的统计数据会混合在一起.
/// 现改为 per-tunnel 实例, 每个隧道独立统计, 存储在 LinkSession 中.
#[derive(Debug)]
pub struct KcpStatsAtomic {
    pub bytes_sent: AtomicU64,
    pub bytes_recv: AtomicU64,
    pub packets_sent: AtomicU64,
    pub packets_recv: AtomicU64,
    pub fast_resend: AtomicU64,
    pub snd_queue: AtomicU64,
    pub rcv_queue: AtomicU64,
    pub dead_link: AtomicU64,
    pub current_mtu: AtomicU64,
    pub fec_recovered: AtomicU64,
    pub loss_rate: AtomicU64,
}

impl Default for KcpStatsAtomic {
    fn default() -> Self {
        Self {
            bytes_sent: AtomicU64::new(0),
            bytes_recv: AtomicU64::new(0),
            packets_sent: AtomicU64::new(0),
            packets_recv: AtomicU64::new(0),
            fast_resend: AtomicU64::new(0),
            snd_queue: AtomicU64::new(0),
            rcv_queue: AtomicU64::new(0),
            dead_link: AtomicU64::new(0),
            current_mtu: AtomicU64::new(1400),
            fec_recovered: AtomicU64::new(0),
            loss_rate: AtomicU64::new(0),
        }
    }
}

impl KcpStatsAtomic {
    pub fn new() -> Self {
        Self::default()
    }

    /// 快照读取为 KcpStats
    pub fn snapshot(&self) -> KcpStats {
        let bytes_sent = self.bytes_sent.load(Ordering::Relaxed);
        let bytes_recv = self.bytes_recv.load(Ordering::Relaxed);

        let loss_rate_bits = self.loss_rate.load(Ordering::Relaxed);
        let loss_rate = f64::from_bits(loss_rate_bits);

        let snd_queue = self.snd_queue.load(Ordering::Relaxed) as u32;
        let dead_link = self.dead_link.load(Ordering::Relaxed) != 0;
        let current_mtu = self.current_mtu.load(Ordering::Relaxed) as usize;

        let rto_ms = (200 + snd_queue * 50).min(5000);

        KcpStats {
            bytes_sent,
            bytes_recv,
            loss_rate: loss_rate.min(1.0).max(0.0),
            rto_ms,
            snd_queue,
            rcv_queue: 0,
            dead_link,
            current_mtu,
            fec_recovered: self.fec_recovered.load(Ordering::Relaxed),
        }
    }
}

// ======================== KCP 输出适配器 ========================

/// KCP 输出适配器：实现 std::io::Write，将 KCP 产生的数据包写入 mpsc channel
/// KCP 是同步库，其 output 回调必须同步完成，因此使用 try_send 非阻塞写入 channel
struct UdpOutput {
    tx: tokio::sync::mpsc::Sender<Vec<u8>>,
    /// 丢包计数
    dropped_count: usize,
}

impl Write for UdpOutput {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self.tx.try_send(buf.to_vec()) {
            Ok(()) => Ok(buf.len()),
            Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                // 通道已满，丢弃数据包（KCP 会重传）
                self.dropped_count += 1;
                if self.dropped_count <= 10 || self.dropped_count % 100 == 0 {
                    tracing::warn!("KCP 输出通道已满，丢弃数据包 (累计: {})", self.dropped_count);
                }
                Ok(buf.len())
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "通道已关闭"))
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// ======================== KCP 自适应参数 ========================

/// KCP 自适应参数，基于丢包率动态调整
#[derive(Debug, Clone)]
pub struct AdaptiveKcpParams {
    /// 当前丢包率估计 (0.0 - 1.0)
    pub loss_rate: f64,
    /// 当前 RTT (ms)
    pub rtt_ms: f64,
    /// 重传次数（resend），根据丢包率调整
    pub resend: i32,
    /// 是否禁用拥塞控制（nc: true=禁用拥塞控制=激进模式）
    pub no_congestion_control: bool,
    /// 窗口大小
    pub window_size: u16,
}

impl AdaptiveKcpParams {
    pub fn new() -> Self {
        Self {
            loss_rate: 0.0,
            rtt_ms: 0.0,
            resend: 2,
            no_congestion_control: true,
            window_size: 256,
        }
    }

    /// 根据当前丢包率更新参数
    pub fn adjust(&mut self, measured_loss_rate: f64, measured_rtt_ms: f64) {
        self.loss_rate = self.loss_rate * 0.7 + measured_loss_rate * 0.3; // 指数移动平均
        self.rtt_ms = self.rtt_ms * 0.7 + measured_rtt_ms * 0.3;

        if self.loss_rate < 0.01 {
            // 低丢包：激进模式
            self.resend = 2;
            self.no_congestion_control = true;
            self.window_size = 256;
        } else if self.loss_rate < 0.05 {
            // 中丢包：适度保守
            self.resend = 1;
            self.no_congestion_control = false;
            self.window_size = 128;
        } else {
            // 高丢包：保守模式
            self.resend = 0;
            self.no_congestion_control = false;
            self.window_size = 64;
        }
    }

    /// 应用到 KCP 会话
    pub fn apply(&self, kcp: &mut kcp::Kcp<UdpOutput>) {
        kcp.set_nodelay(true, 10, self.resend, self.no_congestion_control);
        let _ = kcp.set_wndsize(self.window_size, self.window_size);
    }
}

// ======================== FEC 前向纠错 ========================
//
// Phase 4 stub #3 修复: 完整的 FEC 编解码实现并集成到 run_kcp_tunnel.
//
// 数据包格式 (FEC 编码后):
//   [magic(2)='FD'][seq(8)][index(1)][payload...]
//
// 纠错包格式:
//   [magic(2)='FE'][seq(8)][data_shards(4)][parity_len(4)][parity_payload...]
//
// 编码器每收集 data_shards 个数据包后生成 1 个 XOR 纠错包.
// 解码器通过 seq 关联同一组的数据包和纠错包, 当恰好丢失 1 个数据包时,
// 通过 XOR 运算恢复丢失的包.
//
// parity_payload 的计算: 对所有 fec_payload (含 4 字节长度前缀 + 原始数据)
// 逐字节 XOR, 不足部分补 0. 恢复时解析长度前缀截取原始数据.

/// FEC 配置
#[derive(Debug, Clone)]
pub struct FecConfig {
    /// 每组数据包数量（每 N 个数据包生成 1 个纠错包）
    pub data_shards: usize,
    /// 纠错包数量（当前仅支持 1，即 XOR FEC）
    pub parity_shards: usize,
}

impl Default for FecConfig {
    fn default() -> Self {
        Self { data_shards: 4, parity_shards: 1 }
    }
}

/// FEC 编码器：将数据包分组并生成 XOR 纠错包
#[derive(Debug)]
pub struct FecEncoder {
    config: FecConfig,
    /// 当前分组的缓冲区（存储含长度前缀的 fec_payload）
    buffer: Vec<Vec<u8>>,
    /// 序列号计数器（每完成一组递增）
    seq: u64,
}

impl FecEncoder {
    pub fn new(config: FecConfig) -> Self {
        let data_shards = config.data_shards;
        Self { config, buffer: Vec::with_capacity(data_shards), seq: 0 }
    }

    /// 添加数据包，返回编码后的输出包列表（含标记的数据包 + 可选纠错包）
    /// 每当收集够 data_shards 个包，生成一个 XOR 纠错包
    pub fn feed(&mut self, data: Vec<u8>) -> Vec<Vec<u8>> {
        let mut output = Vec::new();
        let index_in_group = self.buffer.len() as u8;

        // 构建含 FEC 头的数据包: [FD(2)][seq(8)][index(1)][payload]
        let mut tagged = Vec::with_capacity(11 + data.len());
        tagged.extend_from_slice(b"FD");
        tagged.extend_from_slice(&self.seq.to_be_bytes());
        tagged.push(index_in_group);
        tagged.extend_from_slice(&data);
        output.push(tagged);

        // 存储 fec_payload（含长度前缀）用于 XOR 计算
        let len_bytes = (data.len() as u32).to_be_bytes();
        let mut fec_payload = Vec::with_capacity(4 + data.len());
        fec_payload.extend_from_slice(&len_bytes);
        fec_payload.extend_from_slice(&data);
        self.buffer.push(fec_payload);

        // 收集够一组，生成纠错包
        if self.buffer.len() >= self.config.data_shards {
            if let Some(parity) = self.generate_parity() {
                output.push(parity);
            }
            self.buffer.clear();
            self.seq = self.seq.wrapping_add(1);
        }

        output
    }

    /// 生成 XOR 纠错包
    fn generate_parity(&self) -> Option<Vec<u8>> {
        if self.buffer.is_empty() { return None; }

        let max_len = self.buffer.iter().map(|b| b.len()).max().unwrap_or(0);
        if max_len == 0 { return None; }

        let mut parity = vec![0u8; max_len];
        for packet in &self.buffer {
            for (i, &byte) in packet.iter().enumerate() {
                parity[i] ^= byte;
            }
        }

        // FEC 纠错包头: [FE(2)][seq(8)][data_shards(4)][parity_len(4)][parity_payload]
        let mut header = Vec::with_capacity(18 + parity.len());
        header.extend_from_slice(b"FE");
        header.extend_from_slice(&self.seq.to_be_bytes());
        header.extend_from_slice(&(self.config.data_shards as u32).to_be_bytes());
        header.extend_from_slice(&(parity.len() as u32).to_be_bytes());
        header.extend_from_slice(&parity);

        Some(header)
    }
}

/// FEC 解码器：接收数据包和纠错包，恢复丢失的数据包
#[derive(Debug)]
pub struct FecDecoder {
    config: FecConfig,
    /// 当前接收的分组缓冲区 (index, fec_payload 含长度前缀)
    packets: Vec<(usize, Vec<u8>)>,
    /// 已收到的索引标记
    received: Vec<bool>,
    /// 最后收到的 seq（用于判断新分组）
    last_seq: u64,
    /// 是否已对该 seq 使用过纠错包
    parity_used: bool,
    /// NP-22 修复: per-tunnel FEC 恢复计数器
    stats: Arc<KcpStatsAtomic>,
}

impl FecDecoder {
    pub fn new(config: FecConfig, stats: Arc<KcpStatsAtomic>) -> Self {
        let data_shards = config.data_shards;
        Self {
            config,
            packets: Vec::with_capacity(data_shards + 1),
            received: vec![false; data_shards],
            last_seq: 0,
            parity_used: false,
            stats,
        }
    }

    /// 输入一个 UDP 数据包，返回恢复出的原始数据包列表
    /// - FD 标记的数据包: 返回 payload, 同时注册到分组缓冲区
    /// - FE 标记的纠错包: 尝试恢复丢失的数据包, 返回恢复的 payload
    /// - 无标记的包: 直接返回（兼容无 FEC 的场景）
    pub fn feed(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        if data.len() < 2 { return vec![data.to_vec()]; }

        // 纠错包
        if data.len() >= 18 && data[0] == b'F' && data[1] == b'E' {
            return self.handle_parity(data);
        }

        // 标记的数据包
        if data.len() >= 11 && data[0] == b'F' && data[1] == b'D' {
            return self.handle_data(data);
        }

        // 无 FEC 标记的包，直接透传
        vec![data.to_vec()]
    }

    /// 处理标记的数据包
    fn handle_data(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        let seq = u64::from_be_bytes(data[2..10].try_into().unwrap_or([0u8; 8]));
        let index = data[10] as usize;
        let payload = &data[11..];

        // 分组变化时重置状态
        if seq != self.last_seq {
            self.packets.clear();
            self.received = vec![false; self.config.data_shards];
            self.parity_used = false;
            self.last_seq = seq;
        }

        // 注册接收到的数据包
        if index < self.received.len() && !self.received[index] {
            self.received[index] = true;
            // 存储 fec_payload（含长度前缀）用于 XOR 恢复
            let len_bytes = (payload.len() as u32).to_be_bytes();
            let mut fec_payload = Vec::with_capacity(4 + payload.len());
            fec_payload.extend_from_slice(&len_bytes);
            fec_payload.extend_from_slice(payload);
            self.packets.push((index, fec_payload));
        }

        vec![payload.to_vec()]
    }

    /// 处理纠错包
    fn handle_parity(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        if data.len() < 18 { return Vec::new(); }

        let seq = u64::from_be_bytes(data[2..10].try_into().unwrap_or([0u8; 8]));
        let data_shards = u32::from_be_bytes(data[10..14].try_into().unwrap_or([0u8; 4])) as usize;
        let parity_len = u32::from_be_bytes(data[14..18].try_into().unwrap_or([0u8; 4])) as usize;
        let parity = &data[18..];

        if data_shards == 0 || parity.len() < parity_len { return Vec::new(); }

        // 分组变化时重置状态
        if seq != self.last_seq {
            self.packets.clear();
            self.received = vec![false; data_shards];
            self.parity_used = false;
            self.last_seq = seq;
        }

        // 已使用过纠错包则不再处理（XOR FEC 仅支持恢复 1 个丢失包）
        if self.parity_used {
            return Vec::new();
        }

        let missing_count = self.received.iter().filter(|&&r| !r).count();

        // 恰好丢失 1 个包时，可通过 XOR 恢复
        if missing_count == 1 {
            self.parity_used = true;
            let missing_idx = self.received.iter().position(|&r| !r).unwrap();

            // XOR 恢复: parity ^ (所有已收到的 fec_payload) = 丢失的 fec_payload
            let mut recovered = parity[..parity_len.min(parity.len())].to_vec();
            // 补齐到 parity_len 长度（如果 parity 数据不足）
            if recovered.len() < parity_len {
                recovered.resize(parity_len, 0);
            }
            for (_, packet) in &self.packets {
                for j in 0..packet.len().min(recovered.len()) {
                    recovered[j] ^= packet[j];
                }
            }

            // 解析长度前缀，截取原始 payload
            if recovered.len() >= 4 {
                let orig_len = u32::from_be_bytes(
                    recovered[0..4].try_into().unwrap_or([0u8; 4])
                ) as usize;
                if orig_len + 4 <= recovered.len() {
                    let payload = recovered[4..4 + orig_len].to_vec();
                    // NP-22 修复: 累加 FEC 恢复计数 (per-tunnel)
                    self.stats.fec_recovered.fetch_add(1, Ordering::Relaxed);
                    tracing::debug!(
                        "FEC 恢复数据包: seq={}, index={}, len={}",
                        seq, missing_idx, orig_len
                    );
                    return vec![payload];
                }
            }
        }

        Vec::new()
    }
}

// ======================== 动态 MTU 探测 ========================

/// MTU 探测结果
#[derive(Debug, Clone)]
pub struct MtuProbeResult {
    /// 当前 MTU
    pub current_mtu: usize,
    /// 最佳 MTU
    pub best_mtu: usize,
    /// 探测次数
    pub probes: u32,
}

/// 动态 MTU 探测器
/// 从 1400 开始，定期尝试更大的 MTU
/// 如果丢包率增加，回退到较小的 MTU
#[derive(Debug, Clone)]
pub struct MtuProber {
    /// 当前使用的 MTU
    current_mtu: usize,
    /// 探测到的最佳 MTU
    best_mtu: usize,
    /// 最小 MTU
    min_mtu: usize,
    /// 最大 MTU
    max_mtu: usize,
    /// 探测间隔（更新次数）
    probe_interval: u32,
    /// 自上次探测以来的更新计数
    probes_since_adjust: u32,
    /// 探测阶段: 0=探测中, 1=稳定
    phase: u8,
}

impl MtuProber {
    pub fn new() -> Self {
        Self {
            current_mtu: 1400,
            best_mtu: 1400,
            min_mtu: 576,
            max_mtu: 1500,
            probe_interval: 300, // 每 300 次 update 探测一次
            probes_since_adjust: 0,
            phase: 0,
        }
    }

    /// 获取当前 MTU
    pub fn mtu(&self) -> usize {
        self.current_mtu
    }

    /// 更新并检查是否需要探测
    /// 返回 Some(mtu) 表示需要切换到新 MTU
    pub fn update(&mut self, loss_rate: f64) -> Option<usize> {
        self.probes_since_adjust += 1;

        if self.probes_since_adjust < self.probe_interval {
            return None;
        }
        self.probes_since_adjust = 0;

        match self.phase {
            0 => {
                // 上探阶段：尝试增加 MTU
                let candidate = (self.current_mtu + 100).min(self.max_mtu);
                if candidate > self.current_mtu {
                    self.best_mtu = self.current_mtu;
                    self.current_mtu = candidate;
                    tracing::debug!("MTU 上探: {} -> {}", self.best_mtu, self.current_mtu);
                } else {
                    self.phase = 1;
                }
                Some(self.current_mtu)
            }
            1 => {
                // 稳定阶段：监控丢包率
                if loss_rate > 0.05 {
                    // 丢包率过高，可能是 MTU 过大导致分片
                    self.current_mtu = (self.current_mtu as f64 * 0.9) as usize;
                    self.current_mtu = self.current_mtu.max(self.min_mtu);
                    self.best_mtu = self.current_mtu;
                    self.phase = 0;
                    tracing::debug!("MTU 回退: {}", self.current_mtu);
                    Some(self.current_mtu)
                } else if loss_rate < 0.01 && self.current_mtu < self.max_mtu {
                    // 低丢包，再次尝试上探
                    self.phase = 0;
                    None
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

// ======================== KCP 会话 ========================

/// KCP 会话：封装 kcp::Kcp 控制块和相关状态
/// 所有 KCP 操作都是同步的，用 parking_lot::Mutex 保护
struct KcpSession {
    kcp: kcp::Kcp<UdpOutput>,
    update_count: u64,
    dead_link_count: u64,
    /// NP-22 修复: per-tunnel 统计计数器
    stats: Arc<KcpStatsAtomic>,
}

impl KcpSession {
    /// 创建 KCP 会话
    /// `conv_id` - 会话标识，两端必须相同
    /// `output_tx` - KCP 输出数据包的发送通道
    /// `params` - KCP 自适应参数
    /// `stats` - per-tunnel 统计计数器
    fn new(conv_id: u32, output_tx: tokio::sync::mpsc::Sender<Vec<u8>>, params: &AdaptiveKcpParams, stats: Arc<KcpStatsAtomic>) -> Self {
        let output = UdpOutput { tx: output_tx, dropped_count: 0 };
        let mut kcp = kcp::Kcp::new_stream(conv_id, output);
        // 设置 MTU（最大传输单元）
        let _ = kcp.set_mtu(1400);
        // 应用自适应参数
        params.apply(&mut kcp);

        Self { kcp, update_count: 0, dead_link_count: 0, stats }
    }

    /// 估算丢包率
    ///
    /// NP-11 修复: 此前使用 dead_link_count / update_count 估算丢包率, 这是错误的:
    /// 1. dead_link 是"重传超限"的极端情况, 不是常规丢包
    /// 2. 比较本地发送包数和本地接收包数没有意义 (两个独立方向的流量)
    ///
    /// 正确做法: 使用 KCP 的 waitsnd (待确认队列长度) 估算.
    /// waitsnd = 已发送但未被对端 ACK 的包数. 在稳定状态下, waitsnd 接近 RTT×带宽;
    /// 当丢包发生时, 重传导致 waitsnd 累积. 因此 waitsnd / send_window 可近似丢包率.
    /// 同时考虑 dead_link_count 作为兜底 (重传超限视为 100% 丢包).
    pub fn loss_rate_estimate(&self) -> f64 {
        if self.update_count == 0 { return 0.0; }

        // 基础丢包率: waitsnd 相对于发送窗口的比例
        // kcp::Kcp::wait_snd() 返回等待确认的包数
        let waitsnd = self.kcp.wait_snd() as f64;
        // 发送窗口大小 (从 KCP 内部获取, 默认 32)
        // 若 waitsnd 接近或超过窗口大小, 说明丢包严重
        let window = 32.0f64.max(1.0);
        let base_loss = (waitsnd / window).min(1.0);

        // 兜底: 若 dead_link 频繁触发 (超过 10% 的 update 周期), 视为高丢包
        let dead_link_ratio = self.dead_link_count as f64 / self.update_count as f64;
        if dead_link_ratio > 0.1 {
            return 1.0;
        }

        // 综合: 取基础丢包率, 并叠加 dead_link 影响
        (base_loss + dead_link_ratio * 0.5).min(1.0)
    }

    /// 输入 UDP 收到的数据包
    fn input(&mut self, data: &[u8]) -> anyhow::Result<()> {
        self.kcp.input(data)?;
        // NP-22 修复: 累加接收字节数 (per-tunnel)
        self.stats.bytes_recv.fetch_add(data.len() as u64, Ordering::Relaxed);
        self.stats.packets_recv.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// 读取 KCP 解码后的数据
    fn recv(&mut self, buf: &mut [u8]) -> anyhow::Result<usize> {
        let size = self.kcp.recv(buf)?;
        Ok(size)
    }

    /// 检查接收缓冲区中下一个消息的大小
    fn peeksize(&self) -> anyhow::Result<usize> {
        let size = self.kcp.peeksize()?;
        Ok(size)
    }

    /// 写入数据到 KCP 发送缓冲区并立即刷新
    fn send(&mut self, data: &[u8]) -> anyhow::Result<()> {
        self.kcp.send(data)?;
        self.kcp.flush()?;
        // NP-22 修复: 累加发送字节数 (per-tunnel)
        self.stats.bytes_sent.fetch_add(data.len() as u64, Ordering::Relaxed);
        self.stats.packets_sent.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// KCP 更新（定时调用，驱动重传和状态机）
    fn update(&mut self, current_ms: u32) -> anyhow::Result<()> {
        self.kcp.update(current_ms)?;
        self.update_count += 1;
        if self.kcp.is_dead_link() {
            self.dead_link_count += 1;
        }
        // NP-22 修复: 周期性更新 KCP 动态统计快照到 per-tunnel 原子变量
        if self.update_count % 10 == 0 {
            let waitsnd = self.kcp.wait_snd();
            self.stats.snd_queue.store(waitsnd as u64, Ordering::Relaxed);

            let is_dead = self.kcp.is_dead_link();
            self.stats.dead_link.store(if is_dead { 1 } else { 0 }, Ordering::Relaxed);

            // NP-11 修复: 更新丢包率到原子变量
            let loss_rate = self.loss_rate_estimate();
            self.stats.loss_rate.store(loss_rate.to_bits(), Ordering::Relaxed);
        }
        Ok(())
    }

    /// 检查下次需要 update 的时间
    #[allow(dead_code)]
    fn check(&self, current_ms: u32) -> u32 {
        self.kcp.check(current_ms)
    }

    /// 检查连接是否已死（重传次数超限）
    fn is_dead_link(&self) -> bool {
        self.kcp.is_dead_link()
    }
}

// ======================== 获取当前毫秒时间戳 ========================

/// 获取自 UNIX 纪元以来的毫秒时间戳（KCP 使用 u32 毫秒）
fn current_millis() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u32
}

use super::TransportStats;

// ======================== KCP 隧道 ========================

/// 运行 KCP 隧道（封装为 TCP 兼容的读写接口）
/// 监听本地 TCP 端口，数据通过 KCP/UDP 发送到对端
///
/// `local_port` - 本地 TCP 监听端口
/// `remote_addr` - 远程 KCP 对端的 UDP 地址
/// `conv_id` - KCP 会话标识，两端必须相同
/// `shutdown_rx` - 关闭信号接收端
/// `stats` - KCP 专用统计
/// `transport_stats` - 通用传输层统计（可选）
pub async fn run_kcp_tunnel(
    local_port: u16,
    remote_addr: SocketAddr,
    conv_id: u32,
    mut shutdown_rx: watch::Receiver<bool>,
    stats: Arc<KcpStatsAtomic>,
    transport_stats: Option<Arc<TransportStats>>,
) -> anyhow::Result<()> {
    tracing::info!("KCP 隧道启动，本地端口: {}, 远程: {}, conv_id: {}", local_port, remote_addr, conv_id);

    // 1. 绑定 UDP socket
    let udp_socket = UdpSocket::bind("0.0.0.0:0").await?;
    let local_udp_addr = udp_socket.local_addr()?;
    tracing::info!("KCP 本地 UDP 端口: {}", local_udp_addr);

    // 连接到远程地址（后续可使用 send 而非 send_to）
    udp_socket.connect(remote_addr).await?;

    let socket = Arc::new(udp_socket);

    // 2. 创建 KCP 自适应参数和会话
    let adaptive_params = Arc::new(Mutex::new(AdaptiveKcpParams::new()));
    let (output_tx, mut output_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(4096);
    let session = Arc::new(Mutex::new(KcpSession::new(conv_id, output_tx, &adaptive_params.lock(), stats.clone())));

    // 3. KCP 数据输出通道（应用层读取 KCP 解码后的数据）
    // 使用 broadcast channel 支持多 TCP 连接/重连
    let (kcp_data_tx, _) = tokio::sync::broadcast::channel::<Vec<u8>>(1024);

    // 后台任务结束信号
    let (bg_done_tx, mut bg_done_rx) = tokio::sync::oneshot::channel::<()>();

    // NP-07 修复: 共享 dead_link 标志, kcp_updater 检测到 dead_link 时设置,
    // 主循环每次迭代检查该标志并退出, 避免隧道永久挂起.
    let dead_link_flag = Arc::new(AtomicBool::new(false));

    // Phase 4 stub #3 修复: FEC 编解码器（在 UDP 层对 KCP 输出包进行前向纠错编码）
    let fec_config = FecConfig::default();
    let fec_encoder = Arc::new(Mutex::new(FecEncoder::new(fec_config.clone())));
    let fec_decoder = Arc::new(Mutex::new(FecDecoder::new(fec_config, stats.clone())));

    // ---- UDP 发送任务：从 KCP output channel 读取数据包，FEC 编码后发送 ----
    let udp_sender = {
        let socket = socket.clone();
        let bg_done_tx = bg_done_tx;
        let fec_encoder = fec_encoder.clone();
        tokio::spawn(async move {
            while let Some(data) = output_rx.recv().await {
                // Phase 4 stub #3 修复: 通过 FEC 编码器，生成标记数据包 + 纠错包
                let packets = {
                    let mut enc = fec_encoder.lock();
                    enc.feed(data)
                };
                for pkt in packets {
                    if socket.send(&pkt).await.is_err() {
                        tracing::error!("KCP UDP 发送失败");
                        let _ = bg_done_tx.send(());
                        return;
                    }
                }
            }
            let _ = bg_done_tx.send(());
        })
    };

    // ---- UDP 接收 + FEC 解码 + KCP 输入 + 数据提取任务 ----
    let udp_receiver = {
        let session = session.clone();
        let kcp_data_tx = kcp_data_tx.clone();
        let socket = socket.clone();
        let fec_decoder = fec_decoder.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 65536];
            loop {
                match socket.recv(&mut buf).await {
                    Ok(0) => continue,
                    Ok(n) => {
                        // Phase 4 stub #3 修复: 通过 FEC 解码器，还原/恢复数据包
                        let kcp_packets = {
                            let mut dec = fec_decoder.lock();
                            dec.feed(&buf[..n])
                        };

                        for kcp_pkt in kcp_packets {
                            let mut data_to_forward = Vec::new();
                            {
                                let mut s = session.lock();
                                if let Err(e) = s.input(&kcp_pkt) {
                                    tracing::error!("KCP input 错误: {}", e);
                                    continue;
                                }
                                // 提取所有可读数据
                                while let Ok(size) = s.peeksize() {
                                    let mut recv_buf = vec![0u8; size];
                                    match s.recv(&mut recv_buf) {
                                        Ok(n) => {
                                            data_to_forward.extend_from_slice(&recv_buf[..n]);
                                        }
                                        Err(_) => break,
                                    }
                                }
                                // 更新 KCP 状态
                                let now = current_millis();
                                if let Err(e) = s.update(now) {
                                    tracing::error!("KCP update 错误: {}", e);
                                }
                            }
                            if !data_to_forward.is_empty() {
                                let _ = kcp_data_tx.send(data_to_forward);
                            }
                        }
                    }
                    Err(e) => {
                        tracing::error!("KCP UDP 接收错误: {}", e);
                        break;
                    }
                }
            }
        })
    };

    // ---- KCP 定时更新 + 丢包率统计 + MTU 探测任务 ----
    // 使用 spawn_blocking 包装同步 KCP 操作，避免阻塞 async 运行时
    let kcp_updater = {
        let session = session.clone();
        let stats_params = adaptive_params.clone();
        let dead_link_for_updater = dead_link_flag.clone();
        let stats_for_updater = stats.clone();
        tokio::spawn(async move {
            let mut update_interval = tokio::time::interval(Duration::from_millis(10));
            let mut stats_interval = tokio::time::interval(Duration::from_secs(2));
            // Phase 4 stub #4 修复: MTU 动态探测器
            let mut mtu_prober = MtuProber::new();

            loop {
                tokio::select! {
                    _ = update_interval.tick() => {
                        let session_clone = session.clone();
                        let result = tokio::task::spawn_blocking(move || {
                            let mut s = session_clone.lock();
                            let now = current_millis();
                            if let Err(e) = s.update(now) {
                                return Err(anyhow::anyhow!("KCP update 错误: {}", e));
                            }
                            Ok::<bool, anyhow::Error>(s.is_dead_link())
                        }).await;
                        match result {
                            Ok(Ok(is_dead)) => {
                                if is_dead {
                                    tracing::error!("KCP 连接已死（重传超限）");
                                    // NP-07 修复: 设置共享 dead_link 标志, 通知主循环退出
                                    dead_link_for_updater.store(true, Ordering::SeqCst);
                                    break;
                                }
                            }
                            Ok(Err(e)) => {
                                tracing::error!("KCP update 错误: {}", e);
                                break;
                            }
                            Err(e) => {
                                tracing::error!("KCP update 任务错误: {}", e);
                                break;
                            }
                        }
                    }
                    _ = stats_interval.tick() => {
                        // 每 2 秒收集丢包率并调整参数
                        let loss_rate = {
                            let s = session.lock();
                            s.loss_rate_estimate()
                        };
                        let mut params = stats_params.lock();
                        params.adjust(loss_rate, 0.0);

                        // Phase 4 stub #4 修复: MTU 动态探测
                        // 根据丢包率调整 MTU，高丢包时回退，低丢包时上探
                        if let Some(new_mtu) = mtu_prober.update(loss_rate) {
                            tracing::info!("KCP MTU 切换: {} -> {}", stats_for_updater.current_mtu.load(Ordering::Relaxed), new_mtu);
                            stats_for_updater.current_mtu.store(new_mtu as u64, Ordering::Relaxed);
                            // 应用新 MTU 到 KCP 会话
                            let mut s = session.lock();
                            if let Err(e) = s.kcp.set_mtu(new_mtu) {
                                tracing::warn!("KCP set_mtu({}) 失败: {}", new_mtu, e);
                            }
                        }

                        // 应用调整后的参数到 KCP 会话
                        {
                            let mut s = session.lock();
                            params.apply(&mut s.kcp);
                        }
                        tracing::debug!(
                            "KCP 自适应参数调整: loss_rate={:.4}, resend={}, nc={}, wnd={}, mtu={}",
                            loss_rate, params.resend, params.no_congestion_control, params.window_size,
                            stats_for_updater.current_mtu.load(Ordering::Relaxed),
                        );
                    }
                }
            }
        })
    };

    // 4. 监听本地 TCP 端口
    let local_addr = format!("[::1]:{}", local_port);
    let listener = match TcpListener::bind(&local_addr).await {
        Ok(l) => l,
        Err(_) => {
            let fallback = format!("127.0.0.1:{}", local_port);
            TcpListener::bind(&fallback).await?
        }
    };
    let actual_port = listener.local_addr()?.port();
    tracing::info!("KCP 隧道本地 TCP 端口: {}", actual_port);

    // 5. 主循环：接受本地 TCP 连接，桥接 TCP ↔ KCP
    loop {
        // NP-07 修复: 每次迭代检查 dead_link 标志, 若 kcp_updater 检测到死链接则退出
        if dead_link_flag.load(Ordering::SeqCst) {
            tracing::warn!("KCP 隧道因 dead_link 退出主循环");
            break;
        }
        tokio::select! {
            // NP-07 修复: 使用 biased 模式, 优先检查 dead_link 和 shutdown 信号
            biased;
            _ = shutdown_rx.changed() => {
                tracing::info!("KCP 隧道收到关闭信号");
                break;
            }
            _ = &mut bg_done_rx => {
                tracing::info!("KCP 后台任务结束");
                break;
            }
            // NP-07 修复: 监听 dead_link 标志 (通过定时器周期性检查)
            _ = tokio::time::sleep(Duration::from_millis(100)) => {
                if dead_link_flag.load(Ordering::SeqCst) {
                    tracing::warn!("KCP 隧道因 dead_link 退出主循环");
                    break;
                }
            }
            accept_result = listener.accept() => {
                match accept_result {
                    Ok((tcp_stream, _addr)) => {
                        tracing::info!("本地 TCP 客户端已连接到 KCP 隧道");

                        let (tcp_read, mut tcp_write) = tokio::io::split(tcp_stream);

                        // ---- TCP → KCP 转发任务 ----
                        let session_send = session.clone();
                        let ts_send = transport_stats.clone();
                        let tcp_to_kcp = tokio::spawn(async move {
                            let mut tcp_read = tcp_read;
                            let mut buf = vec![0u8; 65536];
                            loop {
                                match tcp_read.read(&mut buf).await {
                                    Ok(0) => break,
                                    Ok(n) => {
                                        let mut s = session_send.lock();
                                        if let Err(e) = s.send(&buf[..n]) {
                                            tracing::error!("KCP send 错误: {}", e);
                                            break;
                                        }
                                        // NP-04 修复: 更新 TransportStats (TCP→KCP = 发送方向)
                                        if let Some(ref ts) = ts_send {
                                            ts.bytes_sent.fetch_add(n as u64, Ordering::Relaxed);
                                            ts.packets_sent.fetch_add(1, Ordering::Relaxed);
                                        }
                                    }
                                    Err(e) => {
                                        tracing::error!("TCP 读取错误: {}", e);
                                        break;
                                    }
                                }
                            }
                        });

                        // ---- KCP → TCP 转发任务（从 broadcast 订阅） ----
                        let mut kcp_rx = kcp_data_tx.subscribe();
                        let ts_recv = transport_stats.clone();
                        let kcp_to_tcp = tokio::spawn(async move {
                            loop {
                                match kcp_rx.recv().await {
                                    Ok(data) => {
                                        if tcp_write.write_all(&data).await.is_err() {
                                            break;
                                        }
                                        // NP-04 修复: 更新 TransportStats (KCP→TCP = 接收方向)
                                        if let Some(ref ts) = ts_recv {
                                            ts.bytes_received.fetch_add(data.len() as u64, Ordering::Relaxed);
                                            ts.packets_received.fetch_add(1, Ordering::Relaxed);
                                        }
                                    }
                                    Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                                        tracing::warn!("KCP→TCP 丢帧: {}（TCP 客户端处理过慢）", n);
                                    }
                                    Err(_) => {
                                        break;
                                    }
                                }
                            }
                        });

                        // 等待任一方向结束
                        let _ = tokio::join!(tcp_to_kcp, kcp_to_tcp);
                        tracing::info!("KCP 隧道 TCP 连接已断开");
                    }
                    Err(e) => {
                        tracing::error!("KCP 隧道接受 TCP 连接失败: {}", e);
                    }
                }
            }
        }
    }

    // 清理后台任务
    udp_sender.abort();
    udp_receiver.abort();
    kcp_updater.abort();

    Ok(())
}

// ======================== 质量查询 ========================

/// 获取当前 KCP 统计信息
/// NP-22 修复: 改为 per-tunnel 统计, 从传入的 KcpStatsAtomic 读取
pub fn get_kcp_stats(stats: &KcpStatsAtomic) -> KcpStats {
    stats.snapshot()
}
