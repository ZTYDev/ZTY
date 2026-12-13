use crate::auth::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore;
use sha2::{Sha256, Digest};
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::time::Duration;
use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::oneshot;
use tracing::{info, error};

/// 浏览器登录 Webview 窗口的固定标签
const BROWSER_LOGIN_WINDOW_LABEL: &str = "msa_login";

/// 轮询全局取消标志，检测到取消时返回。
///
/// 用于 `tokio::select!` 分支：当用户点击取消登录时，`invoke_command_cancel_login`
/// 会调用 `set_cancel_flag(true)`，本函数检测到后返回，使 select! 走取消分支
/// 并关闭 Webview 窗口。
///
/// 轮询间隔 200ms 是在响应速度与 CPU 开销之间的折中：
/// - 太短（如 10ms）会造成不必要的 CPU 占用
/// - 太长（如 1s）会让用户感觉取消按钮无响应
async fn wait_for_cancel_signal() {
    loop {
        if super::check_cancel().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// 生成 PKCE code_verifier（43-128字符，此处用64字节随机数）
fn generate_code_verifier() -> String {
    let mut rng = rand::thread_rng();
    let mut bytes = vec![0u8; 64];
    rng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(&bytes)
}

/// 生成 PKCE code_challenge = BASE64URL-ENCODE(SHA256(ASCII(code_verifier)))
fn generate_code_challenge(verifier: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    let result = hasher.finalize();
    URL_SAFE_NO_PAD.encode(&result)
}

/// 浏览器方式登录（PKCE + OAuth2 授权码流）
///
/// 流程：
/// 1. 生成 PKCE code_verifier 和 code_challenge
/// 2. 构建微软 OAuth2 授权 URL（redirect_uri = nativeclient，无 localhost）
/// 3. 打开 Tauri 内置 Webview 窗口，用户完成微软登录
/// 4. Webview on_navigation 拦截 `https://login.microsoftonline.com/common/oauth2/nativeclient` 回调
/// 5. 提取授权码，关闭 Webview
/// 6. 交换授权码为微软令牌
/// 7. 通过公共令牌链完成 Xbox → XSTS → Minecraft 认证
pub async fn browser_login(app: &AppHandle, http_client: &reqwest::Client) -> Result<MinecraftAccount, String> {
    info!("[BrowserLogin] ============ 开始浏览器PKCE授权码登录 ============");

    // ===== 1. PKCE 参数生成 =====
    let code_verifier = generate_code_verifier();
    let code_challenge = generate_code_challenge(&code_verifier);
    info!("[BrowserLogin] PKCE 参数: verifier_len={}, challenge={}", code_verifier.len(), code_challenge);

    // ===== 2. state 参数（防CSRF） =====
    let mut state_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut state_bytes);
    let state = URL_SAFE_NO_PAD.encode(&state_bytes);

    // ===== 3. 构建微软授权 URL =====
    let mut auth_url = url::Url::parse(&authorize_url())
        .map_err(|e| format!("构建授权URL失败: {}", e))?;
    auth_url.query_pairs_mut()
        .append_pair("client_id", MSA_CLIENT_ID)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", MSA_REDIRECT_URI)
        .append_pair("scope", MSA_SCOPE)
        .append_pair("state", &state)
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "select_account");
    info!("[BrowserLogin] 微软授权URL: {}", auth_url);

    // ===== 4. 创建 oneshot 通道，连接 Webview 回调与异步命令 =====
    let (tx, rx) = oneshot::channel::<String>();
    let tx = Arc::new(StdMutex::new(Some(tx)));

    let nativeclient_prefix = "https://login.microsoftonline.com/common/oauth2/nativeclient";

    // ===== 5. 创建 Tauri Webview 窗口 =====
    let webview = WebviewWindowBuilder::new(
        app,
        "msa_login",
        WebviewUrl::External(auth_url),
    )
    .title("Microsoft 登录")
    .inner_size(800.0, 700.0)
    .resizable(true)
    .on_navigation({
        let tx = tx.clone();
        let state_clone = state.clone();
        move |url: &url::Url| {
            let url_str = url.as_str();
            info!("[BrowserLogin] WebView 导航到: {}", url_str);

            if url_str.starts_with(nativeclient_prefix) {
                info!("[BrowserLogin] 检测到微软回调重定向: {}", url_str);

                let query = url.query().unwrap_or("");
                let params: std::collections::HashMap<String, String> =
                    url::form_urlencoded::parse(query.as_bytes())
                        .into_owned()
                        .collect();

                // Bug-031 修复：state 缺失即视为 CSRF 攻击失败
                // 旧逻辑仅在 state 存在时才校验，缺失则跳过 → 攻击者可构造无 state 的回调绕过校验
                let returned_state = match params.get("state") {
                    Some(s) => s,
                    None => {
                        error!("[BrowserLogin] CSRF校验失败: 回调缺少state参数");
                        if let Some(sender) = tx.lock().unwrap().take() {
                            let _ = sender.send("ERROR:csrf_missing".to_string());
                        }
                        return false;
                    }
                };
                if returned_state != &state_clone {
                    error!("[BrowserLogin] CSRF校验失败: state不匹配, 期望={}, 实际={}", state_clone, returned_state);
                    if let Some(sender) = tx.lock().unwrap().take() {
                        let _ = sender.send("ERROR:csrf_mismatch".to_string());
                    }
                    return false;
                }

                if let Some(code) = params.get("code") {
                    info!("[BrowserLogin] 成功获取授权码: {}...", &code[..code.len().min(20)]);
                    if let Some(sender) = tx.lock().unwrap().take() {
                        let _ = sender.send(code.clone());
                    }
                } else if let Some(error) = params.get("error") {
                    let desc = params.get("error_description").cloned().unwrap_or_default();
                    error!("[BrowserLogin] 微软返回授权错误: {} - {}", error, desc);
                    if let Some(sender) = tx.lock().unwrap().take() {
                        let _ = sender.send(format!("ERROR:{}:{}", error, desc));
                    }
                } else {
                    error!("[BrowserLogin] 回调URL缺少code和error参数");
                    if let Some(sender) = tx.lock().unwrap().take() {
                        let _ = sender.send("ERROR:missing_parameters".to_string());
                    }
                }

                return false;
            }

            true
        }
    })
    .build()
    .map_err(|e| {
        error!("[BrowserLogin] 创建Webview窗口失败: {}", e);
        format!("创建浏览器登录窗口失败: {}", e)
    })?;

    // 存储 Webview 窗口标签到全局状态，供取消命令关闭窗口使用
    super::set_browser_window_label(Some(BROWSER_LOGIN_WINDOW_LABEL.to_string())).await;

    // ===== 6. 等待用户完成授权（支持取消） =====
    info!("[BrowserLogin] Webview 已打开，等待用户在微软登录页完成授权...");
    let auth_result = tokio::select! {
        result = rx => {
            match result {
                Ok(code) => code,
                Err(_) => {
                    error!("[BrowserLogin] 登录窗口被意外关闭");
                    // 清理窗口标签
                    super::set_browser_window_label(None).await;
                    return Err("登录窗口被意外关闭，请重试".to_string());
                }
            }
        }
        _ = wait_for_cancel_signal() => {
            info!("[BrowserLogin] 检测到取消信号，正在关闭登录窗口...");
            let _ = webview.close();
            // 清理窗口标签
            super::set_browser_window_label(None).await;
            return Err("登录已取消".to_string());
        }
    };

    // ===== 7. 关闭 Webview 窗口 =====
    let _ = webview.close();
    // 清理窗口标签
    super::set_browser_window_label(None).await;
    info!("[BrowserLogin] Webview 窗口已关闭");

    // ===== 8. 检查授权结果 =====
    if auth_result.starts_with("ERROR:") {
        let parts: Vec<&str> = auth_result.splitn(3, ':').collect();
        let error_code = parts.get(1).unwrap_or(&"unknown");
        let error_desc = parts.get(2).unwrap_or(&"");
        match *error_code {
            "access_denied" => return Err("用户拒绝了授权请求".to_string()),
            "csrf_mismatch" => return Err("安全验证失败：state 参数不匹配".to_string()),
            "csrf_missing" => return Err("安全验证失败：回调缺少 state 参数".to_string()),
            "missing_parameters" => return Err("回调缺少必要参数".to_string()),
            _ => return Err(format!("授权失败: {} - {}", error_code, error_desc)),
        }
    }

    info!("[BrowserLogin] 授权码获取成功，正在交换微软令牌...");

    // 取消检查点：在交换令牌前检查
    if super::check_cancel().await {
        info!("[BrowserLogin] 登录已取消（令牌交换前）");
        return Err("登录已取消".to_string());
    }

    // ===== 9. 交换授权码为微软令牌 =====
    let ms_token = exchange_code_for_token(http_client, &auth_result, &code_verifier).await?;

    // 取消检查点：在执行令牌链前检查
    if super::check_cancel().await {
        info!("[BrowserLogin] 登录已取消（令牌链前）");
        return Err("登录已取消".to_string());
    }

    // ===== 10. 公共令牌链：Xbox → XSTS → Minecraft =====
    info!("[BrowserLogin] 微软令牌获取成功，开始令牌链...");
    let mc_account = exchange_full_token_chain(
        http_client,
        &ms_token.access_token,
        ms_token.refresh_token,
    ).await?;

    info!(
        "[BrowserLogin] ============ 浏览器登录完成: {} ({}) ============",
        mc_account.username, mc_account.uuid
    );
    Ok(mc_account)
}

