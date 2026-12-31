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

const CORS_HEADERS: &str = "content-type, authorization, mcp-session-id, mcp-protocol-version, x-mcp-token";

const ALLOWED_ORIGINS: &[&str] = &[
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
];

#[derive(Debug, Clone)]
struct ServerConfig {
    token: String,
    port: u16,
    allow_lan: bool,
    allow_write: bool,
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn check_origin(request: &HttpRequest) -> Result<Option<String>, ()> {
    match request.headers.get("origin") {
        None => Ok(None),
        Some(origin) => {
            let normalized = origin.trim().trim_end_matches('/').to_ascii_lowercase();
            if ALLOWED_ORIGINS.iter().any(|allowed| *allowed == normalized) {
                Ok(Some(origin.trim().to_string()))
            } else {
                Err(())
            }
        }
    }
}

fn is_valid_host(request: &HttpRequest, port: u16, allow_lan: bool) -> bool {
    let host = match request.headers.get("host") {
        Some(value) => value.trim().to_ascii_lowercase(),
        None => return false,
    };
    let (name, host_port) = if let Some(rest) = host.strip_prefix('[') {
        match rest.split_once(']') {
            Some((addr, tail)) => {
                let port_part = tail.strip_prefix(':').unwrap_or("");
                (format!("[{}]", addr), port_part.to_string())
            }
            None => return false,
        }
    } else {
        match host.rsplit_once(':') {
            Some((name, port_part)) => (name.to_string(), port_part.to_string()),
            None => (host.clone(), String::new()),
        }
    };
    if host_port != port.to_string() {
        return false;
    }
    if name == "127.0.0.1" || name == "localhost" || name == "[::1]" {
        return true;
    }
    allow_lan && name.parse::<std::net::Ipv4Addr>().is_ok()
}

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
    origin: Option<&str>,
    body: &[u8],
) {
    let cors = match origin {
        Some(value) => format!(
            "Access-Control-Allow-Origin: {}\r\nVary: Origin\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: {}\r\nAccess-Control-Expose-Headers: Mcp-Session-Id\r\n",
            value, CORS_HEADERS
        ),
        None => String::new(),
    };
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n{}Mcp-Session-Id: {}\r\n\r\n",
        status,
        reason,
        content_type,
        body.len(),
        cors,
        session_id
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body).await;
    let _ = stream.flush().await;
}

fn is_authorized(request: &HttpRequest, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let expected = token.as_bytes();
    if let Some(auth) = request.headers.get("authorization") {
        if let Some(value) = auth.strip_prefix("Bearer ") {
            if constant_time_eq(value.trim().as_bytes(), expected) {
                return true;
            }
        }
    }
    if let Some(value) = request.headers.get("x-mcp-token") {
        if constant_time_eq(value.trim().as_bytes(), expected) {
            return true;
        }
    }
    false
}

