use crate::commands::database::DatabaseAppState;
use crate::managers::database::DatabaseManager;
use crate::managers::game_launcher::{
    GameLaunchConfig, GameLaunchResult, GameLauncher, LaunchPhase,
};
use crate::managers::java_downloader::{JavaDistribution, JavaDownloader, JavaSpeedMeter};
use crate::utils::mask_token;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};
use tracing::{error, info, warn};

// Bug-051 修复: 移除未使用的 LaunchState 死代码 (与 GameLauncherState 字段完全相同, 从未被引用).

pub struct GameLauncherState {
    pub base_path: PathBuf,
    /// 游戏启动取消标志管理器。
    /// `launch_game_with_progress` / `launch_game_with_java_choice` 在启动时调用
    /// `try_start_launch` 获取一个 `Arc<AtomicBool>` 并注入到 GameLauncher 中。
    /// `cancel_game_launch` 命令调用 `request_cancel_launch` 将其置为 true，
    /// GameLauncher 在关键检查点检测到后中止启动流程。
    launch_cancel_flag: parking_lot::Mutex<Option<Arc<AtomicBool>>>,
}

impl GameLauncherState {
    pub fn new(base_path: PathBuf) -> Self {
        Self {
            base_path,
            launch_cancel_flag: parking_lot::Mutex::new(None),
        }
    }

