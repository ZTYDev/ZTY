import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getVersion as getTauriVersion } from '@tauri-apps/api/app'

// 检查是否在 Tauri 环境中
function isTauriAvailable() {
  // 检查多个可能的 Tauri 标识
  if (typeof window === 'undefined') return false

  const hasTauri = (
    '__TAURI__' in window ||
    '__TAURI_INTERNALS__' in window ||
    (window.navigator?.userAgent?.includes('Tauri'))
  )

  // 额外检查：如果有 invoke 函数可用，说明是 Tauri 环境
  if (hasTauri) {
    try {
      return typeof invoke !== 'undefined'
    } catch {
      return false
    }
  }

  return false
}

// UI-14 修复: 统一的事件监听工具, 消除 listenToLaunchProgress /
// listenToJavaDownloadProgress / listenToVersionDownloadProgress 之间的代码重复.
//
// 旧实现: 三个函数各自复制了 "Promise resolve 前组件已卸载" 的竞态修复逻辑,
// 一处修复 bug 另一处可能遗漏. 现在统一到 createSafeListener, 保持同一份实现.
//
// 该函数返回同步的 unlisten 函数 (与 useTauriEvent.listenEvent 不同, 后者只能在组件
// setup 上下文中使用并自动清理). createSafeListener 适用于非组件场景 (如 launchGame
// 内部包装监听), 调用方需手动调用返回的 unlisten 函数.
export function createSafeListener<T>(
  event: string,
  callback: (payload: T) => void,
  browserModeWarning: string
): () => void {
  if (!isTauriAvailable()) {
    console.warn(browserModeWarning)
    return () => {}
  }

  let unlisten: (() => void) | null = null
  let shouldUnlisten = false

  listen<T>(event, (e) => {
    callback(e.payload)
  }).then((fn) => {
    // 如果在 Promise resolve 前清理已被调用, 立即执行 unlisten 避免泄漏
    if (shouldUnlisten) {
      fn()
    } else {
      unlisten = fn
    }
  })

  return () => {
    shouldUnlisten = true
    if (unlisten) {
      unlisten()
    }
  }
}

// ==================== Greet API ====================
export async function greet(name: string): Promise<string> {
  if (!isTauriAvailable()) {
    return `Hello, ${name}! (Browser mode)`
  }
  return await invoke('greet', { name })
}

// ==================== App API ====================
export async function getAppInfo(): Promise<{ name: string; version: string; description: string; authors: string[] }> {
  if (!isTauriAvailable()) {
    return {
      name: "Zest To You",
      version: "0.0.1",
      description: "A Minecraft launcher",
      authors: ["Zest Team"]
    }
  }
  return await invoke('get_app_info')
}

/**
 * 获取启动器版本号。
 *
 * 注意：这里必须用 Tauri 官方的 getVersion()，它读的是 tauri.conf.json 的
 * version 字段，也是 ZTY 布局「关于」页所用的同一个来源。
 *
 * 旧实现走后端 get_app_version 命令，返回的是 env!("CARGO_PKG_VERSION")，
 * 即 core/Cargo.toml 里的 crate 版本（0.0.0）。它和 tauri.conf.json 的
 * version 是两套独立的值，导致 PCL 布局「关于」显示 0.0.0、ZTY 布局显示
 * 3.8.15 —— 同一个应用在两个布局里版本号对不上。统一到这里后不会再漂。
 *
 * 后端命令保留为兜底：万一 getVersion() 在某些环境下不可用，仍能拿到值。
 */
export async function getAppVersion(): Promise<string> {
  if (!isTauriAvailable()) return "0.0.1"
  try {
    const version = await getTauriVersion()
    if (version) return version
  } catch (e) {
    console.warn('getVersion() 获取版本失败, 回退到后端命令:', e)
  }
  try {
    return await invoke('get_app_version')
  } catch (e) {
    console.warn('get_app_version 命令调用失败:', e)
    return "0.0.1"
  }
}

export async function getAppName(): Promise<string> {
  if (!isTauriAvailable()) return "Zest To You"
  return await invoke('get_app_name')
}

export async function getAppPaths(): Promise<{ app_data: string; config: string; cache: string; logs: string; temp: string }> {
  if (!isTauriAvailable()) {
    return {
      app_data: "/tmp/zest/data",
      config: "/tmp/zest/config",
      cache: "/tmp/zest/cache",
      logs: "/tmp/zest/logs",
      temp: "/tmp/zest/temp"
    }
  }
  return await invoke('get_app_paths')
}

export async function getDataDir(): Promise<string | null> {
  if (!isTauriAvailable()) return "/tmp/zest/data"
  return await invoke('get_data_dir')
}

export async function getConfigDir(): Promise<string | null> {
  if (!isTauriAvailable()) return "/tmp/zest/config"
  return await invoke('get_config_dir')
}

export async function getCacheDir(): Promise<string | null> {
  if (!isTauriAvailable()) return "/tmp/zest/cache"
  return await invoke('get_cache_dir')
}

export async function getLogDir(): Promise<string | null> {
  if (!isTauriAvailable()) return "/tmp/zest/logs"
  return await invoke('get_log_dir')
}

export async function getTempDir(): Promise<string | null> {
  if (!isTauriAvailable()) return "/tmp/zest/temp"
  return await invoke('get_temp_dir')
}

export async function ensureAppDirs(): Promise<{ app_data: string; config: string; cache: string; logs: string; temp: string }> {
  if (!isTauriAvailable()) {
    return {
      app_data: "/tmp/zest/data",
      config: "/tmp/zest/config",
      cache: "/tmp/zest/cache",
      logs: "/tmp/zest/logs",
      temp: "/tmp/zest/temp"
    }
  }
  return await invoke('ensure_app_dirs')
}

// ==================== System API ====================
export async function getSystemInfo(): Promise<{ os_name: string; os_version: string; kernel_version: string; hostname: string; cpu_brand: string; cpu_physical_cores: number; cpu_cores: number; cpu_usage_percent: number; total_memory: number; available_memory: number; used_memory: number; memory_usage_percent: number }> {
  if (!isTauriAvailable()) {
    return {
      os_name: "Windows",
      os_version: "10",
      kernel_version: "10.0.19045",
      hostname: "dev-pc",
      cpu_brand: "Intel(R) Core(TM) i7-9700K",
      cpu_physical_cores: 8,
      cpu_cores: 8,
      cpu_usage_percent: 0,
      total_memory: 16777216,
      available_memory: 8388608,
      used_memory: 8388608,
      memory_usage_percent: 50
    }
  }
  return await invoke('get_system_info')
}

/** 真实内存优化: 收缩启动器自身与 WebView2 子进程的工作集, 返回优化前后的真实占用 */
export async function optimizeMemory(): Promise<{ before_mb: number; after_mb: number; freed_mb: number; optimized_processes: number }> {
  if (!isTauriAvailable()) {
    return { before_mb: 0, after_mb: 0, freed_mb: 0, optimized_processes: 0 }
  }
  return await invoke('optimize_memory')
}

export async function getCpuInfo(): Promise<{ brand: string; core_count: number; frequency: number }> {
  if (!isTauriAvailable()) {
    return { brand: "Intel(R) Core(TM) i7-9700K", core_count: 8, frequency: 3600 }
  }
  return await invoke('get_cpu_info')
}

export async function getMemoryInfo(): Promise<{ total: number; available: number; used: number; usage_percent: number }> {
  if (!isTauriAvailable()) {
    return { total: 16777216, available: 8388608, used: 8388608, usage_percent: 50 }
  }
  return await invoke('get_memory_info')
}

export async function getHostname(): Promise<string> {
  if (!isTauriAvailable()) return "dev-pc"
  return await invoke('get_hostname')
}

export async function getPlatform(): Promise<string> {
  if (!isTauriAvailable()) return "windows"
  return await invoke('get_platform')
}

export async function getArchitecture(): Promise<string> {
  if (!isTauriAvailable()) return "x86_64"
  return await invoke('get_architecture')
}

// ==================== Config API ====================
export async function getConfig(): Promise<any> {
  if (!isTauriAvailable()) {
    return {}
  }
  return await invoke('get_config')
}

export async function updateConfig(key: string, value: any): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('updateConfig (browser mode):', key, value)
    return
  }
  return await invoke('update_config', { key, value })
}

export async function applyPreset(presetName: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('applyPreset (browser mode):', presetName)
    return
  }
  return await invoke('apply_preset', { preset: presetName })
}

export async function getPresetList(): Promise<string[]> {
  if (!isTauriAvailable()) return []
  return await invoke('get_preset_list')
}

export async function getConfigStats(): Promise<any> {
  if (!isTauriAvailable()) return {}
  return await invoke('get_config_stats')
}

export async function updateGameConfig(config: any): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('updateGameConfig (browser mode):', config)
    return
  }
  return await invoke('update_game_config', { config })
}

export async function updateJavaConfig(config: any): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('updateJavaConfig (browser mode):', config)
    return
  }
  return await invoke('update_java_config', { config })
}

export async function updateDownloadConfig(config: any): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('updateDownloadConfig (browser mode):', config)
    return
  }
  return await invoke('update_download_config', { config })
}

export async function updateUiConfig(config: any): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('updateUiConfig (browser mode):', config)
    return
  }
  return await invoke('update_ui_config', { config })
}

export async function reloadConfig(): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('reloadConfig (browser mode)')
    return
  }
  return await invoke('reload_config')
}

export async function resetConfig(): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('resetConfig (browser mode)')
    return
  }
  return await invoke('reset_config')
}

export async function exportConfig(targetPath: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('exportConfig (browser mode):', targetPath)
    return
  }
  return await invoke('export_config', { path: targetPath })
}

export async function importConfig(sourcePath: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('importConfig (browser mode):', sourcePath)
    return
  }
  return await invoke('import_config', { path: sourcePath })
}

export async function listBackups(): Promise<any[]> {
  if (!isTauriAvailable()) return []
  return await invoke('list_backups')
}

export async function restoreBackup(backupPath: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('restoreBackup (browser mode):', backupPath)
    return
  }
  return await invoke('restore_backup', { path: backupPath })
}

// ==================== Logger API ====================
export async function initLoggerCommand(): Promise<void> {
  return await invoke('init_logger_command')
}

export async function getLogConfigCommand(): Promise<any> {
  return await invoke('get_log_config_command')
}

export async function setLogLevelCommand(level: string): Promise<void> {
  return await invoke('set_log_level_command', { level })
}

export async function getCurrentLogLevelCommand(): Promise<string> {
  return await invoke('get_current_log_level_command')
}

export async function getPresetLevelsCommand(): Promise<any[]> {
  return await invoke('get_preset_levels_command')
}

export async function getPresetFormatsCommand(): Promise<any[]> {
  return await invoke('get_preset_formats_command')
}

export async function getPresetRotationsCommand(): Promise<any[]> {
  return await invoke('get_preset_rotations_command')
}

export async function updateLogConfigCommand(config: any): Promise<void> {
  return await invoke('update_log_config_command', { config })
}

export async function flushLogsCommand(): Promise<void> {
  return await invoke('flush_logs_command')
}

export async function cleanupOldLogsCommand(): Promise<void> {
  return await invoke('cleanup_old_logs_command')
}

export async function getLogFilesCommand(): Promise<string[]> {
  return await invoke('get_log_files_command')
}

export async function getLogFilePathCommand(): Promise<string> {
  return await invoke('get_log_file_path_command')
}

export async function readRecentLogsCommand(lines?: number): Promise<string[]> {
  return await invoke('read_recent_logs_command', { lines })
}

export async function readSpecificLogFileCommand(filePath: string, lines?: number): Promise<string[]> {
  return await invoke('read_specific_log_file_command', { filePath, lines })
}

export async function clearLogsCommand(): Promise<void> {
  return await invoke('clear_logs_command')
}

export async function isLoggerInitializedCommand(): Promise<boolean> {
  return await invoke('is_logger_initialized_command')
}

export async function getLogStatsCommand(): Promise<any> {
  return await invoke('get_log_stats_command')
}

export async function getLogPerformanceMetricsCommand(): Promise<any> {
  return await invoke('get_log_performance_metrics_command')
}

export async function queryLogsCommand(filter: any): Promise<any[]> {
  return await invoke('query_logs_command', { filter })
}

export async function desensitizeTextCommand(text: string): Promise<string> {
  return await invoke('desensitize_text_command', { text })
}

export async function exportLogsCommand(exportPath: string, compress: boolean = false): Promise<void> {
  return await invoke('export_logs_command', { exportPath, compress })
}

// ==================== Process API ====================
export interface AutoRestartConfig {
  enabled: boolean
  max_retries: number
  delay_seconds: number
  on_crash_only: boolean
}

