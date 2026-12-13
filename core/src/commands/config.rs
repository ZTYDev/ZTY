use crate::managers::ConfigManager;
use crate::models::{
    AppConfig, ConfigStats, SkinConfig,
    GameConfigUpdate, JavaConfigUpdate, DownloadConfigUpdate, SkinConfigUpdate, UiConfigUpdate,
};
use std::path::PathBuf;
use tauri::{AppHandle, State};
use tracing::info;

// CFG-12 修复: 移除外层 Mutex, ConfigManager 内部已有 Mutex 保护 config 与 stats,
// 本身满足 Sync, 可直接被 State 持有, 避免双重锁设计.
pub struct AppState {
    pub config_manager: ConfigManager,
}

/// 把设置页的 KB/s 限速同步到全局下载限速器
fn sync_download_speed_limit(config: &AppConfig) {
    crate::managers::version_download::downloader::set_global_speed_limit_kb(
        config.download.max_speed,
    );
}

#[tauri::command]
pub fn get_config(state: State<AppState>) -> Result<AppConfig, String> {
    let config = state.config_manager.get_config().map_err(|e| e.to_string())?;
    sync_download_speed_limit(&config);
    Ok(config)
}

#[tauri::command]
pub fn update_config(
    state: State<AppState>,
    app_handle: AppHandle,
    config: AppConfig,
) -> Result<(), String> {
    state.config_manager.update_config(config, Some(&app_handle)).map_err(|e| e.to_string())?;
    if let Ok(config) = state.config_manager.get_config() {
        sync_download_speed_limit(&config);
    }
    Ok(())
}

#[tauri::command]
pub fn apply_preset(
    state: State<AppState>,
    app_handle: AppHandle,
    preset: String,
) -> Result<(), String> {
    state.config_manager.apply_preset(preset, Some(&app_handle)).map_err(|e| e.to_string())?;
    if let Ok(config) = state.config_manager.get_config() {
        sync_download_speed_limit(&config);
    }
    Ok(())
}

#[tauri::command]
pub fn get_preset_list() -> Vec<String> {
    AppConfig::get_preset_list()
}

