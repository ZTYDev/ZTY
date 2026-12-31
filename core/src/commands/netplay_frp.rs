use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, State};

use crate::managers::frp_client::{
    self, build_stcp_host_toml, build_stcp_visitor_toml, frp_instance_dir, FrpRuntime, FrpcKind,
};
use crate::managers::netplay::game_port;

const NETPLAY_FRP_LOG_EVENT: &str = "netplay_frp_log";
const WORK_DIR_NAME: &str = "netplay-frp";

#[derive(Debug, Clone, Serialize)]
pub struct FrpNetplayInfo {
    pub active: bool,
    pub role: String,
    pub room: String,
    pub key: String,
    pub local_port: u16,
    pub server_addr: String,
    pub server_port: u16,
    pub ready: bool,
    pub game_port_ready: bool,
    pub message: String,
}

pub struct FrpNetplayRuntime {
    pub runtime: FrpRuntime,
    pub info: FrpNetplayInfo,
    pub game_target: game_port::GameTarget,
    pub forwarder: Option<tokio::task::JoinHandle<()>>,
}

#[derive(Default)]
pub struct FrpNetplayState {
    pub inner: tokio::sync::Mutex<Option<FrpNetplayRuntime>>,
}

impl FrpNetplayState {
    pub fn new() -> Self {
        Self::default()
    }
}

fn inactive_info() -> FrpNetplayInfo {
    FrpNetplayInfo {
        active: false,
        role: String::new(),
        room: String::new(),
        key: String::new(),
        local_port: 0,
        server_addr: String::new(),
        server_port: 0,
        ready: false,
        game_port_ready: false,
        message: String::new(),
    }
}

#[tauri::command]
pub async fn netplay_frp_default_server() -> Result<serde_json::Value, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent("ZestToYou/1.0")
        .build()
        .map_err(|e| e.to_string())?;
    let json: serde_json::Value = client
        .get("https://api.mslmc.cn/v4/software/p2p_server")
        .send()
        .await
        .map_err(|e| format!("获取联机服务器地址失败: {}", e))?
        .json()
        .await
        .map_err(|e| format!("解析联机服务器地址失败: {}", e))?;
    let data = json.get("data").cloned().unwrap_or_default();
    let addr = data
        .get("ip")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let port = data
        .get("port")
        .and_then(|v| v.as_u64())
        .unwrap_or(7000) as u16;
    Ok(serde_json::json!({ "addr": addr, "port": port }))
}

#[tauri::command]
pub async fn netplay_frp_start_host(
    app_handle: AppHandle,
    state: State<'_, std::sync::Arc<FrpNetplayState>>,
    room: String,
    port: u16,
    key: String,
    server_addr: String,
    server_port: u16,
) -> Result<FrpNetplayInfo, String> {
    start_impl(
        &app_handle,
        &state,
        "host",
        &room,
        port,
        &key,
        &server_addr,
        server_port,
    )
    .await
}

