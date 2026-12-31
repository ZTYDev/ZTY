//! 企业级安全模块
//!
//! 提供基于本地随机主密钥的加密存储、安全路径校验等通用安全能力。
//! 设计目标：
//! 1. 不在源码中硬编码任何对称密钥
//! 2. 主密钥随机生成并持久化在数据目录的 master.key, 不依赖会变化的机器指纹
//!    (旧版指纹派生密钥仅用于解密历史密文)
//! 3. 加密失败时拒绝写入而非写入空字符串，避免凭据永久丢失
//! 4. 提供原子写入与文件锁，避免并发损坏

use aes_gcm::{
    aead::{Aead, KeyInit},
    aead::generic_array::{GenericArray, typenum::U12},
    Aes256Gcm,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use fs2::FileExt;
use parking_lot::Mutex;
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use sha2::Sha512;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::{debug, error, warn};

use super::path::get_app_base_dir;

/// PBKDF2 迭代次数（企业级强度，参考 OWASP 2023 建议）
const PBKDF2_ITERATIONS: u32 = 210_000;
/// 派生密钥长度（AES-256 需要 32 字节）
const DERIVED_KEY_LEN: usize = 32;
/// 主盐文件名
const MASTER_SALT_FILE: &str = "master.salt";
/// 主密钥文件名 (随机生成, 不依赖机器指纹)
const MASTER_KEY_FILE: &str = "master.key";
/// 主密钥缓存（首次使用后缓存，避免重复读取/派生）
static MASTER_KEY_CACHE: Mutex<Option<MasterKeyMaterial>> = Mutex::new(None);
/// 指纹派生密钥缓存（仅用于兼容历史密文）
static FINGERPRINT_KEY_CACHE: Mutex<Option<MasterKeyMaterial>> = Mutex::new(None);
/// 是否使用过旧版指纹解密 (用于把旧凭据重新加密为稳定指纹)
static LEGACY_DECRYPT_USED: AtomicBool = AtomicBool::new(false);

/// 主密钥材料：派生密钥 + 来源元数据
#[derive(Clone)]
struct MasterKeyMaterial {
    key: [u8; DERIVED_KEY_LEN],
    salt: [u8; 16],
}

/// 安全错误类型
#[derive(thiserror::Error, Debug)]
pub enum SecurityError {
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("加密失败: {0}")]
    Encrypt(String),
    #[error("解密失败: {0}")]
    Decrypt(String),
    #[error("Base64 解码失败: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("UTF-8 解码失败: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error("密钥派生失败: {0}")]
    KeyDerivation(String),
    #[error("路径越界: {0}")]
    PathEscape(String),
    #[error("数据格式错误: {0}")]
    Format(String),
}

/// 获取主盐文件路径
fn master_salt_path() -> PathBuf {
    get_app_base_dir().join(MASTER_SALT_FILE)
}

/// 采集机器指纹（跨平台，多种来源组合）
///
/// 策略：
/// - 主机名（hostname crate，跨平台）
/// - 用户家目录路径（与系统账户绑定）
/// - 主网卡 MAC 地址（default-net crate）
///
/// `include_exe` 仅用于解密旧版凭据: 旧版指纹包含可执行文件路径,
/// 新指纹不再包含它, 避免用户移动 ZTY 文件夹后账号无法解密。
fn collect_machine_fingerprint(include_exe: bool) -> Vec<u8> {
    let mut fp = Vec::with_capacity(256);

    // 主机名
    if let Ok(hostname) = hostname::get() {
        if let Some(s) = hostname.to_str() {
            fp.extend_from_slice(s.as_bytes());
        }
    }
    fp.push(b'|');

    // 用户家目录（绑定系统账户）
    if let Some(home) = dirs::home_dir() {
        fp.extend_from_slice(home.to_string_lossy().as_bytes());
    }
    fp.push(b'|');

    // 可执行文件路径 (仅旧版指纹使用, 新指纹不再绑定安装路径)
    if include_exe {
        if let Ok(exe) = std::env::current_exe() {
            fp.extend_from_slice(exe.to_string_lossy().as_bytes());
        }
        fp.push(b'|');
    }

    // 主网卡 MAC 地址（防止同机用户间复制）
    // default_net::get_interfaces() 直接返回 Vec<Interface>
    let interfaces = default_net::get_interfaces();
    for iface in interfaces.iter().take(2) {
        if let Some(mac) = &iface.mac_addr {
            fp.extend_from_slice(&mac.octets());
            fp.push(b':');
        }
    }

    fp
}

