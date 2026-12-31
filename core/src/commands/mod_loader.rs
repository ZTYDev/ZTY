//! 模组加载器相关 Tauri 命令
//!
//! 暴露给前端的 API:
//! - `fetch_mod_loaders(mc_version)`: 获取所有加载器在指定 MC 版本上的兼容性信息
//! - `fetch_mod_loader_versions(mc_version, loader)`: 获取单个加载器的可用版本
//! - `check_mod_loader_compatibility(mc_version, loader)`: 仅判断兼容性 (不请求 API)
//! - `install_mod_loader(request)`: 安装加载器, 写入 versions/<id>-<loader>/

use crate::commands::config::AppState as ConfigAppState;
use crate::commands::database::DatabaseAppState;
use crate::managers::mod_loader_manager::{
    LoaderCompatibility, LoaderInstallRequest, LoaderInstallResult, ModLoaderManager,
    ModLoaderType,
};
use std::path::PathBuf;
use tauri::State;
use tracing::info;

/// 从配置获取游戏根目录 (绝对路径, 相对路径基于 ZTY 数据目录解析)
fn resolve_game_directory(config_state: &ConfigAppState) -> Result<PathBuf, String> {
    let config = config_state.config_manager.get_config().map_err(|e| e.to_string())?;
    let data_dir = crate::utils::get_app_base_dir();
    Ok(crate::utils::resolve_game_dir(&data_dir, &config.game.game_directory))
}

/// 获取指定 Minecraft 版本下所有模组加载器的兼容性与可用版本列表
///
/// 返回 4 个加载器 (Fabric/Forge/Quilt/NeoForge) 的兼容性信息数组。
/// 前端可据此展示哪些加载器可选、各加载器的可选版本列表。
#[tauri::command]
pub async fn fetch_mod_loaders(
    mc_version: String,
    config_state: State<'_, ConfigAppState>,
) -> Result<Vec<LoaderCompatibility>, String> {
    info!("[mod-loader] 获取 MC {} 的所有加载器信息", mc_version);

    let game_directory = resolve_game_directory(&config_state)?;

    let manager = ModLoaderManager::new(game_directory);
    manager.get_all_loaders(&crate::utils::version_display_id(&mc_version)).await
}

/// 获取指定 Minecraft 版本下指定加载器的可用版本列表
#[tauri::command]
pub async fn fetch_mod_loader_versions(
    mc_version: String,
    loader: ModLoaderType,
    config_state: State<'_, ConfigAppState>,
) -> Result<LoaderCompatibility, String> {
    info!(
        "[mod-loader] 获取 MC {} 的 {} 版本列表",
        mc_version,
        loader.display_name()
    );

    let game_directory = resolve_game_directory(&config_state)?;

    let manager = ModLoaderManager::new(game_directory);
    Ok(manager.get_loader_versions(loader, &crate::utils::version_display_id(&mc_version)).await)
}

/// 仅检查指定加载器与 Minecraft 版本的兼容性 (不请求 API)
///
/// 返回 (supported, reason)。reason 为 None 表示完全兼容;
/// 不为 None 表示不支持或部分支持, 文本给出原因/警告。
#[tauri::command]
pub fn check_mod_loader_compatibility(
    mc_version: String,
    loader: ModLoaderType,
) -> Result<serde_json::Value, String> {
    let (supported, reason) = ModLoaderManager::check_support(loader, &crate::utils::version_display_id(&mc_version));
    Ok(serde_json::json!({
        "loader": loader,
        "mc_version": mc_version,
        "supported": supported,
        "reason": reason,
    }))
}