export interface GameStartConfig {
  program: string
  args: string[]
  version: string
  username: string
  auto_restart_config?: AutoRestartConfig
}

export async function initProcessManager(basePath: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('initProcessManager (browser mode):', basePath)
    return
  }
  return await invoke('init_process_manager', { basePath })
}

export async function startGame(config: GameStartConfig): Promise<any> {
  return await invoke('start_game', {
    program: config.program,
    args: config.args,
    version: config.version,
    username: config.username,
    autoRestartConfig: config.auto_restart_config
  })
}

export async function getProcess(pid: number): Promise<any> {
  return await invoke('get_process', { pid })
}

export async function getAllProcesses(): Promise<any[]> {
  return await invoke('get_all_processes')
}

export async function getRunningProcesses(): Promise<any[]> {
  return await invoke('get_running_processes')
}

export async function stopProcess(pid: number, gracefulTimeoutSeconds?: number): Promise<void> {
  return await invoke('stop_process', { pid, gracefulTimeoutSeconds })
}

export async function getProcessStats(): Promise<any> {
  return await invoke('get_process_stats')
}

export async function getProcessResourceStats(pid: number): Promise<any[]> {
  return await invoke('get_process_resource_stats', { pid })
}

export async function getCrashReport(pid: number): Promise<any> {
  return await invoke('get_crash_report', { pid })
}

export async function getProcessHistory(limit: number = 50): Promise<any[]> {
  return await invoke('get_process_history', { limit })
}

export async function getManagerPerformanceMetrics(): Promise<any> {
  return await invoke('get_manager_performance_metrics')
}

export async function killAllProcesses(force: boolean = false): Promise<void> {
  return await invoke('kill_all_processes', { force })
}

export async function addProcessNote(pid: number, note: string): Promise<void> {
  return await invoke('add_process_note', { pid, note })
}

// ==================== Database API ====================
export async function initDatabase(basePath: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('initDatabase (browser mode):', basePath)
    return
  }
  return await invoke('init_database', { basePath })
}

export async function saveVersion(version: any): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('saveVersion (browser mode):', version)
    return
  }
  return await invoke('save_version', { version })
}

/**
 * 更新版本隔离开关, 并同步复制已有模组到新的模组目录.
 * 返回复制的模组文件数量.
 */
export async function setVersionIsolation(versionId: string, isolated: boolean): Promise<number> {
  if (!isTauriAvailable()) {
    console.log('setVersionIsolation (browser mode):', versionId, isolated)
    return 0
  }
  return await invoke('set_version_isolation', { versionId, isolated })
}

/** 逐版本启动配置 (未设置的字段为 null, 表示跟随全局设置) */
export interface VersionLaunchConfig {
  version_id: string
  java_path: string | null
  min_memory: number | null
  max_memory: number | null
  jvm_args: string | null
  window_width: number | null
  window_height: number | null
  fullscreen: boolean | null
  /** 启动后自动进入的服务器地址 */
  auto_join_server: string | null
  /** 自动进服端口 (为空时使用 Minecraft 默认 25565) */
  auto_join_port: number | null
  /** 启动前在游戏目录执行的自定义命令 */
  pre_launch_command: string | null
}

/** 读取某个版本的独立启动配置 */
export async function getVersionLaunchConfig(versionId: string): Promise<VersionLaunchConfig> {
  if (!isTauriAvailable()) {
    console.warn('getVersionLaunchConfig: Running in browser mode, returning empty config')
    return {
      version_id: versionId,
      java_path: null,
      min_memory: null,
      max_memory: null,
      jvm_args: null,
      window_width: null,
      window_height: null,
      fullscreen: null,
      auto_join_server: null,
      auto_join_port: null,
      pre_launch_command: null
    }
  }
  return await invoke('get_version_launch_config', { versionId })
}

/** 保存某个版本的独立启动配置; 传入 null 即恢复为跟随全局设置 */
export async function updateVersionLaunchConfig(
  versionId: string,
  config: Partial<Omit<VersionLaunchConfig, 'version_id'>>
): Promise<boolean> {
  if (!isTauriAvailable()) {
    console.log('updateVersionLaunchConfig (browser mode):', versionId, config)
    return false
  }
  return await invoke('update_version_launch_config', { versionId, config })
}

/** 收藏 / 取消收藏某个版本 (常用版本置顶) */
export async function setVersionFavorite(versionId: string, favorite: boolean): Promise<boolean> {
  if (!isTauriAvailable()) {
    console.log('setVersionFavorite (browser mode):', versionId, favorite)
    return false
  }
  return await invoke('set_version_favorite', { versionId, favorite })
}

/** 复制一个版本 (克隆版本文件, 可选复制隔离实例数据) */
export async function copyVersion(
  versionId: string,
  newVersionId: string,
  copyInstanceData: boolean
): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('copyVersion (browser mode):', versionId, newVersionId, copyInstanceData)
    return
  }
  return await invoke('copy_version', { versionId, newVersionId, copyInstanceData })
}

export interface ScreenshotEntry {
  path: string
  name: string
  size: number
  modified: string
  width: number
  height: number
  /** game: 游戏内截图; overlay: 悬浮工具箱截图 */
  source: 'game' | 'overlay' | string
}

/** 列出游戏与悬浮窗的全部截图 (按时间倒序) */
export async function listScreenshots(): Promise<ScreenshotEntry[]> {
  if (!isTauriAvailable()) {
    console.warn('listScreenshots: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('list_screenshots')
}

/** 获取截图缩略图 (base64 data URL) */
export async function getScreenshotThumbnail(path: string, maxWidth = 360): Promise<string> {
  if (!isTauriAvailable()) return ''
  return await invoke('get_screenshot_thumbnail', { path, maxWidth })
}

/** 删除一张截图 */
export async function deleteScreenshot(path: string): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('delete_screenshot', { path })
}

/** 打开截图目录 */
export async function openScreenshotsFolder(): Promise<string> {
  if (!isTauriAvailable()) return ''
  return await invoke('open_screenshots_folder')
}

/** 用系统默认看图程序打开截图 */
export async function openScreenshot(path: string): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('open_screenshot', { path })
}

export async function getAllVersions(): Promise<any[]> {
  if (!isTauriAvailable()) {
    console.warn('getAllVersions: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_all_versions')
}

/** 光影包 / 数据包条目 */
export interface GamePackEntry {
  name: string
  path: string
  size: number
  enabled: boolean
  is_dir: boolean
  modified: string
}

export interface DatapackWorld {
  name: string
  path: string
  pack_count: number
}

/** kind: shaderpacks | datapacks; 数据包需要同时传 world */
export async function listGamePacks(
  kind: 'shaderpacks' | 'datapacks',
  world?: string | null
): Promise<GamePackEntry[]> {
  if (!isTauriAvailable()) return []
  return await invoke('list_game_packs', { kind, world: world ?? null })
}

/** 列出可管理数据包的存档世界 */
export async function listDatapackWorlds(): Promise<DatapackWorld[]> {
  if (!isTauriAvailable()) return []
  return await invoke('list_datapack_worlds')
}

export async function toggleGamePack(
  kind: 'shaderpacks' | 'datapacks',
  world: string | null,
  path: string,
  enabled: boolean
): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('toggle_game_pack', { kind, world, path, enabled })
}

export async function deleteGamePack(
  kind: 'shaderpacks' | 'datapacks',
  world: string | null,
  path: string
): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('delete_game_pack', { kind, world, path })
}

export async function importGamePack(
  kind: 'shaderpacks' | 'datapacks',
  world: string | null,
  source: string
): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('import_game_pack', { kind, world, source })
}

export async function openGamePacksFolder(
  kind: 'shaderpacks' | 'datapacks',
  world?: string | null
): Promise<string> {
  if (!isTauriAvailable()) return ''
  return await invoke('open_game_packs_folder', { kind, world: world ?? null })
}

export interface ServerEntry {
  index: number
  name: string
  ip: string
  icon: string | null
}

/** 读取 servers.dat 中的服务器列表 */
export async function listServers(): Promise<ServerEntry[]> {
  if (!isTauriAvailable()) return []
  return await invoke('list_servers')
}

export async function addServer(name: string, ip: string): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('add_server', { name, ip })
}

export async function updateServer(index: number, name: string, ip: string): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('update_server', { index, name, ip })
}

export async function deleteServer(index: number): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('delete_server', { index })
}

export async function openServersFolder(): Promise<string> {
  if (!isTauriAvailable()) return ''
  return await invoke('open_servers_folder')
}

export interface OptifineLaunchResult {
  mc_version: string
  java_path: string
  pid: number | null
}

/** 用官方安装器 jar 安装 OptiFine (会弹出安装器窗口) */
export async function launchOptifineInstaller(
  installerPath: string,
  javaPath?: string | null
): Promise<OptifineLaunchResult> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式下无法安装 OptiFine')
  }
  return await invoke('launch_optifine_installer', {
    installerPath,
    javaPath: javaPath ?? null
  })
}

/** 列出已安装的 OptiFine 版本目录 */
export async function findOptifineVersions(): Promise<string[]> {
  if (!isTauriAvailable()) return []
  return await invoke('find_optifine_versions')
}

export interface LauncherUpdateAsset {
  name: string
  url: string
  size: number
}

export interface LauncherUpdateInfo {
  configured: boolean
  current_version: string
  latest_version: string | null
  has_update: boolean
  name: string | null
  notes: string | null
  page_url: string | null
  assets: LauncherUpdateAsset[]
}

/** 检查启动器更新 (更新源为设置中的 GitHub owner/repo) */
export async function checkLauncherUpdate(): Promise<LauncherUpdateInfo> {
  if (!isTauriAvailable()) {
    return {
      configured: false,
      current_version: '',
      latest_version: null,
      has_update: false,
      name: null,
      notes: null,
      page_url: null,
      assets: []
    }
  }
  return await invoke('check_launcher_update')
}

/** 下载更新安装包到 downloads 目录, 返回保存路径 */
export async function downloadLauncherUpdate(url: string, fileName: string): Promise<string> {
  if (!isTauriAvailable()) throw new Error('浏览器模式下无法下载更新')
  return await invoke('download_launcher_update', { url, fileName })
}

/** 回声洞留言 */
export interface EchoEntry {
  id: number
  author: string
  content: string
  created_at: string
  likes: number
  /** local: 本机留言; github: 共享留言 */
  source: 'local' | 'github' | string
  url: string | null
  number: number | null
  can_delete: boolean
}

export interface AddEchoResult {
  local_id: number
  github_posted: boolean
  github_error: string | null
}

export async function listEchoes(): Promise<EchoEntry[]> {
  if (!isTauriAvailable()) return []
  return await invoke('list_echoes')
}

export async function addEcho(author: string, content: string): Promise<AddEchoResult> {
  if (!isTauriAvailable()) throw new Error('浏览器模式下无法留言')
  return await invoke('add_echo', { author, content })
}

export async function deleteEcho(id: number): Promise<boolean> {
  if (!isTauriAvailable()) return false
  return await invoke('delete_echo', { id })
}

export async function likeEcho(id: number, liked: boolean): Promise<number> {
  if (!isTauriAvailable()) return 0
  return await invoke('like_echo', { id, liked })
}

/** 给 GitHub 共享留言点赞 (+1 reaction) */
export async function likeGithubEcho(number: number): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('like_github_echo', { number })
}

/** 回声洞仓库地址 (未配置时为空) */
export async function getEchoRepoUrl(): Promise<string> {
  if (!isTauriAvailable()) return ''
  return await invoke('echo_repo_url')
}

/// 扫描本地文件系统中的版本目录，合并数据库记录与文件系统发现的版本
export async function scanLocalVersions(): Promise<any[]> {
  if (!isTauriAvailable()) {
    console.warn('scanLocalVersions: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('scan_local_versions')
}

/**
 * 扫描本地模组文件夹并同步数据库:
 * - 自动导入未被启动器记录的模组
 * - 清理文件已不存在的幽灵记录
 * - 把未隔离版本的模组迁移到游戏实际读取的 mods 目录
 */
export async function syncLocalMods(): Promise<{
  scanned_files: number
  imported: number
  removed: number
  migrated: number
}> {
  if (!isTauriAvailable()) {
    return { scanned_files: 0, imported: 0, removed: 0, migrated: 0 }
  }
  return await invoke('sync_local_mods')
}

/**
 * 把全局 mods 中的模组复制到指定隔离版本的实例目录.
 * 返回复制的模组文件数量.
 */
export async function copyGlobalModsToInstance(instanceId: string): Promise<number> {
  if (!isTauriAvailable()) {
    console.log('copyGlobalModsToInstance (browser mode):', instanceId)
    return 0
  }
  return await invoke('copy_global_mods_to_instance', { instanceId })
}

export async function deleteVersion(versionId: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('deleteVersion (browser mode):', versionId)
    return
  }
  return await invoke('delete_version', { versionId })
}

export async function saveAccount(account: any): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('saveAccount (browser mode):', account)
    return
  }
  return await invoke('save_account', { account })
}

