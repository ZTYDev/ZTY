import { scanLocalVersions } from '@/api'
import type { GameInstance } from './types'

/** 读取已安装实例列表，并转换成 Axolotl 实验室使用的结构。 */
export async function list(): Promise<GameInstance[]> {
  try {
    const versions = await scanLocalVersions()
    const rows = Array.isArray(versions) ? versions : []
    return rows
      .filter((version) => (version as { installed?: boolean }).installed !== false)
      .map((version) => {
        const raw = version as Record<string, unknown>
        return {
          ...raw,
          id: String(raw.id ?? ''),
          name: String(raw.name ?? raw.id ?? ''),
          path: String(raw.path ?? ''),
          icon_path: raw.icon_path ? String(raw.icon_path) : undefined,
          loader: String(raw.loader ?? 'vanilla'),
          game_version: String(raw.game_version ?? ''),
          last_played: raw.last_played ? String(raw.last_played) : undefined,
          install_stage: 'installed',
        } satisfies GameInstance
      })
  } catch {
    return []
  }
}

export function get_full_path(instance: any): string {
  return String(instance?.path ?? instance ?? '')
}
