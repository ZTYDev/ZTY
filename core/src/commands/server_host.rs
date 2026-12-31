//! 开服务器 (服务端核心下载 + 实例管理 + 进程控制)
//!
//! 服务端核心列表与下载走 MSL 公共下载接口 `https://api.mslmc.cn/v4`
//! (公开只读接口, 不需要登录任何平台账号), 失败时提示用户检查网络.
//!
//! 实例配置保存在 `<数据目录>/server_host/servers.json`,
//! 每个实例的服务器目录默认为 `<数据目录>/servers/<id>`.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

const API_BASE: &str = "https://api.mslmc.cn/v4";
const CORE_PROGRESS_EVENT: &str = "server_core_progress";
const SERVER_LOG_EVENT: &str = "server_host_log";
const SERVER_EXIT_EVENT: &str = "server_host_exit";

// ==================== 数据模型 ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ServerInstance {
    pub id: String,
    pub name: String,
    /// 服务器目录 (绝对路径)
    pub dir: String,
    /// 核心类型: vanilla / paper / fabric / forge / neoforge ...
    pub core_type: String,
    pub mc_version: String,
    /// 核心文件: 普通 jar 文件名, 或 `@libraries/.../win_args.txt`
    pub core_file: String,
    #[serde(default)]
    pub java_path: String,
    #[serde(default = "default_memory")]
    pub memory_mb: u32,
    #[serde(default)]
    pub jvm_args: String,
    #[serde(default = "default_port")]
    pub port: u16,
}

fn default_memory() -> u32 {
    2048
}
fn default_port() -> u16 {
    25565
}

pub struct ServerRuntime {
    pub pid: u32,
    pub stdin: Arc<tokio::sync::Mutex<Option<tokio::process::ChildStdin>>>,
    pub logs: Arc<parking_lot::Mutex<VecDeque<String>>>,
    pub running: Arc<AtomicBool>,
    pub started_at: chrono::DateTime<chrono::Local>,
}

pub struct ServerHostState {
    pub servers: parking_lot::Mutex<Vec<ServerInstance>>,
    pub runtimes: tokio::sync::Mutex<HashMap<String, ServerRuntime>>,
}

impl ServerHostState {
    pub fn new() -> Self {
        Self {
            servers: parking_lot::Mutex::new(load_servers()),
            runtimes: tokio::sync::Mutex::new(HashMap::new()),
        }
    }
}

impl Default for ServerHostState {
    fn default() -> Self {
        Self::new()
    }
}

fn data_dir() -> PathBuf {
    crate::utils::get_app_base_dir().join("server_host")
}

fn servers_root() -> PathBuf {
    crate::utils::get_app_base_dir().join("servers")
}

fn is_authorized_server_dir(canonical: &Path) -> bool {
    let root_ok = servers_root()
        .canonicalize()
        .map(|root| canonical.starts_with(&root))
        .unwrap_or(false);
    if root_ok {
        return true;
    }
    crate::commands::dialog::approved_directory_roots()
        .iter()
        .filter_map(|p| p.canonicalize().ok())
        .any(|root| canonical.starts_with(&root))
}

fn authorize_server_dir(dir: &Path) -> Result<PathBuf, String> {
    if !dir.is_dir() {
        return Err(format!("服务器目录不存在: {}", dir.display()));
    }
    let canonical = dir
        .canonicalize()
        .map_err(|e| format!("服务器目录无效: {}", e))?;
    if !is_authorized_server_dir(&canonical) {
        return Err("服务器目录不在允许范围内".to_string());
    }
    Ok(canonical)
}

fn resolve_core_file(dir: &Path, core_file: &str) -> Result<PathBuf, String> {
    let raw = core_file.strip_prefix('@').unwrap_or(core_file);
    if raw.trim().is_empty() {
        return Err("未检测到服务端核心文件".to_string());
    }
    let rel = Path::new(raw);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        return Err("核心文件路径不合法".to_string());
    }
    let base = dir
        .canonicalize()
        .map_err(|e| format!("服务器目录无效: {}", e))?;
    let target = dir
        .join(rel)
        .canonicalize()
        .map_err(|e| format!("核心文件不存在: {}", e))?;
    if !target.starts_with(&base) || !target.is_file() {
        return Err("核心文件不在服务器目录内".to_string());
    }
    Ok(target)
}

