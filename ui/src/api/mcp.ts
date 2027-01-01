import { invoke } from '@tauri-apps/api/core'

export interface McpStatus {
  running: boolean
  port: number
  allow_lan: boolean
  allow_write: boolean
  token: string
  local_url: string
  lan_url: string
  tool_count: number
}

export interface McpConfig {
  enabled: boolean
  port: number
  allowLan: boolean
  allowWrite: boolean
  token: string
}

export const MCP_CONFIG_KEY = 'zty-mcp-config'

export const DEFAULT_MCP_CONFIG: McpConfig = {
  enabled: false,
  port: 3927,
  allowLan: false,
  allowWrite: false,
  token: ''
}

export const MCP_READONLY_COMMANDS: readonly string[] = [
  'get_app_info',
  'get_app_version',
  'get_app_paths',
  'get_data_dir',
  'get_config',
  'get_preset_list',
  'get_skin_config',
  'get_system_info',
  'get_cpu_info',
  'get_memory_info',
  'get_hostname',
  'get_platform',
  'get_architecture',
  'read_recent_logs_command',
  'read_specific_log_file_command',
  'query_logs_command',
  'get_log_files_command',
  'get_log_stats_command',
  'get_all_versions',
  'scan_local_versions',
  'fetch_version_manifest',
  'get_download_progress',
  'get_all_download_progress',
  'get_version_launch_config',
  'get_launch_phases',
  'get_running_processes',
  'get_process_stats',
  'read_latest_crash_report',
  'list_version_logs',
  'read_version_log',
  'get_all_accounts',
  'invoke_command_get_saved_account',
  'generate_offline_uuid',
  'yggdrasil_get_accounts',
  'offline_skin_get_all',
  'scan_java_versions',
  'get_java_versions',
  'validate_java',
  'get_recommended_java',
  'get_supported_java_versions',
  'get_installed_javas',
  'get_all_mods',
  'search_mods',
  'get_mod_detail',
  'get_platform_mod_versions',
  'get_mod_categories',
  'check_mod_updates',
  'get_mod_statistics',
  'list_game_packs',
  'fetch_mod_loaders',
  'fetch_mod_loader_versions',
  'check_mod_loader_compatibility',
  'find_optifine_versions',
  'get_all_worlds',
  'list_world_backups',
  'list_screenshots',
  'get_screenshot_thumbnail',
  'list_servers',
  'server_host_list',
  'server_host_status',
  'server_host_logs',
  'netplay_get_status',
  'netplay_get_local_ips',
  'netplay_frp_status',
  'frp_get_config',
  'frp_get_status',
  'check_launcher_update',
  'list_echoes',
  'music_list'
]

export const MCP_WRITE_COMMANDS: readonly string[] = [
  'update_config',
  'update_game_config',
  'update_java_config',
  'update_download_config',
  'update_ui_config',
  'apply_preset',
  'reset_config',
  'reload_config',
  'export_config',
  'import_config',
  'update_skin_config',
  'optimize_memory',
  'export_logs_command',
  'download_version',
  'cancel_download',
  'delete_version',
  'copy_version',
  'set_version_isolation',
  'set_version_favorite',
  'update_version_launch_config',
  'launch_game_with_progress',
  'launch_game_with_java_choice',
  'cancel_game_launch',
  'stop_process',
  'export_version',
  'import_version',
  'invoke_command_select_account',
  'invoke_command_refresh_account',
  'invoke_command_logout',
  'yggdrasil_select_account',
  'yggdrasil_login',
  'yggdrasil_refresh_account',
  'littleskin_manual_login',
  'offline_skin_assign',
  'download_java',
  'cancel_java_download',
  'update_mod_status',
  'delete_mod',
  'batch_toggle_mods',
  'download_mod_file',
  'install_mod',
  'install_local_mod',
  'install_mod_dependencies',
  'sync_local_mods',
  'import_modpack',
  'export_modpack',
  'toggle_game_pack',
  'import_game_pack',
  'open_mods_folder',
  'open_resourcepacks_folder',
  'install_mod_loader',
  'launch_optifine_installer',
  'backup_worlds',
  'restore_world_backup',
  'import_world',
  'export_world',
  'open_screenshots_folder',
  'add_server',
  'update_server',
  'delete_server',
  'server_host_create',
  'server_host_start',
  'server_host_stop',
  'netplay_create_room',
  'netplay_join_room',
  'netplay_disconnect',
  'netplay_frp_start_host',
  'netplay_frp_start_guest',
  'netplay_frp_stop',
  'frp_start_tunnel',
  'frp_stop_tunnel',
  'download_launcher_update',
  'open_blueprint',
  'wiki_browser_open',
  'wiki_browser_close',
  'add_echo',
  'music_enable',
  'overlay_toggle',
  'overlay_set_enabled'
]

const MCP_ALLOWED_COMMANDS = new Set<string>([...MCP_READONLY_COMMANDS, ...MCP_WRITE_COMMANDS])

export function isMcpCommandAllowed(command: string): boolean {
  return typeof command === 'string' && MCP_ALLOWED_COMMANDS.has(command)
}

export function loadMcpConfig(): McpConfig {
  try {
    const raw = localStorage.getItem(MCP_CONFIG_KEY)
    if (!raw) return { ...DEFAULT_MCP_CONFIG }
    const data = JSON.parse(raw)
    return {
      enabled: Boolean(data.enabled),
      port: Number(data.port) || DEFAULT_MCP_CONFIG.port,
      allowLan: Boolean(data.allowLan),
      allowWrite: Boolean(data.allowWrite),
      token: ''
    }
  } catch {
    return { ...DEFAULT_MCP_CONFIG }
  }
}

export function saveMcpConfig(config: McpConfig) {
  try {
    localStorage.setItem(
      MCP_CONFIG_KEY,
      JSON.stringify({
        enabled: config.enabled,
        port: config.port,
        allowLan: config.allowLan,
        allowWrite: config.allowWrite
      })
    )
  } catch (e) {
    console.warn('保存 MCP 配置失败:', e)
  }
}

export async function mcpStart(
  port: number,
  allowLan: boolean,
  token: string,
  allowWrite = false
): Promise<McpStatus> {
  return await invoke('mcp_start', { port, allowLan, token, allowWrite })
}

export async function mcpStop(): Promise<McpStatus> {
  return await invoke('mcp_stop')
}

export async function mcpGetStatus(): Promise<McpStatus> {
  return await invoke('mcp_get_status')
}

export async function autoStartMcpServer() {
  const config = loadMcpConfig()
  if (!config.enabled) return
  try {
    const status = await mcpStart(config.port, config.allowLan, '', config.allowWrite)
    console.info('[MCP] 已按保存的配置自动启动', status.local_url)
  } catch (e) {
    console.warn('[MCP] 自动启动失败:', e)
  }
}