    /// 开始一次游戏启动，返回取消标志。
    /// 若已有启动在进行中，返回 None。
    ///
    /// 特例: 如果当前启动已经被用户请求取消 (取消标志为 true) 但仍在收尾,
    /// 允许新的启动直接接管, 这样用户取消后可以立刻重新点启动,
    /// 而不是被"已有游戏启动正在进行中"挡住。
    pub fn try_start_launch(&self) -> Option<Arc<AtomicBool>> {
        let mut flag = self.launch_cancel_flag.lock();
        if let Some(existing) = flag.as_ref() {
            if !existing.load(Ordering::SeqCst) {
                warn!("游戏启动已在进行中，拒绝重复启动");
                return None;
            }
            info!("上一次启动已请求取消, 允许新的启动接管");
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *flag = Some(cancel.clone());
        Some(cancel)
    }

    /// 请求取消当前游戏启动。返回是否成功设置取消标志。
    pub fn request_cancel_launch(&self) -> bool {
        let flag = self.launch_cancel_flag.lock();
        if let Some(ref f) = *flag {
            f.store(true, Ordering::SeqCst);
            info!("已设置游戏启动取消标志");
            true
        } else {
            false
        }
    }

    /// 标记游戏启动结束，清理取消标志。
    /// 只清理本次启动自己的标志: 若旧启动已被新启动接管, 不能误清新启动的标志。
    pub fn mark_launch_done(&self, cancel: &Arc<AtomicBool>) {
        let mut flag = self.launch_cancel_flag.lock();
        if let Some(current) = flag.as_ref() {
            if Arc::ptr_eq(current, cancel) {
                *flag = None;
            }
        }
    }
}

/// 将一段游玩时长写入 versions 表, 同时刷新 last_played.
async fn persist_play_stats(
    database: Arc<Mutex<Option<DatabaseManager>>>,
    version_id: &str,
    delta_secs: i64,
) -> Result<(), String> {
    let vid = version_id.to_string();
    tokio::task::spawn_blocking(move || {
        let guard = database.lock();
        let manager = guard.as_ref().ok_or_else(|| "数据库未初始化".to_string())?;
        manager
            .update_version_play_stats(&vid, delta_secs)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 后台跟踪一次游戏会话:
/// - 启动成功时立即刷新 last_played, 让"最近游戏"真实出现
/// - 运行期间每 30 秒把时长增量落盘, 启动器意外退出也不会丢失全部时长
/// - 检测到游戏进程退出时补记最后一段, 并通知前端刷新
fn spawn_play_stats_tracker(
    app: AppHandle,
    database: Arc<Mutex<Option<DatabaseManager>>>,
    version_id: String,
    pid: u32,
) {
    tokio::spawn(async move {
        if let Err(e) = persist_play_stats(database.clone(), &version_id, 0).await {
            warn!("记录游玩开始失败: {}", e);
        }
        let _ = app.emit("play-stats-updated", ());

        let mut checkpoint = Instant::now();
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let running = GameLauncher::is_game_process_running(pid);
            let elapsed = checkpoint.elapsed().as_secs() as i64;

            if !running {
                if elapsed > 0 {
                    match persist_play_stats(database.clone(), &version_id, elapsed).await {
                        Ok(()) => info!("游玩结束: version={}, 本次 +{} 秒", version_id, elapsed),
                        Err(e) => warn!("记录游玩结束时长失败: {}", e),
                    }
                }
                let _ = app.emit("play-stats-updated", ());
                break;
            }

            if elapsed >= 30 {
                match persist_play_stats(database.clone(), &version_id, elapsed).await {
                    Ok(()) => checkpoint = Instant::now(),
                    Err(e) => warn!("记录游玩时长失败: {}", e),
                }
            }
        }
    });
}

#[derive(Serialize, Deserialize, Clone)]
#[allow(dead_code)]
pub struct VersionSummary {
    pub id: String,
    pub version_type: String,
}

/// 启动结果（包装类型，用于告知前端是否需要 Java 选择）
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LaunchOutcome {
    /// true: 成功启动或失败
    /// false: 需要用户选择 Java 获取方式
    pub needs_java_choice: bool,
    pub required_java: Option<u32>,
    pub result: Option<GameLaunchResult>,
    pub error: Option<String>,
}

/// 抽取 launch_game_with_progress / launch_game_with_java_choice 共享的"自动内存配置 + JVM args 合并"
/// 逻辑，消除两函数之间的代码重复（CODE_WIKI 7.3 #8）。
///
/// 返回 (final_min_mem, final_max_mem, all_jvm_args)
/// 读取"启动前校验游戏完整性"开关 (设置中可关闭, 默认开启)
fn verify_integrity_on_launch(state: &State<'_, crate::commands::config::AppState>) -> bool {
    state
        .config_manager
        .get_config()
        .map(|c| c.game.verify_integrity_on_launch)
        .unwrap_or(true)
}

/// 读取「设置 → Java」中按 Java 大版本预设的路径
/// 这样启动时可以直接命中用户配置, 不需要每次扫描系统 Java
fn preset_java_path(
    state: &State<'_, crate::commands::config::AppState>,
    required_java: u32,
) -> Option<PathBuf> {
    let config = state.config_manager.get_config().ok()?;
    let raw = config.java.paths.get(&required_java.to_string())?.trim().to_string();
    if raw.is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    if path.exists() {
        Some(path)
    } else {
        warn!("设置中 Java {} 的预设路径不存在: {:?}", required_java, path);
        None
    }
}

fn build_launch_environment(
    min_memory_mb: Option<u32>,
    max_memory_mb: Option<u32>,
    custom_jvm_args: &[String],
    java_major: u32,
) -> (u32, u32, Vec<String>) {
    let auto_config = crate::commands::system::get_auto_memory_config();

    let final_min_mem = min_memory_mb.unwrap_or(0);
    let final_max_mem = max_memory_mb.unwrap_or(auto_config.max_memory_mb);

    let (final_min_mem, final_max_mem) = if final_min_mem > 0 && final_min_mem > final_max_mem {
        warn!(
            "内存配置 min({}MB) 大于 max({}MB), 已自动互换",
            final_min_mem, final_max_mem
        );
        (final_max_mem, final_min_mem)
    } else {
        (final_min_mem, final_max_mem)
    };

    let mut all_jvm_args = custom_jvm_args.to_vec();
    for arg in auto_config.recommended_jvm_args.iter() {
        if !all_jvm_args
            .iter()
            .any(|existing| existing.trim() == arg.trim())
        {
            all_jvm_args.push(arg.clone());
        }
    }

    let user_sets_gc = custom_jvm_args.iter().any(|arg| {
        let trimmed = arg.trim();
        (trimmed.starts_with("-XX:+Use") || trimmed.starts_with("-XX:-Use"))
            && trimmed.contains("GC")
    });
    if user_sets_gc {
        info!("[AutoConfig] 用户已自定义 GC 参数, 跳过自动 GC 配置");
    } else {
        for arg in crate::commands::system::gc_jvm_args(java_major) {
            if !all_jvm_args.iter().any(|existing| existing.trim() == arg) {
                all_jvm_args.push(arg);
            }
        }
        info!(
            "[AutoConfig] 按 Java {} 选择 GC 参数: {}",
            java_major,
            if java_major >= 21 { "ZGC" } else { "G1GC" }
        );
    }

    if auto_config.use_software_opengl {
        let gl_arg = "-Dorg.lwjgl.opengl.Display.allowSoftwareOpenGL=true".to_string();
        if !all_jvm_args
            .iter()
            .any(|a| a.contains("allowSoftwareOpenGL"))
        {
            all_jvm_args.push(gl_arg);
            info!("[AutoConfig] 检测到老显卡，启用 Software OpenGL 渲染");
        }
    } else {
        info!("[AutoConfig] 显卡性能正常，使用硬件 OpenGL 渲染");
    }

    info!(
        "[AutoConfig] 自动分配内存: min={}, max={}MB (系统检测)",
        if final_min_mem > 0 {
            format!("{}MB", final_min_mem)
        } else {
            "未限制".to_string()
        },
        final_max_mem
    );

    (final_min_mem, final_max_mem, all_jvm_args)
}

/// 逐版本启动配置 (versions 表 v13 字段)。
///
/// 每个字段都是"用户是否在该版本里显式设置过", None 表示跟随全局设置。
/// 启动时按 <逐版本配置> 覆盖 <调用方参数> 的优先级合并:
/// 用户在版本设置里显式填写的值永远优先于全局默认值。
#[derive(Debug, Default)]
struct VersionLaunchOverrides {
    java_path: Option<PathBuf>,
    min_memory: Option<u32>,
    max_memory: Option<u32>,
    jvm_args: Option<Vec<String>>,
    width: Option<u32>,
    height: Option<u32>,
    fullscreen: Option<bool>,
    /// 启动后自动进入的服务器地址
    auto_join_server: Option<String>,
    /// 自动进服端口 (未设置时 Minecraft 默认 25565)
    auto_join_port: Option<u16>,
    /// 启动前执行的自定义命令
    pre_launch_command: Option<String>,
}

impl VersionLaunchOverrides {
    /// 从数据库读取该版本的启动配置; 任何读取失败都退化为"全部跟随全局",
    /// 避免因为数据库异常导致游戏完全无法启动。
    fn load(db_state: &tauri::State<'_, DatabaseAppState>, version_id: &str) -> Self {
        let value = {
            let guard = db_state.database.lock();
            guard
                .as_ref()
                .and_then(|db| match db.get_version_launch_config(version_id) {
                    Ok(v) => v,
                    Err(e) => {
                        warn!(
                            "读取版本 {} 的启动配置失败, 使用全局设置: {}",
                            version_id, e
                        );
                        None
                    }
                })
        };

        let Some(value) = value else {
            return Self::default();
        };

        let java_path = value
            .get("java_path")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);

        let min_memory = value
            .get("min_memory")
            .and_then(|v| v.as_u64())
            .filter(|v| *v > 0)
            .map(|v| v as u32);
        let max_memory = value
            .get("max_memory")
            .and_then(|v| v.as_u64())
            .filter(|v| *v > 0)
            .map(|v| v as u32);

        let jvm_args = value
            .get("jvm_args")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .and_then(|raw| match crate::models::config::validate_jvm_args(raw) {
                Ok(()) => Some(
                    raw.split_whitespace()
                        .map(|s| s.to_string())
                        .collect::<Vec<String>>(),
                ),
                Err(e) => {
                    warn!("版本 {} 的 JVM 参数不安全, 已忽略: {}", version_id, e);
                    None
                }
            });

        let width = value
            .get("window_width")
            .and_then(|v| v.as_u64())
            .filter(|v| *v > 0)
            .map(|v| v as u32);
        let height = value
            .get("window_height")
            .and_then(|v| v.as_u64())
            .filter(|v| *v > 0)
            .map(|v| v as u32);
        let fullscreen = value.get("fullscreen").and_then(|v| v.as_bool());

        let auto_join_server = value
            .get("auto_join_server")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let auto_join_port = value
            .get("auto_join_port")
            .and_then(|v| v.as_u64())
            .filter(|v| *v > 0 && *v <= 65535)
            .map(|v| v as u16);
        let pre_launch_command = value
            .get("pre_launch_command")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        Self {
            java_path,
            min_memory,
            max_memory,
            jvm_args,
            width,
            height,
            fullscreen,
            auto_join_server,
            auto_join_port,
            pre_launch_command,
        }
    }
}

fn resolve_pre_launch_script(
    command: &str,
    game_dir: &std::path::Path,
    version_id: &str,
) -> Result<std::path::PathBuf, String> {
    let trimmed = command.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("启动前命令为空".to_string());
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || matches!(c, '&' | '|' | ';' | '>' | '<' | '%' | '`' | '$'))
    {
        return Err("只支持填写脚本文件路径（.bat/.cmd/.sh），不支持直接填写 shell 命令".to_string());
    }
    let raw = std::path::Path::new(trimmed);
    let candidate = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        game_dir.join(raw)
    };
    let ext = candidate
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let allowed_ext: &[&str] = if cfg!(windows) { &["bat", "cmd"] } else { &["sh"] };
    if !allowed_ext.contains(&ext.as_str()) {
        return Err(format!(
            "只支持 {} 脚本文件",
            allowed_ext.join("/")
        ));
    }
    let mut roots = vec![game_dir.to_path_buf()];
    if crate::utils::validate_version_id(version_id).is_ok() {
        roots.push(crate::utils::instance_data_dir(version_id));
    }
    for root in &roots {
        if let Ok(safe) = crate::utils::validate_path_within(root, &candidate) {
            if safe.is_file() {
                return Ok(safe);
            }
        }
    }
    Err(format!(
        "脚本不存在或不在游戏目录/实例目录内: {}",
        trimmed
    ))
}

