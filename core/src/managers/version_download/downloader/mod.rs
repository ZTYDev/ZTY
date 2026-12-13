//! 统一下载器子模块。
//!
//! 移植自 oaoi 启动器, 提供下载源冷却、限速、健康判断、Range 探测、候选源规划、
//! 全局连接池、分片状态机、下载专用 runtime。这些是自包含的工具模块,
//! 可被 version_download 管理器按需调用。
//!
//! 设计目标:
//! - 源冷却: 记录限流/慢速/卡死的源, 在冷却期内跳过
//! - 限速: 全局共享的字节/秒限速器, 运行时可调
//! - 健康判断: 单候选源卡死/过慢检测, 触发换源
//! - Range 探测: 判断地址是否支持分片下载
//! - 候选源规划: 按冷却表调整候选源顺序
//! - 连接池: 全局共享, 限制总并发连接数 (移植自 oaoi pool.rs)
//! - 分片状态机: 单文件多连接切片下载的核心数据结构 (移植自 oaoi segment.rs)
//! - 下载 runtime: 独立 tokio runtime, 不与 UI 争抢 CPU

pub mod control;
pub mod health;
pub mod options;
pub mod probe;
pub mod pool;
pub mod runtime;
pub mod segment;
pub mod source_cooldown;
pub mod source_selector;
pub mod throttle;

pub use control::DownloadControl;
pub use health::{CandidateHealth, CandidateHealthAction, CandidateHealthConfig};
pub use options::DownloadEngineOptions;
pub use probe::{RangeProbe, ContentRange};
pub use pool::{ConnectionPool, ConnectionPermit};
pub use runtime::{build_download_runtime, shared_download_runtime, spawn_on_download};
pub use segment::{
    all_segments_done, current_downloaded, first_segment_error, fresh_segments,
    max_connections_for_size, next_waiting_segment, snapshot_segments, split_largest_segment,
    update_max_connections_seen, FileRuntimeState, Segment, SegmentRuntimeSnapshot,
};
pub use source_cooldown::{SourceCooldowns, SourceCooldownSnapshot, source_key, is_source_pressure_error};
pub use source_selector::plan_candidates;
pub use throttle::{
    global_throttle, set_global_speed_limit, set_global_speed_limit_kb, GlobalThrottle,
};
