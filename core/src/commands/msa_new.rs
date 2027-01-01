use crate::auth::*;
use crate::auth::token_store::{self, AccountInfo, StoredAccount};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use tauri::{AppHandle, Manager, command};
use tracing::{info, error, warn};

// ===================== 共享 HTTP 客户端 =====================

fn get_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("创建HTTP客户端失败")
    })
}

// Bug A-09 修复(方案B): 设备码轮询并发保护锁。
// 使用 tokio::sync::Mutex 的 try_lock 防止重入：前端轮询定时器可能在上一次
// 轮询未完成时触发新轮询，导致并发执行。try_lock 失败时返回"正在处理中"。
static DEVICE_POLL_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

fn get_device_poll_lock() -> &'static tokio::sync::Mutex<()> {
    DEVICE_POLL_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

// ===================== 前端接口返回数据结构 =====================

/// 设备码登录响应（阶段一返回给前端）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceLoginResponse {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u32,
    pub interval: u32,
    pub message: String,
}

impl From<DeviceCodeInfo> for DeviceLoginResponse {
    fn from(d: DeviceCodeInfo) -> Self {
        DeviceLoginResponse {
            user_code: d.user_code,
            verification_uri: d.verification_uri,
            expires_in: d.expires_in,
            interval: d.interval,
            message: d.message,
        }
    }
}

/// 设备码轮询响应（阶段二返回给前端）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevicePollResponse {
    pub done: bool,
    pub account: Option<AccountInfo>,
    pub error: Option<String>,
    pub expires_in: Option<u32>,
}

/// 浏览器登录返回结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserLoginResponse {
    pub success: bool,
    pub account: Option<AccountInfo>,
    pub error: Option<String>,
    /// Bug A-04 修复(方案B): 标识账号是否已成功保存到磁盘。
    /// `None` 表示登录失败（未进入保存流程）；`Some(true)` 表示已保存；
    /// `Some(false)` 表示登录成功但保存失败，下次启动需重新登录。
    #[serde(default)]
    pub saved: Option<bool>,
    /// Bug A-04 修复(方案B): 保存失败时的警告信息
    #[serde(default)]
    pub warning: Option<String>,
}

/// 账号列表（前端展示用）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountListResponse {
    pub accounts: Vec<AccountInfo>,
    pub selected_uuid: Option<String>,
}

/// 通用操作结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationResult {
    pub success: bool,
    pub message: String,
}

// ===================== 命令：浏览器 WebView 登录 =====================
///
/// 前端调用此命令后，后端会自动打开 Tauri 内置 Webview 窗口，
/// 用户完成微软登录后窗口自动关闭，返回登录结果。
///
/// ## 前端调用示例 (JavaScript)
/// ```javascript
/// import { invoke } from '@tauri-apps/api/core';
/// 
/// // 启动浏览器登录
/// const result = await invoke('invoke_command_browser_login');
/// if (result.success) {
///   console.log('登录成功:', result.account);
///   // result.account 结构: { username, uuid, xbox_user_hash, skin_url, cape_url, is_selected, created_at, last_login_at }
/// } else {
///   console.error('登录失败:', result.error);
/// }
/// ```
#[command]
pub async fn invoke_command_browser_login(app: AppHandle) -> BrowserLoginResponse {
    info!("[Command] invoke_command_browser_login 被调用");

    // 尝试获取登录锁
    if let Err(e) = try_acquire_auth_lock(LoginMethod::Browser).await {
        error!("[Command] 获取登录锁失败: {}", e);
        return BrowserLoginResponse {
            success: false,
            account: None,
            error: Some(e),
            saved: None,
            warning: None,
        };
    }

    let http_client = get_http_client();
    let result = msa_browser::browser_login(&app, http_client).await;

    // 释放登录锁
    release_auth_lock().await;

    match result {
        Ok(mc_account) => {
            info!("[Command] 浏览器登录成功: {} ({})", mc_account.username, mc_account.uuid);

            // 保存到本地
            let stored = mc_account.to_stored();
            let account_info = mc_account.to_account_info();
            // Bug A-04 修复(方案B): 保存失败时返回 saved: false 警告，
            // 让前端知道账号未持久化，下次启动需重新登录。
            let (saved, warning) = match token_store::save_account(stored) {
                Ok(()) => (Some(true), None),
                Err(e) => {
                    error!("[Command] 保存账号失败: {}", e);
                    (Some(false), Some(format!("账号保存失败，下次启动需重新登录: {}", e)))
                }
            };

            BrowserLoginResponse {
                success: true,
                account: Some(account_info),
                error: None,
                saved,
                warning,
            }
        }
        Err(e) => {
            error!("[Command] 浏览器登录失败: {}", e);
            BrowserLoginResponse {
                success: false,
                account: None,
                error: Some(e),
                saved: None,
                warning: None,
            }
        }
    }
}