/// 使用授权码 + PKCE code_verifier 交换微软 OAuth2 令牌
async fn exchange_code_for_token(
    http_client: &reqwest::Client,
    code: &str,
    code_verifier: &str,
) -> Result<MsTokenResponse, String> {
    info!("[BrowserLogin] POST {} 交换授权码为令牌", token_url());

    let mut params = std::collections::HashMap::new();
    params.insert("client_id", MSA_CLIENT_ID);
    params.insert("code", code);
    params.insert("code_verifier", code_verifier);
    params.insert("grant_type", "authorization_code");
    params.insert("redirect_uri", MSA_REDIRECT_URI);
    params.insert("scope", MSA_SCOPE);

    let resp = http_client
        .post(&token_url())
        .form(&params)
        .send()
        .await
        .map_err(|e| {
            error!("[BrowserLogin] 令牌交换网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    info!("[BrowserLogin] 令牌交换响应: status={}, body={}", status, body);

    if !status.is_success() {
        if body.contains("invalid_grant") {
            return Err("授权码已过期或无效，请重新登录".to_string());
        }
        if body.contains("unauthorized_client") {
            return Err("客户端未被授权，请联系开发者".to_string());
        }
        return Err(format!("令牌交换失败 (HTTP {})", status));
    }

    let ms_token: MsTokenResponse = serde_json::from_str(&body)
        .map_err(|e| {
            error!("[BrowserLogin] 令牌响应解析失败: {}", e);
            format!("令牌响应解析失败: {}", e)
        })?;

    info!("[BrowserLogin] 令牌交换成功, expires_in={}秒, 有refresh_token={}", ms_token.expires_in, ms_token.refresh_token.is_some());
    Ok(ms_token)
}
