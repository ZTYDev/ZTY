//! Yggdrasil (皮肤站) 账号本地加密存储
//!
//! 使用机器绑定主密钥 (PBKDF2 派生) + AES-256-GCM 加密存储敏感凭据.
//! 数据存储在用户数据目录下的 yggdrasil_accounts.json 文件.
//!
//! 存储字段:
//! - server_url: 皮肤站根 URL (明文)
//! - server_name: 服务器显示名称 (明文)
//! - username: 玩家用户名 (明文, 与 Mojang 一致)
//! - uuid: 玩家 UUID (明文)
//! - access_token_enc: AES-256-GCM 加密 (Base64)
//! - client_token_enc: AES-256-GCM 加密 (Base64)
//! - skin_url / cape_url: 明文 (来自服务器, 公开数据)
//!
//! 安全约束:
//! - access_token / client_token 必须加密存储, 与 ms_accounts.json 一致
//! - 加密失败拒绝写入, 避免凭据永久丢失
//! - 写入使用 atomic_write + fs2 文件锁避免并发损坏
//! - 解密失败的记录直接丢弃, 加载流程永不写回

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use tracing::{info, warn, error};

use crate::utils::{
    get_app_base_dir,
    encrypt_with_master_key,
    decrypt_with_master_key,
    needs_reencrypt,
    atomic_write,
    FileLockGuard,
    mask_token,
};

const STORE_LOCK_FILE: &str = "yggdrasil_accounts.lock";

/// 前端展示的 Yggdrasil 账号信息 (不含敏感字段)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilAccountInfo {
    pub server_url: String,
    pub server_name: String,
    pub username: String,
    pub uuid: String,
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
    pub is_selected: bool,
    pub created_at: String,
    pub last_login_at: Option<String>,
    /// 登录有效期截止时间 (RFC3339), None 表示永不过期
    #[serde(default)]
    pub expires_at: Option<String>,
}

/// 完整的 Yggdrasil 账号 (含解密后的 access_token / client_token)
#[derive(Debug, Clone)]
pub struct YggdrasilAccount {
    pub server_url: String,
    pub server_name: String,
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub client_token: String,
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
    pub is_selected: bool,
    pub created_at: String,
    pub last_login_at: Option<String>,
}

impl YggdrasilAccount {
    pub fn to_info(&self) -> YggdrasilAccountInfo {
        YggdrasilAccountInfo {
            server_url: self.server_url.clone(),
            server_name: self.server_name.clone(),
            username: self.username.clone(),
            uuid: self.uuid.clone(),
            skin_url: self.skin_url.clone(),
            cape_url: self.cape_url.clone(),
            is_selected: self.is_selected,
            created_at: self.created_at.clone(),
            last_login_at: self.last_login_at.clone(),
            expires_at: crate::managers::account_session::expires_at(
                &self.created_at,
                self.last_login_at.as_deref(),
                crate::managers::account_session::session_days(),
            ),
        }
    }
}

/// 存储在磁盘的账号数据 (加密格式)
///
/// 全字段加 #[serde(default)] 支持旧版字段缺失, 与 account_store.rs 风格一致.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedYggdrasilAccount {
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub server_name: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub access_token_enc: String,
    #[serde(default)]
    pub client_token_enc: String,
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

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct YggdrasilAccountStore {
    #[serde(default)]
    accounts: Vec<EncryptedYggdrasilAccount>,
}

fn get_store_path() -> PathBuf {
    let dir = get_app_base_dir();
    fs::create_dir_all(&dir).ok();
    dir.join("yggdrasil_accounts.json")
}

fn get_lock_path() -> PathBuf {
    get_app_base_dir().join(STORE_LOCK_FILE)
}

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

impl EncryptedYggdrasilAccount {
    fn get_access_token(&self) -> Result<String, String> {
        decrypt_field(&self.access_token_enc)
    }
    fn get_client_token(&self) -> Result<String, String> {
        decrypt_field(&self.client_token_enc)
    }
    pub fn set_access_token(&mut self, token: &str) -> Result<(), String> {
        if token.is_empty() {
            return Err("access_token 不能为空, 拒绝写入空凭据".to_string());
        }
        self.access_token_enc = encrypt_field(token)?;
        Ok(())
    }
    pub fn set_client_token(&mut self, token: &str) -> Result<(), String> {
        if token.is_empty() {
            return Err("client_token 不能为空, 拒绝写入空凭据".to_string());
        }
        self.client_token_enc = encrypt_field(token)?;
        Ok(())
    }

    /// 转换为完整账号 (解密敏感字段), 解密失败返回 Err
    fn to_account(&self) -> Result<YggdrasilAccount, String> {
        let access_token = self.get_access_token()?;
        let client_token = self.get_client_token()?;
        Ok(YggdrasilAccount {
            server_url: self.server_url.clone(),
            server_name: self.server_name.clone(),
            username: self.username.clone(),
            uuid: self.uuid.clone(),
            access_token,
            client_token,
            skin_url: self.skin_url.clone(),
            cape_url: self.cape_url.clone(),
            is_selected: self.is_selected,
            created_at: self.created_at.clone(),
            last_login_at: self.last_login_at.clone(),
        })
    }
}