// ===================== 命令：设备码登录（阶段一） =====================
///
/// 前端调用此命令来启动设备码登录流程。
/// 返回验证码和 aka.ms/remoteconnect 链接，前端需要展示给用户。
/// 然后前端应启动定时器，每隔 `interval` 秒调用 `invoke_command_device_poll`。
///
/// ## 前端调用示例 (JavaScript)
/// ```javascript
/// import { invoke } from '@tauri-apps/api/core';
/// 
/// // 阶段一：获取设备码
/// const deviceInfo = await invoke('invoke_command_device_login');
/// // deviceInfo 结构: { user_code: 'XXXXXXX', verification_uri: 'https://aka.ms/remoteconnect', expires_in: 900, interval: 5, message: '...' }
/// // 显示给用户: "请在浏览器中打开 deviceInfo.verification_uri 并输入验证码 deviceInfo.user_code"
///
/// // 阶段二：在定时器中轮询
/// const pollInterval = setInterval(async () => {
///   const pollResult = await invoke('invoke_command_device_poll');
///   // pollResult 结构: { done: false, account: null, error: null, expires_in: 800 }
///   if (pollResult.done) {
///     clearInterval(pollInterval);
///     if (pollResult.account) {
///       console.log('登录成功:', pollResult.account);
///     } else {
///       console.error('登录失败:', pollResult.error);
///     }
///   } else if (pollResult.error) {
///     clearInterval(pollInterval);
///     console.error('轮询出错:', pollResult.error);
///   }
/// }, deviceInfo.interval * 1000);
/// ```
#[command]
pub async fn invoke_command_device_login() -> Result<DeviceLoginResponse, String> {
    info!("[Command] invoke_command_device_login 被调用");

    // Bug A-01 修复(方案B): 使用 RAII 守卫管理认证锁。
    // 若 device_code_start 失败，guard 在 drop 时自动释放锁，防止锁永久泄漏。
    // 若成功，调用 disarm() 保留锁供后续轮询使用。
    let mut guard = try_acquire_auth_lock_guard(LoginMethod::DeviceCode).await?;

    let http_client = get_http_client();
    let info = msa_device::device_code_start(http_client).await?;

    // 成功路径：保留锁，后续 invoke_command_device_poll 会在完成时释放
    guard.disarm();
    Ok(DeviceLoginResponse::from(info))
}

// ===================== 命令：设备码登录（阶段二，轮询） =====================

#[command]
pub async fn invoke_command_device_poll() -> DevicePollResponse {
    info!("[Command] invoke_command_device_poll 被调用");

    // 检查当前登录方法是否为设备码
    match get_current_method().await {
        Some(LoginMethod::DeviceCode) => {}
        Some(_) => {
            return DevicePollResponse {
                done: true,
                account: None,
                error: Some("当前不是设备码登录流程".to_string()),
                expires_in: None,
            };
        }
        None => {
            return DevicePollResponse {
                done: true,
                account: None,
                error: Some("没有正在进行的登录流程".to_string()),
                expires_in: None,
            };
        }
    }

    // Bug A-09 修复(方案B): 使用 try_lock 防止轮询重入。
    // 前端轮询定时器可能在上一次轮询未完成时触发新轮询，导致并发执行。
    // try_lock 失败时返回"正在处理中"，前端应忽略此次响应。
    let _poll_guard = match get_device_poll_lock().try_lock() {
        Ok(guard) => guard,
        Err(_) => {
            info!("[Command] 设备码轮询正在进行中，跳过此次重入");
            return DevicePollResponse {
                done: false,
                account: None,
                error: Some("正在处理上一次轮询，请稍后再试".to_string()),
                expires_in: None,
            };
        }
    };

    let http_client = get_http_client();
    let result = msa_device::device_code_poll(http_client).await;

    match result {
        Ok(Some(mc_account)) => {
            info!("[Command] 设备码登录成功: {} ({})", mc_account.username, mc_account.uuid);

            let account_info = mc_account.to_account_info();
            if let Err(e) = token_store::save_account(mc_account.to_stored()) {
                error!("[Command] 保存账号失败: {}", e);
            }

            release_auth_lock().await;

            DevicePollResponse {
                done: true,
                account: Some(account_info),
                error: None,
                expires_in: None,
            }
        }
        Ok(None) => {
            // 用户尚未确认，继续等待
            let expires_in = {
                let state = crate::auth::AUTH_STATE.lock().await;
                state.device_code_expires_at.map(|exp| {
                    exp.saturating_duration_since(std::time::Instant::now())
                        .as_secs() as u32
                })
            };

            DevicePollResponse {
                done: false,
                account: None,
                error: None,
                expires_in,
            }
        }
        Err(e) => {
            error!("[Command] 设备码轮询失败: {}", e);
            release_auth_lock().await;

            DevicePollResponse {
                done: true,
                account: None,
                error: Some(e),
                expires_in: None,
            }
        }
    }
}

