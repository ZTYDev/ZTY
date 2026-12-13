//! 设备认证模块
//! 使用 Ed25519 密钥对进行设备身份验证
//! 挑战-响应认证防止伪造

use std::path::PathBuf;

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use base64::Engine;

use crate::utils::security::{encrypt_with_master_key, decrypt_with_master_key, atomic_write};

/// 设备密钥文件名
const DEVICE_KEY_FILE: &str = "device_key.bin";

/// 设备 ID 长度（公钥 SHA-256 哈希前 8 字节，16 个十六进制字符）
const DEVICE_ID_LEN: usize = 16;

// ======================== 密钥对管理 ========================

/// 设备密钥对
#[derive(Debug)]
pub struct DeviceKeypair {
    /// 签名密钥（私钥）
    signing_key: SigningKey,
}

impl DeviceKeypair {
    /// 生成新的密钥对
    pub fn generate() -> Self {
        let mut csprng = OsRng;
        let signing_key = SigningKey::generate(&mut csprng);
        Self { signing_key }
    }

    /// 从字节加载密钥对
    pub fn from_bytes(bytes: &[u8; 32]) -> anyhow::Result<Self> {
        let signing_key = SigningKey::from_bytes(bytes);
        Ok(Self { signing_key })
    }

    /// 导出私钥字节
    pub fn to_bytes(&self) -> [u8; 32] {
        self.signing_key.to_bytes()
    }

    /// 获取验证密钥（公钥）
    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing_key.verifying_key()
    }

    /// 获取设备 ID（公钥 SHA-256 前 8 字节的十六进制）
    pub fn device_id(&self) -> String {
        device_id_from_public(&self.verifying_key())
    }

    /// 对挑战签名
    pub fn sign_challenge(&self, challenge: &[u8]) -> Signature {
        self.signing_key.sign(challenge)
    }
}

/// 从公钥计算设备 ID
pub fn device_id_from_public(public: &VerifyingKey) -> String {
    let pub_bytes = public.to_bytes();
    let mut hasher = Sha256::new();
    hasher.update(&pub_bytes);
    let hash = hasher.finalize();
    hex::encode(&hash[..8])
}

/// 验证挑战签名
pub fn verify_challenge(
    public: &VerifyingKey,
    challenge: &[u8],
    signature: &Signature,
) -> bool {
    public.verify(challenge, signature).is_ok()
}

// ======================== 密钥持久化 ========================

/// 获取密钥文件路径
fn get_key_file_path() -> PathBuf {
    let base = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("ZestToYou").join(DEVICE_KEY_FILE)
}

/// 加载或生成设备密钥对
///
/// Bug-049 修复：私钥不再明文存储。
/// - 新密钥：使用机器绑定主密钥 AES-256-GCM 加密后原子写入
/// - 旧密钥（32 字节明文）：自动读取、加密升级、重新写入
/// - 加密失败时返回错误，绝不写入明文
pub fn load_or_generate_keypair() -> anyhow::Result<DeviceKeypair> {
    let key_path = get_key_file_path();

    if key_path.exists() {
        let bytes = std::fs::read(&key_path)?;

        // 兼容旧版明文格式（恰好 32 字节）：自动升级为加密存储
        if bytes.len() == 32 {
            tracing::warn!("检测到旧版明文设备密钥，正在升级为加密存储");
            let mut key_bytes = [0u8; 32];
            key_bytes.copy_from_slice(&bytes);
            let keypair = DeviceKeypair::from_bytes(&key_bytes)?;
            // 重新以加密格式保存
            save_keypair(&keypair)?;
            tracing::info!("设备密钥已升级为加密存储，设备 ID: {}", keypair.device_id());
            return Ok(keypair);
        }

        // 新版加密格式：AES-256-GCM(Base64(私钥字节))
        let encrypted_str = String::from_utf8(bytes)
            .map_err(|e| anyhow::anyhow!("密钥文件编码无效: {}", e))?;
        let plaintext = decrypt_with_master_key(&encrypted_str)
            .map_err(|e| anyhow::anyhow!("设备密钥解密失败: {}", e))?;

        // Base64 解码回原始 32 字节私钥
        let key_bytes_vec = base64::engine::general_purpose::STANDARD
            .decode(plaintext.as_bytes())
            .map_err(|e| anyhow::anyhow!("私钥 Base64 解码失败: {}", e))?;
        let key_bytes: [u8; 32] = key_bytes_vec
            .try_into()
            .map_err(|_| anyhow::anyhow!("解密后的密钥长度非 32 字节"))?;

        let keypair = DeviceKeypair::from_bytes(&key_bytes)?;
        tracing::info!("已加载加密设备密钥，设备 ID: {}", keypair.device_id());
        Ok(keypair)
    } else {
        // 生成新密钥
        let keypair = DeviceKeypair::generate();
        save_keypair(&keypair)?;
        tracing::info!("已生成新设备密钥（加密存储），设备 ID: {}", keypair.device_id());
        Ok(keypair)
    }
}

