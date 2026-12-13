//! 文件操作命令
//!
//! Bug-024 修复：所有文件操作均进行路径越界校验。
//! 仅允许访问应用基础目录（ZTY）及其子目录，防止路径穿越攻击
//! 和前端任意读写系统文件。

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::command;

use crate::utils::{get_app_base_dir, validate_path_within, atomic_write, SecurityError};

#[derive(Serialize)]
pub struct FileInfo {
    pub path: String,
    pub is_file: bool,
    pub is_dir: bool,
    pub size: u64,
    pub exists: bool,
}

#[derive(Serialize)]
pub struct DirectoryEntry {
    pub name: String,
    pub path: String,
    pub is_file: bool,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(thiserror::Error, Debug)]
pub enum FileError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Path error: {0}")]
    Path(String),
}

impl Serialize for FileError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl From<SecurityError> for FileError {
    fn from(e: SecurityError) -> Self {
        FileError::Path(e.to_string())
    }
}

/// 获取允许访问的根目录列表
///
/// 当前仅允许应用基础目录（ZTY），其中包含 .minecraft、配置文件等。
/// 如需扩展（如 Java 目录），应在此处添加显式允许项。
fn allowed_roots() -> Vec<PathBuf> {
    vec![get_app_base_dir()]
}

/// 校验路径是否在允许的根目录内
///
/// 返回 canonicalize 后的安全路径。若路径越界则返回 Path 错误。
fn validate_file_path(input: &str) -> Result<PathBuf, FileError> {
    let target = Path::new(input);
    let mut last_err: Option<String> = None;

    for root in allowed_roots() {
        match validate_path_within(&root, target) {
            Ok(canonical) => return Ok(canonical),
            Err(e) => last_err = Some(e.to_string()),
        }
    }

    Err(FileError::Path(format!(
        "路径不在允许的目录范围内: {} ({})",
        input,
        last_err.unwrap_or_else(|| "未知原因".to_string())
    )))
}

/// 校验源路径和目标路径均在允许范围内（用于 copy/move）
fn validate_two_paths(source: &str, destination: &str) -> Result<(PathBuf, PathBuf), FileError> {
    let src = validate_file_path(source)?;
    let dst = validate_file_path(destination)?;
    Ok((src, dst))
}

#[command]
pub fn get_file_info(path: String) -> Result<FileInfo, FileError> {
    let canonical = validate_file_path(&path)?;
    let metadata = fs::metadata(&canonical)?;

    Ok(FileInfo {
        path: canonical.to_string_lossy().to_string(),
        is_file: metadata.is_file(),
        is_dir: metadata.is_dir(),
        size: metadata.len(),
        exists: true,
    })
}

#[command]
pub fn read_text_file(path: String) -> Result<String, FileError> {
    let canonical = validate_file_path(&path)?;
    Ok(fs::read_to_string(canonical)?)
}

#[command]
pub fn write_text_file(path: String, content: String) -> Result<(), FileError> {
    let canonical = validate_file_path(&path)?;
    // S-06 修复: 使用原子写入 (先写临时文件再 rename), 防止崩溃/断电导致文件半写损坏
    atomic_write(&canonical, content.as_bytes())?;
    Ok(())
}

/// 导出设置文件
///
/// 路径必须来自 save_file_dialog 的用户选择 (一次性白名单),
/// 否则拒绝写入, 避免前端任意路径写入.
#[command]
pub fn export_settings_file(path: String, content: String) -> Result<(), FileError> {
    if !crate::commands::dialog::take_approved_save_path(&path) {
        return Err(FileError::Path(
            "导出路径未经保存对话框授权".to_string(),
        ));
    }

    let target = Path::new(&path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    atomic_write(target, content.as_bytes())?;
    Ok(())
}

#[command]
pub fn read_binary_file(path: String) -> Result<Vec<u8>, FileError> {
    let canonical = validate_file_path(&path)?;
    Ok(fs::read(canonical)?)
}

#[command]
pub fn write_binary_file(path: String, content: Vec<u8>) -> Result<(), FileError> {
    let canonical = validate_file_path(&path)?;
    // S-06 修复: 使用原子写入 (先写临时文件再 rename), 防止崩溃/断电导致文件半写损坏
    atomic_write(&canonical, &content)?;
    Ok(())
}

#[command]
pub fn list_directory(path: String) -> Result<Vec<DirectoryEntry>, FileError> {
    let canonical = validate_file_path(&path)?;
    let mut entries = Vec::new();

    for entry in fs::read_dir(&canonical)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        let entry_path = entry.path();

        entries.push(DirectoryEntry {
            name: entry.file_name().to_string_lossy().to_string(),
            path: entry_path.to_string_lossy().to_string(),
            is_file: metadata.is_file(),
            is_dir: metadata.is_dir(),
            size: metadata.len(),
        });
    }

    Ok(entries)
}

#[command]
pub fn create_directory(path: String) -> Result<(), FileError> {
    let canonical = validate_file_path(&path)?;
    fs::create_dir_all(canonical)?;
    Ok(())
}

#[command]
pub fn delete_file(path: String) -> Result<(), FileError> {
    let canonical = validate_file_path(&path)?;
    if canonical.is_dir() {
        fs::remove_dir_all(canonical)?;
    } else {
        fs::remove_file(canonical)?;
    }
    Ok(())
}

#[command]
pub fn copy_file(source: String, destination: String) -> Result<(), FileError> {
    let (src, dst) = validate_two_paths(&source, &destination)?;
    fs::copy(src, &dst)?;
    Ok(())
}

#[command]
pub fn move_file(source: String, destination: String) -> Result<(), FileError> {
    let (src, dst) = validate_two_paths(&source, &destination)?;
    fs::rename(src, dst)?;
    Ok(())
}

#[command]
pub fn file_exists(path: String) -> Result<bool, FileError> {
    let canonical = validate_file_path(&path)?;
    Ok(canonical.exists())
}

#[command]
pub fn is_directory(path: String) -> Result<bool, FileError> {
    let canonical = validate_file_path(&path)?;
    Ok(canonical.is_dir())
}

#[command]
pub fn get_file_size(path: String) -> Result<u64, FileError> {
    let canonical = validate_file_path(&path)?;
    let metadata = fs::metadata(canonical)?;
    Ok(metadata.len())
}