fn truncate_pre_launch_output(text: &str) -> String {
    const MAX_CHARS: usize = 4000;
    if text.chars().count() <= MAX_CHARS {
        return text.to_string();
    }
    let cut: String = text.chars().take(MAX_CHARS).collect();
    format!("{}...(输出过长已截断)", cut)
}

/// 执行版本设置里的「启动前命令」。
///
/// 命令在游戏目录下执行, 输出写入日志。失败只记录警告, 不阻止启动:
/// 一个可选的辅助脚本不该让玩家完全无法进游戏。
fn run_pre_launch_command(command: &str, game_dir: &std::path::Path, version_id: &str) {
    let script = match resolve_pre_launch_script(command, game_dir, version_id) {
        Ok(path) => path,
        Err(e) => {
            warn!("启动前命令已拒绝: {} ({})", command, e);
            return;
        }
    };
    let mut cmd = if cfg!(windows) {
        std::process::Command::new(&script)
    } else {
        let mut c = std::process::Command::new("sh");
        c.arg(&script);
        c
    };
    cmd.current_dir(game_dir);

    info!("执行启动前脚本: {:?} (工作目录: {:?})", script, game_dir);
    match cmd.output() {
        Ok(out) => {
            if !out.status.success() {
                warn!("启动前脚本退出码非 0: {:?}", out.status.code());
            }
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            if !stdout.trim().is_empty() {
                info!("[pre-launch] {}", truncate_pre_launch_output(stdout.trim()));
            }
            if !stderr.trim().is_empty() {
                warn!("[pre-launch] {}", truncate_pre_launch_output(stderr.trim()));
            }
        }
        Err(e) => warn!("启动前脚本执行失败: {}", e),
    }
}

#[tauri::command]
pub fn get_recommended_java_version(version_id: String) -> Result<u32, String> {
    info!("获取推荐的 Java 版本 (版本: {})", version_id);
    Ok(GameLauncher::get_recommended_java_version(&version_id))
}

#[tauri::command]
pub fn get_recommended_java_for_version(version_id: String) -> u32 {
    GameLauncher::get_recommended_java_version(&version_id)
}

