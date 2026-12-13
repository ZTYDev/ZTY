// ==================== 模组管理 API ====================
use crate::managers::mod_manager::{
    ModBatchOperationResult, ModManager,
    ModConflict, ModDependency, ModVersionInfo, ResourcePack, WorldInfo, ModPreset,
};
use crate::managers::database::DatabaseError;
use super::database::DatabaseAppState;
use tauri::State;

// Bug-041 修复: 不再每次操作都 Connection::open 打开新连接，
// 而是复用共享 DatabaseManager 的连接。通过闭包在持有 parking_lot::Mutex 锁期间
// 借用 &Connection 供 ModManager 使用，避免新连接不继承 PRAGMA 设置及额外开销。
// Bug-023 修复: parking_lot::Mutex::lock() 直接返回 guard，无需 map_err。
fn with_mod_manager<F, R>(state: &State<'_, DatabaseAppState>, f: F) -> Result<R, String>
where
    F: FnOnce(&ModManager<'_>) -> Result<R, DatabaseError>,
{
    let db = state.database.lock();
    let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
    let conn = db_manager.get_connection().map_err(|e| e.to_string())?;
    let manager = ModManager::new(conn);
    f(&manager).map_err(|e| e.to_string())
}

// ==================== 模组批量操作 API ====================

#[tauri::command]
pub async fn batch_save_mods(state: State<'_, DatabaseAppState>, mods: Vec<serde_json::Value>) -> Result<ModBatchOperationResult, String> {
    with_mod_manager(&state, |manager| manager.batch_save_mods(mods))
}

#[tauri::command]
pub async fn batch_toggle_mods(
    state: State<'_, DatabaseAppState>,
    mod_ids: Vec<String>,
    enabled: bool,
    instance_id: Option<String>,
) -> Result<ModBatchOperationResult, String> {
    with_mod_manager(&state, |manager| {
        manager.batch_toggle_mods(&mod_ids, enabled, instance_id.as_deref())
    })
}

#[tauri::command]
pub async fn batch_delete_mods(
    state: State<'_, DatabaseAppState>,
    mod_ids: Vec<String>,
    instance_id: Option<String>,
) -> Result<ModBatchOperationResult, String> {
    with_mod_manager(&state, |manager| {
        manager.batch_delete_mods(&mod_ids, instance_id.as_deref())
    })
}

#[tauri::command]
pub async fn filter_mods_by_version(
    state: State<'_, DatabaseAppState>,
    version: String,
) -> Result<Vec<serde_json::Value>, String> {
    with_mod_manager(&state, |manager| manager.filter_mods_by_version(&version))
}

// ==================== 冲突检测 API ====================

#[tauri::command]
pub async fn get_mod_conflicts(state: State<'_, DatabaseAppState>) -> Result<Vec<ModConflict>, String> {
    with_mod_manager(&state, |manager| manager.get_conflicts())
}

#[tauri::command]
pub async fn resolve_conflict(
    state: State<'_, DatabaseAppState>,
    conflict_id: i64,
) -> Result<(), String> {
    with_mod_manager(&state, |manager| manager.resolve_conflict(conflict_id))
}

#[tauri::command]
pub async fn cleanup_resolved_conflicts(state: State<'_, DatabaseAppState>) -> Result<usize, String> {
    with_mod_manager(&state, |manager| manager.cleanup_resolved_conflicts())
}

// ==================== 依赖管理 API ====================

#[tauri::command]
pub async fn add_dependency(
    state: State<'_, DatabaseAppState>,
    mod_id: String,
    required_mod_id: String,
) -> Result<(), String> {
    with_mod_manager(&state, |manager| manager.add_dependency(&mod_id, &required_mod_id))
}

#[derive(serde::Deserialize)]
pub struct DependencyInfo {
    pub mod_id: String,
    pub required_mod_id: String,
    pub required_version: Option<String>,
    pub version_match_mode: String,
    pub is_optional: bool,
}

#[tauri::command]
pub async fn batch_add_dependencies(
    state: State<'_, DatabaseAppState>,
    dependencies: Vec<DependencyInfo>,
) -> Result<usize, String> {
    let deps: Vec<crate::managers::mod_manager::DependencyInfo> = dependencies.into_iter()
        .map(|d| crate::managers::mod_manager::DependencyInfo {
            mod_id: d.mod_id,
            required_mod_id: d.required_mod_id,
            required_version: d.required_version,
            version_match_mode: d.version_match_mode,
            is_optional: d.is_optional,
        })
        .collect();
    with_mod_manager(&state, |manager| manager.batch_add_dependencies(deps))
}

#[tauri::command]
pub async fn validate_all_dependencies(state: State<'_, DatabaseAppState>) -> Result<Vec<ModDependency>, String> {
    with_mod_manager(&state, |manager| manager.validate_all_dependencies())
}

#[tauri::command]
pub async fn get_unsatisfied_dependencies(
    state: State<'_, DatabaseAppState>,
    instance_id: Option<String>,
) -> Result<Vec<ModDependency>, String> {
    with_mod_manager(&state, |manager| {
        match instance_id.as_deref().map(str::trim) {
            Some(id) if !id.is_empty() => manager.get_unsatisfied_dependencies_for_instance(id),
            _ => manager.get_unsatisfied_dependencies(),
        }
    })
}

// ==================== 模组版本管理 API ====================

#[tauri::command]
pub async fn save_mod_version(
    state: State<'_, DatabaseAppState>,
    mod_id: String,
    version: String,
    file_name: String,
    file_size: i64,
) -> Result<(), String> {
    with_mod_manager(&state, |manager| manager.save_mod_version(&mod_id, &version, &file_name, file_size))
}

#[tauri::command]
pub async fn get_mod_versions(state: State<'_, DatabaseAppState>, mod_id: String) -> Result<Vec<ModVersionInfo>, String> {
    with_mod_manager(&state, |manager| manager.get_mod_versions(&mod_id))
}

#[tauri::command]
pub async fn get_all_mod_versions(state: State<'_, DatabaseAppState>) -> Result<Vec<ModVersionInfo>, String> {
    with_mod_manager(&state, |manager| manager.get_all_mod_versions())
}

// ==================== 资源包管理 API ====================

#[tauri::command]
pub async fn save_resourcepack(
    state: State<'_, DatabaseAppState>,
    name: String,
    file_name: String,
    path: String,
    size: i64,
    description: Option<String>,
    author: Option<String>,
    enabled: bool,
    install_path: Option<String>,
    version: Option<String>,
) -> Result<ResourcePack, String> {
    let resourcepack = ResourcePack {
        id: 0,
        name,
        file_name,
        path,
        size,
        description,
        author,
        enabled,
        install_path,
        version,
        created_at: chrono::Utc::now().to_rfc3339(),
        updated_at: chrono::Utc::now().to_rfc3339(),
    };

    // MOD-12 修复: 不再 clone 后返回, 而是返回 manager.save_resourcepack 的结果 (带正确 id)
    with_mod_manager(&state, |manager| manager.save_resourcepack(&resourcepack))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_all_resourcepacks(state: State<'_, DatabaseAppState>) -> Result<Vec<ResourcePack>, String> {
    with_mod_manager(&state, |manager| manager.get_all_resourcepacks())
}

#[tauri::command]
pub async fn batch_toggle_resourcepacks(
    state: State<'_, DatabaseAppState>,
    pack_ids: Vec<i64>,
    enabled: bool,
) -> Result<usize, String> {
    with_mod_manager(&state, |manager| manager.batch_toggle_resourcepacks(&pack_ids, enabled))
}

#[tauri::command]
pub async fn delete_resourcepack(state: State<'_, DatabaseAppState>, file_name: String) -> Result<(), String> {
    with_mod_manager(&state, |manager| manager.delete_resourcepack(&file_name))
}

#[tauri::command]
pub async fn get_enabled_resourcepacks(state: State<'_, DatabaseAppState>) -> Result<Vec<ResourcePack>, String> {
    with_mod_manager(&state, |manager| manager.get_enabled_resourcepacks())
}

// ==================== 世界存档管理 API ====================

#[tauri::command]
pub async fn save_world(
    state: State<'_, DatabaseAppState>,
    name: String,
    file_name: String,
    path: String,
    size: i64,
    last_played: Option<String>,
    play_count: i64,
    is_favorite: bool,
    tags: Option<String>,
    description: Option<String>,
    is_active: bool,
    last_imported_at: Option<String>,
    backup_path: Option<String>,
    backup_size: i64,
) -> Result<WorldInfo, String> {
    let world = WorldInfo {
        id: 0,
        name,
        file_name,
        path,
        size,
        last_played,
        play_count,
        is_favorite,
        tags,
        description,
        is_active,
        last_imported_at,
        backup_path,
        backup_size,
        created_at: chrono::Utc::now().to_rfc3339(),
        updated_at: chrono::Utc::now().to_rfc3339(),
    };

    // MOD-12 修复: 返回 manager.save_world 的结果 (带正确 id)
    with_mod_manager(&state, |manager| manager.save_world(&world))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_all_worlds(state: State<'_, DatabaseAppState>) -> Result<Vec<WorldInfo>, String> {
    with_mod_manager(&state, |manager| manager.get_all_worlds())
}

#[tauri::command]
pub async fn get_favorite_worlds(state: State<'_, DatabaseAppState>) -> Result<Vec<WorldInfo>, String> {
    with_mod_manager(&state, |manager| manager.get_favorite_worlds())
}

#[tauri::command]
pub async fn increment_play_count(
    state: State<'_, DatabaseAppState>,
    world_id: i64,
) -> Result<(), String> {
    with_mod_manager(&state, |manager| manager.increment_play_count(world_id))
}

#[tauri::command]
pub async fn export_world(
    state: State<'_, DatabaseAppState>,
    world_id: i64,
    export_path: String,
) -> Result<String, String> {
    with_mod_manager(&state, |manager| manager.export_world(world_id, &export_path))
}

#[tauri::command]
pub async fn import_world(
    state: State<'_, DatabaseAppState>,
    import_path: String,
    instance_id: String,
) -> Result<WorldInfo, String> {
    with_mod_manager(&state, |manager| manager.import_world(&import_path, &instance_id))
}

#[tauri::command]
pub async fn set_active_world(
    state: State<'_, DatabaseAppState>,
    world_id: i64,
) -> Result<(), String> {
    with_mod_manager(&state, |manager| manager.set_active_world(world_id))
}

#[tauri::command]
pub async fn get_active_world(state: State<'_, DatabaseAppState>) -> Result<Option<WorldInfo>, String> {
    with_mod_manager(&state, |manager| manager.get_active_world())
}

#[tauri::command]
pub async fn delete_world(
    state: State<'_, DatabaseAppState>,
    world_id: i64,
) -> Result<(), String> {
    with_mod_manager(&state, |manager| manager.delete_world(world_id))
}

#[tauri::command]
pub async fn get_mod_statistics(state: State<'_, DatabaseAppState>) -> Result<serde_json::Value, String> {
    with_mod_manager(&state, |manager| {
        let all_mods = manager.get_all_mods()?;
        let total_mods = all_mods.len();
        let enabled_mods = all_mods.iter()
            .filter(|m| m["enabled"].as_bool().unwrap_or(true))
            .count();

        let conflicts_count = manager.get_conflicts()?
            .into_iter()
            .filter(|c| !c.resolved)
            .count();

        let unsatisfied_deps = manager.validate_all_dependencies()?
            .into_iter()
            .filter(|d| !d.is_satisfied)
            .count();

        let total_packs = manager.get_all_resourcepacks()?.len();
        let enabled_packs = manager.get_enabled_resourcepacks()?.len();

        let total_worlds = manager.get_all_worlds()?.len();
        let favorite_worlds = manager.get_favorite_worlds()?.len();
        let active_world = manager.get_active_world()?.is_some();

        Ok(serde_json::json!({
            "total_mods": total_mods,
            "enabled_mods": enabled_mods,
            "disabled_mods": total_mods - enabled_mods,
            "conflicts": conflicts_count,
            "unsatisfied_dependencies": unsatisfied_deps,
            "total_resourcepacks": total_packs,
            "enabled_resourcepacks": enabled_packs,
            "disabled_resourcepacks": total_packs - enabled_packs,
            "total_worlds": total_worlds,
            "favorite_worlds": favorite_worlds,
            "active_world": active_world,
        }))
    })
}

// ==================== 模组预设 API ====================

#[tauri::command]
pub async fn save_mod_preset(
    state: State<'_, DatabaseAppState>,
    name: String,
    instance_id: String,
    mod_ids: Vec<String>,
    mod_loader: Option<String>,
) -> Result<(), String> {
    with_mod_manager(&state, |manager| manager.save_mod_preset(&name, &instance_id, &mod_ids, mod_loader.as_deref()))
}

#[tauri::command]
pub async fn load_mod_preset(
    state: State<'_, DatabaseAppState>,
    name: String,
    instance_id: String,
) -> Result<ModPreset, String> {
    with_mod_manager(&state, |manager| manager.load_mod_preset(&name, &instance_id))
}

#[tauri::command]
pub async fn get_mod_presets(
    state: State<'_, DatabaseAppState>,
    instance_id: String,
) -> Result<Vec<ModPreset>, String> {
    with_mod_manager(&state, |manager| manager.get_mod_presets(&instance_id))
}

#[tauri::command]
pub async fn delete_mod_preset(
    state: State<'_, DatabaseAppState>,
    name: String,
    instance_id: String,
) -> Result<(), String> {
    with_mod_manager(&state, |manager| manager.delete_mod_preset(&name, &instance_id))
}