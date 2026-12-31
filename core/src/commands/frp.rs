//! 网络映射 (FRP 内网穿透)
//!
//! 两种模式, 都不需要登录 MSL 平台:
//! - custom  : 用户自己的 frps (地址/端口/Token), 本地生成 frpc.toml 后启动官方 frpc
//! - openfrp : 用户填 OpenFrp 访问令牌, 启动 OpenFrp 定制 frpc (`-u <token> -p <proxy_id>`)
//!
//! 隧道配置保存在 `<数据目录>/frp/config.json`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::managers::frp_client::{
    self, build_custom_toml, frp_dir, frp_instance_dir, FrpRuntime, FrpcKind,
};

const FRP_LOG_EVENT: &str = "frp_tunnel_log";

// ==================== 配置模型 ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FrpTunnel {
    pub id: String,
    pub name: String,
    /// custom | openfrp
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub server_addr: String,
    #[serde(default = "default_server_port")]
    pub server_port: u16,
    /// frps auth token (custom)
    #[serde(default)]
    pub token: String,
    #[serde(default = "default_local_ip")]
    pub local_ip: String,
    #[serde(default)]
    pub local_port: u16,
    #[serde(default)]
    pub remote_port: u16,
    /// tcp | udp
    #[serde(default = "default_protocol")]
    pub protocol: String,
    #[serde(default)]
    pub use_tls: bool,
    #[serde(default)]
    pub compression: bool,
    /// OpenFrp 代理 ID
    #[serde(default)]
    pub openfrp_proxy_id: String,
}

fn default_server_port() -> u16 {
    7000
}
fn default_local_ip() -> String {
    "127.0.0.1".to_string()
}
fn default_protocol() -> String {
    "tcp".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FrpConfig {
    #[serde(default)]
    pub openfrp_token: String,
    #[serde(default)]
    pub tunnels: Vec<FrpTunnel>,
}

fn config_path() -> std::path::PathBuf {
    frp_dir().join("config.json")
}

fn mask_secret(secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 4 {
        return "****".to_string();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("****{}", tail)
}

fn is_masked_secret(value: &str) -> bool {
    value.trim_start().starts_with("****")
}

fn validate_tunnel_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 64 {
        return Err("隧道 ID 不合法".to_string());
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("隧道 ID 只允许字母、数字、- 和 _".to_string());
    }
    Ok(())
}

fn decrypt_secret_or_empty(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    crate::managers::database::secret::decrypt_token_auto(value).unwrap_or_default()
}

fn load_config() -> FrpConfig {
    let path = config_path();
    if !path.exists() {
        return FrpConfig::default();
    }
    let mut config = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<FrpConfig>(&text).ok())
        .unwrap_or_default();
    config.openfrp_token = decrypt_secret_or_empty(&config.openfrp_token);
    for tunnel in &mut config.tunnels {
        tunnel.token = decrypt_secret_or_empty(&tunnel.token);
    }
    config
}