#[tauri::command]
pub fn get_config_stats(state: State<AppState>) -> Result<ConfigStats, String> {
    state.config_manager.get_stats().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_game_config(
    state: State<AppState>,
    app_handle: AppHandle,
    config: GameConfigUpdate,
) -> Result<(), String> {
    state.config_manager.update_game_config(config, Some(&app_handle)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_java_config(
    state: State<AppState>,
    app_handle: AppHandle,
    config: JavaConfigUpdate,
) -> Result<(), String> {
    state.config_manager.update_java_config(config, Some(&app_handle)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_download_config(
    state: State<AppState>,
    app_handle: AppHandle,
    config: DownloadConfigUpdate,
) -> Result<(), String> {
    state.config_manager.update_download_config(config, Some(&app_handle)).map_err(|e| e.to_string())?;
    if let Ok(config) = state.config_manager.get_config() {
        sync_download_speed_limit(&config);
    }
    Ok(())
}

#[tauri::command]
pub fn update_ui_config(
    state: State<AppState>,
    app_handle: AppHandle,
    config: UiConfigUpdate,
) -> Result<(), String> {
    state.config_manager.update_ui_config(config, Some(&app_handle)).map_err(|e| e.to_string())
}

// ==================== 界面布局 ====================

/// 读取持久化的界面布局 (axolotl / zty / pcl)
#[tauri::command]
pub fn get_ui_layout(state: State<AppState>) -> Result<Option<String>, String> {
    let config = state.config_manager.get_config().map_err(|e| e.to_string())?;
    let layout = config.ui.layout.trim().to_ascii_lowercase();
    if layout.is_empty() {
        return Ok(None);
    }
    Ok(Some(layout))
}

/// 保存界面布局
///
/// 首次启动时前端让用户选完布局后调用一次, 之后每次启动都从 config.toml 恢复,
/// 不再依赖浏览器的 localStorage（清缓存 / 换设备都不会丢）。
#[tauri::command]
pub fn set_ui_layout(
    state: State<AppState>,
    app_handle: AppHandle,
    layout: String,
) -> Result<String, String> {
    let normalized = crate::models::UiConfig::normalize_layout(&layout);
    if !crate::models::UiConfig::LAYOUTS_ALLOWED.contains(&normalized.as_str()) {
        return Err(format!(
            "不支持的界面布局: {}, 可选 {:?}",
            layout,
            crate::models::UiConfig::LAYOUTS_ALLOWED
        ));
    }
    let patch = UiConfigUpdate {
        layout: Some(normalized.clone()),
        ..Default::default()
    };
    state
        .config_manager
        .update_ui_config(patch, Some(&app_handle))
        .map_err(|e| e.to_string())?;
    Ok(normalized)
}

#[tauri::command]
pub fn reload_config(state: State<AppState>) -> Result<(), String> {
    state.config_manager.reload().map_err(|e| e.to_string())?;
    if let Ok(config) = state.config_manager.get_config() {
        sync_download_speed_limit(&config);
    }
    Ok(())
}

#[tauri::command]
pub fn reset_config(state: State<AppState>, app_handle: AppHandle) -> Result<(), String> {
    state.config_manager.reset(Some(&app_handle)).map_err(|e| e.to_string())?;
    if let Ok(config) = state.config_manager.get_config() {
        sync_download_speed_limit(&config);
    }
    Ok(())
}

#[tauri::command]
pub fn export_config(state: State<AppState>, path: String) -> Result<(), String> {
    let export_path = PathBuf::from(path);
    state.config_manager.export_config(&export_path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn import_config(state: State<AppState>, app_handle: AppHandle, path: String) -> Result<(), String> {
    let import_path = PathBuf::from(path);
    state.config_manager.import_config(&import_path, Some(&app_handle)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_backups(state: State<AppState>) -> Result<Vec<String>, String> {
    state.config_manager.list_backups().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn restore_backup(state: State<AppState>, app_handle: AppHandle, path: String) -> Result<(), String> {
    let backup_path = PathBuf::from(path);
    state.config_manager.restore_backup(&backup_path, Some(&app_handle)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_skin_config(state: State<AppState>) -> Result<SkinConfig, String> {
    let config = state.config_manager.get_config().map_err(|e| e.to_string())?;
    Ok(config.skin)
}

/// 登录有效期（天）的当前设置, 0 表示永不过期
#[tauri::command]
pub fn get_account_session_days(state: State<AppState>) -> Result<u32, String> {
    let config = state.config_manager.get_config().map_err(|e| e.to_string())?;
    Ok(config.ui.account_session_days)
}

/// 修改登录有效期（天）: 0 = 永不过期, 允许 7 / 14 / 30 / 90
///
/// 缩短有效期时, 会把「按新天数已过期」的账号从当前时刻重新起算,
/// 避免用户一改设置就全部账号立刻失效。返回受影响的账号数量。
#[tauri::command]
pub fn set_account_session_days(
    state: State<AppState>,
    app_handle: AppHandle,
    days: u32,
) -> Result<u32, String> {
    if !crate::models::UiConfig::ACCOUNT_SESSION_DAYS_ALLOWED.contains(&days) {
        return Err(format!(
            "不支持的有效期: {} 天, 可选 {:?}",
            days,
            crate::models::UiConfig::ACCOUNT_SESSION_DAYS_ALLOWED
        ));
    }
    let patch = UiConfigUpdate {
        account_session_days: Some(days),
        ..Default::default()
    };
    state
        .config_manager
        .update_ui_config(patch, Some(&app_handle))
        .map_err(|e| e.to_string())?;

    crate::managers::account_session::rebase_after_policy_change(days)
        .map_err(|e| e.to_string())
        .map(|count| count as u32)
}

/// 立即让某个账号的登录状态失效（用户主动「全部退出登录」时使用）
///
/// 做法是把最近登录时间回拨到有效期之外, 而不删除账号:
/// 账号、皮肤、备注都还在, 只是下次启动游戏需要重新登录一次。
#[tauri::command]
pub async fn expire_account_session(
    account_type: String,
    uuid: String,
    server_url: Option<String>,
) -> Result<(), String> {
    let days = crate::managers::account_session::session_days().max(1);
    // 回拨到明确过期: 起点 - (days + 1) 天
    let backdated = (chrono::Utc::now() - chrono::Duration::days(days as i64 + 1)).to_rfc3339();

    match account_type.as_str() {
        "microsoft" => {
            let mut account = crate::auth::token_store::load_all_accounts()
                .into_iter()
                .find(|a| a.uuid == uuid)
                .ok_or_else(|| "未找到账号".to_string())?;
            account.last_login_at = Some(backdated);
            crate::auth::token_store::save_account(account)?;
            info!("[Account] 账号 {} 已按要求退出登录", uuid);
            Ok(())
        }
        "yggdrasil" => {
            let server_url = server_url.unwrap_or_default();
            crate::managers::yggdrasil_store::update_account_fields_if_exists(
                &server_url,
                &uuid,
                |existing| {
                    existing.last_login_at = Some(backdated.clone());
                    Ok(())
                },
            )?;
            info!("[Account] 皮肤站账号 {} @ {} 已按要求退出登录", uuid, server_url);
            Ok(())
        }
        other => Err(format!("不支持让该类型账号退出登录: {}", other)),
    }
}

/// 查询账号登录会话状态, 供启动游戏前判断是否需要重新登录
///
/// - `account_type`: `microsoft` / `yggdrasil`（离线账号不需要登录, 也不受限）
/// - `server_url`: 皮肤站账号必填
#[tauri::command]
pub async fn get_account_session_status(
    account_type: String,
    uuid: String,
    server_url: Option<String>,
) -> Result<AccountSessionStatus, String> {
    use crate::managers::account_session;

    let days = account_session::session_days();
    let status = match account_type.as_str() {
        "microsoft" => {
            let account = crate::auth::token_store::load_all_accounts()
                .into_iter()
                .find(|a| a.uuid == uuid)
                .ok_or_else(|| "未找到账号".to_string())?;
            AccountSessionStatus::build(
                "microsoft",
                None,
                &account.created_at,
                account.last_login_at.as_deref(),
                days,
            )
        }
        "yggdrasil" => {
            let server_url = server_url.unwrap_or_default();
            let account = crate::managers::yggdrasil_store::load_all_accounts()
                .into_iter()
                .find(|a| a.uuid == uuid && a.server_url == server_url)
                .ok_or_else(|| "未找到账号".to_string())?;
            AccountSessionStatus::build(
                "yggdrasil",
                Some(account.server_url.clone()),
                &account.created_at,
                account.last_login_at.as_deref(),
                days,
            )
        }
        // 离线账号没有凭据可以盗用, 永不过期
        _ => AccountSessionStatus {
            account_type: account_type.clone(),
            server_url: None,
            session_days: 0,
            expires_at: None,
            remaining_seconds: None,
            expired: false,
        },
    };
    Ok(status)
}

/// 账号登录会话状态
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AccountSessionStatus {
    pub account_type: String,
    pub server_url: Option<String>,
    /// 当前设置的有效期（天）, 0 表示永不过期
    pub session_days: u32,
    /// 有效期截止时间 (RFC3339), None 表示永不过期
    pub expires_at: Option<String>,
    /// 距离过期的剩余秒数（可能为负）
    pub remaining_seconds: Option<i64>,
    pub expired: bool,
}

impl AccountSessionStatus {
    fn build(
        account_type: &str,
        server_url: Option<String>,
        created_at: &str,
        last_login_at: Option<&str>,
        days: u32,
    ) -> Self {
        let expires_at = crate::managers::account_session::expires_at(created_at, last_login_at, days);
        let remaining_seconds = expires_at
            .as_deref()
            .and_then(crate::managers::account_session::parse_time)
            .map(|t| (t - chrono::Utc::now()).num_seconds());
        Self {
            account_type: account_type.to_string(),
            server_url,
            session_days: days,
            expired: crate::managers::account_session::is_expired(created_at, last_login_at, days),
            expires_at,
            remaining_seconds,
        }
    }
}

#[tauri::command]
pub fn update_skin_config(
    state: State<AppState>,
    app_handle: AppHandle,
    config: SkinConfigUpdate,
) -> Result<(), String> {
    state.config_manager.update_skin_config(config, Some(&app_handle)).map_err(|e| e.to_string())
}
