use crate::utils::logger::{
    get_log_level, init_logger, LogConfig, LogFormat, LogLevel, LogPerformanceMetrics,
    LogStats, LOG_MANAGER,
};
use serde::{Deserialize, Serialize};
use std::result::Result as StdResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogConfigDto {
    pub level: String,
    pub format: String,
    pub file_enabled: bool,
    pub file_path: String,
    pub max_file_size: u64,
    pub max_backup_files: usize,
    pub console_enabled: bool,
    pub ansi_colors: bool,
    pub show_thread_ids: bool,
    pub show_file_line: bool,
    pub rotation: String,
    pub span_config: SpanConfigDto,
    pub module_filters: Vec<String>,
    pub compress_old_logs: bool,
    pub enable_desensitization: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpanConfigDto {
    pub new: bool,
    pub enter: bool,
    pub exit: bool,
    pub close: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogQueryOptions {
    pub level: Option<String>,
    pub min_time: Option<String>,
    pub max_time: Option<String>,
    pub limit: Option<usize>,
}

impl From<LogConfigDto> for LogConfig {
    fn from(dto: LogConfigDto) -> Self {
        Self {
            level: dto.level,
            format: LogFormat::from_str(&dto.format),
            file_enabled: dto.file_enabled,
            file_path: dto.file_path,
            max_file_size: dto.max_file_size,
            max_backup_files: dto.max_backup_files,
            console_enabled: dto.console_enabled,
            ansi_colors: dto.ansi_colors,
            show_thread_ids: dto.show_thread_ids,
            show_file_line: dto.show_file_line,
            rotation: match dto.rotation.as_str() {
                "never" => crate::utils::logger::RotationStrategy::Never,
                "hourly" => crate::utils::logger::RotationStrategy::Hourly,
                "daily" => crate::utils::logger::RotationStrategy::Daily,
                "size" => crate::utils::logger::RotationStrategy::Size(dto.max_file_size),
                _ => crate::utils::logger::RotationStrategy::default(),
            },
            span_config: crate::utils::logger::SpanConfig {
                new: dto.span_config.new,
                enter: dto.span_config.enter,
                exit: dto.span_config.exit,
                close: dto.span_config.close,
            },
            module_filters: dto.module_filters,
            compress_old_logs: dto.compress_old_logs,
            enable_desensitization: dto.enable_desensitization,
        }
    }
}

impl From<LogConfig> for LogConfigDto {
    fn from(config: LogConfig) -> Self {
        Self {
            level: config.level,
            format: config.format.as_str().to_string(),
            file_enabled: config.file_enabled,
            file_path: config.file_path,
            max_file_size: config.max_file_size,
            max_backup_files: config.max_backup_files,
            console_enabled: config.console_enabled,
            ansi_colors: config.ansi_colors,
            show_thread_ids: config.show_thread_ids,
            show_file_line: config.show_file_line,
            rotation: config.rotation.as_str().to_string(),
            span_config: SpanConfigDto {
                new: config.span_config.new,
                enter: config.span_config.enter,
                exit: config.span_config.exit,
                close: config.span_config.close,
            },
            module_filters: config.module_filters,
            compress_old_logs: config.compress_old_logs,
            enable_desensitization: config.enable_desensitization,
        }
    }
}

#[tauri::command]
pub async fn init_logger_command() -> StdResult<(), String> {
    init_logger().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn get_log_config_command() -> StdResult<LogConfigDto, String> {
    Ok(LogConfigDto::from(LOG_MANAGER.get_config()))
}

#[tauri::command]
pub async fn update_log_config_command(config: LogConfigDto) -> StdResult<(), String> {
    LOG_MANAGER
        .update_config(LogConfig::from(config))
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn set_log_level_command(level: String) -> StdResult<(), String> {
    LOG_MANAGER
        .set_level(level).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn get_current_log_level_command() -> String {
    get_log_level()
}

#[tauri::command]
pub async fn get_preset_levels_command() -> Vec<String> {
    vec![
        "trace".to_string(),
        "debug".to_string(),
        "info".to_string(),
        "warn".to_string(),
        "error".to_string(),
    ]
}

#[tauri::command]
pub async fn get_preset_formats_command() -> Vec<String> {
    vec!["pretty".to_string(), "json".to_string(), "compact".to_string()]
}

#[tauri::command]
pub async fn get_preset_rotations_command() -> Vec<String> {
    vec!["never".to_string(), "hourly".to_string(), "daily".to_string(), "size".to_string()]
}

/// 游戏日志目录: 与 game_launcher 写入位置一致 (数据目录下的 logs)
fn game_logs_dir() -> std::path::PathBuf {
    crate::utils::get_app_base_dir().join("logs")
}

/// 收集游戏日志 (game_*.log), 按修改时间从新到旧
fn collect_game_log_files() -> Vec<String> {
    let dir = game_logs_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };

    let mut files: Vec<(u64, String)> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("game_") && name.ends_with(".log")
        })
        .map(|entry| {
            let path = entry.path().to_string_lossy().to_string();
            (file_mtime_secs(&path), path)
        })
        .collect();

    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, path)| path).collect()
}

fn file_mtime_secs(path: &str) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 直接按行读取日志文件 (用于游戏日志, 不受 LOG_MANAGER 日志目录限制)
fn read_file_lines(path: &str, max_lines: usize) -> StdResult<Vec<String>, String> {
    let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
    if lines.len() > max_lines {
        let start = lines.len() - max_lines;
        lines.drain(0..start);
    }
    Ok(lines)
}

