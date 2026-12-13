
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, RwLock, Notify};
use tokio::process::{Child, Command};
use tokio::io::{AsyncReadExt, AsyncWriteExt, AsyncSeekExt};
use tokio::task::JoinHandle;
use chrono::{Utc, Timelike, Datelike, DateTime};
use tracing::{info, error, warn, debug};
use thiserror::Error;
use sysinfo::{System, Pid};
use tauri::{AppHandle, Emitter};

use super::{
    ProcessStatus, GameProcess, ProcessStats, ProcessManagerEvent,
    ProcessResourceStats, CrashReport, AutoRestartConfig, ManagerPerformanceMetrics
};

/// Windows 平台：向指定进程发送 CTRL_BREAK_EVENT 实现优雅退出
///
/// 通过 AttachConsole + GenerateConsoleCtrlEvent 组合实现：
/// 1. AttachConsole 附加到目标进程的控制台
/// 2. 禁用当前进程的 Ctrl+C 处理（避免自己也被终止）
/// 3. GenerateConsoleCtrlEvent 发送 CTRL_BREAK_EVENT
/// 4. FreeConsole 释放控制台
#[cfg(windows)]
fn send_ctrl_break(pid: u32) -> std::io::Result<()> {
    use std::io;
    use windows_sys::Win32::System::Console::{
        AttachConsole, FreeConsole, GenerateConsoleCtrlEvent,
        SetConsoleCtrlHandler, CTRL_BREAK_EVENT,
    };

    unsafe {
        // 附加到目标进程的控制台
        if AttachConsole(pid) == 0 {
            let err = io::Error::last_os_error();
            debug!("AttachConsole PID={} 失败: {}", pid, err);
            return Err(err);
        }

        // 禁用当前进程的 Ctrl 处理，防止自己也被终止
        if SetConsoleCtrlHandler(None, 1) == 0 {
            let err = io::Error::last_os_error();
            let _ = FreeConsole();
            debug!("SetConsoleCtrlHandler 失败: {}", err);
            return Err(err);
        }

        // 发送 CTRL_BREAK_EVENT 到控制台进程组
        let result = GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0);

        // 恢复 Ctrl 处理
        let _ = SetConsoleCtrlHandler(None, 0);
        // 释放控制台
        let _ = FreeConsole();

        if result == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

#[derive(Error, Debug)]
pub enum ProcessManagerError {
    #[error("进程不存在: {0}")]
    ProcessNotFound(u32),
    #[error("进程未运行: {0}")]
    ProcessNotRunning(u32),
    #[error("IO错误: {0}")]
    IoError(#[from] std::io::Error),
    #[error("进程启动失败: {0}")]
    LaunchFailed(String),
    #[error("日志文件创建失败: {0}")]
    LogFileError(String),
    #[error("序列化错误: {0}")]
    SerializeError(#[from] serde_json::Error),
}

struct ManagedProcess {
    pub info: GameProcess,
    pub child: Option<Child>,
    pub log_file: PathBuf,
    pub auto_restart_config: AutoRestartConfig,
    // Bug PROC-19 修复: 改用 VecDeque, pop_front 为 O(1).
    pub resource_history: VecDeque<ProcessResourceStats>,
    pub restart_timestamps: Vec<DateTime<Utc>>,
    pub original_program: String,
    pub original_args: Vec<String>,
    // Bug PROC-25 修复: 每进程记录自己的历史内存峰值, 停止后仍保留.
    pub peak_memory_usage: u64,
}

pub struct ProcessManager {
    processes: Arc<RwLock<HashMap<u32, ManagedProcess>>>,
    crashed_pids: Arc<RwLock<HashMap<u32, bool>>>,
    // Bug PROC-19 修复: history 改用 VecDeque.
    history: Arc<RwLock<VecDeque<GameProcess>>>,
    base_path: PathBuf,
    event_sender: Arc<mpsc::Sender<ProcessManagerEvent>>,
    performance_metrics: Arc<RwLock<ManagerPerformanceMetrics>>,
    system_info: Arc<RwLock<System>>,
    /// 后台任务的 shutdown 信号。
    shutdown: Arc<Notify>,
    /// Bug PROC-26 修复: 保存后台任务句柄, shutdown 时并发 join.
    task_handles: Arc<tokio::sync::Mutex<Vec<JoinHandle<()>>>>,
    /// Bug PROC-32 修复: 持有 AppHandle 以便将事件转发到前端.
    app_handle: AppHandle,
}

impl Clone for ProcessManager {
    fn clone(&self) -> Self {
        Self {
            processes: self.processes.clone(),
            crashed_pids: self.crashed_pids.clone(),
            history: self.history.clone(),
            base_path: self.base_path.clone(),
            event_sender: self.event_sender.clone(),
            performance_metrics: self.performance_metrics.clone(),
            system_info: self.system_info.clone(),
            shutdown: self.shutdown.clone(),
            task_handles: self.task_handles.clone(),
            app_handle: self.app_handle.clone(),
        }
    }
}

impl Drop for ProcessManager {
    fn drop(&mut self) {
        info!("ProcessManager 正在关闭，发送 shutdown 信号给后台任务");
        self.shutdown.notify_waiters();
    }
}

impl ProcessManager {
    pub async fn new(base_path: PathBuf, app_handle: AppHandle) -> Self {
        let (event_sender, mut event_receiver) = mpsc::channel(100);

        let mut sys = System::new_all();
        sys.refresh_all();

        let event_sender = Arc::new(event_sender);
        let task_handles: Arc<tokio::sync::Mutex<Vec<JoinHandle<()>>>> =
            Arc::new(tokio::sync::Mutex::new(Vec::new()));

        let manager = ProcessManager {
            processes: Arc::new(RwLock::new(HashMap::new())),
            crashed_pids: Arc::new(RwLock::new(HashMap::new())),
            history: Arc::new(RwLock::new(VecDeque::new())),
            base_path,
            event_sender,
            performance_metrics: Arc::new(RwLock::new(ManagerPerformanceMetrics::default())),
            system_info: Arc::new(RwLock::new(sys)),
            shutdown: Arc::new(Notify::new()),
            task_handles: task_handles.clone(),
            app_handle,
        };

        // Bug PROC-32 修复: 事件处理循环同时将事件 emit 到前端.
        let shutdown_clone = manager.shutdown.clone();
        let app_handle_clone = manager.app_handle.clone();
        let handle = tokio::spawn(async move {
            info!("进程事件处理器已启动");
            loop {
                tokio::select! {
                    event = event_receiver.recv() => {
                        match event {
                            Some(event) => {
                                match &event {
                                    ProcessManagerEvent::ProcessStarted(info) => {
                                        info!("事件处理: 进程启动 PID={}", info.pid);
                                        let _ = app_handle_clone.emit("process-started", info);
                                    },
                                    ProcessManagerEvent::ProcessCrashed(pid, report) => {
                                        error!("事件处理: 进程崩溃 PID={}, 退出码={}", pid, report.exit_code);
                                        let _ = app_handle_clone.emit("process-crashed", report);
                                    },
                                    ProcessManagerEvent::ProcessStopped(pid, exit_code) => {
                                        info!("事件处理: 进程停止 PID={}", pid);
                                        let _ = app_handle_clone.emit("process-stopped",
                                            serde_json::json!({"pid": pid, "exitCode": exit_code}));
                                    },
                                    ProcessManagerEvent::ProcessRestarted(pid) => {
                                        info!("事件处理: 进程重启 PID={}", pid);
                                        let _ = app_handle_clone.emit("process-restarted",
                                            serde_json::json!({"pid": pid}));
                                    },
                                }
                            }
                            None => break,
                        }
                    }
                    _ = shutdown_clone.notified() => {
                        info!("进程事件处理器收到 shutdown 信号，退出");
                        break;
                    }
                }
            }
            warn!("进程事件处理器已退出");
        });
        {
            let mut handles = task_handles.lock().await;
            handles.push(handle);
        }

        let manager_clone = manager.clone();
        let handle = tokio::spawn(async move {
            manager_clone.monitor_loop().await;
        });
        {
            let mut handles = task_handles.lock().await;
            handles.push(handle);
        }

        let manager_clone = manager.clone();
        let handle = tokio::spawn(async move {
            manager_clone.resource_monitor_loop().await;
        });
        {
            let mut handles = task_handles.lock().await;
            handles.push(handle);
        }

        let manager_clone = manager.clone();
        let handle = tokio::spawn(async move {
            manager_clone.save_history_periodically().await;
        });
        {
            let mut handles = task_handles.lock().await;
            handles.push(handle);
        }

        manager
    }

    // Bug PROC-31 修复: 使用 MissedTickBehavior::Delay 避免 burst 补 tick 导致 CPU 突刺.
    async fn monitor_loop(&self) {
        let mut interval = tokio::time::interval(Duration::from_secs(2));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    self.check_processes().await;
                }
                _ = self.shutdown.notified() => {
                    info!("monitor_loop 收到 shutdown 信号，退出");
                    break;
                }
            }
        }
    }

    // Bug PROC-31 修复: 同上.
    async fn resource_monitor_loop(&self) {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    self.collect_resource_stats().await;
                }
                _ = self.shutdown.notified() => {
                    info!("resource_monitor_loop 收到 shutdown 信号，退出");
                    break;
                }
            }
        }
    }

    async fn save_history_periodically(&self) {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    if let Err(e) = self.save_history_to_disk().await {
                        error!("保存历史记录失败: {}", e);
                    }
                }
                _ = self.shutdown.notified() => {
                    info!("save_history_periodically 收到 shutdown 信号，退出");
                    break;
                }
            }
        }
    }

    // Bug PROC-29 修复: 白名单清洗 version 片段, 防止路径分隔符等非法字符.
    fn sanitize_version_fragment(version: &str) -> String {
        version.chars()
            .map(|c| match c {
                'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' => c,
                '.' => '_',
                _ => '_',
            })
            .collect::<String>()
            .trim_matches('_')
            .to_string()
    }

    // Bug PROC-35 修复: 统一的日志写入辅助, 失败时 warn 而非静默.
    async fn write_or_warn<W: AsyncWriteExt + Unpin>(writer: &mut W, data: &[u8], ctx: &str) {
        if let Err(e) = writer.write_all(data).await {
            warn!("日志写入失败 ({}): {}, 数据长度={} 字节", ctx, e, data.len());
        }
    }

    // Bug PROC-28 修复: 统一的 append 日志辅助函数.
    async fn append_log(log_file: &PathBuf, msg: &str) {
        if let Ok(mut f) = tokio::fs::OpenOptions::new()
            .append(true).create(true).open(log_file).await
        {
            Self::write_or_warn(&mut f, msg.as_bytes(), "append_log").await;
        }
    }

    pub async fn start_game(
        &self,
        program: &str,
        args: &[String],
        version: &str,
        username: &str,
        auto_restart_config: Option<AutoRestartConfig>,
    ) -> Result<GameProcess, ProcessManagerError> {
        let start_time = Utc::now();

        if program.is_empty() {
            return Err(ProcessManagerError::LaunchFailed("程序路径不能为空".into()));
        }

        let logs_dir = self.base_path.join("logs");
        tokio::fs::create_dir_all(&logs_dir).await
            .map_err(|e| ProcessManagerError::LogFileError(e.to_string()))?;

        let timestamp = Utc::now();
        // Bug PROC-29 修复: 使用白名单清洗 version 片段.
        let safe_version = Self::sanitize_version_fragment(version);
        let log_filename = format!(
            "game_{:04}{:02}{:02}_{:02}{:02}{:02}_{}.log",
            timestamp.year(),
            timestamp.month(),
            timestamp.day(),
            timestamp.hour(),
            timestamp.minute(),
            timestamp.second(),
            safe_version
        );
        let log_file_path = logs_dir.join(log_filename);

        // Bug PROC-27 修复: 写完 header 后立即 drop 句柄, 避免 Windows 共享冲突.
        // Bug PROC-28 修复: 统一用 append_log 写后续日志.
        {
            let mut log_file = tokio::fs::File::create(&log_file_path).await
                .map_err(|e| ProcessManagerError::LogFileError(e.to_string()))?;
            let header = format!(
                "=== Minecraft Launcher Log ===\nTime: {}\nVersion: {}\nUsername: {}\nProgram: {}\nArguments: {}\n=====================================\n\n",
                timestamp.format("%Y-%m-%d %H:%M:%S"),
                version,
                username,
                program,
                args.join(" ")
            );
            log_file.write_all(header.as_bytes()).await
                .map_err(|e| ProcessManagerError::LogFileError(e.to_string()))?;
        } // log_file 在此 drop

        // 检查程序是否存在
        let program_path = std::path::Path::new(program);
        if !program_path.exists() {
            let error_msg = format!("程序不存在: {}", program);
            error!("{}", error_msg);
            let error_log = format!(
                "[ERROR] {}\n\n程序路径不存在，请确认 Minecraft 是否正确安装。\n",
                error_msg
            );
            Self::append_log(&log_file_path, &error_log).await;
            return Err(ProcessManagerError::LaunchFailed(error_msg));
        }

        info!("正在启动游戏: program={}, args={:?}", program, args);

        let mut command = Command::new(program);
        command.args(args);
        command.stdout(std::process::Stdio::piped());
        command.stderr(std::process::Stdio::piped());
        // Bug PROC-03 修复: kill_on_drop 确保子进程在 Child drop 时被 kill.
        command.kill_on_drop(true);

        let mut child = match command.spawn() {
            Ok(c) => c,
            Err(e) => {
                let error_msg = format!("启动进程失败: {}", e);
                error!("{}", error_msg);
                let error_log = format!(
                    "[ERROR] {}\n\n可能的原因:\n1. 程序路径错误\n2. 权限不足\n3. Java 未正确安装\n",
                    error_msg
                );
                Self::append_log(&log_file_path, &error_log).await;
                return Err(ProcessManagerError::LaunchFailed(error_msg));
            }
        };

        // Bug PROC-03 修复: 取 id/stdout/stderr 失败时显式 kill 子进程.
        let pid = match child.id() {
            Some(p) => p,
            None => {
                let _ = child.kill().await;
                return Err(ProcessManagerError::LaunchFailed("无法获取进程ID".into()));
            }
        };
        let stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                let _ = child.kill().await;
                return Err(ProcessManagerError::LaunchFailed("无法获取子进程 stdout".into()));
            }
        };
        let stderr = match child.stderr.take() {
            Some(s) => s,
            None => {
                let _ = child.kill().await;
                return Err(ProcessManagerError::LaunchFailed("无法获取子进程 stderr".into()));
            }
        };

        let log_file_clone_1 = log_file_path.clone();
        let log_file_clone_2 = log_file_path.clone();
        let shutdown_clone_1 = self.shutdown.clone();
        let shutdown_clone_2 = self.shutdown.clone();
        // Bug PROC-17 修复: capture_output 接收 shutdown 信号, shutdown 后退出.
        tokio::spawn(async move {
            Self::capture_output(stdout, log_file_clone_1, true, shutdown_clone_1).await;
        });
        tokio::spawn(async move {
            Self::capture_output(stderr, log_file_clone_2, false, shutdown_clone_2).await;
        });

        // Bug PROC-30 修复: spawn 成功即记录 spawn_time, metrics 不含健康检查 sleep.
        let spawn_time = Utc::now();

        // 等待一小段时间，检查进程是否立即崩溃
        tokio::time::sleep(Duration::from_millis(500)).await;

        // 检查进程状态
        if let Ok(Some(exit_status)) = child.try_wait() {
            let exit_code = exit_status.code().unwrap_or(-1);
            let error_msg = format!("进程启动后立即崩溃，退出码: {}", exit_code);
            error!("{}", error_msg);
            let error_log = format!(
                "[ERROR] {}\n\n进程启动后立即退出！\n请检查:\n1. Minecraft 版本是否正确\n2. Java 版本是否兼容\n3. 启动参数是否正确\n",
                error_msg
            );
            Self::append_log(&log_file_path, &error_log).await;
            return Err(ProcessManagerError::LaunchFailed(error_msg));
        }

        let auto_restart_config = auto_restart_config.unwrap_or_default();
        let process_info = GameProcess {
            pid,
            version: version.to_string(),
            username: username.to_string(),
            start_time: Utc::now(),
            end_time: None,
            status: ProcessStatus::Running,
            last_heartbeat: Utc::now(),
            log_file: log_file_path.to_string_lossy().into_owned(),
            exit_code: None,
            error_message: None,
            notes: Vec::new(),
            restart_count: 0,
        };

        let managed_process = ManagedProcess {
            info: process_info.clone(),
            child: Some(child),
            log_file: log_file_path.clone(),
            auto_restart_config,
            resource_history: VecDeque::new(),
            restart_timestamps: Vec::new(),
            original_program: program.to_string(),
            original_args: args.to_vec(),
            peak_memory_usage: 0,
        };

        // Bug PROC-11 修复: 锁内只 insert, 锁外 send (用 try_send 非阻塞).
        {
            let mut processes = self.processes.write().await;
            processes.insert(pid, managed_process);
        }

        {
            let mut metrics = self.performance_metrics.write().await;
            metrics.total_starts += 1;
            // Bug PROC-30 修复: elapsed_ms 使用 spawn_time (spawn 耗时), 不含 500ms sleep.
            let elapsed_ms = spawn_time.signed_duration_since(start_time).num_milliseconds() as f64;
            let old_avg = metrics.avg_startup_time_ms;
            let count = metrics.total_starts as f64;
            metrics.avg_startup_time_ms = (old_avg * (count - 1.0) + elapsed_ms) / count;
            metrics.last_updated = Utc::now();
        }

        info!(
            "游戏进程已启动: PID={}, 版本={}, 用户={}, 日志文件={}",
            pid, version, username, log_file_path.to_string_lossy()
        );

        // Bug PROC-11 修复: 用 try_send 非阻塞发送, 避免锁内 channel 满时阻塞.
        if let Err(e) = self.event_sender.try_send(ProcessManagerEvent::ProcessStarted(process_info.clone())) {
            warn!("无法发送进程启动事件: {}", e);
        }

        Ok(process_info)
    }

    // Bug PROC-07+PROC-16 修复: 累积字节缓冲按行切分, 避免跨 chunk UTF-8 乱码;
    // 函数开头打开文件一次, 循环内复用, 避免重复 open 开销.
    // Bug PROC-17 修复: 监听 shutdown 信号.
    // Bug PROC-35 修复: 写入失败用 write_or_warn.
    async fn capture_output(
        mut reader: impl AsyncReadExt + Unpin,
        log_file: PathBuf,
        is_stdout: bool,
        shutdown: Arc<Notify>,
    ) {
        let prefix = if is_stdout { "[STDOUT] " } else { "[STDERR] " };

        let mut file = match tokio::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&log_file)
            .await
        {
            Ok(f) => f,
            Err(e) => {
                error!("打开日志文件失败: {}", e);
                return;
            }
        };

        let mut buf: Vec<u8> = Vec::with_capacity(8192);
        let mut read_buf = [0u8; 4096];

        loop {
            tokio::select! {
                biased;
                _ = shutdown.notified() => break,
                res = reader.read(&mut read_buf) => {
                    match res {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&read_buf[..n]);
                            // 按行切分, 最后一行可能不完整则保留在 buf
                            while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
                                let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
                                let line = String::from_utf8_lossy(&line_bytes);
                                let log_line = format!("{} {}", prefix, line);
                                Self::write_or_warn(&mut file, log_line.as_bytes(), "capture_output").await;
                            }
                        }
                        Err(e) => {
                            error!("读取进程输出失败: {}", e);
                            break;
                        }
                    }
                }
            }
        }
        // flush 残留
        if !buf.is_empty() {
            let line = String::from_utf8_lossy(&buf);
            let log_line = format!("{} {}", prefix, line);
            Self::write_or_warn(&mut file, log_line.as_bytes(), "capture_output flush").await;
        }
    }

    // Bug PROC-04 修复: 拆分锁持有, "取 child—释放—等待—回写" 四段.
    // Bug PROC-10 修复: kill 失败时不标记 Stopped, 保留 Stopping 并返回错误.
    // Bug PROC-22 修复: 优雅停止阶段先主动发送 SIGTERM (Unix).
    pub async fn stop_process(
        &self,
        pid: u32,
        graceful_timeout: Option<Duration>,
    ) -> Result<(), ProcessManagerError> {
        let graceful_timeout = graceful_timeout.unwrap_or(Duration::from_secs(10));

        // 段1：短时写锁, 取出 child 并标记 Stopping
        let mut child_opt = {
            let mut processes = self.processes.write().await;
            let process = processes.get_mut(&pid)
                .ok_or(ProcessManagerError::ProcessNotFound(pid))?;
            if process.info.status != ProcessStatus::Running
                && process.info.status != ProcessStatus::Starting {
                return Err(ProcessManagerError::ProcessNotRunning(pid));
            }
            process.info.status = ProcessStatus::Stopping;
            info!("请求优雅停止进程: PID={}, 超时={:?}", pid, graceful_timeout);
            process.child.take()
        };

        // 段2：无锁等待/kill
        let mut exit_code: Option<i32> = None;
        let mut kill_failed = false;
        if let Some(ref mut child) = child_opt {
            // Bug PROC-22 修复: Unix 下先发 SIGTERM，Windows 下发 CTRL_BREAK_EVENT.
            #[cfg(unix)]
            {
                let child_pid = child.id().unwrap_or(0);
                if child_pid > 0 {
                    unsafe { libc::kill(child_pid as i32, libc::SIGTERM); }
                    info!("已发送 SIGTERM: PID={}", child_pid);
                }
            }
            #[cfg(windows)]
            {
                let child_pid = child.id().unwrap_or(0);
                if child_pid > 0 {
                    match send_ctrl_break(child_pid) {
                        Ok(_) => info!("已发送 CTRL_BREAK_EVENT: PID={}", child_pid),
                        Err(e) => warn!("发送 CTRL_BREAK_EVENT 失败 PID={}: {}，将等待超时后强制终止", child_pid, e),
                    }
                }
            }

            tokio::select! {
                result = child.wait() => {
                    if let Ok(exit_status) = result {
                        exit_code = exit_status.code();
                        info!("进程已优雅停止: PID={}, 退出码={:?}", pid, exit_code);
                    }
                }
                _ = tokio::time::sleep(graceful_timeout) => {
                    warn!("优雅停止超时，强制终止进程: PID={}", pid);
                    match child.kill().await {
                        Ok(_) => {
                            let _ = child.wait().await;
                        }
                        Err(e) => {
                            error!("强制终止失败: {}", e);
                            kill_failed = true;
                        }
                    }
                }
            }
        }

        if kill_failed {
            // Bug PROC-10 修复: kill 失败时保留 child, 状态保持 Stopping, 返回错误.
            let mut processes = self.processes.write().await;
            if let Some(process) = processes.get_mut(&pid) {
                process.child = child_opt;
                process.info.error_message = Some(format!("强制终止进程 {} 失败", pid));
            }
            return Err(ProcessManagerError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("强制终止进程 {} 失败", pid),
            )));
        }

        // 段3：短时写锁回写状态与历史
        let (info_clone, log_file) = {
            let mut processes = self.processes.write().await;
            if let Some(process) = processes.get_mut(&pid) {
                process.info.exit_code = exit_code;
                process.info.status = ProcessStatus::Stopped;
                process.info.end_time = Some(Utc::now());
                process.child = child_opt;
                (process.info.clone(), process.log_file.clone())
            } else {
                return Ok(());
            }
        };

        // Bug PROC-24 修复: 停止成功后清理 crashed_pids.
        {
            let mut crashed_pids = self.crashed_pids.write().await;
            crashed_pids.remove(&pid);
        }

        {
            let mut metrics = self.performance_metrics.write().await;
            metrics.total_stops += 1;
            metrics.last_updated = Utc::now();
        }

        // 锁外做文件 IO
        self.record_exit_to_log_path(&log_file, &info_clone).await.ok();
        self.add_to_history(info_clone).await;

        Ok(())
    }

    // Bug PROC-04 修复: 不持锁的记录退出信息辅助方法.
    async fn record_exit_to_log_path(&self, log_file: &PathBuf, info: &GameProcess) -> Result<(), ProcessManagerError> {
        let duration = info.end_time.unwrap_or_else(Utc::now)
            .signed_duration_since(info.start_time);

        let footer = format!(
            "\n\n=== Game Exit ===\nExit Time: {}\nStatus: {:?}\nExit Code: {:?}\nDuration: {}s\n",
            Utc::now().format("%Y-%m-%d %H:%M:%S"),
            info.status,
            info.exit_code,
            duration.num_seconds()
        );

        let mut file = tokio::fs::OpenOptions::new()
            .append(true)
            .open(log_file)
            .await?;

        // Bug PROC-35 修复: 不用 let _ =, 失败时 warn.
        if let Err(e) = file.write_all(footer.as_bytes()).await {
            warn!("记录退出信息写入失败: {}", e);
        }

        {
            let mut metrics = self.performance_metrics.write().await;
            metrics.total_log_writes += 1;
            metrics.last_updated = Utc::now();
        }

        Ok(())
    }

    // Bug PROC-05 修复: 分两阶段, 锁内只做 try_wait 与状态收集, 锁外处理事件/日志/重启.
    // Bug PROC-01 修复: 信号终止 (exit_code None) 视为崩溃.
    // Bug PROC-06 修复: 重启 spawn 独立任务, 不阻塞 monitor_loop.
    // Bug PROC-24 修复: 移除进程时同步清理 crashed_pids.
    async fn check_processes(&self) {
        // 阶段1：短时双写锁, 扫描所有进程退出状态
        let mut exited: Vec<(u32, Option<i32>, bool)> = Vec::new(); // (pid, exit_code, is_crash)
        let mut to_restart: Vec<u32> = Vec::new();
        let mut to_remove: Vec<u32> = Vec::new();

        {
            let mut processes = self.processes.write().await;
            let mut crashed_pids = self.crashed_pids.write().await;

            for (&pid, process) in processes.iter_mut() {
                if process.info.status != ProcessStatus::Running {
                    continue;
                }

                if let Some(ref mut child) = process.child {
                    match child.try_wait() {
                        Ok(Some(exit_status)) => {
                            let exit_code = exit_status.code();
                            process.info.exit_code = exit_code;

                            // Bug PROC-01 修复: None (信号终止) 视为崩溃.
                            #[cfg(unix)]
                            let is_crash = exit_code.is_none() || exit_code.unwrap_or(-1) != 0;
                            #[cfg(not(unix))]
                            let is_crash = exit_code.unwrap_or(-1) != 0;

                            if is_crash {
                                if !crashed_pids.contains_key(&pid) {
                                    crashed_pids.insert(pid, true);
                                    process.info.status = ProcessStatus::Crashed;

                                    // Bug PROC-01 修复: 记录信号信息 (Unix).
                                    #[cfg(unix)]
                                    {
                                        use std::os::unix::process::ExitStatusExt;
                                        if let Some(signal) = exit_status.signal() {
                                            process.info.error_message = Some(
                                                format!("游戏被信号杀死: signal={}", signal)
                                            );
                                        } else {
                                            process.info.error_message = Some(
                                                format!("游戏崩溃，退出码: {:?}", exit_code)
                                            );
                                        }
                                    }
                                    #[cfg(not(unix))]
                                    {
                                        process.info.error_message = Some(
                                            format!("游戏崩溃，退出码: {:?}", exit_code)
                                        );
                                    }

                                    if process.auto_restart_config.enabled {
                                        to_restart.push(pid);
                                    }
                                    exited.push((pid, exit_code, true));
                                }
                            } else {
                                process.info.status = ProcessStatus::Stopped;
                                exited.push((pid, exit_code, false));
                            }
                            process.info.end_time = Some(Utc::now());
                            process.child = None;
                            to_remove.push(pid);
                        }
                        Ok(None) => {
                            process.info.last_heartbeat = Utc::now();
                        }
                        Err(e) => {
                            error!("检查进程状态失败: PID={}, 错误={}", pid, e);
                            process.info.status = ProcessStatus::Error;
                            process.info.error_message = Some(format!("进程状态检查失败: {}", e));
                            process.info.end_time = Some(Utc::now());
                        }
                    }
                }
            }
        } // 锁释放

        // 阶段2：无锁处理事件发送、日志、历史、重启
        for (pid, exit_code, is_crash) in &exited {
            let (info_clone, log_file) = {
                let processes = self.processes.read().await;
                processes.get(pid)
                    .map(|p| (p.info.clone(), p.log_file.clone()))
                    .unwrap_or_else(|| (GameProcess {
                        pid: *pid,
                        version: String::new(),
                        username: String::new(),
                        start_time: Utc::now(),
                        end_time: Some(Utc::now()),
                        status: ProcessStatus::Stopped,
                        last_heartbeat: Utc::now(),
                        log_file: String::new(),
                        exit_code: *exit_code,
                        error_message: None,
                        notes: Vec::new(),
                        restart_count: 0,
                    }, PathBuf::new()))
            };

            if *is_crash {
                let report = self.generate_crash_report_from_info(&info_clone).await;
                {
                    let mut metrics = self.performance_metrics.write().await;
                    metrics.total_crashes += 1;
                    metrics.last_updated = Utc::now();
                }
                error!(
                    "进程崩溃: PID={}, 版本={}, 用户={}, 退出码={:?}",
                    pid, info_clone.version, info_clone.username, exit_code
                );
                // Bug PROC-11 修复: 用 try_send 非阻塞.
                let _ = self.event_sender.try_send(
                    ProcessManagerEvent::ProcessCrashed(*pid, report)
                );
            } else {
                info!(
                    "进程正常退出: PID={}, 版本={}, 用户={}",
                    pid, info_clone.version, info_clone.username
                );
                let _ = self.event_sender.try_send(
                    ProcessManagerEvent::ProcessStopped(*pid, *exit_code)
                );
            }

            self.record_exit_to_log_path(&log_file, &info_clone).await.ok();
            self.add_to_history(info_clone).await;
        }

        // Bug PROC-06 修复: spawn 独立任务执行重启, 不阻塞 monitor_loop.
        for pid in to_restart {
            let manager = self.clone();
            tokio::spawn(async move {
                // 重启延迟在独立任务中等待
                let delay = manager.get_restart_delay(pid).await;
                tokio::time::sleep(Duration::from_secs(delay)).await;
                match manager.try_restart_process(pid).await {
                    Ok(new_proc) => info!("自动重启成功: 旧PID={}, 新PID={}", pid, new_proc.pid),
                    Err(e) => warn!("自动重启失败: 旧PID={}, 错误={}", pid, e),
                }
            });
        }

        // Bug PROC-24 修复: 移除进程时同步清理 crashed_pids.
        if !to_remove.is_empty() {
            let mut processes = self.processes.write().await;
            let mut crashed_pids = self.crashed_pids.write().await;
            for pid in &to_remove {
                processes.remove(pid);
                crashed_pids.remove(pid);
            }
        }
    }

    // Bug PROC-06 修复: 获取重启延迟 (不阻塞).
    async fn get_restart_delay(&self, pid: u32) -> u64 {
        let processes = self.processes.read().await;
        processes.get(&pid)
            .map(|p| p.auto_restart_config.restart_delay_seconds)
            .unwrap_or(5)
    }

    async fn generate_crash_report(&self, process: &ManagedProcess) -> CrashReport {
        let log_file = process.log_file.clone();
        let log_tail = self.read_log_tail(&log_file, 50).await;

        let last_stat = process.resource_history.back();

        CrashReport {
            pid: process.info.pid,
            timestamp: Utc::now(),
            exit_code: process.info.exit_code.unwrap_or(-1),
            error_message: process.info.error_message.clone().unwrap_or_else(|| "未知错误".into()),
            log_tail,
            last_cpu_usage: last_stat.map(|s| s.cpu_usage),
            last_memory_usage: last_stat.map(|s| s.memory_usage),
        }
    }

    async fn generate_crash_report_from_info(&self, info: &GameProcess) -> CrashReport {
        let log_file = PathBuf::from(&info.log_file);
        let log_tail = self.read_log_tail(&log_file, 50).await;

        CrashReport {
            pid: info.pid,
            timestamp: Utc::now(),
            exit_code: info.exit_code.unwrap_or(-1),
            error_message: info.error_message.clone().unwrap_or_else(|| "未知错误".into()),
            log_tail,
            last_cpu_usage: None,
            last_memory_usage: None,
        }
    }

    // Bug PROC-08 修复: seek 到末尾附近读取, 避免全量加载.
    async fn read_log_tail(&self, log_file: &PathBuf, max_lines: usize) -> Vec<String> {
        let mut file = match tokio::fs::File::open(log_file).await {
            Ok(f) => f,
            Err(_) => return Vec::new(),
        };

        let file_size = match file.metadata().await {
            Ok(m) => m.len(),
            Err(_) => return Vec::new(),
        };

        // 每行估算 256 字节, 从末尾读取 max_lines 行所需字节 (留余量)
        let tail_size = std::cmp::min(
            file_size,
            (max_lines * 256 + 1024) as u64,
        );

        if file_size > tail_size {
            if file.seek(tokio::io::SeekFrom::End(-(tail_size as i64))).await.is_err() {
                return Vec::new();
            }
        }

        let mut buf = Vec::with_capacity(tail_size as usize);
        if file.read_to_end(&mut buf).await.is_err() {
            return Vec::new();
        }

        let content = String::from_utf8_lossy(&buf);
        let lines: Vec<&str> = content.lines().collect();
        // 若 seek 到中间, 丢弃第一行 (可能截断)
        let start = if file_size > tail_size && lines.len() > 1 { 1 } else { 0 };
        let usable = &lines[start..];
        let begin = usable.len().saturating_sub(max_lines);
        usable[begin..].iter().map(|s| s.to_string()).collect()
    }

    // Bug PROC-06 修复: 不再 sleep (延迟由调用方 spawn 任务承担).
    // Bug PROC-15 修复: start_game 失败时保留旧进程信息 (标记 Error).
    // Bug PROC-21 修复: reset_window_seconds=0 视为无窗口限制.
    async fn try_restart_process(&self, pid: u32) -> Result<GameProcess, ProcessManagerError> {
        let (auto_restart_config, process_info, restart_timestamps, original_program, original_args) = {
            let processes = self.processes.read().await;
            let process = processes.get(&pid)
                .ok_or(ProcessManagerError::ProcessNotFound(pid))?;

            // Bug PROC-21 修复: reset_window_seconds 为 0 时视为无窗口限制, 按总重启数计.
            let now = Utc::now();
            let window = process.auto_restart_config.reset_window_seconds;
            let restart_count = if window == 0 {
                process.restart_timestamps.len() as u32
            } else {
                process.restart_timestamps.iter()
                    .filter(|&&t| {
                        let elapsed = now.signed_duration_since(t).num_seconds();
                        elapsed >= 0 && elapsed < window as i64
                    })
                    .count() as u32
            };

            if restart_count >= process.auto_restart_config.max_restarts {
                warn!("进程重启次数已达上限 ({}>={}), 放弃重启: PID={}",
                    restart_count, process.auto_restart_config.max_restarts, pid);
                return Err(ProcessManagerError::LaunchFailed("重启次数超限".into()));
            }

            (
                process.auto_restart_config.clone(),
                process.info.clone(),
                process.restart_timestamps.clone(),
                process.original_program.clone(),
                process.original_args.clone(),
            )
        };

        info!("尝试自动重启进程: PID={}", pid);

        let new_process = match self.start_game(
            &original_program,
            &original_args,
            &process_info.version,
            &process_info.username,
            Some(auto_restart_config.clone()),
        ).await {
            Ok(p) => p,
            Err(e) => {
                // Bug PROC-15 修复: 重启失败时保留旧进程信息, 标记 Error, 便于查询.
                let mut processes = self.processes.write().await;
                processes.insert(pid, ManagedProcess {
                    info: GameProcess {
                        status: ProcessStatus::Error,
                        error_message: Some(format!("自动重启失败: {}", e)),
                        ..process_info.clone()
                    },
                    child: None,
                    log_file: PathBuf::from(&process_info.log_file),
                    auto_restart_config,
                    resource_history: VecDeque::new(),
                    restart_timestamps,
                    original_program,
                    original_args,
                    peak_memory_usage: 0,
                });
                return Err(e);
            }
        };

        // 重启成功：更新新进程的重启信息
        {
            let mut processes = self.processes.write().await;
            if let Some(mut new_managed) = processes.get_mut(&new_process.pid) {
                new_managed.info.restart_count = process_info.restart_count + 1;
                new_managed.restart_timestamps.extend(restart_timestamps);
                new_managed.restart_timestamps.push(Utc::now());
            }

            {
                let mut metrics = self.performance_metrics.write().await;
                metrics.total_restarts += 1;
                metrics.last_updated = Utc::now();
            }

            // Bug PROC-11 修复: 用 try_send 非阻塞.
            let _ = self.event_sender.try_send(
                ProcessManagerEvent::ProcessRestarted(new_process.pid)
            );
        }

        Ok(new_process)
    }

    // Bug PROC-14 修复: 分两阶段, refresh 单独持 system 锁, 写统计短时持 processes 锁.
    // Bug PROC-25 修复: 每进程记录自己的历史峰值, 全局峰值取各进程峰值之和.
    async fn collect_resource_stats(&self) {
        // 阶段1: 收集 running pid 列表
        let pids: Vec<u32> = {
            let processes = self.processes.read().await;
            processes.iter()
                .filter(|(_, p)| p.info.status == ProcessStatus::Running)
                .map(|(&pid, _)| pid)
                .collect()
        };

        // 阶段2: 刷新系统信息 (只持 system_info 锁)
        {
            let mut sys = self.system_info.write().await;
            sys.refresh_all();
        }

        // 阶段3: 短时写锁写入统计
        let mut total_peak: u64 = 0;
        {
            let sys = self.system_info.read().await;
            let mut processes = self.processes.write().await;
            for &pid in &pids {
                if let Some(process) = processes.get_mut(&pid) {
                    let sys_pid = Pid::from_u32(pid);
                    if let Some(sys_proc) = sys.process(sys_pid) {
                        let disk_usage = sys_proc.disk_usage();
                        let mem = sys_proc.memory();

                        // Bug PROC-25 修复: 更新每进程历史峰值.
                        if mem > process.peak_memory_usage {
                            process.peak_memory_usage = mem;
                        }
                        total_peak = total_peak.saturating_add(process.peak_memory_usage);

                        let stat = ProcessResourceStats {
                            pid,
                            timestamp: Utc::now(),
                            cpu_usage: sys_proc.cpu_usage(),
                            memory_usage: mem,
                            disk_io_read: disk_usage.read_bytes,
                            disk_io_write: disk_usage.written_bytes,
                            network_io_read: 0,
                            network_io_write: 0,
                        };

                        process.resource_history.push_back(stat);
                        // Bug PROC-19 修复: VecDeque pop_front 为 O(1).
                        if process.resource_history.len() > 300 {
                            process.resource_history.pop_front();
                        }
                    }
                }
            }
        }

        // Bug PROC-25 修复: 累加已停止进程的历史峰值.
        {
            let processes = self.processes.read().await;
            for (_, process) in processes.iter() {
                if process.info.status != ProcessStatus::Running {
                    total_peak = total_peak.saturating_add(process.peak_memory_usage);
                }
            }
        }

        {
            let mut metrics = self.performance_metrics.write().await;
            if total_peak > metrics.peak_memory_usage {
                metrics.peak_memory_usage = total_peak;
                metrics.last_updated = Utc::now();
            }
        }
    }

    // Bug PROC-19 修复: history 改用 VecDeque, pop_front 为 O(1).
    async fn add_to_history(&self, process_info: GameProcess) {
        let mut history = self.history.write().await;
        history.push_back(process_info);
        if history.len() > 1000 {
            history.pop_front();
        }
    }

    // Bug PROC-09 修复: 保留最近 100 个历史文件, 删除更早的.
    // Bug PROC-33 修复: 文件名时间戳精度到毫秒 + 冲突递增后缀.
    async fn save_history_to_disk(&self) -> Result<(), ProcessManagerError> {
        let history = self.history.read().await;
        if history.is_empty() {
            return Ok(());
        }

        let history_dir = self.base_path.join("history");
        tokio::fs::create_dir_all(&history_dir).await?;

        // Bug PROC-33 修复: 毫秒精度 + 冲突递增后缀.
        let now = Utc::now();
        let base = format!(
            "process_history_{}_{}",
            now.format("%Y%m%d_%H%M%S"),
            now.timestamp_subsec_millis()
        );
        let mut file_path = history_dir.join(format!("{}.json", base));
        let mut counter = 1;
        while file_path.exists() {
            file_path = history_dir.join(format!("{}_{}.json", base, counter));
            counter += 1;
        }

        let content = serde_json::to_string_pretty(&*history)?;
        tokio::fs::write(&file_path, content).await?;

        // Bug PROC-09 修复: 清理旧文件, 保留最近 100 个.
        const MAX_HISTORY_FILES: usize = 100;
        let mut files: Vec<(String, std::time::SystemTime)> = Vec::new();
        if let Ok(mut entries) = tokio::fs::read_dir(&history_dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("process_history_") && name.ends_with(".json") {
                    let mtime = entry.metadata().await
                        .ok()
                        .and_then(|m| m.modified().ok());
                    if let Some(m) = mtime {
                        files.push((name, m));
                    }
                }
            }
        }
        files.sort_by(|a, b| b.1.cmp(&a.1));
        for (name, _) in files.iter().skip(MAX_HISTORY_FILES) {
            let old_path = history_dir.join(name);
            let _ = tokio::fs::remove_file(&old_path).await;
        }

        Ok(())
    }

    pub async fn get_process(&self, pid: u32) -> Result<GameProcess, ProcessManagerError> {
        let processes = self.processes.read().await;
        processes.get(&pid)
            .map(|p| p.info.clone())
            .ok_or(ProcessManagerError::ProcessNotFound(pid))
    }

    pub async fn get_all_processes(&self) -> Vec<GameProcess> {
        let processes = self.processes.read().await;
        processes.values().map(|p| p.info.clone()).collect()
    }

    pub async fn get_running_processes(&self) -> Vec<GameProcess> {
        let processes = self.processes.read().await;
        processes.values()
            .filter(|p| p.info.status == ProcessStatus::Running)
            .map(|p| p.info.clone())
            .collect()
    }

    // Bug PROC-20 修复: 增加 stopping 字段, Stopping 不再被忽略.
    // Bug PROC-19 兼容: 返回 VecDeque 的 clone 转为 Vec.
    pub async fn get_process_stats(&self) -> ProcessStats {
        let processes = self.processes.read().await;

        let mut stats = ProcessStats {
            total: processes.len(),
            running: 0,
            stopping: 0,
            stopped: 0,
            crashed: 0,
            error: 0,
        };

        for process in processes.values() {
            match process.info.status {
                ProcessStatus::Starting | ProcessStatus::Running => stats.running += 1,
                ProcessStatus::Stopping => stats.stopping += 1,
                ProcessStatus::Stopped => stats.stopped += 1,
                ProcessStatus::Crashed => stats.crashed += 1,
                ProcessStatus::Error => stats.error += 1,
            }
        }

        stats
    }

    pub async fn get_process_resource_stats(&self, pid: u32) -> Result<Vec<ProcessResourceStats>, ProcessManagerError> {
        let processes = self.processes.read().await;
        processes.get(&pid)
            .map(|p| p.resource_history.iter().cloned().collect())
            .ok_or(ProcessManagerError::ProcessNotFound(pid))
    }

    // Bug PROC-18 修复: 仅崩溃/错误状态返回报告, 否则返回错误.
    pub async fn get_crash_reports(&self, pid: u32) -> Result<CrashReport, ProcessManagerError> {
        let processes = self.processes.read().await;
        let process = processes.get(&pid)
            .ok_or(ProcessManagerError::ProcessNotFound(pid))?;
        match process.info.status {
            ProcessStatus::Crashed | ProcessStatus::Error => {
                Ok(self.generate_crash_report(process).await)
            }
            _ => Err(ProcessManagerError::ProcessNotRunning(pid)),
        }
    }

    pub async fn get_history(&self) -> Vec<GameProcess> {
        let history = self.history.read().await;
        history.iter().cloned().collect()
    }

    pub async fn get_performance_metrics(&self) -> ManagerPerformanceMetrics {
        let metrics = self.performance_metrics.read().await;
        metrics.clone()
    }

    // Bug PROC-02 修复: force=true 用短超时 (2秒), 非 force 用 5 秒.
    // Bug PROC-13 修复: 并发 stop 所有进程.
    // Bug PROC-23 修复: 错误信息包含各 pid 与原因.
    pub async fn kill_all_processes(&self, force: bool) -> Result<(), ProcessManagerError> {
        let processes = self.get_running_processes().await;

        let timeout = if force {
            Some(Duration::from_secs(2))
        } else {
            Some(Duration::from_secs(5))
        };

        // Bug PROC-13 修复: 并发 stop.
        let mut futs = Vec::new();
        for process in processes {
            let manager = self.clone();
            let pid = process.pid;
            futs.push(async move {
                manager.stop_process(pid, timeout).await.map_err(|e| (pid, e))
            });
        }
        let results = futures::future::join_all(futs).await;

        let mut errors: Vec<(u32, ProcessManagerError)> = Vec::new();
        for result in results {
            if let Err((pid, e)) = result {
                errors.push((pid, e));
            }
        }

        // Bug PROC-23 修复: 错误信息包含各 pid.
        if !errors.is_empty() {
            let detail: Vec<String> = errors.iter()
                .map(|(pid, e)| format!("PID={}: {}", pid, e))
                .collect();
            return Err(ProcessManagerError::IoError(
                std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("部分进程停止失败 ({}): {}", errors.len(), detail.join("; ")),
                )
            ));
        }

        Ok(())
    }

    pub async fn add_process_note(&self, pid: u32, note: String) -> Result<(), ProcessManagerError> {
        let mut processes = self.processes.write().await;

        let process = processes.get_mut(&pid)
            .ok_or(ProcessManagerError::ProcessNotFound(pid))?;

        let timestamp = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        process.info.notes.push(format!("[{}] {}", timestamp, note));

        info!("进程备注已添加: PID={}, 备注={}", pid, note);

        Ok(())
    }

    // Bug PROC-26 修复: 并发 join 所有后台任务, 超时 5 秒.
    pub async fn shutdown(&self) {
        info!("ProcessManager shutdown: 发送 shutdown 信号");
        self.shutdown.notify_waiters();

        let handles = {
            let mut handles = self.task_handles.lock().await;
            std::mem::take(&mut *handles)
        };

        if handles.is_empty() {
            return;
        }

        // Bug PROC-26 修复: 并发 join, 而非串行 await.
        let join_all = async {
            futures::future::join_all(handles).await;
        };

        match tokio::time::timeout(Duration::from_secs(5), join_all).await {
            Ok(_) => info!("ProcessManager shutdown: 所有后台任务已退出"),
            Err(_) => warn!("ProcessManager shutdown: 等待后台任务退出超时 (5s)"),
        }

        // 停止所有子进程
        let pids: Vec<u32> = {
            let processes = self.processes.read().await;
            processes.iter()
                .filter(|(_, p)| p.info.status == ProcessStatus::Running)
                .map(|(&pid, _)| pid)
                .collect()
        };
        for pid in pids {
            let _ = self.stop_process(pid, Some(Duration::from_secs(2))).await;
        }
    }
}
