//! 微软账号 OAuth 认证流程管理器
//! 实现设备码授权 + Xbox Live + XSTS + Minecraft 认证

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

// ============ 常量定义 ============

/// 微软 OAuth 权限范围（设备码流程）
const MS_SCOPES_DEVICE: &[&str] = &[
    "XboxLive.signin offline_access",
    "service::user.auth.xboxlive.com::MBI_SSL offline_access",
];

/// 已通过 Mojang 白名单的自有客户端 ID
const MS_CLIENT_ID: &str = "337eb213-cf0d-4410-a91d-59d32e242d9c";

/// 可用的租户列表（按优先级排列）
const MS_TENANTS: &[&str] = &[
    "consumers",  // 个人微软账号
    "common",     // 通用端点
];

/// Xbox Live 认证端点
const XBL_AUTH_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";

/// XSTS 认证端点
const XSTS_AUTH_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";

/// Minecraft 认证端点
const MC_AUTH_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";

/// Minecraft 游戏所有权验证端点
const MC_ENTITLEMENTS_URL: &str = "https://api.minecraftservices.com/entitlements/mcstore";

/// Minecraft 认证端点
const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";

/// XSTS 认证错误码
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XstsErrorCode {
    /// 账号被封禁
    AccountBanned,
    /// 未注册 Xbox 账号
    XboxNotRegistered,
    /// 账号地区不支持
    CountryNotAllowed,
    /// 年龄不足
    AgeRestricted,
    /// 账号没有 Minecraft Java 版购买资格
    MissingGameEntitlements,
    /// Xbox 服务不可用
    XboxUnavailable,
    /// 未知错误
    Unknown(u64),
}

impl XstsErrorCode {
    pub fn from_code(code: u64) -> Self {
        match code {
            0x8015DC03 => XstsErrorCode::AccountBanned,
            0x8015DC09 => XstsErrorCode::XboxNotRegistered,
            0x8015DC0B => XstsErrorCode::CountryNotAllowed,
            0x8015DC0E => XstsErrorCode::AgeRestricted,
            0x8015190c => XstsErrorCode::MissingGameEntitlements,
            0x80151905 | 0x80151008 => XstsErrorCode::CountryNotAllowed,
            0x80151908 => XstsErrorCode::XboxUnavailable,
            _ => XstsErrorCode::Unknown(code),
        }
    }

    /// 获取错误的中文描述
    pub fn message(&self) -> &'static str {
        match self {
            XstsErrorCode::AccountBanned => "该 Xbox 账号已被封禁",
            XstsErrorCode::XboxNotRegistered => "该微软账号未注册 Xbox，请先前往 xbox.com 注册",
            XstsErrorCode::CountryNotAllowed => "当前地区无法使用 Minecraft（账号地区限制），请尝试使用加速器或更换网络地区",
            XstsErrorCode::AgeRestricted => "账号年龄不足，请修改微软账号出生日期后重试",
            XstsErrorCode::MissingGameEntitlements => "该 Xbox 账号未购买 Minecraft Java 版",
            XstsErrorCode::XboxUnavailable => "Xbox Live 服务暂时不可用",
            XstsErrorCode::Unknown(_) => "Xbox 认证失败",
        }
    }

    /// 是否可以重试
    pub fn is_retryable(&self) -> bool {
        matches!(self, XstsErrorCode::XboxUnavailable)
    }
}

// ============ 数据结构定义 ============

/// 设备授权响应（阶段一返回）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u32,
    pub interval: u32,
    pub message: String,
}

/// 微软令牌响应（阶段三获取）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsTokenResponse {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: u32,
    pub refresh_token: String,
    pub scope: String,
}

/// Xbox Live 认证请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XboxAuthRequest {
    pub Properties: XboxAuthProperties,
    pub RelyingParty: String,
    pub TokenType: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XboxAuthProperties {
    pub AuthMethod: String,
    pub SiteName: String,
    pub RpsTicket: String,
}

