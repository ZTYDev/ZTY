// ==================== Game Launch API ====================
import { invoke } from '@tauri-apps/api/core'
import { createSafeListener } from './index'

// 检查是否在 Tauri 环境中
function isTauriAvailable(): boolean {
  if (typeof window === 'undefined') return false
  const hasTauri = (
    '__TAURI__' in window ||
    '__TAURI_INTERNALS__' in window ||
    (window.navigator?.userAgent?.includes('Tauri'))
  )
  if (hasTauri) {
    try {
      return typeof invoke !== 'undefined'
    } catch {
      return false
    }
  }
  return false
}

export interface LaunchProgress {
  phase: string
  phase_progress: number
  total_progress: number
  message: string
  details: string | null
}

export interface GameLaunchResult {
  success: boolean
  pid: number | null
  java_path: string
  java_version: number
  error_message: string | null
  log_file: string
}

export interface GameLaunchConfig {
  version_id: string
  username: string
  game_directory: string
  auto_download_java: boolean
  preferred_distribution: string
  uuid?: string | null       // 玩家 UUID
  access_token?: string | null  // 认证令牌
  /** authlib-injector JVM 参数 (用于第三方皮肤站账号登录)
   *  通常包含 -javaagent 与 -Dauthlibinjector.yggdrasil.prefetched 两个参数
   *  由调用方根据 YggdrasilAccountToken 构建
   */
  authlib_injector_args?: string[] | null
}

/**
 * 启动结果包装类型
 * 后端 launch_game_with_progress / launch_game_with_java_choice 的返回结构
 * - needs_java_choice = true: ZTY 目录未找到所需 Java，前端应展示选择弹窗
 * - needs_java_choice = false && result != null: 启动成功
 * - needs_java_choice = false && error != null: 启动失败，error 包含原因
 */
export interface LaunchOutcome {
  needs_java_choice: boolean
  required_java: number | null
  result: GameLaunchResult | null
  error: string | null
}

/**
 * Java 获取方式
 * - auto_download: 直接下载所需 Java
 * - scan_system: 先扫描整台电脑，找不到再下载
 */
export type JavaChoice = 'auto_download' | 'scan_system'

// 获取推荐的 Java 版本
export async function getRecommendedJavaForVersion(versionId: string): Promise<number> {
  if (!isTauriAvailable()) {
    console.warn('getRecommendedJavaForVersion: Running in browser mode, returning 17')
    return 17
  }
  console.log('[API] getRecommendedJavaForVersion called, version_id:', versionId)
  return await invoke('get_recommended_java_for_version', { versionId })
}

// 获取已安装的 Java 列表
export async function getInstalledJavasForGame(): Promise<Array<[number, string]>> {
  if (!isTauriAvailable()) {
    console.warn('getInstalledJavasForGame: Running in browser mode, returning empty array')
    return []
  }
  // Rust 返回 Vec<String> 格式 "version - path"，需要手动解析
  const raw: string[] = await invoke('get_installed_javas_for_game')
  return raw.map((line: string) => {
    const idx = line.indexOf(' - ')
    if (idx === -1) {
      const parts = line.split(/\s+/)
      const v = parts[0] ? parseInt(parts[0], 10) : 0
      const p = parts.slice(1).join(' ')
      return [isNaN(v) ? 0 : v, p]
    }
    const vStr = line.substring(0, idx).trim()
    const p = line.substring(idx + 3).trim()
    const v = parseInt(vStr, 10)
    return [isNaN(v) ? 0 : v, p]
  })
}

// 获取 Java 目录路径
export async function getJavaDirectory(): Promise<string> {
  if (!isTauriAvailable()) {
    console.warn('getJavaDirectory: Running in browser mode, returning empty string')
    return ''
  }
  return await invoke('get_java_directory')
}

// 检查 Java 是否已安装
// 注意：Rust 端返回字符串（空字符串表示未找到，非空表示 javaw 路径）
export async function checkJavaInstalled(requiredVersion: number): Promise<string | null> {
  if (!isTauriAvailable()) {
    console.warn('checkJavaInstalled: Running in browser mode, returning null')
    return null
  }
  const result: string = await invoke('check_java_installed', { requiredVersion })
  if (!result || result.trim() === '') return null
  return result
}

// 启动游戏（带进度回调）
export async function launchGameWithProgress(config: GameLaunchConfig): Promise<LaunchOutcome> {
  if (!isTauriAvailable()) {
    console.warn('launchGameWithProgress: Running in browser mode, returning mock outcome')
    return {
      needs_java_choice: false,
      required_java: null,
      result: {
        success: false,
        pid: null,
        java_path: '',
        java_version: 0,
        error_message: 'Running in browser mode',
        log_file: ''
      },
      error: 'Running in browser mode'
    }
  }
  return await invoke('launch_game_with_progress', {
    versionId: config.version_id,
    username: config.username,
    gameDirectory: config.game_directory,
    autoDownloadJava: config.auto_download_java,
    preferredDistribution: config.preferred_distribution,
    uuid: config.uuid ?? null,
    accessToken: config.access_token ?? null,
    userType: null,
    customJavaPath: null,
    minMemoryMb: null,
    maxMemoryMb: null,
    customJvmArgs: [],
    customGameArgs: [],
    width: null,
    height: null,
    fullscreen: false,
    authlibInjectorArgs: config.authlib_injector_args ?? null
  })
}

