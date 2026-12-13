import { invoke } from '@tauri-apps/api/core'

/**
 * 用启动器内置浏览器以独立窗口打开网页.
 *
 * 与系统浏览器 / 内嵌子视图不同, 这里会创建启动器自己的独立浏览窗口,
 * 既能保持和启动器一致的体验, 又不会挡住启动器页面.
 * 非 Tauri 环境 (纯浏览器调试) 回退到 window.open.
 */
export async function openInternalBrowser(url: string, title?: string): Promise<void> {
  if (!url) return
  if (!/^https?:\/\//i.test(url)) {
    window.open(url, '_blank')
    return
  }
  try {
    await invoke('open_internal_browser', { url, title: title ?? null })
  } catch (e) {
    console.warn('[browser] 内置浏览器打开失败, 回退系统浏览器:', e)
    window.open(url, '_blank')
  }
}