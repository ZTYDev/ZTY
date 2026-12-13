//! 微软账号本地存储相关命令
//! 提供微软账号的保存、加载、删除、刷新等功能
//!
//! 安全注意：
//! - access_token / refresh_token 加密存储在本地（机器绑定密钥）
//! - 前端 AccountInfo 仅返回脱敏字段（access_token 仅在需要启动游戏时由前端持有）
//! - 严禁返回 refresh_token 到前端

use crate::managers::account_store::{
    EncryptedAccount, load_accounts, save_accounts,
    add_or_update_account, remove_account, update_account_fields_if_exists,
};
use crate::managers::auth_flow::MicrosoftAuthManager;
use crate::managers::account_session;
use crate::utils::mask_token;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::command;
use tokio::sync::Mutex;
use tracing::{info, warn};

lazy_static::lazy_static! {
    static ref ACCOUNT_AUTH_MANAGER: Arc<Mutex<MicrosoftAuthManager>> = {
        Arc::new(Mutex::new(MicrosoftAuthManager::new()))
    };
}

/// 前端可读的账号信息
///
/// 注意：access_token 字段对启动游戏必需，前端持有后用于传回 launch_game 命令；
/// refresh_token 永不返回前端（Bug-004 修复）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountInfo {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub xbox_user_hash: String,
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
    pub is_selected: bool,
    pub created_at: String,
    pub last_login_at: Option<String>,
    /// 登录有效期截止时间 (RFC3339), None 表示永不过期
    #[serde(default)]
    pub expires_at: Option<String>,
}

/// 保存账号的请求参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveAccountRequest {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub refresh_token: String,
    pub xbox_user_hash: String,
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
    pub is_selected: bool,
}

/// 保存微软账号到本地
#[command]
pub async fn ms_save_account(req: SaveAccountRequest) -> Result<String, String> {
    info!(
        "保存账号: {} (uuid={}, access={})",
        req.username, req.uuid, mask_token(&req.access_token)
    );

    let mut account = EncryptedAccount {
        username: req.username,
        uuid: req.uuid.clone(),
        access_token_enc: String::new(),
        refresh_token_enc: String::new(),
        xbox_user_hash: req.xbox_user_hash,
        skin_url: req.skin_url,
        cape_url: req.cape_url,
        is_selected: req.is_selected,
        created_at: chrono::Utc::now().to_rfc3339(),
        last_login_at: Some(chrono::Utc::now().to_rfc3339()),
    };

    account.set_access_token(&req.access_token)?;
    account.set_refresh_token(&req.refresh_token)?;

    add_or_update_account(account)?;
    Ok(req.uuid)
}

/// 加载所有微软账号
///
/// Bug-037 修复：加载失败时返回错误而非空列表，前端可提示用户。
#[command]
pub async fn ms_load_accounts() -> Result<Vec<AccountInfo>, String> {
    info!("加载本地账号列表");
    let store = load_accounts()?;

    let accounts: Vec<AccountInfo> = store.accounts.iter().filter_map(|a| {
        // 解密 access_token 失败时跳过该账号
        let access_token = match a.get_access_token() {
            Ok(t) => t,
            Err(e) => {
                warn!("账号 {} access_token 解密失败，跳过: {}", a.uuid, e);
                return None;
            }
        };
        let expires_at = account_session::expires_at(
            &a.created_at,
            a.last_login_at.as_deref(),
            account_session::session_days(),
        );
        Some(AccountInfo {
            username: a.username.clone(),
            uuid: a.uuid.clone(),
            access_token,
            xbox_user_hash: a.xbox_user_hash.clone(),
            skin_url: a.skin_url.clone(),
            cape_url: a.cape_url.clone(),
            is_selected: a.is_selected,
            created_at: a.created_at.clone(),
            last_login_at: a.last_login_at.clone(),
            expires_at,
        })
    }).collect();

    info!("已加载 {} 个账号", accounts.len());
    Ok(accounts)
}

/// 删除指定微软账号（按 uuid）
#[command]
pub async fn ms_delete_account(uuid: String) -> Result<String, String> {
    info!("删除账号: {}", uuid);
    remove_account(&uuid)?;
    Ok(uuid)
}

