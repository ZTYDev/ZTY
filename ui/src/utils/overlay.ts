import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'

// 悬浮工具箱开关偏好 (所有用户均可使用)
const STORAGE_KEY = 'zty-overlay-enabled'

function readPreference(): boolean {
  if (typeof window === 'undefined') return false
  try {
    return localStorage.getItem(STORAGE_KEY) === '1'
  } catch {
    return false
  }
}

export const overlayEnabled = ref(readPreference())

function persist(value: boolean) {
  try {
    localStorage.setItem(STORAGE_KEY, value ? '1' : '0')
  } catch {
    // 忽略存储失败
  }
}

/** 只同步后端状态, 不修改本地偏好 */
export async function applyOverlayEnabled(enabled: boolean): Promise<void> {
  try {
    await invoke('overlay_set_enabled', { enabled })
  } catch (e) {
    console.warn('设置悬浮工具箱状态失败:', e)
  }
}

/** 修改用户的悬浮工具箱偏好并立即生效 */
export async function setOverlayEnabled(enabled: boolean): Promise<void> {
  overlayEnabled.value = enabled
  persist(enabled)
  await applyOverlayEnabled(enabled)
}

/** 立即显示 / 隐藏悬浮窗 (不改变偏好) */
export async function showOverlayNow(): Promise<void> {
  try {
    await invoke('overlay_show')
  } catch (e) {
    console.warn('显示悬浮窗失败:', e)
  }
}

export async function hideOverlayNow(): Promise<void> {
  try {
    await invoke('overlay_hide')
  } catch (e) {
    console.warn('隐藏悬浮窗失败:', e)
  }
}
