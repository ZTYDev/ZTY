//! 数据库敏感字段加密模块
//!
//! Bug DB-06 修复: 账户 token (access_token / refresh_token) 不再以明文存储在数据库中.
//! 使用 AES-256-GCM 加密, 主密钥从 `utils::security` 派生 (机器绑定 + PBKDF2).
//!
//! 密文格式: `v1:<base64(nonce)>:<base64(ciphertext)>`
//! - `v1` 前缀用于版本演进 (未来可切换算法)
//! - nonce 为 12 字节随机数, 每次加密重新生成
//! - ciphertext 包含明文与 GCM 认证标签

use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};
use aes_gcm::aead::Aead;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::RngCore;
use rusqlite::Connection;

/// 加密 token, 返回 "v1:<base64(nonce)>:<base64(ciphertext)>" 格式
pub fn encrypt_token(plaintext: &str, master_key: &[u8; 32]) -> Result<String, String> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(master_key));
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher.encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| format!("加密失败: {}", e))?;
    Ok(format!("v1:{}:{}", B64.encode(nonce_bytes), B64.encode(ct)))
}

/// 解密 token, 接受 "v1:<base64(nonce)>:<base64(ciphertext)>" 格式
pub fn decrypt_token(stored: &str, master_key: &[u8; 32]) -> Result<String, String> {
    let parts: Vec<&str> = stored.splitn(3, ':').collect();
    if parts.len() != 3 || parts[0] != "v1" {
        return Err("token 格式无效".to_string());
    }
    let nonce_bytes = B64.decode(parts[1]).map_err(|e| e.to_string())?;
    let ct = B64.decode(parts[2]).map_err(|e| e.to_string())?;
    if nonce_bytes.len() != 12 {
        return Err("token nonce 长度无效".to_string());
    }
    if ct.is_empty() || ct.len() < 16 {
        return Err("token 密文长度无效".to_string());
    }
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(master_key));
    let pt = cipher.decrypt(Nonce::from_slice(&nonce_bytes), ct.as_ref())
        .map_err(|e| format!("解密失败: {}", e))?;
    String::from_utf8(pt).map_err(|e| e.to_string())
}

/// 使用应用主密钥加密 token (便捷封装)
///
/// 内部从 `utils::security::get_master_key_bytes` 取得本地主密钥,
/// 调用方无需自行管理密钥材料.
pub fn encrypt_token_auto(plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    let master_key = crate::utils::security::get_master_key_bytes()
        .map_err(|e| format!("主密钥派生失败: {}", e))?;
    encrypt_token(plaintext, &master_key)
}

/// 使用应用主密钥解密 token (便捷封装)
///
/// 对历史明文 (不带 `v1:` 前缀) 直接返回原值, 保证向后兼容;
/// 这样 `migrate_encrypt_tokens` 可以与之配合做幂等迁移.
pub fn decrypt_token_auto(stored: &str) -> Result<String, String> {
    if stored.is_empty() {
        return Ok(String::new());
    }
    // 不带 v1: 前缀视为历史明文, 直接返回 (供 migrate_encrypt_tokens 渐进加密)
    if !stored.starts_with("v1:") {
        return Ok(stored.to_string());
    }
    let master_key = crate::utils::security::get_master_key_bytes()
        .map_err(|e| format!("主密钥派生失败: {}", e))?;

    match decrypt_token(stored, &master_key) {
        Ok(plaintext) => Ok(plaintext),
        Err(stable_err) => {
            // 兼容历史密钥: 旧版稳定指纹 → 旧版含 exe 路径的指纹
            if let Ok(fp_key) = crate::utils::security::get_fingerprint_master_key_bytes() {
                if let Ok(plaintext) = decrypt_token(stored, &fp_key) {
                    return Ok(plaintext);
                }
            }
            match crate::utils::security::get_legacy_master_key_bytes() {
                Ok(legacy_key) => decrypt_token(stored, &legacy_key).map_err(|_| stable_err),
                Err(_) => Err(stable_err),
            }
        }
    }
}

/// 若密文由历史密钥加密, 返回用当前密钥重新加密后的密文
fn reencrypt_legacy_token(
    stored: &str,
    current_key: &[u8; 32],
    fingerprint_key: Option<&[u8; 32]>,
    legacy_key: Option<&[u8; 32]>,
) -> Option<String> {
    if decrypt_token(stored, current_key).is_ok() {
        return None;
    }
    let plaintext = fingerprint_key
        .and_then(|key| decrypt_token(stored, key).ok())
        .or_else(|| legacy_key.and_then(|key| decrypt_token(stored, key).ok()))?;
    encrypt_token(&plaintext, current_key).ok()
}

/// 迁移历史明文 token, 把未加密的 access_token / refresh_token 加密回写
///
/// 幂等: 已用当前主密钥加密的记录会被跳过; 历史指纹密文会改写为当前主密钥.
pub fn migrate_encrypt_tokens(conn: &Connection) -> Result<(), String> {
    let master_key = crate::utils::security::get_master_key_bytes()
        .map_err(|e| format!("主密钥获取失败: {}", e))?;
    // 只派生一次历史密钥, 避免每条记录重复 PBKDF2
    let fingerprint_key = crate::utils::security::get_fingerprint_master_key_bytes().ok();
    let legacy_key = crate::utils::security::get_legacy_master_key_bytes().ok();

    let mut stmt = conn.prepare("SELECT id, access_token, refresh_token FROM accounts")
        .map_err(|e| format!("prepare 失败: {}", e))?;
    let rows: Vec<(i64, Option<String>, Option<String>)> = stmt.query_map([], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    }).map_err(|e| format!("query_map 失败: {}", e))?
      .filter_map(|r| r.ok()).collect();
    drop(stmt);

    for (id, at, rt) in rows {
        if let Some(t) = at {
            if t.starts_with("v1:") {
                if let Some(enc) = reencrypt_legacy_token(&t, &master_key, fingerprint_key.as_ref(), legacy_key.as_ref()) {
                    conn.execute("UPDATE accounts SET access_token=?1 WHERE id=?2",
                        rusqlite::params![enc, id])
                        .map_err(|e| format!("UPDATE access_token 失败: {}", e))?;
                }
            } else if !t.is_empty() {
                let enc = encrypt_token(&t, &master_key)?;
                conn.execute("UPDATE accounts SET access_token=?1 WHERE id=?2",
                    rusqlite::params![enc, id])
                    .map_err(|e| format!("UPDATE access_token 失败: {}", e))?;
            }
        }
        if let Some(t) = rt {
            if t.starts_with("v1:") {
                if let Some(enc) = reencrypt_legacy_token(&t, &master_key, fingerprint_key.as_ref(), legacy_key.as_ref()) {
                    conn.execute("UPDATE accounts SET refresh_token=?1 WHERE id=?2",
                        rusqlite::params![enc, id])
                        .map_err(|e| format!("UPDATE refresh_token 失败: {}", e))?;
                }
            } else if !t.is_empty() {
                let enc = encrypt_token(&t, &master_key)?;
                conn.execute("UPDATE accounts SET refresh_token=?1 WHERE id=?2",
                    rusqlite::params![enc, id])
                    .map_err(|e| format!("UPDATE refresh_token 失败: {}", e))?;
            }
        }
    }
    Ok(())
}