export async function getAllAccounts(): Promise<any[]> {
  if (!isTauriAvailable()) {
    console.warn('getAllAccounts: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_all_accounts')
}

export async function deleteAccount(uuid: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('deleteAccount (browser mode):', uuid)
    return
  }
  return await invoke('delete_account', { uuid })
}

export async function saveSetting(key: string, value: string, valueType: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('saveSetting (browser mode):', key, value, valueType)
    return
  }
  return await invoke('save_setting', { key, value, valueType })
}

export async function getSetting(key: string): Promise<[string, string] | null> {
  if (!isTauriAvailable()) return null
  return await invoke('get_setting', { key })
}

export async function getAllSettings(): Promise<any> {
  if (!isTauriAvailable()) return {}
  return await invoke('get_all_settings')
}

export async function setCache(key: string, value: string, ttlSeconds: number): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('setCache (browser mode):', key, value, ttlSeconds)
    return
  }
  return await invoke('set_cache', { key, value, ttlSeconds })
}

export async function getCache(key: string): Promise<string | null> {
  if (!isTauriAvailable()) return null
  return await invoke('get_cache', { key })
}

export async function clearExpiredCache(): Promise<number> {
  if (!isTauriAvailable()) return 0
  return await invoke('clear_expired_cache')
}

export async function saveLaunchHistory(history: any): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('saveLaunchHistory (browser mode):', history)
    return
  }
  return await invoke('save_launch_history', { history })
}

export async function getLaunchHistory(limit: number): Promise<any[]> {
  if (!isTauriAvailable()) return []
  return await invoke('get_launch_history', { limit })
}

export async function getDatabaseStats(): Promise<{ version_count: number; account_count: number; java_version_count: number; setting_count: number; cache_count: number; launch_history_count: number; mod_count: number; database_size: number }> {
  if (!isTauriAvailable()) {
    console.warn('getDatabaseStats: Running in browser mode, returning empty stats')
    return {
      version_count: 0,
      account_count: 0,
      java_version_count: 0,
      setting_count: 0,
      cache_count: 0,
      launch_history_count: 0,
      mod_count: 0,
      database_size: 0
    }
  }
  return await invoke('get_database_stats')
}

export async function backupDatabase(backupPath: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('backupDatabase (browser mode):', backupPath)
    return
  }
  return await invoke('backup_database', { backupPath })
}

export async function createTestData(): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('createTestData (browser mode)')
    return
  }
  return await invoke('create_test_data')
}

// ==================== Mod API ====================
export async function saveMod(mod: any): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('saveMod (browser mode):', mod)
    return
  }
  return await invoke('save_mod', { mod })
}

export async function getAllMods(): Promise<any[]> {
  if (!isTauriAvailable()) {
    console.warn('getAllMods: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_all_mods')
}

/**
 * 删除单个模组。
 *
 * 注意: 底层走 batch_delete_mods 而不是 delete_mod —— delete_mod 要求必传 instance_id,
 * 而同一个 mod_id 可能存在于多个实例中, 只传 mod_id 会直接报参数错误。
 * 这里统一走批量接口, 并显式带上 instanceId 以免误删其他版本的同名模组;
 * 失败时把首个失败原因抛出来, 让调用方能够提示用户, 而不是静默成功。
 */
export async function deleteMod(modId: string, instanceId?: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('deleteMod (browser mode):', modId, instanceId)
    return
  }
  const result = await invoke<{ success_count: number; failed_count: number; failed_items: [string, string][] }>(
    'batch_delete_mods',
    { modIds: [modId], instanceId: instanceId && instanceId.trim() ? instanceId : null }
  )
  if (result && result.failed_count > 0) {
    const reason = result.failed_items?.[0]?.[1] ?? '未知原因'
    throw new Error(`删除 Mod 失败: ${reason}`)
  }
}

export async function updateModStatus(modId: string, enabled: boolean, instanceId?: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('updateModStatus (browser mode):', modId, enabled)
    return
  }
  const result = await invoke<{ success_count: number; failed_count: number; failed_items: [string, string][] }>(
    'batch_toggle_mods',
    { modIds: [modId], enabled, instanceId: instanceId && instanceId.trim() ? instanceId : null }
  )
  if (result && result.failed_count > 0) {
    const reason = result.failed_items?.[0]?.[1] ?? '未知原因'
    throw new Error(`切换 Mod 状态失败: ${reason}`)
  }
}

// ==================== File API ====================
export async function getFileInfo(path: string): Promise<{ path: string; is_file: boolean; is_directory: boolean; size: number; exists: boolean }> {
  return await invoke('get_file_info', { path })
}

export async function readTextFile(path: string): Promise<string> {
  return await invoke('read_text_file', { path })
}

export async function writeTextFile(path: string, content: string): Promise<void> {
  return await invoke('write_text_file', { path, content })
}

export async function exportSettingsFile(path: string, content: string): Promise<void> {
  return await invoke('export_settings_file', { path, content })
}

export async function readBinaryFile(path: string): Promise<Uint8Array> {
  return await invoke('read_binary_file', { path })
}

export async function writeBinaryFile(path: string, content: Uint8Array): Promise<void> {
  return await invoke('write_binary_file', { path, content })
}

export async function listDirectory(path: string): Promise<{ name: string; path: string; is_file: boolean; is_directory: boolean; size: number }[]> {
  return await invoke('list_directory', { path })
}

export async function createDirectory(path: string): Promise<void> {
  return await invoke('create_directory', { path })
}

export async function deleteFile(path: string): Promise<void> {
  return await invoke('delete_file', { path })
}

export async function copyFile(source: string, destination: string): Promise<void> {
  return await invoke('copy_file', { source, destination })
}

export async function moveFile(source: string, destination: string): Promise<void> {
  return await invoke('move_file', { source, destination })
}

export async function fileExists(path: string): Promise<boolean> {
  return await invoke('file_exists', { path })
}

export async function isDirectory(path: string): Promise<boolean> {
  return await invoke('is_directory', { path })
}

export async function getFileSize(path: string): Promise<number> {
  return await invoke('get_file_size', { path })
}

// ==================== Version Download API ====================
export interface MinecraftVersion {
  id: string
  type: string
  url: string
  time: string
  releaseTime: string
}

export interface VersionManifest {
  latest: { [key: string]: string }
  versions: MinecraftVersion[]
}

export interface DownloadProgress {
  version_id: string
  status: string
  progress?: number
  total?: number
  speed: number
  eta: number
  error?: string
}

export async function fetchVersionManifest(): Promise<VersionManifest> {
  if (!isTauriAvailable()) {
    console.warn('fetchVersionManifest: Running in browser mode, returning empty manifest')
    return {
      latest: { release: '1.20.4', snapshot: '24w01a' },
      versions: []
    }
  }
  
  // 获取原始 JSON 文本并解析
  const jsonText = await invoke('fetch_version_manifest') as string
  const manifest: VersionManifest = JSON.parse(jsonText)
  
  // 转换字段名以匹配前端预期
  manifest.versions = manifest.versions.map((v: any) => ({
    id: v.id,
    type: v.type,
    url: v.url,
    time: v.time,
    releaseTime: v.releaseTime || v.release_time || v.time
  }))
  
  return manifest
}

export async function downloadVersion(
  versionId: string,
  isolated = false,
  displayName?: string
): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('downloadVersion (browser mode):', versionId, isolated, displayName)
    return
  }
  console.log('[API] downloadVersion called, versionId:', versionId, 'isolated:', isolated)
  return await invoke('download_version', {
    versionId,
    modLoaders: null,
    isolated,
    displayName: displayName ?? null
  })
}

/**
 * 下载 Minecraft 版本 (可选附加一个或多个模组加载器)
 *
 * @param versionId Minecraft 版本 ID (如 "1.20.1")
 * @param modLoaders 可选的模组加载器规格数组; 数组中每个元素对应一个要安装的加载器,
 *                   将生成独立的版本目录 (如 "1.20.1-fabric", "1.20.1-forge").
 *                   传 null 或空数组表示仅下载原版.
 */
export async function downloadVersionWithLoaders(
  versionId: string,
  modLoaders: ModLoaderSpec[] | null,
  isolated = false,
  displayName?: string
): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('downloadVersionWithLoaders (browser mode):', versionId, modLoaders, isolated)
    return
  }
  console.log('[API] downloadVersionWithLoaders called, versionId:', versionId, 'modLoaders:', modLoaders, 'isolated:', isolated)
  return await invoke('download_version', {
    versionId,
    modLoaders,
    isolated,
    displayName: displayName ?? null
  })
}

// 兼容旧调用: downloadVersionWithLoader (单个加载器)
// @deprecated 请使用 downloadVersionWithLoaders (复数形式, 支持多加载器)
export async function downloadVersionWithLoader(
  versionId: string,
  modLoader: ModLoaderSpec | null,
  isolated = false
): Promise<void> {
  const loaders = modLoader ? [modLoader] : null
  return await downloadVersionWithLoaders(versionId, loaders, isolated)
}

export async function getDownloadProgress(versionId: string): Promise<DownloadProgress | null> {
  if (!isTauriAvailable()) return null
  return await invoke('get_download_progress', { versionId })
}

export async function getAllDownloadProgress(): Promise<DownloadProgress[]> {
  if (!isTauriAvailable()) return []
  return await invoke('get_all_download_progress')
}

export async function cancelDownload(versionId: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('cancelDownload (browser mode):', versionId)
    return
  }
  return await invoke('cancel_download', { versionId })
}

/** 暂停版本下载 (已下载的分片保留, 恢复后断点续传) */
export async function pauseDownload(versionId: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('pauseDownload (browser mode):', versionId)
    return
  }
  return await invoke('pause_download', { versionId })
}

/** 恢复已暂停的版本下载 */
export async function resumeDownload(versionId: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('resumeDownload (browser mode):', versionId)
    return
  }
  return await invoke('resume_download', { versionId })
}

export interface VersionDownloadProgress {
  version_id: string
  status: string
  progress?: number
  total?: number
  speed: number
  eta: number
  error?: string
}

export function listenToVersionDownloadProgress(
  callback: (progress: VersionDownloadProgress) => void
): () => void {
  // UI-14 修复: 使用统一的 createSafeListener, 修复旧实现缺少 shouldUnlisten 标志
  // 导致的"Promise resolve 前组件卸载则监听器泄漏"竞态问题
  return createSafeListener<VersionDownloadProgress>(
    'version-download-progress',
    callback,
    'listenToVersionDownloadProgress: Running in browser mode, no events'
  )
}

// ==================== Mod Loader API ====================

/** 模组加载器类型 */
export type ModLoaderType = 'fabric' | 'forge' | 'quilt' | 'neoforge'

/** 加载器版本项 */
export interface LoaderVersion {
  /** 加载器版本号 (如 Fabric "0.16.0", Forge "47.3.0") */
  version: string
  /** 显示名称 (如 "Fabric Loader 0.16.0") */
  display_name: string
  /** 是否为稳定版 (Forge 的 recommended, Fabric 的 stable) */
  stable: boolean
  /** 发布时间 (ISO 8601, 可选) */
  release_time?: string | null
}

/** 加载器兼容性信息 */
export interface LoaderCompatibility {
  /** 加载器类型 */
  loader: ModLoaderType
  /** 是否支持该 Minecraft 版本 */
  supported: boolean
  /** 不支持时的原因说明 (genuine incompatibility, e.g. "Forge 不支持快照版本") */
  reason: string | null
  /** 该 MC 版本可用的加载器版本列表 (supported=false 时为空) */
  versions: LoaderVersion[]
  /** 获取失败时的错误信息 (fetch error, e.g. "网络请求失败")
   *  与 reason 区分: reason 表示加载器本质上不支持此 MC 版本,
   *  error 表示无法获取加载器信息 (网络问题/API 不可达) */
  error?: string | null
}

/** 传递给 downloadVersionWithLoader 的加载器规格 */
export interface ModLoaderSpec {
  /** 加载器类型 */
  loader: ModLoaderType
  /** 加载器版本号 (来自 LoaderVersion.version) */
  loader_version: string
}

/** 加载器安装请求 (独立安装, 不下载原版) */
export interface LoaderInstallRequest {
  minecraft_version: string
  loader: ModLoaderType
  loader_version: string
  custom_version_id?: string | null
}

