//! 截图管理。
//!
//! 截图有两个来源:
//! 1. Minecraft 游戏目录下的 `screenshots/` (游戏内 F2 截图)
//! 2. ZTY 数据目录下的 `screenshots/` (悬浮工具箱截图)
//!
//! 图片通过 base64 data URL 返回给前端。Tauri 的资源协议需要额外配置 CSP 与
//! 白名单, 直接返回 data URL 更省事, 也避免前端拿到任意文件读取能力。

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;
use tracing::{info, warn};

const IMAGE_EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

#[derive(Debug, Serialize)]
pub struct ScreenshotEntry {
    pub path: String,
    pub name: String,
    pub size: u64,
    /// RFC3339 修改时间
    pub modified: String,
    pub width: u32,
    pub height: u32,
    /// "game" 或 "overlay"
    pub source: String,
}

/// 列出全部截图 (按修改时间倒序)。
#[tauri::command]
pub async fn list_screenshots(
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<Vec<ScreenshotEntry>, String> {
    let data_dir = crate::utils::get_app_base_dir();
    let game_directory = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .game
        .game_directory;

    let roots = vec![
        (
            crate::utils::resolve_game_dir(&data_dir, &game_directory).join("screenshots"),
            "game",
        ),
        (data_dir.join("screenshots"), "overlay"),
    ];

    tokio::task::spawn_blocking(move || {
        let mut entries: Vec<ScreenshotEntry> = Vec::new();
        for (dir, source) in roots {
            if !dir.is_dir() {
                continue;
            }
            let read_dir = match std::fs::read_dir(&dir) {
                Ok(read_dir) => read_dir,
                Err(e) => {
                    warn!("读取截图目录 {:?} 失败: {}", dir, e);
                    continue;
                }
            };
            for entry in read_dir.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default();
                if !IMAGE_EXTENSIONS.contains(&ext.as_str()) {
                    continue;
                }
                let metadata = match entry.metadata() {
                    Ok(metadata) => metadata,
                    Err(_) => continue,
                };
                let modified = metadata
                    .modified()
                    .map(|t| {
                        let dt: chrono::DateTime<chrono::Local> = t.into();
                        dt.to_rfc3339()
                    })
                    .unwrap_or_default();
                let (width, height) = image::image_dimensions(&path).unwrap_or((0, 0));
                entries.push(ScreenshotEntry {
                    path: path.to_string_lossy().into_owned(),
                    name: path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string(),
                    size: metadata.len(),
                    modified,
                    width,
                    height,
                    source: source.to_string(),
                });
            }
        }

        entries.sort_by(|a, b| b.modified.cmp(&a.modified));
        info!("共找到 {} 张截图", entries.len());
        Ok(entries)
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 校验截图路径: 只允许读取/删除截图根目录下的文件, 防止越权访问。
fn validate_screenshot_path(
    raw: &str,
    config_state: &State<'_, crate::commands::config::AppState>,
) -> Result<PathBuf, String> {
    let path = PathBuf::from(raw);
    if !path.is_file() {
        return Err("截图文件不存在".to_string());
    }
    let canonical = path
        .canonicalize()
        .map_err(|e| format!("无法解析截图路径: {}", e))?;

    let data_dir = crate::utils::get_app_base_dir();
    let game_directory = config_state
        .config_manager
        .get_config()
        .map(|c| c.game.game_directory)
        .unwrap_or_else(|_| ".minecraft".to_string());
    let roots = [
        crate::utils::resolve_game_dir(&data_dir, &game_directory).join("screenshots"),
        data_dir.join("screenshots"),
    ];

    for root in roots {
        if let Ok(root) = root.canonicalize() {
            if canonical.starts_with(&root) {
                return Ok(canonical);
            }
        }
    }
    Err("截图路径不在允许的目录内".to_string())
}

/// 生成截图缩略图, 返回 data URL。
///
/// 解码失败时退回原图 (仍以 data URL 返回), 保证不会因为个别损坏文件整页空白。
#[tauri::command]
pub async fn get_screenshot_thumbnail(
    config_state: State<'_, crate::commands::config::AppState>,
    path: String,
    max_width: Option<u32>,
) -> Result<String, String> {
    let max_width = max_width.unwrap_or(360).clamp(64, 2048);
    let validated = validate_screenshot_path(&path, &config_state)?;

    tokio::task::spawn_blocking(move || -> Result<String, String> {
        use base64::Engine;
        if let Ok(img) = image::open(&validated) {
            if img.width() > max_width {
                let ratio = max_width as f32 / img.width() as f32;
                let height = (img.height() as f32 * ratio).max(1.0) as u32;
                let thumb = img.resize(max_width, height, image::imageops::FilterType::Triangle);
                let mut buffer = std::io::Cursor::new(Vec::new());
                if thumb
                    .write_to(&mut buffer, image::ImageFormat::Png)
                    .is_ok()
                {
                    let encoded =
                        base64::engine::general_purpose::STANDARD.encode(buffer.into_inner());
                    return Ok(format!("data:image/png;base64,{}", encoded));
                }
            }
        }

        let bytes = std::fs::read(&validated).map_err(|e| format!("读取截图失败: {}", e))?;
        let mime = match validated
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("jpg") | Some("jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            _ => "image/png",
        };
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        Ok(format!("data:{};base64,{}", mime, encoded))
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 删除一张截图。
#[tauri::command]
pub async fn delete_screenshot(
    config_state: State<'_, crate::commands::config::AppState>,
    path: String,
) -> Result<(), String> {
    let validated = validate_screenshot_path(&path, &config_state)?;
    tokio::task::spawn_blocking(move || {
        std::fs::remove_file(&validated).map_err(|e| format!("删除截图失败: {}", e))
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 在系统文件管理器中打开截图目录。
#[tauri::command]
pub fn open_screenshots_folder(
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<String, String> {
    let data_dir = crate::utils::get_app_base_dir();
    let game_directory = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .game
        .game_directory;
    let dir = crate::utils::resolve_game_dir(&data_dir, &game_directory).join("screenshots");
    if !dir.is_dir() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("创建截图目录失败: {}", e))?;
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }

    Ok(dir.to_string_lossy().into_owned())
}

/// 用系统默认程序打开一张截图。
#[tauri::command]
pub fn open_screenshot(
    config_state: State<'_, crate::commands::config::AppState>,
    path: String,
) -> Result<(), String> {
    let validated = validate_screenshot_path(&path, &config_state)?;

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(&validated)
            .spawn()
            .map_err(|e| format!("打开截图失败: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&validated)
            .spawn()
            .map_err(|e| format!("打开截图失败: {}", e))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&validated)
            .spawn()
            .map_err(|e| format!("打开截图失败: {}", e))?;
    }

    Ok(())
}

// 保留一个只按路径判断的辅助函数, 供未来复用 (当前未被命令直接调用)
#[allow(dead_code)]
fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}
