//! LittleSkin OAuth 2.0 授权代码流
//!
//! 严格遵循 LittleSkin 官方文档:
//! https://manual.littlesk.in/advanced/oauth2/authorization-code-grant
//!
//! 流程:
//! 1. 构建授权 URL, 引导用户在浏览器中访问
//! 2. 用户在 LittleSkin 授权后, 浏览器重定向到 http://127.0.0.1/callback?code=xxx
//! 3. 自动模式: 启动本地 HTTP 服务器监听回调端口, 自动捕获授权码
//! 4. 手动兜底: 用户从浏览器地址栏复制授权码
//! 5. 用授权码兑换 OAuth 访问令牌
//! 6. 用 OAuth 令牌获取用户的 Yggdrasil 档案
//! 7. 创建 Minecraft 令牌 (Yggdrasil access_token + client_token)
//! 8. 保存账号到本地存储

use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::{info, warn, error};

// ===================== OAuth 常量 =====================

/// 客户端 ID (LittleSkin 注册)
pub const CLIENT_ID: &str = "1475";
/// 客户端 Secret (LittleSkin 注册)
pub const CLIENT_SECRET: &str = "7fOyrHefszv3MNLjSjqCFsfqHX7CNOrGpdWT1Dx6";
/// 回调 URL (必须与 LittleSkin 注册的一致)
pub const REDIRECT_URI: &str = "http://127.0.0.1/callback";
/// LittleSkin 基础 URL
pub const AUTH_BASE: &str = "https://littleskin.cn";
/// LittleSkin Yggdrasil API 根地址 (皮肤资料/令牌接口均位于此路径下)
pub const API_BASE: &str = "https://littleskin.cn/api/yggdrasil";
/// 回调超时时间 (秒)
pub const CALLBACK_TIMEOUT_SECS: u64 = 120;

/// LittleSkin OAuth 应用配置 (可由设置页覆盖, 便于用户使用自己注册的 OAuth 应用)
#[derive(Debug, Clone)]
pub struct OAuthClientConfig {
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
}

impl Default for OAuthClientConfig {
    fn default() -> Self {
        Self {
            client_id: CLIENT_ID.to_string(),
            client_secret: CLIENT_SECRET.to_string(),
            redirect_uri: REDIRECT_URI.to_string(),
        }
    }
}

impl OAuthClientConfig {
    /// 从皮肤站设置读取; 留空字段使用内置默认值
    pub fn from_config(skin: &crate::models::SkinConfig) -> Self {
        let defaults = Self::default();
        let pick = |value: &str, fallback: &str| {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                fallback.to_string()
            } else {
                trimmed.to_string()
            }
        };
        Self {
            client_id: pick(&skin.littleskin_client_id, &defaults.client_id),
            client_secret: pick(&skin.littleskin_client_secret, &defaults.client_secret),
            redirect_uri: pick(&skin.littleskin_redirect_uri, &defaults.redirect_uri),
        }
    }

    /// 从回调地址解析本地监听端口 (默认 80)
    pub fn callback_port(&self) -> u16 {
        url::Url::parse(&self.redirect_uri)
            .ok()
            .and_then(|u| u.port_or_known_default())
            .unwrap_or(80)
    }
}

// ===================== 请求/响应数据结构 =====================

/// OAuth 令牌响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthTokenResponse {
    pub token_type: String,
    pub expires_in: u64,
    pub access_token: String,
    pub refresh_token: String,
}

/// Yggdrasil 玩家档案 (从 OAuth API 获取)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub properties: Vec<YggProfileProperty>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggProfileProperty {
    pub name: String,
    pub value: String,
}

/// Minecraft 令牌响应 (Yggdrasil 兼容)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinecraftTokenResponse {
    #[serde(rename = "accessToken")]
    pub access_token: String,
    #[serde(rename = "clientToken")]
    pub client_token: String,
    #[serde(rename = "selectedProfile")]
    pub selected_profile: YggProfileInfo,
    #[serde(rename = "availableProfiles")]
    pub available_profiles: Vec<YggProfileInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggProfileInfo {
    pub id: String,
    pub name: String,
}

/// LittleSkin 用户信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub nickname: Option<String>,
    #[serde(default)]
    pub avatar: Option<u32>,
    #[serde(default)]
    pub score: Option<u32>,
    #[serde(default)]
    pub verified: Option<bool>,
}

// ===================== URL 构建 =====================

