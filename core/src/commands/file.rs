use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use tauri::command;

use crate::utils::{get_app_base_dir, validate_path_within, atomic_write, SecurityError};

const MAX_TEXT_READ_BYTES: u64 = 2 * 1024 * 1024;
const MAX_BINARY_READ_BYTES: u64 = 20 * 1024 * 1024;

const WRITABLE_SUBDIRS: &[&str] = &[
    "screenshots",
    "logs",
    "theme-packs",
    "downloads",
    "music",
];

fn is_protected_file_name(lower: &str) -> bool {
    lower == "master.key"
        || lower == "master.salt"
        || lower == "accounts.json"
        || lower == "accounts.lock"
        || lower.starts_with("ms_accounts.json")
        || lower.starts_with("yggdrasil_accounts.json")
        || lower == "yggdrasil_accounts.lock"
        || lower.starts_with("zty_launcher.db")
        || lower.starts_with("data.db")
}

fn is_protected_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    is_protected_file_name(&lower) || lower == "config" || lower == ".minecraft"
}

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

fn allowed_roots() -> Vec<PathBuf> {
    vec![get_app_base_dir()]
}

fn relative_path_ci(target: &Path, root: &Path) -> Option<PathBuf> {
    let t: Vec<_> = target.components().collect();
    let r: Vec<_> = root.components().collect();
    if t.len() < r.len() {
        return None;
    }
    for i in 0..r.len() {
        let a = t[i].as_os_str().to_string_lossy().to_lowercase();
        let b = r[i].as_os_str().to_string_lossy().to_lowercase();
        if a != b {
            return None;
        }
    }
    let mut out = PathBuf::new();
    for comp in &t[r.len()..] {
        out.push(comp.as_os_str());
    }
    Some(out)
}

fn check_protected_components(canonical: &Path, canonical_root: &Path) -> Result<(), FileError> {
    let rel = relative_path_ci(canonical, canonical_root)
        .ok_or_else(|| FileError::Path("路径不在允许的目录范围内".to_string()))?;
    if let Some(Component::Normal(first)) = rel.components().next() {
        let first_str = first.to_string_lossy().to_ascii_lowercase();
        if is_protected_name(&first_str) {
            return Err(FileError::Path("禁止访问受保护的应用数据".to_string()));
        }
    }
    for comp in rel.components() {
        if let Component::Normal(name) = comp {
            let lower = name.to_string_lossy().to_ascii_lowercase();
            if is_protected_file_name(&lower) {
                return Err(FileError::Path("禁止访问受保护的应用数据".to_string()));
            }
        }
    }
    Ok(())
}

fn validate_file_path(input: &str) -> Result<PathBuf, FileError> {
    let target = Path::new(input);
    let mut last_err: Option<String> = None;

    for root in allowed_roots() {
        match validate_path_within(&root, target) {
            Ok(canonical) => {
                let canonical_root = root
                    .canonicalize()
                    .unwrap_or_else(|_| root.clone());
                check_protected_components(&canonical, &canonical_root)?;
                return Ok(canonical);
            }
            Err(e) => last_err = Some(e.to_string()),
        }
    }

    for root in crate::commands::dialog::approved_directory_roots() {
        if let Ok(canonical) = validate_path_within(&root, target) {
            let canonical_root = root
                .canonicalize()
                .unwrap_or_else(|_| root.clone());
            check_protected_components(&canonical, &canonical_root)?;
            return Ok(canonical);
        }
    }

    Err(FileError::Path(format!(
        "路径不在允许的目录范围内: {} ({})",
        input,
        last_err.unwrap_or_else(|| "未知原因".to_string())
    )))
}

fn validate_writable_path(input: &str) -> Result<PathBuf, FileError> {
    let canonical = validate_file_path(input)?;
    for root in crate::commands::dialog::approved_directory_roots() {
        if let Ok(canonical_root) = root.canonicalize() {
            if relative_path_ci(&canonical, &canonical_root).is_some() {
                return Ok(canonical);
            }
        }
    }
    let root = get_app_base_dir()
        .canonicalize()
        .map_err(|e| FileError::Path(format!("应用目录不可用: {}", e)))?;
    let rel = relative_path_ci(&canonical, &root)
        .ok_or_else(|| FileError::Path("路径不在允许写入的目录范围内".to_string()))?;
    let Some(Component::Normal(first)) = rel.components().next() else {
        return Err(FileError::Path("不允许直接修改应用根目录".to_string()));
    };
    let first_str = first.to_string_lossy().to_ascii_lowercase();
    if !WRITABLE_SUBDIRS.iter().any(|d| *d == first_str) {
        return Err(FileError::Path(format!(
            "只允许写入以下目录: {}",
            WRITABLE_SUBDIRS.join(", ")
        )));
    }
    Ok(canonical)
}

fn validate_two_writable_paths(
    source: &str,
    destination: &str,
) -> Result<(PathBuf, PathBuf), FileError> {
    let src = validate_writable_path(source)?;
    let dst = validate_writable_path(destination)?;
    Ok((src, dst))
}

async fn run_blocking<F, T>(f: F) -> Result<T, FileError>
where
    F: FnOnce() -> Result<T, FileError> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| FileError::Path(format!("文件操作任务失败: {}", e)))?
}

