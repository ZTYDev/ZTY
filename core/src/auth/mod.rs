pub mod legacy_migration;
pub mod littleskin;
pub mod msa_browser;
pub mod msa_device;
pub mod token_store;
pub mod yggdrasil;
pub use token_store::{StoredAccount, AccountInfo};

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tracing::{info, error, warn};

use crate::utils::mask_token;

// ===================== 硬编码常量 =====================
pub const MSA_CLIENT_ID: &str = "337eb213-cf0d-4410-a91d-59d32e242d9c";
pub const MSA_TENANT: &str = "consumers";
pub const MSA_SCOPE: &str = "XboxLive.signin offline_access";
pub const MSA_REDIRECT_URI: &str = "https://login.microsoftonline.com/common/oauth2/nativeclient";

// Xbox / Minecraft 认证端点
pub const XBL_AUTH_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
pub const XSTS_AUTH_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
pub const MC_AUTH_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
pub const MC_ENTITLEMENTS_URL: &str = "https://api.minecraftservices.com/entitlements/mcstore";
pub const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";

// ===================== 前端交互数据结构 =====================

/// 登录方式枚举
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum LoginMethod {
    Browser,
    DeviceCode,
}

/// 认证阶段枚举
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum AuthPhase {
    Idle,
    WaitingForUserConfirm,
    Browsing,
    ExchangingToken,
    Success,
    Timeout,
    Failed,
}

/// 设备码信息（前端展示用）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCodeInfo {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u32,
    pub interval: u32,
    pub message: String,
}

/// 登录状态（前端轮询用）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthStatus {
    pub phase: AuthPhase,
    pub login_method: LoginMethod,
    pub device_code_info: Option<DeviceCodeInfo>,
    pub error_message: Option<String>,
    pub error_detail: Option<String>,
    pub account: Option<AccountInfo>,
}

/// Minecraft 完整账号信息（内部使用）
#[derive(Debug, Clone)]
pub struct MinecraftAccount {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub xbox_user_hash: String,
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
}

impl MinecraftAccount {
    pub fn to_stored(&self) -> StoredAccount {
        // Bug-047 修复: refresh_token 为 None 时存储为空字符串,
        // 但在 token_store 的 refresh 方法中需要显式校验空字符串并返回错误,
        // 避免用空字符串调用刷新接口导致失败.
        let refresh_token = self.refresh_token.clone().unwrap_or_default();
        if refresh_token.is_empty() {
            warn!("[Auth] 账号 {} 的 refresh_token 为空, 后续刷新将失败", self.username);
        }

        StoredAccount {
            username: self.username.clone(),
            uuid: self.uuid.clone(),
            access_token: self.access_token.clone(),
            refresh_token,
            xbox_user_hash: self.xbox_user_hash.clone(),
            skin_url: self.skin_url.clone(),
            cape_url: self.cape_url.clone(),
            is_selected: false,
            created_at: chrono::Utc::now().to_rfc3339(),
            last_login_at: Some(chrono::Utc::now().to_rfc3339()),
        }
    }

    pub fn to_account_info(&self) -> AccountInfo {
        let now = chrono::Utc::now();
        AccountInfo {
            username: self.username.clone(),
            uuid: self.uuid.clone(),
            xbox_user_hash: self.xbox_user_hash.clone(),
            skin_url: self.skin_url.clone(),
            cape_url: self.cape_url.clone(),
            is_selected: false,
            created_at: now.to_rfc3339(),
            last_login_at: Some(now.to_rfc3339()),
            expires_at: None,
        }
    }
}

// ===================== 全局认证状态管理 =====================

// Bug AC-09 修复: 同步的"登录锁持有"标志，可在 Drop 中无副作用释放。
// 不依赖 async runtime，保证 Drop 中锁一定释放。
static AUTH_RUNNING: AtomicBool = AtomicBool::new(false);

