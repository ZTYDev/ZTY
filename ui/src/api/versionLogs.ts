import { invoke } from '@tauri-apps/api/core'

/** 版本日志文件条目 */
export interface VersionLogFile {
  name: string
  size: number
  modified: string
  is_latest: boolean
}

/** 列出某个版本可查看的日志文件 */
export async function listVersionLogs(versionId: string): Promise<VersionLogFile[]> {
  return await invoke('list_version_logs', { versionId })
}

/** 读取日志文件内容 (默认只取末尾 1500 行) */
export async function readVersionLog(
  versionId: string,
  fileName: string,
  maxLines?: number
): Promise<string> {
  return await invoke('read_version_log', { versionId, fileName, maxLines: maxLines ?? null })
}

/** 打开该版本的日志目录 */
export async function openVersionLogsDir(versionId: string): Promise<void> {
  await invoke('open_version_logs_dir', { versionId })
}