// ===================== 命令：取消正在进行的登录 =====================

/// 取消正在进行的微软登录流程。
///
/// 执行步骤：
/// 1. 设置全局 cancel_flag = true，让登录流程中的取消检查点（msa_browser 的
///    `wait_for_cancel_signal`、msa_device 的轮询检查、exchange_full_token_chain
///    的阶段检查）检测到取消信号并退出。
/// 2. 关闭浏览器登录打开的 Webview 窗口（如果存在），避免窗口残留。
/// 3. 释放登录锁，允许用户发起新的登录。
///
/// 注意：`release_auth_lock` 不会重置 cancel_flag（见其文档注释），
/// cancel_flag 会在下一次 `try_acquire_auth_lock` 时被重置为 false。
#[command]
pub async fn invoke_command_cancel_login(app: AppHandle) -> OperationResult {
    info!("[Command] invoke_command_cancel_login 被调用");

    // 1. 设置取消标志
    set_cancel_flag(true).await;

    // 2. 关闭浏览器登录 Webview 窗口（如果存在）
    //    msa_browser::browser_login 在创建窗口后会将标签存入全局状态，
    //    这里读取标签并关闭对应窗口，确保即使 Webview 处于阻塞等待状态
    //    也能被强制关闭。
    if let Some(label) = get_browser_window_label().await {
        info!("[Command] 尝试关闭登录窗口: {}", label);
        if let Some(window) = app.get_webview_window(&label) {
            if let Err(e) = window.close() {
                warn!("[Command] 关闭登录窗口失败: {}", e);
            } else {
                info!("[Command] 登录窗口已关闭");
            }
        }
        // 清理全局状态中的窗口标签
        set_browser_window_label(None).await;
    }

    // 3. 释放登录锁
    release_auth_lock().await;

    OperationResult {
        success: true,
        message: "登录已取消".to_string(),
    }
}

// ===================== 命令：获取所有已保存的账号 =====================
///
/// 返回本地持久化存储的所有微软账号列表，以及当前选中的账号 uuid。
/// 前端的「账号管理」页面用此命令展示已登录的账号列表。
///
/// ## 前端调用示例 (JavaScript)
/// ```javascript
/// import { invoke } from '@tauri-apps/api/core';
/// 
/// const result = await invoke('invoke_command_get_saved_account');
/// // result 结构: { accounts: [...], selected_uuid: 'xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx' }
/// // accounts[i] 结构: { username, uuid, xbox_user_hash, skin_url, cape_url, is_selected, created_at, last_login_at }
/// console.log('已保存账号:', result.accounts);
/// console.log('当前选中:', result.selected_uuid);
/// ```
#[command]
pub async fn invoke_command_get_saved_account() -> AccountListResponse {
    info!("[Command] invoke_command_get_saved_account 被调用");

    let accounts = token_store::load_all_accounts();
    let selected_uuid = accounts.iter().find(|a| a.is_selected).map(|a| a.uuid.clone());

    let account_infos: Vec<AccountInfo> = accounts.into_iter().map(AccountInfo::from).collect();

    AccountListResponse {
        accounts: account_infos,
        selected_uuid,
    }
}