/// 加载或生成主盐
///
/// 主盐与机器指纹一起用于派生 AES-256 主密钥。
/// 盐值持久化在应用数据目录下，首次使用时生成。
fn load_or_create_master_salt() -> Result<[u8; 16], SecurityError> {
    let path = master_salt_path();

    if path.exists() {
        let bytes = fs::read(&path)?;
        if bytes.len() == 16 {
            let mut salt = [0u8; 16];
            salt.copy_from_slice(&bytes);
            return Ok(salt);
        }
        warn!("主盐文件损坏（长度异常），将重新生成");
    }

    // 生成新盐
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);

    // 原子写入：先写临时文件，再 rename
    let tmp_path = path.with_extension("salt.tmp");
    fs::write(&tmp_path, salt)?;
    persist_with_retry(&tmp_path, &path)?;

    debug!("已生成新主盐: {}", path.display());
    Ok(salt)
}

/// 原子持久化（Windows 上 rename 可能因目标存在失败，使用 replace）
fn persist_with_retry(tmp: &Path, target: &Path) -> Result<(), SecurityError> {
    // Windows: fs::rename 在目标存在时会失败，使用 remove + rename 或直接 rename
    // 跨平台方案：先尝试 rename，失败则先删除目标再 rename
    if let Err(e) = fs::rename(tmp, target) {
        if e.kind() == ErrorKind::AlreadyExists || e.kind() == ErrorKind::PermissionDenied {
            // 尝试先删除目标
            let _ = fs::remove_file(target);
            fs::rename(tmp, target)?;
        } else {
            return Err(e.into());
        }
    }
    Ok(())
}

/// 获取或派生主密钥（带缓存）
///
/// 主密钥派生流程：
/// 1. 加载/生成 16 字节主盐（持久化）
/// 2. 采集机器指纹（主机名 + 家目录 + exe 路径 + MAC）
/// 3. PBKDF2-HMAC-SHA512(指纹, 盐, 210000 迭代) → 32 字节 AES-256 密钥
fn derive_master_key(include_exe: bool) -> Result<MasterKeyMaterial, SecurityError> {
    let salt = load_or_create_master_salt()?;
    let fingerprint = collect_machine_fingerprint(include_exe);

    if fingerprint.is_empty() {
        return Err(SecurityError::KeyDerivation(
            "机器指纹为空，无法派生密钥".to_string(),
        ));
    }

    let mut key = [0u8; DERIVED_KEY_LEN];
    pbkdf2_hmac::<Sha512>(&fingerprint, &salt, PBKDF2_ITERATIONS, &mut key);

    Ok(MasterKeyMaterial { key, salt })
}

fn get_master_key() -> Result<MasterKeyMaterial, SecurityError> {
    // 检查缓存
    if let Some(cached) = MASTER_KEY_CACHE.lock().as_ref() {
        return Ok(cached.clone());
    }

    // 主密钥改为随机生成并持久化到 master.key.
    // 不能再用主机名/家目录/MAC 派生: 网卡顺序、VPN、虚拟网卡变化都会改变指纹,
    // 导致已保存的账号突然无法解密 (日志中的 aead::Error).
    let key = load_or_create_master_key()?;
    let material = MasterKeyMaterial {
        key,
        salt: [0u8; 16],
    };

    // 缓存
    *MASTER_KEY_CACHE.lock() = Some(material.clone());

    debug!("主密钥已从 master.key 加载/生成");
    Ok(material)
}

/// 旧版稳定指纹派生的密钥 (不含 exe 路径), 仅用于解密历史密文
fn get_fingerprint_master_key() -> Result<MasterKeyMaterial, SecurityError> {
    if let Some(cached) = FINGERPRINT_KEY_CACHE.lock().as_ref() {
        return Ok(cached.clone());
    }
    let material = derive_master_key(false)?;
    *FINGERPRINT_KEY_CACHE.lock() = Some(material.clone());
    Ok(material)
}

