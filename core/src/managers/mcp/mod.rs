//! 内置 MCP (Model Context Protocol) 服务器
//!
//! 通过 HTTP (Streamable HTTP 传输) 向本机或局域网内的 AI 客户端暴露启动器能力.
//! 前端 WebView 作为命令执行器: 服务器收到 `tools/call` 后向后端前端推送
//! `mcp_invoke_request` 事件, 前端调用对应 Tauri 命令后再通过
//! `mcp_invoke_response` 回传结果, 因此可以覆盖启动器的全部功能.

pub mod server;
pub mod tools;

use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::oneshot;

/// 前端桥接结果
pub type BridgeResult = Result<serde_json::Value, String>;
pub type BridgeSender = oneshot::Sender<BridgeResult>;

/// 正在运行的服务器
pub struct RunningServer {
    pub handle: tokio::task::JoinHandle<()>,
    pub port: u16,
    pub allow_lan: bool,
    pub allow_write: bool,
    pub token: String,
}

/// MCP 服务器全局状态
pub struct McpState {
    pub running: Mutex<Option<RunningServer>>,
    pub pending: Arc<Mutex<HashMap<String, BridgeSender>>>,
}

impl McpState {
    pub fn new() -> Self {
        Self {
            running: Mutex::new(None),
            pending: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn stop(&self) {
        if let Some(server) = self.running.lock().take() {
            server.handle.abort();
            tracing::info!("[MCP] 服务器已停止 (端口 {})", server.port);
        }
        self.pending.lock().clear();
    }

    pub fn is_running(&self) -> bool {
        self.running.lock().is_some()
    }
}

impl Default for McpState {
    fn default() -> Self {
        Self::new()
    }
}

/// 返回给前端的服务器状态
#[derive(Debug, Clone, Serialize)]
pub struct McpStatus {
    pub running: bool,
    pub port: u16,
    pub allow_lan: bool,
    pub allow_write: bool,
    pub token: String,
    pub local_url: String,
    pub lan_url: String,
    pub tool_count: usize,
}

impl McpStatus {
    pub fn from_state(state: &McpState) -> Self {
        let guard = state.running.lock();
        let (running, port, allow_lan, allow_write, token) = match guard.as_ref() {
            Some(server) => (
                true,
                server.port,
                server.allow_lan,
                server.allow_write,
                server.token.clone(),
            ),
            None => (false, 0, false, false, String::new()),
        };
        let local_url = if running {
            format!("http://127.0.0.1:{}/mcp", port)
        } else {
            String::new()
        };
        let lan_url = if running && allow_lan {
            match crate::managers::netplay::get_local_addrs().into_iter().next() {
                Some(ip) => format!("http://{}:{}/mcp", ip, port),
                None => String::new(),
            }
        } else {
            String::new()
        };
        Self {
            running,
            port,
            allow_lan,
            allow_write,
            token,
            local_url,
            lan_url,
            tool_count: tools::tool_count(),
        }
    }
}
