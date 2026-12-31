//! 整版本导出 / 导入
//!
//! 与「整合包导出」的区别: 这里导出的是**一个完整的版本实例** ——
//! 版本目录本身 (JSON / 客户端 JAR / 启动器专用文件) 加上该版本使用的
//! 模组、配置与 options.txt。整合包导出只包含模组依赖清单。
//!
//! 归档结构:
//! ```text
//! manifest.json     版本元信息 (版本 ID / 隔离状态 / 导出时间)
//! version/...       gameDir/versions/<version_id> 下的全部文件
//! overlay/...       mods / config / options.txt / servers.dat
//! ```
//!
//! 不包含 libraries 与 assets: 这两类资源由启动器按版本 JSON 自动补全,
//! 打进归档会让文件体积膨胀数倍且没有实际意义。

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::State;
use tracing::info;

/// 归档内的元信息文件
const MANIFEST_NAME: &str = "manifest.json";
/// 归档内版本目录前缀
const VERSION_PREFIX: &str = "version";
/// 归档内实例数据前缀
const OVERLAY_PREFIX: &str = "overlay";

/// 随归档一起保存的版本信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionExportManifest {
    pub version_id: String,
    pub name: String,
    /// 导出时该版本是否处于隔离状态
    pub isolated: bool,
    pub exported_at: String,
    /// 归档格式版本, 便于未来兼容旧归档
    pub format: u32,
}

impl VersionExportManifest {
    const FORMAT: u32 = 1;
}

/// 导入结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionImportResult {
    pub version_id: String,
    pub manifest: VersionExportManifest,
    pub files_restored: usize,
    /// 该版本原本未隔离, 已把模组/配置写入全局目录
    pub restored_to_global: bool,
}

fn data_dir() -> PathBuf {
    crate::utils::get_app_base_dir()
}

fn resolve_game_dir(
    config_state: &State<'_, crate::commands::config::AppState>,
) -> Result<PathBuf, String> {
    let game_directory = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .game
        .game_directory
        .clone();
    Ok(crate::utils::resolve_game_dir(&data_dir(), &game_directory))
}

/// 读取版本隔离状态 (前端未显式传入时使用)
fn read_isolation(
    db_state: &State<'_, crate::commands::database::DatabaseAppState>,
    version_id: &str,
) -> bool {
    let guard = db_state.database.lock();
    guard
        .as_ref()
        .and_then(|db| db.get_version_isolation(version_id).ok())
        .unwrap_or(false)
}

/// 递归收集目录下的文件 (相对路径, 绝对路径)
fn collect_files(root: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push((rel.to_path_buf(), path.clone()));
                }
            }
        }
    }
    out
}

fn relative_zip_name(prefix: &str, rel: &Path) -> String {
    let inner = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    if inner.is_empty() {
        prefix.to_string()
    } else {
        format!("{}/{}", prefix, inner)
    }
}

fn zip_options() -> zip::write::SimpleFileOptions {
    zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)
}

/// 把一个目录写入 zip
fn add_dir_to_zip<W: Write + std::io::Seek>(
    writer: &mut zip::ZipWriter<W>,
    src: &Path,
    prefix: &str,
    count: &mut usize,
) -> Result<(), String> {
    for (rel, abs) in collect_files(src) {
        let name = relative_zip_name(prefix, &rel);
        let mut input = File::open(&abs).map_err(|e| format!("读取 {:?} 失败: {}", abs, e))?;
        writer
            .start_file(name, zip_options())
            .map_err(|e| format!("写入归档条目失败: {}", e))?;
        std::io::copy(&mut input, writer).map_err(|e| format!("写入归档内容失败: {}", e))?;
        *count += 1;
    }
    Ok(())
}