#[tauri::command]
pub async fn read_recent_logs_command(lines: Option<usize>) -> StdResult<Vec<String>, String> {
    let max_lines = lines.unwrap_or(100);

    // 启动器日志与游戏日志 (game_*.log) 都可能是最新写入的, 按修改时间取最新一个
    let launcher_files = LOG_MANAGER.get_log_files().unwrap_or_default();
    let game_files = collect_game_log_files();

    let launcher_newest = launcher_files.first().cloned();
    let game_newest = game_files.first().cloned();

    match (launcher_newest, game_newest) {
        (Some(launcher), Some(game)) => {
            if file_mtime_secs(&game) >= file_mtime_secs(&launcher) {
                read_file_lines(&game, max_lines)
            } else {
                LOG_MANAGER
                    .read_log_file(&launcher, max_lines)
                    .map_err(|e| e.to_string())
            }
        }
        (Some(launcher), None) => LOG_MANAGER
            .read_log_file(&launcher, max_lines)
            .map_err(|e| e.to_string()),
        (None, Some(game)) => read_file_lines(&game, max_lines),
        (None, None) => Ok(vec![]),
    }
}

#[tauri::command]
pub async fn read_specific_log_file_command(
    file_path: String,
    lines: Option<usize>,
) -> StdResult<Vec<String>, String> {
    let max_lines = lines.unwrap_or(100);
    // 游戏日志不在 LOG_MANAGER 的托管目录内, 读取失败时直接读文件
    match LOG_MANAGER.read_log_file(&file_path, max_lines) {
        Ok(lines) => Ok(lines),
        Err(_) => read_file_lines(&file_path, max_lines),
    }
}

#[tauri::command]
pub async fn query_logs_command(options: LogQueryOptions) -> StdResult<Vec<String>, String> {
    let level = options.level.map(|l| LogLevel::from_str(&l));
    let limit = options.limit.unwrap_or(100);
    LOG_MANAGER
        .query_logs(level, options.min_time.as_deref(), options.max_time.as_deref(), limit).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn flush_logs_command() {
    LOG_MANAGER.flush();
}

#[tauri::command]
pub async fn cleanup_old_logs_command() -> StdResult<Vec<String>, String> {
    LOG_MANAGER.cleanup_old_logs().map_err(|e| e.to_string())
}

/// 合并启动器日志与游戏日志, 按修改时间从新到旧
fn all_log_files() -> Vec<String> {
    let mut files: Vec<(u64, String)> = LOG_MANAGER
        .get_log_files()
        .unwrap_or_default()
        .into_iter()
        .map(|p| (file_mtime_secs(&p), p))
        .chain(
            collect_game_log_files()
                .into_iter()
                .map(|p| (file_mtime_secs(&p), p)),
        )
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, p)| p).collect()
}

#[tauri::command]
pub async fn clear_logs_command() -> StdResult<Vec<String>, String> {
    let mut removed = vec![];

    for file in all_log_files() {
        std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        removed.push(file);
    }

    Ok(removed)
}

#[tauri::command]
pub async fn export_logs_command(export_path: String, compress: bool) -> StdResult<(), String> {
    let log_files = all_log_files();

    if compress {
        // Stub #13 修复: 压缩模式 - 将所有日志文件打包为单个 ZIP 归档
        use std::fs::File;
        use std::io::{Read, Write};
        use zip::ZipWriter;
        use zip::write::SimpleFileOptions;

        let export_path_buf = std::path::PathBuf::from(&export_path);

        // 若父目录不存在则创建
        if let Some(parent) = export_path_buf.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }

        let zip_file = File::create(&export_path_buf).map_err(|e| e.to_string())?;
        let mut zip = ZipWriter::new(zip_file);
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        for file in log_files {
            let src = std::path::PathBuf::from(&file);
            let entry_name = src
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("log.txt")
                .to_string();

            zip.start_file(&entry_name, options)
                .map_err(|e| e.to_string())?;

            let mut f = File::open(&src).map_err(|e| e.to_string())?;
            let mut buf = Vec::new();
            f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            zip.write_all(&buf).map_err(|e| e.to_string())?;
        }

        zip.finish().map_err(|e| e.to_string())?;
    } else {
        // 非压缩模式: 复制日志文件到目标目录
        let export_dir = std::path::PathBuf::from(&export_path);

        if !export_dir.exists() {
            std::fs::create_dir_all(&export_dir).map_err(|e| e.to_string())?;
        }

        for file in log_files {
            let src = std::path::PathBuf::from(&file);
            if let Some(file_name) = src.file_name() {
                let dest = export_dir.join(file_name);
                std::fs::copy(&src, &dest).map_err(|e| e.to_string())?;
            }
        }
    }

    Ok(())
}

#[tauri::command]
pub async fn get_log_files_command() -> StdResult<Vec<String>, String> {
    Ok(all_log_files())
}

#[tauri::command]
pub async fn get_log_file_path_command() -> String {
    LOG_MANAGER.get_config().file_path
}

#[tauri::command]
pub async fn get_log_stats_command() -> LogStats {
    LOG_MANAGER.get_stats()
}

#[tauri::command]
pub async fn get_log_performance_metrics_command() -> LogPerformanceMetrics {
    LOG_MANAGER.get_performance_metrics()
}

#[tauri::command]
pub async fn is_logger_initialized_command() -> bool {
    LOG_MANAGER.is_initialized()
}

#[tauri::command]
pub async fn desensitize_text_command(text: String) -> String {
    LOG_MANAGER.desensitize(&text)
}
