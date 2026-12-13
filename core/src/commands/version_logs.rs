//! 按版本查看游戏日志
//!
//! 日志目录规则:
//! - 开启版本隔离: `<数据目录>/instances/<版本ID>/logs`
//! - 未开启版本隔离: `<游戏目录>/logs` (所有未隔离版本共用)
//!
//! 只读取 `.log` 文件, 且限制单次读取大小, 避免超大日志把界面卡死.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;

use crate::commands::database::DatabaseAppState;

#[derive(Debug, Clone, Serialize)]
pub struct VersionLogFile {
    pub name: String,
    pub size: u64,
    pub modified: String,
    pub is_latest: bool,
}

fn logs_dir(version_id: &str, game_directory: &str, isolated: bool) -> PathBuf {
    let base = crate::utils::get_app_base_dir();
    if isolated {
        crate::utils::ensure_instance_data_dir(version_id).join("logs")
    } else {
        crate::utils::resolve_game_dir(&base, game_directory).join("logs")
    }
}

fn version_is_isolated(db_state: &State<'_, DatabaseAppState>, version_id: &str) -> bool {
    let guard = db_state.database.lock();
    guard
        .as_ref()
        .and_then(|db| db.get_version_isolation(version_id).ok())
        .unwrap_or(false)
}

fn read_game_directory(
    config_state: &State<'_, crate::commands::config::AppState>,
) -> Result<String, String> {
    let config = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?;
    Ok(config.game.game_directory.clone())
}

/// 列出某个版本可查看的日志文件
#[tauri::command]
pub fn list_version_logs(
    db_state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
    version_id: String,
) -> Result<Vec<VersionLogFile>, String> {
    let game_directory = read_game_directory(&config_state)?;
    let isolated = version_is_isolated(&db_state, &version_id);
    let dir = logs_dir(&version_id, &game_directory, isolated);

    if !dir.exists() {
        return Ok(Vec::new());
    }

    let entries = std::fs::read_dir(&dir).map_err(|e| format!("读取日志目录失败: {}", e))?;
    let mut files: Vec<VersionLogFile> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n.to_string(),
            None => continue,
        };
        if !name.to_lowercase().ends_with(".log") {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let modified = meta
            .modified()
            .ok()
            .map(|t| {
                let datetime: chrono::DateTime<chrono::Local> = t.into();
                datetime.format("%Y-%m-%d %H:%M:%S").to_string()
            })
            .unwrap_or_default();
        files.push(VersionLogFile {
            is_latest: name.eq_ignore_ascii_case("latest.log"),
            name,
            size: meta.len(),
            modified,
        });
    }

    // latest.log 置顶, 其余按修改时间从新到旧
    files.sort_by(|a, b| {
        b.is_latest
            .cmp(&a.is_latest)
            .then_with(|| b.modified.cmp(&a.modified))
    });
    Ok(files)
}

/// 读取日志文件内容 (只返回末尾若干行, 防止超大文件卡死界面)
#[tauri::command]
pub fn read_version_log(
    db_state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
    version_id: String,
    file_name: String,
    max_lines: Option<usize>,
) -> Result<String, String> {
    // 仅允许读取日志目录下的 .log 文件, 拒绝路径分隔符
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return Err("非法日志文件名".to_string());
    }
    if !file_name.to_lowercase().ends_with(".log") {
        return Err("只支持读取 .log 日志文件".to_string());
    }

    let game_directory = read_game_directory(&config_state)?;
    let isolated = version_is_isolated(&db_state, &version_id);
    let dir = logs_dir(&version_id, &game_directory, isolated);
    let path = dir.join(&file_name);
    if !path.exists() {
        return Err(format!("日志文件不存在: {}", file_name));
    }

    // 安全检查: 规范化后必须仍在日志目录内
    let canonical_dir = dir.canonicalize().map_err(|e| e.to_string())?;
    let canonical_file = path.canonicalize().map_err(|e| e.to_string())?;
    if !canonical_file.starts_with(&canonical_dir) {
        return Err("非法日志路径".to_string());
    }

    let size = std::fs::metadata(&canonical_file)
        .map_err(|e| format!("读取日志信息失败: {}", e))?
        .len();
    // 只读取末尾 512KB, 足够显示最新内容
    const MAX_BYTES: u64 = 512 * 1024;
    let mut content = read_tail(&canonical_file, size, MAX_BYTES)?;

    let limit = max_lines.unwrap_or(1500).clamp(100, 5000);
    let lines: Vec<&str> = content.lines().collect();
    if lines.len() > limit {
        content = lines[lines.len() - limit..].join("\n");
    }
    Ok(content)
}

fn read_tail(path: &Path, file_size: u64, max_bytes: u64) -> Result<String, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(|e| format!("打开日志失败: {}", e))?;
    if file_size > max_bytes {
        file.seek(SeekFrom::Start(file_size - max_bytes))
            .map_err(|e| format!("定位日志失败: {}", e))?;
    }
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)
        .map_err(|e| format!("读取日志失败: {}", e))?;
    // 日志统一按 UTF-8 输出; 极少数旧版本可能是 GBK, 用替换字符兜底
    Ok(String::from_utf8_lossy(&buf).to_string())
}

/// 打开该版本的日志目录
#[tauri::command]
pub fn open_version_logs_dir(
    db_state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
    version_id: String,
) -> Result<(), String> {
    let game_directory = read_game_directory(&config_state)?;
    let isolated = version_is_isolated(&db_state, &version_id);
    let dir = logs_dir(&version_id, &game_directory, isolated);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建日志目录失败: {}", e))?;

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