/// 导出整版本
#[tauri::command]
pub async fn export_version(
    config_state: State<'_, crate::commands::config::AppState>,
    db_state: State<'_, crate::commands::database::DatabaseAppState>,
    version_id: String,
    export_path: String,
    isolated: Option<bool>,
    display_name: Option<String>,
) -> Result<String, String> {
    crate::utils::validate_version_id(&version_id)?;
    let game_dir = resolve_game_dir(&config_state)?;
    let isolated = isolated.unwrap_or_else(|| read_isolation(&db_state, &version_id));

    tokio::task::spawn_blocking(move || -> Result<String, String> {
        let version_dir = game_dir.join("versions").join(&version_id);
        if !version_dir.is_dir() {
            return Err(format!(
                "版本 {} 的目录不存在，无法导出（可能只在数据库中登记）",
                version_id
            ));
        }

        let out_path = PathBuf::from(&export_path);
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建导出目录失败: {}", e))?;
        }

        let file = File::create(&out_path).map_err(|e| format!("创建导出文件失败: {}", e))?;
        let mut writer = zip::ZipWriter::new(file);

        // 1. manifest
        let manifest = VersionExportManifest {
            version_id: version_id.clone(),
            name: display_name.unwrap_or_else(|| version_id.clone()),
            isolated,
            exported_at: chrono::Local::now().to_rfc3339(),
            format: VersionExportManifest::FORMAT,
        };
        let manifest_json = serde_json::to_string_pretty(&manifest)
            .map_err(|e| format!("序列化版本信息失败: {}", e))?;
        writer
            .start_file(MANIFEST_NAME, zip_options())
            .map_err(|e| format!("写入版本信息失败: {}", e))?;
        writer
            .write_all(manifest_json.as_bytes())
            .map_err(|e| format!("写入版本信息失败: {}", e))?;

        // 2. 版本目录
        let mut files = 0usize;
        add_dir_to_zip(&mut writer, &version_dir, VERSION_PREFIX, &mut files)?;

        // 3. 模组 / 配置 / options.txt
        let overlay_root = if isolated {
            crate::utils::ensure_instance_data_dir(&version_id)
        } else {
            game_dir.clone()
        };
        for item in ["mods", "config", "resourcepacks"] {
            let path = overlay_root.join(item);
            if path.is_dir() {
                let prefix = format!("{}/{}", OVERLAY_PREFIX, item);
                add_dir_to_zip(&mut writer, &path, &prefix, &mut files)?;
            }
        }
        // 单文件 (仅当来源为全局目录或实例目录时都存在同名文件)
        for file_name in ["options.txt", "servers.dat"] {
            let path = overlay_root.join(file_name);
            if path.is_file() {
                let mut input =
                    File::open(&path).map_err(|e| format!("读取 {} 失败: {}", file_name, e))?;
                writer
                    .start_file(format!("{}/{}", OVERLAY_PREFIX, file_name), zip_options())
                    .map_err(|e| format!("写入归档条目失败: {}", e))?;
                std::io::copy(&mut input, &mut writer)
                    .map_err(|e| format!("写入归档内容失败: {}", e))?;
                files += 1;
            }
        }

        writer
            .finish()
            .map_err(|e| format!("完成导出失败: {}", e))?;

        let size = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
        info!(
            "版本 {} 导出完成: {} 个文件, {} 字节 -> {:?}",
            version_id, files, size, out_path
        );
        Ok(out_path.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 从归档中读取 manifest
fn read_manifest(archive: &mut zip::ZipArchive<File>) -> Result<VersionExportManifest, String> {
    let mut entry = archive
        .by_name(MANIFEST_NAME)
        .map_err(|_| "归档缺少 manifest.json，不是有效的版本归档".to_string())?;
    let mut buf = String::new();
    entry
        .read_to_string(&mut buf)
        .map_err(|e| format!("读取 manifest.json 失败: {}", e))?;
    let manifest: VersionExportManifest =
        serde_json::from_str(&buf).map_err(|e| format!("解析 manifest.json 失败: {}", e))?;
    if manifest.version_id.trim().is_empty() {
        return Err("manifest.json 中的 version_id 为空".to_string());
    }
    crate::utils::validate_version_id(&manifest.version_id)?;
    Ok(manifest)
}

/// 解压归档中的指定前缀到目标目录, 返回还原的文件数量
///
/// `skip_existing = true` 时不会覆盖目标路径上已存在的文件,
/// 用于把模组/配置还原到全局目录的场景 (避免覆盖玩家现有的同名文件)。
fn extract_prefix(
    archive: &mut zip::ZipArchive<File>,
    prefix: &str,
    target_root: &Path,
    skip_existing: bool,
) -> Result<usize, String> {
    let mut restored = 0usize;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取归档条目失败: {}", e))?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let name_str = name.to_string_lossy().replace('\\', "/");
        let Some(rest) = name_str.strip_prefix(&format!("{}/", prefix)) else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }

        let target = target_root.join(rest);
        if entry.is_dir() {
            std::fs::create_dir_all(&target).ok();
            continue;
        }
        if skip_existing && target.exists() {
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建目标目录失败: {}", e))?;
        }
        let mut buf = Vec::new();
        entry
            .read_to_end(&mut buf)
            .map_err(|e| format!("读取归档内容失败: {}", e))?;
        let mut out =
            File::create(&target).map_err(|e| format!("写入 {:?} 失败: {}", target, e))?;
        out.write_all(&buf)
            .map_err(|e| format!("写入 {:?} 失败: {}", target, e))?;
        restored += 1;
    }
    Ok(restored)
}

/// 导入整版本
///
/// 目标版本目录已存在时直接报错, 不做自动改名: 版本目录名必须与版本 JSON
/// 中的 id 一致, 静默改名会产生无法启动的坏版本。
#[tauri::command]
pub async fn import_version(
    config_state: State<'_, crate::commands::config::AppState>,
    import_path: String,
) -> Result<VersionImportResult, String> {
    let game_dir = resolve_game_dir(&config_state)?;

    tokio::task::spawn_blocking(move || -> Result<VersionImportResult, String> {
        let file = File::open(&import_path).map_err(|e| format!("打开归档失败: {}", e))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("读取归档失败: {}", e))?;
        let manifest = read_manifest(&mut archive)?;

        let version_id = manifest.version_id.clone();
        let target_version_dir = game_dir.join("versions").join(&version_id);
        if target_version_dir.exists() {
            return Err(format!(
                "版本 {} 已存在。请先在版本管理中删除它，或手动导出备份后再导入。",
                version_id
            ));
        }

        std::fs::create_dir_all(&target_version_dir)
            .map_err(|e| format!("创建版本目录失败: {}", e))?;
        let files_restored =
            extract_prefix(&mut archive, VERSION_PREFIX, &target_version_dir, false)?;
        if files_restored == 0 {
            let _ = std::fs::remove_dir_all(&target_version_dir);
            return Err("归档中没有版本文件，导入已取消".to_string());
        }

        // overlay: 隔离版本写入实例目录, 未隔离版本写回全局目录
        // 两种情况都不覆盖已存在的同名文件, 保证导入是"加法"而不是破坏性覆盖
        let restored_to_global = !manifest.isolated;
        let overlay_root = if manifest.isolated {
            crate::utils::ensure_instance_data_dir(&version_id)
        } else {
            game_dir.clone()
        };
        let overlay_files = extract_prefix(&mut archive, OVERLAY_PREFIX, &overlay_root, true)?;

        info!(
            "版本 {} 导入完成: 版本文件 {} 个, 模组/配置 {} 个, 隔离={}",
            version_id, files_restored, overlay_files, manifest.isolated
        );

        Ok(VersionImportResult {
            version_id,
            manifest,
            files_restored,
            restored_to_global,
        })
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 读取归档的 manifest (用于导入前预览: 版本名 / 隔离状态 / 是否已存在)
#[tauri::command]
pub async fn inspect_version_archive(
    config_state: State<'_, crate::commands::config::AppState>,
    import_path: String,
) -> Result<serde_json::Value, String> {
    let game_dir = resolve_game_dir(&config_state)?;
    tokio::task::spawn_blocking(move || -> Result<serde_json::Value, String> {
        let file = File::open(&import_path).map_err(|e| format!("打开归档失败: {}", e))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("读取归档失败: {}", e))?;
        let manifest = read_manifest(&mut archive)?;
        let exists = game_dir
            .join("versions")
            .join(&manifest.version_id)
            .exists();
        let mut json =
            serde_json::to_value(&manifest).map_err(|e| format!("序列化版本信息失败: {}", e))?;
        if let Some(obj) = json.as_object_mut() {
            obj.insert("exists".to_string(), serde_json::Value::Bool(exists));
        }
        Ok(json)
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}
