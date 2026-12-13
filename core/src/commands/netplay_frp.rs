//! FRP 联机 (xtcp 房主/访客穿透)
//!
//! 与「网络映射」共用 frpc 客户端能力, 但独立于映射隧道运行.
//! 不需要 MSL 平台登录: 默认穿透服务器地址从 MSL 公共接口读取 (无需登录),
//! 用户也可以自行填写 frps 地址.

use serde::Serialize;
use tauri::{AppHandle, State};

use crate::managers::frp_client::{
    self, build_xtcp_host_toml, build_xtcp_visitor_toml, frp_instance_dir, FrpRuntime, FrpcKind,
};

const NETPLAY_FRP_LOG_EVENT: &str = "netplay_frp_log";
const WORK_DIR_NAME: &str = "netplay-frp";

#[derive(Debug, Clone, Serialize)]
pub struct FrpNetplayInfo {
    pub active: bool,
    /// host | guest
    pub role: String,
    pub room: String,
    pub key: String,
    /// 房主: MC 端口; 访客: 本地隧道端口
    pub local_port: u16,
    pub server_addr: String,
    pub server_port: u16,
}

pub struct FrpNetplayRuntime {
    pub runtime: FrpRuntime,
    pub info: FrpNetplayInfo,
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
    }
}

/// 默认穿透服务器地址 (MSL 公共 P2P 服务器, 公开接口无需登录)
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

    // 先停掉已有连接
    {
        let mut guard = state.inner.lock().await;
        if let Some(mut existing) = guard.take() {
            let _ = existing.runtime.child.start_kill();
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
    let local_port = if role == "guest" {
        frp_client::pick_free_port(port)
    } else {
        port
    };

    let config_text = if role == "host" {
        build_xtcp_host_toml(
            server_addr.trim(),
            server_port,
            room.trim(),
            port,
            &actual_key,
        )
    } else {
        build_xtcp_visitor_toml(
            server_addr.trim(),
            server_port,
            room.trim(),
            local_port,
            &actual_key,
        )
    };
    std::fs::write(work_dir.join("frpc.toml"), config_text)
        .map_err(|e| format!("写入联机配置失败: {}", e))?;

    let runtime = frp_client::spawn_frpc(
        app_handle,
        &exe,
        &["-c".to_string(), "frpc.toml".to_string()],
        &work_dir,
        NETPLAY_FRP_LOG_EVENT,
        serde_json::json!({}),
    )?;

    let info = FrpNetplayInfo {
        active: true,
        role: role.to_string(),
        room: room.trim().to_string(),
        key: actual_key,
        local_port,
        server_addr: server_addr.trim().to_string(),
        server_port,
    };

    *state.inner.lock().await = Some(FrpNetplayRuntime {
        runtime,
        info: info.clone(),
    });
    Ok(info)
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
        Ok(None) => Ok(entry.info.clone()),
        _ => {
            let mut info = entry.info.clone();
            info.active = false;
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
    }
    Ok(true)
}