fn save_config_file(config: &FrpConfig) -> Result<(), String> {
    use crate::managers::database::secret::encrypt_token_auto;
    let dir = frp_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 FRP 目录失败: {}", e))?;
    for tunnel in &config.tunnels {
        validate_tunnel_id(&tunnel.id)?;
    }
    let mut stored = config.clone();
    if !stored.openfrp_token.trim().is_empty() {
        let encrypted = encrypt_token_auto(stored.openfrp_token.trim())?;
        if encrypted.starts_with("v1:") {
            stored.openfrp_token = encrypted;
        }
    }
    for tunnel in &mut stored.tunnels {
        if !tunnel.token.trim().is_empty() {
            let encrypted = encrypt_token_auto(tunnel.token.trim())?;
            if encrypted.starts_with("v1:") {
                tunnel.token = encrypted;
            }
        }
    }
    let text = serde_json::to_string_pretty(&stored).map_err(|e| e.to_string())?;
    let path = config_path();
    crate::utils::atomic_write(&path, text.as_bytes()).map_err(|e| format!("保存 FRP 配置失败: {}", e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

// ==================== 运行时状态 ====================

#[derive(Default)]
pub struct FrpState {
    pub runtimes: tokio::sync::Mutex<HashMap<String, FrpRuntime>>,
}

impl FrpState {
    pub fn new() -> Self {
        Self::default()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TunnelStatus {
    pub id: String,
    pub running: bool,
}

// ==================== 命令: 配置 ====================

#[tauri::command]
pub fn frp_get_config() -> FrpConfig {
    let mut config = load_config();
    config.openfrp_token = mask_secret(&config.openfrp_token);
    for tunnel in &mut config.tunnels {
        tunnel.token = mask_secret(&tunnel.token);
    }
    config
}

#[tauri::command]
pub fn frp_save_config(mut config: FrpConfig) -> Result<(), String> {
    let stored = load_config();
    let incoming_openfrp = config.openfrp_token.trim().to_string();
    if incoming_openfrp.is_empty() || is_masked_secret(&incoming_openfrp) {
        config.openfrp_token = stored.openfrp_token;
    } else {
        config.openfrp_token = incoming_openfrp;
    }
    for tunnel in &mut config.tunnels {
        validate_tunnel_id(&tunnel.id)?;
        let incoming_token = tunnel.token.trim().to_string();
        if incoming_token.is_empty() || is_masked_secret(&incoming_token) {
            tunnel.token = stored
                .tunnels
                .iter()
                .find(|t| t.id == tunnel.id)
                .map(|t| t.token.clone())
                .unwrap_or_default();
        } else {
            tunnel.token = incoming_token;
        }
    }
    save_config_file(&config)
}

/// 确保 frpc 客户端已下载, 返回可执行文件路径
#[tauri::command]
pub async fn frp_ensure_client(kind: String) -> Result<String, String> {
    let kind = FrpcKind::parse(&kind);
    let exe = frp_client::ensure_frpc(kind).await?;
    Ok(exe.to_string_lossy().to_string())
}

// ==================== 命令: 隧道控制 ====================

#[tauri::command]
pub async fn frp_start_tunnel(
    app_handle: AppHandle,
    state: State<'_, Arc<FrpState>>,
    tunnel_id: String,
) -> Result<(), String> {
    validate_tunnel_id(&tunnel_id)?;
    let config = load_config();
    let tunnel = config
        .tunnels
        .iter()
        .find(|t| t.id == tunnel_id)
        .cloned()
        .ok_or_else(|| "隧道不存在".to_string())?;

    if tunnel.local_port == 0 {
        return Err("请先填写本地端口".to_string());
    }

    // 已在运行则直接返回
    {
        let mut runtimes = state.runtimes.lock().await;
        if let Some(runtime) = runtimes.get_mut(&tunnel_id) {
            if runtime.child.try_wait().ok().flatten().is_none() {
                return Ok(());
            }
            runtimes.remove(&tunnel_id);
        }
    }

    let work_dir = frp_instance_dir(&tunnel_id);
    std::fs::create_dir_all(&work_dir).map_err(|e| format!("创建隧道目录失败: {}", e))?;
    let legacy_toml = work_dir.join("frpc.toml");
    if legacy_toml.is_file() {
        let _ = std::fs::remove_file(&legacy_toml);
    }

    let runtime = if tunnel.mode == "openfrp" {
        if config.openfrp_token.trim().is_empty() {
            return Err("请先填写 OpenFrp 访问令牌".to_string());
        }
        if tunnel.openfrp_proxy_id.trim().is_empty() {
            return Err("请先选择 OpenFrp 隧道".to_string());
        }
        let exe = frp_client::ensure_frpc(FrpcKind::OpenFrp).await?;
        let args = vec![
            "-u".to_string(),
            config.openfrp_token.trim().to_string(),
            "-p".to_string(),
            tunnel.openfrp_proxy_id.trim().to_string(),
        ];
        frp_client::spawn_frpc(
            &app_handle,
            &exe,
            &args,
            &work_dir,
            FRP_LOG_EVENT,
            serde_json::json!({ "tunnel_id": tunnel.id }),
        )?
    } else {
        if tunnel.server_addr.trim().is_empty() {
            return Err("请先填写 FRP 服务器地址".to_string());
        }
        if tunnel.remote_port == 0 {
            return Err("请先填写远程端口".to_string());
        }
        let exe = frp_client::ensure_frpc(FrpcKind::Official).await?;
        let toml_text = build_custom_toml(
            tunnel.server_addr.trim(),
            tunnel.server_port,
            tunnel.token.trim(),
            if tunnel.name.trim().is_empty() {
                &tunnel.id
            } else {
                tunnel.name.trim()
            },
            if tunnel.protocol.trim().is_empty() {
                "tcp"
            } else {
                tunnel.protocol.trim()
            },
            if tunnel.local_ip.trim().is_empty() {
                "127.0.0.1"
            } else {
                tunnel.local_ip.trim()
            },
            tunnel.local_port,
            tunnel.remote_port,
            tunnel.use_tls,
            tunnel.compression,
        );
        let config_file = frp_client::write_private_frpc_config(&toml_text)?;
        let args = vec![
            "-c".to_string(),
            config_file.to_string_lossy().into_owned(),
        ];
        match frp_client::spawn_frpc(
            &app_handle,
            &exe,
            &args,
            &work_dir,
            FRP_LOG_EVENT,
            serde_json::json!({ "tunnel_id": tunnel.id }),
        ) {
            Ok(mut rt) => {
                rt.config_path = Some(config_file);
                rt
            }
            Err(e) => {
                let _ = std::fs::remove_file(&config_file);
                return Err(e);
            }
        }
    };

    state.runtimes.lock().await.insert(tunnel_id, runtime);
    Ok(())
}

fn cleanup_runtime_files(runtime: &FrpRuntime, tunnel_id: &str) {
    if let Some(path) = &runtime.config_path {
        let _ = std::fs::remove_file(path);
    }
    if validate_tunnel_id(tunnel_id).is_ok() {
        let legacy = frp_instance_dir(tunnel_id).join("frpc.toml");
        if legacy.is_file() {
            let _ = std::fs::remove_file(&legacy);
        }
    }
}

#[tauri::command]
pub async fn frp_stop_tunnel(
    state: State<'_, Arc<FrpState>>,
    tunnel_id: String,
) -> Result<bool, String> {
    validate_tunnel_id(&tunnel_id)?;
    let removed = {
        let mut runtimes = state.runtimes.lock().await;
        runtimes.remove(&tunnel_id)
    };
    if let Some(mut runtime) = removed {
        let _ = runtime.child.start_kill();
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            runtime.child.wait(),
        )
        .await;
        cleanup_runtime_files(&runtime, &tunnel_id);
    } else {
        let legacy = frp_instance_dir(&tunnel_id).join("frpc.toml");
        if legacy.is_file() {
            let _ = std::fs::remove_file(&legacy);
        }
    }
    Ok(true)
}

#[tauri::command]
pub async fn frp_get_status(state: State<'_, Arc<FrpState>>) -> Result<Vec<TunnelStatus>, String> {
    let mut runtimes = state.runtimes.lock().await;
    let mut result = Vec::new();
    let mut stopped: Vec<String> = Vec::new();
    runtimes.retain(|id, runtime| {
        let running = runtime.child.try_wait().ok().flatten().is_none();
        result.push(TunnelStatus {
            id: id.clone(),
            running,
        });
        if !running {
            stopped.push(id.clone());
        }
        running
    });
    for id in stopped {
        let legacy = frp_instance_dir(&id).join("frpc.toml");
        if legacy.is_file() {
            let _ = std::fs::remove_file(&legacy);
        }
    }
    Ok(result)
}

#[tauri::command]
pub async fn frp_get_logs(
    state: State<'_, Arc<FrpState>>,
    tunnel_id: String,
) -> Result<Vec<String>, String> {
    validate_tunnel_id(&tunnel_id)?;
    let runtimes = state.runtimes.lock().await;
    Ok(runtimes
        .get(&tunnel_id)
        .map(|rt| rt.logs.lock().iter().cloned().collect())
        .unwrap_or_default())
}

#[tauri::command]
pub fn frp_open_dir(tunnel_id: Option<String>) -> Result<(), String> {
    let dir = match tunnel_id {
        Some(id) if !id.is_empty() => {
            validate_tunnel_id(&id)?;
            frp_instance_dir(&id)
        }
        _ => frp_dir(),
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败: {}", e))?;
    open_path(&dir)
}

fn open_path(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ==================== OpenFrp 开放接口 ====================

#[derive(Debug, Clone, Serialize)]
pub struct OpenFrpUser {
    pub username: String,
    pub email: String,
    pub used: i64,
    pub traffic: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenFrpProxy {
    pub id: String,
    pub name: String,
    pub proxy_type: String,
    pub local_port: u16,
    pub remote_port: u16,
    pub node: String,
}

fn openfrp_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent("ZestToYou/1.0")
        .build()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn openfrp_verify_token(token: String) -> Result<OpenFrpUser, String> {
    let trimmed = token.trim().to_string();
    let resolved = if trimmed.is_empty() || is_masked_secret(&trimmed) {
        load_config().openfrp_token.trim().to_string()
    } else {
        trimmed
    };
    if resolved.is_empty() {
        return Err("请填写 OpenFrp 访问令牌".to_string());
    }
    let client = openfrp_client()?;
    let resp = client
        .post("https://api.openfrp.net/frp/api/getUserInfo")
        .header("Authorization", resolved)
        .send()
        .await
        .map_err(|e| format!("请求 OpenFrp 失败: {}", e))?;
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析 OpenFrp 响应失败: {}", e))?;
    if json.get("flag").and_then(|v| v.as_bool()) != Some(true) {
        return Err(json
            .get("msg")
            .and_then(|v| v.as_str())
            .unwrap_or("OpenFrp 令牌无效")
            .to_string());
    }
    let data = json.get("data").cloned().unwrap_or_default();
    Ok(OpenFrpUser {
        username: data
            .get("username")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        email: data
            .get("email")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        used: data.get("used").and_then(|v| v.as_i64()).unwrap_or(0),
        traffic: data.get("traffic").and_then(|v| v.as_i64()).unwrap_or(0),
    })
}

#[tauri::command]
pub async fn openfrp_list_proxies(token: String) -> Result<Vec<OpenFrpProxy>, String> {
    let trimmed = token.trim().to_string();
    let resolved = if trimmed.is_empty() || is_masked_secret(&trimmed) {
        load_config().openfrp_token.trim().to_string()
    } else {
        trimmed
    };
    if resolved.is_empty() {
        return Err("请填写 OpenFrp 访问令牌".to_string());
    }
    let client = openfrp_client()?;
    let resp = client
        .post("https://api.openfrp.net/frp/api/getUserProxies")
        .header("Authorization", resolved)
        .send()
        .await
        .map_err(|e| format!("请求 OpenFrp 失败: {}", e))?;
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析 OpenFrp 响应失败: {}", e))?;
    if json.get("flag").and_then(|v| v.as_bool()) != Some(true) {
        return Err(json
            .get("msg")
            .and_then(|v| v.as_str())
            .unwrap_or("获取 OpenFrp 隧道列表失败")
            .to_string());
    }

    let list = json
        .get("data")
        .and_then(|d| d.get("list"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut proxies = Vec::new();
    for item in list {
        let id = item
            .get("id")
            .map(|v| match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        proxies.push(OpenFrpProxy {
            id,
            name: item
                .get("proxyName")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            proxy_type: item
                .get("proxyType")
                .and_then(|v| v.as_str())
                .unwrap_or("tcp")
                .to_string(),
            local_port: item
                .get("localPort")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u16,
            remote_port: item
                .get("remotePort")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u16,
            node: item
                .get("nodeName")
                .and_then(|v| v.as_str())
                .or_else(|| item.get("node").and_then(|v| v.as_str()))
                .unwrap_or("")
                .to_string(),
        });
    }
    Ok(proxies)
}