pub struct AuthState {
    pub is_running: bool,
    pub current_method: Option<LoginMethod>,
    pub cancel_flag: bool,
    pub device_code: Option<String>,
    pub device_code_expires_at: Option<std::time::Instant>,
    pub device_code_interval: u32,
    pub ms_refresh_token: Option<String>,
    /// 浏览器登录使用的 Webview 窗口标签，取消登录时用于关闭窗口
    pub browser_window_label: Option<String>,
}

impl AuthState {
    fn new() -> Self {
        AuthState {
            is_running: false,
            current_method: None,
            cancel_flag: false,
            device_code: None,
            device_code_expires_at: None,
            device_code_interval: 5,
            ms_refresh_token: None,
            browser_window_label: None,
        }
    }
}

lazy_static::lazy_static! {
    pub(crate) static ref AUTH_STATE: Arc<Mutex<AuthState>> = {
        Arc::new(Mutex::new(AuthState::new()))
    };
}

/// 尝试获取登录锁，若已有登录流程进行中则返回错误
///
/// Bug AC-09 修复: 核心锁状态用 AtomicBool 管理，CAS 保证只有一个登录流程能成功。
pub async fn try_acquire_auth_lock(method: LoginMethod) -> Result<(), String> {
    // CAS：只有一个登录流程能成功
    if AUTH_RUNNING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("已有登录流程正在进行中，请等待完成后再试".to_string());
    }
    let mut state = AUTH_STATE.lock().await;
    state.is_running = true;
    state.current_method = Some(method.clone());
    state.cancel_flag = false;
    state.device_code = None;
    state.device_code_expires_at = None;
    state.device_code_interval = 5;
    state.ms_refresh_token = None;
    state.browser_window_label = None;
    info!("[AuthLock] 获取登录锁成功: {:?}", method);
    Ok(())
}

/// Bug AC-09 修复: 同步释放登录锁（不依赖 async runtime，可在 Drop 中安全调用）
pub fn release_auth_lock_sync() {
    AUTH_RUNNING.store(false, Ordering::Release);
    info!("[AuthLock] 同步释放登录锁");
}

/// 释放登录锁
///
/// 注意：此处不重置 cancel_flag。
/// 原因：`invoke_command_cancel_login` 先调用 `set_cancel_flag(true)` 再调用本函数，
/// 若此处将 cancel_flag 重置为 false，正在轮询取消标志的登录流程（如 msa_browser 的
/// `wait_for_cancel_signal`）将无法检测到取消信号。cancel_flag 会在下一次
/// `try_acquire_auth_lock` 时被重置为 false，保证新登录流程从干净状态开始。
pub async fn release_auth_lock() {
    release_auth_lock_sync();
    let mut state = AUTH_STATE.lock().await;
    state.is_running = false;
    state.current_method = None;
    // 不重置 cancel_flag，让正在运行的登录流程能检测到取消信号
    state.browser_window_label = None;
    info!("[AuthLock] 释放登录锁 (cancel_flag 保持当前值: {})", state.cancel_flag);
}

// Bug A-01 修复(方案B): 使用 RAII 模式管理认证锁，防止错误路径上锁泄漏。
//
// `AuthLockGuard` 在创建时持有登录锁，在 drop 时自动释放锁。
// 通过 `disarm()` 可在成功路径上阻止 drop 释放锁（例如设备码登录阶段一成功后，
// 锁需要继续保持到轮询完成）。
//
// Bug AC-09 修复: Drop 中调用同步释放函数（不可能失败），async 状态清理作为 best-effort。
pub struct AuthLockGuard {
    armed: bool,
}