fn servers_path() -> PathBuf {
    data_dir().join("servers.json")
}

fn load_servers() -> Vec<ServerInstance> {
    let path = servers_path();
    if !path.exists() {
        return Vec::new();
    }
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<ServerInstance>>(&text).ok())
        .unwrap_or_default()
}

fn persist_servers(servers: &[ServerInstance]) -> Result<(), String> {
    std::fs::create_dir_all(data_dir()).map_err(|e| format!("创建目录失败: {}", e))?;
    let text = serde_json::to_string_pretty(servers).map_err(|e| e.to_string())?;
    std::fs::write(servers_path(), text).map_err(|e| format!("保存服务器配置失败: {}", e))
}

// ==================== 进度事件 ====================

fn emit_progress(app: &AppHandle, id: &str, stage: &str, file: &str, percent: u8) {
    let _ = app.emit(
        CORE_PROGRESS_EVENT,
        serde_json::json!({
            "id": id,
            "stage": stage,
            "file": file,
            "percent": percent,
        }),
    );
}

// ==================== HTTP 工具 ====================

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .connect_timeout(std::time::Duration::from_secs(15))
        .user_agent("ZestToYou/1.0")
        .build()
        .map_err(|e| e.to_string())
}

async fn api_json(url: &str) -> Result<serde_json::Value, String> {
    let client = http_client()?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("请求核心列表失败: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("请求核心列表失败: HTTP {}", resp.status()));
    }
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析核心列表失败: {}", e))?;
    if let Some(code) = json.get("code").and_then(|v| v.as_i64()) {
        if code != 200 {
            let msg = json
                .get("msg")
                .and_then(|v| v.as_str())
                .unwrap_or("接口返回错误");
            return Err(msg.to_string());
        }
    }
    Ok(json)
}

// ==================== 核心列表 ====================

#[derive(Debug, Clone, Serialize)]
pub struct CoreVersionInfo {
    pub description: String,
    pub versions: Vec<String>,
}

#[tauri::command]
pub async fn server_host_core_types() -> Result<Vec<String>, String> {
    match api_json(&format!("{}/mirrors?view=list", API_BASE)).await {
        Ok(json) => {
            let types = json
                .get("data")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        // spongeforge 需要额外安装 Forge 并把本体放进 mods, 暂不支持
                        .filter(|name| name != "spongeforge")
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if types.is_empty() {
                Err("核心列表为空, 请稍后重试".to_string())
            } else {
                Ok(types)
            }
        }
        Err(e) => Err(e),
    }
}

#[tauri::command]
pub async fn server_host_core_versions(core: String) -> Result<CoreVersionInfo, String> {
    let json = api_json(&format!("{}/mirrors/{}", API_BASE, core)).await?;
    let data = json.get("data").cloned().unwrap_or_default();
    let mut versions = data
        .get("versions")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    sort_versions_desc(&mut versions);
    Ok(CoreVersionInfo {
        description: data
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        versions,
    })
}

#[tauri::command]
pub async fn server_host_core_builds(core: String, version: String) -> Result<Vec<String>, String> {
    let json = api_json(&format!("{}/mirrors/{}/{}", API_BASE, core, version)).await?;
    let data = json.get("data").cloned().unwrap_or_default();
    let mut builds: Vec<String> = data
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    if builds.is_empty() {
        builds.push("latest".to_string());
    }
    let has_latest = builds.iter().any(|b| b == "latest");
    sort_versions_desc(&mut builds);
    if has_latest {
        builds.retain(|b| b != "latest");
        builds.insert(0, "latest".to_string());
    }
    Ok(builds)
}

/// 版本号自然排序 (数字段按数值比较), 并倒序
fn sort_versions_desc(versions: &mut [String]) {
    versions.sort_by(|a, b| {
        version_key(b)
            .cmp(&version_key(a))
            .then_with(|| b.cmp(a))
    });
}