/** 加载器安装结果 */
export interface LoaderInstallResult {
  version_id: string
  version_json_path: string
  main_class: string
  inherits_from: string
}

/** 获取指定 Minecraft 版本下所有模组加载器的兼容性与可用版本列表 */
export async function fetchModLoaders(mcVersion: string): Promise<LoaderCompatibility[]> {
  if (!isTauriAvailable()) {
    console.warn('fetchModLoaders: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('fetch_mod_loaders', { mcVersion })
}

/** 获取指定 Minecraft 版本下指定加载器的可用版本列表 */
export async function fetchModLoaderVersions(
  mcVersion: string,
  loader: ModLoaderType
): Promise<LoaderCompatibility> {
  if (!isTauriAvailable()) {
    return {
      loader,
      supported: false,
      reason: '浏览器模式不支持',
      versions: []
    }
  }
  return await invoke('fetch_mod_loader_versions', { mcVersion, loader })
}

/** 仅检查指定加载器与 Minecraft 版本的兼容性 (不请求 API) */
export async function checkModLoaderCompatibility(
  mcVersion: string,
  loader: ModLoaderType
): Promise<{ loader: ModLoaderType; mc_version: string; supported: boolean; reason: string | null }> {
  if (!isTauriAvailable()) {
    return { loader, mc_version: mcVersion, supported: false, reason: '浏览器模式' }
  }
  return await invoke('check_mod_loader_compatibility', { mcVersion, loader })
}

/** 独立安装模组加载器 (不下载原版, 假定原版已存在) */
export async function installModLoader(request: LoaderInstallRequest): Promise<LoaderInstallResult> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持安装模组加载器')
  }
  return await invoke('install_mod_loader', { request })
}

// ==================== Java Scanner API ====================
export interface JavaVersion {
  path: string
  version: string
  arch: string
  valid: boolean
}

export interface JavaScanResult {
  found_javas: JavaVersion[]
  recommended_java: JavaVersion | null
  scan_paths: string[]
}

export async function scanJavaVersions(): Promise<JavaScanResult> {
  if (!isTauriAvailable()) {
    console.warn('scanJavaVersions: Running in browser mode, returning empty result')
    return {
      found_javas: [],
      recommended_java: null,
      scan_paths: []
    }
  }
  return await invoke('scan_java_versions')
}

export async function validateJava(javaPath: string): Promise<JavaVersion | null> {
  if (!isTauriAvailable()) {
    console.warn('validateJava: Running in browser mode, returning null')
    return null
  }
  return await invoke('validate_java', { java_path: javaPath })
}