#[tauri::command]
pub fn check_java_installed(
    state: State<'_, GameLauncherState>,
    required_version: u32,
) -> Result<String, String> {
    info!(
        "检查 Java 是否已安装 (required_version={})",
        required_version
    );
    let launcher = GameLauncher::new(state.base_path.clone());
    match launcher.check_existing_java(required_version, None) {
        Some(path) => {
            info!("找到已安装的 Java: {:?}", path);
            Ok(path.to_string_lossy().into_owned())
        }
        None => {
            warn!("未找到 Java {}", required_version);
            Ok(String::new())
        }
    }
}

#[tauri::command]
pub fn get_installed_javas_for_game(
    state: State<'_, GameLauncherState>,
) -> Result<Vec<String>, String> {
    info!("获取已安装的 Java 列表");
    let launcher = GameLauncher::new(state.base_path.clone());
    let javas = launcher.get_installed_javas();
    let result: Vec<String> = javas
        .iter()
        .map(|(version, path)| format!("{} - {:?}", version, path))
        .collect();
    info!("找到 {} 个已安装的 Java 发行版", result.len());
    Ok(result)
}

#[tauri::command]
pub fn get_java_directory(state: State<'_, GameLauncherState>) -> String {
    let launcher = GameLauncher::new(state.base_path.clone());
    launcher.get_java_directory().to_string_lossy().into_owned()
}

/// 启动前自动备份存档 (设置中可关闭)。
///
/// 备份在阻塞线程池中执行, 不占用异步运行时; 备份失败不会影响启动。
/// 备份期间会持续推送进度事件, 用户也可以随时取消。
async fn maybe_auto_backup_worlds(
    config_state: &State<'_, crate::commands::config::AppState>,
    app: &AppHandle,
    version_id: &str,
    isolated: bool,
    raw_game_directory: &std::path::Path,
    cancel: Arc<AtomicBool>,
) {
    let options = config_state
        .config_manager
        .get_config()
        .ok()
        .map(|c| (c.game.auto_backup_worlds, c.game.world_backup_limit.max(1)));

    // 未开启自动备份: 直接返回
    let Some((true, limit)) = options else {
        return;
    };

    let data_dir = crate::utils::get_app_base_dir();
    let game_dir = crate::utils::resolve_game_dir(&data_dir, &raw_game_directory.to_string_lossy());
    let version_id = version_id.to_string();

    // 备份可能耗时数十秒, 先在界面上给出明确提示, 避免长时间停在 0%
    let app_event = app.clone();
    let _ = app_event.emit(
        "launch-progress",
        &crate::managers::game_launcher::LaunchProgress {
            phase: LaunchPhase::PreparingLaunch,
            phase_progress: 0.0,
            total_progress: 1.0,
            message: "正在备份存档...".to_string(),
            details: None,
        },
    );

    let app_cb = app.clone();
    let _ = tokio::task::spawn_blocking(move || {
        crate::commands::world_backup::auto_backup_before_launch(
            &version_id,
            isolated,
            &game_dir,
            limit,
            Some(cancel.as_ref()),
            |index, total, world_name| {
                let _ = app_cb.emit(
                    "launch-progress",
                    &crate::managers::game_launcher::LaunchProgress {
                        phase: LaunchPhase::PreparingLaunch,
                        phase_progress: 0.0,
                        total_progress: 1.0,
                        message: format!("正在备份存档 ({}/{}): {}", index, total, world_name),
                        details: None,
                    },
                );
            },
        );
    })
    .await;
}