#[tauri::command]
pub async fn netplay_frp_start_guest(
    app_handle: AppHandle,
    state: State<'_, std::sync::Arc<FrpNetplayState>>,
    room: String,
    local_port: u16,
    key: String,
    server_addr: String,
    server_port: u16,
) -> Result<FrpNetplayInfo, String> {
    start_impl(
        &app_handle,
        &state,
        "guest",
        &room,
        local_port,
        &key,
        &server_addr,
        server_port,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn start_impl(
    app_handle: &AppHandle,
    state: &State<'_, std::sync::Arc<FrpNetplayState>>,
    role: &str,
    room: &str,
    port: u16,
    key: &str,
    server_addr: &str,
    server_port: u16,
) -> Result<FrpNetplayInfo, String> {
    if room.trim().is_empty() {
        return Err("请填写房间名".to_string());
    }
    if server_addr.trim().is_empty() {
        return Err("请填写 FRP 服务器地址".to_string());
    }
    if port == 0 {
        return Err(if role == "host" {
            "请填写 Minecraft 端口".to_string()
        } else {
            "请填写本地端口".to_string()
        });
    }

    {
        let mut guard = state.inner.lock().await;
        if let Some(mut existing) = guard.take() {
            let _ = existing.runtime.child.start_kill();
            if let Some(handle) = existing.forwarder {
                handle.abort();
            }
        }
    }

    let exe = frp_client::ensure_frpc(FrpcKind::Official).await?;
    let work_dir = frp_instance_dir(WORK_DIR_NAME);
    std::fs::create_dir_all(&work_dir).map_err(|e| format!("创建目录失败: {}", e))?;

    let actual_key = if key.trim().is_empty() {
        format!("{:06}", rand::random::<u32>() % 1_000_000)
    } else {
        key.trim().to_string()
    };
    let mut local_port = if role == "guest" {
        frp_client::pick_free_port(port)
    } else {
        port
    };

    let (frp_local_port, forwarder) = if role == "host" {
        let (forward_port, handle) = game_port::start_dynamic_forwarder(port)
            .await
            .map_err(|e| format!("创建游戏端口转发失败: {}", e))?;
        (forward_port, Some(handle))
    } else {
        (local_port, None)
    };

    let config_text = if role == "host" {
        build_stcp_host_toml(
            server_addr.trim(),
            server_port,
            room.trim(),
            frp_local_port,
            &actual_key,
        )
    } else {
        build_stcp_visitor_toml(
            server_addr.trim(),
            server_port,
            room.trim(),
            local_port,
            &actual_key,
        )
    };
    let legacy_toml = work_dir.join("frpc.toml");
    if legacy_toml.is_file() {
        let _ = std::fs::remove_file(&legacy_toml);
    }
    let config_file = frp_client::write_private_frpc_config(&config_text)
        .map_err(|e| format!("写入联机配置失败: {}", e))?;

    let mut runtime = match frp_client::spawn_frpc(
        app_handle,
        &exe,
        &[
            "-c".to_string(),
            config_file.to_string_lossy().into_owned(),
        ],
        &work_dir,
        NETPLAY_FRP_LOG_EVENT,
        serde_json::json!({}),
    ) {
        Ok(rt) => {
            let mut rt = rt;
            rt.config_path = Some(config_file);
            rt
        }
        Err(e) => {
            let _ = std::fs::remove_file(&config_file);
            return Err(e);
        }
    };

    let success_markers: &[&str] = if role == "host" {
        &["启动隧道成功", "start proxy success"]
    } else {
        &["启动访问端成功", "start visitor success"]
    };
    let mut startup_error = None;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        if runtime
            .child
            .try_wait()
            .map_err(|e| format!("检查 frpc 进程失败: {}", e))?
            .is_some()
        {
            startup_error = Some("frpc 已退出".to_string());
            break;
        }
        let ready = {
            let logs = runtime.logs.lock();
            if let Some(line) = logs.iter().rev().find(|line| is_frp_error(line)) {
                startup_error = Some(clean_frp_error(line));
                false
            } else {
                logs.iter()
                    .any(|line| success_markers.iter().any(|marker| line.contains(marker)))
            }
        };
        if startup_error.is_some() {
            break;
        }
        if ready {
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            startup_error = Some("等待 FRP 隧道注册超时".to_string());
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }

    if let Some(error) = startup_error {
        let logs = runtime.logs.lock();
        let detail = logs
            .iter()
            .rev()
            .find(|line| is_frp_error(line))
            .map(|line| clean_frp_error(line))
            .unwrap_or(error);
        drop(logs);
        let _ = runtime.child.start_kill();
        if let Some(handle) = forwarder {
            handle.abort();
        }
        return Err(format!("FRP 联机启动失败：{}", detail));
    }

    let target = game_port::GameTarget::new(port);
    let game_status = if role == "host" {
        target.resolve().await
    } else {
        game_port::GamePortStatus {
            port: local_port,
            listening: game_port::is_listening(local_port).await,
        }
    };
    if role == "host" {
        local_port = game_status.port;
    }
    let message = if role == "host" && !game_status.listening {
        format!(
            "隧道已连接，但 Minecraft 端口 {} 尚未监听；请先在游戏中对局域网开放，或填写正确的服务器端口",
            game_status.port
        )
    } else if role == "host" {
        format!("隧道已就绪，好友连接房间 {} 后即可进入游戏", room.trim())
    } else {
        format!("隧道已就绪，在 Minecraft 中连接 127.0.0.1:{}", local_port)
    };

    let info = FrpNetplayInfo {
        active: true,
        role: role.to_string(),
        room: room.trim().to_string(),
        key: actual_key,
        local_port,
        server_addr: server_addr.trim().to_string(),
        server_port,
        ready: true,
        game_port_ready: game_status.listening,
        message,
    };

    *state.inner.lock().await = Some(FrpNetplayRuntime {
        runtime,
        info: info.clone(),
        game_target: target,
        forwarder,
    });
    Ok(info)
}

fn is_frp_error(line: &str) -> bool {
    let lower = line.to_lowercase();
    line.contains("[E]")
        || lower.contains("login to server failed")
        || lower.contains("connect to server error")
        || lower.contains("start proxy error")
        || lower.contains("start visitor error")
        || lower.contains("proxy already exists")
        || lower.contains("authentication failed")
        || line.contains("启动隧道失败")
        || line.contains("启动访问端失败")
}

fn clean_frp_error(line: &str) -> String {
    line.split("] ")
        .last()
        .unwrap_or(line)
        .trim()
        .chars()
        .take(500)
        .collect()
}

#[tauri::command]
pub async fn netplay_frp_status(
    state: State<'_, std::sync::Arc<FrpNetplayState>>,
) -> Result<FrpNetplayInfo, String> {
    let mut guard = state.inner.lock().await;
    let Some(entry) = guard.as_mut() else {
        return Ok(inactive_info());
    };
    match entry.runtime.child.try_wait() {
        Ok(None) => {
            if entry.info.role == "host" {
                let status = entry.game_target.resolve_cached().await;
                entry.info.local_port = status.port;
                entry.info.game_port_ready = status.listening;
                entry.info.message = if status.listening {
                    format!("隧道已就绪，当前游戏端口 {} 可连接", status.port)
                } else {
                    format!(
                        "隧道已连接，但 Minecraft 端口 {} 尚未监听；请先在游戏中对局域网开放，或填写正确的服务器端口",
                        status.port
                    )
                };
            }
            Ok(entry.info.clone())
        }
        _ => {
            let mut info = entry.info.clone();
            info.active = false;
            info.ready = false;
            info.message = "frpc 已退出，联机中断".to_string();
            if let Some(handle) = entry.forwarder.take() {
                handle.abort();
            }
            guard.take();
            Ok(info)
        }
    }
}

#[tauri::command]
pub async fn netplay_frp_logs(
    state: State<'_, std::sync::Arc<FrpNetplayState>>,
) -> Result<Vec<String>, String> {
    let guard = state.inner.lock().await;
    Ok(guard
        .as_ref()
        .map(|entry| entry.runtime.logs.lock().iter().cloned().collect())
        .unwrap_or_default())
}

#[tauri::command]
pub async fn netplay_frp_stop(
    state: State<'_, std::sync::Arc<FrpNetplayState>>,
) -> Result<bool, String> {
    let mut guard = state.inner.lock().await;
    if let Some(mut entry) = guard.take() {
        let _ = entry.runtime.child.start_kill();
        if let Some(handle) = entry.forwarder {
            handle.abort();
        }
    }
    Ok(true)
}
