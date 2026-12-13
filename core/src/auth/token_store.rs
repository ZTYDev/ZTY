use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use crate::utils::{
    get_app_base_dir,
    encrypt_with_master_key,
    decrypt_with_master_key,
    needs_reencrypt,
    take_legacy_decrypt_used,
    atomic_write,
    FileLockGuard,
    mask_token,
};
use tracing::{info, warn, error};

/// 旧版存储锁文件名（与 ms_accounts.json 配套）
const STORE_LOCK_FILE: &str = "ms_accounts.lock";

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

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AccountStoreRaw {
    accounts: Vec<EncryptedAccount>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EncryptedAccount {
    pub username: String,
    pub uuid: String,
    /// access_token 也加密存储（旧版明文，是同等敏感的 MC API 凭据）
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
    dir.join("ms_accounts.json")
}

fn get_lock_path() -> PathBuf {
    get_app_base_dir().join(STORE_LOCK_FILE)
}

/// 加密单个字段（使用机器绑定主密钥）
///
/// 企业级注意：加密失败时返回 Err，由调用方决定如何处理，
/// 绝不返回空字符串以避免凭据永久丢失。
fn encrypt_field(plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        // 空字符串允许"加密"为空，避免无意义密文
        return Ok(String::new());
    }
    encrypt_with_master_key(plaintext).map_err(|e| {
        error!("[TokenStore] 字段加密失败: {}", e);
        format!("加密失败: {}", e)
    })
}

/// 解密单个字段
fn decrypt_field(ciphertext_b64: &str) -> Result<String, String> {
    if ciphertext_b64.is_empty() {
        return Ok(String::new());
    }
    decrypt_with_master_key(ciphertext_b64).map_err(|e| {
        error!("[TokenStore] 字段解密失败: {}", e);
        format!("解密失败: {}", e)
    })
}

/// 前端展示的账号信息（不含 refresh_token / access_token 等敏感字段）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountInfo {
    pub username: String,
    pub uuid: String,
    pub xbox_user_hash: String,
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
    pub is_selected: bool,
    pub created_at: String,
    pub last_login_at: Option<String>,
    /// 登录有效期截止时间 (RFC3339), `None` 表示永不过期。
    /// 见 `managers::account_session`: 到期后必须重新登录, 不会静默续期。
    #[serde(default)]
    pub expires_at: Option<String>,
}

impl From<StoredAccount> for AccountInfo {
    fn from(a: StoredAccount) -> Self {
        let expires_at = crate::managers::account_session::expires_at(
            &a.created_at,
            a.last_login_at.as_deref(),
            crate::managers::account_session::session_days(),
        );
        AccountInfo {
            username: a.username,
            uuid: a.uuid,
            xbox_user_hash: a.xbox_user_hash,
            skin_url: a.skin_url,
            cape_url: a.cape_url,
            is_selected: a.is_selected,
            created_at: a.created_at,
            last_login_at: a.last_login_at,
            expires_at,
        }
    }
}