#[tauri::command]
pub async fn launch_game_with_progress(
    state: State<'_, GameLauncherState>,
    db_state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
    app: AppHandle,
    version_id: String,
    username: String,
    game_directory: PathBuf,
    auto_download_java: bool,
    preferred_distribution: String,
    uuid: Option<String>,
    access_token: Option<String>,
    user_type: Option<String>,
    custom_java_path: Option<PathBuf>,
    min_memory_mb: Option<u32>,
    max_memory_mb: Option<u32>,
    custom_jvm_args: Vec<String>,
    custom_game_args: Vec<String>,
    width: Option<u32>,
    height: Option<u32>,
    fullscreen: bool,
    authlib_injector_args: Option<Vec<String>>,
) -> Result<LaunchOutcome, String> {
    crate::utils::validate_version_id(&version_id)?;
    // Bug-003 修复：日志不再打印 access_token 明文
    // 仅记录脱敏后的摘要，避免日志泄露敏感凭据
    info!(
        "开始启动游戏: version={}, user={}, dir={:?}, auto_java={}, dist={}",
        version_id, username, game_directory, auto_download_java, preferred_distribution
    );

    // 逐版本启动配置: 版本设置里显式填写的值优先于调用方传入的全局参数
    let overrides = VersionLaunchOverrides::load(&db_state, &version_id);
    // 优先级: 调用方参数 > 版本设置中的 Java > 设置里按 Java 大版本预设的路径
    let custom_java_path = custom_java_path.or(overrides.java_path).or_else(|| {
        preset_java_path(
            &config_state,
            GameLauncher::get_recommended_java_version(&version_id),
        )
    });
    let custom_jvm_args = if custom_jvm_args.is_empty() {
        overrides.jvm_args.unwrap_or_default()
    } else {
        custom_jvm_args
    };
    let width = width.or(overrides.width);
    let height = height.or(overrides.height);
    let fullscreen = overrides.fullscreen.unwrap_or(fullscreen);

    info!(
        "custom_java_path={:?}, min_mem={:?}, max_mem={:?}, fullscreen={}",
        custom_java_path,
        min_memory_mb.or(overrides.min_memory),
        max_memory_mb.or(overrides.max_memory),
        fullscreen
    );
    info!(
        "uuid={:?}, access_token={}, user_type={:?}, width={:?}, height={:?}, authlib_args={}",
        uuid.as_deref().unwrap_or("None"),
        access_token
            .as_deref()
            .map(mask_token)
            .unwrap_or_else(|| "None".to_string()),
        user_type,
        width,
        height,
        authlib_injector_args.as_ref().map(|v| v.len()).unwrap_or(0)
    );

    // 共享环境构建（消除重复代码）
    let required_java = GameLauncher::get_recommended_java_version(&version_id);
    let (final_min_mem, final_max_mem, all_jvm_args) = build_launch_environment(
        min_memory_mb.or(overrides.min_memory),
        max_memory_mb.or(overrides.max_memory),
        &custom_jvm_args,
        required_java,
    );

    // 注册取消标志，供 cancel_game_launch 命令触发
    let cancel_flag = match state.try_start_launch() {
        Some(f) => f,
        None => return Err("已有游戏启动正在进行中，请等待当前启动完成".to_string()),
    };

    let app_for_callback = app.clone();
    // 使用 ZTY 根目录管理 Java（而不是游戏目录）
    let launcher = GameLauncher::new(state.base_path.clone());

    // 保留取消标志副本, 启动结束后据此判断本次是否被用户取消
    let cancel_flag_for_result = cancel_flag.clone();
    // 注入取消标志到 launcher
    launcher.set_cancel_flag(cancel_flag).await;

    // 读取该版本的隔离设置 (数据库记录不存在时按未隔离处理)
    let isolated = {
        let guard = db_state.database.lock();
        guard
            .as_ref()
            .and_then(|db| db.get_version_isolation(&version_id).ok())
            .unwrap_or(false)
    };

    // 启动前自动备份存档 (可在设置中关闭; 同一实例每天最多一次)
    maybe_auto_backup_worlds(
        &config_state,
        &app,
        &version_id,
        isolated,
        &game_directory,
        cancel_flag_for_result.clone(),
    )
    .await;
    // 备份期间用户可能点了取消: 立即结束本次启动, 释放启动占用
    if cancel_flag_for_result.load(Ordering::SeqCst) {
        state.mark_launch_done(&cancel_flag_for_result);
        info!("游戏启动在备份阶段被用户取消");
        return Ok(LaunchOutcome {
            needs_java_choice: false,
            required_java: None,
            result: None,
            error: Some("启动已取消".to_string()),
        });
    }

    let config = GameLaunchConfig {
        version_id: version_id.clone(),
        username: username.clone(),
        uuid,
        access_token,
        user_type,
        game_directory: game_directory.clone(),
        isolated,
        custom_java_path,
        auto_download_java,
        preferred_distribution: preferred_distribution.clone(),
        custom_jvm_args: all_jvm_args,
        custom_game_args,
        min_memory_mb: final_min_mem,
        max_memory_mb: final_max_mem,
        width,
        height,
        fullscreen,
        server_address: overrides.auto_join_server,
        server_port: overrides.auto_join_port,
        java_choice: None,
        authlib_injector_args: authlib_injector_args.unwrap_or_default(),
        verify_integrity: verify_integrity_on_launch(&config_state),
    };

    // 执行版本设置里的「启动前命令」: 在游戏目录下运行, 失败不阻断启动
    if let Some(command) = overrides.pre_launch_command.clone() {
        let data_dir = crate::utils::get_app_base_dir();
        let work_dir =
            crate::utils::resolve_game_dir(&data_dir, &game_directory.to_string_lossy());
        let version_id_for_script = version_id.clone();
        let _ = tokio::task::spawn_blocking(move || {
            run_pre_launch_command(&command, &work_dir, &version_id_for_script);
        })
        .await;
    }

    let app_clone = app_for_callback.clone();
    launcher
        .set_progress_callback(move |progress| {
            if let Err(e) = app_clone.emit("launch-progress", &progress) {
                error!("发送 launch-progress 事件失败: {}", e);
            }
        })
        .await;

    let result = launcher.launch_game(config).await;
    // 用户取消时, 底层可能返回各种被包装过的取消错误 (如 "xxx 安装失败: 启动已取消"),
    // 统一归一化为 "启动已取消", 避免前端把主动取消当成启动失败
    let was_cancelled = cancel_flag_for_result.load(Ordering::SeqCst);

    // 清理取消标志
    state.mark_launch_done(&cancel_flag_for_result);

    match &result {
        Ok(r) => {
            if was_cancelled {
                if let Some(pid) = r.pid {
                    crate::managers::game_launcher::terminate_game_process(pid);
                    info!("用户取消启动, 已终止已拉起的游戏进程 PID={}", pid);
                }
                return Ok(LaunchOutcome {
                    needs_java_choice: false,
                    required_java: None,
                    result: None,
                    error: Some("启动已取消".to_string()),
                });
            }
            info!(
                "游戏启动成功: PID={:?}, Java={}, 日志={}",
                r.pid, r.java_path, r.log_file
            );
            // 真实记录本次游玩: 启动即刷新 last_played, 退出时累计 play_time
            if let Some(pid) = r.pid {
                spawn_play_stats_tracker(
                    app.clone(),
                    db_state.database.clone(),
                    version_id.clone(),
                    pid,
                );
            }
            Ok(LaunchOutcome {
                needs_java_choice: false,
                required_java: None,
                result: Some(r.clone()),
                error: None,
            })
        }
        Err(e) => {
            if was_cancelled {
                info!("游戏启动已按用户请求取消: {}", e);
                return Ok(LaunchOutcome {
                    needs_java_choice: false,
                    required_java: None,
                    result: None,
                    error: Some("启动已取消".to_string()),
                });
            }
            error!("游戏启动失败: {}", e);
            // 检查是否是 "NEEDS_JAVA_CHOICE" 错误
            if e == "NEEDS_JAVA_CHOICE" {
                Ok(LaunchOutcome {
                    needs_java_choice: true,
                    required_java: Some(required_java),
                    result: None,
                    error: Some("ZTY 目录中未找到所需 Java，请选择获取方式".to_string()),
                })
            } else {
                Ok(LaunchOutcome {
                    needs_java_choice: false,
                    required_java: None,
                    result: None,
                    error: Some(e.clone()),
                })
            }
        }
    }
}

