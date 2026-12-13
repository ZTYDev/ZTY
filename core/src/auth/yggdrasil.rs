//! Yggdrasil (皮肤站) 认证客户端
//!
//! 兼容 Blessing Skin Server / LittleSkin 等基于 Yggdrasil API 的第三方皮肤站.
//! API 规范: <https://github.com/yushijinhun/authlib-injector/wiki/Yggdrasil-%E6%9C%8D%E5%8A%A1%E7%AB%AF%E6%8A%80%E6%9C%AF%E8%A7%84%E8%8C%83>
//!
//! 端点 (相对于服务器根 URL):
//! - POST /authserver/authenticate    用户名密码登录
//! - POST /authserver/refresh         刷新 access_token
//! - POST /authserver/validate        校验 token 有效性
//! - POST /authserver/invalidate      注销 token
//! - GET  /sessionserver/session/minecraft/profile/:uuid  获取玩家资料 (皮肤/披风)
//! - GET  /                            服务器元数据 (serverName 等)
//!
//! 安全约束:
//! - HTTP 请求超时统一 30s (项目硬约束)
//! - access_token / refresh_token 加密存储 (机器绑定主密钥)
//! - 服务器 URL 必须规范化 (去除尾部斜杠), 防 path traversal
//! - 统一处理 200/404/429 等状态码

use serde::{Deserialize, Serialize};
use std::time::Duration;
use tracing::{info, warn, error};

use crate::utils::mask_token;

/// Yggdrasil 玩家资料中的纹理 (皮肤/披风) 信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilTexture {
    /// 皮肤 URL (可能为 None)
    #[serde(default)]
    pub skin: Option<String>,
    /// 披风 URL (可能为 None)
    #[serde(default)]
    pub cape: Option<String>,
}

/// Yggdrasil 玩家资料 (从 /sessionserver/session/minecraft/profile/:uuid 获取)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub skin_url: Option<String>,
    #[serde(default)]
    pub cape_url: Option<String>,
}

/// Yggdrasil 登录响应 (/authserver/authenticate)
/// 服务器返回 camelCase 字段名 (accessToken/clientToken/...), 需做重命名映射
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YggdrasilAuthResponse {
    /// 访问令牌 (短期, 用于调用 session server)
    pub access_token: String,
    /// 客户端令牌 (长期, 用于刷新, 服务器原样回显)
    pub client_token: String,
    /// 当前选中的玩家资料 (登录时若指定 profileId 或服务器自动选择)
    #[serde(default)]
    pub selected_profile: Option<YggdrasilProfileRaw>,
    /// 可用玩家资料列表 (一个账号可能有多个角色)
    #[serde(default)]
    pub available_profiles: Vec<YggdrasilProfileRaw>,
}

/// 服务器返回的原始 profile 结构 (字段名与 Yggdrasil 规范一致)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilProfileRaw {
    pub id: String,
    pub name: String,
}

/// 服务器元数据 (GET /)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilServerMetadata {
    #[serde(default)]
    pub server_name: Option<String>,
    #[serde(default)]
    pub implementation_name: Option<String>,
    /// 服务器公钥指纹 (Base64, 用于 authlib-injector 的 -Dauthlibinjector.yggdrasil.prefetched 参数)
    #[serde(default)]
    pub signature_publickey: Option<String>,
}

/// 完整的 Yggdrasil 账号信息 (内部使用, 敏感字段未加密)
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
}

/// 创建共享 HTTP 客户端 (30s 超时)
pub fn create_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .expect("创建 Yggdrasil HTTP 客户端失败")
}

/// 规范化服务器 URL: 去除尾部斜杠, 保留协议
pub fn normalize_server_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("服务器地址不能为空".to_string());
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("服务器地址必须以 http:// 或 https:// 开头".to_string());
    }
    // 验证 URL 合法性
    let parsed = url::Url::parse(trimmed)
        .map_err(|e| format!("无效的服务器地址: {}", e))?;
    if parsed.host_str().is_none() {
        return Err("服务器地址缺少主机名".to_string());
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

/// 判断响应体是否为合法的 Yggdrasil 服务器元数据
fn is_yggdrasil_metadata(body: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(body)
        .map(|v| {
            v.get("meta").is_some()
                || v.get("skinDomains").is_some()
                || v.get("signaturePublickey").is_some()
                || v.get("signaturePublicKey").is_some()
        })
        .unwrap_or(false)
}

/// 探测指定地址是否可作为 Yggdrasil API 根 (返回元数据)
async fn is_api_root(http_client: &reqwest::Client, url: &str) -> bool {
    let resp = match http_client
        .get(url)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(6))
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => return false,
    };
    if !resp.status().is_success() {
        return false;
    }
    match resp.text().await {
        Ok(body) => is_yggdrasil_metadata(&body),
        Err(_) => false,
    }
}

