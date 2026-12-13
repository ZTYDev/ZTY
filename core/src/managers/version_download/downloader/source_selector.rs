//! 候选源启动前规划。
//!
//! 移植自 oaoi 启动器。正式下载前不主动请求所有源，避免导入大量文件时被预探测拖慢。
//! 这里只根据冷却表把明确冷却中的源后移，其他源保持业务层给出的原始顺序。

use super::options::DownloadEngineOptions;
use super::source_cooldown::SourceCooldowns;

/// 候选源信息 (业务层构造, 字段与 oaoi 的 DownloadCandidate 对齐)。
#[derive(Clone, Debug)]
pub struct DownloadCandidate {
    pub url: String,
    pub priority: u32,
}

/// 候选源规划: 把冷却中的源后移, 不主动请求所有源。
///
/// 注意: 此函数仅根据冷却表调整顺序, 不会发起 HTTP 请求。
pub fn plan_candidates(
    candidates: Vec<DownloadCandidate>,
    cooldowns: &SourceCooldowns,
    options: &DownloadEngineOptions,
) -> Vec<DownloadCandidate> {
    if !options.source_cooldown_reorder_enabled || candidates.len() < 2 {
        return candidates;
    }

    let mut normal = Vec::new();
    let mut cooling = Vec::new();
    for candidate in candidates {
        if cooldowns.remaining_for_url(&candidate.url).is_some() {
            cooling.push(candidate);
        } else {
            normal.push(candidate);
        }
    }

    normal.extend(cooling);
    normal
}
