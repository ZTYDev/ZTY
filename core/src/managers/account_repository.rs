//! Bug AC-01 修复: 统一账号存储仓库。
//!
//! 原先存在两套独立的账号存储系统：
//! - `auth::token_store` 写入 `ms_accounts.json` / `ms_accounts.lock`
//! - `managers::account_store` 写入 `accounts.json` / `accounts.lock`
//!
//! 两者磁盘格式完全相同（`EncryptedAccount` 结构一致），但使用不同文件名，
//! 导致同一用户的账号可能分散在两个文件中，出现"数据分裂"。
//!
//! 本模块作为唯一的账号存储后端：
//! - 统一使用 `accounts.json` / `accounts.lock`
//! - 首次加载时自动迁移 `ms_accounts.json`（合并去重后重命名为 `.bak`）
//! - `save_account` 采用字段级合并（Bug A-06），保留 `is_selected` / `created_at`
//! - 提供 `with_account_mut` 用于原子化更新（Bug AC-02）

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use tracing::{info, warn, error};

use crate::utils::{
    get_app_base_dir,
    encrypt_with_master_key,
    decrypt_with_master_key,
    atomic_write,
    FileLockGuard,
    mask_token,
};

/// 统一锁文件名
const STORE_LOCK_FILE: &str = "accounts.lock";
/// 旧版存储文件名（迁移源）
const LEGACY_STORE_FILE: &str = "ms_accounts.json";

/// 统一的账号存储类型（明文字段，加密发生在写入时）。
///
/// Bug AC-01 修复: 此类型从 `token_store` 迁移至 `AccountRepository` 统一管理。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredAccount {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub refresh_token: String,
    pub xbox_user_hash: String,
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
    pub is_selected: bool,
    pub created_at: String,
    pub last_login_at: Option<String>,
}