/// 安装模组加载器到本地 versions 目录
///
/// 调用方需在调用前确保原版 MC 版本已下载 (作为 inheritsFrom)。
/// 此命令只写入加载器的 version JSON, 不下载原版 JAR/libraries。
#[tauri::command]
pub async fn install_mod_loader(
    request: LoaderInstallRequest,
    config_state: State<'_, ConfigAppState>,
    db_state: State<'_, DatabaseAppState>,
) -> Result<LoaderInstallResult, String> {
    info!(
        "[mod-loader] 安装 {} {} for MC {}",
        request.loader.display_name(),
        request.loader_version,
        request.minecraft_version
    );
    crate::utils::validate_version_id(&request.minecraft_version)?;
    if let Some(custom_id) = &request.custom_version_id {
        crate::utils::validate_version_id(custom_id)?;
    }

    let game_directory = resolve_game_directory(&config_state)?;

    // 每次安装都生成带时间戳的唯一版本 ID, 避免覆盖上一次安装的加载器版本
    let timestamp_tag = chrono::Local::now().format("%Y%m%d%H%M%S%3f").to_string();
    let versions_root = game_directory.join("versions");
    let loader_base_id = format!(
        "{}-{}",
        crate::utils::version_display_id(&request.minecraft_version),
        request.loader.as_str()
    );
    let loader_unique_id = crate::utils::unique_version_id(&versions_root, &loader_base_id, &timestamp_tag);
    let request = LoaderInstallRequest {
        custom_version_id: Some(loader_unique_id.clone()),
        ..request
    };

    let manager = ModLoaderManager::new(game_directory);
    let result = match manager.install_loader(&request).await {
        Ok(result) => result,
        Err(e) => {
            let _ = std::fs::remove_dir(versions_root.join(&loader_unique_id));
            return Err(e);
        }
    };

    // 写入完成标记与时间戳, 供版本扫描判断安装完整性
    let loader_dir = versions_root.join(&result.version_id);
    std::fs::write(
        loader_dir.join(".zty-complete"),
        chrono::Utc::now().to_rfc3339(),
    )
    .map_err(|e| format!("写入完成标记失败: {}", e))?;
    std::fs::write(
        loader_dir.join(crate::utils::VERSION_TIMESTAMP_FILE),
        &timestamp_tag,
    )
    .map_err(|e| format!("写入时间戳标记失败: {}", e))?;

    // 加载器版本继承原版版本的隔离设置
    let base_isolated = {
        let guard = db_state.inner().database.lock();
        guard.as_ref()
            .and_then(|db| db.get_version_isolation(&request.minecraft_version).ok())
            .unwrap_or(false)
    };

    // 将加载器版本保存到数据库 (作为版本记录的一部分)
    let db_version = serde_json::json!({
        "version_id": result.version_id,
        "version_type": "release",
        "release_time": chrono::Utc::now().to_rfc3339(),
        "time": chrono::Utc::now().to_rfc3339(),
        "main_class": result.main_class,
        "assets": "",
        "java_version": null,
        "server_jar": false,
        "downloads_count": 0,
        "last_played": null,
        "play_time": 0,
        "isolated": base_isolated,
        "is_custom": true,
        "installed": true,
        "mod_loader": request.loader.as_str(),
        "mod_loader_version": request.loader_version,
        "inherits_from": result.inherits_from,
    });

    {
        let db_guard = db_state.inner().database.lock();
        if let Some(db_manager) = db_guard.as_ref() {
            if let Err(e) = db_manager.save_version(&db_version) {
                tracing::warn!("[mod-loader] 保存加载器版本到数据库失败: {}", e);
            }
        }
    }

    // 加载器版本继承原版实例的模组: 用户可能先在原版实例装好模组, 之后才安装加载器
    if base_isolated {
        let parent_mods = crate::utils::instance_data_dir(&result.inherits_from).join("mods");
        let target = crate::utils::ensure_instance_data_dir(&result.version_id).join("mods");
        let extra = crate::commands::database::copy_mod_files(&parent_mods, &target);
        if extra > 0 {
            info!(
                "[mod-loader] 已从原版实例继承 {} 个模组到 {}",
                extra, result.version_id
            );
        }
    }

    Ok(result)
}