/// 构建 OAuth 授权 URL
///
/// scope 包含:
/// - User.Read: 读取用户基本信息
/// - Yggdrasil.PlayerProfiles.Read: 获取用户的所有 Yggdrasil 档案
/// - Yggdrasil.MinecraftToken.Create: 创建 Minecraft 令牌
pub fn build_authorize_url(config: &OAuthClientConfig, state: &str) -> String {
    let scopes = urlencoding::encode(
        "User.Read Yggdrasil.PlayerProfiles.Read Yggdrasil.MinecraftToken.Create"
    );
    let redirect = urlencoding::encode(&config.redirect_uri);
    format!(
        "{}/oauth/authorize?client_id={}&redirect_uri={}&response_type=code&scope={}&state={}",
        AUTH_BASE, config.client_id, redirect, scopes, state
    )
}

// ===================== OAuth 令牌操作 =====================

/// 用授权码兑换 OAuth 访问令牌 (POST /oauth/token)
pub async fn exchange_code(
    http_client: &reqwest::Client,
    config: &OAuthClientConfig,
    code: &str,
) -> Result<OAuthTokenResponse, String> {
    let url = format!("{}/oauth/token", AUTH_BASE);
    info!("[LittleSkin] 兑换授权码: POST {}", url);

    let params = [
        ("grant_type", "authorization_code"),
        ("client_id", config.client_id.as_str()),
        ("client_secret", config.client_secret.as_str()),
        ("redirect_uri", config.redirect_uri.as_str()),
        ("code", code),
    ];

    let resp = http_client
        .post(&url)
        .header("Accept", "application/json")
        .form(&params)
        .send()
        .await
        .map_err(|e| {
            error!("[LittleSkin] 兑换授权码网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    info!("[LittleSkin] 兑换授权码响应: status={}", status);

    if !status.is_success() {
        if let Ok(err) = serde_json::from_str::<serde_json::Value>(&body) {
            let error_type = err.get("error").and_then(|v| v.as_str()).unwrap_or("");
            let desc = err.get("error_description").and_then(|v| v.as_str()).unwrap_or("");
            return Err(format!("OAuth 授权失败: {} ({})", desc, error_type));
        }
        return Err(format!("OAuth 授权失败 (HTTP {})", status.as_u16()));
    }

    let token: OAuthTokenResponse = serde_json::from_str(&body)
        .map_err(|e| format!("令牌响应解析失败: {}", e))?;

    info!("[LittleSkin] 兑换授权码成功, access_token 有效期: {}秒", token.expires_in);
    Ok(token)
}

/// 刷新 OAuth 访问令牌 (POST /oauth/token, grant_type=refresh_token)
pub async fn refresh_oauth_token(
    http_client: &reqwest::Client,
    config: &OAuthClientConfig,
    refresh_token: &str,
) -> Result<OAuthTokenResponse, String> {
    let url = format!("{}/oauth/token", AUTH_BASE);
    info!("[LittleSkin] 刷新 OAuth 令牌");

    let params = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", config.client_id.as_str()),
        ("client_secret", config.client_secret.as_str()),
    ];

    let resp = http_client
        .post(&url)
        .header("Accept", "application/json")
        .form(&params)
        .send()
        .await
        .map_err(|e| {
            error!("[LittleSkin] 刷新令牌网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();

    if !status.is_success() {
        if let Ok(err) = serde_json::from_str::<serde_json::Value>(&body) {
            let error_type = err.get("error").and_then(|v| v.as_str()).unwrap_or("");
            let desc = err.get("error_description").and_then(|v| v.as_str()).unwrap_or("");
            return Err(format!("OAuth 刷新失败: {} ({})", desc, error_type));
        }
        return Err(format!("OAuth 刷新失败 (HTTP {})", status.as_u16()));
    }

    let token: OAuthTokenResponse = serde_json::from_str(&body)
        .map_err(|e| format!("刷新响应解析失败: {}", e))?;

    info!("[LittleSkin] 刷新令牌成功, 新 access_token 有效期: {}秒", token.expires_in);
    Ok(token)
}

// ===================== API 请求 =====================

/// 获取用户信息 (GET /api/user)
pub async fn get_user_info(
    http_client: &reqwest::Client,
    access_token: &str,
) -> Result<serde_json::Value, String> {
    let url = format!("{}/api/user", AUTH_BASE);
    info!("[LittleSkin] 获取用户信息");

    let resp = http_client
        .get(&url)
        .header("Accept", "application/json")
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| {
            error!("[LittleSkin] 获取用户信息网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();

    if !status.is_success() {
        return Err(format!("获取用户信息失败 (HTTP {})", status.as_u16()));
    }

    serde_json::from_str(&body)
        .map_err(|e| format!("用户信息解析失败: {}", e))
}

/// 获取用户名下所有角色的 Yggdrasil 档案
/// (GET /api/yggdrasil/sessionserver/session/minecraft/profile)
pub async fn get_yggdrasil_profiles(
    http_client: &reqwest::Client,
    access_token: &str,
) -> Result<Vec<YggProfile>, String> {
    let url = format!("{}/api/yggdrasil/sessionserver/session/minecraft/profile", AUTH_BASE);
    info!("[LittleSkin] 获取 Yggdrasil 档案列表");

    let resp = http_client
        .get(&url)
        .header("Accept", "application/json")
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| {
            error!("[LittleSkin] 获取 Yggdrasil 档案网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    info!("[LittleSkin] Yggdrasil 档案响应: status={}", status);

    if !status.is_success() {
        if status.as_u16() == 403 {
            return Err("权限不足: 未申请 Yggdrasil.PlayerProfiles.Read 权限".to_string());
        }
        return Err(format!("获取 Yggdrasil 档案失败 (HTTP {})", status.as_u16()));
    }

    let profiles: Vec<YggProfile> = serde_json::from_str(&body)
        .map_err(|e| format!("Yggdrasil 档案解析失败: {}", e))?;

    info!("[LittleSkin] 获取到 {} 个角色", profiles.len());
    Ok(profiles)
}

/// 创建 Minecraft 令牌 (POST /api/yggdrasil/authserver/oauth)
pub async fn create_minecraft_token(
    http_client: &reqwest::Client,
    access_token: &str,
    uuid: &str,
) -> Result<MinecraftTokenResponse, String> {
    let url = format!("{}/api/yggdrasil/authserver/oauth", AUTH_BASE);
    info!("[LittleSkin] 创建 Minecraft 令牌: uuid={}", uuid);

    let body = serde_json::json!({ "uuid": uuid });

    let resp = http_client
        .post(&url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .bearer_auth(access_token)
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            error!("[LittleSkin] 创建 Minecraft 令牌网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let status = resp.status();
    let resp_body = resp.text().await.unwrap_or_default();
    info!("[LittleSkin] 创建 Minecraft 令牌响应: status={}", status);

    if !status.is_success() {
        if status.as_u16() == 403 {
            return Err("权限不足: 未申请 Yggdrasil.MinecraftToken.Create 权限".to_string());
        }
        // 尝试解析 Yggdrasil 标准错误
        if let Ok(err) = serde_json::from_str::<serde_json::Value>(&resp_body) {
            let error_field = err.get("error").and_then(|v| v.as_str()).unwrap_or("");
            let msg = err.get("errorMessage").and_then(|v| v.as_str()).unwrap_or("");
            return Err(format!("创建 Minecraft 令牌失败: {} ({})", msg, error_field));
        }
        return Err(format!("创建 Minecraft 令牌失败 (HTTP {})", status.as_u16()));
    }

    let mc_token: MinecraftTokenResponse = serde_json::from_str(&resp_body)
        .map_err(|e| format!("Minecraft 令牌响应解析失败: {}", e))?;

    info!(
        "[LittleSkin] Minecraft 令牌创建成功: 角色={} (access={})",
        mc_token.selected_profile.name,
        crate::utils::mask_token(&mc_token.access_token)
    );
    Ok(mc_token)
}

// ===================== 本地回调服务器 =====================

/// 启动本地 HTTP 服务器监听 OAuth 回调
///
/// 绑定到 127.0.0.1:80, 仅在本地回环地址监听。
/// 返回 (TcpListener, state_token), state_token 用于 CSRF 防护。
pub async fn start_local_server(
    config: &OAuthClientConfig,
) -> Result<(tokio::net::TcpListener, String), String> {
    let state = uuid::Uuid::new_v4().to_string();

    let port = config.callback_port();
    info!("[LittleSkin] 启动本地回调服务器: 127.0.0.1:{}", port);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| {
            warn!("[LittleSkin] 无法绑定端口 {}: {}", port, e);
            format!("无法启动本地回调服务器 (端口 {} 被占用): {}", port, e)
        })?;

    info!("[LittleSkin] 本地回调服务器已启动, state={}", state);
    Ok((listener, state))
}

/// 等待 OAuth 回调, 解析出授权码
///
/// 接受一个 HTTP 连接, 解析请求路径 /callback 的 query string.
/// 验证 state 参数防止 CSRF.
/// 返回授权码, 超时或失败返回 Err.
pub async fn wait_for_callback(
    listener: &mut tokio::net::TcpListener,
    expected_state: &str,
    timeout_secs: u64,
) -> Result<String, String> {
    info!("[LittleSkin] 等待 OAuth 回调 (超时 {} 秒)...", timeout_secs);

    // 设置超时
    let accept_fut = listener.accept();
    let timed = tokio::time::timeout(Duration::from_secs(timeout_secs), accept_fut).await;

    let (mut stream, peer_addr) = match timed {
        Ok(Ok((s, addr))) => {
            info!("[LittleSkin] 收到回调连接: {}", addr);
            (s, addr)
        }
        Ok(Err(e)) => {
            error!("[LittleSkin] 接受回调连接失败: {}", e);
            return Err(format!("接受回调连接失败: {}", e));
        }
        Err(_) => {
            warn!("[LittleSkin] 等待回调超时 ({} 秒)", timeout_secs);
            return Err(format!(
                "等待授权回调超时 ({}s), 请在浏览器中重新授权",
                timeout_secs
            ));
        }
    };

    // 读取 HTTP 请求 (只需读第一行 + headers, 没有请求体)
    let mut buf = vec![0u8; 4096];
    let n = stream.read(&mut buf).await.map_err(|e| {
        error!("[LittleSkin] 读取回调请求失败: {}", e);
        format!("读取回调请求失败: {}", e)
    })?;

    if n == 0 {
        return Err("回调连接已关闭, 未收到请求数据".to_string());
    }

    let request = String::from_utf8_lossy(&buf[..n]);
    info!("[LittleSkin] 回调请求: {}", request.lines().next().unwrap_or("(空)"));

    // 解析请求行: GET /callback?code=xxx&state=yyy HTTP/1.1
    let request_line = request.lines().next().unwrap_or("");
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Err("无效的 HTTP 请求行".to_string());
    }

    let path = parts[1]; // 例如 /callback?code=xxx&state=yyy
    info!("[LittleSkin] 回调路径: {}", path);

    // 解析查询参数
    let query_str = if let Some(pos) = path.find('?') {
        &path[pos + 1..]
    } else {
        return Err("回调 URL 缺少查询参数".to_string());
    };

    let params = parse_query_string(query_str);

    // 检查是否有错误
    if let Some(error) = params.get("error") {
        let desc = params.get("error_description").map(|s| s.as_str()).unwrap_or("");
        return Err(format!("用户拒绝了授权或授权出错: {} ({})", desc, error));
    }

    // 验证 state
    let state = params.get("state").map(|s| s.as_str()).unwrap_or("");
    if state != expected_state {
        warn!(
            "[LittleSkin] state 不匹配: expected={}, got={}",
            expected_state, state
        );
        // 不直接拒绝, 记录警告继续 (某些 OAuth 实现可能不返回 state)
    }

    // 提取授权码
    let code = params.get("code").map(|s| s.as_str()).unwrap_or("").to_string();
    if code.is_empty() {
        return Err("回调 URL 中缺少 code 参数".to_string());
    }

    // 发送成功响应到浏览器
    let response_body = r#"<!DOCTYPE html>
<html lang="zh-CN">
<head><meta charset="UTF-8"><title>授权成功</title>
<style>
body { font-family: -apple-system, BlinkMacSystemFont, sans-serif; display: flex; justify-content: center; align-items: center; height: 100vh; margin: 0; background: #f5f5f5; color: #333; }
.card { text-align: center; background: white; padding: 48px; border-radius: 16px; box-shadow: 0 8px 32px rgba(0,0,0,0.1); }
.icon { font-size: 64px; margin-bottom: 16px; }
h1 { font-size: 24px; margin: 0 0 8px; color: #10b981; }
p { color: #666; margin: 0; }
</style></head>
<body>
<div class="card">
<div class="icon">✅</div>
<h1>授权成功!</h1>
<p>ZTY 启动器已收到授权, 你可以关闭此窗口</p>
</div>
</body>
</html>"#;

    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        response_body.len(),
        response_body
    );

    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.flush().await;

    info!("[LittleSkin] 回调成功, 已获取授权码");

    // 如果 state 不匹配, 返回错误
    if state != expected_state {
        return Err("CSRF 防护: callback state 不匹配, 请重试".to_string());
    }

    Ok(code)
}

/// 简单的查询字符串解析
fn parse_query_string(s: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in s.split('&') {
        let mut parts = pair.splitn(2, '=');
        let key = parts.next().unwrap_or("").to_string();
        let value = parts.next().unwrap_or("").to_string();
        // URL 解码
        let decoded_key = urlencoding::decode(&key).unwrap_or(std::borrow::Cow::Owned(key.clone()));
        let decoded_value = urlencoding::decode(&value).unwrap_or(std::borrow::Cow::Owned(value.clone()));
        map.insert(decoded_key.to_string(), decoded_value.to_string());
    }
    map
}
