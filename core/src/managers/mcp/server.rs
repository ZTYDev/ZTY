//! MCP HTTP 服务器 (Streamable HTTP 传输)
//!
//! 仅实现 MCP 必需的方法: initialize / ping / tools/list / tools/call,
//! 以及对未知方法的 JSON-RPC 错误响应.

use super::tools;
use super::{BridgeResult, BridgeSender};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
const BRIDGE_TIMEOUT_SECS: u64 = 180;

/// 允许的 CORS 头
const CORS_HEADERS: &str = "content-type, authorization, mcp-session-id, mcp-protocol-version, x-mcp-token";

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

async fn read_request(stream: &mut TcpStream) -> Result<HttpRequest, String> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    let header_end = loop {
        let read = stream
            .read(&mut chunk)
            .await
            .map_err(|e| format!("读取请求失败: {}", e))?;
        if read == 0 {
            return Err("连接已关闭".to_string());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(pos) = find_subsequence(&buffer, b"\r\n\r\n") {
            break pos + 4;
        }
        if buffer.len() > MAX_HEADER_BYTES {
            return Err("请求头过大".to_string());
        }
    };

    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_uppercase();
    let path = parts.next().unwrap_or("/").to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            headers.insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    let content_length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        return Err("请求体过大".to_string());
    }

    let mut body = buffer[header_end..].to_vec();
    while body.len() < content_length {
        let read = stream
            .read(&mut chunk)
            .await
            .map_err(|e| format!("读取请求体失败: {}", e))?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(content_length);

    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

async fn write_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    session_id: &str,
    body: &[u8],
) {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: {}\r\nAccess-Control-Expose-Headers: Mcp-Session-Id\r\nMcp-Session-Id: {}\r\n\r\n",
        status,
        reason,
        content_type,
        body.len(),
        CORS_HEADERS,
        session_id
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body).await;
    let _ = stream.flush().await;
}

fn is_authorized(request: &HttpRequest, token: &str) -> bool {
    if token.is_empty() {
        return true;
    }
    if let Some(auth) = request.headers.get("authorization") {
        if let Some(value) = auth.strip_prefix("Bearer ") {
            if value.trim() == token {
                return true;
            }
        }
    }
    if let Some(value) = request.headers.get("x-mcp-token") {
        if value.trim() == token {
            return true;
        }
    }
    if let Some((_, query)) = request.path.split_once('?') {
        for pair in query.split('&') {
            if let Some(value) = pair.strip_prefix("token=") {
                if value == token {
                    return true;
                }
            }
        }
    }
    false
}

/// 启动服务器主循环 (监听器已绑定)
pub async fn run(
    app: AppHandle,
    listener: TcpListener,
    token: String,
    pending: Arc<Mutex<HashMap<String, BridgeSender>>>,
    session_id: String,
) {
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                tracing::debug!("[MCP] 新连接: {}", peer);
                let app = app.clone();
                let token = token.clone();
                let pending = pending.clone();
                let session_id = session_id.clone();
                tokio::spawn(async move {
                    handle_connection(app, stream, token, pending, session_id).await;
                });
            }
            Err(e) => {
                tracing::warn!("[MCP] 接受连接失败: {}", e);
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

async fn handle_connection(
    app: AppHandle,
    mut stream: TcpStream,
    token: String,
    pending: Arc<Mutex<HashMap<String, BridgeSender>>>,
    session_id: String,
) {
    let request = match read_request(&mut stream).await {
        Ok(request) => request,
        Err(e) => {
            tracing::debug!("[MCP] 请求读取失败: {}", e);
            return;
        }
    };

    if request.method == "OPTIONS" {
        write_response(&mut stream, 204, "No Content", "text/plain", &session_id, b"").await;
        return;
    }

    let route = request.path.split('?').next().unwrap_or("/");

    if request.method == "GET" && route == "/health" {
        let body = json!({
            "name": "zty-launcher-mcp",
            "version": env!("CARGO_PKG_VERSION"),
            "status": "ok"
        })
        .to_string();
        write_response(&mut stream, 200, "OK", "application/json", &session_id, body.as_bytes()).await;
        return;
    }

    if request.method == "GET" {
        write_response(
            &mut stream,
            405,
            "Method Not Allowed",
            "text/plain",
            &session_id,
            b"MCP endpoint accepts POST JSON-RPC only",
        )
        .await;
        return;
    }

    if request.method != "POST" {
        write_response(&mut stream, 405, "Method Not Allowed", "text/plain", &session_id, b"").await;
        return;
    }

    if route != "/mcp" && route != "/" {
        write_response(&mut stream, 404, "Not Found", "text/plain", &session_id, b"Not Found").await;
        return;
    }

    if !is_authorized(&request, &token) {
        let body = json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": { "code": -32001, "message": "Unauthorized: 缺少或错误的访问令牌" }
        })
        .to_string();
        write_response(&mut stream, 401, "Unauthorized", "application/json", &session_id, body.as_bytes()).await;
        return;
    }

    let payload: Value = match serde_json::from_slice(&request.body) {
        Ok(value) => value,
        Err(e) => {
            let body = json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32700, "message": format!("解析 JSON 失败: {}", e) }
            })
            .to_string();
            write_response(&mut stream, 400, "Bad Request", "application/json", &session_id, body.as_bytes()).await;
            return;
        }
    };

    let response = match payload {
        Value::Array(items) => {
            let mut responses = Vec::new();
            for item in items {
                if let Some(response) = handle_message(item, &app, &pending).await {
                    responses.push(response);
                }
            }
            if responses.is_empty() {
                None
            } else {
                Some(Value::Array(responses))
            }
        }
        single => handle_message(single, &app, &pending).await,
    };

    match response {
        Some(value) => {
            let body = value.to_string();
            write_response(&mut stream, 200, "OK", "application/json", &session_id, body.as_bytes()).await;
        }
        None => {
            write_response(&mut stream, 202, "Accepted", "application/json", &session_id, b"").await;
        }
    }
}