/// 保存密钥对到文件（加密存储）
///
/// Bug-049 修复：使用机器绑定主密钥 AES-256-GCM 加密私钥字节，
/// 通过 atomic_write 原子写入，避免崩溃导致半写入文件。
/// 私钥原始字节先 Base64 编码再加密（避免非 UTF-8 字节损坏）。
fn save_keypair(keypair: &DeviceKeypair) -> anyhow::Result<()> {
    let key_path = get_key_file_path();

    // 确保目录存在
    if let Some(parent) = key_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    // 私钥字节 → Base64 字符串 → AES-256-GCM 加密（机器绑定）
    let plaintext = base64::engine::general_purpose::STANDARD.encode(keypair.to_bytes());
    let encrypted = encrypt_with_master_key(&plaintext)
        .map_err(|e| anyhow::anyhow!("设备密钥加密失败: {}", e))?;

    // 原子写入
    atomic_write(&key_path, encrypted.as_bytes())
        .map_err(|e| anyhow::anyhow!("设备密钥写入失败: {}", e))?;

    Ok(())
}

// ======================== 挑战-响应认证 ========================

/// 认证挑战消息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthChallenge {
    /// 随机 32 字节挑战（base64 编码）
    pub challenge_b64: String,
    /// 挑战创建时间戳
    pub timestamp: u64,
}

/// 认证响应消息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    /// 签名（base64 编码）
    pub signature_b64: String,
    /// 公钥（base64 编码）
    pub public_key_b64: String,
    /// 设备 ID
    pub device_id: String,
}

/// 生成随机挑战
pub fn generate_challenge() -> [u8; 32] {
    let mut challenge = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut challenge);
    challenge
}

/// 创建认证挑战消息
pub fn create_auth_challenge() -> AuthChallenge {
    let challenge = generate_challenge();
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    AuthChallenge {
        challenge_b64: base64::engine::general_purpose::STANDARD.encode(challenge),
        timestamp,
    }
}

/// 对挑战创建签名响应
///
/// Bug-050 修复：challenge 解码失败时返回错误，而非静默对空 Vec 签名。
/// 旧逻辑 `unwrap_or_default()` 在 challenge 无效时会对空字节签名，
/// 导致验证方收到对空数据的合法签名，认证逻辑混乱。
pub fn sign_auth_challenge(
    keypair: &DeviceKeypair,
    challenge: &AuthChallenge,
) -> anyhow::Result<AuthResponse> {
    let challenge_bytes = base64::engine::general_purpose::STANDARD
        .decode(&challenge.challenge_b64)
        .map_err(|e| anyhow::anyhow!("挑战解码失败: {}", e))?;

    // 校验挑战长度（必须为 32 字节，防止空数据或截断数据）
    if challenge_bytes.len() != 32 {
        return Err(anyhow::anyhow!(
            "挑战长度异常: 期望 32 字节, 实际 {} 字节",
            challenge_bytes.len()
        ));
    }

    let signature = keypair.sign_challenge(&challenge_bytes);
    let public_key = keypair.verifying_key();

    Ok(AuthResponse {
        signature_b64: base64::engine::general_purpose::STANDARD.encode(signature.to_bytes()),
        public_key_b64: base64::engine::general_purpose::STANDARD.encode(public_key.to_bytes()),
        device_id: keypair.device_id(),
    })
}

/// 验证认证响应
pub fn verify_auth_response(
    challenge: &AuthChallenge,
    response: &AuthResponse,
) -> anyhow::Result<bool> {
    // Bug-048 修复：验证挑战时间戳，防止重放攻击
    // 拒绝超过 5 分钟（300 秒）的旧挑战
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let challenge_age = now.saturating_sub(challenge.timestamp);
    if challenge_age > 300 {
        return Err(anyhow::anyhow!(
            "挑战已过期（年龄: {} 秒，超过 300 秒限制），可能存在重放攻击风险",
            challenge_age
        ));
    }
    // NP-14 修复: 拒绝未来时间戳 (允许 60 秒时钟偏差), 防止攻击者设置未来时间戳绕过过期检查
    if challenge.timestamp > now + 60 {
        return Err(anyhow::anyhow!(
            "挑战时间戳在未来（超前 {} 秒），可能存在篡改或时钟偏差",
            challenge.timestamp.saturating_sub(now)
        ));
    }

    let challenge_bytes = base64::engine::general_purpose::STANDARD
        .decode(&challenge.challenge_b64)
        .map_err(|e| anyhow::anyhow!("挑战解码失败: {}", e))?;

    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(&response.signature_b64)
        .map_err(|e| anyhow::anyhow!("签名解码失败: {}", e))?;

    let pub_bytes = base64::engine::general_purpose::STANDARD
        .decode(&response.public_key_b64)
        .map_err(|e| anyhow::anyhow!("公钥解码失败: {}", e))?;

    let signature = Signature::from_slice(&sig_bytes)
        .map_err(|e| anyhow::anyhow!("签名解析失败: {}", e))?;

    let public_key = VerifyingKey::from_bytes(
        pub_bytes.as_slice().try_into().map_err(|_| anyhow::anyhow!("公钥长度错误"))?
    ).map_err(|e| anyhow::anyhow!("公钥解析失败: {}", e))?;

    // 验证设备 ID
    let expected_id = device_id_from_public(&public_key);
    if expected_id != response.device_id {
        return Ok(false);
    }

    // 验证签名
    Ok(verify_challenge(&public_key, &challenge_bytes, &signature))
}