// 继续启动游戏（用户已选择 Java 获取方式）
// - javaChoice: 'auto_download' 直接下载 / 'scan_system' 先扫描整台电脑
export async function launchGameWithJavaChoice(
  config: GameLaunchConfig,
  javaChoice: JavaChoice
): Promise<LaunchOutcome> {
  if (!isTauriAvailable()) {
    console.warn('launchGameWithJavaChoice: Running in browser mode, returning mock outcome')
    return {
      needs_java_choice: false,
      required_java: null,
      result: {
        success: false,
        pid: null,
        java_path: '',
        java_version: 0,
        error_message: 'Running in browser mode',
        log_file: ''
      },
      error: 'Running in browser mode'
    }
  }
  return await invoke('launch_game_with_java_choice', {
    versionId: config.version_id,
    username: config.username,
    gameDirectory: config.game_directory,
    autoDownloadJava: config.auto_download_java,
    preferredDistribution: config.preferred_distribution,
    uuid: config.uuid ?? null,
    accessToken: config.access_token ?? null,
    userType: null,
    customJavaPath: null,
    minMemoryMb: null,
    maxMemoryMb: null,
    customJvmArgs: [],
    customGameArgs: [],
    width: null,
    height: null,
    fullscreen: false,
    javaChoice,
    authlibInjectorArgs: config.authlib_injector_args ?? null
  })
}

// 手动下载 Java
export async function downloadJavaForGame(
  version: number,
  distribution: string
): Promise<string> {
  if (!isTauriAvailable()) {
    console.warn('downloadJavaForGame: Running in browser mode, returning empty string')
    return ''
  }
  return await invoke('download_java_for_game', { version, distribution })
}

// 获取启动阶段列表
export async function getLaunchPhases(): Promise<string[]> {
  if (!isTauriAvailable()) {
    console.warn('getLaunchPhases: Running in browser mode, returning default phases')
    return [
      'checking_java',
      'downloading_java',
      'extracting_java',
      'preparing_launch',
      'launching',
      'completed',
      'error'
    ]
  }
  return await invoke('get_launch_phases')
}

// 取消正在进行的游戏启动
export async function cancelGameLaunch(): Promise<boolean> {
  if (!isTauriAvailable()) {
    console.warn('cancelGameLaunch: Running in browser mode, returning false')
    return false
  }
  return await invoke('cancel_game_launch')
}

// 监听启动进度事件
// UI-14 修复: 改用统一的 createSafeListener, 消除与 listenToVersionDownloadProgress
// 之间的代码重复 (旧实现 Bug F-07 方案B 的标志位模式现已统一到 createSafeListener)
export function listenToLaunchProgress(
  callback: (progress: LaunchProgress) => void
): () => void {
  return createSafeListener<LaunchProgress>(
    'launch-progress',
    callback,
    'listenToLaunchProgress: Running in browser mode, no events'
  )
}

// 监听 Java 下载进度事件
export function listenToJavaDownloadProgress(
  callback: (progress: LaunchProgress) => void
): () => void {
  return createSafeListener<LaunchProgress>(
    'java-download-progress',
    callback,
    'listenToJavaDownloadProgress: Running in browser mode, no events'
  )
}

// 监听游玩统计更新事件 (游戏启动 / 退出时刷新最近游戏与游玩时长)
export function listenToPlayStatsUpdated(callback: () => void): () => void {
  return createSafeListener<null>(
    'play-stats-updated',
    () => callback(),
    'listenToPlayStatsUpdated: Running in browser mode, no events'
  )
}

// 完整的游戏启动流程（带进度显示）
// 返回 LaunchOutcome，由调用方处理 needs_java_choice / result / error
export async function launchGame(
  versionId: string,
  username: string,
  gameDirectory: string,
  onProgress?: (progress: LaunchProgress) => void,
  autoDownloadJava = true,
  preferredDistribution = 'temurin',
  uuid?: string | null,
  accessToken?: string | null,
  authlibInjectorArgs?: string[] | null
): Promise<LaunchOutcome> {
  // 设置进度监听
  const unlisten = onProgress ? listenToLaunchProgress(onProgress) : () => {}

  try {
    const outcome = await launchGameWithProgress({
      version_id: versionId,
      username,
      game_directory: gameDirectory,
      auto_download_java: autoDownloadJava,
      preferred_distribution: preferredDistribution,
      uuid: uuid ?? null,
      access_token: accessToken ?? null,
      authlib_injector_args: authlibInjectorArgs ?? null
    })

    return outcome
  } finally {
    // 清理监听
    unlisten()
  }
}

// 继续启动游戏（用户已选择 Java 获取方式）
export async function launchGameWithChoice(
  versionId: string,
  username: string,
  gameDirectory: string,
  javaChoice: JavaChoice,
  onProgress?: (progress: LaunchProgress) => void,
  autoDownloadJava = true,
  preferredDistribution = 'temurin',
  uuid?: string | null,
  accessToken?: string | null,
  authlibInjectorArgs?: string[] | null
): Promise<LaunchOutcome> {
  // 设置进度监听
  const unlisten = onProgress ? listenToLaunchProgress(onProgress) : () => {}

  try {
    const outcome = await launchGameWithJavaChoice(
      {
        version_id: versionId,
        username,
        game_directory: gameDirectory,
        auto_download_java: autoDownloadJava,
        preferred_distribution: preferredDistribution,
        uuid: uuid ?? null,
        access_token: accessToken ?? null,
        authlib_injector_args: authlibInjectorArgs ?? null
      },
      javaChoice
    )
    return outcome
  } finally {
    unlisten()
  }
}