/// 加载本地所有已保存的账号
///
/// 加载失败时返回空 Vec 并记录错误，不向上传播以避免阻断 UI。
/// 调用方在写入时会触发实际的失败路径。
pub fn load_all_accounts() -> Vec<StoredAccount> {
    let path = get_store_path();
    info!("[TokenStore] 从 {} 加载账号列表", path.display());
    if !path.exists() {
        return Vec::new();
    }
    let content = match fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) => {
            error!("[TokenStore] 读取账号文件失败: {}", e);
            return Vec::new();
        }
    };

    // 尝试解析为新版结构，失败时回退到旧版（兼容 access_token 明文字段）
    // needs_resave: 发现历史指纹密钥加密的字段时，用当前主密钥重新写回。
    let mut needs_resave = false;
    let accounts: Vec<StoredAccount> = match serde_json::from_str::<AccountStoreRaw>(&content) {
        Ok(raw) => {
            // 检测是否为旧版（access_token_enc 缺失或为空，但有明文 access_token）
            raw.accounts.into_iter().filter_map(|enc| {
                if needs_reencrypt(&enc.access_token_enc) || needs_reencrypt(&enc.refresh_token_enc) {
                    needs_resave = true;
                }
                let access_token = match decrypt_field(&enc.access_token_enc) {
                    Ok(t) => t,
                    Err(e) => {
                        // 兼容旧版：access_token_enc 为空时尝试解密失败，跳过
                        warn!("[TokenStore] 账号 {} access_token 解密失败: {}", enc.uuid, e);
                        String::new()
                    }
                };
                let refresh_token = match decrypt_field(&enc.refresh_token_enc) {
                    Ok(t) => t,
                    Err(e) => {
                        warn!("[TokenStore] 账号 {} refresh_token 解密失败（可能已损坏）: {}", enc.uuid, e);
                        return None;
                    }
                };
                Some(StoredAccount {
                    username: enc.username,
                    uuid: enc.uuid,
                    access_token,
                    refresh_token,
                    xbox_user_hash: enc.xbox_user_hash,
                    skin_url: enc.skin_url,
                    cape_url: enc.cape_url,
                    is_selected: enc.is_selected,
                    created_at: enc.created_at,
                    last_login_at: enc.last_login_at,
                })
            }).collect()
        }
        Err(e) => {
            // 尝试旧版格式（access_token 明文）
            warn!("[TokenStore] 新版解析失败，尝试旧版兼容: {}", e);
            #[derive(Deserialize)]
            struct LegacyStore {
                accounts: Vec<EncryptedAccountLegacy>,
            }
            match serde_json::from_str::<LegacyStore>(&content) {
                Ok(raw) => {
                    raw.accounts.into_iter().filter_map(|enc| {
                        if needs_reencrypt(&enc.access_token_enc) || needs_reencrypt(&enc.refresh_token_enc) {
                            needs_resave = true;
                        }
                        let refresh_token = match decrypt_field(&enc.refresh_token_enc) {
                            Ok(t) => t,
                            Err(e) => {
                                warn!("[TokenStore] 旧版账号 {} refresh_token 解密失败: {}", enc.uuid, e);
                                return None;
                            }
                        };
                        // 旧版 access_token 是明文，直接使用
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
                    }).collect()
                }
                Err(e2) => {
                    error!("[TokenStore] 账号JSON解析彻底失败: {}", e2);
                    Vec::new()
                }
            }
        }
    };
    info!("[TokenStore] 成功加载 {} 个账号", accounts.len());

    // 若使用了历史指纹密钥解密, 立即用当前随机主密钥重新加密保存,
    // 保证之后网卡/网络环境变化或移动 ZTY 文件夹都不会再次丢失账号.
    if (needs_resave || take_legacy_decrypt_used()) && !accounts.is_empty() {
        if let Err(e) = save_accounts_inner(&accounts) {
            warn!("[TokenStore] 旧凭据重新加密保存失败: {}", e);
        } else {
            info!("[TokenStore] 旧凭据已用当前主密钥重新加密");
        }
    }

    accounts
}