impl AuthLockGuard {
    /// 取消武装，drop 时不再释放锁（用于成功路径上需要保留锁的场景）
    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for AuthLockGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        // Bug AC-09 修复: 同步释放核心锁标志，不可能失败
        release_auth_lock_sync();
        // 异步清理其他状态字段（失败不影响锁释放）
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let _ = handle.spawn(async {
                let mut state = AUTH_STATE.lock().await;
                state.is_running = false;
                state.current_method = None;
                state.browser_window_label = None;
            });
        }
        // 无运行时上下文时其他字段会在下次 acquire 时被重置，不影响正确性
    }
}

/// Bug A-01 修复(方案B): 获取登录锁并返回 RAII 守卫。
///
/// 守卫在 drop 时自动释放锁，确保任何错误返回路径都不会泄漏锁。
/// 在成功路径上需要保留锁时，调用 `guard.disarm()`。
pub async fn try_acquire_auth_lock_guard(method: LoginMethod) -> Result<AuthLockGuard, String> {
    try_acquire_auth_lock(method).await?;
    Ok(AuthLockGuard { armed: true })
}

/// 检查是否需要取消登录
pub async fn check_cancel() -> bool {
    let state = AUTH_STATE.lock().await;
    state.cancel_flag
}

/// 设置取消标志（前端主动取消或超时）
pub async fn set_cancel_flag(cancel: bool) {
    let mut state = AUTH_STATE.lock().await;
    state.cancel_flag = cancel;
    info!("[AuthLock] 设置取消标志: {}", cancel);
}

/// 设置浏览器登录窗口标签（用于取消时关闭窗口）
pub async fn set_browser_window_label(label: Option<String>) {
    let mut state = AUTH_STATE.lock().await;
    state.browser_window_label = label;
}

/// 获取浏览器登录窗口标签
pub async fn get_browser_window_label() -> Option<String> {
    let state = AUTH_STATE.lock().await;
    state.browser_window_label.clone()
}

/// 获取当前登录方法
pub async fn get_current_method() -> Option<LoginMethod> {
    let state = AUTH_STATE.lock().await;
    state.current_method.clone()
}

// ===================== 公共 HTTP 客户端（超时30秒） =====================

pub fn create_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .expect("创建HTTP客户端失败")
}

// ===================== OAuth2 端点 URL 构建 =====================

pub fn device_code_url() -> String {
    format!("https://login.microsoftonline.com/{}/oauth2/v2.0/devicecode", MSA_TENANT)
}

pub fn token_url() -> String {
    format!("https://login.microsoftonline.com/{}/oauth2/v2.0/token", MSA_TENANT)
}

pub fn authorize_url() -> String {
    format!("https://login.microsoftonline.com/{}/oauth2/v2.0/authorize", MSA_TENANT)
}

// ===================== 公共令牌链：微软Token → Xbox → XSTS → Minecraft =====================

