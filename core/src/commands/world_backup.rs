//! 存档备份与还原
//!
//! 与「整合包导出」不同, 这里针对的是单个世界存档目录 (`saves/<世界名>`)。
//! 备份文件统一存放在 `ZTY/world_backups/<实例ID>/` 下, 命名格式:
//! `<世界名>__<yyyyMMdd_HHmmss>.zip`
//!
//! 启动游戏前会按配置自动备份一次 (默认开启), 并按设定的数量清理旧备份,
//! 避免长期游玩后备份目录无限膨胀。

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::State;
use tracing::{info, warn};

use crate::commands::database::DatabaseAppState;

/// 备份条目 (返回给前端展示)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldBackupEntry {
    /// 备份文件名
    pub name: String,
    /// 备份文件绝对路径
    pub path: String,
    /// 备份文件大小 (字节)
    pub size: u64,
    /// 创建时间 (RFC3339)
    pub created_at: String,
    /// 原始世界名
    pub world_name: String,
    /// 所属实例 ID
    pub instance_id: String,
}

/// 备份文件名中的时间戳分隔符
const NAME_SEPARATOR: &str = "__";
/// 时间戳格式
const TS_FORMAT: &str = "%Y%m%d_%H%M%S";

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

/// 实例的存档目录
/// - 隔离: `ZTY/instances/<id>/saves`
/// - 未隔离: `<gameDir>/saves`
fn saves_dir_for(instance_id: &str, isolated: bool, game_dir: &Path) -> PathBuf {
    if isolated {
        crate::utils::ensure_instance_data_dir(instance_id).join("saves")
    } else {
        game_dir.join("saves")
    }
}

/// 实例的备份根目录
fn backup_root_for(instance_id: &str) -> PathBuf {
    data_dir().join("world_backups").join(instance_id)
}

/// 从数据库读取版本隔离状态 (无记录按未隔离处理)
fn read_isolation(db_state: &State<'_, DatabaseAppState>, instance_id: &str) -> bool {
    let guard = db_state.database.lock();
    guard
        .as_ref()
        .and_then(|db| db.get_version_isolation(instance_id).ok())
        .unwrap_or(false)
}

/// 读取备份文件对应的世界名
fn world_name_from_file(file_name: &str) -> String {
    let stem = file_name.trim_end_matches(".zip");
    match stem.rsplit_once(NAME_SEPARATOR) {
        Some((world, _ts)) => world.to_string(),
        None => stem.to_string(),
    }
}

/// 把文件修改时间格式化为 RFC3339 (失败时退回当前时间)
fn created_at_of(path: &Path) -> String {
    path.metadata()
        .and_then(|m| m.modified())
        .ok()
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).to_rfc3339())
        .unwrap_or_else(|| chrono::Local::now().to_rfc3339())
}

/// 递归收集目录下所有文件 (相对路径, 绝对路径)
fn collect_files(root: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries =
            std::fs::read_dir(&dir).map_err(|e| format!("读取目录 {:?} 失败: {}", dir, e))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .map_err(|_| "计算相对路径失败".to_string())?
                    .to_path_buf();
                out.push((rel, path));
            }
        }
    }
    Ok(out)
}

/// 备份文件统一使用的压缩选项
fn zip_options() -> zip::write::SimpleFileOptions {
    zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
}

