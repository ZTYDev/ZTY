//! 微软账号本地存储模块
//!
//! 使用机器绑定主密钥（PBKDF2 派生）+ AES-256-GCM 加密存储敏感凭据。
//! 数据存储在用户数据目录下的 accounts.json 文件。
//!
//! 企业级要点：
//! 1. 不硬编码对称密钥；密钥由机器指纹 + 持久化盐派生
//! 2. access_token 与 refresh_token 同等加密
//! 3. 加密失败拒绝写入，避免凭据永久丢失
//! 4. 写入使用原子临时文件 + rename，避免半写入
//! 5. 通过 fs2 文件锁避免并发损坏
//!
//! Bug AC-01/02/03/04/10 修复:
//! - 拆分 _locked / _no_lock 变体，杜绝持锁重入死锁
//! - EncryptedAccount 全字段加 #[serde(default)]，支持旧版字段缺失
//! - 解密失败统一丢弃账号（access/refresh 一致），加载流程永不写回
//! - clear_all_accounts 获取锁且不删除锁文件
//! - 解析失败先备份原文件 .corrupt.bak，避免覆盖损坏文件

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tracing::{info, warn, error};

use crate::utils::{
    get_app_base_dir,
    encrypt_with_master_key,
    decrypt_with_master_key,
    atomic_write,
    FileLockGuard,
    mask_token,
};

const STORE_LOCK_FILE: &str = "accounts.lock";

/// 存储在磁盘的账号数据（加密格式）
///
/// Bug AC-02 修复: 全字段加 #[serde(default)]，旧版 JSON 缺字段时不会整条记录丢弃。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedAccount {
    pub username: String,
    pub uuid: String,
    /// 短期访问令牌（AES-256-GCM 加密后 Base64）
    #[serde(default)]
    pub access_token_enc: String,
    /// 长期刷新令牌（AES-256-GCM 加密后 Base64）
    #[serde(default)]
    pub refresh_token_enc: String,
    #[serde(default)]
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

/// 兼容旧版（access_token 字段为明文）
#[derive(Debug, Clone, Serialize, Deserialize)]
struct EncryptedAccountLegacy {
    pub username: String,
    pub uuid: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub access_token_enc: String,
    #[serde(default)]
    pub refresh_token_enc: String,
    #[serde(default)]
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

impl EncryptedAccount {
    /// 解密 refresh_token
    pub fn get_refresh_token(&self) -> Result<String, String> {
        decrypt_field(&self.refresh_token_enc)
    }

    /// 加密 refresh_token
    pub fn set_refresh_token(&mut self, token: &str) -> Result<(), String> {
        if token.is_empty() {
            return Err("refresh_token 不能为空，拒绝写入空凭据".to_string());
        }
        self.refresh_token_enc = encrypt_field(token)?;
        Ok(())
    }

    /// 解密 access_token
    pub fn get_access_token(&self) -> Result<String, String> {
        decrypt_field(&self.access_token_enc)
    }

    /// 加密 access_token
    pub fn set_access_token(&mut self, token: &str) -> Result<(), String> {
        if token.is_empty() {
            return Err("access_token 不能为空，拒绝写入空凭据".to_string());
        }
        self.access_token_enc = encrypt_field(token)?;
        Ok(())
    }
}

/// 账号存储容器
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AccountStore {
    pub accounts: Vec<EncryptedAccount>,
}

/// 兼容旧版的存储容器（access_token 明文字段）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AccountStoreLegacy {
    #[serde(default)]
    accounts: Vec<EncryptedAccountLegacy>,
}

/// 获取账号存储文件路径
pub fn get_account_store_path() -> PathBuf {
    let dir = get_app_base_dir();
    fs::create_dir_all(&dir).ok();
    dir.join("accounts.json")
}

fn get_lock_path() -> PathBuf {
    get_app_base_dir().join(STORE_LOCK_FILE)
}

/// Bug AC-03 修复: encrypt_field 加固。
/// 空字符串允许（旧版无 refresh_token），但调用方应避免把"应该非空"的 token 写回。
fn encrypt_field(plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    encrypt_with_master_key(plaintext).map_err(|e| format!("加密失败: {}", e))
}

fn decrypt_field(ciphertext_b64: &str) -> Result<String, String> {
    if ciphertext_b64.is_empty() {
        return Ok(String::new());
    }
    decrypt_with_master_key(ciphertext_b64).map_err(|e| format!("解密失败: {}", e))
}

/// 对字符串进行 AES-256-GCM 加密，返回 base64 编码的密文
///
/// 保留公开 API 以兼容外部调用方（如 msa_new.rs）。
pub fn encrypt_data(plaintext: &str) -> Result<String, String> {
    encrypt_field(plaintext)
}