export async function getJavaVersions(): Promise<JavaVersion[]> {
  if (!isTauriAvailable()) {
    console.warn('getJavaVersions: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_java_versions')
}

export async function getRecommendedJava(): Promise<JavaVersion | null> {
  if (!isTauriAvailable()) {
    console.warn('getRecommendedJava: Running in browser mode, returning null')
    return null
  }
  return await invoke('get_recommended_java')
}

// ==================== Java Download API ====================
export interface JavaDownloadInfo {
  major_version: number
  distribution: string
  download_url: string
  file_name: string
  file_size: number
  checksum: string | null
}

export interface JavaDownloadManifest {
  version: string
  distribution: string
  platform: string
  architecture: string
  install_path: string
  install_date: string
  executable: string
}

export async function getSupportedDistributions(): Promise<string[]> {
  if (!isTauriAvailable()) {
    console.warn('getSupportedDistributions: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_supported_distributions')
}

export async function getSupportedJavaVersions(): Promise<number[]> {
  if (!isTauriAvailable()) {
    console.warn('getSupportedJavaVersions: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_supported_java_versions')
}

export async function getCurrentPlatform(): Promise<{ os: string; arch: string; archive: string }> {
  if (!isTauriAvailable()) {
    console.warn('getCurrentPlatform: Running in browser mode, returning default')
    return { os: 'unknown', arch: 'x64', archive: 'zip' }
  }
  return await invoke('get_current_platform')
}

export async function getJavaDownloadInfo(
  distribution: string,
  version: number
): Promise<JavaDownloadInfo | null> {
  if (!isTauriAvailable()) {
    console.warn('getJavaDownloadInfo: Running in browser mode, returning null')
    return null
  }
  return await invoke('get_java_download_info', { distribution, version })
}

export async function downloadJava(
  distribution: string,
  version: number
): Promise<JavaDownloadManifest> {
  if (!isTauriAvailable()) {
    console.warn('downloadJava: Running in browser mode, returning empty manifest')
    return {
      version: `${version}`,
      distribution,
      platform: 'unknown',
      architecture: 'x64',
      install_path: '',
      install_date: new Date().toISOString(),
      executable: ''
    }
  }
  return await invoke('download_java', { distribution, version })
}

export async function getInstalledJavas(): Promise<JavaDownloadManifest[]> {
  if (!isTauriAvailable()) {
    console.warn('getInstalledJavas: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_installed_javas')
}

export async function cancelJavaDownload(): Promise<boolean> {
  if (!isTauriAvailable()) {
    console.warn('cancelJavaDownload: Running in browser mode, returning false')
    return false
  }
  return await invoke('cancel_java_download')
}

export async function getJavaDownloadStatus(): Promise<{ is_downloading: boolean; current_version: number | null; current_distribution: string | null }> {
  if (!isTauriAvailable()) {
    console.warn('getJavaDownloadStatus: Running in browser mode, returning default')
    return { is_downloading: false, current_version: null, current_distribution: null }
  }
  return await invoke('get_java_download_status')
}

export async function validateJavaInstall(installPath: string): Promise<boolean> {
  if (!isTauriAvailable()) {
    console.warn('validateJavaInstall: Running in browser mode, returning false')
    return false
  }
  return await invoke('validate_java_install', { installPath })
}

// ==================== Dialog API ====================
export async function openDirectoryDialog(title: string): Promise<string | null> {
  if (!isTauriAvailable()) {
    console.warn('openDirectoryDialog: Running in browser mode, returning null')
    return null
  }
  return await invoke('open_directory_dialog', { title })
}

export async function openFileDialog(title: string, filter: string = ''): Promise<string | null> {
  if (!isTauriAvailable()) {
    console.warn('openFileDialog: Running in browser mode, returning null')
    return null
  }
  return await invoke('open_file_dialog', { title, filter })
}

export async function saveFileDialog(title: string, defaultName: string, filter: string = ''): Promise<string | null> {
  if (!isTauriAvailable()) {
    console.warn('saveFileDialog: Running in browser mode, returning null')
    return null
  }
  return await invoke('save_file_dialog', { title, defaultName, filter })
}

// ==================== Microsoft Auth API (新双登录系统) ====================

/** 浏览器登录返回结果 */
export interface BrowserLoginResponse {
  success: boolean
  account?: MsAccountInfo
  error?: string
}

/** 设备码信息（阶段一返回） */
export interface DeviceCodeInfo {
  user_code: string
  verification_uri: string
  expires_in: number
  interval: number
  message: string
}

/** 设备码轮询结果（阶段二返回） */
export interface DevicePollResponse {
  done: boolean
  account?: MsAccountInfo
  error?: string
  expires_in?: number
  /** UI-06 修复: 后端可建议下次轮询间隔(秒), 前端应优先使用 */
  interval?: number
}

/** 微软账号信息（不含敏感字段，前端展示用） */
export interface MsAccountInfo {
  username: string
  uuid: string
  xbox_user_hash: string
  skin_url: string | null
  cape_url: string | null
  is_selected: boolean
  created_at: string
  last_login_at: string | null
  /** 登录有效期截止时间（RFC3339），null 表示永不过期 */
  expires_at?: string | null
}

/** 账号列表响应 */
export interface MsAccountListResponse {
  accounts: MsAccountInfo[]
  selected_uuid: string | null
}

/** 通用操作结果 */
export interface MsOperationResult {
  success: boolean
  message: string
}

// --- 浏览器 WebView 登录 ---
export async function msaBrowserLogin(): Promise<BrowserLoginResponse> {
  if (!isTauriAvailable()) {
    return { success: false, error: '浏览器模式不支持微软登录' }
  }
  return await invoke('invoke_command_browser_login')
}

// --- 设备码登录：阶段一，获取验证码 ---
export async function msaDeviceLoginStart(): Promise<DeviceCodeInfo> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持微软登录')
  }
  return await invoke('invoke_command_device_login')
}

// --- 设备码登录：阶段二，轮询检查授权状态 ---
export async function msaDeviceLoginPoll(): Promise<DevicePollResponse> {
  if (!isTauriAvailable()) {
    return { done: true, error: '浏览器模式不支持微软登录' }
  }
  return await invoke('invoke_command_device_poll')
}

// --- 取消正在进行的登录 ---
export async function msaCancelLogin(): Promise<MsOperationResult> {
  if (!isTauriAvailable()) {
    return { success: false, message: '浏览器模式' }
  }
  return await invoke('invoke_command_cancel_login')
}

// --- 获取所有已保存的微软账号 ---
export async function msaGetSavedAccounts(): Promise<MsAccountListResponse> {
  if (!isTauriAvailable()) {
    return { accounts: [], selected_uuid: null }
  }
  return await invoke('invoke_command_get_saved_account')
}

// --- 注销（删除指定微软账号） ---
export async function msaLogout(uuid: string): Promise<MsOperationResult> {
  if (!isTauriAvailable()) {
    return { success: false, message: '浏览器模式' }
  }
  return await invoke('invoke_command_logout', { uuid })
}

// --- 切换选中的微软账号 ---
export async function msaSelectAccount(uuid: string): Promise<MsOperationResult> {
  if (!isTauriAvailable()) {
    return { success: false, message: '浏览器模式' }
  }
  return await invoke('invoke_command_select_account', { uuid })
}

// UI-07 修复: 取消所有微软账号的选中状态
// 旧代码在 account.ts 中直接传入魔法值 '__none__', 前后端协议耦合.
// 改为专用 API 函数, 将哨兵值封装在 api 层, 调用方无需感知底层协议.
// 后端 token_store::select_account 文档已将 '__none__' 作为官方哨兵值支持"取消所有选中"语义.
export async function msaClearSelection(): Promise<MsOperationResult> {
  if (!isTauriAvailable()) {
    return { success: false, message: '浏览器模式' }
  }
  // 哨兵值 '__none__' 不会匹配任何真实账号的 uuid, 后端会将所有账号 is_selected 置为 false
  return await invoke('invoke_command_select_account', { uuid: '__none__' })
}

// --- 静默刷新微软账号令牌 ---
export async function msaRefreshAccount(uuid: string): Promise<MsOperationResult> {
  if (!isTauriAvailable()) {
    return { success: false, message: '浏览器模式不支持刷新账号' }
  }
  return await invoke('invoke_command_refresh_account', { uuid })
}

// --- 获取微软账号的 access_token（游戏启动专用） ---
export interface AccountTokenInfo {
  access_token: string
  uuid: string
  username: string
  xbox_user_hash: string
}

export async function msaGetAccountToken(uuid: string): Promise<AccountTokenInfo | null> {
  if (!isTauriAvailable()) {
    return null
  }
  return await invoke('invoke_command_get_account_token', { uuid })
}

// --- Bug-063 修复: 生成 Minecraft 离线账号 UUID (MD5 名称哈希, UUID v3) ---
export async function generateOfflineUuid(username: string): Promise<string> {
  if (!isTauriAvailable()) {
    // 浏览器模式回退: 简单返回随机 UUID (非标准, 仅用于开发)
    return crypto.randomUUID()
  }
  return await invoke('generate_offline_uuid', { username })
}

// ==================== Netplay API（ZTY-Link） ====================

/** NAT 类型 */
export type NatType = 'Unknown' | 'FullCone' | 'RestrictedCone' | 'PortRestrictedCone' | 'Symmetric'

/** 连接阶段（后端 LinkPhase 字符串形式） */
export type LinkPhase =
  | 'Idle'
  | 'ConnectingRelay'
  | 'WaitingPeer'
  | 'NatDetecting'
  | 'UpnpMapping'
  | 'Punching'
  | 'Connecting'
  | 'TunnelReady'
  | 'Relaying'
  | 'Failed'
  | 'Disconnected'

/** 信令模式 */
export type SignalMode = 'public' | 'udp' | 'manual'

/** 联机状态 */
export interface NetplayStatus {
  active: boolean
  role: 'Host' | 'Guest' | null
  phase: string | null
  room_code: string | null
  local_tunnel_port: number | null
  minecraft_port: number | null
  peer_name: string | null
  sig_mode: string | null
  link_mode: string | null
  nat_type: string | null
  connected_guests: number | null
  server_running: boolean
  server_port: number
  server_rooms: number
}

/** 运行日志 */
export interface NetplayLogs {
  seq: number
  lines: string[]
}

/** 创建房间结果 */
export interface CreateRoomResult {
  success: boolean
  room_code: string
  p2p_listen_port: number
  signal_port: number
  link_mode: string
  upnp_external_addr: string | null
  public_addr: string | null
  message: string
}

/** 加入房间结果 */
export interface JoinRoomResult {
  success: boolean
  local_port: number
  link_mode: string
  message: string
}

/** 信令服务器状态 */
export interface ServerStatus {
  running: boolean
  port: number
  rooms: number
}

/** NAT 检测结果 */
export interface NatDetectResult {
  nat_type: string
  public_addr: string | null
  stun_server: string
}

export async function netplayGetStatus(): Promise<NetplayStatus> {
  if (!isTauriAvailable()) {
    return { active: false, role: null, phase: null, room_code: null, local_tunnel_port: null, minecraft_port: null, peer_name: null, sig_mode: null, link_mode: null, nat_type: null, connected_guests: null, server_running: false, server_port: 0, server_rooms: 0 }
  }
  return await invoke('netplay_get_status')
}

export async function netplayGetLogs(): Promise<NetplayLogs> {
  if (!isTauriAvailable()) {
    return { seq: 0, lines: [] }
  }
  return await invoke('netplay_get_logs')
}

export async function netplayCreateRoom(
  minecraftPort: number,
  peerName: string,
  sigMode: string,
  signalHost: string
): Promise<CreateRoomResult> {
  if (!isTauriAvailable()) {
    return { success: false, room_code: '', p2p_listen_port: 0, signal_port: 0, link_mode: 'public', upnp_external_addr: null, public_addr: null, message: '浏览器模式不支持联机' }
  }
  return await invoke('netplay_create_room', { minecraftPort, peerName, sigMode, signalHost })
}

export async function netplayJoinRoom(
  roomCode: string,
  sigMode: string,
  signalHost: string,
  peerName: string,
  localPort: number,
  manualPeer: string
): Promise<JoinRoomResult> {
  if (!isTauriAvailable()) {
    return { success: false, local_port: 0, link_mode: 'public', message: '浏览器模式不支持联机' }
  }
  return await invoke('netplay_join_room', { roomCode, sigMode, signalHost, peerName, localPort, manualPeer })
}

export async function netplayDisconnect(): Promise<string> {
  if (!isTauriAvailable()) {
    return '浏览器模式'
  }
  return await invoke('netplay_disconnect')
}

export async function netplayServerStart(port: number): Promise<ServerStatus> {
  if (!isTauriAvailable()) {
    return { running: false, port: 0, rooms: 0 }
  }
  return await invoke('netplay_server_start', { port })
}

export async function netplayServerStop(): Promise<boolean> {
  if (!isTauriAvailable()) {
    return false
  }
  return await invoke('netplay_server_stop')
}

export async function netplayGetServerStatus(): Promise<ServerStatus> {
  if (!isTauriAvailable()) {
    return { running: false, port: 0, rooms: 0 }
  }
  return await invoke('netplay_get_server_status')
}

export async function netplayGetLocalIps(): Promise<string[]> {
  if (!isTauriAvailable()) {
    return ['127.0.0.1']
  }
  return await invoke('netplay_get_local_ips')
}

export async function netplayDetectNat(): Promise<NatDetectResult> {
  if (!isTauriAvailable()) {
    return { nat_type: 'Unknown', public_addr: null, stun_server: '' }
  }
  return await invoke('netplay_detect_nat')
}

// ==================== Mod Batch / Advanced API ====================

export interface ModBatchOperationResult {
  success_count: number
  failed_count: number
  failed_items: [string, string][]
}

export async function batchSaveMods(mods: any[]): Promise<ModBatchOperationResult> {
  if (!isTauriAvailable()) {
    console.log('batchSaveMods (browser mode):', mods.length, 'mods')
    return { success_count: 0, failed_count: mods.length, failed_items: [] }
  }
  return await invoke('batch_save_mods', { mods })
}

export async function batchToggleMods(modIds: string[], enabled: boolean, instanceId?: string): Promise<ModBatchOperationResult> {
  if (!isTauriAvailable()) {
    console.log('batchToggleMods (browser mode):', modIds, enabled)
    return { success_count: 0, failed_count: modIds.length, failed_items: [] }
  }
  return await invoke('batch_toggle_mods', { modIds, enabled, instanceId })
}

export async function batchDeleteMods(modIds: string[], instanceId?: string): Promise<ModBatchOperationResult> {
  if (!isTauriAvailable()) {
    console.log('batchDeleteMods (browser mode):', modIds)
    return { success_count: 0, failed_count: modIds.length, failed_items: [] }
  }
  return await invoke('batch_delete_mods', { modIds, instanceId })
}

export async function filterModsByVersion(version: string): Promise<any[]> {
  if (!isTauriAvailable()) {
    console.warn('filterModsByVersion: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('filter_mods_by_version', { version })
}

// ==================== Mod Conflict API ====================

export interface ModConflict {
  id: number
  mod1_id: string
  mod2_id: string
  conflict_type: string
  description: string | null
  resolved: boolean
  detected_at: string
}

export async function getModConflicts(): Promise<ModConflict[]> {
  if (!isTauriAvailable()) {
    console.warn('getModConflicts: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_mod_conflicts')
}

export async function resolveConflict(conflictId: number): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('resolveConflict (browser mode):', conflictId)
    return
  }
  return await invoke('resolve_conflict', { conflictId })
}

// 注: 这里曾有一个 cleanupUnresolvedConflicts(), 调用 invoke('cleanup_unresolved_conflicts'),
// 但后端从未实现/注册该命令 (core 里只有 cleanup_resolved_conflicts)。
// 它没有任何调用方, 一旦被接进 UI 就是必然失败的死按钮, 故移除。
// 需要清理未解决冲突时, 请复用 cleanup_resolved_conflicts 的实现思路新增后端命令。

// ==================== Mod Dependency API ====================

export interface ModDependency {
  id: number
  mod_id: string
  required_mod_id: string
  required_version: string | null
  version_match_mode: string
  is_optional: boolean
  checked_at: string
  installed_at: string
  is_satisfied: boolean
}

export async function addDependency(modId: string, requiredModId: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('addDependency (browser mode):', modId, '->', requiredModId)
    return
  }
  return await invoke('add_dependency', { modId, requiredModId })
}

export async function batchAddDependencies(dependencies: [string, string][]): Promise<number> {
  if (!isTauriAvailable()) {
    console.log('batchAddDependencies (browser mode):', dependencies)
    return 0
  }
  return await invoke('batch_add_dependencies', { dependencies })
}

export async function validateAllDependencies(): Promise<ModDependency[]> {
  if (!isTauriAvailable()) {
    console.warn('validateAllDependencies: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('validate_all_dependencies')
}

export async function getUnsatisfiedDependencies(instanceId?: string): Promise<ModDependency[]> {
  if (!isTauriAvailable()) {
    console.warn('getUnsatisfiedDependencies: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_unsatisfied_dependencies', { instanceId: instanceId || null })
}

// ==================== Mod Version API ====================

export interface ModVersionInfo {
  id: number
  mod_id: string
  version: string
  file_name: string
  file_size: number
  install_date: string
  updated_at: string
}

export async function saveModVersion(modId: string, version: string, fileName: string, fileSize: number): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('saveModVersion (browser mode):', modId, version, fileName, fileSize)
    return
  }
  return await invoke('save_mod_version', { modId, version, fileName, fileSize })
}

export async function getModVersions(modId: string): Promise<ModVersionInfo[]> {
  if (!isTauriAvailable()) {
    console.warn('getModVersions: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_mod_versions', { modId })
}

export async function getAllModVersions(): Promise<ModVersionInfo[]> {
  if (!isTauriAvailable()) {
    console.warn('getAllModVersions: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_all_mod_versions')
}

// ==================== ResourcePack API ====================

export interface ResourcePack {
  id: number
  name: string
  file_name: string
  path: string
  size: number
  description: string | null
  author: string | null
  enabled: boolean
  install_path: string | null
  version: string | null
  created_at: string
  updated_at: string
}

export async function saveResourcepack(
  name: string,
  fileName: string,
  path: string,
  size: number,
  description?: string,
  author?: string,
  enabled: boolean = false,
  installPath?: string,
  version?: string,
): Promise<ResourcePack> {
  if (!isTauriAvailable()) {
    console.log('saveResourcepack (browser mode):', name)
    return {
      id: 0, name, file_name: fileName, path, size,
      description: description || null, author: author || null,
      enabled, install_path: installPath || null, version: version || null,
      created_at: new Date().toISOString(), updated_at: new Date().toISOString()
    }
  }
  return await invoke('save_resourcepack', {
    name, fileName, path, size,
    description: description || null,
    author: author || null,
    enabled,
    installPath: installPath || null,
    version: version || null,
  })
}

export async function getAllResourcepacks(): Promise<ResourcePack[]> {
  if (!isTauriAvailable()) {
    console.warn('getAllResourcepacks: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_all_resourcepacks')
}

export async function batchToggleResourcepacks(packIds: number[], enabled: boolean): Promise<number> {
  if (!isTauriAvailable()) {
    console.log('batchToggleResourcepacks (browser mode):', packIds, enabled)
    return 0
  }
  return await invoke('batch_toggle_resourcepacks', { packIds, enabled })
}

export async function deleteResourcepack(fileName: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('deleteResourcepack (browser mode):', fileName)
    return
  }
  return await invoke('delete_resourcepack', { fileName })
}

export async function getEnabledResourcepacks(): Promise<ResourcePack[]> {
  if (!isTauriAvailable()) {
    console.warn('getEnabledResourcepacks: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_enabled_resourcepacks')
}

// ==================== World API ====================

export interface WorldInfo {
  id: number
  name: string
  file_name: string
  path: string
  size: number
  last_played: string | null
  play_count: number
  is_favorite: boolean
  tags: string | null
  description: string | null
  is_active: boolean
  last_imported_at: string | null
  backup_path: string | null
  backup_size: number
  created_at: string
  updated_at: string
}

export async function saveWorld(
  name: string,
  fileName: string,
  path: string,
  size: number,
  lastPlayed?: string,
  playCount: number = 0,
  isFavorite: boolean = false,
  tags?: string,
  description?: string,
  isActive: boolean = false,
  lastImportedAt?: string,
  backupPath?: string,
  backupSize: number = 0,
): Promise<WorldInfo> {
  if (!isTauriAvailable()) {
    console.log('saveWorld (browser mode):', name)
    return {
      id: 0, name, file_name: fileName, path, size,
      last_played: lastPlayed || null, play_count: playCount,
      is_favorite: isFavorite, tags: tags || null,
      description: description || null, is_active: isActive,
      last_imported_at: lastImportedAt || null,
      backup_path: backupPath || null, backup_size: backupSize,
      created_at: new Date().toISOString(), updated_at: new Date().toISOString()
    }
  }
  return await invoke('save_world', {
    name, fileName, path, size,
    lastPlayed: lastPlayed || null,
    playCount,
    isFavorite,
    tags: tags || null,
    description: description || null,
    isActive,
    lastImportedAt: lastImportedAt || null,
    backupPath: backupPath || null,
    backupSize,
  })
}

export async function getAllWorlds(): Promise<WorldInfo[]> {
  if (!isTauriAvailable()) {
    console.warn('getAllWorlds: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_all_worlds')
}

export async function getFavoriteWorlds(): Promise<WorldInfo[]> {
  if (!isTauriAvailable()) {
    console.warn('getFavoriteWorlds: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('get_favorite_worlds')
}

export async function incrementPlayCount(worldId: number): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('incrementPlayCount (browser mode):', worldId)
    return
  }
  return await invoke('increment_play_count', { worldId })
}

export async function exportWorld(worldId: number, exportPath: string): Promise<string> {
  if (!isTauriAvailable()) {
    console.log('exportWorld (browser mode):', worldId, exportPath)
    return ''
  }
  return await invoke('export_world', { worldId, exportPath })
}

export async function importWorld(importPath: string, instanceId: string): Promise<WorldInfo> {
  if (!isTauriAvailable()) {
    console.log('importWorld (browser mode):', importPath, instanceId)
    return {
      id: 0, name: '', file_name: '', path: importPath, size: 0,
      last_played: null, play_count: 0, is_favorite: false,
      tags: null, description: null, is_active: false,
      last_imported_at: null, backup_path: null, backup_size: 0,
      created_at: new Date().toISOString(), updated_at: new Date().toISOString()
    }
  }
  return await invoke('import_world', { importPath, instanceId })
}

export async function setActiveWorld(worldId: number): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('setActiveWorld (browser mode):', worldId)
    return
  }
  return await invoke('set_active_world', { worldId })
}

export async function getActiveWorld(): Promise<WorldInfo | null> {
  if (!isTauriAvailable()) {
    console.warn('getActiveWorld: Running in browser mode, returning null')
    return null
  }
  return await invoke('get_active_world')
}

// ==================== 存档备份 API ====================

export interface WorldBackupEntry {
  /** 备份文件名 */
  name: string
  /** 备份文件绝对路径 */
  path: string
  /** 备份文件大小 (字节) */
  size: number
  /** 创建时间 (RFC3339) */
  created_at: string
  /** 原始世界名 */
  world_name: string
  /** 所属实例 ID */
  instance_id: string
}

/**
 * 备份某个实例的全部世界存档。
 * isolated 省略时由后端按数据库中的版本隔离设置决定。
 */
export async function backupWorlds(
  instanceId: string,
  isolated?: boolean
): Promise<WorldBackupEntry[]> {
  if (!isTauriAvailable()) {
    console.log('backupWorlds (browser mode):', instanceId)
    return []
  }
  return await invoke('backup_worlds', { instanceId, isolated: isolated ?? null })
}

/** 列出某个实例的全部存档备份 (按时间倒序) */
export async function listWorldBackups(instanceId: string): Promise<WorldBackupEntry[]> {
  if (!isTauriAvailable()) {
    console.warn('listWorldBackups: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('list_world_backups', { instanceId })
}

/**
 * 还原一个存档备份。
 * overwrite=false 时, 若同名世界已存在会返回错误而不覆盖。
 */
export async function restoreWorldBackup(
  instanceId: string,
  backupPath: string,
  overwrite: boolean,
  isolated?: boolean
): Promise<string> {
  if (!isTauriAvailable()) {
    console.log('restoreWorldBackup (browser mode):', backupPath)
    return ''
  }
  return await invoke('restore_world_backup', {
    instanceId,
    backupPath,
    isolated: isolated ?? null,
    overwrite
  })
}

/** 删除一个存档备份 */
export async function deleteWorldBackup(instanceId: string, backupPath: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('deleteWorldBackup (browser mode):', backupPath)
    return
  }
  return await invoke('delete_world_backup', { instanceId, backupPath })
}

// ==================== 整版本导出 / 导入 API ====================

export interface VersionArchiveInfo {
  version_id: string
  name: string
  isolated: boolean
  exported_at: string
  format: number
  /** 目标版本目录是否已存在 (存在时不能直接导入) */
  exists?: boolean
}

export interface VersionImportResult {
  version_id: string
  manifest: VersionArchiveInfo
  files_restored: number
  /** 该版本原本未隔离, 模组/配置已写回全局目录 */
  restored_to_global: boolean
}

/**
 * 导出整版本 (版本文件 + 模组 + 配置)。
 * isolated 省略时由后端读取数据库中的版本隔离设置。
 */
export async function exportVersionArchive(
  versionId: string,
  exportPath: string,
  isolated?: boolean,
  displayName?: string
): Promise<string> {
  if (!isTauriAvailable()) {
    console.log('exportVersionArchive (browser mode):', versionId, exportPath)
    return ''
  }
  return await invoke('export_version', {
    versionId,
    exportPath,
    isolated: isolated ?? null,
    displayName: displayName ?? null
  })
}

/** 读取版本归档的元信息 (导入前预览) */
export async function inspectVersionArchive(importPath: string): Promise<VersionArchiveInfo> {
  if (!isTauriAvailable()) {
    console.warn('inspectVersionArchive: Running in browser mode')
    return { version_id: '', name: '', isolated: false, exported_at: '', format: 1, exists: false }
  }
  return await invoke('inspect_version_archive', { importPath })
}

/** 导入整版本; 目标版本已存在时会返回错误, 不会覆盖 */
export async function importVersionArchive(importPath: string): Promise<VersionImportResult> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持导入版本')
  }
  return await invoke('import_version', { importPath })
}

export async function deleteWorld(worldId: number): Promise<void> {
  if (!isTauriAvailable()) {
    console.warn('deleteWorld: 浏览器模式不支持')
    return
  }
  return await invoke('delete_world', { worldId })
}

export async function getModStatistics(): Promise<{
  total_mods: number
  enabled_mods: number
  disabled_mods: number
  conflicts: number
  unsatisfied_dependencies: number
  total_resourcepacks: number
  enabled_resourcepacks: number
  disabled_resourcepacks: number
  total_worlds: number
  favorite_worlds: number
  active_world: boolean
}> {
  if (!isTauriAvailable()) {
    return {
      total_mods: 0, enabled_mods: 0, disabled_mods: 0,
      conflicts: 0, unsatisfied_dependencies: 0,
      total_resourcepacks: 0, enabled_resourcepacks: 0, disabled_resourcepacks: 0,
      total_worlds: 0, favorite_worlds: 0, active_world: false
    }
  }
  return await invoke('get_mod_statistics')
}

// ==================== Mod Platform (Modrinth) API ====================

export type ModPlatformName = 'Modrinth' | 'CurseForge' | 'Mcmod'

export interface ModPlatformSearchResult {
  platform: ModPlatformName
  project_id: string
  slug: string
  name: string
  summary: string
  author: string
  downloads: number
  logo_url: string | null
  categories: string[]
  updated_at: string
  /** 翻译后的名称 (中文搜索时自动翻译) */
  translated_name?: string
  /** 翻译后的摘要 (中文搜索时自动翻译) */
  translated_summary?: string
}

export interface ModPlatformDetail {
  platform: ModPlatformName
  project_id: string
  slug: string
  name: string
  summary: string
  description: string
  author: string
  downloads: number
  followers: number | null
  logo_url: string | null
  website_url: string | null
  source_url: string | null
  issues_url: string | null
  categories: string[]
  created_at: string
  updated_at: string
  license: string | null
  /** MC百科详情页解析出的 Modrinth slug (可跳转到该平台下载) */
  modrinth_slug?: string | null
  /** MC百科详情页解析出的 CurseForge slug (可跳转到该平台下载) */
  curseforge_slug?: string | null
}

export interface ModPlatformFile {
  file_id: string
  file_name: string
  file_size: number
  download_url: string
  sha1: string | null
  sha512: string | null
  is_primary: boolean
}

export interface ModPlatformDependency {
  project_id: string | null
  version_id: string | null
  dependency_type: string
  file_name: string | null
}

export interface ModPlatformVersion {
  platform: ModPlatformName
  project_id: string
  version_id: string
  name: string
  version_number: string
  changelog: string | null
  game_versions: string[]
  loaders: string[]
  release_type: string
  downloads: number
  date_published: string
  files: ModPlatformFile[]
  dependencies: ModPlatformDependency[]
}

export interface ModPlatformCategory {
  id: string | number
  name: string
  slug: string
  icon_url: string | null
}

export async function searchMods(
  platform: string,
  query: string,
  options?: {
    game_version?: string
    loader?: string
    category?: string
    sort_by?: string
    limit?: number
    offset?: number
    project_type?: string
    /** 自动把结果名称/简介翻译成中文 */
    auto_translate?: boolean
  }
): Promise<ModPlatformSearchResult[]> {
  if (!isTauriAvailable()) {
    console.warn('searchMods: Running in browser mode, returning empty array')
    return []
  }
  return await invoke('search_mods', {
    platform,
    query,
    gameVersion: options?.game_version || null,
    loader: options?.loader || null,
    category: options?.category || null,
    sortBy: options?.sort_by || null,
    limit: options?.limit || null,
    offset: options?.offset || null,
    projectType: options?.project_type || null,
    autoTranslate: options?.auto_translate ?? false,
  })
}

/** 通用文本翻译 (uapis.cn) */
export async function translateText(text: string, toLang: string): Promise<string> {
  if (!isTauriAvailable()) return text
  return await invoke('translate_text', { text, toLang: toLang })
}

export async function getModDetail(
  platform: string,
  projectId: string
): Promise<ModPlatformDetail> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持')
  }
  return await invoke('get_mod_detail', { platform, projectId })
}

export async function getPlatformModVersions(
  platform: string,
  projectId: string,
  options?: {
    game_version?: string
    loader?: string
  }
): Promise<ModPlatformVersion[]> {
  if (!isTauriAvailable()) {
    return []
  }
  return await invoke('get_platform_mod_versions', {
    platform,
    projectId,
    gameVersion: options?.game_version || null,
    loader: options?.loader || null,
  })
}

export async function getModCategories(
  platform: string
): Promise<ModPlatformCategory[]> {
  if (!isTauriAvailable()) {
    return []
  }
  return await invoke('get_mod_categories', { platform })
}

/**
 * 某个实例下各类资源的真实存放目录。
 *
 * `instanceId` 传空或 'global' 表示未隔离版本（用 gameDir）；
 * 传具体版本 id 时后端会返回隔离实例目录 `ZTY/instances/<id>/...`。
 * 下载 Mod / 资源包 / 光影时必须用它，不能自己用 gameDir 拼路径。
 */
export interface InstanceResourceDirs {
  mods: string
  resourcepacks: string
  shaderpacks: string
  datapacks: string
  saves: string
  game: string
}

export async function getInstanceResourceDirs(
  instanceId?: string | null
): Promise<InstanceResourceDirs | null> {
  if (!isTauriAvailable()) return null
  try {
    return await invoke<InstanceResourceDirs>('get_instance_resource_dirs', {
      instanceId: instanceId && instanceId.trim() ? instanceId : null
    })
  } catch (e) {
    console.warn('获取实例资源目录失败:', e)
    return null
  }
}

export async function downloadModFile(
  downloadUrl: string,
  fileName: string,
  targetDir: string
): Promise<string> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持')
  }
  return await invoke('download_mod_file', {
    downloadUrl,
    fileName,
    targetDir,
  })
}

