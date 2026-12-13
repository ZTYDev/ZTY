//! 光影包与数据包管理。
//!
//! 光影包放在 `<游戏目录>/shaderpacks`, 数据包放在 `<存档目录>/saves/<世界>/datapacks`。
//! 禁用方式统一为在文件名后追加 `.disabled`, 与模组一致, 不移动文件位置。

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{command, State};
use tracing::{info, warn};

const SHADER_FOLDER: &str = "shaderpacks";
const DISABLED_SUFFIX: &str = ".disabled";

fn instance_game_dir(instance_id: &str) -> PathBuf {
    if instance_id == "global" {
        return crate::utils::configured_game_dir();
    }
    let dir = crate::utils::instance_data_dir(instance_id);
    if dir.is_dir() {
        dir
    } else {
        crate::utils::configured_game_dir()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceWorldEntry {
    pub name: String,
    pub path: String,
    pub last_played: Option<String>,
    pub icon: Option<String>,
}

/// 列出某个实例的存档世界，供实验室的蓝图/数据包/种子地图选择世界。
#[command]
pub async fn list_instance_worlds(instance_id: String) -> Result<Vec<InstanceWorldEntry>, String> {
    tokio::task::spawn_blocking(move || {
        let saves = instance_game_dir(&instance_id).join("saves");
        let mut worlds = Vec::new();
        let Ok(entries) = std::fs::read_dir(&saves) else {
            return Ok(worlds);
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
                continue;
            };
            let last_played = entry
                .metadata()
                .ok()
                .and_then(|metadata| metadata.modified().ok())
                .map(|time| {
                    let datetime: chrono::DateTime<chrono::Utc> = time.into();
                    datetime.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                });
            worlds.push(InstanceWorldEntry {
                name: name.to_string(),
                path: path.to_string_lossy().into_owned(),
                last_played,
                icon: None,
            });
        }
        worlds.sort_by(|left, right| {
            right
                .last_played
                .cmp(&left.last_played)
                .then(left.name.cmp(&right.name))
        });
        Ok(worlds)
    })
    .await
    .map_err(|error| format!("列出存档任务失败: {error}"))?
}

/// 把生成的配方数据包写入指定世界的 datapacks 目录。
#[command]
pub async fn install_datapack_to_world_bytes(
    instance_id: String,
    world_path: String,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<String, String> {
    let safe_name = Path::new(&file_name)
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .ok_or_else(|| "数据包文件名无效".to_string())?;
    if !safe_name.to_ascii_lowercase().ends_with(".zip") {
        return Err("数据包必须是 .zip 文件".to_string());
    }
    let saves = instance_game_dir(&instance_id).join("saves");
    let world = PathBuf::from(&world_path);
    let canonical_saves = saves
        .canonicalize()
        .map_err(|error| format!("存档目录不可用: {error}"))?;
    let canonical_world = world
        .canonicalize()
        .map_err(|error| format!("存档目录不存在: {error}"))?;
    if !canonical_world.starts_with(&canonical_saves) || !canonical_world.is_dir() {
        return Err("存档路径不在当前实例的 saves 目录内".to_string());
    }
    let datapacks = canonical_world.join("datapacks");
    std::fs::create_dir_all(&datapacks).map_err(|error| format!("创建数据包目录失败: {error}"))?;
    let target = datapacks.join(&safe_name);
    std::fs::write(&target, bytes).map_err(|error| format!("写入数据包失败: {error}"))?;
    Ok(target.to_string_lossy().into_owned())
}

#[derive(Debug, Serialize)]
pub struct PackEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub enabled: bool,
    /// 是否为文件夹形式的光影包 / 数据包
    pub is_dir: bool,
    pub modified: String,
}

#[derive(Debug, Serialize)]
pub struct DatapackWorld {
    pub name: String,
    pub path: String,
    pub pack_count: usize,
}

fn game_dir(config_state: &State<'_, crate::commands::config::AppState>) -> Result<PathBuf, String> {
    let data_dir = crate::utils::get_app_base_dir();
    let game_directory = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .game
        .game_directory;
    Ok(crate::utils::resolve_game_dir(&data_dir, &game_directory))
}

/// 校验世界名: 只允许 saves 目录下真实存在的子目录, 防止路径穿越。
fn validate_world(game_dir: &Path, world: &str) -> Result<PathBuf, String> {
    if world.trim().is_empty() || world.contains("..") || world.contains('/') || world.contains('\\') {
        return Err("世界名不合法".to_string());
    }
    let saves = game_dir.join("saves");
    let world_dir = saves.join(world);
    if !world_dir.is_dir() {
        return Err(format!("世界 {} 不存在", world));
    }
    // 确认世界目录确实位于 saves 之下 (防止符号链接越权)
    let canonical_world = world_dir
        .canonicalize()
        .map_err(|e| format!("无法解析世界目录: {}", e))?;
    let canonical_saves = saves
        .canonicalize()
        .map_err(|e| format!("无法解析存档目录: {}", e))?;
    if !canonical_world.starts_with(&canonical_saves) {
        return Err("世界目录不在存档目录内".to_string());
    }
    Ok(world_dir)
}

/// 解析目标文件夹; world 仅在数据包场景使用。
fn target_dir(
    config_state: &State<'_, crate::commands::config::AppState>,
    kind: &str,
    world: Option<&str>,
) -> Result<PathBuf, String> {
    let game_dir = game_dir(config_state)?;
    match kind {
        "shaderpacks" => Ok(game_dir.join(SHADER_FOLDER)),
        "datapacks" => {
            let world = world.ok_or("数据包需要指定世界")?;
            Ok(validate_world(&game_dir, world)?.join("datapacks"))
        }
        _ => Err(format!("不支持的资源类型: {}", kind)),
    }
}

fn collect_entries(dir: &Path) -> Vec<PackEntry> {
    let mut entries = Vec::new();
    let read_dir = match std::fs::read_dir(dir) {
        Ok(read_dir) => read_dir,
        Err(_) => return entries,
    };

    for entry in read_dir.flatten() {
        let path = entry.path();
        let raw_name = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) => name.to_string(),
            None => continue,
        };
        let (display_name, enabled) = match raw_name.strip_suffix(DISABLED_SUFFIX) {
            Some(stripped) => (stripped.to_string(), false),
            None => (raw_name.clone(), true),
        };
        // 只收集 zip 文件与文件夹, 忽略临时文件
        let is_dir = path.is_dir();
        if !is_dir {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            if ext != "zip" {
                continue;
            }
        }

        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        let size = if is_dir {
            directory_size(&path)
        } else {
            metadata.len()
        };
        let modified = metadata
            .modified()
            .map(|t| {
                let dt: chrono::DateTime<chrono::Local> = t.into();
                dt.to_rfc3339()
            })
            .unwrap_or_default();

        entries.push(PackEntry {
            name: display_name,
            path: path.to_string_lossy().into_owned(),
            size,
            enabled,
            is_dir,
            modified,
        });
    }

    entries.sort_by(|a, b| b.modified.cmp(&a.modified));
    entries
}

