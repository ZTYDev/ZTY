//! OptiFine 安装辅助。
//!
//! OptiFine 官方安装器是带界面的 jar, 不提供稳定的无参数静默安装接口,
//! 因此这里的做法是:
//! 1. 用户从 optifine.net 选择官方安装器 jar
//! 2. 启动器自动匹配该 Minecraft 版本所需的 Java, 并在游戏目录下运行安装器
//! 3. 用户在安装器窗口点击 Install, 前端轮询版本目录, 安装完成后自动识别
//!
//! 这样既遵守"不重新分发安装包"的要求, 又避免用户手动找 Java、找目录。

use std::path::PathBuf;

use serde::Serialize;
use tauri::State;
use tracing::{info, warn};

#[derive(Debug, Serialize)]
pub struct OptifineLaunchResult {
    /// 从文件名解析出的 Minecraft 版本
    pub mc_version: String,
    /// 实际使用的 Java 路径
    pub java_path: String,
    /// 安装器进程 pid (可能取不到)
    pub pid: Option<u32>,
}

/// 从 `OptiFine_1.20.1_HD_U_I6.jar` 这样的文件名解析 Minecraft 版本。
fn parse_mc_version(file_name: &str) -> Option<String> {
    let lower = file_name.to_ascii_lowercase();
    if !lower.starts_with("optifine_") || !lower.ends_with(".jar") {
        return None;
    }
    let rest = &file_name["OptiFine_".len()..file_name.len() - 4];
    let version = rest.split('_').next()?.trim();
    if version.is_empty() {
        return None;
    }
    // 只保留数字与点, 避免把奇怪的字符带进版本号
    let cleaned: String = version
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if cleaned.is_empty() || !cleaned.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    Some(cleaned)
}

/// 启动 OptiFine 官方安装器。
///
/// - `installer_path`: 用户选择的官方安装器 jar
/// - `java_path`: 可选的自定义 Java; 为空时按 Minecraft 版本自动选择
///
/// 安装器以游戏目录为工作目录启动, 这样它会把版本写入正确的 versions 目录。
#[tauri::command]
pub async fn launch_optifine_installer(
    state: State<'_, crate::commands::game_launch::GameLauncherState>,
    config_state: State<'_, crate::commands::config::AppState>,
    installer_path: String,
    java_path: Option<String>,
) -> Result<OptifineLaunchResult, String> {
    let path = PathBuf::from(&installer_path);
    if !path.is_file() {
        return Err("安装器文件不存在".to_string());
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("安装器文件名不合法")?
        .to_string();
    let mc_version = parse_mc_version(&file_name).ok_or(
        "文件名不符合 OptiFine 安装器格式 (应为 OptiFine_<版本>_HD_U_xx.jar), 请从 optifine.net 下载官方安装器",
    )?;

    let game_directory = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .game
        .game_directory;
    let data_dir = crate::utils::get_app_base_dir();
    let game_dir = crate::utils::resolve_game_dir(&data_dir, &game_directory);

    let launcher = crate::managers::game_launcher::GameLauncher::new(state.base_path.clone());
    let required_java = crate::managers::game_launcher::GameLauncher::get_recommended_java_version(
        &mc_version,
    );

    let java = match java_path.filter(|p| !p.trim().is_empty()) {
        Some(custom) => {
            let custom = PathBuf::from(custom);
            if !custom.is_file() {
                return Err("指定的 Java 可执行文件不存在".to_string());
            }
            custom
        }
        None => launcher
            .check_existing_java(required_java, None)
            .ok_or_else(|| {
                format!(
                    "没有找到该版本需要的 Java {}，请先在设置中安装 Java 或手动选择 Java 路径",
                    required_java
                )
            })?,
    };

    info!(
        "启动 OptiFine 安装器: {} (MC {}, Java {})",
        file_name,
        mc_version,
        java.display()
    );

    let mut command = std::process::Command::new(&java);
    command.arg("-jar").arg(&path).current_dir(&game_dir);
    let child = command
        .spawn()
        .map_err(|e| format!("启动安装器失败: {}", e))?;
    let pid = Some(child.id());

    Ok(OptifineLaunchResult {
        mc_version,
        java_path: java.to_string_lossy().into_owned(),
        pid,
    })
}

/// 扫描已安装的 OptiFine 版本目录, 返回版本 ID 列表。
///
/// 前端在安装器启动后轮询该命令, 出现新的 OptiFine 版本即视为安装完成。
#[tauri::command]
pub async fn find_optifine_versions(
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<Vec<String>, String> {
    let game_directory = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .game
        .game_directory;
    let data_dir = crate::utils::get_app_base_dir();
    let versions_dir = crate::utils::resolve_game_dir(&data_dir, &game_directory).join("versions");

    tokio::task::spawn_blocking(move || {
        let mut result = Vec::new();
        let entries = match std::fs::read_dir(&versions_dir) {
            Ok(entries) => entries,
            Err(_) => return result,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = match path.file_name().and_then(|n| n.to_str()) {
                Some(name) => name.to_string(),
                None => continue,
            };
            if name.to_ascii_lowercase().contains("optifine") {
                result.push(name);
            }
        }
        result.sort();
        warn!("检测到 OptiFine 版本: {:?}", result);
        result
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))
}