fn version_key(version: &str) -> Vec<i64> {
    version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<i64>().unwrap_or(0))
        .collect()
}

// ==================== 实例 CRUD ====================

#[tauri::command]
pub fn server_host_list(state: State<'_, Arc<ServerHostState>>) -> Vec<ServerInstance> {
    state.servers.lock().clone()
}

#[derive(Debug, Deserialize)]
pub struct CreateServerRequest {
    pub name: String,
    pub dir: String,
    pub core_type: String,
    pub mc_version: String,
    #[serde(default)]
    pub build: String,
    pub port: u16,
    #[serde(default)]
    pub memory_mb: u32,
    #[serde(default)]
    pub java_path: String,
    #[serde(default)]
    pub jvm_args: String,
}

#[tauri::command]
pub async fn server_host_create(
    app_handle: AppHandle,
    state: State<'_, Arc<ServerHostState>>,
    request: CreateServerRequest,
) -> Result<ServerInstance, String> {
    if request.name.trim().is_empty() {
        return Err("请填写服务器名称".to_string());
    }
    if request.core_type.trim().is_empty() || request.mc_version.trim().is_empty() {
        return Err("请选择服务端核心与游戏版本".to_string());
    }

    let id = uuid::Uuid::new_v4()
        .to_string()
        .split('-')
        .next()
        .unwrap_or("server")
        .to_string();

    let custom_dir = !request.dir.trim().is_empty();
    let mut dir = if custom_dir {
        PathBuf::from(request.dir.trim())
    } else {
        servers_root().join(&id)
    };
    if custom_dir {
        dir = authorize_server_dir(&dir)?;
    } else {
        std::fs::create_dir_all(&dir).map_err(|e| format!("创建服务器目录失败: {}", e))?;
    }

    emit_progress(&app_handle, &id, "preparing", "", 0);

    let core_file = install_core(
        &app_handle,
        &id,
        &dir,
        request.core_type.trim(),
        request.mc_version.trim(),
        request.build.trim(),
        &request.java_path,
    )
    .await?;

    prepare_instance_files(&dir, request.port)?;

    let instance = ServerInstance {
        id,
        name: request.name.trim().to_string(),
        dir: dir.to_string_lossy().to_string(),
        core_type: request.core_type.trim().to_string(),
        mc_version: request.mc_version.trim().to_string(),
        core_file,
        java_path: request.java_path.trim().to_string(),
        memory_mb: if request.memory_mb == 0 {
            default_memory()
        } else {
            request.memory_mb
        },
        jvm_args: request.jvm_args.trim().to_string(),
        port: request.port,
    };

    {
        let mut servers = state.servers.lock();
        servers.push(instance.clone());
        persist_servers(&servers)?;
    }

    emit_progress(&app_handle, &instance.id, "completed", "", 100);
    Ok(instance)
}

#[tauri::command]
pub fn server_host_update(
    state: State<'_, Arc<ServerHostState>>,
    instance: ServerInstance,
) -> Result<ServerInstance, String> {
    let mut servers = state.servers.lock();
    let target = servers
        .iter_mut()
        .find(|s| s.id == instance.id)
        .ok_or_else(|| "服务器不存在".to_string())?;
    let mut updated = instance;
    updated.id = target.id.clone();
    updated.dir = target.dir.clone();
    updated.core_file = target.core_file.clone();
    *target = updated.clone();
    persist_servers(&servers)?;
    Ok(updated)
}