export interface ModUpdateInfo {
  mod_id: string
  display_name: string
  current_version: string
  latest_version: string
  has_update: boolean
  platform: string
  project_id: string
  download_url: string | null
  file_name: string | null
  /** 当前已安装的旧文件名 (更新成功后用于删除旧 jar) */
  current_file_name: string
}

/** 查询实例模组目录中的 JAR 路径（用于在线浏览页安装后直接翻译） */
export async function getModJarPath(instanceId: string, fileName: string): Promise<string> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持')
  }
  return await invoke('mod_jar_path', { instanceId, fileName })
}

export async function installMod(
  downloadUrl: string,
  fileName: string,
  instanceId: string,
  platform?: string,
  projectId?: string,
  versionId?: string,
  sha1?: string,
  sha512?: string,
  logoUrl?: string,
  replaceFileName?: string,
  replaceModId?: string
): Promise<any> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持')
  }
  return await invoke('install_mod', {
    downloadUrl,
    fileName,
    instanceId,
    platform: platform || null,
    projectId: projectId || null,
    versionId: versionId || null,
    sha1: sha1 || null,
    sha512: sha512 || null,
    logoUrl: logoUrl || null,
    replaceFileName: replaceFileName || null,
    replaceModId: replaceModId || null,
  })
}

/** 打开多文件选择对话框, 返回所选文件路径 (取消时为空数组) */
export async function openFilesDialog(title: string, filter: string = ''): Promise<string[]> {
  if (!isTauriAvailable()) {
    console.warn('openFilesDialog: Running in browser mode, returning empty list')
    return []
  }
  return await invoke('open_files_dialog', { title, filter })
}

export async function installLocalMod(
  filePath: string,
  instanceId: string
): Promise<any> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持')
  }
  return await invoke('install_local_mod', {
    filePath,
    instanceId,
  })
}

export async function checkModUpdates(
  gameVersion?: string,
  loader?: string,
  instanceId?: string
): Promise<ModUpdateInfo[]> {
  if (!isTauriAvailable()) {
    return []
  }
  return await invoke('check_mod_updates', {
    instanceId: instanceId || null,
    gameVersion: gameVersion || null,
    loader: loader || null,
  })
}

export async function getModVersionDependencies(
  platform: string,
  projectId: string,
  versionId: string,
  gameVersion?: string,
  loader?: string
): Promise<ModPlatformDependency[]> {
  if (!isTauriAvailable()) {
    return []
  }
  return await invoke('get_mod_version_dependencies', {
    platform,
    projectId,
    versionId,
    gameVersion: gameVersion || null,
    loader: loader || null,
  })
}

// ==================== Modpack / Dependencies / Folder / Presets ====================

