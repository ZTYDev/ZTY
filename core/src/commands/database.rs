use std::path::PathBuf;
use std::sync::Arc;
use tauri::{command, State};
// Bug-023 修复: 使用 parking_lot::Mutex 替代 std::sync::Mutex，
// parking_lot::Mutex 不会中毒（poisoning），lock() 直接返回 guard 而非 Result，
// 避免持有锁期间线程 panic 导致后续 .lock().unwrap() 永久 panic 的问题。
use parking_lot::Mutex;

use crate::managers::database::{DatabaseManager, DatabaseStats};

pub struct DatabaseAppState {
    pub database: Arc<Mutex<Option<DatabaseManager>>>,
}

/// 一次性清理: 旧版曾把微软/摩江账号写进 SQLite accounts 表, 这些行没有令牌,
/// 有的还带 is_selected=true, 正是"账号页显示 A、启动用 B"的原料。
/// 先备份整库再删, 只在确实有残留行时才动手。
fn purge_legacy_official_accounts(manager: &DatabaseManager, base_path: &str) {
    let count = match manager.count_legacy_official_accounts() {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!("[Migrate] 统计旧版微软账号行失败: {}", e);
            return;
        }
    };
    if count == 0 {
        return;
    }

    let backup_path = PathBuf::from(base_path).join(format!(
        "zty_launcher.db.bak-{}",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    if let Err(e) = manager.backup(&backup_path) {
        tracing::warn!(
            "[Migrate] 清理前备份数据库失败, 保留 {} 条旧微软账号行: {}",
            count,
            e
        );
        return;
    }

    match manager.purge_legacy_official_accounts() {
        Ok(deleted) => tracing::info!(
            "[Migrate] 已清理 {} 条旧版微软/摩江账号行, 备份: {:?}",
            deleted,
            backup_path
        ),
        Err(e) => tracing::warn!("[Migrate] 清理旧版微软账号行失败: {}", e),
    }
}

/// DB-16 修复: init_database 幂等性检查, 路径一致时跳过重复初始化,
/// 路径不同时显式关闭旧连接, 避免数据库连接泄漏.
#[command]
pub async fn init_database(
    state: State<'_, DatabaseAppState>,
    base_path: String,
) -> Result<(), String> {
    // DB-07 修复: 数据库初始化可能涉及 I/O, 使用 spawn_blocking 包裹
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let mut db = db.lock();

        // DB-16 修复: 检查是否已初始化
        if let Some(existing) = db.as_ref() {
            let expected_path = std::path::Path::new(&base_path).join("zty_launcher.db");
            if existing.get_db_path() == &expected_path {
                tracing::info!("数据库已初始化且路径一致, 跳过重复初始化");
                return Ok(());
            }
            // 路径不同, 关闭旧连接
            if let Some(old) = db.take() {
                tracing::info!("检测到已有 DatabaseManager, 显式关闭旧连接");
                drop(old);
            }
        }

        let mut manager = DatabaseManager::new(PathBuf::from(&base_path));
        manager.initialize().map_err(|e| e.to_string())?;
        purge_legacy_official_accounts(&manager, &base_path);
        *db = Some(manager);
        Ok(())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// DB-07 修复: 所有命令通过 spawn_blocking 执行数据库调用, 避免阻塞异步运行时.
#[command]
pub async fn save_version(
    state: State<'_, DatabaseAppState>,
    version: serde_json::Value,
) -> Result<(), String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.save_version(&version).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 把模组文件从一个目录复制到另一个目录 (跳过已存在的同名文件).
/// 仅复制 `.jar` / `.jar.disabled`, 不处理子目录.
pub(crate) fn copy_mod_files(src: &std::path::Path, dst: &std::path::Path) -> u64 {
    if !src.is_dir() || src == dst {
        return 0;
    }
    if std::fs::create_dir_all(dst).is_err() {
        return 0;
    }
    let mut copied = 0u64;
    let entries = match std::fs::read_dir(src) {
        Ok(entries) => entries,
        Err(_) => return 0,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) => name,
            None => continue,
        };
        let lower = name.to_lowercase();
        if !(lower.ends_with(".jar") || lower.ends_with(".jar.disabled")) {
            continue;
        }
        let target = dst.join(name);
        if target.exists() {
            continue;
        }
        if std::fs::copy(&path, &target).is_ok() {
            copied += 1;
        }
    }
    copied
}