/// 将单个世界目录打包为 zip
fn zip_world(
    world_dir: &Path,
    zip_path: &Path,
    world_name: &str,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<u64, String> {
    if let Some(parent) = zip_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建备份目录失败: {}", e))?;
    }

    let file = File::create(zip_path).map_err(|e| format!("创建备份文件失败: {}", e))?;
    let mut writer = zip::ZipWriter::new(file);

    let files = collect_files(world_dir)?;
    if files.is_empty() {
        // 空目录没有备份价值, 顺手清理掉已创建的空 zip
        drop(writer);
        let _ = std::fs::remove_file(zip_path);
        return Err(format!("世界 {} 目录为空, 已跳过备份", world_name));
    }

    for (index, (rel, abs)) in files.into_iter().enumerate() {
        // 大存档可能包含成千上万个区域文件, 每处理一批文件检查一次取消,
        // 避免用户点了取消却还要等整个世界打包完成.
        if index % 64 == 0 && backup_cancelled(cancel) {
            drop(writer);
            let _ = std::fs::remove_file(zip_path);
            return Err("启动已取消".to_string());
        }
        // zip 内部统一使用 '/' 分隔, 保证在 Windows 上也能被其他工具正确识别
        let name = rel
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s.to_string_lossy().to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/");
        if name.is_empty() {
            continue;
        }
        let mut input = File::open(&abs).map_err(|e| format!("读取 {:?} 失败: {}", abs, e))?;
        writer
            .start_file(name, zip_options())
            .map_err(|e| format!("写入 zip 条目失败: {}", e))?;
        std::io::copy(&mut input, &mut writer).map_err(|e| format!("写入备份内容失败: {}", e))?;
    }

    writer
        .finish()
        .map_err(|e| format!("完成备份失败: {}", e))?;

    let size = std::fs::metadata(zip_path).map(|m| m.len()).unwrap_or(0);
    Ok(size)
}

/// 列出某个实例的所有备份 (按时间倒序)
fn list_backups_internal(instance_id: &str) -> Vec<WorldBackupEntry> {
    let root = backup_root_for(instance_id);
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };

    let mut out: Vec<WorldBackupEntry> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let file_name = path.file_name()?.to_string_lossy().to_string();
            if !file_name.to_lowercase().ends_with(".zip") {
                return None;
            }
            let size = path.metadata().map(|m| m.len()).unwrap_or(0);
            Some(WorldBackupEntry {
                world_name: world_name_from_file(&file_name),
                created_at: created_at_of(&path),
                name: file_name,
                path: path.to_string_lossy().to_string(),
                size,
                instance_id: instance_id.to_string(),
            })
        })
        .collect();

    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

/// 按世界名分组清理旧备份, 每个世界最多保留 `limit` 份
fn prune_backups(instance_id: &str, limit: u32) {
    if limit == 0 {
        return;
    }
    let backups = list_backups_internal(instance_id);
    let mut seen: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    for backup in backups {
        let count = seen.entry(backup.world_name.clone()).or_insert(0);
        *count += 1;
        if *count > limit {
            if let Err(e) = std::fs::remove_file(&backup.path) {
                warn!("清理旧存档备份 {:?} 失败: {}", backup.path, e);
            } else {
                info!("已清理旧存档备份: {}", backup.name);
            }
        }
    }
}

/// 执行一次备份 (内部实现, 供命令与启动前自动备份复用)
fn backup_instance(
    instance_id: &str,
    isolated: bool,
    game_dir: &Path,
    limit: u32,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    on_progress: &mut dyn FnMut(usize, usize, &str),
) -> Result<Vec<WorldBackupEntry>, String> {
    let saves_dir = saves_dir_for(instance_id, isolated, game_dir);
    if !saves_dir.is_dir() {
        return Ok(Vec::new());
    }

    let root = backup_root_for(instance_id);
    std::fs::create_dir_all(&root).map_err(|e| format!("创建备份根目录失败: {}", e))?;

    let entries = std::fs::read_dir(&saves_dir).map_err(|e| format!("读取存档目录失败: {}", e))?;

    let now = chrono::Local::now().format(TS_FORMAT).to_string();
    let mut backed_up = Vec::new();

    // 先收集所有世界目录, 便于计算总数用于进度展示
    let world_dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    let total = world_dirs.len();

    for (index, world_dir) in world_dirs.iter().enumerate() {
        // 每开始一个世界前检查取消, 让用户能在备份阶段真正中止启动
        if backup_cancelled(cancel) {
            info!("存档备份已被用户取消, 已备份 {} 个世界", backed_up.len());
            return Ok(backed_up);
        }
        let world_name = match world_dir.file_name().and_then(|n| n.to_str()) {
            Some(name) => name.to_string(),
            None => continue,
        };
        on_progress(index + 1, total, &world_name);
        // 世界名里可能含有 Windows 不允许的字符, 做一次最小化清洗
        let safe_name: String = world_name
            .chars()
            .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
            .collect();

        let file_name = format!("{}{}{}.zip", safe_name, NAME_SEPARATOR, now);
        let zip_path = root.join(&file_name);

        match zip_world(world_dir, &zip_path, &world_name, cancel) {
            Ok(size) => {
                info!(
                    "存档备份完成: {} ({}) -> {:?}",
                    world_name,
                    human_size(size),
                    zip_path
                );
                backed_up.push(WorldBackupEntry {
                    world_name,
                    created_at: created_at_of(&zip_path),
                    name: file_name,
                    path: zip_path.to_string_lossy().to_string(),
                    size,
                    instance_id: instance_id.to_string(),
                });
            }
            Err(e) => warn!("备份世界 {} 失败: {}", world_name, e),
        }
    }

    prune_backups(instance_id, limit);
    Ok(backed_up)
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut idx = 0;
    while value >= 1024.0 && idx < UNITS.len() - 1 {
        value /= 1024.0;
        idx += 1;
    }
    format!("{:.1}{}", value, UNITS[idx])
}