// ===================== 命令：删除指定账号 =====================
///
/// 根据 uuid 删除本地存储的账号及其令牌缓存。对应「注销」操作。
///
/// ## 前端调用示例 (JavaScript)
/// ```javascript
/// import { invoke } from '@tauri-apps/api/core';
/// 
/// const result = await invoke('invoke_command_logout', { uuid: 'xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx' });
/// // result 结构: { success: true, message: '已删除账号: xxxx' }
/// ```
#[command]
pub async fn invoke_command_logout(uuid: String) -> OperationResult {
    info!("[Command] invoke_command_logout 被调用, uuid={}", uuid);

    match token_store::delete_account(&uuid) {
        Ok(()) => OperationResult {
            success: true,
            message: format!("已删除账号: {}", uuid),
        },
        Err(e) => OperationResult {
            success: false,
            message: format!("删除账号失败: {}", e),
        },
    }
}

// ===================== 命令：切换选中账号 =====================
///
/// 设置指定 uuid 的账号为选中状态，同时取消其他账号的选中状态。
/// 用于在多个已登录账号间切换。
///
/// ## 前端调用示例 (JavaScript)
/// ```javascript
/// import { invoke } from '@tauri-apps/api/core';
/// 
/// await invoke('invoke_command_select_account', { uuid: 'xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx' });
/// ```
#[command]
pub async fn invoke_command_select_account(uuid: String) -> OperationResult {
    info!("[Command] invoke_command_select_account 被调用, uuid={}", uuid);

    match token_store::select_account(&uuid) {
        Ok(()) => OperationResult {
            success: true,
            message: format!("已选中账号: {}", uuid),
        },
        Err(e) => OperationResult {
            success: false,
            message: format!("选中账号失败: {}", e),
        },
    }
}

// ===================== 命令：静默刷新账号令牌 =====================
///
/// 使用 refresh_token 静默刷新指定账号的访问令牌。
/// 如果 refresh_token 已过期，需要用户重新登录。
///
/// ## 前端调用示例 (JavaScript)
/// ```javascript
/// import { invoke } from '@tauri-apps/api/core';
/// 
/// const result = await invoke('invoke_command_refresh_account', { uuid: 'xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx' });
/// if (result.success) {
///   console.log('刷新成功');
/// } else {
///   console.error('刷新失败，需要重新登录:', result.message);
/// }
/// ```
#[command]
pub async fn invoke_command_refresh_account(uuid: String) -> OperationResult {
    info!("[Command] invoke_command_refresh_account 被调用, uuid={}", uuid);

    let stored_accounts = token_store::load_all_accounts();
    let stored = match stored_accounts.iter().find(|a| a.uuid == uuid) {
        Some(s) => s.clone(),
        None => {
            return OperationResult {
                success: false,
                message: "未找到指定账号".to_string(),
            };
        }
    };

    let http_client = get_http_client();
    match refresh_and_reauth(http_client, &stored).await {
        Ok(mc_account) => {
            // 更新本地存储
            let new_stored = StoredAccount {
                access_token: mc_account.access_token.clone(),
                refresh_token: mc_account.refresh_token.clone().unwrap_or_default(),
                username: mc_account.username.clone(),
                uuid: mc_account.uuid.clone(),
                xbox_user_hash: mc_account.xbox_user_hash.clone(),
                skin_url: mc_account.skin_url.clone(),
                cape_url: mc_account.cape_url.clone(),
                is_selected: stored.is_selected,
                created_at: stored.created_at,
                last_login_at: Some(chrono::Utc::now().to_rfc3339()),
            };
            if let Err(e) = token_store::save_account(new_stored) {
                error!("[Command] 刷新后保存账号失败: {}", e);
            }

            OperationResult {
                success: true,
                message: format!("账号 {} 刷新成功", mc_account.username),
            }
        }
        Err(e) => {
            error!("[Command] 账号 {} 刷新失败: {}", uuid, e);
            OperationResult {
                success: false,
                message: format!("刷新失败，请重新登录: {}", e),
            }
        }
    }
}

