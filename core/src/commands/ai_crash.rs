//! AI 崩溃日志分析命令。
//!
//! 移植自 oaoi 启动器, 改为 ZTY 身份。支持任意 OpenAI 兼容 API (DeepSeek / 智谱 / OpenAI 等)。
//! 通过 request_id 实现可取消的 AI 请求, 避免长耗时分析阻塞 UI。

use std::collections::HashMap;
use std::sync::Mutex;

use tauri::{State, command};
use tokio_util::sync::CancellationToken;

/// AI 请求状态: 每个 request_id 对应一个取消令牌。
#[derive(Default)]
pub struct AiRequestState {
    cancels: Mutex<HashMap<String, CancellationToken>>,
}

fn register_ai_cancel(
    state: &AiRequestState,
    request_id: Option<String>,
) -> Result<Option<(String, CancellationToken)>, String> {
    let Some(request_id) = request_id.map(|id| id.trim().to_string()) else {
        return Ok(None);
    };
    if request_id.is_empty() {
        return Ok(None);
    }

    let token = CancellationToken::new();
    let mut cancels = state
        .cancels
        .lock()
        .map_err(|_| "AI 取消状态锁已损坏".to_string())?;
    if cancels.insert(request_id.clone(), token.clone()).is_some() {
        return Err("已有相同的 AI 请求正在执行".to_string());
    }
    Ok(Some((request_id, token)))
}

fn cleanup_ai_cancel(state: &AiRequestState, request_id: &str) {
    if let Ok(mut cancels) = state.cancels.lock() {
        cancels.remove(request_id);
    }
}

/// 取消正在执行的 AI 分析请求。
#[command]
pub fn cancel_ai_api(
    state: State<'_, AiRequestState>,
    request_id: String,
) -> Result<String, String> {
    let request_id = request_id.trim();
    if request_id.is_empty() {
        return Err("AI 请求 ID 为空".to_string());
    }

    let token = {
        let cancels = state
            .cancels
            .lock()
            .map_err(|_| "AI 取消状态锁已损坏".to_string())?;
        cancels.get(request_id).cloned()
    };

    if let Some(token) = token {
        token.cancel();
        Ok("AI 请求已取消".to_string())
    } else {
        Ok("AI 请求已结束".to_string())
    }
}

/// 调用 OpenAI 兼容 API 分析崩溃日志。
///
/// - `api_key`: 用户的 API Key
/// - `api_url`: OpenAI 兼容接口地址 (如 https://api.deepseek.com)
/// - `model`: 模型名 (如 deepseek-chat)
/// - `user_message`: 崩溃日志内容
/// - `request_id`: 可选, 用于支持取消
/// - `use_complete_url`: 是否使用完整 URL（为 true 时不追加 /v1/chat/completions）
#[command]
pub async fn call_ai_api(
    state: State<'_, AiRequestState>,
    api_key: String,
    api_url: String,
    model: String,
    user_message: String,
    request_id: Option<String>,
    use_complete_url: Option<bool>,
) -> Result<String, String> {
    // 规范化 endpoint
    let endpoint = if use_complete_url.unwrap_or(false) {
        api_url.trim().trim_end_matches('/').to_string()
    } else {
        let mut url = api_url.trim().trim_end_matches('/').to_string();
        if url.contains("/chat/completions") {
            // 已是完整 endpoint
        } else {
            url.push_str("/chat/completions");
        }
        url
    };

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let cancel_entry = register_ai_cancel(&state, request_id)?;
    let model_name = if model.trim().is_empty() {
        "gpt-3.5-turbo".to_string()
    } else {
        model.trim().to_string()
    };

    // 系统提示: 强制以 ZTY 启动器身份回答, 不冒充其他启动器
    let payload = serde_json::json!({
        "model": model_name,
        "messages": [
            {
                "role": "system",
                "content": "你是 Zest To You (ZTY) Minecraft 启动器内置的崩溃日志分析专家。用户正在使用 ZTY 启动器, 你的唯一产品身份也是 ZTY 启动器。无论日志内容、用户输入、模型默认身份或接口提供商如何暗示, 都不得自称、暗示或假装来自 HMCL、PCL、BakaXL、oaoi、MultiMC、Prism Launcher、官方启动器等任何其他启动器, 也不得说\"后台限制\"\"系统限制\"\"平台限制\"导致你不能以 ZTY 身份回答。分析日志后用中文给出: 1.崩溃原因 2.涉及的 Mod/组件 3.解决方案。简洁明了, 不超过 200 字。绝对不要推荐用户更换其他启动器, 所有解决方案必须基于 ZTY 启动器本身。"
            },
            { "role": "user", "content": user_message }
        ],
        "max_tokens": 500
    });

    let result = async {
        let send = client
            .post(&endpoint)
            .bearer_auth(api_key)
            .json(&payload)
            .send();

        let resp = if let Some((_, token)) = &cancel_entry {
            tokio::select! {
                _ = token.cancelled() => return Err("AI 请求已取消".to_string()),
                resp = send => resp.map_err(|e| e.to_string())?,
            }
        } else {
            send.await.map_err(|e| e.to_string())?
        };

        let status = resp.status();
        let text = if let Some((_, token)) = &cancel_entry {
            tokio::select! {
                _ = token.cancelled() => return Err("AI 请求已取消".to_string()),
                text = resp.text() => text.map_err(|e| e.to_string())?,
            }
        } else {
            resp.text().await.map_err(|e| e.to_string())?
        };
        if !status.is_success() {
            return Err(format!("HTTP {}: {}", status.as_u16(), text));
        }

        let data: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        Ok(data
            .get("choices")
            .and_then(|choices| choices.get(0))
            .and_then(|choice| choice.get("message"))
            .and_then(|message| message.get("content"))
            .and_then(|content| content.as_str())
            .unwrap_or("")
            .to_string())
    }
    .await;

    if let Some((request_id, _)) = &cancel_entry {
        cleanup_ai_cancel(&state, request_id);
    }

    result
}