/// 校验备份路径确实位于该实例的备份目录内, 防止越权删除或覆盖任意文件
fn ensure_backup_path(instance_id: &str, backup_path: &str) -> Result<PathBuf, String> {
    let root = backup_root_for(instance_id);
    let canonical_root = root
        .canonicalize()
        .map_err(|e| format!("备份目录不可用: {}", e))?;
    let target = PathBuf::from(backup_path);
    let canonical = target
        .canonicalize()
        .map_err(|e| format!("备份文件不存在或不可访问: {}", e))?;
    if !canonical.starts_with(&canonical_root) {
        return Err("非法的备份路径: 不在该版本的备份目录内".to_string());
    }
    Ok(canonical)
}

/// 备份某个实例的全部世界存档
#[tauri::command]
pub async fn backup_worlds(
    config_state: State<'_, crate::commands::config::AppState>,
    db_state: State<'_, DatabaseAppState>,
    instance_id: String,
    isolated: Option<bool>,
) -> Result<Vec<WorldBackupEntry>, String> {
    let game_dir = resolve_game_dir(&config_state)?;
    let isolated = isolated.unwrap_or_else(|| read_isolation(&db_state, &instance_id));
    let limit = config_state
        .config_manager
        .get_config()
        .map(|c| c.game.world_backup_limit)
        .unwrap_or(5)
        .max(1);

    tokio::task::spawn_blocking(move || {
        backup_instance(&instance_id, isolated, &game_dir, limit, None, &mut |_, _, _| {})
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 列出某个实例的全部存档备份
#[tauri::command]
pub async fn list_world_backups(instance_id: String) -> Result<Vec<WorldBackupEntry>, String> {
    tokio::task::spawn_blocking(move || list_backups_internal(&instance_id))
        .await
        .map_err(|e| format!("任务调度失败: {}", e))
}

/// 还原某个备份到存档目录。
///
/// - `overwrite = true`: 先删除同名世界再解压
/// - `overwrite = false`: 同名世界已存在时返回错误, 由前端提示用户
#[tauri::command]
pub async fn restore_world_backup(
    config_state: State<'_, crate::commands::config::AppState>,
    db_state: State<'_, DatabaseAppState>,
    instance_id: String,
    backup_path: String,
    isolated: Option<bool>,
    overwrite: bool,
) -> Result<String, String> {
    let game_dir = resolve_game_dir(&config_state)?;
    let isolated = isolated.unwrap_or_else(|| read_isolation(&db_state, &instance_id));

    tokio::task::spawn_blocking(move || -> Result<String, String> {
        let archive_path = ensure_backup_path(&instance_id, &backup_path)?;
        let world_name = world_name_from_file(
            archive_path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("无法解析备份文件名".to_string())?,
        );

        let saves_dir = saves_dir_for(&instance_id, isolated, &game_dir);
        std::fs::create_dir_all(&saves_dir).map_err(|e| format!("创建存档目录失败: {}", e))?;
        let target_dir = saves_dir.join(&world_name);

        if target_dir.exists() {
            if !overwrite {
                return Err(format!(
                    "存档 {} 已存在。请确认覆盖后再还原, 避免丢失当前进度",
                    world_name
                ));
            }
            std::fs::remove_dir_all(&target_dir).map_err(|e| format!("删除现有存档失败: {}", e))?;
        }
        std::fs::create_dir_all(&target_dir).map_err(|e| format!("创建存档目录失败: {}", e))?;

        let file = File::open(&archive_path).map_err(|e| format!("打开备份失败: {}", e))?;
        let mut archive =
            zip::ZipArchive::new(file).map_err(|e| format!("读取备份归档失败: {}", e))?;

        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("读取备份条目失败: {}", e))?;
            // enclosed_name 会拒绝包含 .. 或绝对路径的恶意条目, 防止 zip-slip
            let Some(rel) = entry.enclosed_name() else {
                continue;
            };
            let out_path = target_dir.join(rel);
            if entry.is_dir() {
                std::fs::create_dir_all(&out_path).ok();
                continue;
            }
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent).ok();
            }
            let mut out =
                File::create(&out_path).map_err(|e| format!("写入存档文件失败: {}", e))?;
            let mut buf = Vec::new();
            entry
                .read_to_end(&mut buf)
                .map_err(|e| format!("读取备份内容失败: {}", e))?;
            out.write_all(&buf)
                .map_err(|e| format!("写入存档文件失败: {}", e))?;
        }

        info!("存档 {} 已还原到 {:?}", world_name, target_dir);
        Ok(world_name)
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 删除一个存档备份
#[tauri::command]
pub async fn delete_world_backup(instance_id: String, backup_path: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let path = ensure_backup_path(&instance_id, &backup_path)?;
        std::fs::remove_file(&path).map_err(|e| format!("删除备份失败: {}", e))?;
        info!("已删除存档备份: {:?}", path);
        Ok(())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 启动前自动备份 (供 game_launch 调用)。
///
/// 同一实例每天最多自动备份一次: 避免玩家反复启动失败时把旧的有效备份
/// 按保留数量滚动清掉。
/// 静默失败: 备份出问题不应阻止玩家进游戏, 只记录警告日志。
/// 启动前自动备份存档（每天首次启动时执行一次）。
///
/// `cancel` 与 `on_progress` 让这个可能耗时数十秒的步骤可被用户取消，
/// 并把「正在备份哪个世界」反馈到启动进度里，避免界面长时间停在 0%。
pub fn auto_backup_before_launch(
    instance_id: &str,
    isolated: bool,
    game_dir: &Path,
    limit: u32,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_progress: impl FnMut(usize, usize, &str),
) {
    let root = backup_root_for(instance_id);
    let marker = root.join(".last_auto_backup");
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();

    if let Ok(previous) = std::fs::read_to_string(&marker) {
        if previous.trim() == today {
            info!("实例 {} 今天已自动备份过存档, 跳过", instance_id);
            return;
        }
    }

    match backup_instance(instance_id, isolated, game_dir, limit, cancel, &mut on_progress) {
        Ok(entries) if !entries.is_empty() => {
            // 备份被取消时不写当日标记, 下次启动仍会重新尝试完整备份
            if backup_cancelled(cancel) {
                info!("启动前自动备份被取消, 本次不记录备份标记");
                return;
            }
            if let Err(e) = std::fs::create_dir_all(&root) {
                warn!("创建备份目录失败: {}", e);
            } else if let Err(e) = std::fs::write(&marker, &today) {
                warn!("写入自动备份标记失败: {}", e);
            }
            info!("启动前自动备份存档完成: 共 {} 个世界", entries.len());
        }
        Ok(_) => {
            if backup_cancelled(cancel) {
                info!("启动前自动备份被取消");
            } else {
                info!("启动前自动备份: 该版本没有可备份的存档");
            }
        }
        Err(e) => warn!("启动前自动备份存档失败 (不影响启动): {}", e),
    }
}

fn backup_cancelled(cancel: Option<&std::sync::atomic::AtomicBool>) -> bool {
    cancel.map(|flag| flag.load(std::sync::atomic::Ordering::SeqCst)).unwrap_or(false)
}