/// 旧版主密钥: 指纹包含可执行文件路径, 仅用于解密历史凭据
fn get_legacy_master_key() -> Result<MasterKeyMaterial, SecurityError> {
    derive_master_key(true)
}

/// 加载或生成随机主密钥文件 (32 字节)
fn load_or_create_master_key() -> Result<[u8; DERIVED_KEY_LEN], SecurityError> {
    let path = get_app_base_dir().join(MASTER_KEY_FILE);

    if path.exists() {
        let bytes = fs::read(&path)?;
        if bytes.len() == DERIVED_KEY_LEN {
            let mut key = [0u8; DERIVED_KEY_LEN];
            key.copy_from_slice(&bytes);
            return Ok(key);
        }
        warn!(
            "主密钥文件长度异常 ({} 字节), 重新生成; 历史凭据可能无法解密",
            bytes.len()
        );
    }

    let mut key = [0u8; DERIVED_KEY_LEN];
    rand::thread_rng().fill_bytes(&mut key);

    let tmp_path = path.with_extension("key.tmp");
    fs::write(&tmp_path, key)?;
    persist_with_retry(&tmp_path, &path)?;

    debug!("已生成主密钥: {}", path.display());
    Ok(key)
}

/// 消费"旧版密钥已使用"标记: 返回 true 表示本次加载过程中解密过旧凭据
pub fn take_legacy_decrypt_used() -> bool {
    LEGACY_DECRYPT_USED.swap(false, Ordering::SeqCst)
}

/// 获取主密钥的字节数组 (32 字节)
///
/// 供 database::secret 模块等需要直接使用主密钥字节的场景调用.
/// 内部委托给 get_master_key 后克隆 key 数组返回.
pub fn get_master_key_bytes() -> Result<[u8; DERIVED_KEY_LEN], SecurityError> {
    let material = get_master_key()?;
    Ok(material.key)
}

/// 获取旧版主密钥字节 (含 exe 路径的指纹), 仅用于兼容历史密文
pub fn get_legacy_master_key_bytes() -> Result<[u8; DERIVED_KEY_LEN], SecurityError> {
    let material = get_legacy_master_key()?;
    Ok(material.key)
}

/// 获取旧版稳定指纹主密钥字节 (不含 exe 路径), 仅用于兼容历史密文
pub fn get_fingerprint_master_key_bytes() -> Result<[u8; DERIVED_KEY_LEN], SecurityError> {
    let material = get_fingerprint_master_key()?;
    Ok(material.key)
}

/// 判断密文是否需要重新加密 (无法用当前随机主密钥解开)
///
/// 历史版本使用机器指纹派生密钥; 指纹变化后这些密文需要改写为当前主密钥,
/// 否则每次启动都要走回退解密, 甚至直接解密失败.
pub fn needs_reencrypt(encrypted_b64: &str) -> bool {
    if encrypted_b64.is_empty() {
        return false;
    }
    match get_master_key() {
        Ok(material) => decrypt_with_key(&material.key, encrypted_b64).is_err(),
        Err(_) => false,
    }
}

/// 使用主密钥对明文进行 AES-256-GCM 加密
///
/// 输出格式：Base64(nonce[12] || ciphertext || tag)
/// 失败时返回 Err，绝不返回空字符串（避免凭据静默丢失）
pub fn encrypt_with_master_key(plaintext: &str) -> Result<String, SecurityError> {
    let material = get_master_key()?;
    let key = GenericArray::from_slice(&material.key);
    let cipher = Aes256Gcm::new(key);

    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = GenericArray::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| SecurityError::Encrypt(e.to_string()))?;

    let mut combined = Vec::with_capacity(nonce_bytes.len() + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);

    Ok(BASE64.encode(&combined))
}

