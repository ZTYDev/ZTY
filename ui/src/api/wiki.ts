import { invoke } from '@tauri-apps/api/core'

/** 内置 Wiki 视图相对主窗口客户区的矩形 (逻辑像素) */
export interface WikiBounds {
  x: number
  y: number
  width: number
  height: number
}

/** 打开 / 显示内置 Wiki 视图, 同时上报内容区矩形 */
export function openWikiBrowser(bounds: WikiBounds) {
  return invoke('wiki_browser_open', {
    x: bounds.x,
    y: bounds.y,
    width: bounds.width,
    height: bounds.height
  })
}

/** 窗口或布局变化时同步内容区矩形 */
export function updateWikiBrowserBounds(bounds: WikiBounds) {
  return invoke('wiki_browser_set_bounds', {
    x: bounds.x,
    y: bounds.y,
    width: bounds.width,
    height: bounds.height
  })
}

/** 兜底显示 (页面加载事件迟迟未触发时使用) */
export function showWikiBrowser() {
  return invoke('wiki_browser_show')
}

/** 离开 Wiki 页面时隐藏内置视图 */
export function hideWikiBrowser() {
  return invoke('wiki_browser_hide')
}

/** 离开 Wiki 页面时销毁内置视图 (彻底移除原生控件, 避免挡住其它页面点击) */
export function closeWikiBrowser() {
  return invoke('wiki_browser_close')
}

export function reloadWikiBrowser() {
  return invoke('wiki_browser_reload')
}

export function goWikiBrowserHome() {
  return invoke('wiki_browser_home')
}
