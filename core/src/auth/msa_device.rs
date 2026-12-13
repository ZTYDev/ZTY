use crate::auth::*;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tracing::{info, error};

/// 设备码登录：阶段一，发起设备授权
///
/// 构造微软设备授权请求，获取8位验证码和 aka.ms/remoteconnect 链接。
/// 前端在收到返回的 DeviceCodeInfo 后展示给用户，并启动轮询。
pub async fn device_code_start(http_client: &reqwest::Client) -> Result<DeviceCodeInfo, String> {
    info!("[DeviceLogin] ============ 开始设备码登录 ============");

    let mut params = HashMap::new();
    params.insert("client_id", MSA_CLIENT_ID);
    params.insert("scope", MSA_SCOPE);

    let url = device_code_url();
    info!("[DeviceLogin] POST {}", url);

    let resp = http_client
        .post(&url)
        .form(&params)
        .send()
        .await
        .map_err(|e| {
            error!("[DeviceLogin] 设备授权网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    // Bug A-07 修复(方案B): 日志输出前脱敏，遮蔽 token 字段
    info!("[DeviceLogin] 设备授权响应: status={}, body={}", status, redact_response(&body));

    if !status.is_success() {
        if body.contains("unauthorized_client") || body.contains("700016") {
            return Err("客户端应用未被授权使用设备码登录".to_string());
        }
        if body.contains("invalid_scope") {
            return Err("权限范围无效".to_string());
        }
        return Err(format!("设备授权请求失败 (HTTP {})", status));
    }

    #[derive(serde::Deserialize)]
    struct RawDeviceCodeResponse {
        device_code: String,
        user_code: String,
        verification_uri: String,
        expires_in: u32,
        interval: u32,
        message: Option<String>,
    }

    let raw: RawDeviceCodeResponse = serde_json::from_str(&body)
        .map_err(|e| {
            error!("[DeviceLogin] 设备授权响应解析失败: {}", e);
            format!("响应格式错误: {}", e)
        })?;

    let user_code = raw.user_code.clone();
    let verification_uri = raw.verification_uri.clone();
    let message = raw.message.unwrap_or_else(|| {
        format!("请在浏览器中打开 {} 并输入验证码 {}", verification_uri, user_code)
    });

    // 保存到全局状态，供轮询使用
    {
        let mut state = super::AUTH_STATE.lock().await;
        state.device_code = Some(raw.device_code);
        state.device_code_expires_at = Some(Instant::now() + Duration::from_secs(raw.expires_in as u64));
        state.device_code_interval = raw.interval;
    }

    info!(
        "[DeviceLogin] 设备授权成功: user_code={}, verification_uri={}, expires_in={}s, interval={}s",
        user_code, verification_uri, raw.expires_in, raw.interval
    );

    Ok(DeviceCodeInfo {
        user_code,
        verification_uri,
        expires_in: raw.expires_in,
        interval: raw.interval,
        message,
    })
}

/// 设备码登录：阶段二，轮询检查授权状态并完成令牌链
///
/// 返回结果：
/// - `Ok(None)` = 用户尚未确认（authorization_pending），前端应继续轮询
/// - `Ok(Some(MinecraftAccount))` = 登录成功
/// - `Err(String)` = 错误（超时、拒绝、网络错误）
///
/// Bug-032 修复: 原实现忽略服务器返回的 `interval` 字段 (`_interval` 未使用),
/// 且不处理 Microsoft 的 `slow_down` 响应. 现在正确处理 `slow_down`:
/// 当服务器返回 slow_down 时, 按服务器要求的 interval 等待后重试本轮轮询.
pub async fn device_code_poll(http_client: &reqwest::Client) -> Result<Option<MinecraftAccount>, String> {
    // 读取全局状态
    let (device_code, expires_at, interval) = {
        let state = super::AUTH_STATE.lock().await;
        (
            state.device_code.clone(),
            state.device_code_expires_at,
            state.device_code_interval,
        )
    };

    let device_code = match device_code {
        Some(dc) => dc,
        None => return Err("设备码不存在，请先发起设备授权".to_string()),
    };

    // 检查是否超时
    if let Some(expires) = expires_at {
        if Instant::now() >= expires {
            info!("[DeviceLogin] 设备码已超时");
            return Err("验证码已超时，请重新发起登录".to_string());
        }
    }

    // 检查取消标志
    if super::check_cancel().await {
        return Err("登录已取消".to_string());
    }

    info!("[DeviceLogin] 轮询微软令牌 (interval={}s)...", interval);

    let mut params = HashMap::new();
    params.insert("client_id", MSA_CLIENT_ID);
    params.insert("device_code", &device_code);
    params.insert("grant_type", "urn:ietf:params:oauth:grant-type:device_code");

    let resp = http_client
        .post(&token_url())
        .form(&params)
        .send()
        .await
        .map_err(|e| {
            error!("[DeviceLogin] 轮询网络请求失败: {}", e);
            format!("网络请求失败: {}", e)
        })?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    // Bug A-07 修复(方案B): 日志输出前脱敏，遮蔽 token 字段
    info!("[DeviceLogin] 轮询响应: status={}, body={}", status, redact_response(&body));

    if status.as_u16() == 400 {
        if body.contains("authorization_pending") {
            info!("[DeviceLogin] 用户尚未确认，继续等待...");
            return Ok(None);
        }
        if body.contains("authorization_declined") {
            info!("[DeviceLogin] 用户拒绝了授权");
            return Err("用户拒绝了授权请求".to_string());
        }
        if body.contains("expired_token") || body.contains("ExpiredToken") {
            info!("[DeviceLogin] 设备码已过期");
            return Err("验证码已过期，请重新发起登录".to_string());
        }
        // Bug AC-06/07 修复: 处理 slow_down 响应，遵循 RFC 8628 §3.5
        // 收到 slow_down 时仅增大全局轮询间隔，立即返回 Ok(None)（pending），
        // 让前端按新间隔继续轮询。不再 sleep + 重试，避免连续触发 slow_down。
        if body.contains("slow_down") {
            let new_interval = interval.saturating_add(5);
            // Bug AC-07 修复: 返回前再次检查过期（防御性）
            if let Some(expires) = expires_at {
                if Instant::now() >= expires {
                    info!("[DeviceLogin] 设备码已过期 (slow_down 分支)");
                    return Err("验证码已过期，请重新发起登录".to_string());
                }
            }
            {
                let mut state = super::AUTH_STATE.lock().await;
                state.device_code_interval = new_interval;
            }
            info!(
                "[DeviceLogin] 服务器要求减速, 全局间隔更新为 {}s (原 {}s), 返回 pending",
                new_interval, interval
            );
            // 不再 sleep + 重试, 直接返回 pending, 前端下次轮询使用新间隔
            return Ok(None);
        }
        error!("[DeviceLogin] 轮询未知错误: {}", body);
        return Err(format!("授权失败: {}", body));
    }

    if !status.is_success() {
        error!("[DeviceLogin] 轮询HTTP错误: {} - {}", status, body);
        return Err(format!("轮询失败 (HTTP {})", status));
    }

    // 成功获取微软令牌
    parse_token_response(&body, http_client).await
}

/// Bug-032 修复: 提取令牌解析逻辑为独立函数, 避免重复代码
async fn parse_token_response(
    body: &str,
    http_client: &reqwest::Client,
) -> Result<Option<MinecraftAccount>, String> {
    #[derive(serde::Deserialize)]
    struct RawTokenResponse {
        access_token: String,
        refresh_token: Option<String>,
        expires_in: u32,
        token_type: String,
    }

    let raw_token: RawTokenResponse = serde_json::from_str(body)
        .map_err(|e| {
            error!("[DeviceLogin] 令牌响应解析失败: {}", e);
            format!("令牌响应解析失败: {}", e)
        })?;

    info!(
        "[DeviceLogin] 轮询成功! 获取到微软令牌, expires_in={}秒, 有refresh_token={}",
        raw_token.expires_in,
        raw_token.refresh_token.is_some()
    );

    // 保存 refresh_token 到全局状态
    if let Some(ref rt) = raw_token.refresh_token {
        let mut state = super::AUTH_STATE.lock().await;
        state.ms_refresh_token = Some(rt.clone());
    }

    // 走公共令牌链：Xbox → XSTS → Minecraft
    info!("[DeviceLogin] 开始 Xbox/Minecraft 令牌链...");
    let mc_account = exchange_full_token_chain(
        http_client,
        &raw_token.access_token,
        raw_token.refresh_token,
    ).await?;

    info!(
        "[DeviceLogin] ============ 设备码登录完成: {} ({}) ============",
        mc_account.username, mc_account.uuid
    );

    Ok(Some(mc_account))
}
