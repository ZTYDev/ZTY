import { ref } from 'vue'

// 首页布局形态: 标准 (信息面板) / 极简 (单个启动台)
export type HomeLayoutMode = 'standard' | 'minimal'

const STORAGE_KEY = 'zty-home-layout'

function readLayout(): HomeLayoutMode {
  if (typeof window === 'undefined') return 'standard'
  try {
    return localStorage.getItem(STORAGE_KEY) === 'minimal' ? 'minimal' : 'standard'
  } catch {
    return 'standard'
  }
}

// 模块级单例, 设置页 / 引导页 / 首页共享同一份状态
const layout = ref<HomeLayoutMode>(readLayout())

export const homeLayout = layout

export function setHomeLayout(value: HomeLayoutMode) {
  layout.value = value
  try {
    localStorage.setItem(STORAGE_KEY, value)
  } catch {
    // 忽略隐私模式下的存储失败
  }
  window.dispatchEvent(new CustomEvent('zty-home-layout-changed', { detail: value }))
}

export function useHomeLayout() {
  return {
    homeLayout: layout,
    setHomeLayout
  }
}