#[tauri::command]
pub async fn server_host_delete(
    state: State<'_, Arc<ServerHostState>>,
    id: String,
    delete_files: bool,
) -> Result<(), String> {
    // 先停掉运行中的实例
    {
        let mut runtimes = state.runtimes.lock().await;
        if let Some(runtime) = runtimes.remove(&id) {
            let _ = runtime.stdin.lock().await.as_mut().map(|s| {
                use tokio::io::AsyncWriteExt;
                let _ = s.write_all(b"stop\n");
            });
            if runtime.running.load(Ordering::Relaxed) {
                kill_pid(runtime.pid);
            }
        }
    }

    let dir = {
        let mut servers = state.servers.lock();
        let index = servers
            .iter()
            .position(|s| s.id == id)
            .ok_or_else(|| "服务器不存在".to_string())?;
        let removed = servers.remove(index);
        persist_servers(&servers)?;
        removed.dir
    };

    if delete_files {
        let path = PathBuf::from(&dir);
        if path.exists() {
            std::fs::remove_dir_all(&path).map_err(|e| format!("删除服务器目录失败: {}", e))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn server_host_open_dir(state: State<'_, Arc<ServerHostState>>, id: String) -> Result<(), String> {
    let dir = state
        .servers
        .lock()
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.dir.clone())
        .ok_or_else(|| "服务器不存在".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("目录不存在: {}", e))?;
    open_path(Path::new(&dir))
}

// ==================== 进程控制 ====================

#[derive(Debug, Clone, Serialize)]
pub struct ServerRuntimeInfo {
    pub id: String,
    pub running: bool,
    pub pid: u32,
    pub started_at: String,
}

#[tauri::command]
pub async fn server_host_start(
    app_handle: AppHandle,
    state: State<'_, Arc<ServerHostState>>,
    id: String,
) -> Result<ServerRuntimeInfo, String> {
    let instance = state
        .servers
        .lock()
        .iter()
        .find(|s| s.id == id)
        .cloned()
        .ok_or_else(|| "服务器不存在".to_string())?;

    {
        let mut runtimes = state.runtimes.lock().await;
        if let Some(runtime) = runtimes.get(&id) {
            if runtime.running.load(Ordering::Relaxed) {
                return Err("服务器已在运行中".to_string());
            }
            runtimes.remove(&id);
        }
    }

    if instance.core_file.trim().is_empty() {
        return Err("未检测到服务端核心文件, 请重新创建服务器".to_string());
    }
    let dir = PathBuf::from(&instance.dir);
    if !dir.exists() {
        return Err(format!("服务器目录不存在: {}", instance.dir));
    }
    resolve_core_file(&dir, &instance.core_file)?;

    if crate::managers::frp_client::is_port_in_use(instance.port) {
        return Err(format!(
            "端口 {} 已被占用, 请先关闭占用该端口的程序或修改服务器端口",
            instance.port
        ));
    }

    let java = if instance.java_path.trim().is_empty() {
        "java".to_string()
    } else {
        instance.java_path.trim().to_string()
    };

    let mut args: Vec<String> = vec![
        format!("-Xms{}M", (instance.memory_mb / 2).max(512)),
        format!("-Xmx{}M", instance.memory_mb.max(512)),
        "-Dfile.encoding=UTF-8".to_string(),
        "-Dsun.stdout.encoding=UTF-8".to_string(),
        "-Dsun.stderr.encoding=UTF-8".to_string(),
    ];
    args.extend(
        instance
            .jvm_args
            .split_whitespace()
            .map(|s| s.to_string()),
    );
    if let Some(rest) = instance.core_file.strip_prefix('@') {
        args.push(format!("@{}", rest));
    } else {
        args.push("-jar".to_string());
        args.push(instance.core_file.clone());
    }
    args.push("nogui".to_string());

    let mut cmd = tokio::process::Command::new(&java);
    cmd.args(&args)
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "启动服务器失败: {} (请确认 Java 路径正确, 当前使用: {})",
            e, java
        )
    })?;
    let pid = child.id().unwrap_or(0);
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let logs: Arc<parking_lot::Mutex<VecDeque<String>>> =
        Arc::new(parking_lot::Mutex::new(VecDeque::new()));
    let running = Arc::new(AtomicBool::new(true));
    let stdin_shared = Arc::new(tokio::sync::Mutex::new(stdin));

    if let Some(stdout) = stdout {
        pump_server_output(
            app_handle.clone(),
            id.clone(),
            stdout,
            logs.clone(),
        );
    }
    if let Some(stderr) = stderr {
        pump_server_output(
            app_handle.clone(),
            id.clone(),
            stderr,
            logs.clone(),
        );
    }

    // 独立任务等待进程退出, 之后推送退出事件
    {
        let app = app_handle.clone();
        let id = id.clone();
        let running = running.clone();
        let logs = logs.clone();
        tokio::spawn(async move {
            let status = child.wait().await;
            running.store(false, Ordering::Relaxed);
            let code = status
                .ok()
                .and_then(|s| s.code())
                .unwrap_or(-1);
            {
                let mut buf = logs.lock();
                buf.push_back(format!("[ZTY] 服务器进程已退出, 退出码 {}", code));
                while buf.len() > 2000 {
                    buf.pop_front();
                }
            }
            let _ = app.emit(
                SERVER_EXIT_EVENT,
                serde_json::json!({ "id": id, "code": code }),
            );
        });
    }

    let info = ServerRuntimeInfo {
        id: id.clone(),
        running: true,
        pid,
        started_at: chrono::Local::now().to_rfc3339(),
    };

    state.runtimes.lock().await.insert(
        id,
        ServerRuntime {
            pid,
            stdin: stdin_shared,
            logs,
            running,
            started_at: chrono::Local::now(),
        },
    );

    Ok(info)
}

