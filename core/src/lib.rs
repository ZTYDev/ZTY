pub mod auth;
pub mod commands;
pub mod managers;
pub mod models;
pub mod seed_map;
pub mod utils;

use commands::ai_assistant::AiAssistantState;
use commands::ai_crash::AiRequestState;
use managers::ConfigManager;
use tauri::{DragDropEvent, Emitter, Manager, WindowEvent};
use utils::init_logger;

/// 单实例保护: 已有实例运行时聚焦其主窗口, 并让当前进程退出.
/// 避免双实例并发写 SQLite / 配置, 以及全局快捷键被抢占后行为异常.
fn ensure_single_instance() -> bool {
    #[cfg(not(windows))]
    {
        true
    }

    #[cfg(windows)]
    unsafe {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{
            CloseHandle, GetLastError, SetLastError, ERROR_ALREADY_EXISTS,
        };
        use windows_sys::Win32::System::Threading::CreateMutexW;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
        };

        let mutex_name: Vec<u16> = OsStr::new("Local\\ZestToYouLauncherSingleInstance")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // 先清空 LastError, 避免 CreateMutexW 成功但保留了旧错误码导致误判
        SetLastError(0);
        let handle = CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr());
        if handle == 0 {
            // 创建互斥量失败时不阻塞正常启动
            return true;
        }

        if GetLastError() == ERROR_ALREADY_EXISTS {
            let title: Vec<u16> = OsStr::new("Zest To You")
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
            if hwnd != 0 {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                } else {
                    ShowWindow(hwnd, SW_SHOW);
                }
                SetForegroundWindow(hwnd);
            }
            CloseHandle(handle);
            return false;
        }

        // 首个实例: 句柄刻意不关闭, 随进程结束由系统回收
        true
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Err(e) = init_logger() {
        eprintln!("Failed to initialize logger: {}", e);
    }

    tracing::info!("Starting Zest To You Launcher");

    if !ensure_single_instance() {
        tracing::info!("检测到已运行的实例, 已聚焦既有窗口并退出");
        return;
    }

    // 使用可执行文件所在目录作为数据目录
    let base_path = utils::get_app_base_dir();

    // 确保 ZTY 目录存在
    std::fs::create_dir_all(&base_path).ok();

    tracing::info!("数据目录: {:?}", base_path);

    let config_manager = std::sync::Arc::new(ConfigManager::new());
    let frontend_ready = commands::app::FrontendReadyState::default();

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_os::init())
        .manage(frontend_ready.clone())
        .manage(commands::config::AppState {
            config_manager: (*config_manager.clone()).clone(),
        })
        .manage(commands::process::init_process_state())
        .manage(commands::database::init_database_state())
        .manage(commands::version::DownloadState::new(base_path.clone()))
        .manage(commands::java_download::JavaDownloadState::new(
            base_path.clone(),
        ))
        .manage(std::sync::Arc::new(
            commands::java_download::GlobalJavaDownloadManager::new(),
        ))
        .manage(commands::game_launch::GameLauncherState::new(
            base_path.clone(),
        ))
        .manage(commands::netplay::init_netplay_state())
        .manage(std::sync::Arc::new(
            commands::netplay_frp::FrpNetplayState::new(),
        ))
        .manage(std::sync::Arc::new(commands::frp::FrpState::new()))
        .manage(std::sync::Arc::new(
            commands::server_host::ServerHostState::new(),
        ))
        .manage(commands::mod_platform::ModPlatformState::new())
        .manage(AiRequestState::default())
        .manage(AiAssistantState::default())
        .manage(commands::overlay::OverlayState::default())
        .manage(managers::mcp::McpState::new())
        .invoke_handler(tauri::generate_handler![
            commands::greet::greet,
            commands::config::get_config,
            commands::config::update_config,
            commands::config::apply_preset,
            commands::config::get_preset_list,
            commands::config::get_config_stats,
            commands::config::update_game_config,
            commands::config::update_java_config,
            commands::config::update_download_config,
            commands::config::update_ui_config,
            commands::config::reload_config,
            commands::config::reset_config,
            commands::config::export_config,
            commands::config::import_config,
            commands::config::list_backups,
            commands::config::restore_backup,
            commands::logger::init_logger_command,
            commands::logger::get_log_config_command,
            commands::logger::set_log_level_command,
            commands::logger::get_current_log_level_command,
            commands::logger::get_preset_levels_command,
            commands::logger::get_preset_formats_command,
            commands::logger::get_preset_rotations_command,
            commands::logger::update_log_config_command,
            commands::logger::flush_logs_command,
            commands::logger::cleanup_old_logs_command,
            commands::logger::get_log_files_command,
            commands::logger::get_log_file_path_command,
            commands::logger::read_recent_logs_command,
            commands::logger::read_specific_log_file_command,
            commands::logger::clear_logs_command,
            commands::logger::is_logger_initialized_command,
            commands::logger::get_log_stats_command,
            commands::logger::get_log_performance_metrics_command,
            commands::logger::query_logs_command,
            commands::logger::desensitize_text_command,
            commands::logger::export_logs_command,
            commands::process::init_process_manager,
            commands::process::start_game,
            commands::process::get_process,
            commands::process::get_all_processes,
            commands::process::get_running_processes,
            commands::process::stop_process,
            commands::process::get_process_stats,
            commands::process::get_process_resource_stats,
            commands::process::get_crash_report,
            commands::process::get_process_history,
            commands::process::get_manager_performance_metrics,
            commands::process::kill_all_processes,
            commands::process::add_process_note,
            commands::database::init_database,
            commands::database::save_version,
            commands::database::set_version_isolation,
            commands::database::get_version_launch_config,
            commands::database::update_version_launch_config,
            commands::database::set_version_favorite,
            commands::database::create_test_data,
            commands::database::get_all_versions,
            commands::version::delete_version,
            commands::version::copy_version,
            commands::database::save_account,
            commands::database::get_all_accounts,
            commands::database::delete_account,
            commands::database::save_mod,
            commands::database::get_all_mods,
            commands::database::delete_mod,
            commands::database::update_mod_status,
            commands::database::save_setting,
            commands::database::get_setting,
            commands::database::get_all_settings,
            commands::database::set_cache,
            commands::database::get_cache,
            commands::database::clear_expired_cache,
            commands::database::save_launch_history,
            commands::database::get_launch_history,
            commands::database::get_database_stats,
            commands::database::backup_database,
            commands::database::restore_database,
            commands::app::frontend_ready,
            commands::app::get_app_info,
            commands::app::get_app_version,
            commands::app::get_app_name,
            commands::app::get_app_paths,
            commands::app::get_data_dir,
            commands::app::get_config_dir,
            commands::app::get_cache_dir,
            commands::app::get_log_dir,
            commands::app::get_temp_dir,
            commands::app::ensure_app_dirs,
            commands::system::get_system_info,
            commands::system::optimize_memory,
            commands::system::get_cpu_info,
            commands::system::get_memory_info,
            commands::system::get_hostname,
            commands::system::get_platform,
            commands::system::get_architecture,
            commands::file::get_file_info,
            commands::file::read_text_file,
            commands::file::write_text_file,
            commands::file::export_settings_file,
            commands::file::read_binary_file,
            commands::file::write_binary_file,
            commands::file::list_directory,
            commands::file::create_directory,
            commands::file::delete_file,
            commands::file::copy_file,
            commands::file::move_file,
            commands::file::file_exists,
            commands::file::is_directory,
            commands::file::get_file_size,
            commands::version::fetch_version_manifest,
            commands::version::download_version,
            commands::version::get_download_progress,
            commands::version::get_all_download_progress,
            commands::version::cancel_download,
            commands::version::pause_download,
            commands::version::resume_download,
            commands::version::scan_local_versions,
            commands::mod_loader::fetch_mod_loaders,
            commands::mod_loader::fetch_mod_loader_versions,
            commands::mod_loader::check_mod_loader_compatibility,
            commands::mod_loader::install_mod_loader,
            commands::java::scan_java_versions,
            commands::java::validate_java,
            commands::java::get_java_versions,
            commands::java::get_recommended_java,
            commands::java_download::get_supported_distributions,
            commands::java_download::get_supported_java_versions,
            commands::java_download::get_current_platform,
            commands::java_download::get_java_download_info,
            commands::java_download::download_java,
            commands::java_download::get_installed_javas,
            commands::java_download::validate_java_install,
            commands::java_download::cancel_java_download,
            commands::java_download::get_java_download_status,
            commands::game_launch::get_recommended_java_for_version,
            commands::game_launch::get_installed_javas_for_game,
            commands::game_launch::get_java_directory,
            commands::game_launch::launch_game_with_progress,
            commands::game_launch::launch_game_with_java_choice,
            commands::game_launch::check_java_installed,
            commands::game_launch::download_java_for_game,
            commands::game_launch::get_launch_phases,
            commands::game_launch::cancel_game_launch,
            commands::game_launch::read_latest_crash_report,
            commands::dialog::open_directory_dialog,
            commands::dialog::open_file_dialog,
            commands::dialog::open_files_dialog,
            commands::dialog::save_file_dialog,
            commands::msa_new::generate_offline_uuid,
            commands::msa_new::invoke_command_browser_login,
            commands::msa_new::invoke_command_device_login,
            commands::msa_new::invoke_command_device_poll,
            commands::msa_new::invoke_command_get_saved_account,
            commands::msa_new::invoke_command_logout,
            commands::msa_new::invoke_command_cancel_login,
            commands::msa_new::invoke_command_select_account,
            commands::msa_new::invoke_command_refresh_account,
            commands::msa_new::invoke_command_get_account_token,
            commands::mods::batch_save_mods,
            commands::mods::batch_toggle_mods,
            commands::mods::batch_delete_mods,
            commands::mods::filter_mods_by_version,
            commands::mods::get_mod_conflicts,
            commands::mods::resolve_conflict,
            commands::mods::cleanup_resolved_conflicts,
            commands::mods::add_dependency,
            commands::mods::batch_add_dependencies,
            commands::mods::validate_all_dependencies,
            commands::mods::get_unsatisfied_dependencies,
            commands::mods::save_mod_version,
            commands::mods::get_mod_versions,
            commands::mods::get_all_mod_versions,
            commands::mods::save_resourcepack,
            commands::mods::get_all_resourcepacks,
            commands::mods::batch_toggle_resourcepacks,
            commands::mods::delete_resourcepack,
            commands::mods::get_enabled_resourcepacks,
            commands::mods::save_world,
            commands::mods::get_all_worlds,
            commands::mods::get_favorite_worlds,
            commands::mods::increment_play_count,
            commands::mods::export_world,
            commands::mods::import_world,
            commands::mods::set_active_world,
            commands::mods::get_active_world,
            commands::mods::delete_world,
            commands::mods::get_mod_statistics,
            commands::netplay::netplay_get_status,
            commands::netplay::netplay_get_logs,
            commands::netplay::netplay_create_room,
            commands::netplay::netplay_join_room,
            commands::netplay::netplay_disconnect,
            commands::netplay::netplay_server_start,
            commands::netplay::netplay_server_stop,
            commands::netplay::netplay_get_server_status,
            commands::netplay::netplay_get_local_ips,
            commands::netplay_frp::netplay_frp_default_server,
            commands::netplay_frp::netplay_frp_start_host,
            commands::netplay_frp::netplay_frp_start_guest,
            commands::netplay_frp::netplay_frp_status,
            commands::netplay_frp::netplay_frp_logs,
            commands::netplay_frp::netplay_frp_stop,
            commands::radmin::radmin_get_status,
            commands::radmin::radmin_launch,
            commands::radmin::radmin_check_minecraft,
            commands::frp::frp_get_config,
            commands::frp::frp_save_config,
            commands::frp::frp_ensure_client,
            commands::frp::frp_start_tunnel,
            commands::frp::frp_stop_tunnel,
            commands::frp::frp_get_status,
            commands::frp::frp_get_logs,
            commands::frp::frp_open_dir,
            commands::frp::openfrp_verify_token,
            commands::frp::openfrp_list_proxies,
            commands::server_host::server_host_core_types,
            commands::server_host::server_host_core_versions,
            commands::server_host::server_host_core_builds,
            commands::server_host::server_host_list,
            commands::server_host::server_host_create,
            commands::server_host::server_host_update,
            commands::server_host::server_host_delete,
            commands::server_host::server_host_open_dir,
            commands::server_host::server_host_start,
            commands::server_host::server_host_stop,
            commands::server_host::server_host_send_command,
            commands::server_host::server_host_status,
            commands::server_host::server_host_logs,
            commands::mod_platform::search_mods,
            commands::mod_platform::get_mod_detail,
            commands::mod_platform::get_platform_mod_versions,
            commands::mod_platform::get_mod_categories,
            commands::mod_platform::download_mod_file,
            commands::mod_platform::install_mod,
            commands::mod_platform::install_local_mod,
            commands::mod_platform::check_mod_updates,
            commands::mod_platform::get_mod_version_dependencies,
            commands::mod_platform::import_modpack,
            commands::mod_platform::install_mod_dependencies,
            commands::mod_platform::open_mods_folder,
            commands::mod_platform::get_instance_resource_dirs,
            commands::mod_platform::get_installed_mod_logos,
            commands::mod_platform::resolve_local_mod_platform,
            commands::mod_platform::export_modpack,
            commands::mod_platform::install_local_resourcepack,
            commands::mod_platform::open_resourcepacks_folder,
            commands::mod_platform::translate_text,
            commands::mods::save_mod_preset,
            commands::mods::load_mod_preset,
            commands::mods::get_mod_presets,
            commands::mods::delete_mod_preset,
            commands::yggdrasil::yggdrasil_login,
            commands::yggdrasil::yggdrasil_get_accounts,
            commands::yggdrasil::yggdrasil_delete_account,
            commands::yggdrasil::yggdrasil_select_account,
            commands::yggdrasil::yggdrasil_clear_selection,
            commands::yggdrasil::yggdrasil_refresh_account,
            commands::yggdrasil::yggdrasil_fetch_skin,
            commands::yggdrasil::yggdrasil_get_account_token,
            commands::yggdrasil::yggdrasil_check_authlib_injector,
            commands::yggdrasil::yggdrasil_install_authlib_injector,
            commands::littleskin::littleskin_start_auth,
            commands::littleskin::littleskin_complete_auto,
            commands::littleskin::littleskin_cancel_auth,
            commands::littleskin::littleskin_manual_login,
            commands::littleskin::littleskin_select_profile,
            commands::ai_assistant::ai_assistant_chat,
            commands::ai_assistant::cancel_ai_assistant,
            commands::ai_assistant::save_ai_memory,
            commands::ai_assistant::load_ai_memory,
            commands::ai_crash::call_ai_api,
            commands::ai_crash::cancel_ai_api,
            commands::config::get_skin_config,
            commands::config::update_skin_config,
            commands::config::get_ui_layout,
            commands::config::set_ui_layout,
            commands::config::get_account_session_days,
            commands::config::set_account_session_days,
            commands::config::get_account_session_status,
            commands::config::expire_account_session,
            commands::offline_skin::offline_skin_get_all,
            commands::offline_skin::offline_skin_get_for_uuid,
            commands::offline_skin::offline_skin_import_png,
            commands::offline_skin::offline_skin_import_and_assign,
            commands::offline_skin::offline_skin_fetch_official,
            commands::offline_skin::offline_skin_assign,
            commands::offline_skin::offline_skin_remove,
            commands::offline_skin::offline_skin_get_thumbnail,
            commands::music::music_enable,
            commands::music::music_get_dir,
            commands::music::music_is_enabled,
            commands::music::music_list,
            commands::music::music_read,
            commands::music::music_import,
            commands::music::music_delete,
            commands::music::music_open_folder,
            commands::overlay::overlay_set_enabled,
            commands::overlay::overlay_is_enabled,
            commands::overlay::overlay_show,
            commands::overlay::overlay_hide,
            commands::overlay::overlay_toggle,
            commands::overlay::overlay_set_expanded,
            commands::overlay::overlay_focus_main,
            commands::overlay::overlay_capture_screenshot,
            commands::overlay::overlay_get_fps,
            commands::wiki::wiki_browser_open,
            commands::wiki::wiki_browser_set_bounds,
            commands::wiki::wiki_browser_show,
            commands::wiki::wiki_browser_hide,
            commands::wiki::wiki_browser_close,
            commands::wiki::wiki_browser_reload,
            commands::wiki::wiki_browser_home,
            commands::wiki::open_internal_browser,
            commands::blueprint::read_block_textures,
            commands::skin_upload::msa_upload_skin,
            commands::skin_upload::yggdrasil_upload_skin,
            commands::skin_upload::fetch_remote_skin_data_url,
            commands::skin_upload::fetch_player_skin_data_url,
            commands::mod_sync::sync_local_mods,
            commands::mod_sync::copy_global_mods_to_instance,
            commands::world_backup::backup_worlds,
            commands::world_backup::list_world_backups,
            commands::world_backup::restore_world_backup,
            commands::world_backup::delete_world_backup,
            commands::version_export::export_version,
            commands::version_export::import_version,
            commands::version_export::inspect_version_archive,
            commands::version_logs::list_version_logs,
            commands::version_logs::read_version_log,
            commands::version_logs::open_version_logs_dir,
            commands::screenshot::list_screenshots,
            commands::screenshot::get_screenshot_thumbnail,
            commands::screenshot::delete_screenshot,
            commands::screenshot::open_screenshots_folder,
            commands::screenshot::open_screenshot,
            commands::content_packs::list_game_packs,
            commands::content_packs::list_datapack_worlds,
            commands::content_packs::list_instance_worlds,
            commands::content_packs::install_datapack_to_world_bytes,
            commands::content_packs::toggle_game_pack,
            commands::content_packs::delete_game_pack,
            commands::content_packs::import_game_pack,
            commands::content_packs::open_game_packs_folder,
            commands::servers::list_servers,
            commands::servers::add_server,
            commands::servers::update_server,
            commands::servers::delete_server,
            commands::servers::open_servers_folder,
            commands::optifine::launch_optifine_installer,
            commands::optifine::find_optifine_versions,
            commands::updater::check_launcher_update,
            commands::updater::download_launcher_update,
            commands::echo::list_echoes,
            commands::echo::add_echo,
            commands::echo::delete_echo,
            commands::echo::like_echo,
            commands::echo::like_github_echo,
            commands::echo::echo_repo_url,
            commands::blueprint::open_blueprint,
            commands::schematic_preview::schematic_preview_open,
            commands::schematic_preview::schematic_preview_read_chunk,
            commands::schematic_preview::schematic_preview_block_info,
            commands::schematic_preview::schematic_preview_apply_edits,
            commands::schematic_preview::schematic_preview_transform,
            commands::schematic_preview::schematic_preview_list_instance_files,
            commands::schematic_preview::schematic_preview_close,
            commands::schematic_preview::schematic_preview_cancel,
            commands::schematic_preview::schematic_preview_export_sponge,
            commands::schematic_preview::schematic_preview_export_litematic,
            commands::mod_translation::mod_translation_analyze,
            commands::mod_translation::mod_translation_translate,
            commands::mod_translation::mod_translation_cancel,
            commands::mod_translation::mod_translation_cancel_analysis,
            commands::mod_translation::mod_translation_list_tasks,
            commands::mod_translation::mod_translation_get_task,
            commands::mod_translation::mod_translation_dismiss_task,
            commands::mod_translation::mod_jar_path,
            commands::seed_map::seed_map_profiles,
            commands::seed_map::seed_map_render_tile,
            commands::seed_map::seed_map_find_features,
            commands::seed_map::seed_map_spawn,
            commands::seed_map::seed_map_biome_at,
            commands::seed_map::seed_map_scan_ores,
            commands::seed_map::seed_map_cancel_ore_scan,
            commands::seed_map::seed_map_read_level_dat,
            commands::seed_map::seed_map_structure_details,
            commands::seed_map::seed_map_container_loot,
            commands::seed_map::seed_map_underground_tile,
            commands::seed_map::seed_map_underground_volume,
            commands::seed_map::seed_map_cancel_underground,
            commands::mcp::mcp_start,
            commands::mcp::mcp_stop,
            commands::mcp::mcp_get_status,
            commands::mcp::mcp_invoke_response,
        ])
        .setup(|app| {
            let window = app.get_webview_window("main").unwrap();
            window.set_title("Zest To You").unwrap();

            // 版本隔离目录升级: ZTY/versions/<id> -> ZTY/instances/<id>
            // 放到后台线程执行, 避免旧数据较多时拖慢启动.
            tauri::async_runtime::spawn_blocking(|| {
                utils::migrate_all_legacy_instances();
            });

            // 旧账号合并同样放后台: PBKDF2 210000 轮单次约 190ms, 账号多时同步跑会把
            // 窗口拖成"未响应". 迁移完成后再通知前端重载账号列表.
            let migrate_handle = app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                match crate::auth::legacy_migration::migrate_accounts_json_once() {
                    Ok(0) => {}
                    Ok(count) => {
                        tracing::info!("[Migrate] 已把 {} 个旧账号合并进 ms_accounts.json", count);
                        if let Err(e) = migrate_handle.emit("accounts-migrated", count) {
                            tracing::warn!("[Migrate] 迁移完成事件发送失败: {}", e);
                        }
                    }
                    Err(e) => tracing::warn!("[Migrate] 旧账号迁移未执行: {}", e),
                }
            });

            // 联机日志改为事件推送, 需要注入 AppHandle
            if let Some(netplay_state) =
                app.try_state::<crate::managers::netplay::NetplayState>()
            {
                netplay_state.set_app_handle(app.handle().clone());
            }

            // 启动时最小化: 在页面加载前读取持久化配置并立即执行,
            // 避免前端初始化完成后才最小化导致窗口已经完整弹出.
            let start_minimized = app
                .try_state::<commands::config::AppState>()
                .and_then(|state| state.config_manager.get_config().ok())
                .map(|config| config.game.start_minimized)
                .unwrap_or(false);

            // PCL 布局的「窗口大小」: 启动时按 ui 配置恢复上次选择的尺寸
            if let Some((width, height)) = app
                .try_state::<commands::config::AppState>()
                .and_then(|state| state.config_manager.get_config().ok())
                .map(|config| (config.ui.window_width, config.ui.window_height))
            {
                if width >= 800 && height >= 600 {
                    let _ = window.set_size(tauri::LogicalSize::new(width as f64, height as f64));
                    tracing::info!("[Window] 恢复窗口大小 {}x{}", width, height);
                }
            }
            tracing::info!("[Window] start_minimized={}", start_minimized);
            if start_minimized {
                // 窗口默认隐藏启动; 延迟到 WebView 完成首次显示后再 show + minimize,
                // 避免"先完整弹出再最小化"或最小化状态被首次显示覆盖.
                let win = window.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    for _ in 0..6 {
                        let _ = win.show();
                        let _ = win.minimize();
                        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                        if win.is_minimized().unwrap_or(false) {
                            break;
                        }
                    }
                });
                tracing::info!("[Window] 已按设置启动时最小化");
            } else {
                let _ = window.show();
                let _ = window.set_focus();
            }

            // 整合包拖拽导入: 监听窗口 DragDropEvent, 仅对 .zip/.mrpack 文件 emit 事件
            // 前端监听 modpack-drop / modpack-drag-enter / modpack-drag-leave 事件
            let drop_window = window.clone();
            window.on_window_event(move |evt| {
                match evt {
                    WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                        for path in paths {
                            let path_str = path.to_string_lossy().to_string();
                            let lower = path_str.to_lowercase();
                            if lower.ends_with(".zip") || lower.ends_with(".mrpack") {
                                let _ = drop_window
                                    .emit("modpack-drop", serde_json::json!({ "path": path_str }));
                            }
                        }
                    }
                    WindowEvent::DragDrop(DragDropEvent::Enter { .. }) => {
                        let _ = drop_window.emit("modpack-drag-enter", ());
                    }
                    WindowEvent::DragDrop(DragDropEvent::Over { .. }) => {
                        let _ = drop_window.emit("modpack-drag-enter", ());
                    }
                    WindowEvent::DragDrop(DragDropEvent::Leave) => {
                        let _ = drop_window.emit("modpack-drag-leave", ());
                    }
                    // 主窗口是应用唯一入口; 隐藏的 overlay 窗口仍存在, 若不显式退出,
                    // 关闭主窗口后进程会继续驻留在后台.
                    WindowEvent::CloseRequested { .. } => {
                        tracing::info!("[Window] 主窗口关闭, 退出应用");
                        let app_handle = drop_window.app_handle();
                        if let Some(overlay) = app_handle.get_webview_window("overlay") {
                            let _ = overlay.close();
                        }
                        app_handle.exit(0);
                    }
                    _ => {}
                }
            });

            // 悬浮工具箱: 启动时隐藏, 注册全局快捷键
            if let Some(overlay) = app.get_webview_window("overlay") {
                #[cfg(windows)]
                commands::overlay::apply_overlay_window_style(&overlay);
                commands::overlay::place_overlay_initial(&overlay);
                let _ = overlay.hide();
            }
            commands::overlay::register_global_hotkeys(app.handle().clone());

            // WebView2 看门狗: 创建失败时 Tauri 只记录日志并继续运行,
            // 外观表现为一个不可见的空窗口 ("双击没反应").
            // 前端挂载后会调用 frontend_ready; 超时未上报则给出可见提示并退出.
            let ready_state = app
                .state::<commands::app::FrontendReadyState>()
                .inner()
                .clone();
            tauri::async_runtime::spawn(async move {
                for _ in 0..40 {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    if ready_state.is_ready() {
                        return;
                    }
                }
                tracing::error!("[WebView] 前端 20 秒内未就绪, 判定 WebView2 初始化失败");
                let _ = rfd::MessageDialog::new()
                    .set_level(rfd::MessageLevel::Error)
                    .set_title("Zest To You 启动失败")
                    .set_description(
                        "WebView2 组件初始化失败, 启动器窗口无法显示内容。\n\n\
                         请确认已安装 Microsoft Edge WebView2 Runtime, 并关闭其他正在运行的 Zest To You 实例后重试。\n\n\
                         参考错误码: 0x8007139F (资源状态不正确)",
                    )
                    .set_buttons(rfd::MessageButtons::Ok)
                    .show();
                std::process::exit(1);
            });

            tracing::info!("Application setup complete");

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