export interface ModDownloadProgress {
  file_name: string
  progress: number
  downloaded: number
  total: number
}

export interface ModpackImportProgress {
  current: number
  total: number
  current_file: string
  /** 后端阶段标记: downloading / registering / extracting / completed */
  status?: string
  /** 阶段标识, 与 status 一致, 用于区分下载/入库/解压 */
  stage?: string
}

export interface DependencyInstallProgress {
  current: number
  total: number
  current_dep: string
}

export async function importModpack(
  filePath: string,
  instanceId: string,
  includeOptional?: boolean
): Promise<any> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持')
  }
  return await invoke('import_modpack', {
    filePath,
    instanceId,
    includeOptional: includeOptional ?? false,
  })
}

export async function installModDependencies(
  modId: string,
  instanceId: string,
  platform?: string,
  projectId?: string,
  options?: {
    game_version?: string
    loader?: string
    include_optional?: boolean
    selected_versions?: Record<string, string>
  }
): Promise<any> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持')
  }
  return await invoke('install_mod_dependencies', {
    modId,
    instanceId,
    platform: platform || null,
    projectId: projectId || null,
    gameVersion: options?.game_version || null,
    loader: options?.loader || null,
    includeOptional: options?.include_optional ?? false,
    selectedVersions: options?.selected_versions || null,
  })
}

export async function openModsFolder(instanceId: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.warn('openModsFolder: 浏览器模式不支持')
    return
  }
  return await invoke('open_mods_folder', { instanceId })
}

export interface ModPreset {
  id: number
  name: string
  instance_id: string
  mod_ids: string[]
  mod_loader?: string | null
  created_at: string
  updated_at: string
}

export async function saveModPreset(
  name: string,
  instanceId: string,
  modIds: string[],
  modLoader?: string
): Promise<void> {
  if (!isTauriAvailable()) {
    console.warn('saveModPreset: 浏览器模式不支持')
    return
  }
  return await invoke('save_mod_preset', {
    name,
    instanceId,
    modIds,
    modLoader: modLoader || null,
  })
}

export async function loadModPreset(
  name: string,
  instanceId: string
): Promise<ModPreset> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持')
  }
  return await invoke('load_mod_preset', { name, instanceId })
}

export async function getModPresets(instanceId: string): Promise<ModPreset[]> {
  if (!isTauriAvailable()) {
    return []
  }
  return await invoke('get_mod_presets', { instanceId })
}

export async function deleteModPreset(
  name: string,
  instanceId: string
): Promise<void> {
  if (!isTauriAvailable()) {
    console.warn('deleteModPreset: 浏览器模式不支持')
    return
  }
  return await invoke('delete_mod_preset', { name, instanceId })
}

// ==================== Mod Logos / Modpack Export / Resourcepack Install ====================

/** 批量获取已安装模组的真实图标 URL (平台模组远程图标, 本地模组为 local: 前缀) */
export async function getInstalledModLogos(
  instanceId: string
): Promise<Record<string, string>> {
  if (!isTauriAvailable()) {
    return {}
  }
  return await invoke('get_installed_mod_logos', { instanceId })
}

/** 尝试在 Modrinth 反查本地模组的在线项目 (成功后写回数据库) */
export async function resolveLocalModPlatform(
  instanceId: string,
  modId: string
): Promise<{ platform: string; project_id: string; name?: string; logo_url?: string | null } | null> {
  if (!isTauriAvailable()) return null
  return await invoke('resolve_local_mod_platform', { instanceId, modId })
}

export interface ModpackExportProgress {
  current: number
  total: number
  current_file: string
}

/** 导出当前实例已启用模组为整合包 .zip */
export async function exportModpack(
  instanceId: string,
  outputPath: string,
  format: 'modrinth',
  name?: string,
  version?: string,
  author?: string,
  gameVersion?: string,
  modloaderId?: string
): Promise<string> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持')
  }
  return await invoke('export_modpack', {
    instanceId,
    outputPath,
    format,
    name: name || null,
    version: version || null,
    author: author || null,
    gameVersion: gameVersion || null,
    modloaderId: modloaderId || null,
  })
}

/** 安装本地资源包 .zip 文件到实例的 resourcepacks 目录 */
export async function installLocalResourcepack(
  filePath: string,
  instanceId: string
): Promise<ResourcePack> {
  if (!isTauriAvailable()) {
    throw new Error('浏览器模式不支持')
  }
  return await invoke('install_local_resourcepack', { filePath, instanceId })
}

/** 打开实例的 resourcepacks 文件夹 */
export async function openResourcepacksFolder(instanceId: string): Promise<void> {
  if (!isTauriAvailable()) {
    console.warn('openResourcepacksFolder: 浏览器模式不支持')
    return
  }
  return await invoke('open_resourcepacks_folder', { instanceId })
}

// ==================== Yggdrasil (第三方皮肤站) API ====================

/** 皮肤站账号信息 (前端展示用, 不含敏感字段) */
export interface YggdrasilAccountInfo {
  server_url: string
  server_name: string
  username: string
  uuid: string
  skin_url: string | null
  cape_url: string | null
  is_selected: boolean
  created_at: string
  last_login_at: string | null
  /** 登录有效期截止时间（RFC3339），null 表示永不过期 */
  expires_at?: string | null
}

/** 皮肤站账号令牌 (启动游戏专用) */
export interface YggdrasilAccountToken {
  server_url: string
  username: string
  uuid: string
  access_token: string
  client_token: string
  /** authlib-injector.jar 完整路径 (None 表示未安装) */
  authlib_injector_jar: string | null
  /** 预取的服务器元数据 (Base64), 用于 -Dauthlibinjector.yggdrasil.prefetched */
  prefetched_metadata: string | null
}

/** 皮肤站账号列表响应 */
export interface YggdrasilAccountListResponse {
  accounts: YggdrasilAccountInfo[]
  /** 当前选中的 (server_url, uuid) 元组, null 表示无选中 */
  selected: [string, string] | null
}

/** 通用操作结果 */
export interface YggdrasilOperationResult {
  success: boolean
  message: string
}

/** 登录请求参数 */
export interface YggdrasilLoginRequest {
  server_url: string
  username: string
  password: string
}

/** 登录响应 */
export interface YggdrasilLoginResponse {
  success: boolean
  account: YggdrasilAccountInfo | null
  error: string | null
}

/** 用户名密码登录皮肤站 */
export async function yggdrasilLogin(
  serverUrl: string,
  username: string,
  password: string
): Promise<YggdrasilLoginResponse> {
  if (!isTauriAvailable()) {
    return { success: false, account: null, error: '浏览器模式不支持皮肤站登录' }
  }
  const req: YggdrasilLoginRequest = { server_url: serverUrl, username, password }
  return await invoke('yggdrasil_login', { req })
}

/** 加载所有已保存的皮肤站账号 */
export async function yggdrasilGetAccounts(): Promise<YggdrasilAccountListResponse> {
  if (!isTauriAvailable()) {
    return { accounts: [], selected: null }
  }
  return await invoke('yggdrasil_get_accounts')
}

/** 删除指定皮肤站账号 */
export async function yggdrasilDeleteAccount(
  serverUrl: string,
  uuid: string
): Promise<YggdrasilOperationResult> {
  if (!isTauriAvailable()) {
    return { success: false, message: '浏览器模式' }
  }
  return await invoke('yggdrasil_delete_account', { serverUrl, uuid })
}

/** 选中指定皮肤站账号 (取消本存储内其他选中) */
export async function yggdrasilSelectAccount(
  serverUrl: string,
  uuid: string
): Promise<YggdrasilOperationResult> {
  if (!isTauriAvailable()) {
    return { success: false, message: '浏览器模式' }
  }
  return await invoke('yggdrasil_select_account', { serverUrl, uuid })
}

/** 取消所有皮肤站账号的选中状态 (跨存储切换时调用) */
export async function yggdrasilClearSelection(): Promise<YggdrasilOperationResult> {
  if (!isTauriAvailable()) {
    return { success: false, message: '浏览器模式' }
  }
  return await invoke('yggdrasil_clear_selection')
}

/** 刷新皮肤站账号令牌 */
export async function yggdrasilRefreshAccount(
  serverUrl: string,
  uuid: string
): Promise<YggdrasilOperationResult> {
  if (!isTauriAvailable()) {
    return { success: false, message: '浏览器模式不支持刷新账号' }
  }
  return await invoke('yggdrasil_refresh_account', { serverUrl, uuid })
}

/** 皮肤站角色的皮肤/披风地址 */
export interface YggdrasilSkinInfo {
  skin_url: string | null
  cape_url: string | null
}

/** 按需拉取皮肤站角色的皮肤/披风地址 (旧账号缓存缺失时补拉, 成功后后端会写回缓存) */
export async function yggdrasilFetchSkin(
  serverUrl: string,
  uuid: string
): Promise<YggdrasilSkinInfo> {
  if (!isTauriAvailable()) {
    return { skin_url: null, cape_url: null }
  }
  return await invoke('yggdrasil_fetch_skin', { serverUrl, uuid })
}

/** 获取皮肤站账号令牌 (启动游戏专用)
 *  同时确保 authlib-injector.jar 已安装并预取服务器元数据
 */
export async function yggdrasilGetAccountToken(
  serverUrl: string,
  uuid: string
): Promise<YggdrasilAccountToken | null> {
  if (!isTauriAvailable()) {
    return null
  }
  return await invoke('yggdrasil_get_account_token', { serverUrl, uuid })
}

/** 检查 authlib-injector 是否已安装 */
export async function yggdrasilCheckAuthlibInjector(): Promise<boolean> {
  if (!isTauriAvailable()) return false
  return await invoke('yggdrasil_check_authlib_injector')
}

/** 手动安装 authlib-injector */
export async function yggdrasilInstallAuthlibInjector(): Promise<YggdrasilOperationResult> {
  if (!isTauriAvailable()) {
    return { success: false, message: '浏览器模式' }
  }
  return await invoke('yggdrasil_install_authlib_injector')
}

// ==================== LittleSkin OAuth API ====================

/** 启动 LittleSkin OAuth 认证响应 */
export interface LittleskinAuthStartResponse {
  /** 自动模式是否可用 (端口 80 是否空闲) */
  auto_available: boolean
  /** 授权 URL (浏览器打开此地址) */
  url: string
  /** 自动模式不可用的原因 */
  auto_error: string | null
}

/** LittleSkin 账号下可选择的游戏角色 */
export interface LittleskinProfileOption {
  id: string
  name: string
}

/** 轮询/完成响应 */
export interface LittleskinPollResponse {
  /** 是否已完成 (成功或失败) */
  done: boolean
  /** 登录成功时返回的账号信息 */
  account: YggdrasilAccountInfo | null
  /** 错误信息 */
  error: string | null
  /** 账号下有多个角色时返回可选列表, 选中后调用 littleskinSelectProfile */
  profiles?: LittleskinProfileOption[] | null
}

/** 启动 LittleSkin OAuth 认证 (自动尝试启动本地回调服务器) */
export async function littleskinStartAuth(): Promise<LittleskinAuthStartResponse> {
  if (!isTauriAvailable()) {
    return { auto_available: false, url: '', auto_error: '浏览器模式不支持' }
  }
  return await invoke('littleskin_start_auth')
}

/** 轮询自动登录结果 (自动模式下, 前端轮询此接口) */
export async function littleskinCompleteAuto(): Promise<LittleskinPollResponse> {
  if (!isTauriAvailable()) {
    return { done: true, account: null, error: '浏览器模式不支持' }
  }
  return await invoke('littleskin_complete_auto')
}

/** 取消 OAuth 认证 (清理回调服务器状态) */
export async function littleskinCancelAuth(): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('littleskin_cancel_auth')
}

/** 手动登录 LittleSkin (用户粘贴授权码) */
export async function littleskinManualLogin(code: string): Promise<LittleskinPollResponse> {
  if (!isTauriAvailable()) {
    return { done: true, account: null, error: '浏览器模式不支持手动登录' }
  }
  return await invoke('littleskin_manual_login', { code })
}

/** 从多个游戏角色中选择一个完成 LittleSkin 登录 */
export async function littleskinSelectProfile(uuid: string): Promise<LittleskinPollResponse> {
  if (!isTauriAvailable()) {
    return { done: true, account: null, error: '浏览器模式不支持' }
  }
  return await invoke('littleskin_select_profile', { uuid })
}

// ==================== 崩溃报告读取 API ====================

export interface LatestCrashReport {
  /** 是否找到可分析的内容 */
  found: boolean
  /** 来源: crash-report / latest.log */
  source: string | null
  /** 文件绝对路径 */
  path: string | null
  /** 文件内容 */
  content: string
}