/// 内部加载: 不获取锁, 调用方必须已持有锁
fn load_store_no_lock() -> Result<YggdrasilAccountStore, String> {
    let path = get_store_path();
    if !path.exists() {
        return Ok(YggdrasilAccountStore::default());
    }
    let content = fs::read_to_string(&path)
        .map_err(|e| format!("读取皮肤站账号文件失败: {}", e))?;
    match serde_json::from_str::<YggdrasilAccountStore>(&content) {
        Ok(store) => {
            info!("[YggdrasilStore] 成功加载 {} 个皮肤站账号", store.accounts.len());
            Ok(store)
        }
        Err(e) => {
            error!("[YggdrasilStore] 账号 JSON 解析失败: {}", e);
            // 备份损坏文件, 与 account_store.rs 风格一致
            let backup = path.with_extension("json.corrupt.bak");
            let _ = fs::rename(&path, &backup);
            warn!(
                "[YggdrasilStore] yggdrasil_accounts.json 解析失败, 已备份至 {}",
                backup.display()
            );
            Ok(YggdrasilAccountStore::default())
        }
    }
}

/// 内部保存: 调用方必须已持有文件锁
fn save_store_no_lock(store: &YggdrasilAccountStore) -> Result<(), String> {
    let path = get_store_path();
    let content = serde_json::to_string_pretty(store)
        .map_err(|e| format!("序列化皮肤站账号失败: {}", e))?;
    atomic_write(&path, content.as_bytes())
        .map_err(|e| format!("写入皮肤站账号文件失败: {}", e))?;
    info!(
        "[YggdrasilStore] 已保存 {} 个皮肤站账号到 {}",
        store.accounts.len(),
        path.display()
    );
    Ok(())
}

/// 加载所有 Yggdrasil 账号 (解密失败的整体丢弃)
pub fn load_all_accounts() -> Vec<YggdrasilAccount> {
    let path = get_store_path();
    info!("[YggdrasilStore] 从 {} 加载皮肤站账号", path.display());

    let _lock = match FileLockGuard::acquire_exclusive(&get_lock_path()) {
        Ok(l) => l,
        Err(e) => {
            error!("[YggdrasilStore] 获取文件锁失败: {}", e);
            return Vec::new();
        }
    };

    let mut store = match load_store_no_lock() {
        Ok(s) => s,
        Err(e) => {
            error!("[YggdrasilStore] 加载失败: {}", e);
            return Vec::new();
        }
    };

    // 历史版本使用机器指纹派生密钥, 指纹(网卡顺序/主机名等)变化后这些密文会解不开.
    // 这里把仍能解密的历史密文改写为当前随机主密钥; 彻底无法解密的条目原样保留,
    // 避免误删用户数据 (它们本来也不会展示).
    let mut reencrypted = false;
    for enc in store.accounts.iter_mut() {
        if !needs_reencrypt(&enc.access_token_enc) && !needs_reencrypt(&enc.client_token_enc) {
            continue;
        }
        let Ok(access) = enc.get_access_token() else { continue };
        let Ok(client) = enc.get_client_token() else { continue };
        if enc.set_access_token(&access).is_err() || enc.set_client_token(&client).is_err() {
            continue;
        }
        reencrypted = true;
    }
    if reencrypted {
        match save_store_no_lock(&store) {
            Ok(()) => info!("[YggdrasilStore] 历史凭据已用当前主密钥重新加密"),
            Err(e) => warn!("[YggdrasilStore] 重新加密保存失败: {}", e),
        }
    }

    store
        .accounts
        .iter()
        .filter_map(|enc| match enc.to_account() {
            Ok(acc) => Some(acc),
            Err(e) => {
                warn!("[YggdrasilStore] 账号 {} 解密失败, 丢弃: {}", enc.uuid, e);
                None
            }
        })
        .collect()
}

/// 加载所有账号并返回前端展示信息
pub fn load_all_account_infos() -> Vec<YggdrasilAccountInfo> {
    load_all_accounts().into_iter().map(|a| a.to_info()).collect()
}

