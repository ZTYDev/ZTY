use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;

use tauri::State;
use tracing::info;

use crate::commands::database::DatabaseAppState;
use crate::utils::validate_instance_id;
use crate::managers::world_backup::{
    backup_instance, ensure_backup_path, list_backups, saves_dir_for, world_name_from_file,
};

pub use crate::managers::world_backup::{auto_backup_before_launch, WorldBackupEntry};

fn resolve_game_dir(
    config_state: &State<'_, crate::commands::config::AppState>,
) -> Result<PathBuf, String> {
    let game_directory = config_state
        .config_manager
        .get_config()
        .map_err(|error| error.to_string())?
        .game
        .game_directory
        .clone();
    Ok(crate::utils::resolve_game_dir(
        &crate::utils::get_app_base_dir(),
        &game_directory,
    ))
}

fn read_isolation(db_state: &State<'_, DatabaseAppState>, instance_id: &str) -> bool {
    let guard = db_state.database.lock();
    guard
        .as_ref()
        .and_then(|db| db.get_version_isolation(instance_id).ok())
        .unwrap_or(false)
}

#[tauri::command]
pub async fn backup_worlds(
    config_state: State<'_, crate::commands::config::AppState>,
    db_state: State<'_, DatabaseAppState>,
    instance_id: String,
    isolated: Option<bool>,
) -> Result<Vec<WorldBackupEntry>, String> {
    validate_instance_id(&instance_id)?;
    let game_dir = resolve_game_dir(&config_state)?;
    let isolated = isolated.unwrap_or_else(|| read_isolation(&db_state, &instance_id));
    let limit = config_state
        .config_manager
        .get_config()
        .map(|config| config.game.world_backup_limit)
        .unwrap_or(5)
        .max(1);

    tokio::task::spawn_blocking(move || {
        let run = backup_instance(
            &instance_id,
            isolated,
            &game_dir,
            limit,
            None,
            &mut |_: usize, _: usize, _: &str| {},
            false,
        )?;
        Ok(run.entries)
    })
    .await
    .map_err(|error| format!("任务调度失败: {}", error))?
}

#[tauri::command]
pub async fn list_world_backups(
    instance_id: String,
) -> Result<Vec<WorldBackupEntry>, String> {
    validate_instance_id(&instance_id)?;
    tokio::task::spawn_blocking(move || Ok(list_backups(&instance_id)))
        .await
        .map_err(|error| format!("任务调度失败: {}", error))?
}

#[tauri::command]
pub async fn restore_world_backup(
    config_state: State<'_, crate::commands::config::AppState>,
    db_state: State<'_, DatabaseAppState>,
    instance_id: String,
    backup_path: String,
    isolated: Option<bool>,
    overwrite: bool,
) -> Result<String, String> {
    validate_instance_id(&instance_id)?;
    let game_dir = resolve_game_dir(&config_state)?;
    let isolated = isolated.unwrap_or_else(|| read_isolation(&db_state, &instance_id));

    tokio::task::spawn_blocking(move || -> Result<String, String> {
        let archive_path = ensure_backup_path(&instance_id, &backup_path)?;
        let world_name = world_name_from_file(
            archive_path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or("无法解析备份文件名".to_string())?,
        );
        let saves_dir = saves_dir_for(&instance_id, isolated, &game_dir);
        std::fs::create_dir_all(&saves_dir)
            .map_err(|error| format!("创建存档目录失败: {}", error))?;
        let target_dir = saves_dir.join(&world_name);

        if target_dir.exists() {
            if !overwrite {
                return Err(format!(
                    "存档 {} 已存在。请确认覆盖后再还原, 避免丢失当前进度",
                    world_name
                ));
            }
            std::fs::remove_dir_all(&target_dir)
                .map_err(|error| format!("删除现有存档失败: {}", error))?;
        }
        std::fs::create_dir_all(&target_dir)
            .map_err(|error| format!("创建存档目录失败: {}", error))?;

        let file = File::open(&archive_path).map_err(|error| format!("打开备份失败: {}", error))?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|error| format!("读取备份归档失败: {}", error))?;
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|error| format!("读取备份条目失败: {}", error))?;
            let Some(relative) = entry.enclosed_name() else {
                continue;
            };
            let output_path = target_dir.join(relative);
            if entry.is_dir() {
                std::fs::create_dir_all(&output_path).ok();
                continue;
            }
            if let Some(parent) = output_path.parent() {
                std::fs::create_dir_all(parent).ok();
            }
            let mut output = File::create(&output_path)
                .map_err(|error| format!("写入存档文件失败: {}", error))?;
            let mut buffer = Vec::new();
            entry
                .read_to_end(&mut buffer)
                .map_err(|error| format!("读取备份内容失败: {}", error))?;
            output
                .write_all(&buffer)
                .map_err(|error| format!("写入存档文件失败: {}", error))?;
        }

        info!("存档 {} 已还原到 {:?}", world_name, target_dir);
        Ok(world_name)
    })
    .await
    .map_err(|error| format!("任务调度失败: {}", error))?
}

#[tauri::command]
pub async fn delete_world_backup(instance_id: String, backup_path: String) -> Result<(), String> {
    validate_instance_id(&instance_id)?;
    tokio::task::spawn_blocking(move || {
        let path = ensure_backup_path(&instance_id, &backup_path)?;
        std::fs::remove_file(&path).map_err(|error| format!("删除备份失败: {}", error))?;
        info!("已删除存档备份: {:?}", path);
        Ok(())
    })
    .await
    .map_err(|error| format!("任务调度失败: {}", error))?
}
