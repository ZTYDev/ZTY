//! 内置 MCP 服务器的 Tauri 命令

use serde_json::Value;
use tauri::command;
use tauri::{AppHandle, State};
use tokio::net::TcpListener;

use crate::managers::mcp::server;
use crate::managers::mcp::{McpState, McpStatus, RunningServer};
use rand::RngCore;

fn generate_token() -> String {
    let mut bytes = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// 启动 MCP 服务器
#[command]
pub async fn mcp_start(
    app: AppHandle,
    state: State<'_, McpState>,
    port: u16,
    allow_lan: bool,
    token: String,
    allow_write: Option<bool>,
) -> Result<McpStatus, String> {
    if port < 1024 {
        return Err("端口需大于等于 1024".to_string());
    }
    let provided = token.trim().to_string();
    if provided.len() > 256 {
        return Err("访问令牌过长".to_string());
    }
    if !provided.is_empty() && provided.len() < 16 {
        return Err("访问令牌长度至少为 16 个字符".to_string());
    }
    let effective_token = if provided.is_empty() {
        generate_token()
    } else {
        provided
    };
    let allow_write = allow_write.unwrap_or(false);

    let was_running = state.is_running();
    state.stop();
    if was_running {
        // abort 后监听器释放端口是异步的, 稍等再绑定避免同端口重启失败
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }

    let address = if allow_lan {
        format!("0.0.0.0:{}", port)
    } else {
        format!("127.0.0.1:{}", port)
    };

    let listener = TcpListener::bind(&address)
        .await
        .map_err(|e| format!("端口 {} 绑定失败: {}", port, e))?;

    let session_id = uuid::Uuid::new_v4().to_string();
    let pending = state.pending.clone();

    let handle = tokio::spawn(server::run(
        app,
        listener,
        effective_token.clone(),
        port,
        allow_lan,
        allow_write,
        pending,
        session_id,
    ));

    *state.running.lock() = Some(RunningServer {
        handle,
        port,
        allow_lan,
        allow_write,
        token: effective_token,
    });

    tracing::info!(
        "[MCP] 服务器已启动: {} (局域网: {}, 写操作: {})",
        address,
        allow_lan,
        allow_write
    );

    Ok(McpStatus::from_state(state.inner()))
}

/// 停止 MCP 服务器
#[command]
pub fn mcp_stop(state: State<'_, McpState>) -> McpStatus {
    state.stop();
    McpStatus::from_state(state.inner())
}

/// 获取 MCP 服务器状态
#[command]
pub fn mcp_get_status(state: State<'_, McpState>) -> McpStatus {
    McpStatus::from_state(state.inner())
}

/// 前端执行完命令后回传结果
#[command]
pub fn mcp_invoke_response(
    state: State<'_, McpState>,
    id: String,
    ok: bool,
    data: Option<Value>,
    error: Option<String>,
) -> Result<(), String> {
    let sender = state.pending.lock().remove(&id);
    match sender {
        Some(sender) => {
            let result = if ok {
                Ok(data.unwrap_or(Value::Null))
            } else {
                Err(error.unwrap_or_else(|| "命令执行失败".to_string()))
            };
            sender.send(result).map_err(|_| "调用方已断开".to_string())
        }
        None => Err("找不到对应的调用请求 (可能已超时)".to_string()),
    }
}