fn decrypt_with_key(
    key_bytes: &[u8; DERIVED_KEY_LEN],
    encrypted_b64: &str,
) -> Result<String, SecurityError> {
    if encrypted_b64.is_empty() {
        return Err(SecurityError::Decrypt("密文为空".to_string()));
    }

    let data = BASE64.decode(encrypted_b64.as_bytes())?;
    if data.len() < 12 {
        return Err(SecurityError::Format("加密数据长度不足".to_string()));
    }

    let (nonce_bytes, ciphertext) = data.split_at(12);
    let nonce = GenericArray::from_slice(nonce_bytes);
    let key = GenericArray::from_slice(key_bytes);
    let cipher = Aes256Gcm::new(key);

    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|e| SecurityError::Decrypt(e.to_string()))?;

    String::from_utf8(plaintext)
        .map_err(|e| SecurityError::Decrypt(format!("UTF-8 解码失败: {}", e)))
}

/// 使用主密钥解密 AES-256-GCM 密文
///
/// 解密顺序: 当前随机主密钥 → 旧版稳定指纹 → 旧版含 exe 路径指纹.
/// 命中任一历史密钥时标记需要重新加密, 由调用方以当前主密钥写回,
/// 使凭据不再依赖会变化的机器指纹。
pub fn decrypt_with_master_key(encrypted_b64: &str) -> Result<String, SecurityError> {
    let material = get_master_key()?;
    let current_err = match decrypt_with_key(&material.key, encrypted_b64) {
        Ok(plaintext) => return Ok(plaintext),
        Err(e) => e,
    };

    if let Ok(fingerprint) = get_fingerprint_master_key() {
        if let Ok(plaintext) = decrypt_with_key(&fingerprint.key, encrypted_b64) {
            LEGACY_DECRYPT_USED.store(true, Ordering::SeqCst);
            return Ok(plaintext);
        }
    }

    if let Ok(legacy) = get_legacy_master_key() {
        if let Ok(plaintext) = decrypt_with_key(&legacy.key, encrypted_b64) {
            LEGACY_DECRYPT_USED.store(true, Ordering::SeqCst);
            return Ok(plaintext);
        }
    }

    Err(current_err)
}

/// 路径安全校验：确保目标路径在允许的根目录内
///
/// 防止路径穿越攻击（如 `../../etc/passwd`、绝对路径注入）。
/// 解析符号链接后检查 canonicalize 后的路径是否以 root 开头。
///
/// 返回 canonicalize 后的安全路径，或 PathEscape 错误。
pub fn validate_path_within(root: &Path, target: &Path) -> Result<PathBuf, SecurityError> {
    // 规范化根目录（根必须存在且可 canonicalize）
    let canonical_root = root
        .canonicalize()
        .map_err(|e| SecurityError::PathEscape(format!("根目录无效: {}", e)))?;

    // 目标路径可能不存在，先 join 再尝试 canonicalize
    // 若目标不存在，使用父目录 canonicalize + 文件名拼接
    let absolute_target = if target.is_absolute() {
        target.to_path_buf()
    } else {
        canonical_root.join(target)
    };

    let canonical_target = match absolute_target.canonicalize() {
        Ok(p) => p,
        Err(_) => {
            // 目标可能尚不存在（写入场景），canonicalize 父目录
            let parent = absolute_target
                .parent()
                .ok_or_else(|| SecurityError::PathEscape("路径无父目录".to_string()))?;
            let file_name = absolute_target
                .file_name()
                .ok_or_else(|| SecurityError::PathEscape("路径无文件名".to_string()))?;
            let canonical_parent = parent
                .canonicalize()
                .map_err(|e| SecurityError::PathEscape(format!("父目录无效: {}", e)))?;
            canonical_parent.join(file_name)
        }
    };

    // 检查 canonical_target 是否在 canonical_root 之下
    // S-08 修复: Windows 文件系统大小写不敏感, PathBuf::starts_with 区分大小写,
    // 可能被大小写混合的路径绕过. 在 Windows 上转为小写后比较.
    #[cfg(windows)]
    {
        let root_lower = canonical_root.to_string_lossy().to_lowercase();
        let target_lower = canonical_target.to_string_lossy().to_lowercase();
        let within = target_lower == root_lower
            || target_lower
                .strip_prefix(&root_lower)
                .map(|rest| rest.starts_with('\\') || root_lower.ends_with('\\'))
                .unwrap_or(false);
        if !within {
            return Err(SecurityError::PathEscape(format!(
                "路径越界: {} 不在 {} 内",
                canonical_target.display(),
                canonical_root.display()
            )));
        }
    }
    #[cfg(not(windows))]
    {
        if !canonical_target.starts_with(&canonical_root) {
            return Err(SecurityError::PathEscape(format!(
                "路径越界: {} 不在 {} 内",
                canonical_target.display(),
                canonical_root.display()
            )));
        }
    }

    Ok(canonical_target)
}

