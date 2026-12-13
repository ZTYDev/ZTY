use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{command, State};
use crate::utils::get_app_base_dir;

/// 前端是否已完成首屏加载。WebView2 创建失败时前端永远不会上报,
/// 启动阶段的看门狗据此给出可见错误提示, 而不是留下一个隐形空窗口。
#[derive(Clone, Default)]
pub struct FrontendReadyState(pub Arc<AtomicBool>);

impl FrontendReadyState {
    pub fn mark_ready(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_ready(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[command]
pub fn frontend_ready(state: State<'_, FrontendReadyState>) {
    state.mark_ready();
}

#[derive(Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub description: String,
    pub authors: Vec<String>,
}

#[derive(Serialize)]
pub struct AppPaths {
    pub app_data: String,
    pub config: String,
    pub cache: String,
    pub logs: String,
    pub temp: String,
}

fn get_base_dir() -> PathBuf {
    get_app_base_dir()
}

#[command]
pub fn get_app_info() -> AppInfo {
    AppInfo {
        name: env!("CARGO_PKG_NAME").to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        description: env!("CARGO_PKG_DESCRIPTION").to_string(),
        authors: env!("CARGO_PKG_AUTHORS")
            .split(',')
            .map(|s| s.trim().to_string())
            .collect(),
    }
}

#[command]
pub fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[command]
pub fn get_app_name() -> String {
    env!("CARGO_PKG_NAME").to_string()
}

#[command]
pub fn get_app_paths() -> AppPaths {
    let app_data = get_base_dir();

    AppPaths {
        app_data: app_data.to_string_lossy().to_string(),
        config: app_data.join("config").to_string_lossy().to_string(),
        cache: app_data.join("cache").to_string_lossy().to_string(),
        logs: app_data.join("logs").to_string_lossy().to_string(),
        temp: app_data.join("temp").to_string_lossy().to_string(),
    }
}

#[command]
pub fn get_data_dir() -> Option<String> {
    Some(get_base_dir().to_string_lossy().to_string())
}

#[command]
pub fn get_config_dir() -> Option<String> {
    Some(get_base_dir().join("config").to_string_lossy().to_string())
}

#[command]
pub fn get_cache_dir() -> Option<String> {
    Some(get_base_dir().join("cache").to_string_lossy().to_string())
}

#[command]
pub fn get_log_dir() -> Option<String> {
    Some(get_base_dir().join("logs").to_string_lossy().to_string())
}

#[command]
pub fn get_temp_dir() -> Option<String> {
    Some(get_base_dir().join("temp").to_string_lossy().to_string())
}

#[command]
pub fn ensure_app_dirs() -> Result<AppPaths, String> {
    let paths = get_app_paths();
    let dirs = [
        &paths.app_data,
        &paths.config,
        &paths.cache,
        &paths.logs,
        &paths.temp,
    ];

    for dir in dirs {
        if let Err(e) = std::fs::create_dir_all(dir) {
            return Err(format!("Failed to create directory {}: {}", dir, e));
        }
    }

    Ok(paths)
}