/// 继续启动游戏（用户已选择 Java 获取方式）
#[tauri::command]
pub async fn launch_game_with_java_choice(
    state: State<'_, GameLauncherState>,
    db_state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
    app: AppHandle,
    version_id: String,
    username: String,
    game_directory: PathBuf,
    auto_download_java: bool,
    preferred_distribution: String,
    uuid: Option<String>,
    access_token: Option<String>,
    user_type: Option<String>,
    custom_java_path: Option<PathBuf>,
    min_memory_mb: Option<u32>,
    max_memory_mb: Option<u32>,
    custom_jvm_args: Vec<String>,
    custom_game_args: Vec<String>,
    width: Option<u32>,
    height: Option<u32>,
    fullscreen: bool,
    java_choice: String, // "auto_download" 或 "scan_system"
    authlib_injector_args: Option<Vec<String>>,
) -> Result<LaunchOutcome, String> {
    crate::utils::validate_version_id(&version_id)?;
    info!(
        "继续启动游戏 (java_choice={}): version={}, user={}, access_token={}",
        java_choice,
        version_id,
        username,
        access_token
            .as_deref()
            .map(mask_token)
            .unwrap_or_else(|| "None".to_string())
    );

    // 逐版本启动配置: 版本设置里显式填写的值优先于调用方传入的全局参数
    let overrides = VersionLaunchOverrides::load(&db_state, &version_id);
    // 优先级: 调用方参数 > 版本设置中的 Java > 设置里按 Java 大版本预设的路径
    let custom_java_path = custom_java_path.or(overrides.java_path).or_else(|| {
        preset_java_path(
            &config_state,
            GameLauncher::get_recommended_java_version(&version_id),
        )
    });
    let custom_jvm_args = if custom_jvm_args.is_empty() {
        overrides.jvm_args.unwrap_or_default()
    } else {
        custom_jvm_args
    };
    let width = width.or(overrides.width);
    let height = height.or(overrides.height);
    let fullscreen = overrides.fullscreen.unwrap_or(fullscreen);

    let required_java_for_gc = GameLauncher::get_recommended_java_version(&version_id);
    let (final_min_mem, final_max_mem, all_jvm_args) = build_launch_environment(
        min_memory_mb.or(overrides.min_memory),
        max_memory_mb.or(overrides.max_memory),
        &custom_jvm_args,
        required_java_for_gc,
    );

    // 注册取消标志，供 cancel_game_launch 命令触发
    let cancel_flag = match state.try_start_launch() {
        Some(f) => f,
        None => return Err("已有游戏启动正在进行中，请等待当前启动完成".to_string()),
    };

    let launcher = GameLauncher::new(state.base_path.clone());

    // 保留取消标志副本, 启动结束后据此判断本次是否被用户取消
    let cancel_flag_for_result = cancel_flag.clone();
    // 注入取消标志到 launcher
    launcher.set_cancel_flag(cancel_flag).await;

    // 解析 java_choice
    let choice_enum = match java_choice.as_str() {
        "auto_download" => crate::managers::game_launcher::JavaChoice::AutoDownload,
        "scan_system" => crate::managers::game_launcher::JavaChoice::ScanSystem,
        _ => {
            // 释放已占用的启动名额, 避免后续启动被永久拒绝
            state.mark_launch_done(&cancel_flag_for_result);
            return Err(format!("无效的 java_choice: {}", java_choice));
        }
    };

    // 读取该版本的隔离设置 (数据库记录不存在时按未隔离处理)
    let isolated = {
        let guard = db_state.database.lock();
        guard
            .as_ref()
            .and_then(|db| db.get_version_isolation(&version_id).ok())
            .unwrap_or(false)
    };

    // 启动前自动备份存档 (可在设置中关闭; 同一实例每天最多一次)
    maybe_auto_backup_worlds(
        &config_state,
        &app,
        &version_id,
        isolated,
        &game_directory,
        cancel_flag_for_result.clone(),
    )
    .await;
    // 备份期间用户可能点了取消: 立即结束本次启动, 释放启动占用
    if cancel_flag_for_result.load(Ordering::SeqCst) {
        state.mark_launch_done(&cancel_flag_for_result);
        info!("游戏启动在备份阶段被用户取消");
        return Ok(LaunchOutcome {
            needs_java_choice: false,
            required_java: None,
            result: None,
            error: Some("启动已取消".to_string()),
        });
    }

    let config = GameLaunchConfig {
        version_id: version_id.clone(),
        username: username.clone(),
        uuid,
        access_token,
        user_type,
        game_directory: game_directory.clone(),
        isolated,
        custom_java_path,
        auto_download_java,
        preferred_distribution: preferred_distribution.clone(),
        custom_jvm_args: all_jvm_args,
        custom_game_args,
        min_memory_mb: final_min_mem,
        max_memory_mb: final_max_mem,
        width,
        height,
        fullscreen,
        server_address: overrides.auto_join_server,
        server_port: overrides.auto_join_port,
        java_choice: Some(choice_enum),
        authlib_injector_args: authlib_injector_args.unwrap_or_default(),
        verify_integrity: verify_integrity_on_launch(&config_state),
    };

    // 执行版本设置里的「启动前命令」: 在游戏目录下运行, 失败不阻断启动
    if let Some(command) = overrides.pre_launch_command.clone() {
        let data_dir = crate::utils::get_app_base_dir();
        let work_dir =
            crate::utils::resolve_game_dir(&data_dir, &game_directory.to_string_lossy());
        let version_id_for_script = version_id.clone();
        let _ = tokio::task::spawn_blocking(move || {
            run_pre_launch_command(&command, &work_dir, &version_id_for_script);
        })
        .await;
    }

    let app_clone = app.clone();
    launcher
        .set_progress_callback(move |progress| {
            if let Err(e) = app_clone.emit("launch-progress", &progress) {
                error!("发送 launch-progress 事件失败: {}", e);
            }
        })
        .await;

    let result = launcher.launch_game(config).await;
    // 用户取消时统一归一化错误信息, 避免前端把主动取消当成启动失败
    let was_cancelled = cancel_flag_for_result.load(Ordering::SeqCst);

    // 清理取消标志
    state.mark_launch_done(&cancel_flag_for_result);

    match &result {
        Ok(r) => {
            if was_cancelled {
                if let Some(pid) = r.pid {
                    crate::managers::game_launcher::terminate_game_process(pid);
                    info!("用户取消启动, 已终止已拉起的游戏进程 PID={}", pid);
                }
                return Ok(LaunchOutcome {
                    needs_java_choice: false,
                    required_java: None,
                    result: None,
                    error: Some("启动已取消".to_string()),
                });
            }
            info!("游戏启动成功: PID={:?}", r.pid);
            // 真实记录本次游玩: 启动即刷新 last_played, 退出时累计 play_time
            if let Some(pid) = r.pid {
                spawn_play_stats_tracker(
                    app.clone(),
                    db_state.database.clone(),
                    version_id.clone(),
                    pid,
                );
            }
            Ok(LaunchOutcome {
                needs_java_choice: false,
                required_java: None,
                result: Some(r.clone()),
                error: None,
            })
        }
        Err(e) => {
            if was_cancelled {
                info!("游戏启动已按用户请求取消: {}", e);
                return Ok(LaunchOutcome {
                    needs_java_choice: false,
                    required_java: None,
                    result: None,
                    error: Some("启动已取消".to_string()),
                });
            }
            error!("游戏启动失败: {}", e);
            if e == "NEEDS_JAVA_CHOICE" {
                Ok(LaunchOutcome {
                    needs_java_choice: true,
                    required_java: None,
                    result: None,
                    error: Some("请重新选择 Java 获取方式".to_string()),
                })
            } else {
                Ok(LaunchOutcome {
                    needs_java_choice: false,
                    required_java: None,
                    result: None,
                    error: Some(e.clone()),
                })
            }
        }
    }
}