#[tauri::command]
pub async fn server_host_stop(
    state: State<'_, Arc<ServerHostState>>,
    id: String,
) -> Result<bool, String> {
    let mut runtimes = state.runtimes.lock().await;
    let runtime = match runtimes.get_mut(&id) {
        Some(r) => r,
        None => return Ok(true),
    };

    if !runtime.running.load(Ordering::Relaxed) {
        runtimes.remove(&id);
        return Ok(true);
    }

    // 优先发送 stop 指令, 让服务器保存世界后正常退出
    if let Some(mut stdin) = runtime.stdin.lock().await.take() {
        use tokio::io::AsyncWriteExt;
        let _ = stdin.write_all(b"stop\n").await;
    }

    let running = runtime.running.clone();
    let pid = runtime.pid;
    drop(runtimes);

    for _ in 0..30 {
        if !running.load(Ordering::Relaxed) {
            let mut runtimes = state.runtimes.lock().await;
            runtimes.remove(&id);
            return Ok(true);
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }

    kill_pid(pid);
    let mut runtimes = state.runtimes.lock().await;
    runtimes.remove(&id);
    Ok(true)
}

#[tauri::command]
pub async fn server_host_send_command(
    state: State<'_, Arc<ServerHostState>>,
    id: String,
    command: String,
) -> Result<(), String> {
    let runtimes = state.runtimes.lock().await;
    let runtime = runtimes.get(&id).ok_or_else(|| "服务器未运行".to_string())?;
    let mut guard = runtime.stdin.lock().await;
    let stdin = guard.as_mut().ok_or_else(|| "服务器未运行".to_string())?;
    use tokio::io::AsyncWriteExt;
    let payload = if command.ends_with('\n') {
        command
    } else {
        format!("{}\n", command)
    };
    stdin
        .write_all(payload.as_bytes())
        .await
        .map_err(|e| format!("发送指令失败: {}", e))
}

#[tauri::command]
pub async fn server_host_status(
    state: State<'_, Arc<ServerHostState>>,
    id: String,
) -> Result<ServerRuntimeInfo, String> {
    let mut runtimes = state.runtimes.lock().await;
    if let Some(runtime) = runtimes.get(&id) {
        let running = runtime.running.load(Ordering::Relaxed);
        let info = ServerRuntimeInfo {
            id: id.clone(),
            running,
            pid: runtime.pid,
            started_at: runtime.started_at.to_rfc3339(),
        };
        if !running {
            runtimes.remove(&id);
        }
        return Ok(info);
    }
    Ok(ServerRuntimeInfo {
        id,
        running: false,
        pid: 0,
        started_at: String::new(),
    })
}

#[tauri::command]
pub async fn server_host_logs(
    state: State<'_, Arc<ServerHostState>>,
    id: String,
) -> Result<Vec<String>, String> {
    let runtimes = state.runtimes.lock().await;
    Ok(runtimes
        .get(&id)
        .map(|rt| rt.logs.lock().iter().cloned().collect())
        .unwrap_or_default())
}

// ==================== 内部实现 ====================

fn pump_server_output<R>(
    app_handle: AppHandle,
    id: String,
    reader: R,
    logs: Arc<parking_lot::Mutex<VecDeque<String>>>,
) where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(raw)) = lines.next_line().await {
            let line = crate::managers::frp_client::strip_ansi(&raw);
            {
                let mut buf = logs.lock();
                buf.push_back(line.clone());
                while buf.len() > 2000 {
                    buf.pop_front();
                }
            }
            let _ = app_handle.emit(
                SERVER_LOG_EVENT,
                serde_json::json!({ "id": id, "line": line }),
            );
        }
    });
}