fn directory_size(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let child = entry.path();
            if child.is_dir() {
                total += directory_size(&child);
            } else if let Ok(meta) = entry.metadata() {
                total += meta.len();
            }
        }
    }
    total
}

/// 列出光影包或某个世界的数据包。
#[tauri::command]
pub async fn list_game_packs(
    config_state: State<'_, crate::commands::config::AppState>,
    kind: String,
    world: Option<String>,
) -> Result<Vec<PackEntry>, String> {
    let dir = target_dir(&config_state, &kind, world.as_deref())?;
    let entries = tokio::task::spawn_blocking(move || collect_entries(&dir))
        .await
        .map_err(|e| format!("任务调度失败: {}", e))?;
    info!("列出 {}: {} 项", kind, entries.len());
    Ok(entries)
}

/// 列出可用于管理数据包的存档世界。
#[tauri::command]
pub async fn list_datapack_worlds(
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<Vec<DatapackWorld>, String> {
    let game_dir = game_dir(&config_state)?;
    tokio::task::spawn_blocking(move || {
        let saves = game_dir.join("saves");
        let mut worlds = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&saves) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let name = match path.file_name().and_then(|n| n.to_str()) {
                    Some(name) => name.to_string(),
                    None => continue,
                };
                let pack_count = collect_entries(&path.join("datapacks")).len();
                worlds.push(DatapackWorld {
                    name,
                    path: path.to_string_lossy().into_owned(),
                    pack_count,
                });
            }
        }
        worlds.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(worlds)
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 校验资源文件路径: 必须位于目标文件夹内。
fn validate_entry(dir: &Path, raw_path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(raw_path);
    if !path.exists() {
        return Err("文件不存在".to_string());
    }
    let canonical = path
        .canonicalize()
        .map_err(|e| format!("无法解析文件路径: {}", e))?;
    let canonical_dir = dir
        .canonicalize()
        .map_err(|e| format!("无法解析目标目录: {}", e))?;
    if !canonical.starts_with(&canonical_dir) {
        return Err("文件不在目标目录内".to_string());
    }
    Ok(canonical)
}

/// 启用 / 禁用光影包或数据包 (通过 .disabled 后缀切换)。
#[tauri::command]
pub async fn toggle_game_pack(
    config_state: State<'_, crate::commands::config::AppState>,
    kind: String,
    world: Option<String>,
    path: String,
    enabled: bool,
) -> Result<(), String> {
    let dir = target_dir(&config_state, &kind, world.as_deref())?;
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let current = validate_entry(&dir, &path)?;
        let name = current
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("文件名不合法")?
            .to_string();
        let target = if enabled {
            // 启用: 去掉 .disabled
            let stripped = name
                .strip_suffix(DISABLED_SUFFIX)
                .ok_or("该文件已经是启用状态")?;
            dir.join(stripped)
        } else {
            if name.ends_with(DISABLED_SUFFIX) {
                return Err("该文件已经是禁用状态".to_string());
            }
            dir.join(format!("{}{}", name, DISABLED_SUFFIX))
        };
        if target.exists() {
            return Err("目标文件已存在".to_string());
        }
        std::fs::rename(&current, &target).map_err(|e| format!("重命名失败: {}", e))?;
        Ok(())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 删除光影包或数据包。
#[tauri::command]
pub async fn delete_game_pack(
    config_state: State<'_, crate::commands::config::AppState>,
    kind: String,
    world: Option<String>,
    path: String,
) -> Result<(), String> {
    let dir = target_dir(&config_state, &kind, world.as_deref())?;
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let target = validate_entry(&dir, &path)?;
        if target.is_dir() {
            std::fs::remove_dir_all(&target).map_err(|e| format!("删除失败: {}", e))
        } else {
            std::fs::remove_file(&target).map_err(|e| format!("删除失败: {}", e))
        }
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 从系统文件对话框选择的路径导入光影包 / 数据包。
///
/// 只接受 `.zip` 文件; 目标已存在时拒绝, 避免覆盖用户已有资源。
#[tauri::command]
pub async fn import_game_pack(
    config_state: State<'_, crate::commands::config::AppState>,
    kind: String,
    world: Option<String>,
    source: String,
) -> Result<(), String> {
    let dir = target_dir(&config_state, &kind, world.as_deref())?;
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let source_path = PathBuf::from(&source);
        if !source_path.is_file() {
            return Err("导入文件不存在".to_string());
        }
        let ext = source_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "zip" {
            return Err("只支持导入 .zip 格式的光影包 / 数据包".to_string());
        }
        let file_name = source_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("文件名不合法")?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败: {}", e))?;
        let target = dir.join(file_name);
        if target.exists() {
            return Err(format!("{} 已存在", file_name));
        }
        std::fs::copy(&source_path, &target).map_err(|e| format!("复制文件失败: {}", e))?;
        Ok(())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 在系统文件管理器中打开光影包 / 数据包目录。
#[tauri::command]
pub fn open_game_packs_folder(
    config_state: State<'_, crate::commands::config::AppState>,
    kind: String,
    world: Option<String>,
) -> Result<String, String> {
    let dir = target_dir(&config_state, &kind, world.as_deref())?;
    if !dir.is_dir() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败: {}", e))?;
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

    if !dir.is_dir() {
        warn!("打开资源目录时目录不存在: {:?}", dir);
    }
    Ok(dir.to_string_lossy().into_owned())
}