/// Xbox Live 认证响应（阶段四）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XboxAuthResponse {
    pub Token: String,
    pub DisplayClaims: XboxDisplayClaims,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XboxDisplayClaims {
    pub xui: Vec<XboxUserClaim>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XboxUserClaim {
    pub uhs: String, // Xbox User Hash (XUID)
}

/// XSTS 认证请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XstsAuthRequest {
    pub Properties: XstsAuthProperties,
    pub RelyingParty: String,
    pub TokenType: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XstsAuthProperties {
    pub UserTokens: Vec<String>,
    pub SandboxId: String,
}

/// XSTS 认证响应（阶段五）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XstsAuthResponse {
    pub Token: String,
    pub DisplayClaims: XstsDisplayClaims,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XstsDisplayClaims {
    pub xui: Vec<XstsUserClaim>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XstsUserClaim {
    pub uhs: String, // Xbox User Hash
    pub age_group: Option<String>,
    pub privileges: Option<String>,
}

/// Minecraft 认证请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McAuthRequest {
    pub identity_token: String,
    pub username: String,
}

/// Minecraft 认证响应（阶段六）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McAuthResponse {
    pub username: String,
    pub roles: Vec<String>,
    pub access_token: String,
    pub token_type: String,
    pub expires_in: u64,
}

/// Minecraft 玩家资料响应（阶段七）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McProfileResponse {
    pub id: String,        // UUID
    pub name: String,     // 游戏昵称
    pub skins: Vec<McSkin>,
    pub capes: Vec<McCape>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McSkin {
    pub id: String,
    pub state: String,
    pub url: String,
    pub variant: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McCape {
    pub id: String,
    pub state: String,
    pub url: String,
    pub alias: String,
}

/// 完整的微软账号信息（最终结果）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MicrosoftAccount {
    pub username: String,       // 游戏昵称
    pub uuid: String,          // 游戏 UUID
    pub access_token: String,   // Minecraft 访问令牌
    pub refresh_token: String, // 刷新令牌（用于静默登录）
    pub xbox_user_hash: String,// Xbox 用户哈希
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
    pub created_at: String,    // 添加时间
}

/// 登录状态枚举
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum AuthPhase {
    Idle,                      // 空闲状态
    WaitingForCode,            // 等待获取设备码
    WaitingForUserConfirm,      // 等待用户确认（轮询中）
    Success,                   // 登录成功
    Timeout,                   // 验证码超时
    Failed(String),            // 失败（带原因）
}

/// 认证进度状态（用于前端展示）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthProgress {
    pub phase: AuthPhase,
    pub user_code: Option<String>,      // 8位验证码
    pub verification_uri: Option<String>, // 验证网页
    pub expires_in: Option<u32>,        // 剩余超时秒数
    pub poll_interval: Option<u32>,     // 微软建议的动态轮询间隔（秒）
    pub message: Option<String>,        // 提示信息
    pub error_detail: Option<String>,    // 错误详情
    pub account_info: Option<MicrosoftAccount>, // 完整的账号信息
}

// ============ 认证管理器 ============

pub struct MicrosoftAuthManager {
    http_client: reqwest::Client,
    device_code: Option<String>,
    user_code: Option<String>,
    expires_at: Option<Instant>,
    poll_interval: Duration,
    is_auth_running: bool,
    pub progress: AuthProgress,
    ms_token: Option<MsTokenResponse>,
    active_client_id: String,
    active_tenant: String,
    active_scope: String,
}

