import { invoke } from '@/helpers/invoke'

export type SingleplayerWorld = {
  name: string
  path: string
  last_played?: string
  icon?: string
  type?: 'singleplayer' | 'server'
  [key: string]: unknown
}

type InstanceWorldEntry = {
  name: string
  path: string
  lastPlayed?: string | null
  icon?: string | null
}

/** 读取实例存档列表，供实验室的世界选择器使用。 */
export async function get_instance_worlds(instanceId: string): Promise<SingleplayerWorld[]> {
  try {
    const rows = await invoke<InstanceWorldEntry[]>('list_instance_worlds', {
      instanceId: instanceId || 'global',
    })
    return (rows ?? []).map((world) => ({
      name: world.name,
      path: world.path,
      last_played: world.lastPlayed ?? undefined,
      icon: world.icon ?? undefined,
      type: 'singleplayer' as const,
    }))
  } catch {
    return []
  }
}

export function isSingleplayerWorld(world: SingleplayerWorld): boolean {
  return world.type === undefined || world.type === 'singleplayer'
}

export function sortWorlds(worlds: SingleplayerWorld[]) {
  worlds.sort((left, right) => {
    const a = left.last_played ? new Date(left.last_played).getTime() : 0
    const b = right.last_played ? new Date(right.last_played).getTime() : 0
    return b - a || left.name.localeCompare(right.name, 'zh-CN')
  })
  return worlds
}
