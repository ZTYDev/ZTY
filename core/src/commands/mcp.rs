//! 内置 MCP 服务器的 Tauri 命令

use serde_json::Value;
use tauri::command;
use tauri::{AppHandle, State};
use tokio::net::TcpListener;

use crate::managers::mcp::server;
use crate::managers::mcp::{McpState, McpStatus, RunningServer};

/// 启动 MCP 服务器
#[command]
pub async fn mcp_start(
    app: AppHandle,
    state: State<'_, McpState>,
    port: u16,
    allow_lan: bool,
    token: String,
) -> Result<McpStatus, String> {
    if port < 1024 {
        return Err("端口需大于等于 1024".to_string());
    }
    if allow_lan && token.trim().is_empty() {
        return Err("开启局域网访问时必须设置访问令牌".to_string());
    }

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
    let token = token.trim().to_string();

    let handle = tokio::spawn(server::run(
        app,
        listener,
        token,
        pending,
        session_id,
    ));

    *state.running.lock() = Some(RunningServer {
        handle,
        port,
        allow_lan,
    });

    tracing::info!(
        "[MCP] 服务器已启动: {} (局域网: {})",
        address,
        allow_lan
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
