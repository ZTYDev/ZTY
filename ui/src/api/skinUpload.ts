import { invoke } from '@tauri-apps/api/core'

/** 把本地皮肤上传到正版账号 (Mojang 官方) */
export async function msaUploadSkin(
  uuid: string,
  fileName: string,
  slim: boolean
): Promise<void> {
  return await invoke('msa_upload_skin', { uuid, fileName, slim })
}

/** 把本地皮肤上传到皮肤站 (Blessing Skin 标准接口) */
export async function yggdrasilUploadSkin(
  serverUrl: string,
  uuid: string,
  fileName: string,
  slim: boolean
): Promise<void> {
  return await invoke('yggdrasil_upload_skin', { serverUrl, uuid, fileName, slim })
}

/** 下载远程皮肤图片并转为 data URL (3D 预览用, 规避跨域限制) */
export async function fetchRemoteSkinDataUrl(url: string): Promise<string> {
  return await invoke('fetch_remote_skin_data_url', { url })
}

/**
 * 获取玩家当前皮肤 (多源回退: session server → 账号皮肤地址 → Minotar CDN)
 * 返回 skin PNG 的 data URL
 */
export async function fetchPlayerSkinDataUrl(options: {
  uuid?: string | null
  username?: string | null
  skinUrl?: string | null
}): Promise<string> {
  return await invoke('fetch_player_skin_data_url', {
    uuid: options.uuid || null,
    username: options.username || null,
    skinUrl: options.skinUrl || null
  })
}