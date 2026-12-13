//! 本地文件扫描: 让启动器中的版本/模组列表与磁盘实际内容保持一致.
//!
//! 解决以下问题:
//! - 文件夹里有模组, 但启动器列表为空 (或相反)
//! - 删除版本 / 下载中断后数据库残留幽灵记录
//! - 旧版启动器把全局模组放在 `ZTY/mods`, 而游戏实际读取 `<gameDir>/mods`
//!
//! 模组路径规则:
//! - 未开启版本隔离的版本 → `<gameDir>/mods` (数据库实例 ID 记为 "global")
//! - 开启版本隔离的版本   → `ZTY/instances/<version_id>/mods` (实例 ID 为版本 ID)

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;
use tracing::{info, warn};

use crate::commands::config::AppState as ConfigAppState;
use crate::commands::database::DatabaseAppState;
use crate::managers::mod_manager::ModManager;
use crate::managers::mod_metadata::ModMetadata;
use crate::utils::{get_app_base_dir, resolve_game_dir};

/// 扫描/迁移结果汇总
#[derive(Debug, Default, Serialize)]
pub struct ModSyncSummary {
    /// 扫描到的模组文件总数
    pub scanned_files: usize,
    /// 新增入库的模组数量
    pub imported: usize,
    /// 数据库记录与磁盘不一致而被清理的数量
    pub removed: usize,
    /// 由于版本未隔离而迁移到全局 mods 目录的文件数量
    pub migrated: usize,
}

/// 读取目录下的模组文件 (支持 `.jar` 与 `.jar.disabled`)
fn collect_mod_files(dir: &Path) -> Vec<(String, PathBuf, i64, bool)> {
    let mut files = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return files,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) => name.to_string(),
            None => continue,
        };
        let lower = name.to_lowercase();
        if !(lower.ends_with(".jar") || lower.ends_with(".jar.disabled")) {
            continue;
        }
        let size = entry.metadata().map(|m| m.len() as i64).unwrap_or(0);
        // `.jar.disabled` 表示启动器中被禁用的模组
        let enabled = lower.ends_with(".jar");
        files.push((name, path, size, enabled));
    }
    files
}

/// 把文件移动到目标目录 (跨盘时退化为复制 + 删除)
fn move_file(src: &Path, dst_dir: &Path) -> bool {
    let name = match src.file_name().and_then(|n| n.to_str()) {
        Some(name) => name,
        None => return false,
    };
    let dst = dst_dir.join(name);
    if dst.exists() {
        // 目标已存在同名文件, 保留目标并删除源文件, 避免重复
        let _ = std::fs::remove_file(src);
        return false;
    }
    if let Some(parent) = dst.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::rename(src, &dst).is_ok() {
        return true;
    }
    match std::fs::copy(src, &dst) {
        Ok(_) => {
            let _ = std::fs::remove_file(src);
            true
        }
        Err(e) => {
            warn!("迁移模组文件失败 {:?}: {}", src, e);
            false
        }
    }
}