/// 保存版本隔离开关.
///
/// 开关切换时同步复制已有模组, 避免"开启隔离后进游戏发现模组全没了":
/// - 开启隔离: `<gameDir>/mods` → `ZTY/instances/<version_id>/mods`
/// - 关闭隔离: `ZTY/instances/<version_id>/mods` → `<gameDir>/mods`
///
/// 复制是非破坏性的 (目标已存在同名文件则跳过), 因此不会影响其他版本的模组.
/// 返回复制的模组文件数量.
#[command]
pub async fn set_version_isolation(
    state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
    version_id: String,
    isolated: bool,
) -> Result<u64, String> {
    crate::utils::validate_version_id(&version_id)?;
    let game_directory = {
        let config = config_state
            .config_manager
            .get_config()
            .map_err(|e| e.to_string())?;
        config.game.game_directory.clone()
    };
    let data_dir = crate::utils::get_app_base_dir();
    let game_dir = crate::utils::resolve_game_dir(&data_dir, &game_directory);

    // 先复制模组再写数据库: 即使该版本没有数据库记录 (本地扫描发现的版本),
    // 前端回退保存完整记录时, 模组也已经同步到隔离目录.
    let global_mods = game_dir.join("mods");
    let instance_mods = crate::utils::ensure_instance_data_dir(&version_id).join("mods");
    let copied = if isolated {
        let mut count = copy_mod_files(&global_mods, &instance_mods);
        // 加载器版本 (如 1.20.1-forge) 还需要继承原版实例的模组:
        // 用户可能先在原版实例里装好模组, 之后才安装加载器.
        let base_version = {
            let guard = state.database.lock();
            guard
                .as_ref()
                .and_then(|db| db.get_all_versions().ok())
                .and_then(|versions| {
                    versions
                        .into_iter()
                        .find(|v| v["version_id"].as_str() == Some(version_id.as_str()))
                        .and_then(|v| v["inherits_from"].as_str().map(|s| s.to_string()))
                })
        };
        if let Some(base) = base_version {
            if base != version_id {
                let base_mods = crate::utils::instance_data_dir(&base).join("mods");
                let extra = copy_mod_files(&base_mods, &instance_mods);
                if extra > 0 {
                    tracing::info!("从原版实例 {} 继承 {} 个模组到 {}", base, extra, version_id);
                    count += extra;
                }
            }
        }
        count
    } else {
        copy_mod_files(&instance_mods, &global_mods)
    };
    tracing::info!(
        "版本 {} 隔离设置为 {}，同步模组 {} 个",
        version_id,
        isolated,
        copied
    );

    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        match manager.update_version_isolation(&version_id, isolated) {
            Ok(true) => Ok(copied),
            Ok(false) => Err("数据库中没有该版本记录，无法保存隔离设置".to_string()),
            Err(e) => Err(e.to_string()),
        }
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 读取某个版本的独立启动配置。
///
/// 数据库中没有该版本记录时返回全部字段为 null 的结构,
/// 前端可据此统一渲染"跟随全局"状态, 无需额外判空。
#[command]
pub async fn get_version_launch_config(
    state: State<'_, DatabaseAppState>,
    version_id: String,
) -> Result<serde_json::Value, String> {
    crate::utils::validate_version_id(&version_id)?;
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        let value = manager
            .get_version_launch_config(&version_id)
            .map_err(|e| e.to_string())?;
        Ok(value.unwrap_or_else(|| {
            serde_json::json!({
                "version_id": version_id,
                "java_path": null,
                "min_memory": null,
                "max_memory": null,
                "jvm_args": null,
                "window_width": null,
                "window_height": null,
                "fullscreen": null,
                "auto_join_server": null,
                "auto_join_port": null,
                "pre_launch_command": null,
                "favorite": null,
            })
        }))
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 保存某个版本的独立启动配置 (Java 路径 / 内存 / JVM 参数 / 窗口尺寸 / 全屏)。
#[command]
pub async fn update_version_launch_config(
    state: State<'_, DatabaseAppState>,
    version_id: String,
    config: serde_json::Value,
) -> Result<bool, String> {
    crate::utils::validate_version_id(&version_id)?;
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager
            .update_version_launch_config(&version_id, &config)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 收藏 / 取消收藏某个版本 (常用置顶)。
#[command]
pub async fn set_version_favorite(
    state: State<'_, DatabaseAppState>,
    version_id: String,
    favorite: bool,
) -> Result<bool, String> {
    crate::utils::validate_version_id(&version_id)?;
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref()
            .ok_or("数据库未初始化".to_string())?;
        manager
            .set_version_favorite(&version_id, favorite)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn get_all_versions(
    state: State<'_, DatabaseAppState>,
) -> Result<Vec<serde_json::Value>, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.get_all_versions().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

// 注意: delete_version 命令已移至 commands::version::delete_version
// 该命令需要同时删除数据库记录和文件系统版本目录, 依赖 DownloadState 和 AppState,
// 因此放在 version.rs 中 (与 scan_local_versions 相同的依赖).
// 数据库层的 delete_version 方法仍保留在 DatabaseManager 中供内部调用.

#[command]
pub async fn save_account(
    state: State<'_, DatabaseAppState>,
    account: serde_json::Value,
) -> Result<(), String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.save_account(&account).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn get_all_accounts(
    state: State<'_, DatabaseAppState>,
) -> Result<Vec<serde_json::Value>, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.get_all_accounts().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn delete_account(
    state: State<'_, DatabaseAppState>,
    uuid: String,
) -> Result<(), String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.delete_account(&uuid).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn save_mod(
    state: State<'_, DatabaseAppState>,
    mod_data: serde_json::Value,
) -> Result<(), String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.save_mod(&mod_data).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn get_all_mods(
    state: State<'_, DatabaseAppState>,
) -> Result<Vec<serde_json::Value>, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.get_all_mods().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// DB-19 修复: delete_mod 命令必须同时传入 instance_id, 避免跨实例误删.
#[command]
pub async fn delete_mod(
    state: State<'_, DatabaseAppState>,
    instance_id: String,
    mod_id: String,
) -> Result<(), String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager
            .delete_mod(&instance_id, &mod_id)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// DB-20 修复: update_mod_status 命令必须同时传入 instance_id, 避免跨实例误改.
#[command]
pub async fn update_mod_status(
    state: State<'_, DatabaseAppState>,
    instance_id: String,
    mod_id: String,
    enabled: bool,
) -> Result<(), String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager
            .update_mod_status(&instance_id, &mod_id, enabled)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn save_setting(
    state: State<'_, DatabaseAppState>,
    key: String,
    value: String,
    value_type: String,
) -> Result<(), String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager
            .save_setting(&key, &value, &value_type)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn get_setting(
    state: State<'_, DatabaseAppState>,
    key: String,
) -> Result<Option<(String, String)>, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.get_setting(&key).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn get_all_settings(
    state: State<'_, DatabaseAppState>,
) -> Result<serde_json::Value, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.get_all_settings().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn set_cache(
    state: State<'_, DatabaseAppState>,
    key: String,
    value: String,
    ttl_seconds: i64,
) -> Result<(), String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager
            .set_cache(&key, &value, ttl_seconds)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn get_cache(
    state: State<'_, DatabaseAppState>,
    key: String,
) -> Result<Option<String>, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.get_cache(&key).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn clear_expired_cache(state: State<'_, DatabaseAppState>) -> Result<usize, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.clear_expired_cache().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn save_launch_history(
    state: State<'_, DatabaseAppState>,
    history: serde_json::Value,
) -> Result<i64, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager
            .save_launch_history(&history)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn get_launch_history(
    state: State<'_, DatabaseAppState>,
    limit: i64,
) -> Result<Vec<serde_json::Value>, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.get_launch_history(limit).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

#[command]
pub async fn get_database_stats(
    state: State<'_, DatabaseAppState>,
) -> Result<DatabaseStats, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.get_stats().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// DB-07 修复: backup 是耗时操作, 必须使用 spawn_blocking 避免阻塞异步运行时.
#[command]
pub async fn backup_database(
    state: State<'_, DatabaseAppState>,
    backup_path: String,
) -> Result<(), String> {
    let db = state.database.clone();
    let backup_path = PathBuf::from(backup_path);
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.backup(&backup_path).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// DB-35 修复: 从备份文件恢复数据库.
/// 调用前必须确保没有其他连接在使用主数据库 (由 spawn_blocking + Mutex 保证).
#[command]
pub async fn restore_database(
    state: State<'_, DatabaseAppState>,
    backup_path: String,
) -> Result<(), String> {
    let db = state.database.clone();
    let backup_path = PathBuf::from(backup_path);
    tokio::task::spawn_blocking(move || {
        let mut guard = db.lock();
        let manager = guard.as_mut().ok_or("数据库未初始化".to_string())?;
        manager
            .restore_from_backup(&backup_path)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

// Bug-025 修复: create_test_data 仅在 debug 构建中可用，release 构建直接返回错误，
// 防止测试数据污染生产环境数据库。
#[command]
pub async fn create_test_data(state: State<'_, DatabaseAppState>) -> Result<(), String> {
    // release 构建直接拒绝执行
    #[cfg(not(debug_assertions))]
    {
        let _ = state;
        return Err("create_test_data 仅在 debug 构建中可用".to_string());
    }

    // debug 构建执行原有逻辑
    #[cfg(debug_assertions)]
    {
        let db = state.database.clone();
        tokio::task::spawn_blocking(move || {
            let guard = db.lock();
            let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
            manager.create_test_data().map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| format!("任务调度失败: {}", e))?
    }
}

pub fn init_database_state() -> DatabaseAppState {
    DatabaseAppState {
        database: Arc::new(Mutex::new(None)),
    }
}