fn kill_pid(pid: u32) {
    if pid == 0 {
        return;
    }
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("taskkill");
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
        crate::utils::hide_console_window(&mut cmd);
        let _ = cmd.output();
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status();
    }
}

fn prepare_instance_files(dir: &Path, port: u16) -> Result<(), String> {
    let eula = dir.join("eula.txt");
    if !eula.exists() {
        std::fs::write(&eula, "eula=true\n").map_err(|e| format!("写入 eula.txt 失败: {}", e))?;
    }

    let props = dir.join("server.properties");
    if !props.exists() {
        let content = format!(
            "server-port={}\nmotd=Zest To You Server\nonline-mode=false\nmax-players=20\nview-distance=10\ndifficulty=easy\nlevel-name=world\nspawn-protection=0\nenable-command-block=true\n",
            port
        );
        std::fs::write(&props, content)
            .map_err(|e| format!("写入 server.properties 失败: {}", e))?;
    }
    Ok(())
}

/// 下载服务端核心 (含必要依赖与 Forge/NeoForge 安装)
async fn install_core(
    app: &AppHandle,
    id: &str,
    dir: &Path,
    core: &str,
    version: &str,
    build: &str,
    java_path: &str,
) -> Result<String, String> {
    let build_query = if build.is_empty() { "latest" } else { build };
    let json = api_json(&format!(
        "{}/download/server/{}/{}?build={}",
        API_BASE, core, version, build_query
    ))
    .await?;
    let data = json.get("data").cloned().unwrap_or_default();
    let url = data
        .get("url")
        .and_then(|v| v.as_str())
        .ok_or("接口未返回下载地址")?
        .to_string();
    let sha256 = data
        .get("sha256")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let main_name = format!("{}-{}.jar", core, version);
    let main_path = dir.join(&main_name);
    download_file(app, id, &url, &main_path, &main_name, &sha256).await?;

    // 追加原版依赖
    if core == "fabric" {
        let vanilla_dir = dir.join(".fabric").join("server");
        std::fs::create_dir_all(&vanilla_dir)
            .map_err(|e| format!("创建 .fabric/server 失败: {}", e))?;
        download_vanilla(app, id, &vanilla_dir, version, &format!("{}-server.jar", version)).await?;
    } else if matches!(core, "paper" | "purpur" | "leaves" | "folia" | "leaf") {
        let cache_dir = dir.join("cache");
        std::fs::create_dir_all(&cache_dir).map_err(|e| format!("创建 cache 失败: {}", e))?;
        download_vanilla(app, id, &cache_dir, version, &format!("mojang_{}.jar", version)).await?;
    }

    // Forge / NeoForge: 运行安装器并定位启动参数文件
    if matches!(core, "forge" | "neoforge") {
        emit_progress(app, id, "installing", &main_name, 0);
        let java = if java_path.trim().is_empty() {
            "java".to_string()
        } else {
            java_path.trim().to_string()
        };
        let mut cmd = tokio::process::Command::new(&java);
        cmd.args(["-jar", &main_name, "--installServer"])
            .current_dir(dir)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }
        let output = cmd
            .output()
            .await
            .map_err(|e| format!("运行 {} 安装器失败: {}", core, e))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            return Err(format!(
                "{} 服务端安装失败, 请确认已安装 Java 8/17/21: {}\n{}",
                core,
                stderr.chars().take(600).collect::<String>(),
                stdout.chars().rev().take(400).collect::<String>()
            ));
        }

        let args_file = find_args_file(dir).ok_or_else(|| {
            format!(
                "{} 安装器执行完成但未找到启动参数文件, 请检查服务器目录",
                core
            )
        })?;
        let relative = args_file
            .strip_prefix(dir)
            .map_err(|_| "启动参数文件路径异常".to_string())?;
        emit_progress(app, id, "installing", &main_name, 100);
        return Ok(format!("@{}", relative.to_string_lossy().replace('\\', "/")));
    }

    Ok(main_name)
}