/// 内部保存：将账号列表加密后原子写入磁盘
///
/// 企业级要点：
/// 1. 使用文件锁避免并发写入竞争
/// 2. 加密失败立即返回 Err，不写入空字符串
/// 3. 使用 atomic_write 避免半写入文件
/// 4. access_token 与 refresh_token 同等加密（旧版仅 refresh_token 加密）
fn save_accounts_inner(accounts: &[StoredAccount]) -> Result<(), String> {
    // 加密阶段：任何一个加密失败都中止整个保存操作
    let encrypted: Vec<EncryptedAccount> = accounts
        .iter()
        .map(|a| {
            let access_token_enc = encrypt_field(&a.access_token)?;
            let refresh_token_enc = encrypt_field(&a.refresh_token)?;
            Ok(EncryptedAccount {
                username: a.username.clone(),
                uuid: a.uuid.clone(),
                access_token_enc,
                refresh_token_enc,
                xbox_user_hash: a.xbox_user_hash.clone(),
                skin_url: a.skin_url.clone(),
                cape_url: a.cape_url.clone(),
                is_selected: a.is_selected,
                created_at: a.created_at.clone(),
                last_login_at: a.last_login_at.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    let raw = AccountStoreRaw { accounts: encrypted };
    let content = serde_json::to_string_pretty(&raw)
        .map_err(|e| format!("序列化账号失败: {}", e))?;

    let path = get_store_path();
    let _lock = FileLockGuard::acquire_exclusive(&get_lock_path())
        .map_err(|e| format!("获取账号文件锁失败: {}", e))?;

    atomic_write(&path, content.as_bytes())
        .map_err(|e| format!("写入账号文件失败: {}", e))?;

    // 调试日志：脱敏后输出 token 摘要
    for a in accounts {
        info!(
            "[TokenStore] 已保存账号 {} (access={}, refresh={})",
            a.uuid,
            mask_token(&a.access_token),
            mask_token(&a.refresh_token)
        );
    }
    info!("[TokenStore] 已保存 {} 个账号到 {}", accounts.len(), path.display());
    Ok(())
}

/// 保存或更新一个账号（按 uuid 匹配）
///
/// Bug A-06 修复(方案B): 使用字段级合并策略，而非整条替换。
/// - 新值覆盖: access_token, refresh_token, username, xbox_user_hash, skin_url, cape_url, last_login_at
/// - 旧值保留: is_selected, created_at
/// 这样重新登录同一账号时不会丢失选中状态和创建时间。
pub fn save_account(account: StoredAccount) -> Result<(), String> {
    let mut accounts = load_all_accounts();
    let uuid = account.uuid.clone();
    if let Some(existing) = accounts.iter_mut().find(|a| a.uuid == uuid) {
        info!("[TokenStore] 更新已存在账号: {} (保留 is_selected={}, created_at={})", uuid, existing.is_selected, existing.created_at);
        // 字段级合并: 覆盖 token 相关字段
        existing.access_token = account.access_token;
        existing.refresh_token = account.refresh_token;
        existing.username = account.username;
        existing.xbox_user_hash = account.xbox_user_hash;
        existing.skin_url = account.skin_url;
        existing.cape_url = account.cape_url;
        existing.last_login_at = account.last_login_at;
        // is_selected 和 created_at 保留旧值，不覆盖
    } else {
        info!("[TokenStore] 添加新账号: {}", uuid);
        accounts.push(account);
    }
    save_accounts_inner(&accounts)
}

/// 删除指定 uuid 的账号
pub fn delete_account(uuid: &str) -> Result<(), String> {
    let mut accounts = load_all_accounts();
    let before = accounts.len();
    accounts.retain(|a| a.uuid != uuid);
    if before == accounts.len() {
        warn!("[TokenStore] 未找到要删除的账号: {}", uuid);
    } else {
        info!("[TokenStore] 已删除账号: {}", uuid);
    }
    save_accounts_inner(&accounts)
}

/// 设置某个账号为选中状态（取消其他账号的选中）
///
/// Bug-060 修复: 拒绝空 uuid, 防止前端误传空字符串导致所有账号被取消选中.
/// 若需"取消所有选中"的语义, 前端应显式传入哨兵值 (如 "__none__"),
/// 该值不会匹配任何真实账号的 uuid, 从而安全地将所有账号 is_selected 置为 false.
pub fn select_account(uuid: &str) -> Result<(), String> {
    if uuid.trim().is_empty() {
        return Err("select_account 拒绝空 uuid: 请传入有效 uuid 或哨兵值 '__none__'".to_string());
    }
    let mut accounts = load_all_accounts();
    for a in accounts.iter_mut() {
        a.is_selected = a.uuid == uuid;
    }
    save_accounts_inner(&accounts)
}

/// 获取当前选中的账号
pub fn get_selected_account() -> Option<StoredAccount> {
    let accounts = load_all_accounts();
    accounts.into_iter().find(|a| a.is_selected)
}

/// 更新账号的 access_token（刷新后调用）
pub fn update_account_token(
    uuid: &str,
    new_access_token: &str,
    new_refresh_token: &str,
) -> Result<(), String> {
    let mut accounts = load_all_accounts();
    if let Some(a) = accounts.iter_mut().find(|a| a.uuid == uuid) {
        info!(
            "[TokenStore] 更新账号 {} 令牌 (access={}, refresh={})",
            uuid,
            mask_token(new_access_token),
            mask_token(new_refresh_token)
        );
        a.access_token = new_access_token.to_string();
        a.refresh_token = new_refresh_token.to_string();
        a.last_login_at = Some(chrono::Utc::now().to_rfc3339());
        save_accounts_inner(&accounts)
    } else {
        Err(format!("未找到账号: {}", uuid))
    }
}
