import { invoke } from '@tauri-apps/api/core'

/** 后端返回的蓝图数据 */
export interface BlueprintData {
  name: string
  format: string
  size: [number, number, number]
  offset: [number, number, number]
  total_blocks: number
  block_count: number
  palette: string[]
  /** base64(u32 LE): 每 4 个 u32 为一个方块 (x, y, z, paletteIndex) */
  blocks_base64: string
  truncated: boolean
}

export async function openBlueprint(path: string): Promise<BlueprintData> {
  return await invoke('open_blueprint', { path })
}

/**
 * 从版本 JAR 中读取真实方块纹理
 * @returns 方块名 -> PNG data URL
 */
export async function readBlockTextures(
  versionId: string,
  blocks: string[]
): Promise<Record<string, string>> {
  return await invoke('read_block_textures', { versionId, blocks })
}