async fn download_vanilla(
    app: &AppHandle,
    id: &str,
    target_dir: &Path,
    version: &str,
    file_name: &str,
) -> Result<(), String> {
    let json = api_json(&format!("{}/download/server/vanilla/{}", API_BASE, version)).await?;
    let data = json.get("data").cloned().unwrap_or_default();
    let url = data
        .get("url")
        .and_then(|v| v.as_str())
        .ok_or("接口未返回原版服务端下载地址")?
        .to_string();
    let sha256 = data
        .get("sha256")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    download_file(
        app,
        id,
        &url,
        &target_dir.join(file_name),
        file_name,
        &sha256,
    )
    .await
}

async fn download_file(
    app: &AppHandle,
    id: &str,
    url: &str,
    dest: &Path,
    label: &str,
    expected_sha256: &str,
) -> Result<(), String> {
    use futures_util::StreamExt;
    use sha2::{Digest, Sha256};

    if dest.exists() {
        emit_progress(app, id, "downloading", label, 100);
        return Ok(());
    }

    let client = http_client()?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("下载 {} 失败: {}", label, e))?;
    if !resp.status().is_success() {
        return Err(format!("下载 {} 失败: HTTP {}", label, resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;
    }
    let mut file = std::fs::File::create(dest).map_err(|e| format!("创建文件失败: {}", e))?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_emit: Option<std::time::Instant> = None;
    let mut stream = resp.bytes_stream();

    use std::io::Write;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            let _ = std::fs::remove_file(dest);
            format!("下载 {} 中断: {}", label, e)
        })?;
        downloaded += chunk.len() as u64;
        hasher.update(&chunk);
        file.write_all(&chunk).map_err(|e| {
            let _ = std::fs::remove_file(dest);
            format!("写入 {} 失败: {}", label, e)
        })?;

        let should_emit = last_emit
            .map(|t| t.elapsed() >= std::time::Duration::from_millis(200))
            .unwrap_or(true);
        if total > 0 && should_emit {
            last_emit = Some(std::time::Instant::now());
            let percent = (downloaded as f64 / total as f64 * 100.0) as u8;
            emit_progress(app, id, "downloading", label, percent);
        }
    }
    file.flush().map_err(|e| format!("刷新文件失败: {}", e))?;

    if !expected_sha256.is_empty() {
        let actual = hex::encode(hasher.finalize());
        if !actual.eq_ignore_ascii_case(expected_sha256) {
            let _ = std::fs::remove_file(dest);
            return Err(format!("{} 校验失败, 请重试", label));
        }
    }
    emit_progress(app, id, "downloading", label, 100);
    Ok(())
}

/// 在服务器目录下查找 Forge/NeoForge 生成的启动参数文件
fn find_args_file(dir: &Path) -> Option<PathBuf> {
    let target = if cfg!(windows) {
        "win_args.txt"
    } else {
        "unix_args.txt"
    };
    let libraries = dir.join("libraries");
    if !libraries.exists() {
        return None;
    }
    find_file_recursive(&libraries, target)
}

fn find_file_recursive(dir: &Path, target: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file_recursive(&path, target) {
                return Some(found);
            }
        } else if path.file_name().and_then(|n| n.to_str()) == Some(target) {
            return Some(path);
        }
    }
    None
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
