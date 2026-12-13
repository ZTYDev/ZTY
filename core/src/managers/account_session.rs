//! 账号登录有效期（会话过期）管理
//!
//! 目的: 正版（微软）与皮肤站（Yggdrasil）账号的登录状态不应永久有效,
//! 否则本机上的 `ms_accounts.json` / `yggdrasil_accounts.json` 一旦被复制走,
//! 别人就能无限期冒用玩家身份。这里给登录状态加一个硬性有效期:
//!
//! - 有效期从「最近一次成功登录」的 `last_login_at` 起算, 默认 7 天;
//! - 有效期天数为 0 表示「永不过期」（用户可在设置里自行选择）;
//! - 到期后**不静默续期**（否则等于永不失效）, 需要用户重新走一次登录流程;
//! - 离线账号不参与此机制（无凭据可盗）。
//!
//! 用户主动修改有效期天数时, 所有已保存账号按新的天数重新起算
//! （见 [`rebase_after_policy_change`]）, 避免「改成 7 天后一打开启动器
//! 全部账号立刻过期」这种突兀体验。
//!
//! 天数存放在 `config/config.toml` 的 `[ui] account_session_days`,
//! 单独读取文件而不依赖 `AppState`, 以便存储层在无 `AppHandle` 时也能使用。

use chrono::{DateTime, Duration, Utc};
use std::fs;
use std::path::PathBuf;
use tracing::{info, warn};

use crate::utils::{atomic_write, get_app_base_dir};

/// 设置项缺失或非法时使用的默认有效期（天）
pub const DEFAULT_SESSION_DAYS: u32 = 7;
/// 允许的有效期天数（0 = 永不过期）
pub const ALLOWED_SESSION_DAYS: [u32; 5] = [0, 7, 14, 30, 90];

fn config_path() -> PathBuf {
    get_app_base_dir().join("config").join("config.toml")
}

/// 读取用户在设置中选择的登录有效期（天）
pub fn session_days() -> u32 {
    let path = config_path();
    let Ok(content) = fs::read_to_string(&path) else {
        return DEFAULT_SESSION_DAYS;
    };
    let Ok(value) = content.parse::<toml::Value>() else {
        warn!("[AccountSession] config.toml 解析失败, 使用默认有效期 {} 天", DEFAULT_SESSION_DAYS);
        return DEFAULT_SESSION_DAYS;
    };
    let days = value
        .get("ui")
        .and_then(|ui| ui.get("account_session_days").or_else(|| ui.get("accountSessionDays")))
        .and_then(|v| v.as_integer())
        .unwrap_or(DEFAULT_SESSION_DAYS as i64);
    if days < 0 || days > 3650 {
        warn!("[AccountSession] config.toml 中的有效期 {} 非法, 使用默认值", days);
        return DEFAULT_SESSION_DAYS;
    }
    days as u32
}

/// 解析 RFC3339 时间字符串
pub fn parse_time(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// 计算过期时间: 永不过期时返回 `None`
///
/// 起点优先取 `last_login_at`（最近一次成功登录 / 令牌刷新）,
/// 缺失时回退到 `created_at`（老账号可能没有 last_login_at）。
pub fn expires_at(created_at: &str, last_login_at: Option<&str>, days: u32) -> Option<String> {
    if days == 0 {
        return None;
    }
    let base = last_login_at
        .and_then(parse_time)
        .or_else(|| parse_time(created_at))?;
    Some((base + Duration::days(days as i64)).to_rfc3339())
}

/// 是否已过期（永不过期恒为 false）
pub fn is_expired(created_at: &str, last_login_at: Option<&str>, days: u32) -> bool {
    match expires_at(created_at, last_login_at, days) {
        Some(exp) => match parse_time(&exp) {
            Some(t) => Utc::now() > t,
            None => false,
        },
        None => false,
    }
}

/// 用户修改有效期天数后, 让已有账号按新天数从「现在」重新起算
///
/// 返回被更新的账号数量。天数设为 0 时无需调用（所有账号都不过期）。
/// 只对「按新天数已经过期」的账号重新起算, 未过期的账号保持原节奏。
pub fn rebase_after_policy_change(days: u32) -> Result<usize, String> {
    if days == 0 {
        return Ok(0);
    }
    let now = Utc::now().to_rfc3339();
    let mut touched = 0usize;

    // 正版账号: 逐条通过 save_account 做字段级合并（保留 is_selected / created_at）
    for acc in crate::auth::token_store::load_all_accounts() {
        if is_expired(&acc.created_at, acc.last_login_at.as_deref(), days) {
            let mut updated = acc.clone();
            updated.last_login_at = Some(now.clone());
            match crate::auth::token_store::save_account(updated) {
                Ok(()) => touched += 1,
                Err(e) => warn!("[AccountSession] 重新起算正版账号 {} 有效期失败: {}", acc.uuid, e),
            }
        }
    }

    // 皮肤站账号
    for acc in crate::managers::yggdrasil_store::load_all_accounts() {
        if !is_expired(&acc.created_at, acc.last_login_at.as_deref(), days) {
            continue;
        }
        match crate::managers::yggdrasil_store::update_account_fields_if_exists(
            &acc.server_url,
            &acc.uuid,
            |existing| {
                existing.last_login_at = Some(now.clone());
                Ok(())
            },
        ) {
            Ok(()) => touched += 1,
            Err(e) => warn!("[AccountSession] 重新起算皮肤站账号 {} 有效期失败: {}", acc.uuid, e),
        }
    }

    if touched > 0 {
        info!("[AccountSession] 策略变更, 已重新起算 {} 个账号的有效期 ({} 天)", touched, days);
    }
    Ok(touched)
}