#[tauri::command]
pub async fn download_java_for_game(
    state: State<'_, GameLauncherState>,
    global_mgr: State<'_, Arc<crate::commands::java_download::GlobalJavaDownloadManager>>,
    app: AppHandle,
    version: u32,
    distribution: String,
) -> Result<String, String> {
    info!(
        "通过 game_launch 下载 Java: version={}, distribution={}",
        version, distribution
    );

    // 通过 GlobalJavaDownloadManager 注册取消标志，
    // 这样 cancel_java_download 命令可以终止此下载。
    let cancel_flag = match global_mgr.try_start(version, distribution.clone()) {
        Some(flag) => flag,
        None => return Err("已有 Java 下载正在进行中，请等待当前下载完成".to_string()),
    };

    let app_for_progress = app.clone();
    let downloader = JavaDownloader::new(state.base_path.clone());
    // Bug-071 修复：补全 Liberica 发行版分支，与 do_download_java / get_java_download_info 保持一致
    let dist = match distribution.to_lowercase().as_str() {
        "temurin" => JavaDistribution::Temurin,
        "zulu" => JavaDistribution::Zulu,
        "corretto" => JavaDistribution::Corretto,
        "mojang" => JavaDistribution::Mojang,
        "liberica" => JavaDistribution::Liberica,
        _ => {
            global_mgr.mark_done();
            return Err(format!("不支持的发行版: {}", distribution));
        }
    };
    let download_info = downloader.get_download_info(version, &dist).await;
    let download_info = match download_info {
        Ok(info) => info,
        Err(e) => {
            global_mgr.mark_done();
            return Err(e);
        }
    };

    let dist_for_cb = distribution.clone();
    let speed_meter = Arc::new(Mutex::new(JavaSpeedMeter::new()));
    let speed_meter_for_cb = speed_meter.clone();
    let file_path = downloader
        .download_java(
            version,
            &dist,
            &download_info.download_url,
            &download_info.file_name,
            download_info.file_size,
            download_info.sha256.as_deref(),
            Box::new(move |percentage, downloaded, total| {
                let (speed, eta) = speed_meter_for_cb.lock().update(downloaded, total);
                // 发送下载进度到前端，与 commands::java_download::download_java 保持一致
                let progress = crate::managers::java_downloader::JavaDownloadProgress {
                    version: version.to_string(),
                    distribution: dist_for_cb.clone(),
                    percentage,
                    downloaded,
                    total,
                    speed,
                    eta,
                };
                let _ = app_for_progress.emit("java-download-progress", &progress);
            }),
            Some(cancel_flag),
        )
        .await;

    // 无论成功失败都清理全局下载状态
    global_mgr.mark_done();

    let file_path = file_path?;

    let install_dir = downloader.get_install_dir(version, &dist);
    // Bug L-12 修复(方案B): 将阻塞的 extract_java 和 validate_java 放入 spawn_blocking,
    // 避免阻塞 tokio 运行时导致 UI 冻结.
    let downloader_clone = downloader.clone();
    let extracted = tokio::task::spawn_blocking(move || -> Result<std::path::PathBuf, String> {
        if install_dir.exists() {
            let _ = std::fs::remove_dir_all(&install_dir);
        }
        let res = downloader_clone.extract_java(&file_path, &install_dir);
        // Bug D-07 修复(方案B): 解压成功后删除下载的归档文件
        if res.is_ok() {
            let _ = std::fs::remove_file(&file_path);
        }
        res
    })
    .await
    .map_err(|e| format!("Java 解压任务失败: {}", e))??;

    let downloader_clone2 = downloader.clone();
    let extracted_for_validate = extracted.clone();
    let valid = tokio::task::spawn_blocking(move || -> Result<bool, String> {
        downloader_clone2.validate_java(&extracted_for_validate)
    })
    .await
    .map_err(|e| format!("Java 验证任务失败: {}", e))??;
    if !valid {
        return Err("Java 安装验证失败".to_string());
    }
    let executable = downloader.get_java_executable(&extracted);
    info!(
        "Java {} {} 安装成功: {:?}",
        distribution, version, executable
    );
    Ok(executable.to_string_lossy().into_owned())
}