/// 启动服务器主循环 (监听器已绑定)
pub async fn run(
    app: AppHandle,
    listener: TcpListener,
    token: String,
    port: u16,
    allow_lan: bool,
    allow_write: bool,
    pending: Arc<Mutex<HashMap<String, BridgeSender>>>,
    session_id: String,
) {
    let config = ServerConfig {
        token,
        port,
        allow_lan,
        allow_write,
    };
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                tracing::debug!("[MCP] 新连接: {}", peer);
                let app = app.clone();
                let config = config.clone();
                let pending = pending.clone();
                let session_id = session_id.clone();
                tokio::spawn(async move {
                    handle_connection(app, stream, config, pending, session_id).await;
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
    config: ServerConfig,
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

    if !is_valid_host(&request, config.port, config.allow_lan) {
        write_response(
            &mut stream,
            400,
            "Bad Request",
            "text/plain",
            &session_id,
            None,
            b"Invalid Host header",
        )
        .await;
        return;
    }

    let origin = match check_origin(&request) {
        Ok(origin) => origin,
        Err(()) => {
            write_response(
                &mut stream,
                403,
                "Forbidden",
                "text/plain",
                &session_id,
                None,
                b"Origin not allowed",
            )
            .await;
            return;
        }
    };
    let origin_ref = origin.as_deref();

    if request.method == "OPTIONS" {
        write_response(&mut stream, 204, "No Content", "text/plain", &session_id, origin_ref, b"").await;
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
        write_response(&mut stream, 200, "OK", "application/json", &session_id, origin_ref, body.as_bytes()).await;
        return;
    }

    if request.method == "GET" {
        write_response(
            &mut stream,
            405,
            "Method Not Allowed",
            "text/plain",
            &session_id,
            origin_ref,
            b"MCP endpoint accepts POST JSON-RPC only",
        )
        .await;
        return;
    }

    if request.method != "POST" {
        write_response(&mut stream, 405, "Method Not Allowed", "text/plain", &session_id, origin_ref, b"").await;
        return;
    }

    if route != "/mcp" && route != "/" {
        write_response(&mut stream, 404, "Not Found", "text/plain", &session_id, origin_ref, b"Not Found").await;
        return;
    }

    let content_type_ok = request
        .headers
        .get("content-type")
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
        .unwrap_or(false);
    if !content_type_ok {
        let body = json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": { "code": -32600, "message": "Content-Type 必须为 application/json" }
        })
        .to_string();
        write_response(
            &mut stream,
            415,
            "Unsupported Media Type",
            "application/json",
            &session_id,
            origin_ref,
            body.as_bytes(),
        )
        .await;
        return;
    }

    if !is_authorized(&request, &config.token) {
        let body = json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": { "code": -32001, "message": "Unauthorized: 缺少或错误的访问令牌" }
        })
        .to_string();
        write_response(&mut stream, 401, "Unauthorized", "application/json", &session_id, origin_ref, body.as_bytes()).await;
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
            write_response(&mut stream, 400, "Bad Request", "application/json", &session_id, origin_ref, body.as_bytes()).await;
            return;
        }
    };

    let response = match payload {
        Value::Array(items) => {
            let mut responses = Vec::new();
            for item in items {
                if let Some(response) = handle_message(item, &app, &pending, &config).await {
                    responses.push(response);
                }
            }
            if responses.is_empty() {
                None
            } else {
                Some(Value::Array(responses))
            }
        }
        single => handle_message(single, &app, &pending, &config).await,
    };

    match response {
        Some(value) => {
            let body = value.to_string();
            write_response(&mut stream, 200, "OK", "application/json", &session_id, origin_ref, body.as_bytes()).await;
        }
        None => {
            write_response(&mut stream, 202, "Accepted", "application/json", &session_id, origin_ref, b"").await;
        }
    }
}

async fn handle_message(
    message: Value,
    app: &AppHandle,
    pending: &Arc<Mutex<HashMap<String, BridgeSender>>>,
    config: &ServerConfig,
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
            match call_tool(name, arguments, app, pending, config).await {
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
    config: &ServerConfig,
) -> Result<String, String> {
    match name {
        "launcher_invoke" => {
            let command = arguments
                .get("command")
                .and_then(|value| value.as_str())
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| "缺少 command 参数".to_string())?;
            let tier = match tools::command_tier(command) {
                Some(tier) => tier,
                None => {
                    tracing::warn!("[MCP] 审计: 拒绝未列入允许列表的命令 {}", command);
                    return Err(format!("命令 {} 不在 MCP 允许列表内", command));
                }
            };
            if tier == tools::CommandTier::Write && !config.allow_write {
                tracing::warn!("[MCP] 审计: 拒绝写操作命令 {} (未开启写操作)", command);
                return Err(format!("命令 {} 属于写操作，需在启动器 MCP 设置中开启「允许写操作」", command));
            }
            tracing::info!(
                "[MCP] 审计: 调用命令 {} ({})",
                command,
                if tier == tools::CommandTier::Write { "写" } else { "只读" }
            );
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