async fn handle_message(
    message: Value,
    app: &AppHandle,
    pending: &Arc<Mutex<HashMap<String, BridgeSender>>>,
) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message
        .get("method")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let params = message.get("params").cloned().unwrap_or(Value::Null);

    // 通知类消息无需响应
    if id.is_none() || id.as_ref().map(|v| v.is_null()).unwrap_or(false) {
        if method == "notifications/initialized" {
            tracing::info!("[MCP] 客户端初始化完成");
        }
        return None;
    }
    let id = id.unwrap();

    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let protocol = params
                .get("protocolVersion")
                .and_then(|value| value.as_str())
                .unwrap_or("2025-06-18");
            Ok(json!({
                "protocolVersion": protocol,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": {
                    "name": "zty-launcher-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": "Zest To You 启动器 MCP 服务器。使用 launcher_list_commands 查看命令目录，使用 launcher_invoke 调用任意启动器功能。"
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tools::definitions()),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            match call_tool(name, arguments, app, pending).await {
                Ok(text) => Ok(json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false
                })),
                Err(e) => Ok(json!({
                    "content": [{ "type": "text", "text": e }],
                    "isError": true
                })),
            }
        }
        "resources/list" => Ok(json!({ "resources": [] })),
        "prompts/list" => Ok(json!({ "prompts": [] })),
        "shutdown" => Ok(json!({})),
        other => Err((-32601, format!("不支持的方法: {}", other))),
    };

    Some(match result {
        Ok(value) => json!({ "jsonrpc": "2.0", "id": id, "result": value }),
        Err((code, message)) => {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
        }
    })
}

async fn call_tool(
    name: &str,
    arguments: Value,
    app: &AppHandle,
    pending: &Arc<Mutex<HashMap<String, BridgeSender>>>,
) -> Result<String, String> {
    match name {
        "launcher_invoke" => {
            let command = arguments
                .get("command")
                .and_then(|value| value.as_str())
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| "缺少 command 参数".to_string())?;
            let args = arguments.get("args").cloned().unwrap_or(json!({}));
            let result = bridge_invoke(app, pending, command, args).await?;
            Ok(serde_json::to_string_pretty(&result).unwrap_or_else(|_| result.to_string()))
        }
        "launcher_list_commands" => Ok(tools::catalog_text()),
        "launcher_info" => {
            let info = json!({
                "name": "Zest To You",
                "version": env!("CARGO_PKG_VERSION"),
                "data_dir": crate::utils::get_app_base_dir().to_string_lossy().to_string(),
                "platform": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
                "tools": tools::tool_count()
            });
            Ok(serde_json::to_string_pretty(&info).unwrap_or_else(|_| info.to_string()))
        }
        "launcher_navigate" => {
            let path = arguments
                .get("path")
                .and_then(|value| value.as_str())
                .ok_or_else(|| "缺少 path 参数".to_string())?;
            app.emit("mcp_navigate", json!({ "path": path }))
                .map_err(|e| format!("通知界面失败: {}", e))?;
            Ok(format!("已请求启动器跳转到 {}", path))
        }
        other => Err(format!("未知工具: {}", other)),
    }
}

async fn bridge_invoke(
    app: &AppHandle,
    pending: &Arc<Mutex<HashMap<String, BridgeSender>>>,
    command: &str,
    args: Value,
) -> Result<Value, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let (sender, receiver) = tokio::sync::oneshot::channel::<BridgeResult>();

    pending.lock().insert(id.clone(), sender);

    let payload = json!({
        "id": id,
        "command": command,
        "args": args
    });

    if let Err(e) = app.emit("mcp_invoke_request", payload) {
        pending.lock().remove(&id);
        return Err(format!("发送调用请求失败: {}", e));
    }

    match tokio::time::timeout(Duration::from_secs(BRIDGE_TIMEOUT_SECS), receiver).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("启动器未响应调用请求".to_string()),
        Err(_) => {
            pending.lock().remove(&id);
            Err(format!(
                "启动器响应超时 ({} 秒), 请确认启动器窗口未被完全关闭",
                BRIDGE_TIMEOUT_SECS
            ))
        }
    }
}