fn read_limited(path: &Path, max_bytes: u64) -> Result<Vec<u8>, FileError> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(FileError::Path("目标不是文件".to_string()));
    }
    if metadata.len() > max_bytes {
        return Err(FileError::Path(format!(
            "文件过大 ({} 字节)，超过读取上限 {} 字节",
            metadata.len(),
            max_bytes
        )));
    }
    let file = fs::File::open(path)?;
    let mut buf = Vec::new();
    file.take(max_bytes.saturating_add(1)).read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        return Err(FileError::Path(format!(
            "文件过大，超过读取上限 {} 字节",
            max_bytes
        )));
    }
    Ok(buf)
}

#[command]
pub async fn get_file_info(path: String) -> Result<FileInfo, FileError> {
    run_blocking(move || {
        let canonical = validate_file_path(&path)?;
        let metadata = fs::metadata(&canonical)?;

        Ok(FileInfo {
            path: canonical.to_string_lossy().to_string(),
            is_file: metadata.is_file(),
            is_dir: metadata.is_dir(),
            size: metadata.len(),
            exists: true,
        })
    })
    .await
}

#[command]
pub async fn read_text_file(path: String) -> Result<String, FileError> {
    run_blocking(move || {
        let canonical = validate_file_path(&path)?;
        let bytes = read_limited(&canonical, MAX_TEXT_READ_BYTES)?;
        String::from_utf8(bytes)
            .map_err(|_| FileError::Path("文件不是有效的 UTF-8 文本".to_string()))
    })
    .await
}

#[command]
pub async fn write_text_file(path: String, content: String) -> Result<(), FileError> {
    run_blocking(move || {
        let canonical = validate_writable_path(&path)?;
        if canonical.is_dir() {
            return Err(FileError::Path("目标是目录，不能写入".to_string()));
        }
        atomic_write(&canonical, content.as_bytes())?;
        Ok(())
    })
    .await
}

/// 导出设置文件
///
/// 路径必须来自 save_file_dialog 的用户选择 (一次性白名单),
/// 否则拒绝写入, 避免前端任意路径写入.
#[command]
pub async fn export_settings_file(path: String, content: String) -> Result<(), FileError> {
    if !crate::commands::dialog::take_approved_save_path(&path) {
        return Err(FileError::Path(
            "导出路径未经保存对话框授权".to_string(),
        ));
    }

    run_blocking(move || {
        let target = Path::new(&path);
        if let Some(parent) = target.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        atomic_write(target, content.as_bytes())?;
        Ok(())
    })
    .await
}

#[command]
pub async fn read_binary_file(path: String) -> Result<Vec<u8>, FileError> {
    run_blocking(move || {
        let canonical = validate_file_path(&path)?;
        read_limited(&canonical, MAX_BINARY_READ_BYTES)
    })
    .await
}

#[command]
pub async fn write_binary_file(path: String, content: Vec<u8>) -> Result<(), FileError> {
    run_blocking(move || {
        let canonical = validate_writable_path(&path)?;
        if canonical.is_dir() {
            return Err(FileError::Path("目标是目录，不能写入".to_string()));
        }
        atomic_write(&canonical, &content)?;
        Ok(())
    })
    .await
}

#[command]
pub async fn list_directory(path: String) -> Result<Vec<DirectoryEntry>, FileError> {
    run_blocking(move || {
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
    })
    .await
}

#[command]
pub async fn create_directory(path: String) -> Result<(), FileError> {
    run_blocking(move || {
        let canonical = validate_writable_path(&path)?;
        fs::create_dir_all(canonical)?;
        Ok(())
    })
    .await
}

#[command]
pub async fn delete_file(path: String) -> Result<(), FileError> {
    run_blocking(move || {
        let canonical = validate_writable_path(&path)?;
        if canonical.is_dir() {
            fs::remove_dir_all(canonical)?;
        } else {
            fs::remove_file(canonical)?;
        }
        Ok(())
    })
    .await
}

#[command]
pub async fn copy_file(source: String, destination: String) -> Result<(), FileError> {
    run_blocking(move || {
        let (src, dst) = validate_two_writable_paths(&source, &destination)?;
        if dst.is_dir() {
            return Err(FileError::Path("目标路径是目录".to_string()));
        }
        fs::copy(src, &dst)?;
        Ok(())
    })
    .await
}

#[command]
pub async fn move_file(source: String, destination: String) -> Result<(), FileError> {
    run_blocking(move || {
        let (src, dst) = validate_two_writable_paths(&source, &destination)?;
        if dst.is_dir() {
            return Err(FileError::Path("目标路径是目录".to_string()));
        }
        fs::rename(src, dst)?;
        Ok(())
    })
    .await
}

#[command]
pub async fn file_exists(path: String) -> Result<bool, FileError> {
    run_blocking(move || {
        let canonical = validate_file_path(&path)?;
        Ok(canonical.exists())
    })
    .await
}

#[command]
pub async fn is_directory(path: String) -> Result<bool, FileError> {
    run_blocking(move || {
        let canonical = validate_file_path(&path)?;
        Ok(canonical.is_dir())
    })
    .await
}

#[command]
pub async fn get_file_size(path: String) -> Result<u64, FileError> {
    run_blocking(move || {
        let canonical = validate_file_path(&path)?;
        let metadata = fs::metadata(canonical)?;
        Ok(metadata.len())
    })
    .await
}
