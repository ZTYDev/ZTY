use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::process::Command;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use tokio::sync::RwLock as TokioRwLock;
use arc_swap::ArcSwapOption;
use tracing::{info, warn, error, debug};
use chrono::{Datelike, Timelike};
use crate::managers::java_downloader::{JavaDownloader, JavaDistribution};
use crate::managers::minecraft_downloader::{MinecraftDownloader, LibraryEntry};
use crate::managers::java_scanner::JavaScanner;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum LaunchPhase {
    #[serde(rename = "checking_java")]
    CheckingJava,
    #[serde(rename = "downloading_java")]
    DownloadingJava,
    #[serde(rename = "extracting_java")]
    ExtractingJava,
    #[serde(rename = "preparing_launch")]
    PreparingLaunch,
    #[serde(rename = "downloading_libraries")]
    DownloadingLibraries,
    #[serde(rename = "launching")]
    Launching,
    #[serde(rename = "waiting_for_window")]
    WaitingForWindow,
    #[serde(rename = "awaiting_java_choice")]
    AwaitingJavaChoice,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "cancelled")]
    Cancelled,
}

impl std::fmt::Display for LaunchPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LaunchPhase::CheckingJava => write!(f, "检查 Java"),
            LaunchPhase::DownloadingJava => write!(f, "下载 Java"),
            LaunchPhase::ExtractingJava => write!(f, "解压 Java"),
            LaunchPhase::PreparingLaunch => write!(f, "准备启动"),
            LaunchPhase::DownloadingLibraries => write!(f, "下载库文件"),
            LaunchPhase::Launching => write!(f, "启动游戏"),
            LaunchPhase::WaitingForWindow => write!(f, "等待游戏窗口"),
            LaunchPhase::AwaitingJavaChoice => write!(f, "等待选择 Java 获取方式"),
            LaunchPhase::Completed => write!(f, "完成"),
            LaunchPhase::Error => write!(f, "错误"),
            LaunchPhase::Cancelled => write!(f, "已取消"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchProgress {
    pub phase: LaunchPhase,
    pub phase_progress: f64,
    pub total_progress: f64,
    pub message: String,
    #[serde(default)]
    pub details: Option<String>,
}

// ==================== Windows 窗口检测 ====================
#[cfg(windows)]
mod window_detection {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tracing::debug;

    // Windows API 常量
    const GWL_STYLE: i32 = -16;
    const GWL_EXSTYLE: i32 = -20;
    const WS_VISIBLE: i32 = 0x10000000;
    const WS_EX_TOOLWINDOW: i32 = 0x00000080;

    // Windows API 函数声明
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(lpEnumFunc: Option<unsafe extern "system" fn(hwnd: isize, lParam: isize) -> i32>, lParam: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, lpdwProcessId: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetWindowTextW(hwnd: isize, lpString: *mut u16, nMaxCount: i32) -> i32;
        fn GetWindowLongPtrW(hwnd: isize, nIndex: i32) -> isize;
    }

    // 线程局部存储，用于在回调中共享数据
    thread_local! {
        static CURRENT_PID: std::cell::Cell<u32> = std::cell::Cell::new(0);
        static FOUND_WINDOW: AtomicBool = AtomicBool::new(false);
    }

    unsafe extern "system" fn window_enum_callback(hwnd: isize, _lParam: isize) -> i32 {
        let target_pid = CURRENT_PID.with(|p| p.get());
        let mut window_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut window_pid);

        if window_pid == target_pid {
            if IsWindowVisible(hwnd) != 0 {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as i32;
                let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as i32;

                if (style & WS_VISIBLE) != 0 && (ex_style & WS_EX_TOOLWINDOW) == 0 {
                    let mut title_buf = [0u16; 256];
                    let len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), 256);
                    if len > 0 {
                        let title = String::from_utf16_lossy(&title_buf[..len as usize]);
                        debug!("找到进程 {} 的可见窗口: {}", target_pid, title);
                    }
                    FOUND_WINDOW.with(|f| f.store(true, Ordering::SeqCst));
                    return 0; // 停止枚举
                }
            }
        }
        1 // 继续枚举
    }

    /// 检查给定进程是否有可见的窗口
    pub fn process_has_visible_window(pid: u32) -> bool {
        FOUND_WINDOW.with(|f| f.store(false, Ordering::SeqCst));
        CURRENT_PID.with(|p| p.set(pid));

        unsafe {
            EnumWindows(Some(window_enum_callback), pid as isize);
        }

        FOUND_WINDOW.with(|f| f.load(Ordering::SeqCst))
    }

    /// 检查游戏进程是否正在运行
    /// 使用 Win32 OpenProcess API，避免 spawn tasklist.exe 导致控制台窗口闪烁
    /// Bug L-08 修复(方案B): 使用 PROCESS_QUERY_LIMITED_INFORMATION (权限要求更低),
    /// 并通过 GetLastError 区分"权限不足"和"进程不存在". 权限不足时保守返回 true.
    pub fn is_process_running(pid: u32) -> bool {
        #[link(name = "kernel32")]
        extern "system" {
            fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: i32, dwProcessId: u32) -> isize;
            fn CloseHandle(hObject: isize) -> i32;
            fn GetLastError() -> u32;
        }

        // PROCESS_QUERY_LIMITED_INFORMATION 权限要求更低, 适用于跨权限查询
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        const ERROR_ACCESS_DENIED: u32 = 5;
        const ERROR_INVALID_PARAMETER: u32 = 87;

        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle == 0 {
                let err = GetLastError();
                // ERROR_INVALID_PARAMETER 表示进程确实不存在
                if err == ERROR_INVALID_PARAMETER {
                    return false;
                }
                // ERROR_ACCESS_DENIED 表示进程存在但权限不足, 保守返回 true
                if err == ERROR_ACCESS_DENIED {
                    return true;
                }
                // 其他错误也保守返回 true, 避免误杀运行中的游戏
                return true;
            }
            CloseHandle(handle);
            true
        }
    }
}

#[cfg(not(windows))]
mod window_detection {
    // Bug L-03 修复(方案B): 非 Windows 平台使用 /proc 文件系统检查进程是否存在,
    // 原实现直接返回 true, 导致启动器误判游戏进程始终运行, 无法正确检测崩溃.
    pub fn process_has_visible_window(_pid: u32) -> bool {
        // 非 Windows 平台暂无可靠的窗口检测 API, 返回 false 让调用方通过进程存在性判断
        false
    }

    pub fn is_process_running(pid: u32) -> bool {
        // Unix-like 系统通过 /proc/<pid> 检查进程是否存在
        #[cfg(target_os = "linux")]
        {
            return std::path::Path::new(&format!("/proc/{}", pid)).exists();
        }
        #[cfg(target_os = "macos")]
        {
            // macOS 无 /proc, 使用 kill -0 <pid> 检测进程是否存在
            // 0 信号不会实际发送信号, 仅检查权限和进程存在性
            let output = std::process::Command::new("kill")
                .arg("-0")
                .arg(pid.to_string())
                .output();
            return output.map(|o| o.status.success()).unwrap_or(false);
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = pid;
            false
        }
    }
}

use window_detection::{process_has_visible_window, is_process_running};

/// 等待游戏窗口出现
/// 返回 true 如果窗口出现，返回 false 如果超时
/// Bug L-07 修复: 使用 tokio::select! 和 JoinHandle 确保后台任务可取消
/// 避免游戏提前退出时后台任务继续运行导致资源泄漏
pub async fn wait_for_game_window(
    child: &mut std::process::Child,
    timeout_secs: u64,
    check_interval_ms: u64,
    cancel: Option<Arc<AtomicBool>>,
    progress_callback: impl Fn(LaunchProgress) + Send + Sync,
) -> Result<bool, String> {
    use std::time::{Duration, Instant};

    let pid = child.id();
    info!("开始等待游戏窗口出现 (PID: {}, 超时: {}秒)", pid, timeout_secs);

    let start_time = Instant::now();
    let timeout_duration = Duration::from_secs(timeout_secs);
    let check_interval = Duration::from_millis(check_interval_ms);

    let mut last_progress_report = Duration::ZERO;
    let progress_interval = Duration::from_secs(1);

    loop {
        // 等待窗口期间响应用户取消: 否则启动任务会一直占用到超时,
        // 在此期间无法启动其他版本 (GameLauncherState 仍认为启动进行中).
        if let Some(flag) = &cancel {
            if flag.load(Ordering::SeqCst) {
                warn!("等待游戏窗口期间收到取消请求, 中止等待 (PID: {})", pid);
                return Err("启动已取消".to_string());
            }
        }

        // 直接查询子进程状态. 不使用 PID 轮询: 进程退出后 PID 可能被系统复用,
        // 会导致崩溃的游戏被误判为"仍在运行"而干等 240 秒.
        match child.try_wait() {
            Ok(Some(status)) => {
                warn!("游戏进程在窗口出现前已退出: {}", status);
                progress_callback(LaunchProgress {
                    phase: LaunchPhase::Error,
                    phase_progress: 0.0,
                    total_progress: 0.0,
                    message: "游戏进程意外退出".to_string(),
                    details: Some(format!(
                        "游戏在显示窗口前就崩溃或退出了 (退出码: {})，请检查日志",
                        status
                    )),
                });
                return Err(format!("游戏进程已退出 ({})", status));
            }
            Ok(None) => {}
            Err(e) => {
                warn!("检查游戏进程状态失败: {}", e);
            }
        }

        // 检查是否超时
        let elapsed = start_time.elapsed();
        if elapsed >= timeout_duration {
            warn!("等待游戏窗口超时 ({}秒)", timeout_secs);
            progress_callback(LaunchProgress {
                phase: LaunchPhase::Error,
                phase_progress: 0.0,
                total_progress: 0.0,
                message: "游戏启动超时".to_string(),
                details: Some(format!(
                    "等待 {} 秒后游戏窗口仍未出现，进程可能启动失败",
                    timeout_secs
                )),
            });
            return Ok(false);
        }

        // 检查窗口是否出现
        if process_has_visible_window(pid) {
            let elapsed_secs = elapsed.as_secs();
            info!("游戏窗口已出现！ (耗时: {}秒)", elapsed_secs);
            progress_callback(LaunchProgress {
                phase: LaunchPhase::Completed,
                phase_progress: 100.0,
                total_progress: 100.0,
                message: "游戏启动成功".to_string(),
                details: Some(format!("窗口在 {} 秒后出现", elapsed_secs)),
            });
            return Ok(true);
        }

        // 定期发送进度更新（每秒一次）
        if elapsed.saturating_sub(last_progress_report) >= progress_interval {
            let elapsed_secs = elapsed.as_secs();
            let progress = (elapsed_secs as f64 / timeout_secs as f64 * 100.0).min(99.0);

            debug!(
                "等待游戏窗口... ({}/{}秒, 进度: {:.0}%)",
                elapsed_secs, timeout_secs, progress
            );

            progress_callback(LaunchProgress {
                phase: LaunchPhase::WaitingForWindow,
                phase_progress: progress,
                total_progress: 95.0,
                message: format!("等待游戏窗口出现... ({}/{}秒)", elapsed_secs, timeout_secs),
                details: Some(format!(
                    "游戏进程正在运行 (PID: {})，正在等待窗口出现\n\
                     如果长时间无响应，请检查游戏日志",
                    pid
                )),
            });

            last_progress_report = elapsed;
        }

        tokio::time::sleep(check_interval).await;
    }
}