/// 解析服务器真实的 Yggdrasil API 根地址
///
/// 用户通常填写皮肤站主页 (如 `https://littleskin.cn`), 但 Blessing Skin 系皮肤站
/// 的 Yggdrasil API 实际位于 `/api/yggdrasil` 子路径下, 主页返回的是 HTML 页面.
/// 依次探测 `server_url` 与 `server_url/api/yggdrasil`, 返回元数据可用的地址;
/// 两者都不可用时原样返回, 由后续请求给出具体错误.
pub async fn resolve_api_base(
    http_client: &reqwest::Client,
    server_url: &str,
) -> Result<String, String> {
    let base = normalize_server_url(server_url)?;
    if is_api_root(http_client, &base).await {
        return Ok(base);
    }
    let candidate = format!("{}/api/yggdrasil", base);
    if is_api_root(http_client, &candidate).await {
        info!("[Yggdrasil] 解析 API 根地址: {} -> {}", base, candidate);
        return Ok(candidate);
    }
    Ok(base)
}

/// 获取服务器元数据 (GET /)
pub async fn fetch_server_metadata(
    http_client: &reqwest::Client,
    server_url: &str,
) -> Result<YggdrasilServerMetadata, String> {
    let url = normalize_server_url(server_url)?;
    info!("[Yggdrasil] 获取服务器元数据: {}", url);

    let resp = http_client
        .get(&url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| {
            error!("[Yggdrasil] 获取元数据网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    info!("[Yggdrasil] 元数据响应: status={}, body_len={}", status, body.len());

    if !status.is_success() {
        return Err(format!("获取服务器元数据失败 (HTTP {})", status));
    }

    // 兼容字段命名差异 (snake_case vs camelCase)
    let value: serde_json::Value = serde_json::from_str(&body)
        .map_err(|e| format!("服务器元数据解析失败: {}", e))?;

    let server_name = value.get("serverName")
        .or_else(|| value.get("server_name"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let implementation_name = value.get("implementationName")
        .or_else(|| value.get("implementation_name"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let signature_publickey = value.get("signaturePublickey")
        .or_else(|| value.get("signature_publickey"))
        .or_else(|| value.get("signaturePublicKey"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    Ok(YggdrasilServerMetadata {
        server_name,
        implementation_name,
        signature_publickey,
    })
}

/// 用户名密码登录 (POST /authserver/authenticate)
///
/// # 参数
/// * `http_client` - 共享 HTTP 客户端
/// * `server_url` - 皮肤站根 URL (如 https://littlesk.in)
/// * `username` - 邮箱或用户名 (取决于服务器配置)
/// * `password` - 密码
/// * `client_token` - 客户端令牌 (None 时本函数生成 UUID v4)
pub async fn authenticate(
    http_client: &reqwest::Client,
    server_url: &str,
    username: &str,
    password: &str,
    client_token: Option<String>,
) -> Result<YggdrasilAuthResponse, String> {
    let base = normalize_server_url(server_url)?;
    let endpoint = format!("{}/authserver/authenticate", base);
    info!("[Yggdrasil] 登录: {} (用户: {})", endpoint, username);

    let client_token = client_token.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let req_body = serde_json::json!({
        // Blessing Skin / LittleSkin 要求 agent 必须是对象, 缺失会返回
        // "agent: agent must be an object" (请求参数错误)
        "agent": {
            "name": "Minecraft",
            "version": 1
        },
        "username": username,
        "password": password,
        "clientToken": client_token,
        "requestUser": true
    });

    let resp = http_client
        .post(&endpoint)
        .header("Content-Type", "application/json")
        .json(&req_body)
        .send()
        .await
        .map_err(|e| {
            error!("[Yggdrasil] 登录网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    info!("[Yggdrasil] 登录响应: status={}, body_len={}", status, body.len());

    if !status.is_success() {
        // 解析 Yggdrasil 标准错误
        if let Ok(err) = serde_json::from_str::<serde_json::Value>(&body) {
            let error_field = err.get("error").and_then(|v| v.as_str()).unwrap_or("");
            let msg = err.get("errorMessage").and_then(|v| v.as_str()).unwrap_or("");
            let user_msg = match error_field {
                "ForbiddenOperationException" => {
                    if msg.contains("Invalid credentials") || msg.is_empty() {
                        "用户名或密码错误".to_string()
                    } else {
                        format!("登录被拒绝: {}", msg)
                    }
                }
                "IllegalArgumentException" => format!("请求参数错误: {}", msg),
                "RateLimitedException" => "请求过于频繁, 请稍后再试".to_string(),
                _ => format!("登录失败: {} ({})", msg, error_field),
            };
            return Err(user_msg);
        }
        if status.as_u16() == 429 {
            return Err("登录请求过于频繁, 请稍后再试".to_string());
        }
        let status_code = status.as_u16();
        return Err(format!(
            "登录失败 (HTTP {}), 请求地址: {}。请确认皮肤站地址是否正确, 或检查该皮肤站是否支持 Yggdrasil 认证",
            status_code, endpoint
        ));
    }

    let auth_resp: YggdrasilAuthResponse = serde_json::from_str(&body)
        .map_err(|e| format!("登录响应解析失败: {}", e))?;

    info!(
        "[Yggdrasil] 登录成功: 用户={}, access={}",
        username,
        mask_token(&auth_resp.access_token)
    );

    Ok(auth_resp)
}

/// 刷新 access_token (POST /authserver/refresh)
///
/// 返回新的 access_token (refresh_token 不变, client_token 原样回显)
pub async fn refresh(
    http_client: &reqwest::Client,
    server_url: &str,
    access_token: &str,
    client_token: &str,
) -> Result<YggdrasilAuthResponse, String> {
    let base = normalize_server_url(server_url)?;
    let endpoint = format!("{}/authserver/refresh", base);
    info!("[Yggdrasil] 刷新令牌: {}", endpoint);

    let req_body = serde_json::json!({
        "accessToken": access_token,
        "clientToken": client_token,
        "requestUser": true
    });

    let resp = http_client
        .post(&endpoint)
        .header("Content-Type", "application/json")
        .json(&req_body)
        .send()
        .await
        .map_err(|e| format!("网络请求失败: {}", e))?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    info!("[Yggdrasil] 刷新响应: status={}, body_len={}", status, body.len());

    if !status.is_success() {
        if let Ok(err) = serde_json::from_str::<serde_json::Value>(&body) {
            let error_field = err.get("error").and_then(|v| v.as_str()).unwrap_or("");
            let msg = err.get("errorMessage").and_then(|v| v.as_str()).unwrap_or("");
            if error_field == "ForbiddenOperationException" {
                return Err("令牌已失效, 请重新登录".to_string());
            }
            return Err(format!("刷新令牌失败: {} ({})", msg, error_field));
        }
        if status.as_u16() == 429 {
            return Err("刷新请求过于频繁, 请稍后再试".to_string());
        }
        return Err(format!("刷新令牌失败 (HTTP {})", status));
    }

    let auth_resp: YggdrasilAuthResponse = serde_json::from_str(&body)
        .map_err(|e| format!("刷新响应解析失败: {}", e))?;

    info!("[Yggdrasil] 刷新令牌成功: access={}", mask_token(&auth_resp.access_token));
    Ok(auth_resp)
}

/// 校验 access_token 是否有效 (POST /authserver/validate)
pub async fn validate(
    http_client: &reqwest::Client,
    server_url: &str,
    access_token: &str,
    client_token: &str,
) -> Result<bool, String> {
    let base = normalize_server_url(server_url)?;
    let endpoint = format!("{}/authserver/validate", base);

    let req_body = serde_json::json!({
        "accessToken": access_token,
        "clientToken": client_token
    });

    let resp = http_client
        .post(&endpoint)
        .header("Content-Type", "application/json")
        .json(&req_body)
        .send()
        .await
        .map_err(|e| format!("网络请求失败: {}", e))?;

    let status = resp.status();
    // Yggdrasil 规范: 204 No Content 表示有效, 403 表示无效
    info!("[Yggdrasil] 校验响应: status={}", status);
    Ok(status.is_success() && status.as_u16() != 403)
}

/// 注销 token (POST /authserver/invalidate)
pub async fn invalidate(
    http_client: &reqwest::Client,
    server_url: &str,
    access_token: &str,
    client_token: &str,
) -> Result<(), String> {
    let base = normalize_server_url(server_url)?;
    let endpoint = format!("{}/authserver/invalidate", base);

    let req_body = serde_json::json!({
        "accessToken": access_token,
        "clientToken": client_token
    });

    let resp = http_client
        .post(&endpoint)
        .header("Content-Type", "application/json")
        .json(&req_body)
        .send()
        .await
        .map_err(|e| format!("网络请求失败: {}", e))?;

    let status = resp.status();
    info!("[Yggdrasil] 注销响应: status={}", status);
    if !status.is_success() {
        warn!("[Yggdrasil] 注销令牌失败 (HTTP {}), 忽略错误", status);
    }
    Ok(())
}

/// 获取玩家资料 (GET /sessionserver/session/minecraft/profile/:uuid)
///
/// 返回玩家名称、皮肤 URL、披风 URL.
/// 若 UUID 不存在或服务器无此角色返回 Err.
pub async fn fetch_profile(
    http_client: &reqwest::Client,
    server_url: &str,
    uuid: &str,
) -> Result<YggdrasilProfile, String> {
    let base = normalize_server_url(server_url)?;
    // UUID 在 URL 中需去除连字符
    let uuid_no_dash = uuid.replace('-', "");
    let endpoint = format!(
        "{}/sessionserver/session/minecraft/profile/{}",
        base, uuid_no_dash
    );
    info!("[Yggdrasil] 获取玩家资料: {}", endpoint);

    let resp = http_client
        .get(&endpoint)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("网络请求失败: {}", e))?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    info!("[Yggdrasil] 玩家资料响应: status={}, body_len={}", status, body.len());

    if status.as_u16() == 404 {
        return Err(format!("未找到 UUID 为 {} 的玩家资料", uuid));
    }
    if status.as_u16() == 429 {
        return Err("获取玩家资料请求过于频繁, 请稍后再试".to_string());
    }
    if !status.is_success() {
        return Err(format!("获取玩家资料失败 (HTTP {})", status));
    }

    let value: serde_json::Value = serde_json::from_str(&body)
        .map_err(|e| format!("玩家资料解析失败: {}", e))?;

    let id = value.get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "玩家资料缺少 id 字段".to_string())?
        .to_string();
    let name = value.get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "玩家资料缺少 name 字段".to_string())?
        .to_string();

    // 解析 textures 字段 (Base64 编码的 JSON)
    let mut skin_url = None;
    let mut cape_url = None;
    if let Some(props) = value.get("properties").and_then(|v| v.as_array()) {
        for prop in props {
            let prop_name = prop.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if prop_name == "textures" {
                if let Some(value_b64) = prop.get("value").and_then(|v| v.as_str()) {
                    if let Ok(decoded) = decode_textures(value_b64) {
                        skin_url = decoded.skin;
                        cape_url = decoded.cape;
                    }
                }
            }
        }
    }

    Ok(YggdrasilProfile {
        id,
        name,
        skin_url,
        cape_url,
    })
}

/// 解析 textures 属性 (Base64 编码的 JSON)
pub fn decode_textures(b64: &str) -> Result<YggdrasilTexture, String> {
    use base64::Engine as _;
    let decoded_bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("textures Base64 解码失败: {}", e))?;
    let value: serde_json::Value = serde_json::from_slice(&decoded_bytes)
        .map_err(|e| format!("textures JSON 解析失败: {}", e))?;

    let textures = value.get("textures")
        .ok_or_else(|| "textures 字段缺失".to_string())?;

    let skin_url = textures.get("SKIN")
        .and_then(|v| v.get("url"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let cape_url = textures.get("CAPE")
        .and_then(|v| v.get("url"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    Ok(YggdrasilTexture { skin: skin_url, cape: cape_url })
}