/// 加密存储容器
#[derive(Debug, Clone, Serialize, Deserialize)]
struct AccountStoreRaw {
    accounts: Vec<EncryptedAccount>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EncryptedAccount {
    pub username: String,
    pub uuid: String,
    pub access_token_enc: String,
    pub refresh_token_enc: String,
    pub xbox_user_hash: String,
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
    pub is_selected: bool,
    pub created_at: String,
    pub last_login_at: Option<String>,
}

/// 兼容旧版字段名（旧版 access_token 明文）
#[derive(Debug, Clone, Serialize, Deserialize)]
struct EncryptedAccountLegacy {
    pub username: String,
    pub uuid: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub access_token_enc: String,
    pub refresh_token_enc: String,
    pub xbox_user_hash: String,
    #[serde(default)]
    pub skin_url: Option<String>,
    #[serde(default)]
    pub cape_url: Option<String>,
    #[serde(default)]
    pub is_selected: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub last_login_at: Option<String>,
}

fn get_store_path() -> PathBuf {
    let dir = get_app_base_dir();
    fs::create_dir_all(&dir).ok();
    dir.join("accounts.json")
}

fn get_lock_path() -> PathBuf {
    get_app_base_dir().join(STORE_LOCK_FILE)
}

fn get_legacy_store_path() -> PathBuf {
    get_app_base_dir().join(LEGACY_STORE_FILE)
}

/// 加密单个字段
fn encrypt_field(plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    encrypt_with_master_key(plaintext).map_err(|e| {
        error!("[AccountRepo] 字段加密失败: {}", e);
        format!("加密失败: {}", e)
    })
}

/// 解密单个字段
fn decrypt_field(ciphertext_b64: &str) -> Result<String, String> {
    if ciphertext_b64.is_empty() {
        return Ok(String::new());
    }
    decrypt_with_master_key(ciphertext_b64).map_err(|e| {
        error!("[AccountRepo] 字段解密失败: {}", e);
        format!("解密失败: {}", e)
    })
}

/// Bug AC-01 修复: 迁移旧版 `ms_accounts.json`。
///
/// 若旧文件存在，读取其账号并与当前 `accounts.json` 合并（按 uuid 去重，
/// 保留 `last_login_at` 更新的版本），写入 `accounts.json`，然后将旧文件
/// 重命名为 `ms_accounts.json.bak`。迁移失败仅记录警告，不阻断加载。
fn migrate_legacy_store() {
    let legacy_path = get_legacy_store_path();
    if !legacy_path.exists() {
        return;
    }
    info!("[AccountRepo] 检测到旧版存储文件 {}，开始迁移", legacy_path.display());

    let legacy_accounts = match load_from_file::<EncryptedAccount>(&legacy_path) {
        Ok(accs) => accs,
        Err(e) => {
            warn!("[AccountRepo] 读取旧版文件失败，跳过迁移: {}", e);
            return;
        }
    };

    // 解密旧版账号
    let legacy_decrypted: Vec<StoredAccount> = legacy_accounts
        .into_iter()
        .filter_map(|enc| decrypt_account(&enc))
        .collect();

    // 读取现有 accounts.json（若存在）
    let current_path = get_store_path();
    let current_accounts: Vec<StoredAccount> = if current_path.exists() {
        match load_from_file::<EncryptedAccount>(&current_path) {
            Ok(accs) => accs.into_iter().filter_map(|enc| decrypt_account(&enc)).collect(),
            Err(_) => Vec::new(),
        }
    } else {
        Vec::new()
    };

    // 合并去重：按 uuid 合并，保留 last_login_at 更新的版本
    let mut merged: Vec<StoredAccount> = current_accounts;
    for legacy in legacy_decrypted {
        if let Some(existing) = merged.iter_mut().find(|a| a.uuid == legacy.uuid) {
            // 比较 last_login_at，保留更新的
            let legacy_newer = legacy
                .last_login_at
                .as_deref()
                .and_then(|l| existing.last_login_at.as_deref().map(|e| l > e))
                .unwrap_or(false);
            if legacy_newer {
                *existing = legacy;
            }
        } else {
            merged.push(legacy);
        }
    }

    // 写入 accounts.json
    if let Err(e) = save_all_inner(&merged) {
        error!("[AccountRepo] 迁移写入失败: {}", e);
        return;
    }

    // 重命名旧文件为 .bak
    let bak_path = legacy_path.with_extension("json.bak");
    if let Err(e) = fs::rename(&legacy_path, &bak_path) {
        warn!("[AccountRepo] 重命名旧文件失败: {}", e);
    } else {
        info!("[AccountRepo] 旧版文件已备份为 {}", bak_path.display());
    }
    info!("[AccountRepo] 迁移完成，合并后共 {} 个账号", merged.len());
}

/// 从指定文件加载加密账号列表（支持新版与旧版明文 access_token 兼容）
fn load_from_file<E>(path: &PathBuf) -> Result<Vec<E>, String>
where
    E: for<'de> Deserialize<'de>,
{
    let content = fs::read_to_string(path)
        .map_err(|e| format!("读取文件失败 {}: {}", path.display(), e))?;
    #[derive(Deserialize)]
    struct Store<E> {
        #[serde(default)]
        accounts: Vec<E>,
    }
    let store: Store<E> = serde_json::from_str(&content)
        .map_err(|e| format!("解析文件失败 {}: {}", path.display(), e))?;
    Ok(store.accounts)
}

/// 解密单个 EncryptedAccount 为 StoredAccount
fn decrypt_account(enc: &EncryptedAccount) -> Option<StoredAccount> {
    // Bug AC-03 修复: access_token 解密失败也丢弃账号（与 refresh_token 行为一致），
    // 并记录警告日志，避免后续保存用空值覆盖原密文。
    let access_token = decrypt_field(&enc.access_token_enc).map_err(|e| {
        warn!(
            "[AccountRepo] 账号 {} access_token 解密失败，丢弃: {}",
            enc.uuid, e
        );
        e
    }).ok()?;
    let refresh_token = decrypt_field(&enc.refresh_token_enc).map_err(|e| {
        warn!(
            "[AccountRepo] 账号 {} refresh_token 解密失败（可能已损坏）: {}",
            enc.uuid, e
        );
        e
    }).ok()?;
    Some(StoredAccount {
        username: enc.username.clone(),
        uuid: enc.uuid.clone(),
        access_token,
        refresh_token,
        xbox_user_hash: enc.xbox_user_hash.clone(),
        skin_url: enc.skin_url.clone(),
        cape_url: enc.cape_url.clone(),
        is_selected: enc.is_selected,
        created_at: enc.created_at.clone(),
        last_login_at: enc.last_login_at.clone(),
    })
}

/// 加密单个 StoredAccount 为 EncryptedAccount
fn encrypt_account(account: &StoredAccount) -> Result<EncryptedAccount, String> {
    Ok(EncryptedAccount {
        username: account.username.clone(),
        uuid: account.uuid.clone(),
        access_token_enc: encrypt_field(&account.access_token)?,
        refresh_token_enc: encrypt_field(&account.refresh_token)?,
        xbox_user_hash: account.xbox_user_hash.clone(),
        skin_url: account.skin_url.clone(),
        cape_url: account.cape_url.clone(),
        is_selected: account.is_selected,
        created_at: account.created_at.clone(),
        last_login_at: account.last_login_at.clone(),
    })
}

/// 内部保存：加密后原子写入（调用方需已持有文件锁或接受非锁定写入）
fn save_all_inner(accounts: &[StoredAccount]) -> Result<(), String> {
    // Bug AC-03 修复: 跳过 access_token 与 refresh_token 同时为空的损坏账号，
    // 避免空值加密后覆盖原密文导致凭据永久丢失。
    let encrypted: Vec<EncryptedAccount> = accounts
        .iter()
        .filter(|a| {
            if a.access_token.is_empty() && a.refresh_token.is_empty() {
                warn!(
                    "[AccountRepo] 跳过 token 全空的损坏账号，避免覆盖原密文: {}",
                    a.uuid
                );
                return false;
            }
            true
        })
        .map(encrypt_account)
        .collect::<Result<Vec<_>, String>>()?;

    let raw = AccountStoreRaw { accounts: encrypted };
    let content = serde_json::to_string_pretty(&raw)
        .map_err(|e| format!("序列化账号失败: {}", e))?;

    let path = get_store_path();
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取账号文件锁失败: {}", e))?;

    atomic_write(&path, content.as_bytes())
        .map_err(|e| format!("写入账号文件失败: {}", e))?;

    for a in accounts {
        info!(
            "[AccountRepo] 已保存账号 {} (access={}, refresh={})",
            a.uuid,
            mask_token(&a.access_token),
            mask_token(&a.refresh_token)
        );
    }
    info!("[AccountRepo] 已保存 {} 个账号到 {}", accounts.len(), path.display());
    Ok(())
}

/// 加载本地所有已保存的账号
pub fn load_all() -> Vec<StoredAccount> {
    // Bug AC-01 修复: 首次加载时迁移旧版 ms_accounts.json
    migrate_legacy_store();

    let path = get_store_path();
    info!("[AccountRepo] 从 {} 加载账号列表", path.display());
    if !path.exists() {
        return Vec::new();
    }

    // 尝试新版格式
    let accounts = match load_from_file::<EncryptedAccount>(&path) {
        Ok(encs) => encs
            .into_iter()
            .filter_map(|enc| decrypt_account(&enc))
            .collect(),
        Err(e) => {
            // 尝试旧版格式（access_token 明文）
            warn!("[AccountRepo] 新版解析失败，尝试旧版兼容: {}", e);
            match load_from_file::<EncryptedAccountLegacy>(&path) {
                Ok(legacy_accs) => legacy_accs
                    .into_iter()
                    .filter_map(|enc| {
                        let refresh_token = decrypt_field(&enc.refresh_token_enc).ok()?;
                        Some(StoredAccount {
                            username: enc.username,
                            uuid: enc.uuid,
                            access_token: enc.access_token, // 旧版明文
                            refresh_token,
                            xbox_user_hash: enc.xbox_user_hash,
                            skin_url: enc.skin_url,
                            cape_url: enc.cape_url,
                            is_selected: enc.is_selected,
                            created_at: enc.created_at,
                            last_login_at: enc.last_login_at,
                        })
                    })
                    .collect(),
                Err(e2) => {
                    error!("[AccountRepo] 账号JSON解析彻底失败: {}", e2);
                    Vec::new()
                }
            }
        }
    };
    info!("[AccountRepo] 成功加载 {} 个账号", accounts.len());
    accounts
}

/// 保存或更新一个账号（按 uuid 匹配）。
///
/// Bug A-06 修复: 已存在的账号采用字段级合并，而非整体替换。
/// - 新值覆盖: access_token, refresh_token, xbox_user_hash, skin_url, cape_url, last_login_at
/// - 旧值保留: is_selected, created_at
pub fn save_account(account: StoredAccount) -> Result<(), String> {
    let mut accounts = load_all();
    let uuid = account.uuid.clone();
    if let Some(existing) = accounts.iter_mut().find(|a| a.uuid == uuid) {
        info!("[AccountRepo] 字段级合并更新已存在账号: {}", uuid);
        existing.access_token = account.access_token;
        existing.refresh_token = account.refresh_token;
        existing.xbox_user_hash = account.xbox_user_hash;
        existing.skin_url = account.skin_url;
        existing.cape_url = account.cape_url;
        existing.last_login_at = account.last_login_at.or_else(|| existing.last_login_at.clone());
        // is_selected 与 created_at 不覆盖
    } else {
        info!("[AccountRepo] 添加新账号: {}", uuid);
        accounts.push(account);
    }
    save_all_inner(&accounts)
}

/// 删除指定 uuid 的账号
pub fn delete_account(uuid: &str) -> Result<(), String> {
    let mut accounts = load_all();
    let before = accounts.len();
    accounts.retain(|a| a.uuid != uuid);
    if before == accounts.len() {
        warn!("[AccountRepo] 未找到要删除的账号: {}", uuid);
    } else {
        info!("[AccountRepo] 已删除账号: {}", uuid);
    }
    save_all_inner(&accounts)
}

/// 设置某个账号为选中状态（取消其他账号的选中）
pub fn select_account(uuid: &str) -> Result<(), String> {
    if uuid.trim().is_empty() {
        return Err("select_account 拒绝空 uuid".to_string());
    }
    let mut accounts = load_all();
    for a in accounts.iter_mut() {
        a.is_selected = a.uuid == uuid;
    }
    save_all_inner(&accounts)
}

/// 获取当前选中的账号
pub fn get_selected() -> Option<StoredAccount> {
    let accounts = load_all();
    accounts.into_iter().find(|a| a.is_selected)
}

/// 更新账号的 access_token / refresh_token
pub fn update_account_token(
    uuid: &str,
    new_access_token: &str,
    new_refresh_token: &str,
) -> Result<(), String> {
    let mut accounts = load_all();
    if let Some(a) = accounts.iter_mut().find(|a| a.uuid == uuid) {
        info!(
            "[AccountRepo] 更新账号 {} 令牌 (access={}, refresh={})",
            uuid,
            mask_token(new_access_token),
            mask_token(new_refresh_token)
        );
        a.access_token = new_access_token.to_string();
        a.refresh_token = new_refresh_token.to_string();
        a.last_login_at = Some(chrono::Utc::now().to_rfc3339());
        save_all_inner(&accounts)
    } else {
        Err(format!("未找到账号: {}", uuid))
    }
}

/// Bug AC-02 修复: 在单个文件锁内原子化更新指定账号。
///
/// 获取文件锁 → 加载全部账号 → 找到指定 uuid → 应用闭包 → 保存 → 释放锁。
/// 闭包返回值作为函数返回值，用于在锁内完成读取或计算。
///
/// 用于 `ms_refresh_account` 等需要 load-modify-save 原子性的场景，
/// 消除 TOCTOU 竞态（读取后、保存前被其他写入者覆盖）。
pub fn with_account_mut<F, R>(uuid: &str, f: F) -> Result<R, String>
where
    F: FnOnce(&mut StoredAccount) -> R,
{
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取账号文件锁失败: {}", e))?;

    // 锁内加载（不通过 save_all_inner 再次获取锁，直接 atomic_write）
    let path = get_store_path();
    let mut accounts: Vec<StoredAccount> = if path.exists() {
        match load_from_file::<EncryptedAccount>(&path) {
            Ok(encs) => encs.into_iter().filter_map(|enc| decrypt_account(&enc)).collect(),
            Err(_) => {
                // 尝试旧版
                load_from_file::<EncryptedAccountLegacy>(&path)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|enc| {
                        let refresh_token = decrypt_field(&enc.refresh_token_enc).ok()?;
                        Some(StoredAccount {
                            username: enc.username,
                            uuid: enc.uuid,
                            access_token: enc.access_token,
                            refresh_token,
                            xbox_user_hash: enc.xbox_user_hash,
                            skin_url: enc.skin_url,
                            cape_url: enc.cape_url,
                            is_selected: enc.is_selected,
                            created_at: enc.created_at,
                            last_login_at: enc.last_login_at,
                        })
                    })
                    .collect()
            }
        }
    } else {
        Vec::new()
    };

    let account = accounts
        .iter_mut()
        .find(|a| a.uuid == uuid)
        .ok_or_else(|| format!("未找到账号: {}", uuid))?;

    let result = f(account);

    // 锁内直接写入（不调用 save_all_inner，避免重入文件锁）
    let encrypted: Vec<EncryptedAccount> = accounts
        .iter()
        .map(encrypt_account)
        .collect::<Result<Vec<_>, String>>()?;
    let raw = AccountStoreRaw { accounts: encrypted };
    let content = serde_json::to_string_pretty(&raw)
        .map_err(|e| format!("序列化账号失败: {}", e))?;
    atomic_write(&path, content.as_bytes())
        .map_err(|e| format!("写入账号文件失败: {}", e))?;

    Ok(result)
}
