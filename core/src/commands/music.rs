//! 背景音乐播放器命令
//!
//! 音乐目录固定为 `<ZTY>/music`:
//! - 启动器默认不创建该目录, 仅在用户于工具箱开启背景音乐功能后创建
//! - 仅识别 `.mp3` 文件, 上传同样只接受 mp3
//! - 所有文件路径均校验在 music 目录内, 防止路径穿越

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::command;

use crate::utils::{get_app_base_dir, validate_path_within};

const MUSIC_DIR_NAME: &str = "music";

#[derive(Serialize)]
pub struct MusicTrack {
    pub name: String,
    pub path: String,
    pub size: u64,
}

fn music_dir() -> PathBuf {
    get_app_base_dir().join(MUSIC_DIR_NAME)
}

fn is_mp3(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("mp3"))
        .unwrap_or(false)
}

/// 要求音乐目录已存在 (即用户已开启该功能), 返回目录路径
fn require_music_dir() -> Result<PathBuf, String> {
    let dir = music_dir();
    if !dir.is_dir() {
        return Err("背景音乐播放器尚未开启".to_string());
    }
    Ok(dir)
}

/// 校验路径位于 music 目录内且为 mp3 文件
fn validate_track_path(path: &str) -> Result<PathBuf, String> {
    let dir = require_music_dir()?;
    let canonical = validate_path_within(&dir, Path::new(path))
        .map_err(|e| format!("路径校验失败: {}", e))?;
    if !canonical.is_file() {
        return Err("音乐文件不存在".to_string());
    }
    if !is_mp3(&canonical) {
        return Err("仅支持 mp3 格式音频".to_string());
    }
    Ok(canonical)
}

fn collect_tracks(dir: &Path) -> Result<Vec<MusicTrack>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("读取音乐目录失败: {}", e))?;
    let mut tracks = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !is_mp3(&path) {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if !metadata.is_file() {
            continue;
        }
        tracks.push(MusicTrack {
            name: entry.file_name().to_string_lossy().to_string(),
            path: path.to_string_lossy().to_string(),
            size: metadata.len(),
        });
    }

    tracks.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(tracks)
}

/// 开启背景音乐: 创建 `<ZTY>/music` 目录并返回其路径
#[command]
pub fn music_enable() -> Result<String, String> {
    let dir = music_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建音乐目录失败: {}", e))?;
    tracing::info!("背景音乐目录已创建: {:?}", dir);
    Ok(dir.to_string_lossy().to_string())
}

/// 获取音乐目录路径 (不创建目录)
#[command]
pub fn music_get_dir() -> String {
    music_dir().to_string_lossy().to_string()
}

/// 判断背景音乐功能是否已开启 (音乐目录是否存在)
#[command]
pub fn music_is_enabled() -> bool {
    music_dir().is_dir()
}

/// 列出音乐目录内的 mp3 文件 (目录不存在时返回空列表, 不创建目录)
#[command]
pub fn music_list() -> Result<Vec<MusicTrack>, String> {
    let dir = music_dir();
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    collect_tracks(&dir)
}

/// 读取 mp3 原始字节, 供前端创建 Blob 播放 (异步读取, 避免占用主线程)
#[command]
pub async fn music_read(path: String) -> Result<tauri::ipc::Response, String> {
    let canonical = validate_track_path(&path)?;
    let bytes = tokio::fs::read(&canonical)
        .await
        .map_err(|e| format!("读取音乐文件失败: {}", e))?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// 导入本地 mp3 到音乐目录, 返回最新列表
#[command]
pub async fn music_import(source: String) -> Result<Vec<MusicTrack>, String> {
    let src = Path::new(&source);
    if !src.is_file() {
        return Err("选择的文件不存在".to_string());
    }
    if !is_mp3(src) {
        return Err("仅支持上传 mp3 格式音频".to_string());
    }

    let dir = require_music_dir()?;
    let file_name = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "无法解析文件名".to_string())?;
    let stem = src
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("music")
        .to_string();

    let mut target = dir.join(file_name);
    if target.exists() {
        // 同名文件已存在时追加序号, 避免覆盖用户已有音乐
        let mut index = 1;
        loop {
            let candidate = dir.join(format!("{} ({}).mp3", stem, index));
            if !candidate.exists() {
                target = candidate;
                break;
            }
            index += 1;
        }
    }

    tokio::fs::copy(src, &target)
        .await
        .map_err(|e| format!("导入音乐失败: {}", e))?;
    tracing::info!("已导入背景音乐: {:?}", target);
    collect_tracks(&dir)
}

/// 删除音乐目录内的 mp3, 返回最新列表
#[command]
pub fn music_delete(path: String) -> Result<Vec<MusicTrack>, String> {
    let canonical = validate_track_path(&path)?;
    fs::remove_file(&canonical).map_err(|e| format!("删除音乐失败: {}", e))?;
    let dir = require_music_dir()?;
    collect_tracks(&dir)
}

/// 在系统文件管理器中打开音乐目录
#[command]
pub fn music_open_folder() -> Result<String, String> {
    let dir = require_music_dir()?;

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

    Ok(dir.to_string_lossy().to_string())
}