fn mod_id_from_file(file_name: &str) -> String {
    let stem = Path::new(file_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(file_name)
        .trim_end_matches(".disabled")
        .trim_end_matches(".jar");
    let sanitized: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("local_{}", sanitized)
}

/// 把全局 mods 目录中的模组复制到指定隔离版本的实例目录.
///
/// 隔离版本的游戏目录是 `ZTY/instances/<version_id>`, 只读取该目录下的 `mods`;
/// 该命令让隔离版本可以直接复用全局模组 (复制粘贴语义, 不影响全局文件).
/// 返回复制的模组文件数量.
#[tauri::command]
pub async fn copy_global_mods_to_instance(
    config_state: State<'_, ConfigAppState>,
    db_state: State<'_, DatabaseAppState>,
    instance_id: String,
) -> Result<u64, String> {
    if instance_id == "global"
        || instance_id.contains("..")
        || instance_id.contains('/')
        || instance_id.contains('\\')
    {
        return Ok(0);
    }
    let data_dir = get_app_base_dir();
    let game_dir = {
        let config = config_state
            .config_manager
            .get_config()
            .map_err(|e| e.to_string())?;
        resolve_game_dir(&data_dir, &config.game.game_directory)
    };
    let src = game_dir.join("mods");
    let dst = crate::utils::ensure_instance_data_dir(&instance_id).join("mods");
    let mut copied = crate::commands::database::copy_mod_files(&src, &dst);

    // 加载器版本 (inheritsFrom 原版) 的模组可能只存在于被继承版本的隔离目录,
    // 例如先给 1.21.1 开启隔离并装了模组, 之后才安装 NeoForge;
    // 此时再从原版实例目录补一次, 保证新加载器版本也能拿到这些模组.
    let base_instance = {
        let guard = db_state.inner().database.lock();
        guard
            .as_ref()
            .and_then(|db| db.get_all_versions().ok())
            .and_then(|versions| {
                versions.into_iter()
                    .find(|v| v["version_id"].as_str() == Some(instance_id.as_str()))
                    .and_then(|v| v["inherits_from"].as_str().map(|s| s.to_string()))
            })
    };
    if let Some(base) = base_instance {
        if base != instance_id {
            let base_mods = crate::utils::instance_data_dir(&base).join("mods");
            let extra = crate::commands::database::copy_mod_files(&base_mods, &dst);
            if extra > 0 {
                copied += extra;
                info!("[mod-sync] 从被继承版本 {} 的隔离目录补充复制 {} 个模组", base, extra);
            }
        }
    }

    info!(
        "[mod-sync] 复制公共模组到实例 {}: 源 {:?}, 目标 {:?}, 复制 {} 个",
        instance_id, src, dst, copied
    );
    Ok(copied)
}

/// 扫描并同步本地模组文件与数据库记录
#[tauri::command]
pub async fn sync_local_mods(
    db_state: State<'_, DatabaseAppState>,
    config_state: State<'_, ConfigAppState>,
) -> Result<ModSyncSummary, String> {
    let data_dir = get_app_base_dir();
    let game_dir = {
        let config = config_state
            .config_manager
            .get_config()
            .map_err(|e| e.to_string())?;
        resolve_game_dir(&data_dir, &config.game.game_directory)
    };
    let global_mods_dir = game_dir.join("mods");
    // 旧版启动器的全局模组目录 (游戏不会读取, 需要迁移到 <gameDir>/mods)
    let legacy_global_mods_dir = data_dir.join("mods");
    // 旧版隔离目录 (ZTY/versions/<id>) 先迁移到新布局 (ZTY/instances/<id>)
    crate::utils::migrate_all_legacy_instances();
    let instances_root = crate::utils::instances_root();

    let mut summary = ModSyncSummary::default();

    // ---------- 1. 读取数据库中的版本与模组 ----------
    let (versions, db_mods) = {
        let guard = db_state.inner().database.lock();
        match guard.as_ref() {
            Some(db) => (
                db.get_all_versions().map_err(|e| e.to_string())?,
                db.get_all_mods().map_err(|e| e.to_string())?,
            ),
            None => return Err("数据库未初始化".to_string()),
        }
    };

    // 已知版本集合: 数据库记录 + 游戏目录中实际存在的版本
    let mut known_version_ids: std::collections::HashSet<String> = versions
        .iter()
        .filter_map(|v| v.get("version_id").and_then(|x| x.as_str()).map(|s| s.to_string()))
        .collect();
    let game_versions_dir = game_dir.join("versions");
    if let Ok(entries) = std::fs::read_dir(&game_versions_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if path.join(format!("{}.json", name)).exists() {
                    known_version_ids.insert(name.to_string());
                }
            }
        }
    }

    // ---------- 2. 迁移旧版全局 mods 目录 ----------
    if legacy_global_mods_dir != global_mods_dir && legacy_global_mods_dir.is_dir() {
        std::fs::create_dir_all(&global_mods_dir).ok();
        for (name, path, _, _) in collect_mod_files(&legacy_global_mods_dir) {
            if move_file(&path, &global_mods_dir) {
                info!("迁移旧版全局模组到 {:?}: {}", global_mods_dir, name);
                summary.migrated += 1;
            }
        }
        let _ = std::fs::remove_dir(&legacy_global_mods_dir);
    }

    // ---------- 3. 收集需要扫描的文件夹 ----------
    // 未隔离版本共用全局 mods 目录; 隔离版本使用自己的实例目录
    let global_mods_scanned = global_mods_dir.is_dir();
    let mut folder_instances: Vec<(String, PathBuf)> = vec![("global".to_string(), global_mods_dir.clone())];
    if instances_root.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&instances_root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let instance = match path.file_name().and_then(|n| n.to_str()) {
                    Some(name) => name.to_string(),
                    None => continue,
                };
                let mods_dir = path.join("mods");
                if !mods_dir.is_dir() {
                    continue;
                }
                // 每个版本的实例目录都独立扫描, 保证"版本隔离"开启前后都能看到该版本自己的模组.
                // 已删除版本残留的目录不扫描 (文件保留, 由版本删除流程处理).
                if !known_version_ids.contains(&instance) {
                    continue;
                }
                folder_instances.push((instance, mods_dir));
            }
        }
    }

    // ---------- 4. 建立数据库索引 ----------
    // (instance_id, file_name) -> 可能有多条历史记录 (旧版按文件名生成的 mod_id 与新版 local_ mod_id 并存),
    // 因此用 Vec 保存, 后续会保留元数据最完整的一条并清理重复行.
    let mut db_index: HashMap<(String, String), Vec<(String, bool, bool, String)>> = HashMap::new();
    for m in &db_mods {
        let instance = m.get("instance_id").and_then(|x| x.as_str()).unwrap_or("global");
        let file = m.get("file_name").and_then(|x| x.as_str()).unwrap_or("");
        let mod_id = m.get("mod_id").and_then(|x| x.as_str()).unwrap_or("");
        if file.is_empty() || mod_id.is_empty() {
            continue;
        }
        let has_loader = m
            .get("mod_loader")
            .and_then(|x| x.as_str())
            .map(|s| !s.is_empty() && s != "Unknown")
            .unwrap_or(false);
        db_index
            .entry((instance.to_string(), file.to_string()))
            .or_default()
            .push((
                mod_id.to_string(),
                m.get("enabled").and_then(|x| x.as_bool()).unwrap_or(true),
                has_loader,
                m.get("installed_at").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            ));
    }

    // ---------- 5. 扫描文件并补齐数据库记录 ----------
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for (instance, dir) in &folder_instances {
        for (file_name, path, file_size, enabled) in collect_mod_files(dir) {
            summary.scanned_files += 1;
            seen.insert((instance.clone(), file_name.clone()));

            if let Some(rows) = db_index.get(&(instance.clone(), file_name.clone())) {
                // 同一文件存在多条历史记录时, 优先保留已识别加载器的那条
                let primary_idx = rows.iter().position(|row| row.2).unwrap_or(0);
                let (mod_id, db_enabled, has_loader, installed_at) = &rows[primary_idx];

                // 清理重复的历史记录: 否则同一文件会在模组页重复展示成"未知加载器 / vunknown"
                if rows.len() > 1 {
                    let guard = db_state.inner().database.lock();
                    if let Some(db) = guard.as_ref() {
                        for (i, row) in rows.iter().enumerate() {
                            if i == primary_idx {
                                continue;
                            }
                            match db.delete_mod(instance, &row.0) {
                                Ok(()) => info!("清理重复模组记录: {} / {}", instance, row.0),
                                Err(e) => warn!("清理重复模组记录失败: {} / {}: {}", instance, row.0, e),
                            }
                        }
                    }
                }

                // 已有记录: 同步启用状态
                if *db_enabled != enabled {
                    let guard = db_state.inner().database.lock();
                    if let Some(db) = guard.as_ref() {
                        if let Err(e) = db.update_mod_status(instance, mod_id, enabled) {
                            warn!("同步模组启用状态失败: {}: {}", file_name, e);
                        }
                    }
                }

                // 补齐/刷新模组图标缓存 (非启动器安装的模组也能显示头像)
                let icon_dir = crate::utils::get_app_base_dir().join("cache").join("mod_icons");
                std::fs::create_dir_all(&icon_dir).ok();
                let icon_path = icon_dir.join(format!("{}.png", mod_id));
                if !icon_path.exists() {
                    crate::managers::mod_metadata::extract_mod_icon(&path, &icon_path);
                }

                // 旧记录缺少加载器信息时读取 JAR 元数据补齐,
                // 让模组页的加载器标签/不匹配检测能正常工作.
                if !*has_loader {
                    if let Ok(metadata) = ModMetadata::from_jar(&path) {
                        let now = chrono::Utc::now().to_rfc3339();
                        let payload = serde_json::json!({
                            "instance_id": instance,
                            "mod_id": mod_id,
                            "internal_mod_id": metadata.mod_id,
                            "file_name": file_name,
                            "display_name": metadata.name,
                            "version": metadata.version,
                            "authors": serde_json::to_string(&metadata.authors).unwrap_or_default(),
                            "description": metadata.description,
                            "file_size": file_size,
                            "enabled": enabled,
                            "mod_loader": format!("{:?}", metadata.mod_loader),
                            "installed_at": if installed_at.is_empty() { now.clone() } else { installed_at.clone() },
                            "updated_at": now,
                            "source_path": path.to_string_lossy(),
                        });
                        let guard = db_state.inner().database.lock();
                        if let Some(db) = guard.as_ref() {
                            if let Ok(conn) = db.get_connection() {
                                let manager = ModManager::new(conn);
                                if let Err(e) = manager.save_mod(mod_id, &payload) {
                                    warn!("补齐模组元数据失败: {}: {}", file_name, e);
                                }
                            }
                        }
                    }
                }
                continue;
            }

            // 新发现的文件: 读取 JAR 元数据后写入数据库
            let metadata = ModMetadata::from_jar(&path).ok();
            let display_name = metadata
                .as_ref()
                .map(|m| m.name.clone())
                .unwrap_or_else(|| file_name.clone());
            let mod_version = metadata
                .as_ref()
                .map(|m| m.version.clone())
                .unwrap_or_else(|| "unknown".to_string());
            let authors = metadata
                .as_ref()
                .map(|m| serde_json::to_string(&m.authors).unwrap_or_default());
            let description = metadata.as_ref().map(|m| m.description.clone());
            let mod_loader = metadata.as_ref().map(|m| format!("{:?}", m.mod_loader));
            let internal_mod_id = metadata.as_ref().map(|m| m.mod_id.clone());

            let now = chrono::Utc::now().to_rfc3339();
            let mod_id = mod_id_from_file(&file_name);

            // 提取 JAR 内图标到缓存, 让本地模组也有头像
            let icon_dir = crate::utils::get_app_base_dir().join("cache").join("mod_icons");
            std::fs::create_dir_all(&icon_dir).ok();
            let icon_path = icon_dir.join(format!("{}.png", mod_id));
            if !icon_path.exists() {
                crate::managers::mod_metadata::extract_mod_icon(&path, &icon_path);
            }

            let payload = serde_json::json!({
                "instance_id": instance,
                "mod_id": mod_id,
                "internal_mod_id": internal_mod_id,
                "file_name": file_name,
                "display_name": display_name,
                "version": mod_version,
                "authors": authors,
                "description": description,
                "file_size": file_size,
                "enabled": enabled,
                "mod_loader": mod_loader,
                "installed_at": now,
                "updated_at": now,
                "source_path": path.to_string_lossy(),
            });

            let guard = db_state.inner().database.lock();
            if let Some(db) = guard.as_ref() {
                match db.get_connection() {
                    Ok(conn) => {
                        let manager = ModManager::new(conn);
                        match manager.save_mod(&mod_id, &payload) {
                            Ok(_) => {
                                info!("扫描入库模组: {} ({})", file_name, instance);
                                summary.imported += 1;
                            }
                            Err(e) => warn!("扫描入库模组失败: {}: {}", file_name, e),
                        }
                    }
                    Err(e) => warn!("读取数据库连接失败, 跳过入库 {}: {}", file_name, e),
                }
            }
        }
    }

    // ---------- 6. 清理幽灵模组记录 ----------
    // 记录存在, 但磁盘上已没有对应文件 → 删除
    let mut ghost_mods: Vec<(String, String)> = Vec::new();
    for ((instance, file_name), rows) in &db_index {
        // 实例本身已不存在 (版本被删除) → 记录无效
        if instance != "global" && !known_version_ids.contains(instance) {
            for (mod_id, _, _, _) in rows {
                ghost_mods.push((instance.clone(), mod_id.clone()));
            }
            continue;
        }
        // 全局 mods 目录不存在时不做清理, 避免游戏目录临时不可用导致误删记录
        if instance == "global" && !global_mods_scanned {
            continue;
        }
        if !seen.contains(&(instance.clone(), file_name.clone())) {
            for (mod_id, _, _, _) in rows {
                ghost_mods.push((instance.clone(), mod_id.clone()));
            }
        }
    }
    if !ghost_mods.is_empty() {
        let guard = db_state.inner().database.lock();
        if let Some(db) = guard.as_ref() {
            for (instance, mod_id) in &ghost_mods {
                match db.delete_mod(instance, mod_id) {
                    Ok(_) => summary.removed += 1,
                    Err(e) => warn!("清理幽灵模组失败: {}/{}: {}", instance, mod_id, e),
                }
            }
        }
    }

    info!(
        "本地模组同步完成: 扫描 {} 个文件, 新增 {}, 迁移 {}, 清理 {}",
        summary.scanned_files, summary.imported, summary.migrated, summary.removed
    );
    Ok(summary)
}
