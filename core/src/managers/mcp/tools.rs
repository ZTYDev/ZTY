//! MCP 对外暴露的工具定义与命令目录

use serde_json::{json, Value};

/// 工具数量 (供状态展示)
pub fn tool_count() -> usize {
    4
}

/// `tools/list` 返回内容
pub fn definitions() -> Value {
    json!({
        "tools": [
            {
                "name": "launcher_invoke",
                "description": "调用启动器命令。默认只允许只读查询类命令；删除、写入、执行、下载、安装等写操作需在启动器 MCP 设置中显式开启。先用 launcher_list_commands 查询可用命令名，再通过 command + args 调用。args 使用与前端 invoke 相同的参数名。",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string", "description": "Tauri 命令名，如 get_all_versions" },
                        "args": { "type": "object", "description": "命令参数对象，可为空" }
                    },
                    "required": ["command"]
                }
            },
            {
                "name": "launcher_list_commands",
                "description": "列出启动器可调用的全部命令目录（按功能分组），配合 launcher_invoke 使用。",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "launcher_info",
                "description": "获取启动器基本信息：版本、数据目录、运行平台、MCP 工具数量。",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "launcher_navigate",
                "description": "让启动器界面跳转到指定页面，如 /versions、/mods、/settings、/blueprint。",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "页面路由，例如 /versions" }
                    },
                    "required": ["path"]
                }
            }
        ]
    })
}

const COMMAND_GROUPS: &[(&str, &[&str])] = &[
    (
        "应用与配置",
        &[
            "get_app_info",
            "get_app_version",
            "get_app_paths",
            "get_data_dir",
            "get_config",
            "update_config",
            "update_game_config",
            "update_java_config",
            "update_download_config",
            "update_ui_config",
            "apply_preset",
            "get_preset_list",
            "reset_config",
            "reload_config",
            "export_config",
            "import_config",
            "get_skin_config",
            "update_skin_config",
        ],
    ),
    (
        "系统与日志",
        &[
            "get_system_info",
            "get_cpu_info",
            "get_memory_info",
            "optimize_memory",
            "get_hostname",
            "get_platform",
            "get_architecture",
            "read_recent_logs_command",
            "read_specific_log_file_command",
            "query_logs_command",
            "get_log_files_command",
            "export_logs_command",
            "get_log_stats_command",
        ],
    ),
    (
        "版本与启动",
        &[
            "get_all_versions",
            "scan_local_versions",
            "fetch_version_manifest",
            "download_version",
            "get_download_progress",
            "get_all_download_progress",
            "cancel_download",
            "delete_version",
            "copy_version",
            "set_version_isolation",
            "set_version_favorite",
            "get_version_launch_config",
            "update_version_launch_config",
            "launch_game_with_progress",
            "launch_game_with_java_choice",
            "get_launch_phases",
            "cancel_game_launch",
            "get_running_processes",
            "stop_process",
            "get_process_stats",
            "read_latest_crash_report",
            "list_version_logs",
            "read_version_log",
            "export_version",
            "import_version",
        ],
    ),
    (
        "账号",
        &[
            "get_all_accounts",
            "invoke_command_get_saved_account",
            "invoke_command_select_account",
            "invoke_command_refresh_account",
            "invoke_command_logout",
            "generate_offline_uuid",
            "yggdrasil_get_accounts",
            "yggdrasil_select_account",
            "yggdrasil_login",
            "yggdrasil_refresh_account",
            "littleskin_manual_login",
            "offline_skin_get_all",
            "offline_skin_assign",
        ],
    ),
    (
        "Java",
        &[
            "scan_java_versions",
            "get_java_versions",
            "validate_java",
            "get_recommended_java",
            "get_supported_java_versions",
            "download_java",
            "get_installed_javas",
            "cancel_java_download",
        ],
    ),
    (
        "模组与资源",
        &[
            "get_all_mods",
            "update_mod_status",
            "delete_mod",
            "batch_toggle_mods",
            "search_mods",
            "get_mod_detail",
            "get_platform_mod_versions",
            "get_mod_categories",
            "download_mod_file",
            "install_mod",
            "install_local_mod",
            "install_mod_dependencies",
            "check_mod_updates",
            "get_mod_statistics",
            "sync_local_mods",
            "import_modpack",
            "export_modpack",
            "list_game_packs",
            "toggle_game_pack",
            "import_game_pack",
            "open_mods_folder",
            "open_resourcepacks_folder",
        ],
    ),
    (
        "加载器",
        &[
            "fetch_mod_loaders",
            "fetch_mod_loader_versions",
            "check_mod_loader_compatibility",
            "install_mod_loader",
            "find_optifine_versions",
            "launch_optifine_installer",
        ],
    ),
    (
        "世界、截图与服务器",
        &[
            "get_all_worlds",
            "backup_worlds",
            "list_world_backups",
            "restore_world_backup",
            "import_world",
            "export_world",
            "list_screenshots",
            "get_screenshot_thumbnail",
            "open_screenshots_folder",
            "list_servers",
            "add_server",
            "update_server",
            "delete_server",
            "server_host_list",
            "server_host_create",
            "server_host_start",
            "server_host_stop",
            "server_host_status",
            "server_host_logs",
        ],
    ),
    (
        "联机与网络",
        &[
            "netplay_get_status",
            "netplay_create_room",
            "netplay_join_room",
            "netplay_disconnect",
            "netplay_get_local_ips",
            "netplay_frp_start_host",
            "netplay_frp_start_guest",
            "netplay_frp_status",
            "netplay_frp_stop",
            "frp_get_config",
            "frp_start_tunnel",
            "frp_stop_tunnel",
            "frp_get_status",
        ],
    ),
    (
        "官方更新、Wiki、蓝图与杂项",
        &[
            "check_launcher_update",
            "download_launcher_update",
            "open_blueprint",
            "wiki_browser_open",
            "wiki_browser_close",
            "list_echoes",
            "add_echo",
            "music_enable",
            "music_list",
            "overlay_toggle",
            "overlay_set_enabled",
        ],
    ),
];

