
use tauri::{State, command, AppHandle};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use arc_swap::ArcSwapOption;

use crate::managers::process::{
    ProcessManager, GameProcess, ProcessStats, ProcessResourceStats,
    CrashReport, AutoRestartConfig, ManagerPerformanceMetrics
};

pub struct ProcessAppState {
    pub process_manager: Arc<ArcSwapOption<ProcessManager>>,
}

#[command]
pub async fn init_process_manager(
    app_handle: AppHandle,
    state: State<'_, ProcessAppState>,
    base_path: String,
) -> Result<(), String> {
    let base_path = PathBuf::from(base_path);
    let manager = ProcessManager::new(base_path, app_handle).await;
    let new_manager = Arc::new(manager);

    // Bug PROC-12 修复: 先 take 出旧 manager, 释放锁, 再 shutdown, 避免持锁 5 秒.
    // Bug PROC-34 修复: 使用 ArcSwapOption 实现无锁读，swap 是原子操作。
    let old_manager = state.process_manager.swap(Some(new_manager));

    if let Some(old) = old_manager {
        // 无锁，可安全 await shutdown
        old.shutdown().await;
    }

    Ok(())
}

#[command]
pub async fn start_game(
    state: State<'_, ProcessAppState>,
    program: String,
    args: Vec<String>,
    version: String,
    username: String,
    auto_restart_config: Option<AutoRestartConfig>,
) -> Result<GameProcess, String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    manager_arc.start_game(&program, &args, &version, &username, auto_restart_config)
        .await
        .map_err(|e| e.to_string())
}

#[command]
pub async fn get_process(
    state: State<'_, ProcessAppState>,
    pid: u32,
) -> Result<GameProcess, String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    manager_arc.get_process(pid)
        .await
        .map_err(|e| e.to_string())
}

#[command]
pub async fn get_all_processes(state: State<'_, ProcessAppState>) -> Result<Vec<GameProcess>, String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    Ok(manager_arc.get_all_processes().await)
}

#[command]
pub async fn get_running_processes(state: State<'_, ProcessAppState>) -> Result<Vec<GameProcess>, String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    Ok(manager_arc.get_running_processes().await)
}

#[command]
pub async fn stop_process(
    state: State<'_, ProcessAppState>,
    pid: u32,
    graceful_timeout_seconds: Option<u64>,
) -> Result<(), String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    let timeout = graceful_timeout_seconds.map(|s| Duration::from_secs(s));
    manager_arc.stop_process(pid, timeout)
        .await
        .map_err(|e| e.to_string())
}

#[command]
pub async fn get_process_stats(state: State<'_, ProcessAppState>) -> Result<ProcessStats, String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    Ok(manager_arc.get_process_stats().await)
}

#[command]
pub async fn get_process_resource_stats(
    state: State<'_, ProcessAppState>,
    pid: u32,
) -> Result<Vec<ProcessResourceStats>, String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    manager_arc.get_process_resource_stats(pid)
        .await
        .map_err(|e| e.to_string())
}

#[command]
pub async fn get_crash_report(
    state: State<'_, ProcessAppState>,
    pid: u32,
) -> Result<CrashReport, String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    manager_arc.get_crash_reports(pid)
        .await
        .map_err(|e| e.to_string())
}

#[command]
pub async fn get_process_history(state: State<'_, ProcessAppState>) -> Result<Vec<GameProcess>, String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    Ok(manager_arc.get_history().await)
}

#[command]
pub async fn get_manager_performance_metrics(
    state: State<'_, ProcessAppState>,
) -> Result<ManagerPerformanceMetrics, String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    Ok(manager_arc.get_performance_metrics().await)
}

#[command]
pub async fn kill_all_processes(
    state: State<'_, ProcessAppState>,
    force: bool,
) -> Result<(), String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    manager_arc.kill_all_processes(force)
        .await
        .map_err(|e| e.to_string())
}

#[command]
pub async fn add_process_note(
    state: State<'_, ProcessAppState>,
    pid: u32,
    note: String,
) -> Result<(), String> {
    let manager_arc = state.process_manager.load_full()
        .ok_or("进程管理器未初始化".to_string())?;

    manager_arc.add_process_note(pid, note)
        .await
        .map_err(|e| e.to_string())
}

pub fn init_process_state() -> ProcessAppState {
    ProcessAppState {
        process_manager: Arc::new(ArcSwapOption::new(None)),
    }
}