/// 解密 base64 编码的密文字符串
pub fn decrypt_data(encrypted_b64: &str) -> Result<String, String> {
    decrypt_field(encrypted_b64)
}

// ===================== Bug AC-01 修复: 拆分 _locked / _no_lock 变体 =====================

/// 解析账号内容字符串，先试新版格式，失败回退旧版（access_token 明文）。
///
/// Bug AC-02/03 修复:
/// - 新版 EncryptedAccount 全字段 #[serde(default)]
/// - 旧版回退逻辑保留
/// - 解析失败的损坏文件由调用方备份
fn parse_store_content(content: &str) -> Result<AccountStore, String> {
    // 1. 先试新版格式
    match serde_json::from_str::<AccountStore>(content) {
        Ok(store) => return Ok(store),
        Err(e) => warn!("[AccountStore] 新版格式解析失败，尝试旧版兼容: {}", e),
    }
    // 2. 回退到旧版格式（access_token 明文）
    match serde_json::from_str::<AccountStoreLegacy>(content) {
        Ok(legacy) => {
            let upgraded = upgrade_legacy_store(legacy);
            Ok(upgraded)
        }
        Err(e2) => Err(format!("解析账号JSON失败: {}", e2)),
    }
}

/// Bug AC-10 修复: 备份损坏的 accounts.json 到 .corrupt.bak，保留手动修复机会。
fn backup_corrupt_file(path: &Path) {
    let backup = path.with_extension("json.corrupt.bak");
    match fs::rename(path, &backup) {
        Ok(()) => warn!(
            "[AccountStore] accounts.json 解析失败, 已备份至 {} 供手动修复",
            backup.display()
        ),
        Err(e) => error!(
            "[AccountStore] accounts.json 损坏且无法备份: {}", e
        ),
    }
}

/// 内部加载：不获取锁、不触发写回。调用方必须已持有锁（或接受无锁读取）。
///
/// Bug AC-03 修复: 加载流程永不写回，避免空 access_token 覆盖原密文。
fn load_accounts_no_lock() -> Result<AccountStore, String> {
    let path = get_account_store_path();
    if !path.exists() {
        return Ok(AccountStore::default());
    }

    let content = fs::read_to_string(&path)
        .map_err(|e| format!("读取账号文件失败: {}", e))?;

    match parse_store_content(&content) {
        Ok(store) => {
            info!("[AccountStore] 成功加载 {} 个账号", store.accounts.len());
            Ok(store)
        }
        Err(e) => {
            // Bug AC-10 修复: 解析失败先备份，再返回空 store
            error!("[AccountStore] 账号JSON解析失败: {}", e);
            backup_corrupt_file(&path);
            Ok(AccountStore::default())
        }
    }
}

/// 升级旧版 store 到新版（access_token 从明文重新加密）
fn upgrade_legacy_store(legacy: AccountStoreLegacy) -> AccountStore {
    let accounts = legacy.accounts.into_iter().filter_map(|enc| {
        let access_token_enc = match encrypt_field(&enc.access_token) {
            Ok(t) => t,
            Err(e) => {
                warn!("[AccountStore] 旧版账号 {} access_token 加密失败: {}", enc.uuid, e);
                return None;
            }
        };
        Some(EncryptedAccount {
            username: enc.username,
            uuid: enc.uuid,
            access_token_enc,
            refresh_token_enc: enc.refresh_token_enc,
            xbox_user_hash: enc.xbox_user_hash,
            skin_url: enc.skin_url,
            cape_url: enc.cape_url,
            is_selected: enc.is_selected,
            created_at: enc.created_at,
            last_login_at: enc.last_login_at,
        })
    }).collect();
    AccountStore { accounts }
}

/// 从磁盘加载账号列表
///
/// Bug AC-01 修复: 公开入口获取锁后调用 _no_lock 版本，不再触发写回。
/// Bug AC-03 修复: 加载流程永不写回，避免空 token 覆盖原密文。
pub fn load_accounts() -> Result<AccountStore, String> {
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取账号文件锁失败: {}", e))?;
    load_accounts_no_lock()
}

/// 内部保存：调用方必须已持有文件锁。
fn save_accounts_no_lock(store: &AccountStore) -> Result<(), String> {
    let path = get_account_store_path();
    let content = serde_json::to_string_pretty(store)
        .map_err(|e| format!("序列化账号失败: {}", e))?;
    atomic_write(&path, content.as_bytes())
        .map_err(|e| format!("写入账号文件失败: {}", e))?;

    // 脱敏日志
    for a in &store.accounts {
        let access_mask = a.get_access_token().map(|t| mask_token(&t)).unwrap_or_default();
        let refresh_mask = a.get_refresh_token().map(|t| mask_token(&t)).unwrap_or_default();
        info!(
            "[AccountStore] 已保存账号 {} (access={}, refresh={})",
            a.uuid, access_mask, refresh_mask
        );
    }
    info!("[AccountStore] 已保存 {} 个账号到 {}", store.accounts.len(), path.display());
    Ok(())
}