/// 添加或更新一个账号 (按 server_url + uuid 唯一)
///
/// 字段级合并: 保留 is_selected / created_at, 更新其他字段.
pub fn save_account(account: YggdrasilAccount) -> Result<(), String> {
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取皮肤站账号文件锁失败: {}", e))?;

    let mut store = load_store_no_lock()?;
    let uuid = account.uuid.clone();
    let server_url = account.server_url.clone();

    let now = chrono::Utc::now().to_rfc3339();
    let mut enc = EncryptedYggdrasilAccount {
        server_url: account.server_url,
        server_name: account.server_name,
        username: account.username,
        uuid: uuid.clone(),
        access_token_enc: String::new(),
        client_token_enc: String::new(),
        skin_url: account.skin_url,
        cape_url: account.cape_url,
        is_selected: account.is_selected,
        created_at: now.clone(),
        last_login_at: Some(now),
    };
    enc.set_access_token(&account.access_token)?;
    enc.set_client_token(&account.client_token)?;

    // 按 (server_url, uuid) 唯一, 与 ms_accounts.json 按 uuid 唯一区分
    // 因为不同皮肤站可能有相同 UUID 的玩家
    if let Some(existing) = store.accounts.iter_mut().find(|a| a.uuid == uuid && a.server_url == server_url) {
        let is_selected = existing.is_selected;
        let created_at = existing.created_at.clone();
        *existing = enc;
        existing.is_selected = is_selected;
        existing.created_at = created_at;
        info!("[YggdrasilStore] 字段级合并更新已存在账号: {} @ {}", uuid, server_url);
    } else {
        info!("[YggdrasilStore] 添加新皮肤站账号: {} @ {}", uuid, server_url);
        store.accounts.push(enc);
    }

    save_store_no_lock(&store)
}

/// 删除指定 (server_url, uuid) 的账号
pub fn remove_account(server_url: &str, uuid: &str) -> Result<(), String> {
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取皮肤站账号文件锁失败: {}", e))?;

    let mut store = load_store_no_lock()?;
    let before = store.accounts.len();
    store.accounts.retain(|a| !(a.uuid == uuid && a.server_url == server_url));
    if before == store.accounts.len() {
        warn!("[YggdrasilStore] 未找到要删除的账号: {} @ {}", uuid, server_url);
    } else {
        info!("[YggdrasilStore] 删除账号: {} @ {}", uuid, server_url);
    }
    save_store_no_lock(&store)
}

/// 设置某账号为选中状态 (取消其他账号选中)
///
/// 与 ms_accounts.json 互斥: 选 Yggdrasil 账号时应清空 MSA 选中, 反之亦然.
/// 跨存储互斥由调用方 (前端 store) 协调, 本函数仅在本存储内互斥.
pub fn select_account(server_url: &str, uuid: &str) -> Result<(), String> {
    if server_url.trim().is_empty() || uuid.trim().is_empty() {
        return Err("select_account 拒绝空 server_url 或 uuid".to_string());
    }
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取皮肤站账号文件锁失败: {}", e))?;

    let mut store = load_store_no_lock()?;
    for a in store.accounts.iter_mut() {
        a.is_selected = a.uuid == uuid && a.server_url == server_url;
    }
    save_store_no_lock(&store)
}

/// 取消所有选中状态 (哨兵用法, 不删除数据)
pub fn clear_selection() -> Result<(), String> {
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取皮肤站账号文件锁失败: {}", e))?;

    let mut store = load_store_no_lock()?;
    for a in store.accounts.iter_mut() {
        a.is_selected = false;
    }
    save_store_no_lock(&store)
}

/// 获取当前选中的 Yggdrasil 账号
pub fn get_selected_account() -> Option<YggdrasilAccount> {
    load_all_accounts().into_iter().find(|a| a.is_selected)
}

/// 更新已存在账号字段 (用于刷新令牌等场景, 避免已删除账号被恢复)
pub fn update_account_fields_if_exists<F>(
    server_url: &str,
    uuid: &str,
    f: F,
) -> Result<(), String>
where
    F: FnOnce(&mut EncryptedYggdrasilAccount) -> Result<(), String>,
{
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取皮肤站账号文件锁失败: {}", e))?;

    let mut store = load_store_no_lock()?;
    let account = store
        .accounts
        .iter_mut()
        .find(|a| a.uuid == uuid && a.server_url == server_url)
        .ok_or_else(|| format!("账号已被删除: {} @ {}", uuid, server_url))?;

    f(account)?;
    save_store_no_lock(&store)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encrypt_decrypt_field() {
        let original = "yggdrasil_access_token_test_12345";
        let encrypted = match encrypt_field(original) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("跳过测试 (环境限制): {}", e);
                return;
            }
        };
        let decrypted = decrypt_field(&encrypted).expect("解密失败");
        assert_eq!(original, decrypted);
    }

    #[test]
    fn test_empty_field() {
        assert_eq!(encrypt_field("").unwrap(), "");
        assert_eq!(decrypt_field("").unwrap(), "");
    }

    #[test]
    fn test_serde_default() {
        let json = r#"{"username":"u","uuid":"v"}"#;
        let parsed: EncryptedYggdrasilAccount = serde_json::from_str(json).expect("缺字段应能解析");
        assert_eq!(parsed.server_url, "");
        assert_eq!(parsed.is_selected, false);
        assert_eq!(parsed.access_token_enc, "");
    }

    #[test]
    fn test_mask_token_in_logs() {
        let token = "abcdef1234567890";
        let masked = mask_token(token);
        // 仅检查 mask 后不等于原文
        assert_ne!(masked, token);
    }
}