pub const READONLY_COMMANDS: &[&str] = &[
    "get_app_info",
    "get_app_version",
    "get_app_paths",
    "get_data_dir",
    "get_config",
    "get_preset_list",
    "get_skin_config",
    "get_system_info",
    "get_cpu_info",
    "get_memory_info",
    "get_hostname",
    "get_platform",
    "get_architecture",
    "read_recent_logs_command",
    "read_specific_log_file_command",
    "query_logs_command",
    "get_log_files_command",
    "get_log_stats_command",
    "get_all_versions",
    "scan_local_versions",
    "fetch_version_manifest",
    "get_download_progress",
    "get_all_download_progress",
    "get_version_launch_config",
    "get_launch_phases",
    "get_running_processes",
    "get_process_stats",
    "read_latest_crash_report",
    "list_version_logs",
    "read_version_log",
    "get_all_accounts",
    "invoke_command_get_saved_account",
    "generate_offline_uuid",
    "yggdrasil_get_accounts",
    "offline_skin_get_all",
    "scan_java_versions",
    "get_java_versions",
    "validate_java",
    "get_recommended_java",
    "get_supported_java_versions",
    "get_installed_javas",
    "get_all_mods",
    "search_mods",
    "get_mod_detail",
    "get_platform_mod_versions",
    "get_mod_categories",
    "check_mod_updates",
    "get_mod_statistics",
    "list_game_packs",
    "fetch_mod_loaders",
    "fetch_mod_loader_versions",
    "check_mod_loader_compatibility",
    "find_optifine_versions",
    "get_all_worlds",
    "list_world_backups",
    "list_screenshots",
    "get_screenshot_thumbnail",
    "list_servers",
    "server_host_list",
    "server_host_status",
    "server_host_logs",
    "netplay_get_status",
    "netplay_get_local_ips",
    "netplay_frp_status",
    "frp_get_config",
    "frp_get_status",
    "check_launcher_update",
    "list_echoes",
    "music_list",
];

pub const WRITE_COMMANDS: &[&str] = &[
    "update_config",
    "update_game_config",
    "update_java_config",
    "update_download_config",
    "update_ui_config",
    "apply_preset",
    "reset_config",
    "reload_config",
    "export_config",
    "import_config",
    "update_skin_config",
    "optimize_memory",
    "export_logs_command",
    "download_version",
    "cancel_download",
    "delete_version",
    "copy_version",
    "set_version_isolation",
    "set_version_favorite",
    "update_version_launch_config",
    "launch_game_with_progress",
    "launch_game_with_java_choice",
    "cancel_game_launch",
    "stop_process",
    "export_version",
    "import_version",
    "invoke_command_select_account",
    "invoke_command_refresh_account",
    "invoke_command_logout",
    "yggdrasil_select_account",
    "yggdrasil_login",
    "yggdrasil_refresh_account",
    "littleskin_manual_login",
    "offline_skin_assign",
    "download_java",
    "cancel_java_download",
    "update_mod_status",
    "delete_mod",
    "batch_toggle_mods",
    "download_mod_file",
    "install_mod",
    "install_local_mod",
    "install_mod_dependencies",
    "sync_local_mods",
    "import_modpack",
    "export_modpack",
    "toggle_game_pack",
    "import_game_pack",
    "open_mods_folder",
    "open_resourcepacks_folder",
    "install_mod_loader",
    "launch_optifine_installer",
    "backup_worlds",
    "restore_world_backup",
    "import_world",
    "export_world",
    "open_screenshots_folder",
    "add_server",
    "update_server",
    "delete_server",
    "server_host_create",
    "server_host_start",
    "server_host_stop",
    "netplay_create_room",
    "netplay_join_room",
    "netplay_disconnect",
    "netplay_frp_start_host",
    "netplay_frp_start_guest",
    "netplay_frp_stop",
    "frp_start_tunnel",
    "frp_stop_tunnel",
    "download_launcher_update",
    "open_blueprint",
    "wiki_browser_open",
    "wiki_browser_close",
    "add_echo",
    "music_enable",
    "overlay_toggle",
    "overlay_set_enabled",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandTier {
    Read,
    Write,
}

pub fn command_tier(command: &str) -> Option<CommandTier> {
    if READONLY_COMMANDS.contains(&command) {
        Some(CommandTier::Read)
    } else if WRITE_COMMANDS.contains(&command) {
        Some(CommandTier::Write)
    } else {
        None
    }
}

/// 命令目录文本
pub fn catalog_text() -> String {
    let mut text = String::from("Zest To You 启动器可用命令目录\n\n");
    for (group, commands) in COMMAND_GROUPS {
        text.push_str(&format!("## {}\n", group));
        for command in *commands {
            text.push_str("- ");
            text.push_str(command);
            text.push('\n');
        }
        text.push('\n');
    }
    text.push_str("提示: 参数名与前端 invoke 调用保持一致; 不确定参数时先调用 get_config / get_all_versions 等只读命令确认结构。\n");
    text
}