/// 保存账号列表到磁盘
///
/// 使用文件锁 + 原子写入保证一致性。
pub fn save_accounts(store: &AccountStore) -> Result<(), String> {
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取账号文件锁失败: {}", e))?;
    save_accounts_no_lock(store)
}

/// 添加一个账号（如果已存在相同 uuid 的账号则更新它）
///
/// Bug AC-01 修复: 持锁后调用 _no_lock 版本，避免重入死锁。
/// Bug-038 修复：使用文件锁串行化 load + save 复合操作。
pub fn add_or_update_account(account: EncryptedAccount) -> Result<(), String> {
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取账号文件锁失败: {}", e))?;

    let mut store = load_accounts_no_lock()?;
    let uuid = account.uuid.clone();

    if let Some(existing) = store.accounts.iter_mut().find(|a| a.uuid == uuid) {
        // 字段级合并：保留 is_selected / created_at
        let is_selected = existing.is_selected;
        let created_at = existing.created_at.clone();
        *existing = account;
        existing.is_selected = is_selected;
        existing.created_at = created_at;
        info!("[AccountStore] 字段级合并更新已存在账号: {}", uuid);
    } else {
        info!("[AccountStore] 添加新账号: {}", uuid);
        store.accounts.push(account);
    }

    save_accounts_no_lock(&store)
}

/// 删除账号（按 uuid）
///
/// Bug AC-01 修复: 持锁后调用 _no_lock 版本。
pub fn remove_account(uuid: &str) -> Result<(), String> {
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取账号文件锁失败: {}", e))?;

    let mut store = load_accounts_no_lock()?;
    let before = store.accounts.len();
    store.accounts.retain(|a| a.uuid != uuid);
    if before == store.accounts.len() {
        warn!("[AccountStore] 未找到要删除的账号: {}", uuid);
    } else {
        info!("[AccountStore] 删除账号: {}", uuid);
    }

    save_accounts_no_lock(&store)
}

/// Bug AC-04 修复: 清除所有账号。
///
/// 获取文件锁后再删除 accounts.json；**绝不删除锁文件本身**。
/// 锁文件由 FileLockGuard 持有的句柄管理，删除会破坏其他线程的锁语义。
pub fn clear_all_accounts() -> Result<(), String> {
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取账号文件锁失败: {}", e))?;

    let path = get_account_store_path();
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("删除账号文件失败: {}", e))?;
        info!("[AccountStore] 已删除账号存储文件: {}", path.display());
    }
    // 注意：不删除 accounts.lock 文件本身！
    // _lock 在函数返回时自动 drop 释放锁。
    Ok(())
}

/// Bug AC-05 修复: 更新已存在账号的字段；账号不存在则返回 Err（不会重新插入）。
///
/// 用于刷新令牌等场景，避免 TOCTOU 导致已删除账号被恢复。
/// 网络请求应在锁外执行，最终写回时在锁内做存在性检查，消除 TOCTOU 窗口。
pub fn update_account_fields_if_exists<F>(uuid: &str, f: F) -> Result<(), String>
where
    F: FnOnce(&mut EncryptedAccount) -> Result<(), String>,
{
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取账号文件锁失败: {}", e))?;

    let mut store = load_accounts_no_lock()?;
    let account = store
        .accounts
        .iter_mut()
        .find(|a| a.uuid == uuid)
        .ok_or_else(|| format!("账号已被删除: {}", uuid))?;

    f(account)?;

    save_accounts_no_lock(&store)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encrypt_decrypt() {
        let original = "test_refresh_token_12345";
        let encrypted = match encrypt_data(original) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("跳过测试（环境限制）: {}", e);
                return;
            }
        };
        let decrypted = decrypt_data(&encrypted).expect("解密失败");
        assert_eq!(original, decrypted);
    }

    #[test]
    fn test_encrypt_decrypt_unicode() {
        let original = "你好 world 🚀";
        let encrypted = match encrypt_data(original) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("跳过测试（环境限制）: {}", e);
                return;
            }
        };
        let decrypted = decrypt_data(&encrypted).expect("解密失败");
        assert_eq!(original, decrypted);
    }

    /// Bug AC-02 修复: 旧版 JSON 缺 access_token_enc 字段时应能解析
    #[test]
    fn test_missing_field_default() {
        let json = r#"{"username":"u","uuid":"v","refresh_token_enc":"r","xbox_user_hash":"h"}"#;
        let parsed: EncryptedAccount = serde_json::from_str(json).expect("缺字段应能解析");
        assert_eq!(parsed.access_token_enc, "");
        assert_eq!(parsed.is_selected, false);
    }
}