pub fn terminate_game_process(pid: u32) {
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

/// Java 获取方式选择
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JavaChoice {
    /// 自动下载
    AutoDownload,
    /// 检查整台电脑
    ScanSystem,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameLaunchConfig {
    pub version_id: String,
    pub username: String,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub user_type: Option<String>,
    pub game_directory: PathBuf,
    /// 版本隔离: true 时把存档/模组/配置放在 instances/<version_id> 目录,
    /// 但 libraries/assets/versions 安装文件仍共用 game_directory
    #[serde(default)]
    pub isolated: bool,
    #[serde(default)]
    pub custom_java_path: Option<PathBuf>,
    pub auto_download_java: bool,
    pub preferred_distribution: String,
    #[serde(default)]
    pub custom_jvm_args: Vec<String>,
    #[serde(default)]
    pub custom_game_args: Vec<String>,
    pub min_memory_mb: u32,
    pub max_memory_mb: u32,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    pub fullscreen: bool,
    #[serde(default)]
    pub server_address: Option<String>,
    #[serde(default)]
    pub server_port: Option<u16>,
    /// Java 获取方式选择（仅当 ZTY 目录没有所需 Java 时使用）
    /// 如果为 None，表示需要弹窗让用户选择
    /// 如果为 Some，按照选择执行
    #[serde(default)]
    pub java_choice: Option<JavaChoice>,
    /// authlib-injector JVM 参数 (用于第三方皮肤站账号登录)
    /// 包含 -javaagent 与 -Dauthlibinjector.yggdrasil.prefetched 参数,
    /// 必须置于 JVM 参数列表最前 (在 -cp / main_class 之前)
    #[serde(default)]
    pub authlib_injector_args: Vec<String>,
    /// 启动前是否校验并自动修复游戏文件完整性 (设置中可关闭, 默认开启)
    #[serde(default = "default_true")]
    pub verify_integrity: bool,
}

fn default_true() -> bool {
    true
}

async fn wait_for_cancel_flag(cancel: Option<Arc<AtomicBool>>) {
    let Some(flag) = cancel else {
        return std::future::pending().await;
    };
    loop {
        if flag.load(Ordering::SeqCst) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// 首次启动时写入默认 options.txt (简体中文).
/// 已存在 options.txt 时保持用户已有设置, 不做覆盖.
fn ensure_default_game_options(game_data_dir: &Path) {
    let options_path = game_data_dir.join("options.txt");
    if options_path.exists() {
        return;
    }
    match std::fs::write(&options_path, "lang:zh_cn\n") {
        Ok(_) => info!("[Launch] 首次启动, 已预置游戏语言为简体中文"),
        Err(e) => warn!("[Launch] 写入默认 options.txt 失败: {}", e),
    }
}

impl Default for GameLaunchConfig {
    fn default() -> Self {
        Self {
            version_id: String::new(),
            username: String::new(),
            uuid: None,
            access_token: None,
            user_type: None,
            game_directory: PathBuf::from("."),
            isolated: false,
            custom_java_path: None,
            auto_download_java: false,
            preferred_distribution: "temurin".to_string(),
            custom_jvm_args: Vec::new(),
            custom_game_args: Vec::new(),
            min_memory_mb: 512,
            max_memory_mb: 2048,
            width: None,
            height: None,
            fullscreen: false,
            server_address: None,
            server_port: None,
            java_choice: None,
            authlib_injector_args: Vec::new(),
            verify_integrity: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameLaunchResult {
    pub success: bool,
    pub pid: Option<u32>,
    pub java_path: String,
    pub java_version: u32,
    #[serde(default)]
    pub error_message: Option<String>,
    pub log_file: String,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(non_snake_case)]
struct LibraryDownloadInfo {
    artifact: Option<LibraryArtifact>,
    #[serde(default)]
    classifiers: Option<std::collections::HashMap<String, LibraryArtifact>>,
}

#[derive(Debug, Clone, Deserialize)]
struct LibraryArtifact {
    path: String,
    #[allow(dead_code)]
    url: Option<String>,
    #[allow(dead_code)]
    sha1: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct OsRule {
    name: Option<String>,
    #[serde(default)]
    arch: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct LibraryRule {
    action: String,
    os: Option<OsRule>,
    #[serde(default)]
    features: Option<GameFeatures>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[allow(non_snake_case)]
struct GameFeatures {
    #[serde(default)]
    is_demo_user: Option<bool>,
    #[serde(default)]
    has_custom_resolution: Option<bool>,
    #[serde(default)]
    has_quick_plays_support: Option<bool>,
    #[serde(default)]
    is_quick_play_singleplayer: Option<bool>,
    #[serde(default)]
    is_quick_play_multiplayer: Option<bool>,
    #[serde(default)]
    is_quick_play_realms: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(non_snake_case)]
struct Library {
    name: String,
    downloads: Option<LibraryDownloadInfo>,
    #[serde(default)]
    rules: Option<Vec<LibraryRule>>,
    #[serde(default)]
    natives: Option<std::collections::HashMap<String, String>>,
}

#[derive(Debug, Clone, Deserialize)]
struct AssetIndex {
    id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(non_snake_case)]
struct JavaVersionReq {
    component: Option<String>,
    majorVersion: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(non_snake_case)]
struct VersionJsonRoot {
    #[serde(default)]
    mainClass: Option<String>,
    #[serde(default)]
    assetIndex: Option<AssetIndex>,
    #[serde(default)]
    assets: Option<String>,
    #[serde(default, rename = "type")]
    type_: Option<String>,
    #[serde(default)]
    libraries: Vec<Library>,
    #[serde(default)]
    arguments: Option<Arguments>,
    #[serde(default)]
    minecraftArguments: Option<String>,
    #[serde(default)]
    javaVersion: Option<JavaVersionReq>,
    #[allow(dead_code)]
    #[serde(default)]
    id: Option<String>,
    // Bug L-05 修复(方案B): 添加 inheritsFrom 字段支持版本继承
    #[serde(default)]
    inheritsFrom: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Arguments {
    #[serde(default)]
    jvm: Option<Vec<ArgumentValue>>,
    #[serde(default)]
    game: Option<Vec<ArgumentValue>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum ArgumentValue {
    Plain(String),
    WithRules(ArgumentWithRules),
}

#[derive(Debug, Clone, Deserialize)]
struct ArgumentWithRules {
    #[serde(default)]
    rules: Option<Vec<LibraryRule>>,
    value: ArgumentValueInner,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum ArgumentValueInner {
    Single(String),
    Multi(Vec<String>),
}

/// 库文件 SHA1 校验缓存条目。
/// 文件大小与修改时间都未变化时, 认为内容未变, 直接复用上次的 SHA1 结果,
/// 避免每次启动都对整个 libraries 目录做全量哈希 (机械硬盘上可达数十秒)。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct VerifyCacheEntry {
    size: u64,
    mtime_nanos: i64,
    sha1: String,
}

#[derive(Clone)]
pub struct GameLauncher {
    pub base_path: PathBuf,
    pub java_dir: PathBuf,
    pub java_downloader: Arc<JavaDownloader>,
    pub downloader: Arc<MinecraftDownloader>,    // Bug L-14 修复: 使用 arc-swap 无锁原语替代 TokioRwLock, 消除 async 上下文中的锁竞争.
    // ArcSwapOption::load() 是无锁原子读, 不会阻塞 tokio 工作线程.
    // 注意: arc-swap 的 RefCnt 要求 T: Sized, 因此用 Box<dyn Fn> 包裹 (Box 使 trait object 变为 Sized).
    progress_callback: Arc<ArcSwapOption<Box<dyn Fn(LaunchProgress) + Send + Sync>>>,
    /// 游戏启动取消标志，由外部命令（launch_game_with_progress 等）通过
    /// `set_cancel_flag` 注入。launch_game 和 download_and_install_java 会在
    /// 关键检查点读取此标志，若为 true 则中止启动并返回 "启动已取消"。
    cancel_flag: Arc<TokioRwLock<Option<Arc<AtomicBool>>>>,
}

fn format_argfile_content(all_args: &[String]) -> String {
    let mut content = String::new();
    for arg in all_args {
        if arg.contains(' ') || arg.contains('\t') || arg.contains('"') {
            let escaped = arg.replace('\\', "\\\\").replace('"', "\\\"");
            content.push('"');
            content.push_str(&escaped);
            content.push('"');
        } else {
            content.push_str(arg);
        }
        content.push('\n');
    }
    content
}

impl GameLauncher {
    pub fn new(base_path: PathBuf) -> Self {
        let java_dir = base_path.join("java");
        std::fs::create_dir_all(&java_dir).ok();
        Self::cleanup_legacy_argfiles(&base_path);
        let java_downloader = Arc::new(JavaDownloader::new(base_path.clone()));
        let downloader = Arc::new(MinecraftDownloader::new(base_path.clone()));

        Self {
            base_path,
            java_dir,
            java_downloader,
            downloader,
            progress_callback: Arc::new(ArcSwapOption::empty()),
            cancel_flag: Arc::new(TokioRwLock::new(None)),
        }
    }

    fn cleanup_legacy_argfiles(base_path: &std::path::Path) {
        let mut roots = vec![base_path.join(".minecraft")];
        if let Ok(entries) = std::fs::read_dir(base_path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    roots.push(p);
                }
            }
        }
        for root in roots {
            let Ok(entries) = std::fs::read_dir(&root) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name.starts_with("launcher_args") && name.ends_with(".txt") {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
            let now = std::time::SystemTime::now();
            for entry in entries.flatten() {
                let p = entry.path();
                let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name.starts_with("zty-launch-") && name.ends_with(".args.txt") {
                    let stale = entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .map(|t| {
                            now.duration_since(t)
                                .map(|d| d.as_secs() > 3600)
                                .unwrap_or(false)
                        })
                        .unwrap_or(false);
                    if stale {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
        }
    }

    pub async fn set_progress_callback<F>(&self, callback: F)
    where
        F: Fn(LaunchProgress) + Send + Sync + 'static,
    {
        // Bug L-14 修复: 无锁存储, 不再需要 write().await
        // 用 Box 包裹使 dyn Fn 变为 Sized, 满足 arc-swap 的 RefCnt 约束.
        self.progress_callback.store(Some(Arc::new(Box::new(callback))));
    }

    /// 设置取消标志，供 launch_game 在关键点检查
    pub async fn set_cancel_flag(&self, flag: Arc<AtomicBool>) {
        let mut cf = self.cancel_flag.write().await;
        *cf = Some(flag);
    }

    /// 检查游戏进程是否仍在运行 (供游玩时长统计任务使用)
    pub fn is_game_process_running(pid: u32) -> bool {
        is_process_running(pid)
    }

    /// 检查是否已取消。无取消标志时返回 false。
    async fn is_cancelled(&self) -> bool {
        let cf = self.cancel_flag.read().await;
        cf.as_ref().map_or(false, |f| f.load(Ordering::SeqCst))
    }

    /// 检测并确保模组加载器 (Forge/NeoForge) 的打补丁 client.jar 已生成.
    ///
    /// 识别方式不再依赖版本 ID 命名, 而是读取 version.json 中
    /// `arguments.game` 的 `--fml.forgeVersion` / `--fml.neoForgeVersion`,
    /// 因此自定义版本名、导入的版本目录也能正确识别.
    ///
    /// 生成方式为原生 processors (见 `managers::forge_installer`):
    /// 不再调用官方 installer 的 `--installClient`, 从而:
    /// - 依赖下载全部走启动器镜像与全局限速
    /// - 有分步进度, 可取消
    /// - 产物与官方 installer 一致, 且不会在 versions 目录留下幽灵版本
    async fn ensure_modloader_client_jar(
        &self,
        version_id: &str,
        version_json_path: &Path,
        game_dir: &Path,
        javaw_path: &Path,
    ) -> Result<Option<PathBuf>, String> {
        let content = std::fs::read_to_string(version_json_path)
            .map_err(|e| format!("读取 {} 的 version.json 失败: {}", version_id, e))?;
        let parsed: serde_json::Value = serde_json::from_str(&content)
            .map_err(|e| format!("解析 {} 的 version.json 失败: {}", version_id, e))?;

        let parent_id = parsed
            .get("inheritsFrom")
            .and_then(|v| v.as_str())
            .unwrap_or(version_id)
            .to_string();

        // 从 arguments.game 提取 FML 参数, 不依赖版本 ID 命名.
        // 先过滤出纯字符串参数, 避免新版 version.json 中带 rules 的对象打乱 key/value 配对.
        let mut forge_version: Option<String> = None;
        let mut neoforge_version: Option<String> = None;
        let mut fml_mc_version: Option<String> = None;

        let game_args: Vec<&str> = parsed
            .get("arguments")
            .and_then(|a| a.get("game"))
            .and_then(|g| g.as_array())
            .map(|args| args.iter().filter_map(|value| value.as_str()).collect())
            .unwrap_or_default();

        for pair in game_args.windows(2) {
            match pair[0] {
                "--fml.forgeVersion" => forge_version = Some(pair[1].to_string()),
                "--fml.neoForgeVersion" => neoforge_version = Some(pair[1].to_string()),
                "--fml.mcVersion" => fml_mc_version = Some(pair[1].to_string()),
                _ => {}
            }
        }

        // NeoForge 1.20.1 的历史版本 (net.neoforged:forge 47.1.x) 沿用 Forge 的
        // `--fml.forgeVersion` 参数, 只能通过库坐标区分, 否则会被误判为 Forge,
        // 从而去下载不存在的 Forge installer.
        let has_neoforged_library = parsed
            .get("libraries")
            .and_then(|l| l.as_array())
            .map(|libs| {
                libs.iter()
                    .filter_map(|lib| lib.get("name").and_then(|n| n.as_str()))
                    .any(|name| name.starts_with("net.neoforged"))
            })
            .unwrap_or(false);

        let (loader_name, loader_version, loader_key) = match (&forge_version, &neoforge_version) {
            // 新版 NeoForge 一定带 --fml.neoForgeVersion;
            // 只有 Forge 参数 + net.neoforged 库 = 1.20.1 的 NeoForge 历史版本
            (Some(version), None) if has_neoforged_library => {
                ("NeoForge", version.clone(), "neoforge-legacy")
            }
            (Some(version), _) => ("Forge", version.clone(), "forge"),
            (None, Some(version)) => ("NeoForge", version.clone(), "neoforge"),
            // Fabric / Quilt / 原版不需要客户端补丁
            (None, None) => return Ok(None),
        };

        let mc_version = fml_mc_version.unwrap_or_else(|| parent_id.clone());

        let libraries_dir = game_dir.join("libraries");
        let mc_jar = game_dir
            .join("versions")
            .join(&parent_id)
            .join(format!("{}.jar", parent_id));
        if !mc_jar.exists() {
            return Err(format!(
                "{} 需要原版客户端 jar, 但文件不存在: {:?}",
                loader_name, mc_jar
            ));
        }

        // 打补丁后的客户端 jar 路径 (与 install_profile 的 PATCHED 输出一致)
        let client_jar = match loader_key {
            "forge" => {
                let full_version = format!("{}-{}", mc_version, loader_version);
                libraries_dir
                    .join("net")
                    .join("minecraftforge")
                    .join("forge")
                    .join(&full_version)
                    .join(format!("forge-{}-client.jar", full_version))
            }
            "neoforge-legacy" => {
                let full_version = format!("{}-{}", mc_version, loader_version);
                libraries_dir
                    .join("net")
                    .join("neoforged")
                    .join("forge")
                    .join(&full_version)
                    .join(format!("forge-{}-client.jar", full_version))
            }
            _ => libraries_dir
                .join("net")
                .join("neoforged")
                .join("neoforge")
                .join(&loader_version)
                .join(format!("neoforge-{}-client.jar", loader_version)),
        };

        // installer 缓存目录 (按加载器+版本隔离, 避免不同 installer 的内部数据互相覆盖)
        let installer_cache = self
            .base_path
            .join("cache")
            .join("installers")
            .join(format!("{}-{}", loader_key, loader_version));

        // 优先使用上次安装记录的产物路径 (不同加载器版本的 client.jar 位置可能不同)
        if let Ok(saved) = std::fs::read_to_string(installer_cache.join("client-jar.txt")) {
            let saved_path = PathBuf::from(saved.trim());
            if Self::is_valid_client_jar(&saved_path) {
                debug!(
                    "[mod-loader] {} client.jar 已就绪, 跳过补丁: {:?}",
                    loader_name, saved_path
                );
                return Ok(Some(saved_path));
            }
        }

        // 已生成且结构完整 -> 直接跳过, 支持离线启动
        if Self::is_valid_client_jar(&client_jar) {
            debug!(
                "[mod-loader] {} client.jar 已就绪, 跳过补丁: {:?}",
                loader_name, client_jar
            );
            return Ok(Some(client_jar));
        }

        tokio::fs::create_dir_all(&installer_cache)
            .await
            .map_err(|e| format!("创建 installer 缓存目录失败: {}", e))?;

        let installer_path = installer_cache.join(format!(
            "{}-{}-installer.jar",
            loader_key, loader_version
        ));

        let installer_urls: Vec<String> = match loader_key {
            "forge" => vec![
                format!(
                    "https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/{mcver}-{ver}/forge-{mcver}-{ver}-installer.jar",
                    mcver = mc_version,
                    ver = loader_version
                ),
                format!(
                    "https://files.minecraftforge.net/maven/net/minecraftforge/forge/{mcver}-{ver}/forge-{mcver}-{ver}-installer.jar",
                    mcver = mc_version,
                    ver = loader_version
                ),
            ],
            // NeoForge 1.20.1 历史版本: net.neoforged:forge:1.20.1-47.1.x
            "neoforge-legacy" => vec![
                format!(
                    "https://bmclapi2.bangbang93.com/maven/net/neoforged/forge/{mcver}-{ver}/forge-{mcver}-{ver}-installer.jar",
                    mcver = mc_version,
                    ver = loader_version
                ),
                format!(
                    "https://maven.neoforged.net/releases/net/neoforged/forge/{mcver}-{ver}/forge-{mcver}-{ver}-installer.jar",
                    mcver = mc_version,
                    ver = loader_version
                ),
            ],
            _ => vec![
                format!(
                    "https://bmclapi2.bangbang93.com/maven/net/neoforged/neoforge/{ver}/neoforge-{ver}-installer.jar",
                    ver = loader_version
                ),
                format!(
                    "https://maven.neoforged.net/releases/net/neoforged/neoforge/{ver}/neoforge-{ver}-installer.jar",
                    ver = loader_version
                ),
            ],
        };

        let cancel = self.cancel_flag.read().await.clone();

        // installer 体积过小或不是有效 jar 时重新下载
        let need_download = match std::fs::metadata(&installer_path) {
            Ok(meta) => {
                meta.len() < 1_000_000
                    || std::fs::File::open(&installer_path)
                        .ok()
                        .and_then(|file| zip::ZipArchive::new(file).ok())
                        .is_none()
            }
            Err(_) => true,
        };

        if need_download {
            self.send_progress(LaunchProgress {
                phase: LaunchPhase::DownloadingLibraries,
                phase_progress: 0.0,
                total_progress: 25.0,
                message: format!("正在下载 {} installer...", loader_name),
                details: Some(loader_version.clone()),
            });
            self.downloader
                .download_url_to(
                    &installer_urls,
                    &installer_path,
                    None,
                    None,
                    cancel.clone(),
                )
                .await
                .map_err(|e| format!("下载 {} installer 失败: {}", loader_name, e))?;
        }

        // 原版 client_mappings 路径: processor 会把 mojmaps 落到这里
        let vanilla_json = game_dir
            .join("versions")
            .join(&parent_id)
            .join(format!("{}.json", parent_id));
        let mappings_path = Self::resolve_client_mappings_path(&vanilla_json, &libraries_dir);

        let launcher_for_progress = self.clone();
        let loader_display = loader_name.to_string();
        let progress: crate::managers::forge_installer::ProgressCallback =
            std::sync::Arc::new(move |fraction: f64, message: String| {
                let fraction = fraction.clamp(0.0, 1.0);
                launcher_for_progress.send_progress(LaunchProgress {
                    phase: LaunchPhase::DownloadingLibraries,
                    phase_progress: fraction * 100.0,
                    total_progress: 25.0 + fraction * 15.0,
                    message,
                    details: Some(loader_display.clone()),
                });
            });

        let java_path = Self::console_java_path(javaw_path);
        // 原版映射下载信息: 让 installer 通过启动器镜像预下载映射, 跳过直连 Mojang
        let mappings_source = Self::resolve_client_mappings_source(&vanilla_json);

        let request = crate::managers::forge_installer::InstallerRequest {
            loader_name,
            loader_version: &loader_version,
            mc_version: &mc_version,
            game_dir,
            libraries_dir: &libraries_dir,
            installer_path: &installer_path,
            mc_jar: &mc_jar,
            mappings_path: mappings_path.as_deref(),
            mappings_source,
            java_path: &java_path,
            cache_dir: &installer_cache,
            downloader: &self.downloader,
            cancel: cancel.clone(),
            progress: Some(progress),
        };

        let outcome = crate::managers::forge_installer::install_client(&request)
            .await
            .map_err(|e| format!("{} 补丁安装失败: {}", loader_name, e))?;

        if let Some(flag) = &cancel {
            if flag.load(Ordering::SeqCst) {
                return Err("启动已取消".to_string());
            }
        }

        let produced = outcome.client_jar.unwrap_or(client_jar);
        if !Self::is_valid_client_jar(&produced) {
            return Err(format!(
                "{} client.jar 未生成或已损坏: {:?}",
                loader_name, produced
            ));
        }

        // 记录产物路径, 下次启动直接校验并跳过补丁
        let _ = std::fs::write(
            installer_cache.join("client-jar.txt"),
            produced.to_string_lossy().as_bytes(),
        );

        // 清理旧版 "跑官方 installer" 留下的幽灵版本目录
        if let Some(profile_version) = outcome.profile_version {
            self.cleanup_installer_leftover(game_dir, &profile_version, version_id);
        }

        info!(
            "[mod-loader] {} client.jar 原生补丁完成: {:?}",
            loader_name, produced
        );
        Ok(Some(produced))
    }

    /// 读取原版 version.json 中 client_mappings.path, 得到落盘位置
    fn resolve_client_mappings_path(version_json: &Path, libraries_dir: &Path) -> Option<PathBuf> {
        let content = std::fs::read_to_string(version_json).ok()?;
        let parsed: serde_json::Value = serde_json::from_str(&content).ok()?;
        parsed
            .get("downloads")
            .and_then(|downloads| downloads.get("client_mappings"))
            .and_then(|mappings| mappings.get("path"))
            .and_then(|path| path.as_str())
            .map(|path| libraries_dir.join(path))
    }

    /// 读取原版 version.json 中 client_mappings 的下载信息 (url/sha1/size),
    /// 供启动器通过镜像预下载, 避免 installer 直连 Mojang 失败.
    fn resolve_client_mappings_source(
        version_json: &Path,
    ) -> Option<crate::managers::forge_installer::MappingsSource> {
        let content = std::fs::read_to_string(version_json).ok()?;
        let parsed: serde_json::Value = serde_json::from_str(&content).ok()?;
        let mappings = parsed.get("downloads")?.get("client_mappings")?;
        let url = mappings.get("url")?.as_str()?.to_string();
        let sha1 = mappings.get("sha1").and_then(|v| v.as_str()).map(str::to_string);
        let size = mappings.get("size").and_then(|v| v.as_i64());
        Some(crate::managers::forge_installer::MappingsSource { url, sha1, size })
    }

    /// 控制台版 Java: processor 需要 stdout/stderr, Windows 下 javaw 可能没有输出
    fn console_java_path(javaw_path: &Path) -> PathBuf {
        let file_name = javaw_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if file_name.eq_ignore_ascii_case("javaw.exe") {
            let candidate = javaw_path.with_file_name("java.exe");
            if candidate.exists() {
                return candidate;
            }
        }
        javaw_path.to_path_buf()
    }

    /// 判断 client.jar 是否为结构完整的 jar
    fn is_valid_client_jar(path: &Path) -> bool {
        let meta = match std::fs::metadata(path) {
            Ok(meta) => meta,
            Err(_) => return false,
        };
        if meta.len() < 100_000 {
            return false;
        }
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(_) => return false,
        };
        let mut archive = match zip::ZipArchive::new(file) {
            Ok(archive) => archive,
            Err(_) => return false,
        };
        // 原版/补丁后的客户端 jar 不含 MANIFEST.MF, 只校验 zip 结构与条目数量
        archive.len() >= 100
    }

    /// 清理官方 installer 旧流程留下的 `versions/<installer_id>` 目录.
    /// 只在目录内容完全是 installer 产物时删除, 避免误删用户数据.
    fn cleanup_installer_leftover(&self, game_dir: &Path, profile_version: &str, version_id: &str) {
        if profile_version.is_empty() || profile_version == version_id {
            return;
        }

        let dir = game_dir.join("versions").join(profile_version);
        if !dir.is_dir() {
            return;
        }

        let json_path = dir.join(format!("{}.json", profile_version));
        let content = match std::fs::read_to_string(&json_path) {
            Ok(content) => content,
            Err(_) => return,
        };
        let parsed: serde_json::Value = match serde_json::from_str(&content) {
            Ok(parsed) => parsed,
            Err(_) => return,
        };
        if parsed.get("id").and_then(|value| value.as_str()) != Some(profile_version) {
            return;
        }

        // 目录中一旦出现存档/模组/资源包等用户数据就放弃删除
        let allowed = [
            format!("{}.json", profile_version),
            format!("{}.jar", profile_version),
        ];
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !allowed.iter().any(|item| item == &name) && name != "natives" {
                    return;
                }
            }
        }

        match std::fs::remove_dir_all(&dir) {
            Ok(()) => warn!("[mod-loader] 已清理旧 installer 残留版本目录: {:?}", dir),
            Err(e) => warn!("[mod-loader] 清理残留版本目录失败 ({:?}): {}", dir, e),
        }
    }

    /// Bug L-01 修复(方案B): 将 send_progress 改为同步方法, 使用 try_read() 非阻塞读取.
    /// 原实现为 async fn, 在同步闭包中调用时 Future 未被 await, 导致进度回调不执行.
    /// 改为同步后可在任何上下文(包括同步闭包)中直接调用.
    ///
    /// Bug L-14 修复: 改用 ArcSwapOption 无锁读取, 完全消除锁竞争.
    /// load() 返回 Guard, 回调在 Guard 作用域内调用, 持有时间极短(仅一次闭包调用).
    fn send_progress(&self, progress: LaunchProgress) {
        let guard = self.progress_callback.load();
        if let Some(callback) = guard.as_ref() {
            callback(progress);
        }
    }

    /// 读取日志文件最后 n 行，用于崩溃时显示错误
    fn read_log_tail(log_path: &std::path::Path, n: usize) -> String {
        use std::io::{BufRead, BufReader};
        match std::fs::File::open(log_path) {
            Ok(file) => {
                let reader = BufReader::new(file);
                let lines: Vec<String> = reader.lines().filter_map(|l| l.ok()).collect();
                if lines.is_empty() {
                    return String::new();
                }
                let start = if lines.len() > n { lines.len() - n } else { 0 };
                lines[start..].join("\n")
            }
            Err(e) => {
                warn!("无法读取日志文件 {:?}: {}", log_path, e);
                String::new()
            }
        }
    }

    /// 识别模组包名冲突 (java.lang.module.ResolutionException), 给出可操作提示.
    ///
    /// 常见原因: 某个模组 (如 CustomSkinLoader / 小地图) 的 jar 里包含了原版包
    /// (net.minecraft.xxx), 与 Forge 的 minecraft 模块重复导出同一 package,
    /// 导致 ModLauncher 构建模块层失败, 游戏在窗口出现后立即退出.
    fn module_conflict_hint(log_tail: &str) -> Option<String> {
        let idx = log_tail.find("java.lang.module.ResolutionException")?;
        let line = log_tail[idx..]
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string();

        // 形如: Modules customskinloader and minecraft export package net.minecraft.client.renderer to module xx
        let mut offenders: Vec<String> = Vec::new();
        if let Some(rest) = line.split("Modules ").nth(1) {
            if let Some(mods) = rest.split(" export package").next() {
                offenders = mods
                    .split(" and ")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && s != "minecraft")
                    .collect();
            }
        }

        let names = if offenders.is_empty() {
            "相关模组".to_string()
        } else {
            offenders.join("、")
        };

        Some(format!(
            "检测到模组包名冲突：{}\n\
             该模组 jar 与原版 (minecraft) 导出了相同的包，Forge 无法构建模块层。\n\
             请更新该模组到最新版本，或暂时移除它后再启动（常见于 CustomSkinLoader、小地图等模组重复安装/版本过旧）。",
            names
        ))
    }

    /// 根据游戏日志尾部推断闪退原因, 返回面向用户的中文说明 (不含原始日志).
    ///
    /// 前端会把这个文本直接展示在"游戏闪退"窗口里, 因此这里只描述原因与
    /// 处理建议, 原始日志交给"查看日志"按钮跳转日志页查看.
    fn crash_reason(log_tail: &str) -> Option<String> {
        // 模组包名冲突 (ResolutionException) 优先, 提示最具体
        if let Some(hint) = Self::module_conflict_hint(log_tail) {
            return Some(hint);
        }

        let lower = log_tail.to_lowercase();

        if lower.contains("outofmemoryerror") || lower.contains("java heap space") {
            return Some(
                "内存不足（OutOfMemoryError）。\n\
                 建议：在「版本设置 → 内存」中调大最大内存（例如 4096 MB 或更高），或减少同时安装的模组数量。"
                    .to_string(),
            );
        }

        if lower.contains("unsupportedclassversionerror")
            || lower.contains("has been compiled by a more recent version")
            || lower.contains("only recognizes class file versions up to")
        {
            return Some(
                "Java 版本不匹配：模组或游戏是用更高版本的 Java 编译的。\n\
                 建议：在「版本设置 → Java」中选择与游戏版本匹配的 Java（1.16 及以下用 Java 8，1.17+ 用 Java 17，1.20.5+ 用 Java 21）。"
                    .to_string(),
            );
        }

        if lower.contains("missing or unsupported mandatory dependencies")
            || lower.contains("missingdependenciesexception")
            || lower.contains("which is missing")
        {
            return Some(
                "缺少前置模组（依赖未满足），加载器拒绝启动。\n\
                 建议：打开「模组」页点击「检查依赖」自动安装缺失的前置模组，或移除依赖缺失的模组。"
                    .to_string(),
            );
        }

        if lower.contains("mixin apply failed")
            || lower.contains("mixinapplyerror")
            || lower.contains("injection error")
            || lower.contains("critical injection failure")
        {
            return Some(
                "模组注入失败（Mixin 报错），通常是模组与当前游戏/加载器版本不兼容。\n\
                 建议：更新日志中报错的模组到适配当前版本的版本，或暂时移除该模组。"
                    .to_string(),
            );
        }

        if lower.contains("noclassdeffounderror")
            || lower.contains("nosuchmethoderror")
            || lower.contains("classnotfoundexception")
            || lower.contains("incompatibleclasschangeerror")
        {
            return Some(
                "模组或依赖库版本不匹配（找不到类/方法）。\n\
                 建议：把日志中报错的模组及其前置模组更新到适配当前游戏版本的版本，避免混用不同版本。"
                    .to_string(),
            );
        }

        if lower.contains("duplicate mods") || lower.contains("found duplicate mod") {
            return Some(
                "mods 文件夹中存在同一模组的多个版本（重复安装）。\n\
                 建议：删除旧版本的 jar，只保留一个版本后重试。"
                    .to_string(),
            );
        }

        if lower.contains("not a valid mod file")
            || lower.contains("invalid mod file")
            || lower.contains("zip file is empty")
            || lower.contains("zipendofcentraldirectory")
        {
            return Some(
                "mods 文件夹中有损坏的、或不是模组的文件。\n\
                 建议：删除日志中提示的 jar 文件后重试。"
                    .to_string(),
            );
        }

        if lower.contains("pixel format not accelerated")
            || (lower.contains("glfw") && lower.contains("error"))
            || (lower.contains("opengl") && lower.contains("error"))
        {
            return Some(
                "显卡驱动或 OpenGL 初始化失败。\n\
                 建议：更新显卡驱动；笔记本双显卡机型请在显卡控制面板中为 Java 指定「高性能显卡」。"
                    .to_string(),
            );
        }

        if lower.contains("a fatal error has been detected by the java runtime environment")
            || lower.contains("hs_err_pid")
        {
            return Some(
                "Java 虚拟机崩溃（JVM 致命错误）。\n\
                 建议：更换/升级 Java 版本，关闭超频或内存优化软件，并在日志目录查看 hs_err_pid 开头的崩溃报告。"
                    .to_string(),
            );
        }

        if lower.contains("the game crashed whilst") {
            return Some(
                "游戏内部崩溃（Minecraft 原生崩溃报告）。\n\
                 建议：查看日志中崩溃报告里的「Description」和「Caused by」段落，定位具体报错模组。"
                    .to_string(),
            );
        }

        if lower.contains("exception in thread") || lower.contains("caused by:") {
            return Some(
                "游戏启动过程中抛出异常导致退出。\n\
                 建议：点击「查看日志」，在日志中搜索「Caused by」找到具体报错的模组或文件。"
                    .to_string(),
            );
        }

        None
    }

    fn extract_u32(s: &str) -> u32 {
        s.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)
    }

    /// 从 java -version 输出中解析主版本号
    fn parse_java_major_version(output: &str) -> Option<u32> {
        for line in output.lines() {
            if line.contains("version") {
                if let Some(start) = line.find('"') {
                    if let Some(end) = line[start+1..].find('"') {
                        let ver_str = &line[start+1..start+1+end];
                        if ver_str.starts_with("1.") {
                            let parts: Vec<&str> = ver_str.split('.').collect();
                            if parts.len() >= 2 {
                                return parts[1].parse().ok();
                            }
                        } else {
                            let parts: Vec<&str> = ver_str.split('.').collect();
                            if let Some(first) = parts.first() {
                                return first.parse().ok();
                            }
                        }
                    }
                }
            }
        }
        None
    }

    pub fn get_recommended_java_version(mc_version: &str) -> u32 {
        let display_id = crate::utils::version_display_id(mc_version);
        let lower = display_id.to_lowercase();

        // Bug L-17 修复: 合并快照版本判断逻辑，消除重复代码
        // 统一判断是否为快照版本（包含 pre/rc/snapshot 或周版格式如 24w14a）
        let is_snapshot = lower.contains("pre")
            || lower.contains("rc")
            || lower.contains("snapshot")
            || (lower.len() >= 4 && {
                let chars: Vec<char> = lower.chars().collect();
                chars[0].is_ascii_digit() && chars[1].is_ascii_digit() && chars[2] == 'w'
            });

        if is_snapshot {
            // 快照版本：25w 及以后用 Java 25，21w-24w 用 Java 21
            let year = if lower.len() >= 2 {
                lower.chars().take(2).collect::<String>().parse::<u32>().unwrap_or(0)
            } else {
                0
            };
            if year >= 25 {
                return 25;
            }
            return 21;
        }

        let parts: Vec<&str> = display_id.split('.').collect();
        if parts.is_empty() {
            return 17;
        }

        let first_num = Self::extract_u32(parts[0]);

        // 单数字版本号：如 "8", "9", "17" 等，当作 1.x 处理
        if parts.len() == 1 {
            if first_num == 0 {
                return 17;
            }
            // 当作 1.{first_num} 处理
            let major = first_num;
            return Self::java_for_mc_major(major);
        }

        // 新版本格式：25.x, 26.x, 27.x 等（不以 1. 开头且 >= 25）
        if first_num >= 25 {
            return 25;
        }

        // 新版本格式：21.x, 22.x, 23.x, 24.x
        if first_num >= 21 {
            return 21;
        }

        // 经典 1.x 格式：1.16.5, 1.20.4, 1.21-fabric 等
        if first_num == 1 && parts.len() >= 2 {
            let major = Self::extract_u32(parts[1]);
            // 1.20.x 特殊处理：1.20.5 及以上用 Java 21
            if major == 20 && parts.len() >= 3 {
                let minor = Self::extract_u32(parts[2]);
                if minor >= 5 {
                    return 21;
                }
            }
            return Self::java_for_mc_major(major);
        }

        // 其他情况默认 Java 17（保守选择）
        17
    }

    /// 根据 Minecraft 主版本号（1.x 中的 x）推荐 Java 版本
    fn java_for_mc_major(mc_major: u32) -> u32 {
        // 1.16.5 及以下 → Java 8
        if mc_major < 17 {
            return 8;
        }
        // 1.17 - 1.19 → Java 17
        if mc_major >= 17 && mc_major <= 19 {
            return 17;
        }
        // 1.20 → 需要看小版本
        if mc_major == 20 {
            // 1.20.5 及以上 → Java 21
            // 这里默认返回 17，由上层判断小版本
            return 17;
        }
        // 1.21 - 1.24 → Java 21
        if mc_major >= 21 && mc_major < 25 {
            return 21;
        }
        // 1.25+ → Java 25
        if mc_major >= 25 {
            return 25;
        }
        17
    }

    /// 获取指定 Minecraft + 加载器版本支持的最大 Java 版本
    /// 返回 None 表示无上限 (原版 / Fabric / Quilt 跟随原版要求)
    /// 返回 Some(max) 表示该版本不兼容高于 max 的 Java (如 Forge 1.20.1 严格只支持 Java 17)
    /// Bug 修复: Java 25 的模块系统严格检查导致 Forge 1.20.1 崩溃
    /// (ResolutionException: Module minecraft contains package com.mojang.blaze3d.systems)
    pub fn get_max_java_version(version_id: &str) -> Option<u32> {
        // 仅对模组加载器版本限制 Java 上限 (version_id 形如 "1.20.1-forge")
        let display_id = crate::utils::version_display_id(version_id);
        let lower = display_id.to_lowercase();

        // 提取加载器类型
        let loader = if lower.ends_with("-forge") {
            "forge"
        } else if lower.ends_with("-neoforge") {
            "neoforge"
        } else {
            // 原版 / Fabric / Quilt: 无 Java 上限
            return None;
        };

        // 提取 MC 版本号 (去掉 -forge/-neoforge 后缀)
        let mc_version = lower
            .strip_suffix(&format!("-{}", loader))
            .unwrap_or(&lower);

        // 解析 MC 主次版本号
        let parts: Vec<&str> = mc_version.split('.').collect();
        if parts.len() < 2 {
            return None;
        }
        let major = parts[0].parse::<u32>().ok().unwrap_or(1);
        let minor = parts.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        let patch = parts.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);

        if loader == "forge" {
            // Forge 各版本支持的 Java 上限:
            // 1.20.1 及以下 → Java 17 (严格, 不支持 Java 21+)
            // 1.20.2-1.20.4 → Java 17
            // 1.20.5-1.20.6 → Java 21
            // 1.21+        → Java 21
            if major == 1 && minor <= 20 {
                if minor < 20 || (minor == 20 && patch <= 4) {
                    return Some(17);
                }
                // 1.20.5/1.20.6
                return Some(21);
            }
            if major == 1 && minor >= 21 && minor < 25 {
                return Some(21);
            }
            return None;
        }

        if loader == "neoforge" {
            // NeoForge 从 1.20.2 开始
            // 1.20.2-1.20.4 → Java 17
            // 1.20.5+      → Java 21
            if major == 1 && minor == 20 {
                if patch <= 4 {
                    return Some(17);
                }
                return Some(21);
            }
            if major == 1 && minor >= 21 && minor < 25 {
                return Some(21);
            }
            return None;
        }

        None
    }

    /// 仅检查 ZTY 目录中的 Java（不检查系统）
    /// Bug L-12 修复: 支持向下兼容，使用 >= 比较而非精确匹配
    /// Bug 修复: 新增 max_version 参数, 过滤掉过高的 Java (如 Forge 1.20.1 不兼容 Java 25)
    pub fn check_zty_java(&self, required_version: u32, max_version: Option<u32>) -> Option<PathBuf> {
        info!(
            "仅检查 ZTY 目录中的 Java >= {} (上限: {:?})...",
            required_version, max_version
        );

        fn pick_java_exe(java_home: &std::path::Path) -> Option<std::path::PathBuf> {
            #[cfg(windows)]
            {
                let javaw = java_home.join("bin").join("javaw.exe");
                if javaw.exists() { return Some(javaw); }
                let java = java_home.join("bin").join("java.exe");
                if java.exists() { return Some(java); }
            }
            #[cfg(not(windows))]
            {
                let java = java_home.join("bin").join("java");
                if java.exists() { return Some(java); }
            }
            None
        }

        // 检查版本是否在 [required_version, max_version] 区间内
        // max_version = None 表示无上限
        let is_in_range = |ver: u32| -> bool {
            if ver < required_version {
                return false;
            }
            match max_version {
                Some(max) => ver <= max,
                None => true,
            }
        };

        let mut best_match: Option<(u32, PathBuf)> = None;

        if let Ok(entries) = std::fs::read_dir(&self.java_dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let java_path = entry.path();
                if let Some(version) = self.get_java_version_from_path(&java_path) {
                    if is_in_range(version) {
                        if let Some(candidate) = pick_java_exe(&java_path) {
                            let is_better = match best_match {
                                None => true,
                                Some((best_ver, _)) => {
                                    if version == required_version {
                                        best_ver != required_version
                                    } else if best_ver == required_version {
                                        false
                                    } else {
                                        version < best_ver
                                    }
                                }
                            };
                            if is_better {
                                best_match = Some((version, candidate));
                            }
                        }
                    } else if version > required_version {
                        // 版本过高, 跳过并记录
                        if let Some(max) = max_version {
                            if version > max {
                                info!(
                                    "⚠ 跳过 ZTY 目录中的 Java {} (高于上限 {})",
                                    version, max
                                );
                            }
                        }
                    }
                }
            }
        }

        if let Some((version, path)) = best_match {
            if version == required_version {
                info!("✓ ZTY 目录中找到 Java {}: {:?}", version, path);
            } else {
                info!("✓ ZTY 目录中找到 Java {} (>= 要求 {}): {:?}", version, required_version, path);
            }
            Some(path)
        } else {
            None
        }
    }

    /// 检查系统中的 Java（扫描系统路径，不查找 ZTY）
    /// Bug 修复: 新增 max_version 参数, 过滤掉过高的 Java (如 Forge 1.20.1 不兼容 Java 25)
    pub fn check_system_java(&self, required_version: u32, max_version: Option<u32>) -> Option<PathBuf> {
        info!(
            "检查系统中的 Java {} (上限: {:?})...",
            required_version, max_version
        );

        fn resolve_scanned_java(scanned_path: &std::path::Path) -> std::path::PathBuf {
            let p = scanned_path.to_path_buf();
            #[cfg(windows)]
            {
                let javaw = p.parent().map(|d| d.join("javaw.exe")).unwrap_or_else(|| p.clone());
                if javaw.exists() { return javaw; }
                let java = p.parent().map(|d| d.join("java.exe")).unwrap_or_else(|| p.clone());
                if java.exists() { return java; }
            }
            #[cfg(not(windows))]
            {
                let java = p.parent().map(|d| d.join("java")).unwrap_or_else(|| p.clone());
                if java.exists() { return java; }
            }
            p
        }

        // 检查版本是否在 [required_version, max_version] 区间内
        let is_in_range = |ver: u32| -> bool {
            if ver < required_version {
                return false;
            }
            match max_version {
                Some(max) => ver <= max,
                None => true,
            }
        };

        let mut scanner = JavaScanner::new();
        let scan_result = scanner.scan_system_java();

        // 找第一个版本精确匹配的
        for java in &scan_result.found_javas {
            if let Ok(ver) = java.version.parse::<u32>() {
                if ver == required_version {
                    let p = resolve_scanned_java(&PathBuf::from(&java.path));
                    if p.exists() {
                        info!("✓ 系统 Java {} 精确匹配: {:?}", ver, p);
                        return Some(p);
                    }
                }
            }
        }

        // 找任何在 [required, max] 区间内的 Java (优先最小符合版本)
        let mut fallback: Option<(u32, PathBuf)> = None;
        for java in &scan_result.found_javas {
            if let Ok(ver) = java.version.parse::<u32>() {
                if is_in_range(ver) && ver > required_version {
                    let p = resolve_scanned_java(&PathBuf::from(&java.path));
                    if p.exists() {
                        // 选择最小的符合版本 (避免选过高的 Java)
                        let is_better = match &fallback {
                            None => true,
                            Some((best_ver, _)) => ver < *best_ver,
                        };
                        if is_better {
                            fallback = Some((ver, p));
                        }
                    }
                } else if ver > required_version && max_version.is_some() && ver > max_version.unwrap() {
                    info!(
                        "⚠ 跳过系统 Java {} (高于上限 {})",
                        ver, max_version.unwrap()
                    );
                }
            }
        }
        if let Some((ver, p)) = fallback {
            info!("⚠ 系统 Java {} (>= 所需 {}, <= 上限 {:?}), 使用: {:?}", ver, required_version, max_version, p);
            return Some(p);
        }

        // 尝试 PATH 中的 java/javaw
        #[cfg(windows)]
        let path_java = "javaw";
        #[cfg(not(windows))]
        let path_java = "java";

        if let Ok(output) = Command::new(path_java).arg("-version").output() {
            if output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                for line in stderr.lines() {
                    if line.contains("version") {
                        if let Some(start) = line.find('"') {
                            if let Some(end) = line[start+1..].find('"') {
                                let ver_str = &line[start+1..start+1+end];
                                let ver = if ver_str.starts_with("1.") {
                                    ver_str.split('.').nth(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0)
                                } else {
                                    ver_str.split('.').next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0)
                                };
                                if is_in_range(ver) {
                                    #[cfg(windows)]
                                    let which_cmd = "where";
                                    #[cfg(not(windows))]
                                    let which_cmd = "which";
                                    if let Ok(which_out) = Command::new(which_cmd).arg(path_java).output() {
                                        let path_str = String::from_utf8_lossy(&which_out.stdout);
                                        if let Some(first_line) = path_str.lines().next() {
                                            let java_path = PathBuf::from(first_line.trim());
                                            if java_path.exists() {
                                                info!("⚠ PATH 中的 Java {} (>= 所需 {}, <= 上限 {:?}), 使用: {:?}", ver, required_version, max_version, java_path);
                                                return Some(java_path);
                                            }
                                        }
                                    }
                                } else if max_version.is_some() && ver > max_version.unwrap() {
                                    info!("⚠ 跳过 PATH 中的 Java {} (高于上限 {})", ver, max_version.unwrap());
                                }
                            }
                        }
                    }
                }
            }
        }

        None
    }

    /// 查找指定版本的 Java 可执行文件路径（javaw.exe / java）
    /// 优先级：ZTY 管理的 Java > 系统 Java > PATH 中的 Java
    /// Bug 修复: 新增 max_version 参数, 过滤掉过高的 Java (如 Forge 1.20.1 不兼容 Java 25)
    pub fn check_existing_java(&self, required_version: u32, max_version: Option<u32>) -> Option<PathBuf> {
        info!(
            "查找 Java {} (上限: {:?}), 优先检查 ZTY 目录...",
            required_version, max_version
        );

        fn pick_java_exe(java_home: &std::path::Path) -> Option<std::path::PathBuf> {
            #[cfg(windows)]
            {
                let javaw = java_home.join("bin").join("javaw.exe");
                if javaw.exists() { return Some(javaw); }
                let java = java_home.join("bin").join("java.exe");
                if java.exists() { return Some(java); }
            }
            #[cfg(not(windows))]
            {
                let java = java_home.join("bin").join("java");
                if java.exists() { return Some(java); }
            }
            None
        }

        // 检查版本是否在 [required_version, max_version] 区间内
        let is_in_range = |ver: u32| -> bool {
            if ver < required_version {
                return false;
            }
            match max_version {
                Some(max) => ver <= max,
                None => true,
            }
        };

        // 1. 检查 ZTY 管理的 Java
        if let Ok(entries) = std::fs::read_dir(&self.java_dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let java_path = entry.path();
                if let Some(version) = self.get_java_version_from_path(&java_path) {
                    if version == required_version {
                        if let Some(candidate) = pick_java_exe(&java_path) {
                            info!("✓ 找到 ZTY 管理的 Java {}: {:?}", version, candidate);
                            return Some(candidate);
                        }
                    }
                }
            }
        }

        fn resolve_scanned_java(scanned_path: &std::path::Path) -> std::path::PathBuf {
            let p = scanned_path.to_path_buf();
            #[cfg(windows)]
            {
                let javaw = p.parent().map(|d| d.join("javaw.exe")).unwrap_or_else(|| p.clone());
                if javaw.exists() { return javaw; }
                let java = p.parent().map(|d| d.join("java.exe")).unwrap_or_else(|| p.clone());
                if java.exists() { return java; }
            }
            #[cfg(not(windows))]
            {
                let java = p.parent().map(|d| d.join("java")).unwrap_or_else(|| p.clone());
                if java.exists() { return java; }
            }
            p
        }

        // 2. 扫描系统 Java（JavaScanner 会查找所有常见路径）
        info!("ZTY 目录未找到，开始扫描系统 Java...");
        let mut scanner = JavaScanner::new();
        let scan_result = scanner.scan_system_java();

        // 找第一个版本匹配的
        for java in &scan_result.found_javas {
            if let Ok(ver) = java.version.parse::<u32>() {
                if ver == required_version {
                    let p = resolve_scanned_java(&PathBuf::from(&java.path));
                    if p.exists() {
                        info!("✓ 找到系统 Java {}: {:?}", ver, p);
                        return Some(p);
                    }
                }
            }
        }

        // 3. 找任何在 [required, max] 区间内的 Java (优先最小符合版本)
        let mut fallback: Option<(u32, PathBuf)> = None;
        for java in &scan_result.found_javas {
            if let Ok(ver) = java.version.parse::<u32>() {
                if is_in_range(ver) && ver > required_version {
                    let p = resolve_scanned_java(&PathBuf::from(&java.path));
                    if p.exists() {
                        let is_better = match &fallback {
                            None => true,
                            Some((best_ver, _)) => ver < *best_ver,
                        };
                        if is_better {
                            fallback = Some((ver, p));
                        }
                    }
                } else if ver > required_version && max_version.is_some() && ver > max_version.unwrap() {
                    info!("⚠ 跳过系统 Java {} (高于上限 {})", ver, max_version.unwrap());
                }
            }
        }
        if let Some((ver, p)) = fallback {
            info!("⚠ 系统 Java {} (>= 所需 {}, <= 上限 {:?}), 使用: {:?}", ver, required_version, max_version, p);
            return Some(p);
        }

        // 4. 尝试 PATH 中的 java/javaw
        #[cfg(windows)]
        let path_java = "javaw";
        #[cfg(not(windows))]
        let path_java = "java";

        if let Ok(output) = Command::new(path_java).arg("-version").output() {
            if output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                for line in stderr.lines() {
                    if line.contains("version") {
                        if let Some(start) = line.find('"') {
                            if let Some(end) = line[start+1..].find('"') {
                                let ver_str = &line[start+1..start+1+end];
                                let ver = if ver_str.starts_with("1.") {
                                    ver_str.split('.').nth(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0)
                                } else {
                                    ver_str.split('.').next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0)
                                };
                                if is_in_range(ver) {
                                    #[cfg(windows)]
                                    let which_cmd = "where";
                                    #[cfg(not(windows))]
                                    let which_cmd = "which";
                                    if let Ok(which_out) = Command::new(which_cmd).arg(path_java).output() {
                                        let path_str = String::from_utf8_lossy(&which_out.stdout);
                                        if let Some(first_line) = path_str.lines().next() {
                                            let p = PathBuf::from(first_line.trim());
                                            info!("⚠ PATH 中的 Java {} (<= 上限 {:?}): {:?}", ver, max_version, p);
                                            return Some(p);
                                        }
                                    }
                                } else if max_version.is_some() && ver > max_version.unwrap() {
                                    info!("⚠ 跳过 PATH 中的 Java {} (高于上限 {})", ver, max_version.unwrap());
                                }
                            }
                        }
                    }
                }
            }
        }

        // 5. 最后回退：尝试 PATH 中的 java（非 javaw）
        #[cfg(windows)]
        {
            let mut java_cmd = Command::new("java");
            java_cmd.arg("-version");
            crate::utils::hide_console_window(&mut java_cmd);
            if let Ok(output2) = java_cmd.output() {
                if output2.status.success() {
                    let stderr = String::from_utf8_lossy(&output2.stderr);
                    for line in stderr.lines() {
                        if line.contains("version") {
                            if let Some(start) = line.find('"') {
                                if let Some(end) = line[start+1..].find('"') {
                                    let ver_str = &line[start+1..start+1+end];
                                    let ver = if ver_str.starts_with("1.") {
                                        ver_str.split('.').nth(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0)
                                    } else {
                                        ver_str.split('.').next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0)
                                    };
                                    if is_in_range(ver) {
                                        let mut where_cmd = Command::new("where");
                                        where_cmd.arg("java");
                                        crate::utils::hide_console_window(&mut where_cmd);
                                        if let Ok(which_out) = where_cmd.output() {
                                            let path_str = String::from_utf8_lossy(&which_out.stdout);
                                            if let Some(first_line) = path_str.lines().next() {
                                                let p = PathBuf::from(first_line.trim());
                                                info!("⚠ PATH 中的 Java.exe ({} <= 上限 {:?}): {:?}", ver, max_version, p);
                                                return Some(p);
                                            }
                                        }
                                    } else if max_version.is_some() && ver > max_version.unwrap() {
                                        info!("⚠ 跳过 PATH 中的 java.exe {} (高于上限 {})", ver, max_version.unwrap());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        warn!("未找到 Java {} (上限: {:?})", required_version, max_version);
        None
    }

    fn get_java_version_from_path(&self, path: &Path) -> Option<u32> {
        let dir_name = path.file_name().and_then(|n| n.to_str())?;
        let parts: Vec<&str> = dir_name.split('-').collect();
        for part in parts {
            if let Ok(version) = part.parse::<u32>() {
                return Some(version);
            }
            let stripped: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !stripped.is_empty() {
                if let Ok(version) = stripped.parse::<u32>() {
                    if version >= 8 && version <= 100 {
                        return Some(version);
                    }
                }
            }
        }

        #[cfg(windows)]
        let java_exe = path.join("bin").join("java.exe");
        #[cfg(not(windows))]
        let java_exe = path.join("bin").join("java");

        if java_exe.exists() {
            // java.exe 为控制台版, 需隐藏控制台窗口避免闪出黑色窗口
            let mut version_cmd = std::process::Command::new(&java_exe);
            version_cmd.arg("-version");
            crate::utils::hide_console_window(&mut version_cmd);
            if let Ok(output) = version_cmd.output() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                for line in stderr.lines() {
                    if let Some(idx) = line.find('"') {
                        if let Some(end) = line[idx + 1..].find('"') {
                            let ver = &line[idx + 1..idx + 1 + end];
                            if ver.starts_with("1.") {
                                let p: Vec<&str> = ver.split('.').collect();
                                if p.len() >= 2 {
                                    return p[1].parse().ok();
                                }
                            }
                            let p: Vec<&str> = ver.split('.').collect();
                            if let Ok(v) = p[0].parse::<u32>() {
                                return Some(v);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    pub fn get_java_directory(&self) -> PathBuf {
        self.java_dir.clone()
    }

    pub fn get_installed_javas(&self) -> Vec<(u32, PathBuf)> {
        let mut javas = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&self.java_dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let path = entry.path();
                if let Some(version) = self.get_java_version_from_path(&path) {
                    javas.push((version, path));
                }
            }
        }
        javas.sort_by(|a, b| b.0.cmp(&a.0));
        javas
    }

    fn should_include_library(lib: &Library) -> bool {
        let rules = match &lib.rules {
            Some(r) => r,
            None => return true,
        };

        let os_name = std::env::consts::OS;
        let normalized_os = match os_name {
            "windows" => "windows",
            "macos" => "osx",
            "linux" => "linux",
            _ => os_name,
        };

        let cur_arch: &str = if cfg!(target_arch = "x86_64") {
            "x86_64"
        } else if cfg!(target_arch = "x86") {
            "x86"
        } else if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else if cfg!(target_arch = "arm") {
            "arm"
        } else {
            "x86_64"
        };

        let mut allow = false;
        for rule in rules {
            let mut matches_rule = true;
            if let Some(os_rule) = &rule.os {
                let name_match = os_rule.name.as_ref().map(|name| name == normalized_os).unwrap_or(true);
                let arch_match = os_rule.arch.as_ref().map(|arch| {
                    if arch == "x86" { cur_arch == "x86" } else { cur_arch == arch.as_str() }
                }).unwrap_or(true);
                matches_rule = name_match && arch_match;
            }
            // Bug L-06 修复: 完整处理 features 规则，支持所有标准的 Minecraft 库规则特性
            // 包括: is_demo_user, has_custom_resolution, has_quick_plays_support,
            // is_quick_play_singleplayer, is_quick_play_multiplayer, is_quick_play_realms
            if let Some(features) = &rule.features {
                // 当前启动器的 feature 状态：
                // - is_demo_user: false（非演示用户）
                // - has_custom_resolution: true（支持自定义分辨率）
                // - has_quick_plays_support: true（支持快速游玩，但启动时不选择具体模式）
                // - is_quick_play_singleplayer/multiplayer/realms: false（快速游玩模式由游戏内选择）
                if let Some(demo_flag) = features.is_demo_user {
                    let is_current_user_demo = false;
                    if demo_flag != is_current_user_demo {
                        matches_rule = false;
                    }
                }
                if matches_rule {
                    if let Some(custom_res_flag) = features.has_custom_resolution {
                        let has_custom_res = true;
                        if custom_res_flag != has_custom_res {
                            matches_rule = false;
                        }
                    }
                }
                if matches_rule {
                    if let Some(quick_plays_support) = features.has_quick_plays_support {
                        // 启动器支持快速游玩功能
                        let supports_quick_plays = true;
                        if quick_plays_support != supports_quick_plays {
                            matches_rule = false;
                        }
                    }
                }
                // quick play 模式选项是互斥的，启动时不指定具体模式
                // 这些 feature-gated 的库/参数默认排除，由游戏主菜单处理模式选择
                if matches_rule {
                    let has_quick_play_mode = features.is_quick_play_singleplayer.is_some()
                        || features.is_quick_play_multiplayer.is_some()
                        || features.is_quick_play_realms.is_some();
                    if has_quick_play_mode {
                        matches_rule = false;
                    }
                }
            }
            match rule.action.as_str() {
                "allow" => {
                    if matches_rule {
                        allow = true;
                    }
                }
                "disallow" => {
                    if matches_rule {
                        allow = false;
                    }
                }
                _ => {}
            }
        }
        allow
    }

    fn get_current_os_name() -> &'static str {
        match std::env::consts::OS {
            "windows" => "windows",
            "macos" => "osx",
            _ => "linux",
        }
    }

    /// Bug L-01 修复: 确保正版账号使用其原始 UUID，不做离线 UUID 转换
    /// - 如果有 uuid 且非空，直接使用（无论是正版还是离线）
    /// - 如果有 access_token（正版账号）但 uuid 为空，记录警告但不生成离线 UUID
    /// - 只有在确认为离线模式（无 access_token）时才生成离线 UUID
    fn resolve_uuid(uuid: &Option<String>, username: &str, access_token: &Option<String>, user_type: &Option<String>) -> String {
        if let Some(u) = uuid {
            if !u.is_empty() {
                return u.clone();
            }
        }

        // Bug L-01: 正版账号（有 access_token 或 user_type 为 msa/mojang）不应生成离线 UUID
        let is_online_account = access_token.as_ref().map_or(false, |t| !t.is_empty() && t != "null")
            || user_type.as_ref().map_or(false, |t| t == "msa" || t == "mojang" || t == "microsoft");

        if is_online_account {
            warn!("正版账号缺少 UUID，但不会生成离线 UUID。username={}", username);
            return String::new();
        }

        // 离线模式: 使用确定性 UUID v3 (基于玩家名)
        // Minecraft 官方离线模式算法: UUID = v3(MD5("OfflinePlayer:" + name))
        let input = format!("OfflinePlayer:{}", username);
        let mut hasher = <md5::Md5 as md5::Digest>::new();
        md5::Digest::update(&mut hasher, input.as_bytes());
        let hash = md5::Digest::finalize(hasher);
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&hash);
        bytes[6] = (bytes[6] & 0x0F) | 0x30;
        bytes[8] = (bytes[8] & 0x3F) | 0x80;
        format!(
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            bytes[0], bytes[1], bytes[2], bytes[3],
            bytes[4], bytes[5],
            bytes[6], bytes[7],
            bytes[8], bytes[9],
            bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
        )
    }

    /// 为当前 OS 生成本地库的候选 classifier 名（按优先级排序）
    fn os_classifiers(os: &str) -> Vec<String> {
        let base = format!("natives-{}", os);
        match os {
            "windows" => vec![
                format!("{}-x86_64", base),
                base.clone(),
                format!("{}-arm64", base),
                "windows".to_string(),
            ],
            "osx" | "macos" => vec![
                format!("{}-arm64", "natives-osx"),
                "natives-osx".to_string(),
                format!("{}-x86_64", "natives-osx"),
                "osx".to_string(),
            ],
            "linux" => vec![
                base.clone(),
                format!("{}-x86_64", base),
                "linux".to_string(),
            ],
            _ => vec![base],
        }
    }

    /// 从原生库 JAR 中解压动态链接库（.dll / .so / .dylib）
    /// 到 natives 目录，供 Minecraft 的 LWJGL 运行时加载
    fn extract_natives(
        libraries: &[Library],
        libraries_dir: &Path,
        natives_dir: &PathBuf,
    ) -> Result<usize, String> {
        use std::io::{BufReader, Read, Write};
        use zip::ZipArchive;

        std::fs::create_dir_all(natives_dir)
            .map_err(|e| format!("创建 natives 目录失败: {}", e))?;

        // Bug L-04 修复(方案B): 解压前清理旧版本 natives, 防止旧 .dll/.so 文件残留
        // 导致版本冲突. 使用版本特定的子目录隔离不同版本的 natives.
        // 此处清理 natives_dir 下的所有文件 (非递归), 确保每次启动都是干净的 natives 环境.
        if let Ok(entries) = std::fs::read_dir(natives_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let _ = std::fs::remove_file(&path);
                } else if path.is_dir() {
                    let _ = std::fs::remove_dir_all(&path);
                }
            }
        }

        let os = Self::get_current_os_name();
        #[cfg(windows)]
        const NATIVE_EXT: &str = ".dll";
        #[cfg(target_os = "macos")]
        const NATIVE_EXT: &str = ".dylib";
        #[cfg(all(not(windows), not(target_os = "macos")))]
        const NATIVE_EXT: &str = ".so";

        let candidate_classifiers = Self::os_classifiers(os);
        let mut jar_paths: Vec<PathBuf> = Vec::new();

        for lib in libraries {
            if !Self::should_include_library(lib) {
                continue;
            }

            // 1) 优先：JSON 中声明的 classifier -> downloads.classifiers
            let declared = lib.natives.as_ref().and_then(|n| n.get(os).cloned());
            let mut found_path: Option<PathBuf> = None;

            if let Some(ref cls) = &lib.downloads {
                if let Some(ref map) = cls.classifiers {
                    // 1a) 使用 natives 中声明的 classifier 名
                    if let Some(ref declared_cls) = declared {
                        if let Some(artifact) = map.get(declared_cls) {
                            found_path = Some(libraries_dir.join(&artifact.path));
                        }
                    }
                    // 1b) 尝试所有候选 classifier（处理 arch 变体）
                    if found_path.is_none() {
                        for c in &candidate_classifiers {
                            if let Some(artifact) = map.get(c) {
                                found_path = Some(libraries_dir.join(&artifact.path));
                                break;
                            }
                        }
                    }
                }
            }

            // 2) 回退：从 Maven name 推导 native JAR 路径
            if found_path.is_none() {
                for c in &candidate_classifiers {
                    let p = Self::maven_name_to_path(&lib.name, libraries_dir, Some(c));
                    if p.exists() {
                        found_path = Some(p);
                        break;
                    }
                }
            }

            if let Some(p) = found_path {
                if p.exists() {
                    jar_paths.push(p);
                }
            }
        }

        let mut extracted = 0usize;
        let mut processed = 0usize;

        for jar_path in jar_paths {
            processed += 1;
            let file = match std::fs::File::open(&jar_path) {
                Ok(f) => f,
                Err(e) => {
                    warn!("打开原生 JAR 失败 {:?}: {}", jar_path, e);
                    continue;
                }
            };
            let reader = BufReader::new(file);
            let mut archive = match ZipArchive::new(reader) {
                Ok(a) => a,
                Err(e) => {
                    warn!("解析原生 JAR 失败 {:?}: {}", jar_path, e);
                    continue;
                }
            };

            for i in 0..archive.len() {
                let mut file_in_zip = match archive.by_index(i) {
                    Ok(f) => f,
                    Err(e) => {
                        warn!("读取 zip 项失败 ({}): {}", i, e);
                        continue;
                    }
                };
                let Some(name) = file_in_zip.enclosed_name().map(|p| p.to_path_buf()) else {
                    continue;
                };
                let fname = name.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let is_native = fname.ends_with(NATIVE_EXT);
                if !is_native {
                    continue;
                }
                if name.to_string_lossy().contains("META-INF") {
                    continue;
                }

                // Bug L-13 修复: 解压原生库时保留相对目录结构，而不是只取文件名
                // 第三方 loader 可能依赖 jar 内的目录结构来查找 native 库
                let out_path = natives_dir.join(&name);
                if let Some(parent) = out_path.parent() {
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        warn!("创建 natives 子目录失败 {:?}: {}", parent, e);
                        continue;
                    }
                }
                let mut buffer = Vec::new();
                if file_in_zip.read_to_end(&mut buffer).is_err() {
                    continue;
                }

                if let Ok(mut out_file) = std::fs::File::create(&out_path) {
                    if out_file.write_all(&buffer).is_ok() {
                        extracted += 1;
                    }
                }
            }
        }

        info!("处理了 {} 个 native JAR，解压出 {} 个 DLL/SO 到 {:?}", processed, extracted, natives_dir);
        Ok(extracted)
    }

    fn parse_version_json(&self, json_path: &Path) -> Result<(String, String, Vec<Library>, Option<Arguments>, Option<String>, Option<String>, Option<u32>), String> {
        let content = std::fs::read_to_string(json_path)
            .map_err(|e| format!("读取 version.json 失败: {}", e))?;

        let parsed: VersionJsonRoot = serde_json::from_str(&content)
            .map_err(|e| format!("解析 version.json 失败: {}", e))?;

        // Bug L-05 修复(方案B): 支持 inheritsFrom 版本继承.
        // 当版本 JSON 包含 inheritsFrom 字段时, 加载父版本 JSON 并合并字段.
        // 子版本字段优先于父版本, libraries 则合并两者 (子版本在前).
        let parsed = if let Some(ref parent_id) = parsed.inheritsFrom {
            // 父版本 JSON 路径: <versions_dir>/<parent_id>/<parent_id>.json
            let parent_json_path = json_path
                .parent() // 当前版本目录
                .and_then(|vdir| vdir.parent()) // versions 目录
                .map(|versions_dir| versions_dir.join(parent_id).join(format!("{}.json", parent_id)))
                .unwrap_or_else(|| {
                    // 兜底: 尝试在当前目录的同级目录中查找
                    json_path.with_file_name(format!("{}.json", parent_id))
                });

            if parent_json_path.exists() {
                info!("[L-05] 版本继承: 加载父版本 {}", parent_id);
                let parent_content = match std::fs::read_to_string(&parent_json_path) {
                    Ok(c) => c,
                    Err(e) => {
                        warn!("[L-05] 读取父版本 JSON 失败: {}, 使用子版本字段", e);
                        return Self::finalize_parsed_version(parsed);
                    }
                };
                let parent_parsed: VersionJsonRoot = match serde_json::from_str(&parent_content) {
                    Ok(p) => p,
                    Err(e) => {
                        warn!("[L-05] 解析父版本 JSON 失败: {}, 使用子版本字段", e);
                        return Self::finalize_parsed_version(parsed);
                    }
                };

                // 合并: libraries 合并 (父版本 + 子版本)
                let mut merged_libraries = parent_parsed.libraries.clone();
                merged_libraries.extend(parsed.libraries.clone());

                // 合并 arguments: 父版本参数在前, 子版本参数在后 (子版本追加).
                // 关键: Forge/NeoForge 的 version.json 只提供 FML 专属参数
                // (如 --fml.neoForgeVersion / -p 模块路径), 原版启动参数
                // (--username / --gameDir / --assetsDir / --accessToken 等)
                // 必须从父版本继承. 此处若直接取子版本, 游戏会因为缺少必需参数而立即退出.
                let merged_arguments = Self::merge_arguments(
                    parent_parsed.arguments,
                    parsed.arguments,
                );

                VersionJsonRoot {
                    mainClass: parsed.mainClass.or(parent_parsed.mainClass),
                    assetIndex: parsed.assetIndex.or(parent_parsed.assetIndex),
                    assets: parsed.assets.or(parent_parsed.assets),
                    type_: parsed.type_.or(parent_parsed.type_),
                    libraries: merged_libraries,
                    arguments: merged_arguments,
                    minecraftArguments: parsed.minecraftArguments.or(parent_parsed.minecraftArguments),
                    javaVersion: parsed.javaVersion.or(parent_parsed.javaVersion),
                    id: parsed.id,
                    inheritsFrom: None, // 已处理, 不再继承
                }
            } else {
                warn!("[L-05] 父版本 JSON 不存在: {:?}, 仅使用子版本字段", parent_json_path);
                parsed
            }
        } else {
            parsed
        };

        Self::finalize_parsed_version(parsed)
    }

    /// 合并父版本与子版本的 arguments (父版本在前, 子版本追加).
    /// 用于 inheritsFrom 版本 (如 Forge/NeoForge), 保证原版参数与加载器参数都在.
    fn merge_arguments(
        parent: Option<Arguments>,
        child: Option<Arguments>,
    ) -> Option<Arguments> {
        match (parent, child) {
            (Some(parent), Some(child)) => Some(Arguments {
                jvm: Self::merge_argument_lists(parent.jvm, child.jvm),
                game: Self::merge_argument_lists(parent.game, child.game),
            }),
            (Some(parent), None) => Some(parent),
            (None, child) => child,
        }
    }

    /// 父版本参数在前, 子版本参数追加在后
    fn merge_argument_lists(
        parent: Option<Vec<ArgumentValue>>,
        child: Option<Vec<ArgumentValue>>,
    ) -> Option<Vec<ArgumentValue>> {
        match (parent, child) {
            (Some(mut parent), Some(child)) => {
                parent.extend(child);
                Some(parent)
            }
            (Some(parent), None) => Some(parent),
            (None, child) => child,
        }
    }

    /// 将解析后的 VersionJsonRoot 提取为最终需要的字段元组
    fn finalize_parsed_version(parsed: VersionJsonRoot) -> Result<(String, String, Vec<Library>, Option<Arguments>, Option<String>, Option<String>, Option<u32>), String> {
        let main_class = parsed.mainClass.unwrap_or_else(|| {
            warn!("version.json 未提供 mainClass, 使用默认值");
            "net.minecraft.client.main.Main".to_string()
        });

        let asset_index = parsed.assetIndex
            .map(|a| a.id)
            .or_else(|| parsed.assets.clone())
            .unwrap_or_else(|| "1".to_string());

        let version_type = parsed.type_;
        let java_version_req = parsed.javaVersion.as_ref().and_then(|j| j.majorVersion);

        Ok((main_class, asset_index, parsed.libraries, parsed.arguments, parsed.minecraftArguments, version_type, java_version_req))
    }

    fn filter_libraries_for_current_os(&self, libraries: &[Library]) -> Vec<Library> {
        libraries
            .iter()
            .filter(|lib| Self::should_include_library(lib))
            .cloned()
            .collect()
    }

    fn build_classpath_from_libraries(
        &self,
        libraries: &[Library],
        libraries_dir: &Path,
        client_jar: Option<&Path>,
    ) -> Result<(String, Vec<String>), String> {
        let mut paths: Vec<String> = Vec::new();
        let mut missing_libs: Vec<String> = Vec::new();
        // 去重: 父版本与加载器版本合并后, 同一个 jar 可能以不同坐标名
        // (如 "org.slf4j:slf4j-api:2.0.9" 与 "...@jar") 重复出现两次.
        // BootstrapLauncher 的 UnionFileSystem 遇到重复 classpath 条目会抛
        // Collectors.duplicateKeyException 直接崩溃, 因此必须按实际文件路径去重.
        let mut seen_paths: std::collections::HashSet<String> = std::collections::HashSet::new();

        let os = Self::get_current_os_name();

        for lib in libraries {
            // Bug 修复: 正确处理 native 库 (如 lwjgl-platform, jinput-platform)。
            //
            // 原实现只检查 `downloads.artifact.path`, 对 native 库回退到
            // `maven_name_to_path(classifier=None)`, 推导出不带 classifier 的路径
            // (如 `lwjgl-platform-2.9.0.jar`), 但实际文件下载到了
            // `downloads.classifiers["natives-windows"].path`
            // (如 `lwjgl-platform-2.9.0-natives-windows.jar`), 导致误报缺失。
            //
            // native 库 (有 `natives` 字段且当前 OS 有对应 classifier) 不应加入
            // classpath, 它们由 `extract_natives` 解压到 natives 目录。所以:
            // - 如果 `downloads.artifact` 存在, 正常加入 classpath (普通库或
            //   既有 artifact 又有 native 版本的库)
            // - 如果 `downloads.artifact` 不存在但 `natives` 指向当前 OS 的
            //   classifier, 说明这是纯 native 库, 跳过 (不算缺失)
            // - 否则才回退到 Maven name 推导

            // 1) 优先: downloads.artifact.path (现代格式, 普通库)
            let lib_path = if let Some(downloads) = &lib.downloads {
                if let Some(artifact) = &downloads.artifact {
                    Some(libraries_dir.join(&artifact.path))
                } else {
                    None
                }
            } else {
                None
            };

            if let Some(path) = lib_path {
                // downloads.artifact 存在, 正常加入 classpath (按路径去重)
                if path.exists() {
                    let key = path.to_string_lossy().into_owned();
                    if seen_paths.insert(key.clone()) {
                        paths.push(key);
                    }
                } else {
                    warn!("库文件缺失: {:?} (来自 {})", path, lib.name);
                    missing_libs.push(lib.name.clone());
                }
                continue;
            }

            // 2) downloads.artifact 不存在, 检查是否为 native 库
            //    (有 natives 字段且当前 OS 有对应 classifier)
            let native_classifier = lib
                .natives
                .as_ref()
                .and_then(|n| n.get(os).cloned());

            if let Some(classifier) = native_classifier {
                // 这是 native 库, 由 extract_natives 处理, 不加入 classpath
                // 但验证文件是否已下载 (避免下载阶段遗漏)
                let native_path = lib
                    .downloads
                    .as_ref()
                    .and_then(|d| d.classifiers.as_ref())
                    .and_then(|c| c.get(&classifier))
                    .map(|a| libraries_dir.join(&a.path));

                if let Some(p) = &native_path {
                    if !p.exists() {
                        // native 文件缺失, 记录警告但不加入 classpath
                        // (extract_natives 也会处理, 这里只是提示)
                        warn!("原生库文件缺失: {:?} (来自 {})", p, lib.name);
                    }
                }
                // native 库不加入 classpath, 也不算缺失 (不阻断启动)
                continue;
            }

            // 3) 既无 artifact 也非 native 库, 回退到 Maven name 推导
            let lib_path = Self::maven_name_to_path(&lib.name, libraries_dir, None);
            if lib_path.exists() {
                let key = lib_path.to_string_lossy().into_owned();
                if seen_paths.insert(key.clone()) {
                    paths.push(key);
                }
            } else {
                warn!("库文件缺失: {:?} (来自 {})", lib_path, lib.name);
                missing_libs.push(lib.name.clone());
            }
        }

        if let Some(client_jar) = client_jar {
            let key = client_jar.to_string_lossy().into_owned();
            if seen_paths.insert(key.clone()) {
                paths.push(key);
            }
        }

        #[cfg(windows)]
        let separator = ";";
        #[cfg(not(windows))]
        let separator = ":";

        Ok((paths.join(separator), missing_libs))
    }

    /// L-05 修复: 判断库是否为关键库 (缺失会导致游戏启动失败)
    fn is_critical_library(lib_name: &str) -> bool {
        // 关键库前缀列表: LWJGL, Minecraft, Netty, Guava, Gson, Log4J 等
        const CRITICAL_PREFIXES: &[&str] = &[
            "org.lwjgl",
            "com.mojang",
            "net.minecraft",
            "io.netty",
            "com.google.guava",
            "com.google.code.gson",
            "org.apache.logging.log4j",
            "it.unimi.dsi.fastutil",
            "com.ibm.icu",
            // 模组加载器核心库: 缺失会导致主类 (KnotClient/BootstrapLauncher) 直接找不到
            "net.fabricmc",
            "org.quiltmc",
            "net.neoforged",
            "net.minecraftforge",
            "cpw.mods",
        ];
        CRITICAL_PREFIXES.iter().any(|prefix| lib_name.starts_with(prefix))
    }

    /// 从 Maven 格式名称 (groupId:artifactId:version) 推导 jar 路径
    /// 可选 classifier: 如 "natives-windows"
    fn maven_name_to_path(name: &str, libraries_dir: &Path, classifier: Option<&str>) -> PathBuf {
        // 格式: "org.lwjgl:lwjgl:3.3.2" 或 "org.lwjgl:lwjgl-opengl:3.3.2"
        let parts: Vec<&str> = name.split(':').collect();
        if parts.len() >= 3 {
            let group_id = parts[0].replace('.', "/");
            let artifact_id = parts[1];
            let version = parts[2];
            let filename = if let Some(cls) = classifier {
                format!("{}-{}-{}.jar", artifact_id, version, cls)
            } else {
                format!("{}-{}.jar", artifact_id, version)
            };
            libraries_dir
                .join(group_id)
                .join(artifact_id)
                .join(version)
                .join(filename)
        } else {
            // 无法解析，直接用 name 作为文件名
            libraries_dir.join(format!("{}.jar", name.replace(':', "_")))
        }
    }

    fn get_missing_libraries(&self, libraries: &[Library], libraries_dir: &Path) -> Vec<Library> {
        let os = Self::get_current_os_name();
        libraries
            .iter()
            .filter(|lib| {
                // Bug 修复: 与 build_classpath_from_libraries 一致, 正确处理 native 库。
                // native 库 (有 natives 字段且当前 OS 有对应 classifier) 不算缺失,
                // 它们由 extract_natives 处理。

                // 1) 优先: downloads.artifact.path
                let lib_path = if let Some(downloads) = &lib.downloads {
                    if let Some(artifact) = &downloads.artifact {
                        Some(libraries_dir.join(&artifact.path))
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some(path) = lib_path {
                    return !path.exists();
                }

                // 2) downloads.artifact 不存在, 检查是否为 native 库
                let native_classifier = lib
                    .natives
                    .as_ref()
                    .and_then(|n| n.get(os).cloned());

                if let Some(classifier) = native_classifier {
                    // native 库: 检查 classifiers[classifier] 文件是否存在
                    let native_path = lib
                        .downloads
                        .as_ref()
                        .and_then(|d| d.classifiers.as_ref())
                        .and_then(|c| c.get(&classifier))
                        .map(|a| libraries_dir.join(&a.path));
                    return match native_path {
                        Some(p) => !p.exists(),
                        None => false, // 无 classifiers 信息, 不算缺失 (由 extract_natives 处理)
                    };
                }

                // 3) 既无 artifact 也非 native 库, 回退到 Maven name 推导
                let lib_path = Self::maven_name_to_path(&lib.name, libraries_dir, None);
                !lib_path.exists()
            })
            .cloned()
            .collect()
    }

    /// 计算文件的 SHA1 (十六进制小写)
    fn compute_file_sha1_hex(path: &Path) -> Result<String, String> {
        use std::io::Read;
        let mut file = std::fs::File::open(path)
            .map_err(|e| format!("打开文件失败 ({:?}): {}", path, e))?;
        let mut hasher = Sha1::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = file.read(&mut buf).map_err(|e| format!("读取文件失败: {}", e))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(hex::encode(hasher.finalize()))
    }

    /// 库文件 SHA1 校验缓存条目。
    /// 文件大小与修改时间都未变化时, 认为内容未变, 直接复用上次的 SHA1 结果,
    /// 避免每次启动都对整个 libraries 目录做全量哈希 (机械硬盘上可达数十秒)。
    fn verify_cache_path(&self) -> PathBuf {
        self.base_path.join("libraries_verify_cache.json")
    }

    /// 校验并清理损坏的库文件 (SHA1 不匹配时删除, 随后由缺失库下载逻辑自动补全).
    /// 返回被删除的文件数量.
    async fn verify_and_clean_libraries(
        &self,
        libraries: &[Library],
        libraries_dir: &Path,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<usize, String> {
        let os = Self::get_current_os_name();
        let arch_suffix = if std::env::consts::ARCH == "x86" { "32" } else { "64" };

        let mut targets: Vec<(PathBuf, String)> = Vec::new();
        for lib in libraries {
            let Some(downloads) = &lib.downloads else { continue };

            if let Some(artifact) = &downloads.artifact {
                if let Some(sha) = &artifact.sha1 {
                    if !sha.is_empty() {
                        targets.push((libraries_dir.join(&artifact.path), sha.clone()));
                    }
                }
            }

            if let (Some(natives), Some(classifiers)) = (&lib.natives, &downloads.classifiers) {
                if let Some(template) = natives.get(os) {
                    let classifier = template.replace("${arch}", arch_suffix);
                    if let Some(artifact) = classifiers.get(&classifier) {
                        if let Some(sha) = &artifact.sha1 {
                            if !sha.is_empty() {
                                targets.push((libraries_dir.join(&artifact.path), sha.clone()));
                            }
                        }
                    }
                }
            }
        }

        // 读取持久化校验缓存 (损坏或不存在时按空缓存处理)
        let cache_path = self.verify_cache_path();
        let mut cache: std::collections::HashMap<String, VerifyCacheEntry> =
            std::fs::read_to_string(&cache_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
        let mut cache_dirty = false;

        // 分批并发校验, 每批之间检查取消标志:
        // 库文件 SHA1 校验在机械硬盘上可能耗时较久, 取消后必须尽快中止,
        // 否则启动名额会被占住, 用户无法立即启动其他版本.
        const VERIFY_BATCH: usize = 16;
        let mut removed = 0usize;
        let target_count = targets.len();
        for (chunk_index, chunk) in targets.chunks(VERIFY_BATCH).enumerate() {
            if let Some(flag) = &cancel {
                if flag.load(Ordering::SeqCst) {
                    return Err("启动已取消".to_string());
                }
            }

            // 返回值: (损坏文件路径, 损坏文件的缓存键), 以及需要写入缓存的新条目
            let mut join_set: tokio::task::JoinSet<(
                Option<(PathBuf, String)>,
                Option<(String, VerifyCacheEntry)>,
            )> = tokio::task::JoinSet::new();
            for (path, expected_sha1) in chunk {
                let path = path.clone();
                let expected_sha1 = expected_sha1.clone();
                let key = path.to_string_lossy().to_string();
                let cached = cache.get(&key).cloned();
                join_set.spawn_blocking(move || {
                    // 缺失文件交给后续下载逻辑处理, 这里只清理内容损坏的文件
                    let meta = match std::fs::metadata(&path) {
                        Ok(m) if m.is_file() => m,
                        _ => return (None, None),
                    };
                    let mtime_nanos = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64 * 1_000_000_000 + d.subsec_nanos() as i64)
                        .unwrap_or(0);
                    // 大小、修改时间和期望 SHA1 都一致时直接认为文件未变, 跳过哈希
                    if let Some(ref c) = cached {
                        if c.size == meta.len()
                            && c.mtime_nanos == mtime_nanos
                            && c.sha1.eq_ignore_ascii_case(&expected_sha1)
                        {
                            return (None, None);
                        }
                    }
                    match Self::compute_file_sha1_hex(&path) {
                        Ok(actual) if actual.eq_ignore_ascii_case(&expected_sha1) => (
                            None,
                            Some((
                                key,
                                VerifyCacheEntry {
                                    size: meta.len(),
                                    mtime_nanos,
                                    sha1: actual,
                                },
                            )),
                        ),
                        _ => (Some((path, key)), None),
                    }
                });
            }

            while let Some(res) = join_set.join_next().await {
                match res {
                    Ok((corrupted, fresh_entry)) => {
                        if let Some((path, key)) = corrupted {
                            warn!("[完整性校验] 库文件损坏, 删除并重新下载: {:?}", path);
                            if let Err(e) = std::fs::remove_file(&path) {
                                warn!("删除损坏库文件失败 {:?}: {}", path, e);
                            } else {
                                removed += 1;
                            }
                            cache.remove(&key);
                            cache_dirty = true;
                        }
                        if let Some((key, entry)) = fresh_entry {
                            cache.insert(key, entry);
                            cache_dirty = true;
                        }
                    }
                    Err(e) => return Err(format!("库文件校验任务失败: {}", e)),
                }
            }

            if let Some(flag) = &cancel {
                if flag.load(Ordering::SeqCst) {
                    return Err("启动已取消".to_string());
                }
            }
            let verified = (chunk_index * VERIFY_BATCH + chunk.len()).min(target_count);
            self.send_progress(LaunchProgress {
                phase: LaunchPhase::PreparingLaunch,
                phase_progress: 50.0 + verified as f64 / target_count.max(1) as f64 * 50.0,
                total_progress: 42.5 + verified as f64 / target_count.max(1) as f64 * 1.5,
                message: format!("正在校验游戏文件 ({}/{})...", verified, target_count),
                details: Some("首次校验后，未变化的文件会直接复用结果".to_string()),
            });
        }

        // 校验通过后写回缓存, 后续启动无需再次哈希未变化的文件
        if cache_dirty {
            match serde_json::to_string(&cache) {
                Ok(json) => {
                    if let Err(e) = std::fs::write(&cache_path, json) {
                        warn!("写入库校验缓存失败: {}", e);
                    }
                }
                Err(e) => warn!("序列化库校验缓存失败: {}", e),
            }
        }

        Ok(removed)
    }

    fn resolve_argument_values(args: &[ArgumentValue]) -> Vec<String> {
        let mut result = Vec::new();
        let cur_os = match std::env::consts::OS {
            "macos" => "osx",
            other => other,
        };
        // Bug L-02 修复(方案B): 正确识别 ARM64 架构
        let cur_arch: &str = if cfg!(target_arch = "x86_64") {
            "x86_64"
        } else if cfg!(target_arch = "x86") {
            "x86"
        } else if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else if cfg!(target_arch = "arm") {
            "arm"
        } else {
            "x86_64"
        };

        for arg in args {
            match arg {
                ArgumentValue::Plain(s) => result.push(s.clone()),
                ArgumentValue::WithRules(ar) => {
                    let mut allow = true;
                    if let Some(rules) = &ar.rules {
                        allow = false;
                        for rule in rules {
                            let mut matches_rule = true;
                            if let Some(os_rule) = &rule.os {
                                let name_match = os_rule.name.as_ref().map(|name| name == cur_os).unwrap_or(true);
                                let arch_match = os_rule.arch.as_ref().map(|arch| {
                                    if arch == "x86" { cur_arch == "x86" } else { cur_arch == arch.as_str() }
                                }).unwrap_or(true);
                                matches_rule = name_match && arch_match;
                            }
                            // 检查 features 规则
                            // quick play 选项（is_quick_play_*）是互斥的，同时传递会导致游戏崩溃
                            // ("Only one quick play option can be specified")
                            // 由于 launcher 无法在启动时判断用户将选择哪种模式，
                            // 我们将这些 feature-gated 参数默认排除，由游戏主菜单来处理模式选择
                            if let Some(features) = &rule.features {
                                // 检测是否有任何 quick play 模式相关的 feature 被设置
                                // 注意：只要 field 存在（Some）就排除，不管值是 true 还是 false
                                let has_quick_play_mode = features.is_quick_play_singleplayer.is_some()
                                    || features.is_quick_play_multiplayer.is_some()
                                    || features.is_quick_play_realms.is_some();
                                if has_quick_play_mode {
                                    // 排除 quick play 模式参数，由游戏主菜单处理
                                    matches_rule = false;
                                }
                                // Bug L-07 修复(方案B): 正确检查 is_demo_user 值, 非演示用户不匹配 is_demo_user: true
                                if let Some(demo_flag) = features.is_demo_user {
                                    let is_current_user_demo = false;
                                    if demo_flag != is_current_user_demo {
                                        matches_rule = false;
                                    }
                                }
                            }
                            match rule.action.as_str() {
                                "allow" => if matches_rule { allow = true; },
                                "disallow" => if matches_rule { allow = false; },
                                _ => {}
                            }
                        }
                    }
                    if allow {
                        match &ar.value {
                            ArgumentValueInner::Single(s) => result.push(s.clone()),
                            ArgumentValueInner::Multi(v) => result.extend(v.iter().cloned()),
                        }
                    }
                }
            }
        }
        result
    }

    /// Bug L-09 修复: 使用按长度降序替换避免二次替换问题
    /// 如果变量值包含另一个变量名，按长度降序替换（长的先替换）可以避免二次替换
    fn substitute_variables(
        arg: &str,
        variables: &std::collections::HashMap<String, String>,
    ) -> String {
        let mut result = arg.to_string();
        let mut keys: Vec<&String> = variables.keys().collect();
        keys.sort_by(|a, b| b.len().cmp(&a.len()));
        for key in keys {
            if let Some(value) = variables.get(key) {
                let pattern = format!("${{{}}}", key);
                result = result.replace(&pattern, value);
            }
        }
        result
    }

    fn split_minecraft_arguments(args: &str) -> Vec<String> {
        // L-18 修复: 支持反斜杠转义引号 (\"), 避免错误切换 in_quotes 状态
        let mut result = Vec::new();
        let mut current = String::new();
        let mut in_quotes = false;
        let mut chars = args.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    // 检查下一个字符是否为引号, 若是则作为字面量引号加入 current
                    if chars.peek() == Some(&'"') {
                        current.push('"');
                        chars.next();
                    } else {
                        current.push('\\');
                    }
                }
                '"' => in_quotes = !in_quotes,
                ' ' if !in_quotes => {
                    if !current.is_empty() {
                        result.push(std::mem::take(&mut current));
                    }
                }
                _ => current.push(c),
            }
        }
        if !current.is_empty() {
            result.push(current);
        }
        result
    }

    pub async fn launch_game(
        &self,
        config: GameLaunchConfig,
    ) -> Result<GameLaunchResult, String> {
        info!("开始启动游戏: version={}, user={}", config.version_id, config.username);
        info!("游戏目录: {:?}", config.game_directory);

        let required_java = Self::get_recommended_java_version(&config.version_id);
        // 计算该版本支持的 Java 上限 (Forge/NeoForge 老版本有严格上限, 如 Forge 1.20.1 只支持 Java 17)
        // max_java = None 表示无上限 (原版 / Fabric / Quilt)
        let max_java = Self::get_max_java_version(&config.version_id);
        info!(
            "游戏 {} 需要 Java {} (上限: {:?})",
            config.version_id, required_java, max_java
        );

        let version_id = config.version_id.clone();
        let game_dir = if config.game_directory.is_absolute() {
            config.game_directory.clone()
        } else {
            self.base_path.join(&config.game_directory)
        };
        let mut launch_downloader = (*self.downloader).clone();
        launch_downloader.game_directory = game_dir.to_string_lossy().into_owned();
        let launch_downloader = Arc::new(launch_downloader);
        let version_dir = game_dir.join("versions").join(&version_id);
        // 版本隔离: 游戏数据目录默认与安装目录相同;
        // 开启后使用 ZTY 数据目录下的 instances/<version_id> 作为 --gameDir,
        // 与 ModManager 的实例模组目录 (instances/<version_id>/mods) 保持一致,
        // 存档/模组/配置互不共享 (旧版 versions/<version_id> 数据会自动迁移).
        let game_data_dir = if config.isolated {
            crate::utils::ensure_instance_data_dir(&version_id)
        } else {
            game_dir.clone()
        };
        // version_jar 对模组加载器版本需指向父版本 (原版) 的 JAR, 故设为 mut
        let mut version_jar = version_dir.join(format!("{}.jar", version_id));
        let version_json_path = version_dir.join(format!("{}.json", version_id));
        let libraries_dir = game_dir.join("libraries");
        let assets_dir = game_dir.join("assets");
        let natives_dir = version_dir.join("natives");

        std::fs::create_dir_all(&natives_dir).ok();
        std::fs::create_dir_all(&libraries_dir).ok();
        std::fs::create_dir_all(&assets_dir).ok();
        std::fs::create_dir_all(&game_data_dir).ok();

        // 首次启动时预置简体中文语言, 避免进入游戏后还要手动切换
        ensure_default_game_options(&game_data_dir);

        // 检测模组加载器版本: 若本地 version.json 包含 inheritsFrom 字段,
        // 说明这是模组加载器版本 (如 "1.20.1-fabric"), 其 JAR/assets/libraries
        // 下载信息需来自父版本 (原版). 后续 get_version_json / download_version_jar
        // 等调用均使用父版本 ID, version_jar 也指向父版本 JAR.
        // Bug 修复: 之前对模组加载器版本直接调用 get_version_json(version_id),
        // 由于模组加载器版本不在 Mojang 清单中, 会立即报错 "版本 X 未在清单中找到",
        // 导致模组加载器版本完全无法启动.
        let version_id_for_download = if version_json_path.exists() {
            let parent_id_opt = std::fs::read_to_string(&version_json_path)
                .ok()
                .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok())
                .and_then(|v| v.get("inheritsFrom").and_then(|p| p.as_str()).map(|s| s.to_string()));

            if let Some(parent_id) = parent_id_opt {
                info!(
                    "[mod-loader] 检测到模组加载器版本 {}, 使用父版本 {} 的 JAR 和下载信息",
                    version_id, parent_id
                );
                // 使用父版本的 JAR 路径 (原版 client JAR)
                let parent_version_dir = game_dir.join("versions").join(&parent_id);
                version_jar = parent_version_dir.join(format!("{}.jar", parent_id));
                parent_id
            } else {
                version_id.clone()
            }
        } else {
            version_id.clone()
        };

        let is_loader_version = version_id_for_download != version_id;

        self.send_progress(LaunchProgress {
            phase: LaunchPhase::CheckingJava,
            phase_progress: 0.0,
            total_progress: 0.0,
            message: "正在检查 Java 环境...".to_string(),
            details: Some(format!("需要版本: Java {}", required_java)),
        });

        // Bug L-11 修复: 使用 tokio::task::spawn_blocking 包装阻塞的 Java 检测操作
        // 避免同步的文件系统扫描和进程调用阻塞异步运行时
        let mut javaw_path = if let Some(custom) = &config.custom_java_path {
            let mut candidate = custom.clone();
            if !candidate.exists() {
                #[cfg(windows)]
                {
                    candidate = custom.join("bin").join("javaw.exe");
                    if !candidate.exists() {
                        candidate = custom.join("bin").join("java.exe");
                    }
                }
                #[cfg(not(windows))]
                {
                    candidate = custom.join("bin").join("java");
                }
            }
            if candidate.exists() {
                info!("使用自定义 Java 路径: {:?}", candidate);
                candidate
            } else {
                warn!("自定义 Java 路径不存在: {:?}, 回退到已安装的 Java", custom);
                let self_clone = self.clone();
                let req = required_java;
                let max_req = max_java;
                tokio::task::spawn_blocking(move || {
                    self_clone.check_existing_java(req, max_req)
                }).await.map_err(|e| format!("Java 检查任务失败: {}", e))?
                    .ok_or_else(|| format!("自定义 Java 路径无效且未找到 Java {}", required_java))?
            }
        } else {
            // 先只检查 ZTY 目录（spawn_blocking 包装）
            let self_clone = self.clone();
            let zty_result = tokio::task::spawn_blocking(move || {
                self_clone.check_zty_java(required_java, max_java)
            }).await.map_err(|e| format!("ZTY Java 检查任务失败: {}", e))?;

            if let Some(p) = zty_result {
                info!("使用 ZTY 目录中的 Java: {:?}", p);
                p
            } else {
                // ZTY 目录没有，需要用户选择
                match config.java_choice {
                    Some(JavaChoice::AutoDownload) => {
                        info!("用户选择自动下载 Java {}", required_java);
                        self.download_and_install_java(required_java, &config).await?
                    }
                    Some(JavaChoice::ScanSystem) => {
                        info!("用户选择检查系统 Java...");
                        let self_clone2 = self.clone();
                        let sys_result = tokio::task::spawn_blocking(move || {
                            self_clone2.check_system_java(required_java, max_java)
                        }).await.map_err(|e| format!("系统 Java 扫描任务失败: {}", e))?;
                        if let Some(p) = sys_result {
                            info!("使用系统 Java: {:?}", p);
                            p
                        } else {
                            info!("系统未找到 Java {}，自动下载", required_java);
                            self.download_and_install_java(required_java, &config).await?
                        }
                    }
                    None => {
                        // 模组加载器版本 (有 Java 上限) 自动下载所需 Java, 不阻塞等待用户选择
                        // Bug 修复: Forge 1.20.1 需要 Java 17, 但 ZTY 目录只有 Java 25 时
                        // 不能让用户选择 (会导致闪退), 必须自动下载 Java 17
                        if max_java.is_some() {
                            info!(
                                "[mod-loader] 检测到需要特定 Java 版本 (上限 {:?}), ZTY 目录未找到 Java {}, 自动下载",
                                max_java, required_java
                            );
                            self.download_and_install_java(required_java, &config).await?
                        } else {
                            self.send_progress(LaunchProgress {
                                phase: LaunchPhase::AwaitingJavaChoice,
                                phase_progress: 0.0,
                                total_progress: 0.0,
                                message: "请选择 Java 获取方式".to_string(),
                                details: Some(format!(
                                    "ZTY 目录中未找到 Java {}，请选择：\n\
                                    1. 自动下载（推荐）\n\
                                    2. 检查整台电脑（可能找不到合适版本）",
                                    required_java
                                )),
                            });
                            return Err("NEEDS_JAVA_CHOICE".to_string());
                        }
                    }
                }
            }
        };

        // 取消检查点：Java 环境准备完成后，下载版本文件前
        if self.is_cancelled().await {
            self.send_progress(LaunchProgress {
                phase: LaunchPhase::Cancelled,
                phase_progress: 0.0,
                total_progress: 0.0,
                message: "启动已取消".to_string(),
                details: Some("在准备版本文件前取消".to_string()),
            });
            return Err("启动已取消".to_string());
        }

        self.send_progress(LaunchProgress {
            phase: LaunchPhase::PreparingLaunch,
            phase_progress: 0.0,
            total_progress: 35.0,
            message: "正在准备版本文件...".to_string(),
            details: Some(format!("版本: {}", version_id)),
        });

        // === 用 MinecraftDownloader 真实下载版本 JSON 和 JAR ===
        // 模组加载器版本使用父版本 (原版) ID 进行下载, 因为其自身不在 Mojang 清单中,
        // 且其 version.json 通常不含 downloads.client 字段.
        let downloader = launch_downloader.clone();
        let version_id_for_json = version_id_for_download.clone();
        let preparation_cancel = self.cancel_flag.read().await.clone();
        self.send_progress(LaunchProgress {
            phase: LaunchPhase::PreparingLaunch,
            phase_progress: 10.0,
            total_progress: 35.2,
            message: "正在读取版本信息...".to_string(),
            details: Some(format!("版本: {}", version_id_for_json)),
        });
        let version_json = tokio::select! {
            result = downloader.get_version_json(&version_id_for_json) => {
                result.map_err(|e| format!("获取版本 JSON 失败: {}", e))?
            }
            _ = wait_for_cancel_flag(preparation_cancel.clone()) => {
                return Err("启动已取消".to_string());
            }
        };

        // === 启动前完整性校验 (客户端 JAR): 设置中可关闭, 默认开启 ===
        // 大小/SHA1 不匹配时删除文件, 交给 download_version_jar 自动重新下载补全
        if config.verify_integrity && version_jar.exists() {
            self.send_progress(LaunchProgress {
                phase: LaunchPhase::PreparingLaunch,
                phase_progress: 25.0,
                total_progress: 35.5,
                message: "正在校验客户端 JAR...".to_string(),
                details: version_jar.file_name().map(|name| name.to_string_lossy().into_owned()),
            });
            let jar_path = version_jar.clone();
            let expected_size = version_json.downloads.client.size;
            let expected_sha1 = version_json.downloads.client.sha1.clone();
            let jar_verify_cancel = preparation_cancel.clone();
            let broken = tokio::select! {
                result = tokio::task::spawn_blocking(move || -> bool {
                    if let Some(expected) = expected_size {
                        if let Ok(meta) = std::fs::metadata(&jar_path) {
                            if meta.len() != expected as u64 {
                                return true;
                            }
                        }
                    }
                    if let Some(sha) = expected_sha1.as_deref() {
                        return match Self::compute_file_sha1_hex(&jar_path) {
                            Ok(actual) => !actual.eq_ignore_ascii_case(sha),
                            Err(_) => true,
                        };
                    }
                    false
                }) => {
                    result.map_err(|e| format!("JAR 完整性校验任务失败: {}", e))?
                }
                _ = wait_for_cancel_flag(jar_verify_cancel) => {
                    return Err("启动已取消".to_string());
                }
            };

            if broken {
                warn!("[完整性校验] 客户端 JAR 损坏, 删除后重新下载: {:?}", version_jar);
                let _ = tokio::fs::remove_file(&version_jar).await;
            }
        }

        let jar_progress_launcher = self.clone();
        let last_jar_progress = parking_lot::Mutex::new(None::<std::time::Instant>);
        let jar_progress = move |downloaded: u64, total: u64| {
            let now = std::time::Instant::now();
            let should_emit = {
                let mut last = last_jar_progress.lock();
                let completed = total > 0 && downloaded >= total;
                let elapsed = last.is_none_or(|time| now.duration_since(time) >= std::time::Duration::from_millis(200));
                if completed || elapsed {
                    *last = Some(now);
                    true
                } else {
                    false
                }
            };
            if !should_emit {
                return;
            }
            let fraction = if total == 0 {
                0.0
            } else {
                (downloaded as f64 / total as f64).clamp(0.0, 1.0)
            };
            jar_progress_launcher.send_progress(LaunchProgress {
                phase: LaunchPhase::PreparingLaunch,
                phase_progress: 30.0 + fraction * 60.0,
                total_progress: 35.8 + fraction * 5.2,
                message: if downloaded >= total && total > 0 {
                    "客户端 JAR 下载完成，正在校验...".to_string()
                } else {
                    "正在下载客户端 JAR...".to_string()
                },
                details: Some(format!("已下载 {:.1} / {:.1} MB", downloaded as f64 / 1_048_576.0, total as f64 / 1_048_576.0)),
            });
        };
        let jar_download = downloader.download_version_jar_to_with_cancel(
            &version_json,
            &version_id_for_download,
            Some(&jar_progress),
            preparation_cancel.clone(),
        );
        tokio::select! {
            result = jar_download => {
                result.map_err(|e| format!("下载版本 JAR 失败: {}", e))?;
            }
            _ = wait_for_cancel_flag(preparation_cancel.clone()) => {
                return Err("启动已取消".to_string());
            }
        }

        if !version_jar.exists() {
            return Err(format!("找不到客户端 JAR: {:?}", version_jar));
        }

        let (main_class, asset_index, all_libraries, json_arguments, json_mc_args, json_type, java_version_from_json) = if version_json_path.exists() {
            match self.parse_version_json(&version_json_path) {
                Ok((mc, ai, libs, args, mc_args, vtype, java_ver)) => (mc, ai, libs, args, mc_args, vtype, java_ver),
                Err(e) => {
                    warn!("解析 version.json 失败 ({}), 使用默认值", e);
                    ("net.minecraft.client.main.Main".to_string(), version_id.clone(), Vec::new(), None, None, None, None)
                }
            }
        } else {
            warn!("version.json 不存在, 使用默认启动参数");
            ("net.minecraft.client.main.Main".to_string(), version_id.clone(), Vec::new(), None, None, None, None)
        };

        // 从 version.json 中的 javaVersion 字段获取所需 Java 版本
        // 如果不存在，则回退到基于版本号的启发式推荐
        let required_java = java_version_from_json.unwrap_or_else(|| {
            let v = Self::get_recommended_java_version(&version_id);
            info!("version.json 未指定 Java 版本，使用启发式推荐: Java {}", v);
            v
        });
        info!("游戏 {} 需要 Java {} (来源: {})", version_id, required_java,
              if java_version_from_json.is_some() { "version.json" } else { "启发式" });

        // L-03 修复: 若 version.json 要求的 Java 版本高于启发式推荐, 重新选择 Java
        let heuristic_java = Self::get_recommended_java_version(&version_id);
        if required_java > heuristic_java {
            warn!(
                "[L-03] version.json 要求 Java {} 高于启发式推荐 {}, 重新选择 Java",
                required_java, heuristic_java
            );
            // 重新执行 Java 选择流程: 优先 ZTY 目录与系统扫描
            if let Some(p) = self.check_existing_java(required_java, max_java) {
                info!("[L-03] 找到符合新版本要求的 Java: {:?}", p);
                javaw_path = p;
            } else {
                // 未找到合适版本, 自动下载
                info!("[L-03] 未找到 Java {}, 自动下载", required_java);
                javaw_path = self.download_and_install_java(required_java, &config).await?;
            }
        }

        info!("主类: {}, Asset Index: {}", main_class, asset_index);
        info!("version.json 中库总数: {}", all_libraries.len());
        info!(
            "参数来源: arguments={}, minecraftArguments={}",
            if json_arguments.is_some() { "yes" } else { "no" },
            if json_mc_args.is_some() { "yes" } else { "no" }
        );

        let filtered_libraries = self.filter_libraries_for_current_os(&all_libraries);
        info!("过滤后适用于当前 OS 的库: {}", filtered_libraries.len());

        // 取消检查点：下载库文件前
        if self.is_cancelled().await {
            self.send_progress(LaunchProgress {
                phase: LaunchPhase::Cancelled,
                phase_progress: 0.0,
                total_progress: 0.0,
                message: "启动已取消".to_string(),
                details: Some("在下载库文件前取消".to_string()),
            });
            return Err("启动已取消".to_string());
        }

        self.send_progress(LaunchProgress {
            phase: LaunchPhase::PreparingLaunch,
            phase_progress: 50.0,
            total_progress: 42.5,
            message: "正在验证库文件...".to_string(),
            details: Some(format!("共有 {} 个库文件", filtered_libraries.len())),
        });
        if self.is_cancelled().await {
            return Err("启动已取消".to_string());
        }

        // === 启动前完整性校验 (依赖库): 设置中可关闭, 默认开启 ===
        // 校验所有库文件 SHA1, 损坏的文件删除后由下方缺失库下载逻辑自动补全
        if config.verify_integrity {
            let verify_cancel = {
                let cf = self.cancel_flag.read().await;
                cf.clone()
            };
            let removed = self
                .verify_and_clean_libraries(&filtered_libraries, &libraries_dir, verify_cancel)
                .await?;
            if removed > 0 {
                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::DownloadingLibraries,
                    phase_progress: 0.0,
                    total_progress: 44.0,
                    message: format!("发现 {} 个损坏的库文件, 正在自动补全...", removed),
                    details: Some("完整性校验".to_string()),
                });
            } else {
                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::PreparingLaunch,
                    phase_progress: 100.0,
                    total_progress: 44.0,
                    message: "游戏文件完整性校验通过".to_string(),
                    details: Some(format!("已校验 {} 个库文件", filtered_libraries.len())),
                });
            }
        }

        let missing_libraries = self.get_missing_libraries(&filtered_libraries, &libraries_dir);
        info!("缺失库文件数量: {}", missing_libraries.len());

        // ============================================================
        // 模组加载器专用预处理: 运行 Forge/NeoForge installer 生成 client.jar
        // ============================================================
        // 重要: 这段代码必须在下载库文件之前执行, 且与 missing_libraries 无关.
        // 原因: Forge/NeoForge 的 client.jar 不直接发布在任何 maven 上,
        // 必须通过运行 installer.jar 执行 binary patching 生成.
        // 而 missing_libraries 检查不到这种特殊库 (它不在 downloads.artifact.path 中),
        // 所以即使 missing_libraries 为空, 也可能需要运行 installer.
        //
        // 这是模组加载器版本与原版启动流程的关键差异之一:
        // - 原版: missing_libraries 为空 → 跳过下载, 直接启动
        // - 模组加载器: missing_libraries 为空 → 仍需运行 installer 生成 client.jar → 再启动
        //
        // 检测策略:
        // - Forge: 扫描 version.json 中的 libraries
        //   - 策略1: 旧版 Forge 直接引用 `net.minecraftforge:forge:<ver>:client` 库
        //   - 策略2: 新版 Forge (如 1.20.1) 引用 `net.minecraftforge:fmlloader:<ver>` 库,
        //     fmlloader 的版本号与 Forge 完整版本号一致 (如 "1.20.1-47.4.10")
        // - NeoForge: 扫描 version.json 中的 `net.neoforged:neoforge:<ver>:universal` 库
        // 打补丁后的客户端 jar (Forge/NeoForge), 需加入 classpath 供 BootstrapLauncher 使用
        let mut loader_client_jar: Option<PathBuf> = None;
        if version_id != version_id_for_download {
            // 仅对模组加载器派生版本执行 (原版 version_id == version_id_for_download)
            match self.ensure_modloader_client_jar(
                &version_id,
                &version_json_path,
                &game_dir,
                &javaw_path,
            )
            .await
            {
                Ok(path) => loader_client_jar = path,
                Err(e) => {
                    self.send_progress(LaunchProgress {
                        phase: LaunchPhase::Error,
                        phase_progress: 0.0,
                        total_progress: 0.0,
                        message: "模组加载器安装失败".to_string(),
                        details: Some(e.clone()),
                    });
                    return Err(e);
                }
            }
        }

        // 重新计算缺失库 (运行 installer 可能生成了新的库文件)
        let missing_libraries = self.get_missing_libraries(&filtered_libraries, &libraries_dir);
        info!("[mod-loader] 运行 installer 后, 缺失库文件数量: {}", missing_libraries.len());

        if !missing_libraries.is_empty() {
            // Bug L-08 修复: 下载库文件前检查取消标志
            if self.is_cancelled().await {
                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::Cancelled,
                    phase_progress: 0.0,
                    total_progress: 0.0,
                    message: "启动已取消".to_string(),
                    details: Some("在下载库文件前取消".to_string()),
                });
                return Err("启动已取消".to_string());
            }

            self.send_progress(LaunchProgress {
                phase: LaunchPhase::DownloadingLibraries,
                phase_progress: 0.0,
                total_progress: 50.0,
                message: format!("正在下载 {} 个缺失的库文件...", missing_libraries.len()),
                details: Some("准备开始下载".to_string()),
            });

            let downloader_ref = launch_downloader.clone();
            let launcher_arc = self.progress_callback.clone();
            let cancel_flag_arc = self.cancel_flag.clone();
            let version_id_for_lib = version_id_for_download.clone();

            let mut v_json = downloader_ref.get_version_json(&version_id_for_lib).await
                .map_err(|e| format!("获取版本信息失败: {}", e))?;

            // 模组加载器版本: 将模组加载器自身的库合并到 v_json.libraries,
            // 否则 download_libraries_with_cancel 只会下载父版本 (原版) 的库,
            // 模组加载器运行所需的库 (如 fabric-loader) 不会被下载.
            if version_id != version_id_for_download {
                if let Ok(content) = std::fs::read_to_string(&version_json_path) {
                    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&content) {
                        if let Some(libs) = parsed.get("libraries").and_then(|v| v.as_array()) {
                            // 将 Vec<Value> 包装回 Value::Array 以满足 from_value 签名
                            if let Ok(mod_loader_libs) =
                                serde_json::from_value::<Vec<LibraryEntry>>(
                                    serde_json::Value::Array(libs.clone()),
                                )
                            {
                                info!(
                                    "[mod-loader] 合并 {} 个模组加载器库到下载列表",
                                    mod_loader_libs.len()
                                );
                                v_json.libraries.extend(mod_loader_libs);
                            }
                        }
                    }
                }
            }

            // Bug L-08 修复: 下载前再次检查取消
            if self.is_cancelled().await {
                return Err("启动已取消".to_string());
            }

            // Bug L-08 修复: 取出 cancel_flag 的 Arc 副本传给下载器, 让下载器在各阶段检查取消
            let cancel_flag_for_download: Option<Arc<AtomicBool>> = {
                let cf = self.cancel_flag.read().await;
                cf.clone()
            };

            let download_result = downloader_ref.download_libraries_with_cancel(&v_json, Box::new(move |pct, msg| {
                // Bug L-08 修复: 在进度回调中检查取消标志
                let cancelled = if let Ok(cf) = cancel_flag_arc.try_read() {
                    cf.as_ref().map_or(false, |f| f.load(Ordering::SeqCst))
                } else {
                    false
                };
                if !cancelled {
                    let progress = LaunchProgress {
                        phase: LaunchPhase::DownloadingLibraries,
                        phase_progress: pct,
                        total_progress: 50.0 + (pct / 100.0) * 20.0,
                        message: msg.clone(),
                        details: Some(format!("进度: {:.1}%", pct)),
                    };
                    // Bug L-14 修复: 无锁读取进度回调
                    let guard = launcher_arc.load();
                    if let Some(func) = guard.as_ref() {
                        func(progress);
                    }
                }
            }), cancel_flag_for_download).await;

            // Bug L-08 修复: 下载后检查是否被取消
            if self.is_cancelled().await {
                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::Cancelled,
                    phase_progress: 0.0,
                    total_progress: 0.0,
                    message: "启动已取消".to_string(),
                    details: Some("库文件下载已取消".to_string()),
                });
                return Err("启动已取消".to_string());
            }

            download_result.map_err(|e| format!("下载库文件失败: {}", e))?;

            self.send_progress(LaunchProgress {
                phase: LaunchPhase::DownloadingLibraries,
                phase_progress: 100.0,
                total_progress: 70.0,
                message: "库文件验证完成".to_string(),
                details: Some(format!("共 {} 个库", filtered_libraries.len())),
            });
        }

        // 资源文件检查和下载（总是执行，确保资源完整）
        // Bug L-08 修复: 下载资源前检查取消标志
        if self.is_cancelled().await {
            self.send_progress(LaunchProgress {
                phase: LaunchPhase::Cancelled,
                phase_progress: 0.0,
                total_progress: 0.0,
                message: "启动已取消".to_string(),
                details: Some("在下载资源文件前取消".to_string()),
            });
            return Err("启动已取消".to_string());
        }

        self.send_progress(LaunchProgress {
            phase: LaunchPhase::DownloadingLibraries,
            phase_progress: 0.0,
            total_progress: 70.0,
            message: "正在验证资源文件...".to_string(),
            details: Some("检查资源完整性".to_string()),
        });

        {
            let downloader_ref = launch_downloader.clone();
            let launcher_arc = self.progress_callback.clone();
            let cancel_flag_arc = self.cancel_flag.clone();
            let version_id_for_assets = version_id_for_download.clone();

            let v_json_assets = downloader_ref.get_version_json(&version_id_for_assets).await
                .map_err(|e| format!("获取版本信息失败: {}", e))?;

            // Bug L-08 修复: 取出 cancel_flag 的 Arc 副本传给下载器, 让下载器在各阶段检查取消
            let cancel_flag_for_download: Option<Arc<AtomicBool>> = {
                let cf = self.cancel_flag.read().await;
                cf.clone()
            };

            let download_result = downloader_ref.download_assets_with_cancel(&v_json_assets, Box::new(move |pct, msg| {
                // Bug L-08 修复: 在进度回调中检查取消标志
                let cancelled = if let Ok(cf) = cancel_flag_arc.try_read() {
                    cf.as_ref().map_or(false, |f| f.load(Ordering::SeqCst))
                } else {
                    false
                };
                if !cancelled {
                    let progress = LaunchProgress {
                        phase: LaunchPhase::DownloadingLibraries,
                        phase_progress: pct,
                        total_progress: 70.0 + (pct / 100.0) * 10.0,
                        message: msg.clone(),
                        details: Some(format!("资源: {:.1}%", pct)),
                    };
                    // Bug L-14 修复: 无锁读取进度回调
                    let guard = launcher_arc.load();
                    if let Some(func) = guard.as_ref() {
                        func(progress);
                    }
                }
            }), cancel_flag_for_download, config.verify_integrity).await;

            // Bug L-08 修复: 下载后检查是否被取消
            if self.is_cancelled().await {
                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::Cancelled,
                    phase_progress: 0.0,
                    total_progress: 0.0,
                    message: "启动已取消".to_string(),
                    details: Some("资源文件下载已取消".to_string()),
                });
                return Err("启动已取消".to_string());
            }

            download_result.map_err(|e| format!("下载资源文件失败: {}", e))?;
        }

        self.send_progress(LaunchProgress {
            phase: LaunchPhase::DownloadingLibraries,
            phase_progress: 100.0,
            total_progress: 80.0,
            message: "资源文件验证完成".to_string(),
            details: Some("所有资源已就绪".to_string()),
        });

        // === 解压原生库 DLL/.so/.dylib 到 natives 目录（关键！）
        self.send_progress(LaunchProgress {
            phase: LaunchPhase::PreparingLaunch,
            phase_progress: 50.0,
            total_progress: 82.0,
            message: "正在解压原生库文件...".to_string(),
            details: Some(format!("目标目录: {:?}", natives_dir)),
        });

        let native_count = match Self::extract_natives(&filtered_libraries, &libraries_dir, &natives_dir) {
            Ok(count) => count,
            Err(e) => {
                error!("[L-04] 原生库解压失败, 中止启动: {}", e);
                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::Error,
                    phase_progress: 0.0,
                    total_progress: 0.0,
                    message: "原生库解压失败".to_string(),
                    details: Some(format!(
                        "解压 natives 失败: {}\n\
                         游戏渲染依赖 native 库 (LWJGL), 缺失必然崩溃, 已中止启动。\n\
                         请检查 libraries 目录是否完整或重新下载版本。",
                        e
                    )),
                });
                return Err(format!("原生库解压失败: {}", e));
            }
        };
        info!("原生库文件: 解压 {} 个 DLL/SO/DYLIB 到 {:?}", native_count, natives_dir);
        // L-04: 仅当确实有 native 库声明但未解压出任何文件时告警 (旧版本可能无 native)
        if native_count == 0 && !filtered_libraries.is_empty() {
            let has_native_lib = filtered_libraries.iter().any(|lib| lib.natives.is_some());
            if has_native_lib {
                warn!("[L-04] 未解压出任何 native 文件, 游戏渲染可能失败");
            }
        }

        self.send_progress(LaunchProgress {
            phase: LaunchPhase::PreparingLaunch,
            phase_progress: 100.0,
            total_progress: 80.0,
            message: "正在构建启动参数...".to_string(),
            details: Some(format!("主类: {}", main_class)),
        });

        // 新版 Forge/NeoForge 使用 BootstrapLauncher:
        // 客户端补丁 jar 由 FML 通过 -DlibraryDirectory 自行定位,
        // 原版 jar 不能放进 classpath (否则会与模块化加载的补丁客户端冲突).
        // 但补丁后的客户端 jar (forge-...-client.jar / neoforge-...-client.jar)
        // 必须加入 classpath, 否则 BootstrapLauncher 构建游戏层时找不到 Minecraft 类.
        // 官方启动器与 PCL 在这种情况下同样不会把原版 jar 加入 classpath.
        let is_bootstrap_loader = main_class.to_lowercase().contains("bootstraplauncher");
        if is_bootstrap_loader {
            info!(
                "检测到 BootstrapLauncher 加载器, 原版 JAR 不加入 classpath, 改用补丁客户端: {:?}",
                loader_client_jar
            );
        }
        let (classpath, missing_libs) = self.build_classpath_from_libraries(
            &filtered_libraries,
            &libraries_dir,
            if is_bootstrap_loader {
                loader_client_jar.as_deref()
            } else {
                Some(&version_jar)
            },
        )?;
        let cp_entries: Vec<&str> = classpath.split(if cfg!(windows) { ';' } else { ':' }).collect();
        info!("Classpath 共 {} 个条目, 总长度 {} bytes", cp_entries.len(), classpath.len());

        // L-05 修复: 检查关键库是否缺失, 缺失则中止启动
        if !missing_libs.is_empty() {
            let critical_missing: Vec<&String> = missing_libs.iter()
                .filter(|lib| Self::is_critical_library(lib))
                .collect();
            if !critical_missing.is_empty() {
                error!("[L-05] 关键库缺失, 中止启动: {:?}", critical_missing);
                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::Error,
                    phase_progress: 0.0,
                    total_progress: 0.0,
                    message: "关键库文件缺失".to_string(),
                    details: Some(format!(
                        "缺失的关键库: {:?}\n\
                         这些库是游戏运行所必需的, 缺失会导致 ClassNotFoundException 崩溃。\n\
                         请重新下载版本或检查 libraries 目录完整性。",
                        critical_missing
                    )),
                });
                return Err(format!("关键库缺失: {:?}", critical_missing));
            }
            warn!("[L-05] 非关键库缺失 (已忽略): {:?}", missing_libs);
        }
        info!("Version JAR: {:?} (存在: {}, 大小: {} bytes)",
              version_jar,
              version_jar.exists(),
              version_jar.metadata().map(|m| m.len()).unwrap_or(0));

        // 打印 classpath 中前 10 个和后 5 个条目用于诊断
        for (i, entry) in cp_entries.iter().take(10).enumerate() {
            debug!("  CP[{:02}]: {}", i, entry);
        }
        if cp_entries.len() > 15 {
            debug!("  ... (跳过 {} 个条目) ...", cp_entries.len() - 15);
        }
        for (i, entry) in cp_entries.iter().rev().take(5).rev().enumerate() {
            debug!("  CP[{:02}]: {}", cp_entries.len() - 5 + i, entry);
        }

        let logs_dir = self.base_path.join("logs");
        std::fs::create_dir_all(&logs_dir).ok();

        let timestamp = chrono::Utc::now();
        let log_filename = format!(
            "game_{:04}{:02}{:02}_{:02}{:02}{:02}_{}.log",
            timestamp.year(),
            timestamp.month(),
            timestamp.day(),
            timestamp.hour(),
            timestamp.minute(),
            timestamp.second(),
            config.version_id.replace('.', "_")
        );
        let log_file_path = logs_dir.join(log_filename);

        // 取消检查点：启动游戏进程前（最后的取消机会）
        if self.is_cancelled().await {
            self.send_progress(LaunchProgress {
                phase: LaunchPhase::Cancelled,
                phase_progress: 0.0,
                total_progress: 0.0,
                message: "启动已取消".to_string(),
                details: Some("在启动游戏进程前取消".to_string()),
            });
            return Err("启动已取消".to_string());
        }

        self.send_progress(LaunchProgress {
            phase: LaunchPhase::Launching,
            phase_progress: 0.0,
            total_progress: 85.0,
            message: "正在启动游戏进程...".to_string(),
            details: Some(format!("用户: {}", config.username)),
        });

        let resolved_uuid = Self::resolve_uuid(&config.uuid, &config.username, &config.access_token, &config.user_type);
        let access_token_value = config.access_token.clone().unwrap_or_else(|| "null".to_string());
        let user_type_value = config.user_type.clone().unwrap_or_else(|| "legacy".to_string());
        let version_type_value = json_type.clone().unwrap_or_else(|| "release".to_string());

        let cp_separator = if cfg!(windows) { ";" } else { ":" };

        let mut variables = std::collections::HashMap::new();
        variables.insert("auth_player_name".to_string(), config.username.clone());
        variables.insert("version_name".to_string(), config.version_id.clone());
        variables.insert("game_directory".to_string(), game_data_dir.to_string_lossy().into_owned());
        variables.insert("assets_root".to_string(), assets_dir.to_string_lossy().into_owned());
        variables.insert("assets_index_name".to_string(), asset_index.clone());
        variables.insert("auth_uuid".to_string(), resolved_uuid.clone());
        variables.insert("auth_access_token".to_string(), access_token_value.clone());
        variables.insert("user_type".to_string(), user_type_value.clone());
        variables.insert("version_type".to_string(), version_type_value.clone());
        variables.insert("natives_directory".to_string(), natives_dir.to_string_lossy().into_owned());
        variables.insert("library_directory".to_string(), libraries_dir.to_string_lossy().into_owned());
        variables.insert("classpath_separator".to_string(), cp_separator.to_string());
        variables.insert("classpath".to_string(), classpath.clone());
        variables.insert("launcher_name".to_string(), "minecraft-launcher".to_string());
        variables.insert("launcher_version".to_string(), "2".to_string());
        variables.insert("resolution_width".to_string(), config.width.unwrap_or(854).to_string());
        variables.insert("resolution_height".to_string(), config.height.unwrap_or(480).to_string());

        // ============ 从 version.json 提取 JVM 参数（变量未替换的原始形式） ============
        let jvm_args_from_json_temp: Vec<String> = json_arguments
            .as_ref()
            .and_then(|a| a.jvm.as_ref())
            .map(|args| Self::resolve_argument_values(args))
            .unwrap_or_else(|| {
                vec![
                    "-Djava.library.path=${natives_directory}".to_string(),
                    "-Dminecraft.launcher.brand=${launcher_name}".to_string(),
                    "-Dminecraft.launcher.version=${launcher_version}".to_string(),
                ]
            });
        info!("从 version.json 提取了 {} 个原始 JVM 参数", jvm_args_from_json_temp.len());

        // ============ 新的参数构建逻辑（严格按照官方启动器顺序） ============
        // 顺序：authlib-injector → --add-opens → -Xms/-Xmx → -Djava.library.path → -D其他 → -cp classpath → main_class → game_args
        let mut jvm_args: Vec<String> = Vec::new();

        // 0. authlib-injector 参数 (用于第三方皮肤站账号登录)
        //    -javaagent 必须在所有其他 JVM 参数之前, 确保 authlib 注入生效
        if !config.authlib_injector_args.is_empty() {
            info!(
                "注入 authlib-injector JVM 参数 ({} 个): {:?}",
                config.authlib_injector_args.len(),
                config.authlib_injector_args
            );
            jvm_args.extend(config.authlib_injector_args.clone());
        }

        // 1. 先添加 Java 17+ 模块参数（必须在 classpath 之前）
        if required_java >= 17 {
            let has_add_opens_from_json = jvm_args_from_json_temp.iter().any(|a| a.contains("--add-opens"));
            if !has_add_opens_from_json {
                info!("检测到 Java {}（>=17），自动添加 --add-opens 模块参数", required_java);
                jvm_args.push("--add-opens".to_string());
                jvm_args.push("java.base/java.lang=ALL-UNNAMED".to_string());
                jvm_args.push("--add-opens".to_string());
                jvm_args.push("java.base/java.lang.invoke=ALL-UNNAMED".to_string());
                jvm_args.push("--add-opens".to_string());
                jvm_args.push("java.base/java.util=ALL-UNNAMED".to_string());
                jvm_args.push("--add-opens".to_string());
                jvm_args.push("java.base/java.text=ALL-UNNAMED".to_string());
                jvm_args.push("--add-opens".to_string());
                jvm_args.push("java.desktop/java.awt.font=ALL-UNNAMED".to_string());
                jvm_args.push("--add-opens".to_string());
                jvm_args.push("java.base/sun.nio.ch=ALL-UNNAMED".to_string());
                jvm_args.push("--add-opens".to_string());
                jvm_args.push("java.base/java.nio=ALL-UNNAMED".to_string());
                jvm_args.push("--add-opens".to_string());
                jvm_args.push("java.base/sun.security.util=ALL-UNNAMED".to_string());
            }
        }

        // 2. 添加内存参数
        if config.min_memory_mb > 0 {
            jvm_args.push(format!("-Xms{}M", config.min_memory_mb));
        }
        jvm_args.push(format!("-Xmx{}M", config.max_memory_mb));

        // 3. 从 version.json 解析 JVM 参数（替换 -cp ${classpath}）
        //    注意：从 json 提取的参数中，-cp 和 ${classpath} 将被替换
        let jvm_args_from_json_resolved = jvm_args_from_json_temp
            .iter()
            .map(|s| Self::substitute_variables(s, &variables))
            .collect::<Vec<_>>();

        // 4. 过滤掉 json 中的不兼容参数（Java 17 中被移除的选项）
        let incompatible_opts_list = [
            "--sun-misc-unsafe-memory-access",
            "-XX:+AggressiveOpts",
            "-XX:+UseConcMarkSweepGC",
            "-XX:+UseParNewGC",
            "-XX:+CMSIncrementalMode",
            "-XX:+UseCMSCompactAtFullCollection",
        ];

        for arg in &jvm_args_from_json_resolved {
            // 跳过 -cp 和 classpath 值（我们将显式添加）
            if arg.trim() == "-cp" || arg.trim() == classpath.as_str() {
                continue;
            }
            // 跳过不兼容的选项
            if incompatible_opts_list.iter().any(|opt| arg.trim() == *opt) {
                info!("移除 Java 17+ 不兼容的选项: {}", arg);
                continue;
            }
            jvm_args.push(arg.clone());
        }

        // 5. 添加实验性 GC 参数 unlock（必须在 G1 参数之前）
        // Bug L-09 修复: 移除 MaxGCPauseMillis (标准参数), 仅检查真正实验性的 G1 参数
        let has_experimental = jvm_args.iter().any(|s| {
            s.contains("G1NewSizePercent") || s.contains("G1MaxNewSizePercent") || s.contains("G1HeapRegionSize")
                || s.contains("G1ReservePercent") || s.contains("G1MixedGCLiveThresholdPercent")
                || s.contains("G1MixedGCCountTarget") || s.contains("G1OldCSetRegionThresholdPercent")
                || s.contains("G1HeapWastePercent")
        });

        if has_experimental && required_java >= 17 {
            let has_unlock = jvm_args.iter().any(|s| s.trim() == "-XX:+UnlockExperimentalVMOptions");
            if !has_unlock {
                // 将 unlock 插入到 -Xmx 之后
                let insert_pos = jvm_args.iter().position(|s| s.starts_with("-Xmx")).map(|p| p + 1).unwrap_or(2);
                jvm_args.insert(insert_pos, "-XX:+UnlockExperimentalVMOptions".to_string());
                info!("添加 -XX:+UnlockExperimentalVMOptions 以启用实验性 GC 参数");
            }
        }

        // 6. 确保 -Djava.library.path 存在
        let lib_path_arg = format!("-Djava.library.path={}", natives_dir.to_string_lossy());
        if !jvm_args.iter().any(|a| a.starts_with("-Djava.library.path")) {
            jvm_args.push(lib_path_arg);
        }

        // 7. 用户自定义 JVM 参数
        jvm_args.extend(config.custom_jvm_args.clone());

        // 8. 关键：显式添加 -cp classpath（确保在 main_class 之前）
        jvm_args.push("-cp".to_string());
        jvm_args.push(classpath.clone());

        // 9. 添加主类名
        jvm_args.push(main_class.clone());

        info!("JVM 参数构建完成（共 {} 个参数）", jvm_args.len());

        // ============ 游戏参数构建 ============
        let mut game_args: Vec<String> = Vec::new();

        if let Some(args) = json_arguments.as_ref().and_then(|a| a.game.as_ref()) {
            let resolved = Self::resolve_argument_values(args);
            for s in &resolved {
                game_args.push(Self::substitute_variables(s, &variables));
            }
            info!("使用 arguments.game ({} 个参数)", game_args.len());
        } else if let Some(mc_args_str) = &json_mc_args {
            let split = Self::split_minecraft_arguments(mc_args_str);
            for s in &split {
                game_args.push(Self::substitute_variables(s, &variables));
            }
            info!("使用 minecraftArguments ({} 个参数)", game_args.len());
        } else {
            game_args.push("--username".to_string());
            game_args.push(config.username.clone());
            game_args.push("--version".to_string());
            game_args.push(config.version_id.clone());
            game_args.push("--gameDir".to_string());
            game_args.push(
                variables.get("game_directory")
                    .cloned()
                    .unwrap_or_else(|| game_data_dir.to_string_lossy().into_owned())
            );
            game_args.push("--assetsDir".to_string());
            game_args.push(
                variables.get("assets_root")
                    .cloned()
                    .unwrap_or_else(|| assets_dir.to_string_lossy().into_owned())
            );
            game_args.push("--assetIndex".to_string());
            game_args.push(asset_index.clone());
            game_args.push("--uuid".to_string());
            game_args.push(resolved_uuid.clone());
            game_args.push("--accessToken".to_string());
            game_args.push(access_token_value.clone());
            game_args.push("--userType".to_string());
            game_args.push(user_type_value.clone());
            game_args.push("--versionType".to_string());
            game_args.push("release".to_string());
            info!("使用默认游戏参数");
        }

        if config.fullscreen {
            game_args.push("--fullscreen".to_string());
        }
        if let Some(w) = config.width {
            game_args.push("--width".to_string());
            game_args.push(w.to_string());
        }
        if let Some(h) = config.height {
            game_args.push("--height".to_string());
            game_args.push(h.to_string());
        }
        if let Some(addr) = &config.server_address {
            game_args.push("--server".to_string());
            game_args.push(addr.clone());
        }
        if let Some(port) = config.server_port {
            game_args.push("--port".to_string());
            game_args.push(port.to_string());
        }

        game_args.extend(config.custom_game_args.clone());

        // ============ 参数清洗：移除无效参数 ============
        // 1. 移除空字符串和纯空白参数（会导致 "Could not create the Java Virtual Machine"）
        jvm_args.retain(|s| !s.trim().is_empty());
        game_args.retain(|s| !s.trim().is_empty());
        
        // 2. 移除 Java 17+ 不支持的过时 JVM 选项
        let incompatible_opts = [
            "--sun-misc-unsafe-memory-access",
            "-XX:+AggressiveOpts",     // Java 9+ 已移除
            "-XX:+UseConcMarkSweepGC", // Java 14 已移除 CMS
            "-XX:+UseParNewGC",        // Java 14 已移除
            "-XX:+CMSIncrementalMode", // Java 14 已移除
            "-XX:+CMSParallelRemarkEnabled",
            "-XX:+PrintGCDetails",     // 改用 -Xlog:gc*
            "-XX:+PrintGCDateStamps",
            "-XX:+PrintGCTimeStamps",
            "-XX:+TraceClassLoading",
            "-XX:+TraceClassLoadingAfterClassload",
            "-XX:+TraceClassUnloading",
            "-XX:+UnlockCommercialFeatures", // 商业功能（非开源）
        ];
        
        let incompatible_prefixes = [
            "-XX:+UseCMS",
        ];
        
        let before_count = jvm_args.len();
        jvm_args.retain(|s| {
            for opt in &incompatible_opts {
                if s == *opt || s.starts_with(&format!("{}=", opt)) {
                    info!("移除 Java 17+ 不兼容的选项: {}", s);
                    return false;
                }
            }
            for prefix in &incompatible_prefixes {
                if s.starts_with(prefix) {
                    info!("移除 Java 17+ 不兼容的选项: {}", s);
                    return false;
                }
            }
            true
        });
        
        if jvm_args.len() < before_count {
            info!("移除了 {} 个不兼容的 JVM 选项（适配 Java {}）", before_count - jvm_args.len(), required_java);
        }
        
        // 3. 检测实验性参数并自动添加 UnlockExperimentalVMOptions
        // Bug L-09 修复(方案B): 从实验性参数列表中移除标准 GC 调优参数.
        // MaxGCPauseMillis, UseLargePages, AlwaysPreTouch, ParallelGCThreads,
        // ConcGCThreads, InitiatingHeapOccupancyPercent 等是标准 JVM 参数,
        // 不需要 UnlockExperimentalVMOptions. 仅保留 G1 相关的真正实验性参数.
        let experimental_opts = [
            "-XX:G1NewSizePercent",
            "-XX:G1MaxNewSizePercent",
            "-XX:G1HeapRegionSize",
            "-XX:G1ReservePercent",
            "-XX:G1MixedGCLiveThresholdPercent",
            "-XX:G1MixedGCCountTarget",
            "-XX:G1OldCSetRegionThresholdPercent",
            "-XX:G1HeapWastePercent",
            "-XX:+UseLargePagesInMetaspace",
            // 以下参数为标准 JVM 参数, 不应标记为实验性:
            // -XX:MaxGCPauseMillis (标准 G1 调优参数)
            // -XX:+UseLargePages (标准内存管理参数)
            // -XX:+AlwaysPreTouch (标准内存预触参数)
            // -XX:ParallelGCThreads (标准 GC 线程配置)
            // -XX:ConcGCThreads (标准并发 GC 线程配置)
            // -XX:InitiatingHeapOccupancyPercent (标准 GC 触发阈值)
        ];
        
        let has_experimental = jvm_args.iter().any(|s| {
            experimental_opts.iter().any(|opt| s.starts_with(opt))
        });
        
        if has_experimental {
            // 检查是否已经有 unlock 选项
            let has_unlock = jvm_args.iter().any(|s| s.trim() == "-XX:+UnlockExperimentalVMOptions");
            if !has_unlock {
                // 将 unlock 选项插入到所有实验性参数之前（第一个位置之后）
                jvm_args.insert(2, "-XX:+UnlockExperimentalVMOptions".to_string());
                info!("自动添加 -XX:+UnlockExperimentalVMOptions 以启用实验性 GC 参数");
            } else {
                // 确保 unlock 选项在实验性参数之前
                let unlock_idx = jvm_args.iter().position(|s| s.trim() == "-XX:+UnlockExperimentalVMOptions");
                if let Some(idx) = unlock_idx {
                    let has_before = jvm_args[0..idx].iter().any(|s| {
                        experimental_opts.iter().any(|opt| s.starts_with(opt))
                    });
                    if has_before {
                        // 有实验性参数在 unlock 之前，需要把 unlock 移到最前面
                        let removed = jvm_args.remove(idx);
                        jvm_args.insert(2, removed);
                        info!("将 -XX:+UnlockExperimentalVMOptions 移到实验性参数之前");
                    }
                }
            }
        }

        let mut all_args: Vec<String> = Vec::new();
        all_args.extend(jvm_args.clone());
        all_args.extend(game_args.clone());

        let cp_count = classpath.matches(if cfg!(windows) { ';' } else { ':' }).count() + 1;
        info!("Java 路径: {:?}", javaw_path);
        info!(
            "安装目录: {:?}, 游戏数据目录: {:?} (版本隔离: {})",
            game_dir, game_data_dir, config.isolated
        );
        info!("Natives 目录: {:?} (存在: {})", natives_dir, natives_dir.exists());
        info!("主类: {}", main_class);
        if config.min_memory_mb > 0 {
            info!(
                "内存: -Xms{}M -Xmx{}M",
                config.min_memory_mb, config.max_memory_mb
            );
        } else {
            info!("内存: 堆下限跟随系统默认 -Xmx{}M", config.max_memory_mb);
        }
        info!("Classpath 长度: {} bytes / {} 个条目", classpath.len(), cp_count);

        // 详细记录 JVM 参数（用于诊断）
        for (i, arg) in jvm_args.iter().enumerate() {
            if arg.trim() == "-cp" {
                info!("JVM[{:02}]: -cp (<classpath, {} bytes>)", i, classpath.len());
                continue;
            }
            if arg.starts_with("-Djava.library.path") {
                info!("JVM[{:02}]: -Djava.library.path=<natives dir>", i);
                continue;
            }
            if arg.len() > 200 {
                info!("JVM[{:02}]: {}...({} chars)", i, &arg[..200], arg.len());
            } else {
                info!("JVM[{:02}]: {}", i, arg);
            }
        }
        const SENSITIVE_GAME_ARGS: &[&str] = &[
            "--accessToken",
            "--clientId",
            "--xuid",
            "--session",
            "--refreshToken",
            "--authSession",
        ];
        let mut redact_next = false;
        for (i, arg) in game_args.iter().enumerate() {
            if redact_next {
                debug!("Game[{:02}]: <redacted>", i);
                redact_next = false;
                continue;
            }
            if SENSITIVE_GAME_ARGS.contains(&arg.as_str()) {
                debug!("Game[{:02}]: {} <redacted>", i, arg);
                redact_next = true;
                continue;
            }
            if let Some((key, _)) = arg.split_once('=') {
                if SENSITIVE_GAME_ARGS.contains(&key) {
                    debug!("Game[{:02}]: {}=<redacted>", i, key);
                    continue;
                }
            }
            debug!("Game[{:02}]: {}", i, arg);
        }
        info!("总启动参数: JVM {} 个, 游戏 {} 个", jvm_args.len(), game_args.len());

        // 检查 natives 目录中的内容
        if let Ok(entries) = std::fs::read_dir(&natives_dir) {
            let files: Vec<_> = entries.filter_map(|e| e.ok()).collect();
            let names: Vec<_> = files.iter().filter_map(|e| {
                let p = e.path();
                let fname = p.file_name()?.to_string_lossy().into_owned();
                if fname.ends_with(".dll") || fname.ends_with(".so") || fname.ends_with(".dylib") {
                    Some(fname)
                } else {
                    None
                }
            }).collect();
            if names.is_empty() {
                warn!("⚠ Natives 目录中未找到任何 .dll/.so/.dylib 文件 —— 游戏渲染可能失败！");
            } else {
                info!("✓ Natives 目录中发现 {} 个原生库文件: {:?}", names.len(), names);
            }
        } else {
            warn!("⚠ 无法读取 natives 目录: {:?}", natives_dir);
        }

        // ============ 启动前详细诊断 ============
        info!("=== 启动 Minecraft {} ===", config.version_id);

        // 1. 检查 Java 版本
        // Bug L-03 修复: 从 version.json 读取 javaVersion 要求，与实际 Java 版本比较
        // 如果 Java 版本低于要求，给出警告或阻止启动
        let actual_java_version = {
            let java_check = std::process::Command::new(&javaw_path)
                .arg("-version")
                .output();
            match java_check {
                Ok(output) => {
                    let version_str = String::from_utf8_lossy(&output.stderr);
                    info!("Java 版本信息:\n{}", &version_str.lines().take(3).collect::<Vec<_>>().join("\n"));
                    Self::parse_java_major_version(&version_str)
                }
                Err(e) => {
                    warn!("无法获取 Java 版本: {}", e);
                    None
                }
            }
        };

        if let Some(actual_ver) = actual_java_version {
            if actual_ver < required_java {
                error!("⚠ Java 版本不兼容: 实际 Java {} < 要求 Java {}", actual_ver, required_java);
                error!("  version.json 要求: Java {}", required_java);
                error!("  当前 Java 路径: {:?}", javaw_path);
                error!("  这可能导致 UnsupportedClassVersionError 或游戏崩溃");

                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::Error,
                    phase_progress: 0.0,
                    total_progress: 0.0,
                    message: "Java 版本过低".to_string(),
                    details: Some(format!(
                        "Minecraft {} 需要 Java {} 或更高版本。\n\
                         当前 Java 版本: {}\n\
                         Java 路径: {:?}\n\
                         请让启动器自动下载 Java {}，或在设置中指定正确的 Java 路径。",
                        config.version_id, required_java, actual_ver, javaw_path, required_java
                    )),
                });

                return Err(format!(
                    "Java 版本过低！Minecraft {} 需要 Java {} 或更高版本。\n\
                     当前 Java 版本: {} (路径: {:?})\n\
                     请让启动器自动下载 Java {}，或在设置中指定正确的 Java 路径。",
                    config.version_id, required_java, actual_ver, javaw_path, required_java
                ));
            } else {
                info!("✓ Java 版本检查通过: 实际 Java {} >= 要求 Java {}", actual_ver, required_java);
            }
        } else {
            warn!("无法确定实际 Java 版本，跳过版本检查");
        }

        // 2. 检查 Version JAR
        info!("主类: {}", main_class);
        if version_jar.exists() {
            let size = version_jar.metadata().map(|m| m.len()).unwrap_or(0);
            info!("Version JAR: {:?} (大小: {} bytes / {:.1} MB)", version_jar, size, size as f64 / 1048576.0);
        } else {
            error!("⚠ Version JAR 不存在: {:?}", version_jar);
        }

        // 3. 验证 classpath 完整性
        let cp_entries: Vec<&str> = classpath.split(if cfg!(windows) { ';' } else { ':' }).collect();
        info!("Classpath 总条目数: {}", cp_entries.len());
        let mut missing_cp = 0;
        let mut mc_core_size = 0u64;
        let mut mc_core_entry: Option<String> = None;

        for (idx, entry) in cp_entries.iter().enumerate() {
            let p = std::path::Path::new(entry);
            if !p.exists() {
                missing_cp += 1;
                warn!("  CP[{}] [缺失] {}", idx, entry);
            } else if let Ok(meta) = p.metadata() {
                let entry_lower = entry.to_lowercase();
                // 标记核心 jar（通过名称或大小判断）
                if entry_lower.contains(format!("{}.jar", config.version_id).as_str()) ||
                   entry_lower.contains("client.jar") ||
                   entry_lower.contains("net.minecraft") ||
                   (meta.len() > 5_000_000 && entry_lower.contains("libraries")) {
                    mc_core_size = meta.len();
                    mc_core_entry = Some(entry.to_string());
                    info!("  CP[{}] [✓ 核心] {} ({:.1} MB)", idx, entry, meta.len() as f64 / 1048576.0);
                }
            }
        }

        // 如果没有找到大于 5MB 的 jar，可能是 core jar 不在 classpath 中
        // (BootstrapLauncher 加载器版本的原版 jar 本来就不在 classpath, 属于正常情况)
        if mc_core_entry.is_none() && !is_bootstrap_loader {
            // 检查是否 version_jar 是最大的条目
            if version_jar.exists() {
                let size = version_jar.metadata().map(|m| m.len()).unwrap_or(0);
                if size > 5_000_000 {
                    // Version jar 存在且足够大，但可能不在 classpath 中
                    let vj_str = version_jar.to_string_lossy().to_string();
                    if !classpath.contains(&vj_str) {
                        warn!("⚠ version_jar 不在 classpath 中！自动添加...");
                        // 自动添加
                    }
                }
            }
        }

        if missing_cp > 0 {
            warn!("⚠ classpath 中发现 {} 个缺失的 jar 文件！", missing_cp);
        }

        // 4. 检查参数是否有空字符串
        let empty_count = all_args.iter().filter(|s| s.is_empty()).count();
        if empty_count > 0 {
            error!("⚠ 发现 {} 个空字符串参数！这会导致 JVM 启动失败！", empty_count);
        }

        // 5. 用 Java 测试 class file 版本（最关键的兼容性检查！）
        // 这可以检测：UnsupportedClassVersionError、主类不存在、classpath 无效等问题
        // 注意：不传任何游戏参数给主类，只验证 Java 能否加载主类
        //
        // Bug 修复: 原实现用 `.output()` 同步阻塞等待 Java 进程完成。
        // 对于老版本 Minecraft (1.0-1.5), 主类 `net.minecraft.client.Minecraft` 的
        // main 方法会初始化 LWJGL 显示并启动游戏循环, 不会立即退出, 导致:
        // 1. 验证步骤同步阻塞, 前端一直显示"正在启动游戏进程..."
        // 2. 弹出白色游戏窗口 (LWJGL Display 创建后无内容)
        // 3. 用户必须手动关闭窗口才能继续
        //
        // 新实现: spawn + try_wait 轮询 + 超时 kill
        // - 给验证进程 8 秒时间
        // - 如果 main 方法快速失败 (如 UnsupportedClassVersionError), 立即检测到错误
        // - 如果 main 方法启动游戏 (老版本), 8 秒后超时 kill, 继续启动流程
        // - 轮询期间检查取消信号, 用户取消时立即 kill 验证进程
        // 模组加载器版本会真正开始加载游戏 (必要时甚至创建游戏窗口),
        // 用主类空参数再启动一次"验证进程"会导致:
        // 1. 弹出游戏窗口后被超时 kill, 用户看到"闪退";
        // 2. 验证进程与正式进程同时读写同一个游戏目录, 可能损坏加载器缓存.
        // 因此加载器版本跳过该步骤, Java 版本/JAR/classpath 检查已经足够.
        info!("正在用 Java 验证 class file 版本和主类加载...");
        let mut verify_child: Option<std::process::Child> = if is_loader_version {
            info!("模组加载器版本: 跳过主类验证进程, 避免弹出并被关闭的游戏窗口");
            None
        } else {
            match std::process::Command::new(&javaw_path)
                .current_dir(&game_data_dir)
                .arg("-cp")
                .arg(&classpath)
                .arg(&main_class)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
            {
                Ok(c) => Some(c),
                Err(e) => {
                    warn!("⚠ 无法运行 class file 测试 (Java 路径可能无效): {}", e);
                    None
                }
            }
        };

        // 轮询等待验证进程退出, 最多 8 秒
        let mut verify_status: Option<std::process::ExitStatus> = None;

        if let Some(ref mut child) = verify_child {
            let verify_start = std::time::Instant::now();
            let verify_timeout = std::time::Duration::from_secs(8);
            let poll_interval = std::time::Duration::from_millis(100);

            loop {
                // 检查取消信号
                let cancelled = {
                    let cf = self.cancel_flag.read().await;
                    if let Some(ref flag) = *cf {
                        flag.load(std::sync::atomic::Ordering::SeqCst)
                    } else {
                        false
                    }
                };
                if cancelled {
                    info!("验证步骤被取消, kill 验证进程");
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("游戏启动已取消".to_string());
                }

                match child.try_wait() {
                    Ok(Some(status)) => {
                        verify_status = Some(status);
                        break;
                    }
                    Ok(None) => {
                        if verify_start.elapsed() >= verify_timeout {
                            info!("验证进程 {} 秒未退出 (老版本 MC 主类可能启动了游戏), kill 并继续",
                                verify_timeout.as_secs());
                            let _ = child.kill();
                            let _ = child.wait();
                            break;
                        }
                        std::thread::sleep(poll_interval);
                    }
                    Err(e) => {
                        warn!("⚠ 验证进程 try_wait 失败: {}", e);
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                }
            }
        }

        // 读取验证进程的输出 (如果已退出)
        let mut verify_stdout = String::new();
        let mut verify_stderr = String::new();
        if let Some(ref mut child) = verify_child {
            if let Some(mut stdout) = child.stdout.take() {
                use std::io::Read;
                let _ = stdout.read_to_string(&mut verify_stdout);
            }
            if let Some(mut stderr) = child.stderr.take() {
                use std::io::Read;
                let _ = stderr.read_to_string(&mut verify_stderr);
            }
        }

        // 分析验证结果 (仅在进程正常退出时分析)
        if let Some(status) = verify_status {
            let stderr_lower = verify_stderr.to_lowercase();

            // 检测 UnsupportedClassVersionError（最常见的 Java 版本不兼容问题）
            if stderr_lower.contains("unsupportedclassversion") ||
               stderr_lower.contains("class file version") {
                error!("⚠ ⚠ ⚠ CLASS FILE 版本不兼容！Java 版本过低！");
                error!("  JAR 文件是用更新的 Java 编译的（class file version >= 69）");
                error!("  你需要使用 Java {} 或更高版本来启动 Minecraft {}", required_java, config.version_id);
                error!("  当前 Java 路径: {:?}", javaw_path);
                error!("  完整错误: {}", verify_stderr.trim());
                return Err(format!(
                    "Java 版本过低！Minecraft {} 需要 Java {} 或更高版本。\n\
                    当前 Java 无法识别 JAR 文件的 class file 版本。\n\
                    请让启动器自动下载 Java {}，或在设置中指定正确的 Java 路径。\n\
                    原始错误: {}",
                    config.version_id, required_java, required_java, verify_stderr.trim()
                ));
            }

            // 检测 ClassNotFoundException
            if stderr_lower.contains("classnotfound") || stderr_lower.contains("找不到或无法加载主类") {
                error!("⚠ ⚠ ⚠ 找不到主类 {}！", main_class);
                error!("  这可能意味着:");
                error!("    1. classpath 中缺少 Minecraft 核心 JAR");
                error!("    2. 版本 JAR 已损坏或不完整");
                error!("    3. JAR 文件不是为这个版本构建的");
                error!("  Java 路径: {:?}", javaw_path);
                error!("  完整错误: {}", verify_stderr.trim());

                error!("  Classpath 详情（共 {} 个条目）:", cp_entries.len());
                for (i, entry) in cp_entries.iter().enumerate() {
                    let p = std::path::Path::new(entry);
                    let exists = p.exists();
                    let size = if exists { p.metadata().map(|m| m.len()).unwrap_or(0) } else { 0 };
                    if !exists {
                        error!("    [{}] [缺失] {}", i, entry);
                    } else if size > 5_000_000 {
                        error!("    [{}] [✓ 核心 {:.1}MB] {}", i, size as f64 / 1048576.0, entry);
                    } else {
                        info!("    [{}] [✓ {:.1}KB] {}", i, size as f64 / 1024.0, entry);
                    }
                }

                return Err(format!(
                    "找不到主类 {}！\n\
                    Classpath 中可能缺少 Minecraft 核心 JAR 或版本 JAR 已损坏。\n\
                    请检查版本 {} 是否完整下载。\n\
                    Classpath 共 {} 个条目，详见日志。\n\
                    原始错误: {}",
                    main_class, config.version_id, cp_entries.len(), verify_stderr.trim()
                ));
            } else if status.success() || !verify_stdout.trim().is_empty() {
                info!("✓ class file 版本兼容测试通过（exit: {})", status);
                if !verify_stdout.trim().is_empty() {
                    info!("  stdout: {}", verify_stdout.trim().lines().next().unwrap_or(""));
                }
            } else {
                warn!("  class file 测试结果（exit: {})", status);
                if !verify_stderr.trim().is_empty() {
                    let first_line = verify_stderr.trim().lines().next().unwrap_or("");
                    if first_line.len() > 10 {
                        info!("  stderr: {}", first_line);
                    }
                }
            }
        } else if verify_child.is_some() {
            // 进程被超时 kill (老版本 MC main 方法启动了游戏)
            info!("✓ 验证进程被超时终止 (老版本 MC 行为正常), 继续启动流程");
            let stderr_lower = verify_stderr.to_lowercase();
            if stderr_lower.contains("unsupportedclassversion") ||
               stderr_lower.contains("class file version") {
                error!("⚠ 验证进程输出包含 UnsupportedClassVersionError!");
                return Err(format!(
                    "Java 版本过低！Minecraft {} 需要 Java {} 或更高版本。\n\
                    原始错误: {}",
                    config.version_id, required_java, verify_stderr.trim()
                ));
            }
        } else {
            // spawn 失败, 跳过验证
            info!("⚠ 跳过 class file 验证 (无法启动验证进程)");
        }

        let log_file = std::fs::File::create(&log_file_path)
            .map_err(|e| format!("创建日志文件失败: {}", e))?;

        info!("游戏日志: {:?}", log_file_path);

        let mut command = std::process::Command::new(&javaw_path);
        command.current_dir(&game_data_dir);
        // javaw 本身无控制台; 若回退到 java.exe 则必须显式隐藏控制台窗口
        crate::utils::hide_console_window(&mut command);

        if let Some(java_home) = javaw_path.parent().and_then(|p| p.parent()) {
            command.env("JAVA_HOME", java_home);
        }

        // ============ @argfile 策略：超过长度阈值则写入文件 ============
        // Windows 命令行限制：32767 字符（约 32KB）
        // 超过此限制会导致 "Could not create the Java Virtual Machine" 错误
        // 重要：Rust 的 std::process::Command 在 Windows 上不能正确传递 Java 的 @file 语法
        // Java 启动器需要直接接收 "@filepath" 形式，但 Rust 会用引号包裹带特殊字符的参数
        // 导致 Java 把 "@filepath" 当作字面字符串，classpath 无法加载
        // 因此只有当总长度真正接近 Windows 32KB 限制时才使用 argfile（通过 cmd.exe 包装）
        const CMDLINE_LIMIT: usize = 30000; // 接近 32KB 但留余量
        // Bug L-10 修复: 命令行长度计算包含程序路径 + 所有参数间的空格分隔符 + 引号开销
        // Windows 命令行限制为 32,767 个 UTF-16 码元
        // 总长度 = 程序路径长度 + 分隔符数(=参数数, 程序与每对参数间各1个) + 所有参数长度 + 引号开销
        let program_str = javaw_path.to_string_lossy();
        let program_len = program_str.encode_utf16().count();
        let args_len: usize = all_args.iter().map(|s| s.encode_utf16().count()).sum();
        // 分隔符: 程序与第一个参数之间1个, 参数之间 all_args.len()-1 个, 共 all_args.len() 个
        let separator_count = all_args.len();
        // 含空格的程序路径在 Windows 上会被引号包裹, 预留 2 字符余量
        let quote_overhead = if program_str.contains(' ') { 2 } else { 0 };
        let total_arg_len = program_len + args_len + separator_count + quote_overhead;
        info!("命令行总长度: {} UTF-16 码元 (程序: {} + 参数: {} + 分隔符: {} + 引号: {}), Java.exe 存在: {}",
              total_arg_len, program_len, args_len, separator_count, quote_overhead, javaw_path.exists());

        let use_argfile = total_arg_len > CMDLINE_LIMIT;
        let mut argfile_to_cleanup: Option<std::path::PathBuf> = None;
        let legacy_argfile = game_dir.join("launcher_args.txt");
        if legacy_argfile.is_file() {
            let _ = std::fs::remove_file(&legacy_argfile);
        }

        if use_argfile {
            // 创建 argfile，将所有参数写入
            // Bug L-11 修复(方案B): 遵循 Java argfile 规范的正确转义.
            // 反斜杠仅在后面跟着 " 或 \ 时才需要转义, 避免损坏 Windows 路径.
            // 参考 Java 官方文档的 @argfile 格式规范.
            let argfile_path = std::env::temp_dir().join(format!(
                "zty-launch-{}.args.txt",
                uuid::Uuid::new_v4().simple()
            ));
            let file_content = format_argfile_content(&all_args);
            let write_result = (|| -> std::io::Result<()> {
                use std::io::Write;
                let mut opts = std::fs::OpenOptions::new();
                opts.write(true).create_new(true);
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    opts.custom_flags(0x80);
                }
                let mut f = opts.open(&argfile_path)?;
                f.write_all(file_content.as_bytes())?;
                f.flush()
            })();
            match write_result {
                Ok(()) => {
                    info!("使用 @argfile 方式启动（参数过长）");
                    // 使用绝对路径的 @file 引用
                    let argfile_str = argfile_path.to_string_lossy().into_owned();
                    command.arg(format!("@{}", argfile_str));
                    argfile_to_cleanup = Some(argfile_path);
                }
                Err(e) => {
                    warn!("写入 argfile 失败: {}，回退到直接传递参数", e);
                    let _ = std::fs::remove_file(&argfile_path);
                    command.args(&all_args);
                }
            }
        } else {
            info!("使用直接参数方式启动（{} bytes，未超限制）", total_arg_len);
            command.args(&all_args);
        }

        command.stdout(std::process::Stdio::from(
            log_file.try_clone().map_err(|e| e.to_string())?,
        ));
        command.stderr(std::process::Stdio::from(log_file));

        let mut child = match command.spawn() {
            Ok(c) => {
                if let Some(path) = argfile_to_cleanup.take() {
                    tokio::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                        let _ = std::fs::remove_file(&path);
                    });
                }
                c
            }
            Err(e) => {
                if let Some(path) = argfile_to_cleanup.take() {
                    let _ = std::fs::remove_file(&path);
                }
                error!("启动游戏失败: {} (OS错误: {})", e, e.kind());
                error!("  Java 路径: {:?} (存在: {})", javaw_path, javaw_path.exists());
                error!("  工作目录: {:?} (存在: {})", game_data_dir, game_data_dir.exists());
                error!("  参数数量: {} 个, 总长度: {} bytes", all_args.len(), total_arg_len);
                error!("  启动方式: {}", if use_argfile { "@argfile" } else { "直接传递" });
                if total_arg_len > 30000 {
                    error!("  ⚠ 命令行参数超过 Windows 32KB 限制！");
                }
                return Err(format!("启动游戏失败: {} (请检查日志获取详细信息)", e));
            }
        };
        let pid = child.id();

        // ============ 等待游戏窗口出现（最多4分钟） ============
        info!("游戏进程已启动: PID={}", pid);

        // 等待窗口期间也响应取消, 避免取消后仍占用启动名额直到 240 秒超时
        let cancel_for_window: Option<Arc<AtomicBool>> = {
            let cf = self.cancel_flag.read().await;
            cf.clone()
        };
        let window_result = wait_for_game_window(
            &mut child,
            240,  // 4分钟超时
            500,  // 每500ms检测一次
            cancel_for_window.clone(),
            |progress| {
                // 使用闭包方式调用，因为 launch_game 是 async 函数
                let _ = self.send_progress(progress);
            }
        ).await;

        match window_result {
            Ok(true) => {
                // 窗口已出现, 但加载器版本 (Forge/NeoForge/Fabric) 可能因模组问题
                // 在窗口出现后数秒内崩溃并关闭. 短暂观察进程是否存活,
                // 避免先报"启动完成"再出现窗口闪退且没有任何提示.
                info!("游戏窗口已出现: PID={}, 观察进程稳定性...", pid);
                let mut early_exit: Option<std::process::ExitStatus> = None;
                for _ in 0..8 {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    if let Some(flag) = &cancel_for_window {
                        if flag.load(Ordering::SeqCst) {
                            warn!("窗口已出现但用户取消启动, 终止游戏进程 PID={}", pid);
                            let _ = child.kill();
                            let _ = child.wait();
                            self.send_progress(LaunchProgress {
                                phase: LaunchPhase::Cancelled,
                                phase_progress: 0.0,
                                total_progress: 0.0,
                                message: "启动已取消".to_string(),
                                details: Some("游戏进程已被终止".to_string()),
                            });
                            return Err("启动已取消".to_string());
                        }
                    }
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            early_exit = Some(status);
                            break;
                        }
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }

                if let Some(status) = early_exit {
                    error!("游戏在窗口出现后立即退出: {}", status);
                    let _ = child.wait();

                    let mut log_tail = String::new();
                    for attempt in 0..4 {
                        log_tail = Self::read_log_tail(&log_file_path, 30);
                        if !log_tail.is_empty() {
                            break;
                        }
                        if attempt < 3 {
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        }
                    }
                    // 只返回面向用户的原因, 原始日志交给前端"查看日志"按钮
                    let reason = Self::crash_reason(&log_tail).unwrap_or_else(|| {
                        format!(
                            "游戏进程在窗口出现后立即退出（{}），日志中没有匹配到已知的崩溃特征。\n\
                             建议：点击「查看日志」查看完整游戏日志，重点排查最近安装或更新的模组。",
                            status
                        )
                    });

                    self.send_progress(LaunchProgress {
                        phase: LaunchPhase::Error,
                        phase_progress: 0.0,
                        total_progress: 0.0,
                        message: "游戏闪退".to_string(),
                        details: Some(format!("日志文件：{}", log_file_path.display())),
                    });

                    return Err(format!("游戏闪退：{}", reason));
                }
            }
            Ok(false) => {
                // 超时：杀死进程并返回错误
                error!("游戏窗口在4分钟内未出现，判定启动失败");
                let _ = child.kill();
                let _ = child.wait();

                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::Error,
                    phase_progress: 0.0,
                    total_progress: 0.0,
                    message: "游戏启动超时".to_string(),
                    details: Some("等待4分钟后游戏窗口仍未出现，请检查是否游戏崩溃或配置有问题".to_string()),
                });

                return Err("游戏启动超时：窗口未能在4分钟内出现".to_string());
            }
            Err(e) if e == "启动已取消" => {
                // 用户在等待窗口期间取消启动: 立即终止游戏进程并返回,
                // 让外部命令及时清理启动状态, 不必等到 240 秒超时.
                warn!("等待游戏窗口期间用户取消启动, 终止游戏进程 PID={}", pid);
                let _ = child.kill();
                let _ = child.wait();

                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::Cancelled,
                    phase_progress: 0.0,
                    total_progress: 0.0,
                    message: "启动已取消".to_string(),
                    details: Some("游戏进程已被终止".to_string()),
                });

                return Err("启动已取消".to_string());
            }
            Err(e) => {
                // 游戏进程在窗口出现前已退出
                error!("游戏进程在窗口出现前退出: {}", e);
                let _ = child.kill();
                let _ = child.wait();

                // 读取游戏日志最后几行，获取真实错误
                // 进程刚退出时日志可能尚未完全落盘, 短暂重试避免误判为空
                let mut log_tail = String::new();
                for attempt in 0..4 {
                    log_tail = Self::read_log_tail(&log_file_path, 30);
                    if !log_tail.is_empty() {
                        break;
                    }
                    if attempt < 3 {
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    }
                }
                // 只返回面向用户的原因, 原始日志交给前端"查看日志"按钮
                let reason = Self::crash_reason(&log_tail).unwrap_or_else(|| {
                    format!(
                        "游戏进程在显示窗口前就退出了（{}），日志中没有匹配到已知的崩溃特征。\n\
                         建议：点击「查看日志」查看完整游戏日志，重点排查最近安装或更新的模组。",
                        e
                    )
                });

                self.send_progress(LaunchProgress {
                    phase: LaunchPhase::Error,
                    phase_progress: 0.0,
                    total_progress: 0.0,
                    message: "游戏启动失败".to_string(),
                    details: Some(format!("日志文件：{}", log_file_path.display())),
                });

                return Err(format!("游戏启动失败：{}", reason));
            }
        }

        // 窗口已出现，游戏启动成功
        self.send_progress(LaunchProgress {
            phase: LaunchPhase::Completed,
            phase_progress: 100.0,
            total_progress: 100.0,
            message: "游戏启动成功！".to_string(),
            details: Some(format!("PID: {}, 窗口已出现", pid)),
        });

        info!("游戏启动成功: PID={}, Java={}", pid, javaw_path.display());

        // L-15 修复: 启动 reaper 任务回收子进程退出状态, 避免 Unix 僵尸进程.
        // child 所有权转移到后台任务, 调用 wait() 阻塞等待退出.
        let reaper_log_path = log_file_path.clone();
        tokio::spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                child.wait()
            }).await;
            match result {
                Ok(Ok(status)) => {
                    if status.success() {
                        info!("[L-15] 游戏进程正常退出, status={}", status);
                    } else {
                        warn!("[L-15] 游戏进程异常退出, status={}", status);
                        let tail = Self::read_log_tail(&reaper_log_path, 30);
                        if !tail.is_empty() {
                            warn!("游戏日志最后30行:\n{}", tail);
                        }
                    }
                }
                Ok(Err(e)) => warn!("[L-15] 等待游戏进程退出失败: {}", e),
                Err(e) => warn!("[L-15] reaper 任务 join 失败: {}", e),
            }
        });

        Ok(GameLaunchResult {
            success: true,
            pid: Some(pid),
            java_path: javaw_path.to_string_lossy().into_owned(),
            java_version: required_java,
            error_message: None,
            log_file: log_file_path.to_string_lossy().into_owned(),
        })
    }

    /// 下载并安装 Java
    ///
    /// 使用 `self.cancel_flag` 作为取消标志传给 `download_java`，
    /// 这样 `cancel_game_launch` 命令设置的取消标志能终止 Java 下载。
    async fn download_and_install_java(
        &self,
        required_java: u32,
        config: &GameLaunchConfig,
    ) -> Result<PathBuf, String> {
        info!("自动下载 Java {} (发行版: {})", required_java, config.preferred_distribution);

        // 取消检查点：开始下载 Java 前
        if self.is_cancelled().await {
            self.send_progress(LaunchProgress {
                phase: LaunchPhase::Cancelled,
                phase_progress: 0.0,
                total_progress: 0.0,
                message: "启动已取消".to_string(),
                details: Some("在下载 Java 前取消".to_string()),
            });
            return Err("启动已取消".to_string());
        }

        self.send_progress(LaunchProgress {
            phase: LaunchPhase::DownloadingJava,
            phase_progress: 0.0,
            total_progress: 10.0,
            message: format!("正在下载 Java {}...", required_java),
            details: Some(format!("发行版: {}", config.preferred_distribution)),
        });

        let distribution_enum = match config.preferred_distribution.to_lowercase().as_str() {
            "temurin" => JavaDistribution::Temurin,
            "zulu" => JavaDistribution::Zulu,
            "corretto" => JavaDistribution::Corretto,
            "mojang" => JavaDistribution::Mojang,
            "liberica" => JavaDistribution::Liberica,
            _ => JavaDistribution::Temurin,
        };

        let java_downloader = self.java_downloader.clone();
        let progress_cb = self.progress_callback.clone();
        let download_info = java_downloader
            .get_download_info(required_java, &distribution_enum)
            .await?;

        // 读取取消标志，传递给 download_java 以支持下载过程中取消
        let cancel_flag = {
            let cf = self.cancel_flag.read().await;
            cf.clone()
        };

        // download_java 现在是 async（使用 async reqwest + tokio::fs）
        let file_path = java_downloader.download_java(
            required_java,
            &distribution_enum,
            &download_info.download_url,
            &download_info.file_name,
            download_info.file_size,
            download_info.sha256.as_deref(),
            Box::new(move |percentage, _downloaded, _total| {
                let progress = LaunchProgress {
                    phase: LaunchPhase::DownloadingJava,
                    phase_progress: percentage,
                    total_progress: 10.0 + (percentage / 100.0) * 20.0,
                    message: format!("正在下载 Java {}...", required_java),
                    details: Some(format!("进度: {:.1}%", percentage)),
                };
                // Bug L-14 修复: 无锁读取进度回调
                let guard = progress_cb.load();
                if let Some(func) = guard.as_ref() {
                    func(progress);
                }
            }),
            cancel_flag,
        ).await?;

        // extract_java 和 validate_java 是同步的，在 spawn_blocking 中运行
        let install_dir = java_downloader.get_install_dir(required_java, &distribution_enum);
        let java_downloader_for_extract = java_downloader.clone();
        let file_path_for_cleanup = file_path.clone();
        let extracted = tokio::task::spawn_blocking(move || {
            if install_dir.exists() {
                std::fs::remove_dir_all(&install_dir).ok();
            }
            let res = java_downloader_for_extract.extract_java(&file_path_for_cleanup, &install_dir);
            // 解压成功或失败都删除归档: 失败时保留会让下次启动命中"大小正确"的损坏文件,
            // 反复报 "Could not find EOCD" 而无法自动恢复.
            let _ = std::fs::remove_file(&file_path_for_cleanup);
            res
        }).await.map_err(|e| format!("Java 解压任务失败: {}", e))??;
        let java_downloader_for_validate = java_downloader.clone();
        let extracted_for_validate = extracted.clone();
        // Bug L-02 修复: 显式检查 validate_java 的布尔返回值, Ok(false) 必须终止流程
        let validate_result = tokio::task::spawn_blocking(move || {
            java_downloader_for_validate.validate_java(&extracted_for_validate)
        }).await.map_err(|e| format!("Java 验证任务失败: {}", e))??;

        if !validate_result {
            error!("[L-02] Java 验证失败: validate_java 返回 false, 安装目录: {:?}", extracted);
            // 清理损坏的安装目录, 避免下次 check_zty_java 误用
            let _ = std::fs::remove_dir_all(&extracted);
            return Err(format!(
                "Java {} 验证失败: 安装包损坏或不完整, 已清理安装目录, 请重试",
                required_java
            ));
        }
        info!("[L-02] Java 验证通过: {:?}", extracted);

        self.send_progress(LaunchProgress {
            phase: LaunchPhase::ExtractingJava,
            phase_progress: 100.0,
            total_progress: 35.0,
            message: "Java 安装完成".to_string(),
            details: Some(format!("路径: {:?}", extracted)),
        });

        let javaw_path = if extracted.join("bin").join("javaw.exe").exists() {
            extracted.join("bin").join("javaw.exe")
        } else if extracted.join("bin").join("java.exe").exists() {
            extracted.join("bin").join("java.exe")
        } else {
            extracted.join("bin").join("java")
        };

        info!("Java 安装完成: {:?}", javaw_path);
        Ok(javaw_path)
    }
}

