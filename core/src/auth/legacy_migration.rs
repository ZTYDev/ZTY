use serde::Deserialize;
use std::path::PathBuf;
use tracing::{info, warn};

use crate::auth::token_store::{self, StoredAccount};
use crate::utils::{decrypt_with_master_key, get_app_base_dir};

const LEGACY_FILE: &str = "accounts.json";
const MIGRATED_FILE: &str = "accounts.migrated.json";

#[derive(Debug, Deserialize)]
struct LegacyAccount {
    username: String,
    uuid: String,
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    access_token_enc: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    refresh_token_enc: String,
    #[serde(default)]
    xbox_user_hash: String,
    #[serde(default)]
    skin_url: Option<String>,
    #[serde(default)]
    cape_url: Option<String>,
    #[serde(default)]
    is_selected: bool,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    last_login_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LegacyStore {
    #[serde(default)]
    accounts: Vec<LegacyAccount>,
}

fn legacy_path() -> PathBuf {
    get_app_base_dir().join(LEGACY_FILE)
}

fn migrated_path() -> PathBuf {
    get_app_base_dir().join(MIGRATED_FILE)
}

fn token_value(cipher: &str, plain: &str) -> Option<String> {
    let cipher = cipher.trim();
    if !cipher.is_empty() {
        return match decrypt_with_master_key(cipher) {
            Ok(v) => Some(v),
            Err(e) => {
                warn!("[Migrate] 旧账号字段解密失败: {}", e);
                None
            }
        };
    }
    let plain = plain.trim();
    if plain.is_empty() {
        None
    } else {
        Some(plain.to_string())
    }
}

fn backup_name() -> PathBuf {
    let stamp = chrono::Utc::now().format("%Y%m%d%H%M%S");
    get_app_base_dir().join(format!("accounts.migrated-{}.json", stamp))
}

pub fn migrate_accounts_json_once() -> Result<usize, String> {
    let path = legacy_path();
    if !path.exists() {
        return Ok(0);
    }

    let content = std::fs::read_to_string(&path)
        .map_err(|e| format!("读取 {} 失败: {}", path.display(), e))?;
    let store: LegacyStore = serde_json::from_str(&content)
        .map_err(|e| format!("解析 {} 失败，保留原文件不迁移: {}", path.display(), e))?;

    if store.accounts.is_empty() {
        let target = if migrated_path().exists() { backup_name() } else { migrated_path() };
        std::fs::rename(&path, &target)
            .map_err(|e| format!("空账号文件改名失败: {}", e))?;
        info!("[Migrate] accounts.json 无账号，已改名为 {}", target.display());
        return Ok(0);
    }

    let mut migrated: Vec<String> = Vec::new();
    let mut legacy_selected: Option<String> = None;
    let mut skipped = 0usize;

    for account in store.accounts.iter() {
        let access_token = token_value(&account.access_token_enc, &account.access_token);
        let refresh_token = token_value(&account.refresh_token_enc, &account.refresh_token);
        let access_token = match access_token {
            Some(t) if !t.is_empty() => t,
            _ => {
                warn!("[Migrate] 账号 {} 无可用的 access_token，跳过", account.uuid);
                skipped += 1;
                continue;
            }
        };
        let refresh_token = refresh_token.unwrap_or_default();

        if account.is_selected {
            legacy_selected = Some(account.uuid.clone());
        }

        let created_at = if account.created_at.trim().is_empty() {
            chrono::Utc::now().to_rfc3339()
        } else {
            account.created_at.clone()
        };

        let stored = StoredAccount {
            username: account.username.clone(),
            uuid: account.uuid.clone(),
            access_token,
            refresh_token,
            xbox_user_hash: account.xbox_user_hash.clone(),
            skin_url: account.skin_url.clone(),
            cape_url: account.cape_url.clone(),
            is_selected: false,
            created_at,
            last_login_at: account.last_login_at.clone(),
        };

        match token_store::save_account(stored) {
            Ok(()) => migrated.push(account.uuid.clone()),
            Err(e) => {
                warn!("[Migrate] 账号 {} 写入 ms_accounts.json 失败: {}", account.uuid, e);
                skipped += 1;
            }
        }
    }

    let after = token_store::load_all_accounts();
    let missing: Vec<&String> = migrated
        .iter()
        .filter(|uuid| !after.iter().any(|a| &a.uuid == *uuid))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "迁移校验失败: {} 个账号未写入 ms_accounts.json，保留 accounts.json 不改名",
            missing.len()
        ));
    }

    if skipped > 0 {
        return Err(format!(
            "有 {} 个旧账号无法解密或缺少令牌，已迁移 {} 个，保留 accounts.json 待人工处理",
            skipped,
            migrated.len()
        ));
    }

    if !after.iter().any(|a| a.is_selected) {
        if let Some(uuid) = legacy_selected {
            if after.iter().any(|a| a.uuid == uuid) {
                token_store::select_account(&uuid)?;
                info!("[Migrate] 继承 accounts.json 的选中账号: {}", uuid);
            }
        }
    } else if legacy_selected.is_some() {
        info!("[Migrate] ms_accounts.json 已有选中账号，保留新库选中，忽略 accounts.json 的选中");
    }

    let target = if migrated_path().exists() { backup_name() } else { migrated_path() };
    std::fs::rename(&path, &target)
        .map_err(|e| format!("accounts.json 改名失败: {}", e))?;

    info!(
        "[Migrate] 账号迁移完成: 成功 {} 条, 跳过 {} 条, 源文件改名为 {}",
        migrated.len(),
        skipped,
        target.display()
    );
    Ok(migrated.len())
}