/**
 * 读取最近一次崩溃报告。
 * 优先 crash-reports 目录下最新的 .txt，找不到时回退到 logs/latest.log 末尾 500 行。
 */
export async function readLatestCrashReport(): Promise<LatestCrashReport> {
  if (!isTauriAvailable()) {
    return { found: false, source: null, path: null, content: '' }
  }
  return await invoke('read_latest_crash_report')
}

// ==================== AI 助手 API ====================

/** AI 对话消息 */
export interface AiChatMessage {
  role: string
  content: string
}

/** AI 助手请求 */
export interface AiAssistantRequest {
  messages: AiChatMessage[]
  api_key: string
  api_url: string
  model: string
  use_complete_url?: boolean
}

/** AI 助手响应 */
export interface AiAssistantResponse {
  content: string
}

/**
 * 与 AI 助手对话
 * @param request 包含消息历史和 API 配置
 * @param requestId 可选，用于支持取消
 * @param memoryContext 可选，历史记忆文本
 */
export async function aiAssistantChat(
  request: AiAssistantRequest,
  requestId?: string | null,
  memoryContext?: string | null
): Promise<AiAssistantResponse> {
  if (!isTauriAvailable()) {
    return { content: '浏览器模式不支持 AI 助手' }
  }
  return await invoke('ai_assistant_chat', {
    request,
    requestId: requestId ?? null,
    memoryContext: memoryContext ?? null
  })
}

/** 取消正在执行的 AI 助手请求 */
export async function cancelAiAssistant(requestId: string): Promise<string> {
  if (!isTauriAvailable()) {
    return '浏览器模式'
  }
  return await invoke('cancel_ai_assistant', { requestId })
}

/** 保存 AI 记忆（追加到记忆文件） */
export async function saveAiMemory(content: string): Promise<string> {
  if (!isTauriAvailable()) return '浏览器模式'
  return await invoke('save_ai_memory', { content })
}

/** 加载 AI 记忆（读取记忆文件全部内容） */
export async function loadAiMemory(): Promise<string> {
  if (!isTauriAvailable()) return ''
  return await invoke('load_ai_memory')
}

// ==================== AI 崩溃分析 API ====================

/** 调用 OpenAI 兼容 API 分析崩溃日志
 * @param apiKey  用户的 API Key
 * @param apiUrl  OpenAI 兼容接口地址 (如 https://api.deepseek.com)
 * @param model   模型名 (如 deepseek-chat)
 * @param userMessage 崩溃日志内容
 * @param requestId 可选, 用于支持取消
 * @param useCompleteUrl 是否使用完整 URL（为 true 时不追加 /v1/chat/completions）
 */
export async function callAiApi(
  apiKey: string,
  apiUrl: string,
  model: string,
  userMessage: string,
  requestId?: string | null,
  useCompleteUrl?: boolean
): Promise<string> {
  if (!isTauriAvailable()) {
    return '浏览器模式不支持 AI 崩溃分析'
  }
  return await invoke('call_ai_api', {
    apiKey,
    apiUrl,
    model,
    userMessage,
    requestId: requestId ?? null,
    useCompleteUrl: useCompleteUrl ?? null
  })
}

/** 取消正在执行的 AI 分析请求 */
export async function cancelAiApi(requestId: string): Promise<string> {
  if (!isTauriAvailable()) {
    return '浏览器模式'
  }
  return await invoke('cancel_ai_api', { requestId })
}

// ==================== 整合包拖拽导入事件 ====================

/** 监听整合包拖入事件 (.zip / .mrpack 文件) */
export function listenToModpackDrop(
  callback: (payload: { path: string }) => void
): () => void {
  return createSafeListener<{ path: string }>(
    'modpack-drop',
    callback,
    'listenToModpackDrop: Running in browser mode, no events'
  )
}

/** 监听整合包拖拽进入窗口事件 (用于显示蒙层) */
export function listenToModpackDragEnter(
  callback: () => void
): () => void {
  return createSafeListener<null>(
    'modpack-drag-enter',
    () => callback(),
    'listenToModpackDragEnter: Running in browser mode, no events'
  )
}

/** 监听整合包拖拽离开窗口事件 (用于隐藏蒙层) */
export function listenToModpackDragLeave(
  callback: () => void
): () => void {
  return createSafeListener<null>(
    'modpack-drag-leave',
    () => callback(),
    'listenToModpackDragLeave: Running in browser mode, no events'
  )
}

// ==================== 皮肤配置 API ====================

export interface SkinConfig {
  authlib_injector_enabled: boolean
  offline_skin_server_url: string
  offline_skin_dir: string
}

export interface SkinConfigUpdate {
  authlib_injector_enabled?: boolean
  offline_skin_server_url?: string
  offline_skin_dir?: string
}

/** 获取皮肤配置 */
export async function getSkinConfig(): Promise<SkinConfig> {
  if (!isTauriAvailable()) {
    return {
      authlib_injector_enabled: true,
      offline_skin_server_url: 'https://littleskin.cn',
      offline_skin_dir: 'offline_skins'
    }
  }
  return await invoke('get_skin_config')
}

/** 更新皮肤配置 */
export async function updateSkinConfig(config: SkinConfigUpdate): Promise<void> {
  if (!isTauriAvailable()) {
    console.log('updateSkinConfig (browser mode):', config)
    return
  }
  return await invoke('update_skin_config', { config })
}

// ==================== 界面布局 API ====================

/** 读取持久化的界面布局; null 表示用户还没选过 */
export async function getUiLayout(): Promise<'axolotl' | 'zty' | 'pcl' | null> {
  if (!isTauriAvailable()) {
    // 浏览器调试环境: 退回本地缓存
    try {
      const saved = localStorage.getItem('zty-ui-layout')
      if (saved === 'axolotl' || saved === 'zty' || saved === 'pcl') return saved
    } catch {
      // 忽略
    }
    return null
  }
  return await invoke('get_ui_layout')
}

/** 保存界面布局, 返回后端归一化之后的值 */
export async function setUiLayout(layout: 'axolotl' | 'zty' | 'pcl'): Promise<'axolotl' | 'zty' | 'pcl'> {
  if (!isTauriAvailable()) return layout
  return await invoke('set_ui_layout', { layout })
}

// ==================== 账号登录有效期 API ====================

/** 登录有效期状态（正版 / 皮肤站账号） */
export interface AccountSessionStatus {
  account_type: string
  server_url: string | null
  /** 当前设置的有效期（天），0 表示永不过期 */
  session_days: number
  /** 截止时间（RFC3339），null 表示永不过期 */
  expires_at: string | null
  /** 距离过期的剩余秒数（可能为负） */
  remaining_seconds: number | null
  expired: boolean
}

/** 读取设置中的登录有效期（天），0 = 永不过期 */
export async function getAccountSessionDays(): Promise<number> {
  if (!isTauriAvailable()) return 7
  return await invoke('get_account_session_days')
}

/** 修改登录有效期（天），返回受影响（被重新起算）的账号数量 */
export async function setAccountSessionDays(days: number): Promise<number> {
  if (!isTauriAvailable()) return 0
  return await invoke('set_account_session_days', { days })
}

/** 让某个账号立即退出登录（下次启动游戏需重新登录） */
export async function expireAccountSession(
  accountType: string,
  uuid: string,
  serverUrl?: string | null
): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('expire_account_session', {
    accountType,
    uuid,
    serverUrl: serverUrl ?? null
  })
}

/** 查询某个账号的登录会话状态 */
export async function getAccountSessionStatus(
  accountType: string,
  uuid: string,
  serverUrl?: string | null
): Promise<AccountSessionStatus> {
  if (!isTauriAvailable()) {
    return {
      account_type: accountType,
      server_url: serverUrl ?? null,
      session_days: 0,
      expires_at: null,
      remaining_seconds: null,
      expired: false
    }
  }
  return await invoke('get_account_session_status', {
    accountType,
    uuid,
    serverUrl: serverUrl ?? null
  })
}

// ==================== 离线皮肤管理 API ====================

export interface OfflineSkinInfo {
  uuid: string
  file_name: string
  display_name: string
  is_slim: boolean
  source: string
  source_description: string | null
}

/** 获取所有离线皮肤绑定 */
export async function offlineSkinGetAll(): Promise<OfflineSkinInfo[]> {
  if (!isTauriAvailable()) return []
  return await invoke('offline_skin_get_all')
}

/** 获取指定 UUID 的离线皮肤绑定 */
export async function offlineSkinGetForUuid(uuid: string): Promise<OfflineSkinInfo | null> {
  if (!isTauriAvailable()) return null
  return await invoke('offline_skin_get_for_uuid', { uuid })
}

/** 导入本地 PNG 皮肤 */
export async function offlineSkinImportPng(sourcePath: string): Promise<[string, string]> {
  if (!isTauriAvailable()) return ['', '']
  return await invoke('offline_skin_import_png', { sourcePath })
}

/** 导入并绑定皮肤到离线 UUID */
export async function offlineSkinImportAndAssign(
  uuid: string,
  sourcePath: string,
  displayName: string
): Promise<OfflineSkinInfo> {
  if (!isTauriAvailable()) throw new Error('浏览器模式')
  return await invoke('offline_skin_import_and_assign', { uuid, sourcePath, displayName })
}

/** 从 Mojang 官方 API 抓取正版玩家皮肤 */
export async function offlineSkinFetchOfficial(username: string): Promise<[string, string, boolean]> {
  if (!isTauriAvailable()) return ['', '', false]
  return await invoke('offline_skin_fetch_official', { username })
}

/** 将已存在的皮肤文件绑定到离线 UUID */
export async function offlineSkinAssign(
  uuid: string,
  fileName: string,
  displayName: string,
  isSlim: boolean,
  source: string
): Promise<OfflineSkinInfo> {
  if (!isTauriAvailable()) throw new Error('浏览器模式')
  return await invoke('offline_skin_assign', { uuid, fileName, displayName, isSlim, source })
}

/** 获取皮肤缩略图 Base64 数据 URL */
export async function offlineSkinGetThumbnail(fileName: string): Promise<string> {
  if (!isTauriAvailable()) return ''
  return await invoke('offline_skin_get_thumbnail', { fileName })
}

/** 移除离线 UUID 的皮肤绑定 */
export async function offlineSkinRemove(uuid: string): Promise<void> {
  if (!isTauriAvailable()) return
  return await invoke('offline_skin_remove', { uuid })
}

// ==================== 背景音乐播放器 API ====================
export interface MusicTrack {
  name: string
  path: string
  size: number
}

/** 开启背景音乐: 创建 ZTY/music 目录, 返回目录路径 */
export async function musicEnable(): Promise<string> {
  if (!isTauriAvailable()) throw new Error('浏览器模式不支持背景音乐')
  return await invoke('music_enable')
}

/** 获取音乐目录路径 (不会创建目录) */
export async function musicGetDir(): Promise<string> {
  if (!isTauriAvailable()) return '/tmp/zest/music'
  return await invoke('music_get_dir')
}

/** 背景音乐功能是否已开启 (音乐目录是否存在) */
export async function musicIsEnabled(): Promise<boolean> {
  if (!isTauriAvailable()) return false
  return await invoke('music_is_enabled')
}

/** 列出音乐目录内的 mp3 文件 */
export async function musicList(): Promise<MusicTrack[]> {
  if (!isTauriAvailable()) return []
  return await invoke('music_list')
}

/** 读取 mp3 原始字节 (后端以二进制响应返回) */
export async function musicRead(path: string): Promise<Uint8Array> {
  if (!isTauriAvailable()) throw new Error('浏览器模式不支持背景音乐')
  const data = await invoke<ArrayBuffer | Uint8Array | number[]>('music_read', { path })
  if (data instanceof Uint8Array) return data
  if (data instanceof ArrayBuffer) return new Uint8Array(data)
  return new Uint8Array(data)
}

/** 导入本地 mp3 到音乐目录, 返回最新列表 */
export async function musicImport(source: string): Promise<MusicTrack[]> {
  if (!isTauriAvailable()) throw new Error('浏览器模式不支持背景音乐')
  return await invoke('music_import', { source })
}

/** 删除音乐目录内的 mp3, 返回最新列表 */
export async function musicDelete(path: string): Promise<MusicTrack[]> {
  if (!isTauriAvailable()) throw new Error('浏览器模式不支持背景音乐')
  return await invoke('music_delete', { path })
}

/** 在文件管理器中打开音乐目录, 返回目录路径 */
export async function musicOpenFolder(): Promise<string> {
  if (!isTauriAvailable()) throw new Error('浏览器模式不支持背景音乐')
  return await invoke('music_open_folder')
}