#[allow(dead_code)]
fn get_os_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "osx",
        _ => "linux",
    }
}

#[cfg(test)]
mod launch_preparation_tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    #[tokio::test]
    async fn launch_uses_configured_game_directory_for_version_cache() {
        let root = std::env::temp_dir().join(format!(
            "zty-launch-game-dir-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let game_dir = root.join("custom-game");
        let version_id = "zty-local-cache-regression";
        let version_dir = game_dir.join("versions").join(version_id);
        std::fs::create_dir_all(&version_dir).unwrap();
        std::fs::write(
            version_dir.join(format!("{version_id}.json")),
            serde_json::json!({
                "id": version_id,
                "libraries": [],
                "assetIndex": {
                    "id": "1",
                    "url": "http://127.0.0.1/asset-index.json",
                    "sha1": null,
                    "size": null
                },
                "downloads": {
                    "client": {
                        "url": "http://127.0.0.1/client.jar",
                        "sha1": null,
                        "size": 4
                    }
                },
                "mainClass": "net.minecraft.client.main.Main",
                "javaVersion": { "component": "java-runtime-gamma", "majorVersion": 17 }
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(version_dir.join(format!("{version_id}.jar")), b"jar!").unwrap();
        let fake_java = root.join("fake-javaw.exe");
        std::fs::write(&fake_java, b"java").unwrap();

        let launcher = GameLauncher::new(root.clone());
        let cancel = Arc::new(AtomicBool::new(false));
        launcher.set_cancel_flag(cancel.clone()).await;
        let cancel_for_progress = cancel.clone();
        launcher
            .set_progress_callback(move |progress| {
                if progress.total_progress == 42.5 {
                    cancel_for_progress.store(true, Ordering::SeqCst);
                }
            })
            .await;

        let config = GameLaunchConfig {
            version_id: version_id.to_string(),
            username: "Tester".to_string(),
            uuid: None,
            access_token: None,
            user_type: None,
            game_directory: game_dir,
            isolated: false,
            custom_java_path: Some(fake_java),
            auto_download_java: false,
            preferred_distribution: "temurin".to_string(),
            custom_jvm_args: Vec::new(),
            custom_game_args: Vec::new(),
            min_memory_mb: 512,
            max_memory_mb: 1024,
            width: None,
            height: None,
            fullscreen: false,
            server_address: None,
            server_port: None,
            java_choice: None,
            authlib_injector_args: Vec::new(),
            verify_integrity: false,
        };

        let result = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            launcher.launch_game(config),
        )
        .await
        .expect("launch preparation timed out");

        let _ = std::fs::remove_dir_all(&root);
        assert!(
            result.as_ref().is_err_and(|error| error.contains("取消")),
            "expected cached version files to be accepted and launch to reach cancellation checkpoint, got {result:?}"
        );
    }
}

#[cfg(test)]
mod argfile_format_tests {
    use super::format_argfile_content;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn plain_args_are_one_per_line() {
        let out = format_argfile_content(&args(&["--version", "1.20.1"]));
        assert_eq!(out, "--version\n1.20.1\n");
    }

    #[test]
    fn paths_with_spaces_are_quoted_and_backslashes_escaped() {
        let out = format_argfile_content(&args(&["--gameDir", r"C:\My Games\MC"]));
        assert_eq!(out, "--gameDir\n\"C:\\\\My Games\\\\MC\"\n");
    }

    #[test]
    fn quotes_inside_args_are_escaped() {
        let out = format_argfile_content(&args(&[r#"-Dname="hello world""#]));
        assert_eq!(out, "\"-Dname=\\\"hello world\\\"\"\n");
    }

    #[test]
    fn trailing_backslash_stays_escaped_before_closing_quote() {
        let out = format_argfile_content(&args(&[r"C:\dir with space\\"]));
        assert_eq!(out, "\"C:\\\\dir with space\\\\\\\\\"\n");
    }

    #[test]
    fn tabs_force_quoting() {
        let out = format_argfile_content(&args(&["a\tb"]));
        assert_eq!(out, "\"a\tb\"\n");
    }
}