/// 读取最近一次崩溃报告。
///
/// 查找顺序:
/// 1. `<gameDir>/crash-reports/` 下修改时间最新的 `.txt`
/// 2. 若不存在, 回退到 `<gameDir>/logs/latest.log` 的最后 500 行
///
/// 返回 `{ found, path, content }`; 找不到时 `found = false`, 由前端提示用户。
#[tauri::command]
pub async fn read_latest_crash_report(
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<serde_json::Value, String> {
    let game_directory = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .game
        .game_directory
        .clone();
    let data_dir = crate::utils::get_app_base_dir();
    let game_dir = crate::utils::resolve_game_dir(&data_dir, &game_directory);

    tokio::task::spawn_blocking(move || -> Result<serde_json::Value, String> {
        // 1. crash-reports 中最新的报告
        let crash_dir = game_dir.join("crash-reports");
        let mut newest: Option<(std::time::SystemTime, std::path::PathBuf, String)> = None;

        if let Ok(entries) = std::fs::read_dir(&crash_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let is_txt = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("txt"))
                    .unwrap_or(false);
                if !is_txt {
                    continue;
                }
                let modified = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                if newest
                    .as_ref()
                    .map(|(t, _, _)| modified > *t)
                    .unwrap_or(true)
                {
                    let content = std::fs::read_to_string(&path).unwrap_or_default();
                    newest = Some((modified, path, content));
                }
            }
        }

        if let Some((_, path, content)) = newest {
            return Ok(serde_json::json!({
                "found": true,
                "source": "crash-report",
                "path": path.to_string_lossy(),
                "content": content,
            }));
        }

        // 2. 回退到 latest.log (只保留末尾 500 行, 避免前端加载过慢)
        let log_path = game_dir.join("logs").join("latest.log");
        if log_path.is_file() {
            let content = std::fs::read_to_string(&log_path).unwrap_or_default();
            let tail: Vec<&str> = content.lines().collect();
            let start = tail.len().saturating_sub(500);
            let tail_content = tail[start..].join("\n");
            return Ok(serde_json::json!({
                "found": true,
                "source": "latest.log",
                "path": log_path.to_string_lossy(),
                "content": tail_content,
            }));
        }

        Ok(serde_json::json!({
            "found": false,
            "source": null,
            "path": null,
            "content": "",
        }))
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[tauri::command]
pub fn get_launch_phases() -> Vec<String> {
    vec![
        "checking_java".to_string(),
        "downloading_java".to_string(),
        "extracting_java".to_string(),
        "preparing_launch".to_string(),
        "downloading_libraries".to_string(),
        "launching".to_string(),
        "completed".to_string(),
        "error".to_string(),
        "cancelled".to_string(),
    ]
}

/// 取消正在进行的游戏启动流程。
///
/// 设置 GameLauncherState 中的取消标志为 true。
/// GameLauncher 在以下关键检查点会检测到取消并中止：
/// - Java 环境准备完成后（下载版本文件前）
/// - 下载库文件前
/// - 启动游戏进程前
/// - 下载 Java 前（download_and_install_java 内部）
///
/// 同时也会触发 cancel_java_download 以取消可能并发的 Java 下载。
#[tauri::command]
pub fn cancel_game_launch(
    state: State<'_, GameLauncherState>,
    global_java_mgr: State<'_, Arc<crate::commands::java_download::GlobalJavaDownloadManager>>,
) -> Result<bool, String> {
    info!("请求取消游戏启动");
    let launch_cancelled = state.request_cancel_launch();
    // 同时取消可能正在进行的 Java 下载
    let java_cancelled = global_java_mgr.request_cancel();
    if !launch_cancelled && !java_cancelled {
        warn!("没有正在进行的游戏启动或 Java 下载可取消");
    }
    Ok(launch_cancelled || java_cancelled)
}