/// Xbox Live 认证请求体
#[derive(Debug, Clone, Serialize, Deserialize)]
struct XboxAuthRequest {
    Properties: XboxAuthProperties,
    RelyingParty: String,
    TokenType: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct XboxAuthProperties {
    AuthMethod: String,
    SiteName: String,
    RpsTicket: String,
}

/// Xbox Live 认证响应
#[derive(Debug, Clone, Serialize, Deserialize)]
struct XboxAuthResponse {
    Token: String,
    #[serde(rename = "DisplayClaims")]
    DisplayClaims: XboxDisplayClaims,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct XboxDisplayClaims {
    xui: Vec<HashMap<String, String>>,
}

/// XSTS 认证请求体
#[derive(Debug, Clone, Serialize, Deserialize)]
struct XstsAuthRequest {
    Properties: XstsAuthProperties,
    RelyingParty: String,
    TokenType: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct XstsAuthProperties {
    UserTokens: Vec<String>,
    SandboxId: String,
}

/// XSTS 错误响应
#[derive(Debug, Clone, Serialize, Deserialize)]
struct XstsErrorResponse {
    #[serde(rename = "XErr")]
    xerr: u64,
    Message: Option<String>,
    Redirect: Option<String>,
}

/// Minecraft 认证请求体
#[derive(Debug, Clone, Serialize, Deserialize)]
struct McAuthRequest {
    identityToken: String,
}

/// Minecraft 认证响应
#[derive(Debug, Clone, Serialize, Deserialize)]
struct McAuthResponse {
    username: String,
    roles: Vec<String>,
    access_token: String,
    token_type: String,
    expires_in: u64,
}

/// Minecraft 玩家资料
#[derive(Debug, Clone, Serialize, Deserialize)]
struct McProfileResponse {
    id: String,
    name: String,
    skins: Vec<McSkin>,
    capes: Vec<McCape>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct McSkin {
    id: String,
    state: String,
    url: String,
    variant: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct McCape {
    id: String,
    state: String,
    url: String,
    alias: String,
}

/// 微软令牌响应（统一格式）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsTokenResponse {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: u32,
    pub token_type: String,
}

/// 使用微软 access_token 走完 Xbox → XSTS → Minecraft 完整链
/// 返回完整的 Minecraft 账号信息
///
/// # 参数
/// * `http_client` - 复用的 HTTP 客户端
/// * `ms_access_token` - 微软 OAuth2 access_token
/// * `ms_refresh_token` - 对应的 refresh_token 用于持久化存储
pub async fn exchange_full_token_chain(
    http_client: &reqwest::Client,
    ms_access_token: &str,
    ms_refresh_token: Option<String>,
) -> Result<MinecraftAccount, String> {
    // Bug A-02 修复(方案B): 登录流程检查 cancel_flag
    exchange_full_token_chain_impl(http_client, ms_access_token, ms_refresh_token, true).await
}

/// Bug A-02 修复(方案B): 令牌链内部实现，支持取消检查开关。
///
/// `check_cancel_flag = true` 时在各阶段前检查 cancel_flag（用于登录流程）；
/// `check_cancel_flag = false` 时跳过检查（用于刷新流程，刷新不是"登录流程"，
/// 不应受 cancel_flag 影响）。
async fn exchange_full_token_chain_impl(
    http_client: &reqwest::Client,
    ms_access_token: &str,
    ms_refresh_token: Option<String>,
    check_cancel_flag: bool,
) -> Result<MinecraftAccount, String> {

    // ============= 阶段1：Xbox Live 认证 =============
    // 取消检查点：在开始 Xbox Live 认证前检查
    if check_cancel_flag && check_cancel().await {
        info!("[TokenChain] 登录已取消（阶段1前）");
        return Err("登录已取消".to_string());
    }
    info!("[TokenChain] 阶段1: Xbox Live 认证");
    let xbox_req_body = XboxAuthRequest {
        Properties: XboxAuthProperties {
            AuthMethod: "RPS".to_string(),
            SiteName: "user.auth.xboxlive.com".to_string(),
            RpsTicket: format!("d={}", ms_access_token),
        },
        RelyingParty: "http://auth.xboxlive.com".to_string(),
        TokenType: "JWT".to_string(),
    };

    let xbox_resp = http_client
        .post(XBL_AUTH_URL)
        .json(&xbox_req_body)
        .send()
        .await
        .map_err(|e| {
            error!("[TokenChain] Xbox Live 网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let xbox_status = xbox_resp.status();
    let xbox_body = xbox_resp.text().await.unwrap_or_default();
    info!("[TokenChain] Xbox Live 响应: status={}, body={}", xbox_status, redact_response(&xbox_body));

    if !xbox_status.is_success() {
        if xbox_body.contains("WhyAmIBeingRedirected") || xbox_status.as_u16() == 403 {
            error!("[TokenChain] Xbox Live 认证被拦截 (403)，可能是Azure策略限制");
            return Err("Xbox Live 认证被Azure策略拦截 (403)，请检查网络或代理设置".to_string());
        }
        return Err(format!("Xbox Live 认证失败 (HTTP {})", xbox_status));
    }

    let xbox_parsed: XboxAuthResponse = serde_json::from_str(&xbox_body)
        .map_err(|e| {
            error!("[TokenChain] Xbox Live 响应解析失败: {}", e);
            format!("Xbox Live 响应解析失败: {}", e)
        })?;

    let user_hash = xbox_parsed.DisplayClaims.xui
        .first()
        .and_then(|m| m.get("uhs"))
        .cloned()
        .unwrap_or_default();
    let xbox_token = xbox_parsed.Token;
    info!("[TokenChain] Xbox Live 认证成功, user_hash={}", user_hash);

    // ============= 阶段2：XSTS 认证 =============
    // 取消检查点：在开始 XSTS 认证前检查
    if check_cancel_flag && check_cancel().await {
        info!("[TokenChain] 登录已取消（阶段2前）");
        return Err("登录已取消".to_string());
    }
    info!("[TokenChain] 阶段2: XSTS 认证");
    let xsts_req_body = XstsAuthRequest {
        Properties: XstsAuthProperties {
            UserTokens: vec![xbox_token],
            SandboxId: "RETAIL".to_string(),
        },
        RelyingParty: "rp://api.minecraftservices.com/".to_string(),
        TokenType: "JWT".to_string(),
    };

    let xsts_resp = http_client
        .post(XSTS_AUTH_URL)
        .json(&xsts_req_body)
        .send()
        .await
        .map_err(|e| {
            error!("[TokenChain] XSTS 网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let xsts_status = xsts_resp.status();
    let xsts_body = xsts_resp.text().await.unwrap_or_default();
    info!("[TokenChain] XSTS 响应: status={}, body={}", xsts_status, redact_response(&xsts_body));

    if !xsts_status.is_success() {
        if let Ok(err) = serde_json::from_str::<XstsErrorResponse>(&xsts_body) {
            let msg = match err.xerr {
                0x8015DC03 => "该 Xbox 账号已被封禁".to_string(),
                0x8015DC09 => "该微软账号未注册 Xbox，请先前往 xbox.com 注册".to_string(),
                0x8015DC0B => "当前账号地区不支持 Minecraft，请尝试使用加速器或更换网络地区".to_string(),
                0x8015DC0E => "账号年龄不足，请修改微软账号出生日期后重试".to_string(),
                0x8015190c => "该 Xbox 账号未购买 Minecraft Java 版".to_string(),
                0x80151905 | 0x80151008 => "当前账号地区不支持 Minecraft".to_string(),
                0x80151908 => "Xbox 服务暂时不可用".to_string(),
                _ => format!("XSTS 认证失败 (错误码: 0x{:08x})", err.xerr),
            };
            error!("[TokenChain] XSTS 错误: {}", msg);
            return Err(msg);
        }
        return Err(format!("XSTS 认证失败 (HTTP {})", xsts_status));
    }

    let xsts_parsed: XboxAuthResponse = serde_json::from_str(&xsts_body)
        .map_err(|e| {
            error!("[TokenChain] XSTS 响应解析失败: {}", e);
            format!("XSTS 响应解析失败: {}", e)
        })?;

    let xsts_hash = xsts_parsed.DisplayClaims.xui
        .first()
        .and_then(|m| m.get("uhs"))
        .cloned()
        .unwrap_or_default();
    let identity_token = format!("XBL3.0 x={};{}", xsts_hash, xsts_parsed.Token);
    info!("[TokenChain] XSTS 认证成功");

    // ============= 阶段3：Minecraft 令牌交换 =============
    // 取消检查点：在开始 Minecraft 令牌交换前检查
    if check_cancel_flag && check_cancel().await {
        info!("[TokenChain] 登录已取消（阶段3前）");
        return Err("登录已取消".to_string());
    }
    info!("[TokenChain] 阶段3: Minecraft 令牌交换");
    let mc_req_body = McAuthRequest {
        identityToken: identity_token,
    };

    let mc_resp = http_client
        .post(MC_AUTH_URL)
        .json(&mc_req_body)
        .send()
        .await
        .map_err(|e| {
            error!("[TokenChain] Minecraft 认证网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let mc_status = mc_resp.status();
    let mc_body = mc_resp.text().await.unwrap_or_default();
    info!("[TokenChain] Minecraft 认证响应: status={}, body={}", mc_status, redact_response(&mc_body));

    if !mc_status.is_success() {
        if mc_status.as_u16() == 429 {
            return Err("Minecraft 认证请求过于频繁，请等待几分钟后重试".to_string());
        }
        if mc_status.as_u16() == 403 {
            return Err("Minecraft 认证被拒绝 (403)，IP 可能异常，请尝试关闭或更换 VPN/加速器节点".to_string());
        }
        if mc_body.contains("ACCOUNT_SUSPENDED") {
            return Err("该 Minecraft 账号已被封禁".to_string());
        }
        return Err(format!("Minecraft 令牌交换失败 (HTTP {})", mc_status));
    }

    let mc_parsed: McAuthResponse = serde_json::from_str(&mc_body)
        .map_err(|e| {
            error!("[TokenChain] Minecraft 响应解析失败: {}", e);
            format!("Minecraft 响应解析失败: {}", e)
        })?;

    info!("[TokenChain] Minecraft 令牌交换成功, 用户名: {}", mc_parsed.username);

    // ============= 阶段3.5：验证游戏所有权 =============
    // 取消检查点：在验证游戏所有权前检查
    if check_cancel_flag && check_cancel().await {
        info!("[TokenChain] 登录已取消（阶段3.5前）");
        return Err("登录已取消".to_string());
    }
    info!("[TokenChain] 阶段3.5: 验证游戏所有权");
    let entitlement_resp = http_client
        .get(MC_ENTITLEMENTS_URL)
        .bearer_auth(&mc_parsed.access_token)
        .send()
        .await
        .map_err(|e| {
            error!("[TokenChain] 游戏所有权验证网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let entitlement_status = entitlement_resp.status();
    let entitlement_body = entitlement_resp.text().await.unwrap_or_default();
    info!("[TokenChain] 游戏所有权响应: status={}, body={}", entitlement_status, redact_response(&entitlement_body));

    if entitlement_status.as_u16() == 429 {
        return Err("游戏所有权验证请求过于频繁，请等待几分钟后重试".to_string());
    }

    if entitlement_status.is_success() {
        #[derive(serde::Deserialize)]
        struct EntitlementsResponse {
            items: Vec<serde_json::Value>,
        }
        if let Ok(entitlement) = serde_json::from_str::<EntitlementsResponse>(&entitlement_body) {
            if entitlement.items.is_empty() {
                error!("[TokenChain] 用户未购买 Minecraft Java 版");
                return Err("该账号未购买 Minecraft Java 版，Xbox Game Pass 订阅可能已到期".to_string());
            }
            info!("[TokenChain] 游戏所有权验证通过, 拥有 {} 项权益", entitlement.items.len());
        }
    } else {
        warn!("[TokenChain] 游戏所有权验证失败 (HTTP {})，继续尝试获取资料", entitlement_status);
    }

    // ============= 阶段4：玩家资料获取 =============
    // 取消检查点：在获取玩家资料前检查
    if check_cancel_flag && check_cancel().await {
        info!("[TokenChain] 登录已取消（阶段4前）");
        return Err("登录已取消".to_string());
    }
    info!("[TokenChain] 阶段4: 获取玩家资料");
    let profile_resp = http_client
        .get(MC_PROFILE_URL)
        .bearer_auth(&mc_parsed.access_token)
        .send()
        .await
        .map_err(|e| {
            error!("[TokenChain] 玩家资料网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let profile_status = profile_resp.status();
    let profile_body = profile_resp.text().await.unwrap_or_default();
    info!("[TokenChain] 玩家资料响应: status={}, body={}", profile_status, redact_response(&profile_body));

    if profile_status.as_u16() == 404 {
        return Err("该账号没有 Minecraft Java 版角色，请先购买游戏并创建角色".to_string());
    }
    if profile_status.as_u16() == 429 {
        return Err("获取玩家资料请求过于频繁，请等待几分钟后重试".to_string());
    }
    if !profile_status.is_success() {
        return Err(format!("获取玩家资料失败 (HTTP {})", profile_status));
    }

    let profile: McProfileResponse = serde_json::from_str(&profile_body)
        .map_err(|e| {
            error!("[TokenChain] 玩家资料解析失败: {}", e);
            format!("玩家资料解析失败: {}", e)
        })?;

    info!("[TokenChain] 玩家资料: UUID={}, 名称={}", profile.id, profile.name);

    Ok(MinecraftAccount {
        username: profile.name,
        uuid: profile.id,
        access_token: mc_parsed.access_token,
        refresh_token: ms_refresh_token.clone(),
        xbox_user_hash: user_hash,
        skin_url: profile.skins.first().map(|s| s.url.clone()),
        cape_url: profile.capes.first().map(|c| c.url.clone()),
    })
}

// ===================== 刷新令牌公共逻辑 =====================

/// 使用 refresh_token 静默刷新微软 access_token，然后重新走令牌链
/// 如果刷新成功，会自动更新本地存储中的令牌
pub async fn refresh_and_reauth(
    http_client: &reqwest::Client,
    stored_account: &StoredAccount,
) -> Result<MinecraftAccount, String> {
    info!("[TokenChain] 开始静默刷新");
    let refresh_token = &stored_account.refresh_token;

    // Bug-047 修复: 显式校验 refresh_token 是否为空, 避免用空字符串调用刷新接口
    // 空字符串通常源于旧版登录流程未正确保存 refresh_token
    if refresh_token.is_empty() {
        return Err("refresh_token 为空, 无法刷新令牌 (请重新登录)".to_string());
    }

    let mut params = HashMap::new();
    params.insert("client_id", MSA_CLIENT_ID);
    params.insert("refresh_token", refresh_token);
    params.insert("grant_type", "refresh_token");
    params.insert("scope", MSA_SCOPE);

    let refresh_resp = http_client
        .post(&token_url())
        .form(&params)
        .send()
        .await
        .map_err(|e| format!("刷新令牌网络请求失败: {}", e))?;

    let refresh_status = refresh_resp.status();
    let refresh_body = refresh_resp.text().await.unwrap_or_default();
    info!("[TokenChain] 刷新令牌响应: status={}, body={}", refresh_status, redact_response(&refresh_body));

    if !refresh_status.is_success() {
        if refresh_body.contains("invalid_grant") {
            return Err("refresh_token 已失效或已被撤销".to_string());
        }
        if refresh_body.contains("invalid_client") {
            return Err("客户端认证失败".to_string());
        }
        return Err(format!("刷新令牌失败 (HTTP {})", refresh_status));
    }

    let new_ms_token: MsTokenResponse = serde_json::from_str(&refresh_body)
        .map_err(|e| format!("刷新令牌响应解析失败: {}", e))?;

    info!("[TokenChain] 刷新令牌成功, 新 access_token 有效期: {}秒", new_ms_token.expires_in);

    let new_refresh = new_ms_token.refresh_token
        .unwrap_or_else(|| refresh_token.to_string());

    // Bug A-02 修复(方案B): 刷新流程不检查 cancel_flag。
    // cancel_flag 仅对当前正在进行的登录流程生效，刷新不是"登录流程"，
    // 不应因用户取消了某次登录就阻止后续的 token 刷新。
    exchange_full_token_chain_impl(http_client, &new_ms_token.access_token, Some(new_refresh), false).await
}

// ===================== Bug A-03 修复(方案B): JWT 智能刷新 =====================

/// 解析 JWT 的过期时间戳 (exp 字段)。
///
/// JWT 格式: `header.payload.signature`，payload 是 base64url 编码的 JSON。
/// 返回 exp 字段值 (Unix 时间戳, 秒)，解析失败返回 None。
pub fn parse_jwt_exp(token: &str) -> Option<i64> {
    use base64::Engine as _;
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    // base64url 解码 payload (兼容带/不带 padding)
    let payload_bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(parts[1])
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(parts[1]))
        .ok()?;
    let payload: serde_json::Value = serde_json::from_slice(&payload_bytes).ok()?;
    payload.get("exp")?.as_i64()
}

/// 检查 access_token 是否仍然有效 (距过期超过 5 分钟)。
///
/// 返回 `true` 表示 token 仍然有效，无需刷新；
/// 返回 `false` 表示已过期、即将过期或无法解析，需要刷新。
pub fn is_token_still_valid(access_token: &str) -> bool {
    let exp = match parse_jwt_exp(access_token) {
        Some(exp) => exp,
        None => return false, // 无法解析 exp，视为无效
    };
    let now = chrono::Utc::now().timestamp();
    // 距过期时间超过 5 分钟 (300 秒)，视为有效
    exp - now > 300
}

// ===================== Bug A-07/AC-08 修复(方案B): 敏感信息脱敏 =====================

/// 遮蔽 JSON 响应中的 token/secret/password 字段值，防止日志泄露敏感信息。
///
/// Bug AC-08 修复: 优先用 serde_json 解析并递归脱敏，正则作为非 JSON 文本的兜底；
/// 正则本身也修正为支持转义字符 `(?:[^"\\]|\\.)*`。
pub fn redact_response(body: &str) -> String {
    // 优先：解析为 JSON 并递归脱敏字段名含 token/secret/password 的字符串值
    match serde_json::from_str::<serde_json::Value>(body) {
        Ok(mut value) => {
            redact_json_value(&mut value);
            serde_json::to_string(&value).unwrap_or_else(|_| body.to_string())
        }
        Err(_) => redact_with_regex(body),  // 非 JSON 文本兜底
    }
}

/// 递归脱敏 JSON 值中字段名含 token/secret/password 的字符串值
fn redact_json_value(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                let lower = key.to_lowercase();
                let is_sensitive = lower.contains("token")
                    || lower.contains("secret")
                    || lower.contains("password");
                if is_sensitive {
                    if let Some(v) = map.get_mut(&key) {
                        if v.is_string() {
                            let s = v.as_str().unwrap_or("");
                            *v = serde_json::Value::String(mask_token(s));
                        }
                    }
                } else if let Some(v) = map.get_mut(&key) {
                    redact_json_value(v);
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for v in arr {
                redact_json_value(v);
            }
        }
        _ => {}
    }
}

/// 正则兜底脱敏（支持含转义字符的 JSON 字符串值）
fn redact_with_regex(body: &str) -> String {
    use std::sync::OnceLock;
    use regex::Regex;
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        // Bug AC-08 修复: 用 (?:[^"\\]|\\.)* 正确匹配含转义字符的 JSON 字符串值
        Regex::new(r#"(?i)"([^"]*token[^"]*)"\s*:\s*"((?:[^"\\]|\\.)*)""#)
            .unwrap_or_else(|_| unreachable!("静态正则编译失败"))
    });
    re.replace_all(body, |caps: &regex::Captures| {
        let field = &caps[1];
        let value = &caps[2];
        if value.chars().count() <= 8 {
            format!(r#""{}":"[REDACTED]""#, field)
        } else {
            let prefix: String = value.chars().take(8).collect();
            format!(r#""{}":"{}***""#, field, prefix)
        }
    }).to_string()
}