/// 使用 refresh_token 静默登录刷新账号
/// 如果刷新成功，会自动更新本地文件中的 access_token 和 refresh_token
#[command]
pub async fn ms_refresh_account(uuid: String) -> Result<AccountInfo, String> {
    info!("刷新账号: {}", uuid);

    // 1. 从本地加载账号（错误传播，避免覆盖）
    let store = load_accounts()?;
    let account = store.accounts.iter()
        .find(|a| a.uuid == uuid)
        .ok_or_else(|| "未找到指定账号".to_string())?;

    // 登录有效期校验: 到期后不再静默刷新, 必须让用户重新登录
    let session_days = account_session::session_days();
    if account_session::is_expired(&account.created_at, account.last_login_at.as_deref(), session_days) {
        warn!("[Account] 账号 {} 登录有效期已过 ({} 天), 拒绝刷新", uuid, session_days);
        return Err(format!(
            "登录已过期（有效期 {} 天），请重新登录微软账号",
            session_days
        ));
    }

    // 2. 解密 refresh_token
    let refresh_token = account.get_refresh_token()?;

    // 3. 调用微软刷新令牌接口，同时走 Xbox/Minecraft 认证链
    let auth_manager = ACCOUNT_AUTH_MANAGER.lock().await;
    let new_ms_token = auth_manager.refresh_access_token(&refresh_token).await
        .map_err(|e| {
            warn!("刷新令牌失败: {}", e);
            format!("账号已过期，请重新登录: {}", e)
        })?;

    // 4. 继续 Xbox/Minecraft 流程获取新的 access_token 和用户资料
    let new_account = auth_manager.continue_auth_flow(&new_ms_token).await
        .map_err(|e| {
            warn!("继续认证流程失败: {}", e);
            format!("账号已过期，请重新登录: {}", e)
        })?;
    drop(auth_manager);

    // 5. 更新本地存储
    // Bug AC-05 修复: 使用 update_account_fields_if_exists 在锁内做存在性检查，
    // 避免 TOCTOU（刷新期间账号被删除后又被恢复）。
    let uuid_for_update = uuid.clone();
    update_account_fields_if_exists(&uuid_for_update, |existing| {
        existing.set_access_token(&new_account.access_token)?;
        existing.set_refresh_token(&new_account.refresh_token)?;
        existing.last_login_at = Some(chrono::Utc::now().to_rfc3339());
        existing.skin_url = new_account.skin_url.clone();
        existing.cape_url = new_account.cape_url.clone();
        existing.username = new_account.username.clone();
        Ok(())
    })
    .map_err(|e| {
        warn!("刷新后写回失败（账号可能已被删除）: {}", e);
        format!("账号已被删除，刷新结果未保存: {}", e)
    })?;

    info!(
        "账号刷新成功: {} (access={})",
        new_account.username,
        mask_token(&new_account.access_token)
    );

    let refreshed_at = chrono::Utc::now().to_rfc3339();
    Ok(AccountInfo {
        username: new_account.username,
        uuid: new_account.uuid,
        access_token: new_account.access_token,
        xbox_user_hash: new_account.xbox_user_hash,
        skin_url: new_account.skin_url,
        cape_url: new_account.cape_url,
        is_selected: account.is_selected,
        created_at: account.created_at.clone(),
        expires_at: account_session::expires_at(
            &account.created_at,
            Some(&refreshed_at),
            account_session::session_days(),
        ),
        last_login_at: Some(refreshed_at),
    })
}

/// 设置选中的账号（用于启动游戏）
#[command]
pub async fn ms_select_account(uuid: String) -> Result<String, String> {
    info!("选中账号: {}", uuid);
    let mut store = load_accounts()?;
    for acc in store.accounts.iter_mut() {
        acc.is_selected = acc.uuid == uuid;
    }
    save_accounts(&store)?;
    Ok(uuid)
}

/// 获取当前选中的账号
#[command]
pub async fn ms_get_selected_account() -> Result<Option<AccountInfo>, String> {
    info!("获取当前选中的账号");
    let store = load_accounts()?;

    let selected = store.accounts.iter()
        .find(|a| a.is_selected)
        .and_then(|a| {
            let access_token = a.get_access_token().ok()?;
            Some(AccountInfo {
                username: a.username.clone(),
                uuid: a.uuid.clone(),
                access_token,
                xbox_user_hash: a.xbox_user_hash.clone(),
                skin_url: a.skin_url.clone(),
                cape_url: a.cape_url.clone(),
                is_selected: a.is_selected,
                created_at: a.created_at.clone(),
                last_login_at: a.last_login_at.clone(),
                expires_at: account_session::expires_at(
                    &a.created_at,
                    a.last_login_at.as_deref(),
                    account_session::session_days(),
                ),
            })
        });

    Ok(selected)
}

/// Bug-063 修复: 生成 Minecraft 离线账号 UUID.
///
/// Minecraft 离线账号 UUID 采用 UUID v3 (MD5 名称哈希) 算法:
/// 1. 计算 MD5("OfflinePlayer:" + username) 得到 16 字节摘要
/// 2. 设置 version 字段为 3 (byte[6] 的高 4 位设为 0011)
/// 3. 设置 variant 字段为 IETF (byte[8] 的高 2 位设为 10)
/// 4. 格式化为标准 UUID 字符串 (8-4-4-4-12)
///
/// 参考: <https://minecraft.wiki/w/UUID#Offline_player_UUID>
#[command]
pub fn generate_offline_uuid(username: String) -> String {
    use md5::{Md5, Digest};

    let input = format!("OfflinePlayer:{}", username);
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    let mut hash: [u8; 16] = hasher.finalize().into();

    // 设置 version 字段为 3 (UUID v3 = MD5 名称哈希)
    hash[6] = (hash[6] & 0x0F) | 0x30;
    // 设置 variant 字段为 IETF (RFC 4122)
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