// ===================== 命令：获取指定账号的 access_token（游戏启动用） =====================
///
/// 前端启动游戏时需要 access_token 和 uuid，但 MsAccountInfo 出于安全不含敏感字段。
/// 此命令仅供游戏启动流程使用，返回 access_token + uuid + username + xbox_user_hash。
///
/// ## 前端调用示例 (JavaScript)
/// ```javascript
/// const tokenInfo = await invoke('invoke_command_get_account_token', { uuid: 'xxx' });
/// // tokenInfo: { access_token, uuid, username, xbox_user_hash } 或 null
/// ```
#[command]
pub async fn invoke_command_get_account_token(uuid: String) -> Option<AccountTokenInfo> {
    info!("[Command] invoke_command_get_account_token 被调用, uuid={}", uuid);

    let accounts = token_store::load_all_accounts();
    let account = match accounts.iter().find(|a| a.uuid == uuid) {
        Some(a) => a.clone(),
        None => {
            info!("[Command] 未找到账号: {}", uuid);
            return None;
        }
    };

    // 登录有效期校验: 到期后禁止静默续期, 否则「7 天必须重新登录」形同虚设。
    // 前端会在启动前提示用户重新登录; 这里兜底, 防止绕过前端直接拿令牌。
    let session_days = crate::managers::account_session::session_days();
    if crate::managers::account_session::is_expired(
        &account.created_at,
        account.last_login_at.as_deref(),
        session_days,
    ) {
        warn!(
            "[Command] 账号 {} 登录有效期已过 ({} 天), 拒绝静默续期, 需要重新登录",
            uuid, session_days
        );
        return None;
    }

    // Bug A-03 修复(方案B): 基于 JWT 过期时间的智能刷新。
    // 如果 access_token 距过期时间超过 5 分钟，直接使用现有 token，不刷新，
    // 避免每次启动游戏都向微软服务器发起多次 HTTP 请求。
    if is_token_still_valid(&account.access_token) {
        info!("[Command] access_token 仍然有效，跳过刷新");
        return Some(AccountTokenInfo {
            access_token: account.access_token,
            uuid: account.uuid,
            username: account.username,
            xbox_user_hash: account.xbox_user_hash,
        });
    }

    // 尝试检查令牌是否还有效（如果过期则自动刷新）
    let http_client = get_http_client();
    let final_account = if let Ok(refreshed) = refresh_and_reauth(http_client, &account).await {
        // 刷新成功，更新存储
        let new_stored = StoredAccount {
            access_token: refreshed.access_token.clone(),
            // MinecraftAccount.refresh_token 为 Option<String>，刷新接口可能不返回新值，
            // 此时保留原有 refresh_token 以便下次刷新（与 to_stored 中 unwrap_or_default 逻辑一致，
            // 但此处优先回退到原 token 避免丢失）
            refresh_token: refreshed.refresh_token.clone().unwrap_or_else(|| account.refresh_token.clone()),
            username: refreshed.username.clone(),
            uuid: refreshed.uuid.clone(),
            xbox_user_hash: refreshed.xbox_user_hash.clone(),
            skin_url: refreshed.skin_url.clone(),
            cape_url: refreshed.cape_url.clone(),
            is_selected: account.is_selected,
            created_at: account.created_at,
            last_login_at: Some(chrono::Utc::now().to_rfc3339()),
        };
        if let Err(e) = token_store::save_account(new_stored) {
            error!("[Command] 刷新后保存账号失败: {}", e);
        }
        refreshed
    } else {
        // 刷新失败，仍返回旧的 access_token（可能已过期，由调用方处理）
        info!("[Command] 令牌刷新失败，返回现有令牌");
        MinecraftAccount {
            username: account.username,
            uuid: account.uuid,
            access_token: account.access_token,
            refresh_token: Some(account.refresh_token),
            xbox_user_hash: account.xbox_user_hash,
            skin_url: account.skin_url,
            cape_url: account.cape_url,
        }
    };

    Some(AccountTokenInfo {
        access_token: final_account.access_token,
        uuid: final_account.uuid,
        username: final_account.username,
        xbox_user_hash: final_account.xbox_user_hash,
    })
}

/// 游戏启动用的令牌信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountTokenInfo {
    pub access_token: String,
    pub uuid: String,
    pub username: String,
    pub xbox_user_hash: String,
}

#[command]
pub fn generate_offline_uuid(username: String) -> String {
    use md5::{Digest, Md5};

    let input = format!("OfflinePlayer:{}", username);
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    let mut hash: [u8; 16] = hasher.finalize().into();

    hash[6] = (hash[6] & 0x0F) | 0x30;
    hash[8] = (hash[8] & 0x3F) | 0x80;

    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]),
        u16::from_be_bytes([hash[4], hash[5]]),
        u16::from_be_bytes([hash[6], hash[7]]),
        u16::from_be_bytes([hash[8], hash[9]]),
        u64::from_be_bytes([hash[10], hash[11], hash[12], hash[13], hash[14], hash[15], 0, 0]) >> 16,
    )
}