impl MicrosoftAuthManager {
    pub fn new() -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            http_client,
            device_code: None,
            user_code: None,
            expires_at: None,
            poll_interval: Duration::from_secs(5),
            is_auth_running: false,
            progress: AuthProgress {
                phase: AuthPhase::Idle,
                user_code: None,
                verification_uri: None,
                expires_in: None,
                poll_interval: None,
                message: None,
                error_detail: None,
                account_info: None,
            },
            ms_token: None,
            active_client_id: MS_CLIENT_ID.to_string(),
            active_tenant: MS_TENANTS[0].to_string(),
            active_scope: MS_SCOPES_DEVICE[0].to_string(),
        }
    }

    fn device_code_url(&self) -> String {
        format!(
            "https://login.microsoftonline.com/{}/oauth2/v2.0/devicecode",
            self.active_tenant
        )
    }

    fn token_url(&self) -> String {
        format!(
            "https://login.microsoftonline.com/{}/oauth2/v2.0/token",
            self.active_tenant
        )
    }

    /// 获取当前轮询间隔（秒）
    pub fn get_poll_interval_secs(&self) -> u32 {
        self.poll_interval.as_secs() as u32
    }

    /// 检查是否正在运行登录流程
    pub fn is_auth_running(&self) -> bool {
        self.is_auth_running
    }

    /// 重置认证状态（登录完成或失败时调用）
    /// 清空设备码、令牌、进度等所有会话数据，防止过期残留污染下次登录
    pub fn reset_auth_state(&mut self) {
        self.is_auth_running = false;
        self.device_code = None;
        self.user_code = None;
        self.expires_at = None;
        self.poll_interval = Duration::from_secs(5);
        self.ms_token = None;
        // 注意：progress 的 account_info 保留，因为它是登录完成后的有效结果
        // 只有在阶段为失败/超时时才会由调用方覆盖 phase/message
    }

    /// 阶段一：发起设备授权
    /// 使用已通过 Mojang 白名单的自有 Client ID，自动尝试 tenant + scope 组合
    pub async fn start_device_flow(&mut self) -> Result<AuthProgress, String> {
        if self.is_auth_running {
            return Err("登录流程已在运行中，请勿重复点击".to_string());
        }

        info!("[阶段一] 发起设备授权...");
        self.is_auth_running = true;

        let mut last_error: Option<String> = None;

        // 使用自有 Client ID，尝试 tenant + scope 组合
        for tenant in MS_TENANTS.iter() {
            for scope in MS_SCOPES_DEVICE.iter() {
                info!("尝试配置: client_id={}, tenant={}, scope={}", MS_CLIENT_ID, tenant, scope);

                let mut params = HashMap::new();
                params.insert("client_id", MS_CLIENT_ID);
                params.insert("scope", *scope);

                let url = format!(
                    "https://login.microsoftonline.com/{}/oauth2/v2.0/devicecode",
                    tenant
                );

                let response = match self.http_client
                    .post(&url)
                    .form(&params)
                    .send()
                    .await
                {
                    Ok(r) => r,
                    Err(e) => {
                        last_error = Some(format!("网络请求失败: {}", e));
                        continue;
                    }
                };

                if !response.status().is_success() {
                    let status = response.status();
                    let body = match response.text().await {
                        Ok(b) => b,
                        Err(_) => String::new(),
                    };
                    warn!("配置失败 (tenant={}, scope={}): {} - {}", tenant, scope, status, body);

                    if body.contains("unauthorized_client") || body.contains("700016") {
                        last_error = Some("客户端应用未被授权，请检查 Client ID 配置".to_string());
                    } else if body.contains("invalid_scope") {
                        last_error = Some(format!("权限范围无效: {}", scope));
                    } else if body.contains("50059") {
                        last_error = Some("该租户不支持设备码流程".to_string());
                    } else {
                        last_error = Some(format!("设备授权请求失败: {}", status));
                    }
                    continue;
                }

                // 成功，保存当前使用的配置
                self.active_client_id = MS_CLIENT_ID.to_string();
                self.active_tenant = tenant.to_string();
                self.active_scope = scope.to_string();

                let code_resp: DeviceCodeResponse = match response.json().await {
                    Ok(r) => r,
                    Err(e) => {
                        last_error = Some(format!("响应解析失败: {}", e));
                        continue;
                    }
                };

                info!("设备授权成功! 使用配置: client_id={}, tenant={}", MS_CLIENT_ID, tenant);
                info!("用户验证码: {}", code_resp.user_code);
                info!("验证网页: {}", code_resp.verification_uri);
                info!("有效期: {}秒, 轮询间隔: {}秒", code_resp.expires_in, code_resp.interval);

                self.device_code = Some(code_resp.device_code.clone());
                self.user_code = Some(code_resp.user_code.clone());
                self.expires_at = Some(Instant::now() + Duration::from_secs(code_resp.expires_in as u64));
                self.poll_interval = Duration::from_secs(code_resp.interval as u64);

                self.progress = AuthProgress {
                    phase: AuthPhase::WaitingForUserConfirm,
                    user_code: Some(code_resp.user_code),
                    verification_uri: Some(code_resp.verification_uri),
                    expires_in: Some(code_resp.expires_in),
                    poll_interval: Some(code_resp.interval),
                    message: Some(code_resp.message),
                    error_detail: None,
                    account_info: None,
                };

                return Ok(self.progress.clone());
            }
        }

        // 所有组合都失败了
        self.is_auth_running = false;

        let err_msg = last_error.unwrap_or_else(|| "所有登录配置均不可用".to_string());

        error!("设备授权失败: {}", err_msg);
        Err(err_msg)
    }

    /// 阶段三：轮询获取微软令牌
    pub async fn poll_for_ms_token(&mut self) -> Result<MsTokenResponse, String> {
        // 检查是否已成功获取令牌且账号信息已保存
        if self.progress.phase == AuthPhase::Success && self.progress.account_info.is_some() {
            return Err("authorization_already_completed".to_string());
        }

        // 检查是否超时
        if let Some(expires_at) = self.expires_at {
            if Instant::now() >= expires_at {
                self.progress.phase = AuthPhase::Timeout;
                self.progress.error_detail = Some("验证码已超时，请重新发起登录".to_string());
                self.reset_auth_state();
                return Err("authorization_expired".to_string());
            }
        }

        info!("[阶段三] 轮询获取微软令牌...");

        // 获取设备码
        let device_code = match self.device_code.clone() {
            Some(dc) => dc,
            None => return Err("设备码不存在，请先调用 start_device_flow".to_string()),
        };

        // 构建 HTTP 请求参数
        let params = [
            ("client_id", self.active_client_id.as_str()),
            ("device_code", device_code.as_str()),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ];

        // 发送 HTTP 请求
        let response = self.http_client
            .post(&self.token_url())
            .form(&params)
            .send()
            .await
            .map_err(|e| format!("网络请求失败: {}", e))?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        // 错误码解析
        if status.as_u16() == 400 {
            if body.contains("authorization_pending") {
                self.progress.message = Some("请在浏览器中完成授权...".to_string());
                return Err("authorization_pending".to_string());
            } else if body.contains("authorization_declined") {
                self.progress.phase = AuthPhase::Failed("用户拒绝了授权".to_string());
                self.progress.error_detail = Some("用户拒绝了授权请求".to_string());
                self.reset_auth_state();
                return Err("authorization_declined".to_string());
            } else if body.contains("expired_token") {
                self.progress.phase = AuthPhase::Timeout;
                self.progress.error_detail = Some("验证码已过期".to_string());
                self.reset_auth_state();
                return Err("expired_token".to_string());
            } else {
                error!("令牌请求失败: {}", body);
                self.progress.phase = AuthPhase::Failed("令牌请求失败".to_string());
                self.progress.error_detail = Some(body.clone());
                self.reset_auth_state();
                return Err(format!("令牌请求失败: {}", body));
            }
        }

        if !status.is_success() {
            error!("令牌请求 HTTP 失败: {} - {}", status, body);
            self.progress.phase = AuthPhase::Failed(format!("HTTP错误: {}", status));
            return Err(format!("HTTP错误: {}", status));
        }

        let token_resp: MsTokenResponse = serde_json::from_str(&body)
            .map_err(|e| format!("令牌响应解析失败: {}", e))?;

        info!("成功获取微软令牌! 有效期: {}秒", token_resp.expires_in);

        // 存储令牌供后续使用
        self.ms_token = Some(token_resp.clone());

        // 标记授权成功
        self.progress.phase = AuthPhase::Success;
        self.progress.message = Some("微软认证成功，正在完成登录...".to_string());

        // 注意：后续 Xbox/XSTS/Minecraft 流程由 ms_auth_poll 调用 continue_auth_flow 执行

        Ok(token_resp)
    }

    /// 继续执行 Xbox/XSTS/Minecraft 认证流程（阶段四~七）
    pub async fn continue_auth_flow(&self, ms_token: &MsTokenResponse) -> Result<MicrosoftAccount, String> {
        info!("[阶段四] 交换 Xbox Live 凭证...");

        // 阶段四：交换 Xbox Live 凭证
        let xbox_request = XboxAuthRequest {
            Properties: XboxAuthProperties {
                AuthMethod: "RPS".to_string(),
                SiteName: "user.auth.xboxlive.com".to_string(),
                RpsTicket: format!("d={}", ms_token.access_token),
            },
            RelyingParty: "http://auth.xboxlive.com".to_string(),
            TokenType: "JWT".to_string(),
        };

        let xbox_resp = self.http_client
            .post(XBL_AUTH_URL)
            .json(&xbox_request)
            .send()
            .await
            .map_err(|e| format!("Xbox 认证请求失败: {}", e))?;

        if !xbox_resp.status().is_success() {
            let status = xbox_resp.status();
            let body = xbox_resp.text().await.unwrap_or_default();
            error!("Xbox Live 认证失败: {} - {}", status, body);
            return Err(format!("Xbox Live 认证失败: {}", status));
        }

        let xbox_result: XboxAuthResponse = xbox_resp
            .json()
            .await
            .map_err(|e| format!("Xbox 响应解析失败: {}", e))?;

        let user_hash = xbox_result.DisplayClaims.xui.first()
            .map(|c| c.uhs.clone())
            .unwrap_or_default();

        info!("Xbox Live 认证成功! 用户哈希: {}", user_hash);

        // 阶段五：交换 XSTS 凭证
        info!("[阶段五] 交换 XSTS 凭证...");

        let xsts_request = XstsAuthRequest {
            Properties: XstsAuthProperties {
                UserTokens: vec![xbox_result.Token],
                SandboxId: "RETAIL".to_string(),
            },
            RelyingParty: "rp://api.minecraftservices.com/".to_string(),
            TokenType: "JWT".to_string(),
        };

        let xsts_resp = self.http_client
            .post(XSTS_AUTH_URL)
            .json(&xsts_request)
            .send()
            .await
            .map_err(|e| format!("XSTS 认证请求失败: {}", e))?;

        let xsts_status = xsts_resp.status();
        let xsts_body = xsts_resp.text().await.unwrap_or_default();

        if !xsts_status.is_success() {
            #[derive(Deserialize)]
            struct XstsError {
                #[serde(rename = "XErr")]
                xerr: u64,
                Message: Option<String>,
            }

            if let Ok(err) = serde_json::from_str::<XstsError>(&xsts_body) {
                let xsts_err = XstsErrorCode::from_code(err.xerr);
                error!("XSTS 认证失败: {:?} - {:?}", xsts_err, err.Message);
                return Err(xsts_err.message().to_string());
            }
            error!("XSTS 认证失败: {} - {}", xsts_status, xsts_body);
            return Err(format!("XSTS 认证失败: {}", xsts_status));
        }

        let xsts_result: XstsAuthResponse = serde_json::from_str(&xsts_body)
            .map_err(|e| format!("XSTS 响应解析失败: {}", e))?;

        let identity_token = format!(
            "XBL3.0 x={};{}",
            xsts_result.DisplayClaims.xui.first()
                .map(|c| c.uhs.clone())
                .unwrap_or_default(),
            xsts_result.Token
        );

        info!("XSTS 认证成功!");

        // 阶段六：换取 Minecraft 游戏令牌
        info!("[阶段六] 换取 Minecraft 游戏令牌...");

        // Bug-033 修复: McAuthRequest.username 原本被错误赋值为 user_hash + xsts_token 拼接，
        // 这既不是合法的 Xbox userHash 也不是 access_token。根据 MC API 规范，username 字段
        // 应为 Xbox Live 返回的 userHash (uhs 值)，格式为 "uhs:<xbox_user_hash>"。
        let mc_request = McAuthRequest {
            identity_token: identity_token.clone(),
            username: format!("uhs:{}", user_hash),
        };

        let mc_resp = self.http_client
            .post(MC_AUTH_URL)
            .json(&mc_request)
            .send()
            .await
            .map_err(|e| format!("Minecraft 认证请求失败: {}", e))?;

        if !mc_resp.status().is_success() {
            let status = mc_resp.status();
            let body = mc_resp.text().await.unwrap_or_default();
            error!("Minecraft 认证失败: {} - {}", status, body);
            if status.as_u16() == 429 {
                return Err("Minecraft 认证请求过于频繁，请等待几分钟后重试".to_string());
            }
            if status.as_u16() == 403 {
                return Err("Minecraft 认证被拒绝 (403)，IP 可能异常，请尝试关闭或更换 VPN/加速器节点".to_string());
            }
            if body.contains("ACCOUNT_SUSPENDED") {
                return Err("该 Minecraft 账号已被封禁".to_string());
            }
            return Err(format!("Minecraft 认证失败: {}", status));
        }

        let mc_result: McAuthResponse = mc_resp
            .json()
            .await
            .map_err(|e| format!("Minecraft 响应解析失败: {}", e))?;

        info!("Minecraft 认证成功! 用户名: {}", mc_result.username);

        // 阶段六点五：验证游戏所有权
        info!("[阶段六点五] 验证游戏所有权...");

        let entitlement_resp = self.http_client
            .get(MC_ENTITLEMENTS_URL)
            .bearer_auth(&mc_result.access_token)
            .send()
            .await
            .map_err(|e| format!("游戏所有权验证请求失败: {}", e))?;

        let entitlement_status = entitlement_resp.status();

        if entitlement_status.as_u16() == 429 {
            return Err("游戏所有权验证请求过于频繁，请等待几分钟后重试".to_string());
        }

        if entitlement_status.is_success() {
            let entitlement_body = entitlement_resp.text().await.unwrap_or_default();
            #[derive(Deserialize)]
            struct EntitlementsResponse {
                items: Vec<serde_json::Value>,
            }
            if let Ok(entitlement) = serde_json::from_str::<EntitlementsResponse>(&entitlement_body) {
                if entitlement.items.is_empty() {
                    error!("用户未购买 Minecraft Java 版");
                    return Err("该账号未购买 Minecraft Java 版，Xbox Game Pass 订阅可能已到期".to_string());
                }
                info!("游戏所有权验证通过, 拥有 {} 项权益", entitlement.items.len());
            }
        } else {
            let body = entitlement_resp.text().await.unwrap_or_default();
            warn!("游戏所有权验证失败 (HTTP {})，继续尝试获取资料: {}", entitlement_status, body);
        }

        // 阶段七：获取玩家资料
        info!("[阶段七] 获取玩家资料...");

        let profile_resp = self.http_client
            .get(MC_PROFILE_URL)
            .bearer_auth(&mc_result.access_token)
            .send()
            .await
            .map_err(|e| format!("获取玩家资料请求失败: {}", e))?;

        if profile_resp.status() == reqwest::StatusCode::NOT_FOUND {
            warn!("玩家资料不存在 (404)");
            return Err("该账号没有 Minecraft Java 版角色".to_string());
        }

        if profile_resp.status().as_u16() == 429 {
            return Err("获取玩家资料请求过于频繁，请等待几分钟后重试".to_string());
        }

        if !profile_resp.status().is_success() {
            let status = profile_resp.status();
            let body = profile_resp.text().await.unwrap_or_default();
            error!("获取玩家资料失败: {} - {}", status, body);
            return Err(format!("获取玩家资料失败: {}", status));
        }

        let profile: McProfileResponse = profile_resp
            .json()
            .await
            .map_err(|e| format!("玩家资料解析失败: {}", e))?;

        info!("玩家资料获取成功! ID: {}, 名称: {}", profile.id, profile.name);

        // 构造完整的账号信息
        let account = MicrosoftAccount {
            username: profile.name,
            uuid: profile.id,
            access_token: mc_result.access_token,
            refresh_token: ms_token.refresh_token.clone(),
            xbox_user_hash: user_hash,
            skin_url: profile.skins.first().map(|s| s.url.clone()),
            cape_url: profile.capes.first().map(|c| c.url.clone()),
            created_at: chrono::Utc::now().to_rfc3339(),
        };

        Ok(account)
    }

    /// 阶段四：交换 Xbox Live 凭证
    pub async fn exchange_for_xbox_token(&self, ms_access_token: &str) -> Result<(String, String), String> {
        info!("[阶段四] 交换 Xbox Live 凭证...");

        let request = XboxAuthRequest {
            Properties: XboxAuthProperties {
                AuthMethod: "RPS".to_string(),
                SiteName: "user.auth.xboxlive.com".to_string(),
                RpsTicket: format!("d={}", ms_access_token),
            },
            RelyingParty: "http://auth.xboxlive.com".to_string(),
            TokenType: "JWT".to_string(),
        };

        let response = self.http_client
            .post(XBL_AUTH_URL)
            .json(&request)
            .send()
            .await
            .map_err(|e| format!("Xbox 认证请求失败: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            error!("Xbox Live 认证失败: {} - {}", status, body);
            return Err(format!("Xbox Live 认证失败: {}", status));
        }

        let xbl_resp: XboxAuthResponse = response
            .json()
            .await
            .map_err(|e| format!("Xbox 响应解析失败: {}", e))?;

        let user_hash = xbl_resp.DisplayClaims.xui.first()
            .map(|c| c.uhs.clone())
            .unwrap_or_default();

        info!("Xbox Live 认证成功! 用户哈希: {}", user_hash);

        Ok((xbl_resp.Token, user_hash))
    }

    /// 阶段五：交换 XSTS 凭证
    pub async fn exchange_for_xsts_token(&self, xbox_token: &str) -> Result<String, String> {
        info!("[阶段五] 交换 XSTS 凭证...");

        let request = XstsAuthRequest {
            Properties: XstsAuthProperties {
                UserTokens: vec![xbox_token.to_string()],
                SandboxId: "RETAIL".to_string(),
            },
            RelyingParty: "rp://api.minecraftservices.com/".to_string(),
            TokenType: "JWT".to_string(),
        };

        let response = self.http_client
            .post(XSTS_AUTH_URL)
            .json(&request)
            .send()
            .await
            .map_err(|e| format!("XSTS 认证请求失败: {}", e))?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        if !status.is_success() {
            // 解析错误信息
            #[derive(Deserialize)]
            struct XstsError {
                #[serde(rename = "XErr")]
                xerr: u64,
                Message: Option<String>,
            }
            
            if let Ok(err) = serde_json::from_str::<XstsError>(&body) {
                match err.xerr {
                    0x8015190c => {
                        error!("XSTS 认证失败: 账号未购买 Minecraft");
                        return Err("该 Xbox 账号未购买 Minecraft Java 版".to_string());
                    }
                    0x80151905 | 0x80151008 => {
                        error!("XSTS 认证失败: 地区不可用");
                        return Err("当前地区无法使用 Minecraft".to_string());
                    }
                    _ => {
                        error!("XSTS 认证失败: {} - {:?}", err.xerr, err.Message);
                        return Err(format!("XSTS 认证失败 (0x{:08x})", err.xerr));
                    }
                }
            }
            error!("XSTS 认证失败: {} - {}", status, body);
            return Err(format!("XSTS 认证失败: {}", status));
        }

        let xsts_resp: XstsAuthResponse = serde_json::from_str(&body)
            .map_err(|e| format!("XSTS 响应解析失败: {}", e))?;

        let user_hash = xsts_resp.DisplayClaims.xui.first()
            .map(|c| c.uhs.clone())
            .unwrap_or_default();

        info!("XSTS 认证成功!");

        // 构造 Minecraft identity token
        let identity_token = format!("XBL3.0 x={};{}", user_hash, xsts_resp.Token);

        Ok(identity_token)
    }

    /// 阶段六：换取 Minecraft 游戏令牌
    pub async fn exchange_for_minecraft_token(&self, identity_token: &str, username: &str) -> Result<String, String> {
        info!("[阶段六] 换取 Minecraft 游戏令牌...");

        let request = McAuthRequest {
            identity_token: identity_token.to_string(),
            username: username.to_string(),
        };

        let response = self.http_client
            .post(MC_AUTH_URL)
            .json(&request)
            .send()
            .await
            .map_err(|e| format!("Minecraft 认证请求失败: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            error!("Minecraft 认证失败: {} - {}", status, body);
            if status.as_u16() == 429 {
                return Err("Minecraft 认证请求过于频繁，请等待几分钟后重试".to_string());
            }
            if status.as_u16() == 403 {
                return Err("Minecraft 认证被拒绝 (403)，IP 可能异常，请尝试关闭或更换 VPN/加速器节点".to_string());
            }
            if body.contains("ACCOUNT_SUSPENDED") {
                return Err("该 Minecraft 账号已被封禁".to_string());
            }
            return Err(format!("Minecraft 认证失败: {}", status));
        }

        let mc_resp: McAuthResponse = response
            .json()
            .await
            .map_err(|e| format!("Minecraft 响应解析失败: {}", e))?;

        info!("Minecraft 认证成功! 用户名: {}", mc_resp.username);

        Ok(mc_resp.access_token)
    }

    /// 阶段七：获取玩家资料
    pub async fn fetch_minecraft_profile(&self, access_token: &str) -> Result<McProfileResponse, String> {
        info!("[阶段七] 获取玩家资料...");

        // Bug-074 修复: 复用 self.http_client 而非新建 Client,
        // 保留超时配置 (30s) 和连接池复用, 避免每次请求重新建立 TLS 握手.
        let response = self.http_client
            .get(MC_PROFILE_URL)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| format!("获取玩家资料请求失败: {}", e))?;

        let status = response.status();
        
        if status.as_u16() == 404 {
            // 没有角色（未购买游戏或未创建角色）
            warn!("玩家资料不存在 (404)");
            return Err("该账号没有 Minecraft Java 版角色".to_string());
        }

        if status.as_u16() == 429 {
            return Err("获取玩家资料请求过于频繁，请等待几分钟后重试".to_string());
        }

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            error!("获取玩家资料失败: {} - {}", status, body);
            return Err(format!("获取玩家资料失败: {}", status));
        }

        let profile: McProfileResponse = response
            .json()
            .await
            .map_err(|e| format!("玩家资料解析失败: {}", e))?;

        info!("玩家资料获取成功! ID: {}, 名称: {}", profile.id, profile.name);

        Ok(profile)
    }

    /// 获取当前进度状态
    pub fn get_progress(&self) -> AuthProgress {
        // 如果有过期时间，更新剩余秒数
        let mut progress = self.progress.clone();
        if let (Some(expires_at), AuthPhase::WaitingForUserConfirm) = (&self.expires_at, &self.progress.phase) {
            let remaining = expires_at.saturating_duration_since(Instant::now());
            progress.expires_in = Some(remaining.as_secs() as u32);
        }
        progress
    }

    /// 获取存储的微软令牌
    pub fn get_ms_token(&self) -> Option<MsTokenResponse> {
        self.ms_token.clone()
    }

    /// 设置微软令牌
    pub fn set_ms_token(&mut self, token: MsTokenResponse) {
        self.ms_token = Some(token);
    }

    /// 获取账号信息
    pub fn get_account_info(&self) -> Option<MicrosoftAccount> {
        self.progress.account_info.clone()
    }

    /// 使用刷新令牌获取新的访问令牌（阶段八：静默登录）
    pub async fn refresh_access_token(&self, refresh_token: &str) -> Result<MsTokenResponse, String> {
        info!("[阶段八] 使用刷新令牌获取新令牌...");

        let mut params = HashMap::new();
        params.insert("client_id", self.active_client_id.as_str());
        params.insert("refresh_token", refresh_token);
        params.insert("grant_type", "refresh_token");
        params.insert("scope", self.active_scope.as_str());

        let response = self.http_client
            .post(&self.token_url())
            .form(&params)
            .send()
            .await
            .map_err(|e| format!("网络请求失败: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            error!("刷新令牌失败: {} - {}", status, body);

            // 微软 OAuth 返回 invalid_grant 表示令牌已被撤销/过期
            if body.contains("invalid_grant") {
                return Err("refresh_token 已失效或被撤销".to_string());
            }
            if body.contains("invalid_client") {
                return Err("客户端认证失败".to_string());
            }

            return Err(format!("刷新令牌失败: {}", status));
        }

        let token_resp: MsTokenResponse = response
            .json()
            .await
            .map_err(|e| format!("刷新令牌响应解析失败: {}", e))?;

        info!("刷新令牌成功!");

        Ok(token_resp)
    }
}

impl Default for MicrosoftAuthManager {
    fn default() -> Self {
        Self::new()
    }
}