/// 原子写入文件（写临时文件 + rename，避免崩溃导致半写入文件）
///
/// 适用于配置文件、账号存储等需要原子一致性的场景。
pub fn atomic_write(target: &Path, content: &[u8]) -> Result<(), SecurityError> {
    let parent = target
        .parent()
        .ok_or_else(|| SecurityError::Format("目标路径无父目录".to_string()))?;
    fs::create_dir_all(parent)?;

    let tmp = target.with_extension("tmp.write");
    fs::write(&tmp, content)?;
    persist_with_retry(&tmp, target)?;
    Ok(())
}

/// 文件锁守卫（基于 fs2 advisory lock）
///
/// 用于保护并发读写场景下的账号存储文件。
/// 锁在守卫 drop 时自动释放。
pub struct FileLockGuard {
    file: fs::File,
    path: PathBuf,
}

impl FileLockGuard {
    /// 获取独占锁（阻塞）
    pub fn acquire_exclusive(path: &Path) -> Result<Self, SecurityError> {
        let parent = path
            .parent()
            .ok_or_else(|| SecurityError::Format("锁路径无父目录".to_string()))?;
        fs::create_dir_all(parent)?;
        let file = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(path)?;
        file.lock_exclusive().map_err(SecurityError::Io)?;
        Ok(Self { file, path: path.to_path_buf() })
    }
}

impl Drop for FileLockGuard {
    fn drop(&mut self) {
        if let Err(e) = self.file.unlock() {
            warn!("释放文件锁失败 {:?}: {}", self.path, e);
        }
    }
}

/// 屏蔽敏感字符串（用于日志脱敏）
///
/// 保留前 prefix_keep 和后 suffix_keep 字符，中间用 * 替换。
/// 短字符串（<= prefix_keep + suffix_keep）全部替换为 "[REDACTED]"。
pub fn mask_sensitive(s: &str, prefix_keep: usize, suffix_keep: usize) -> String {
    if s.is_empty() {
        return String::new();
    }
    let len = s.chars().count();
    if len <= prefix_keep + suffix_keep {
        return "[REDACTED]".to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let prefix: String = chars.iter().take(prefix_keep).collect();
    let suffix: String = chars.iter().skip(len - suffix_keep).collect();
    let mask_len = len - prefix_keep - suffix_keep;
    format!("{}{}{}", prefix, "*".repeat(mask_len), suffix)
}

/// 屏蔽令牌（默认保留前4后4字符）
pub fn mask_token(token: &str) -> String {
    mask_sensitive(token, 4, 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encrypt_decrypt_roundtrip() {
        // 测试可能在没有主盐的环境首次运行
        let plaintext = "test_refresh_token_abc123_xyz";
        let encrypted = match encrypt_with_master_key(plaintext) {
            Ok(e) => e,
            Err(e) => {
                // 在 CI 环境可能无法访问用户目录，跳过
                eprintln!("跳过加密测试（环境限制）: {}", e);
                return;
            }
        };
        assert_ne!(encrypted, plaintext);
        let decrypted = decrypt_with_master_key(&encrypted).expect("解密失败");
        assert_eq!(plaintext, decrypted);
    }

    #[test]
    fn test_mask_sensitive() {
        assert_eq!(mask_token("abcd1234efgh"), "abcd****efgh");
        assert_eq!(mask_token("ab"), "[REDACTED]");
        assert_eq!(mask_token(""), "");
        assert_eq!(mask_token("12345678"), "[REDACTED]");
        assert_eq!(mask_token("123456789"), "1234*6789");
    }

    #[test]
    fn test_validate_path_within() {
        let root = Path::new(".");
        let safe = Path::new("safe_file.txt");
        // 文件可能不存在，但父目录存在
        assert!(validate_path_within(root, safe).is_ok());

        let evil = Path::new("../../../etc/passwd");
        assert!(validate_path_within(root, evil).is_err());
    }
}
