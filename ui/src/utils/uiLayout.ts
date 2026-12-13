import { ref, watch } from 'vue'
import { setUiLayout as persistUiLayout } from '@/api'

/**
 * 启动器整体布局:
 * - axolotl: 美西螈风格, 左侧竖向导航 + 右侧账号边栏
 * - zty: 经典顶部横向导航 + 整宽内容
 * - pcl: PCL 风格, 左侧分类栏 + 蓝色标题栏
 *
 * 真正的事实来源是后端 config.toml 的 `ui.layout`（通过 get_ui_layout / set_ui_layout 读写）,
 * localStorage 只作两层用途:
 * 1. 启动首帧缓存, 避免外壳先按默认布局渲染再闪一下;
 * 2. 浏览器环境（没有 Tauri）下的降级存储, 方便用 vite dev 调样式。
 */
export type UiLayoutMode = 'zty' | 'axolotl' | 'pcl'

/** 兼容旧命名 */
export type UiLayout = UiLayoutMode

export interface UiLayoutOption {
  value: UiLayoutMode
  label: string
  detail: string
}

export const UI_LAYOUT_OPTIONS: UiLayoutOption[] = [
  { value: 'zty', label: 'ZTY 布局', detail: '顶部横向导航，内容区整宽，沿用启动器原本的结构。' },
  { value: 'axolotl', label: '美西螈布局', detail: '左侧竖向导航、右侧账号边栏，当前默认界面。' },
  { value: 'pcl', label: 'PCL 布局', detail: '左侧分类栏与蓝色标题栏，紧凑的信息密度。' }
]

/** 布局标识的集合, 便于后端校验失败时快速判断 */
const STORAGE_KEY = 'zty-ui-layout'
const DEFAULT_LAYOUT: UiLayoutMode = 'axolotl'

/** 是否已经和后端同步过一次（避免每次路由跳转都去 invoke） */
let backendSynced = false

function isValid(value: unknown): value is UiLayoutMode {
  return value === 'zty' || value === 'axolotl' || value === 'pcl'
}

function readCache(): UiLayoutMode | null {
  if (typeof window === 'undefined') return null
  try {
    const saved = localStorage.getItem(STORAGE_KEY)
    if (isValid(saved)) return saved
  } catch {
    // 忽略存储失败
  }
  return null
}

function writeCache(value: UiLayoutMode) {
  if (typeof window === 'undefined') return
  try {
    localStorage.setItem(STORAGE_KEY, value)
  } catch {
    // 忽略存储失败
  }
}

function clearCache() {
  if (typeof window === 'undefined') return
  try {
    localStorage.removeItem(STORAGE_KEY)
  } catch {
    // 忽略存储失败
  }
}

/** 响应式当前布局, 供界面即时预览使用 */
export const uiLayout = ref<UiLayoutMode>(readCache() ?? DEFAULT_LAYOUT)

/** 后端是否已返回过布局（用于区分「用户真的没选过」和「还没读到」） */
export const uiLayoutLoaded = ref(false)

/** 当前布局 (非响应式读取, 用于路由外壳挑选等场景) */
export function currentUiLayout(): UiLayoutMode {
  return uiLayout.value
}

/**
 * 用户是否已经主动选择过布局。
 *
 * 判定同时看后端同步结果与本地缓存: 后端还没读到时不急着弹选择页,
 * 否则每次冷启动都会先闪一下「选择布局」。
 */
export function hasChosenUiLayout(): boolean {
  if (uiLayoutLoaded.value) return true
  return readCache() !== null
}

/** 只改前端状态（不写后端）, 供后端推送变更时使用 */
export function applyUiLayout(value: UiLayoutMode) {
  if (!isValid(value)) return
  if (uiLayout.value === value) {
    writeCache(value)
    return
  }
  uiLayout.value = value
  writeCache(value)
}

/**
 * 设置布局: 立即生效 + 写入缓存 + 异步落库。
 *
 * 落库失败（浏览器环境 / 后端校验拒绝）时只保留本地缓存,
 * 不阻塞界面切换, 但会在控制台留下原因便于排查。
 */
export async function setUiLayout(value: UiLayoutMode): Promise<boolean> {
  if (!isValid(value)) return false
  applyUiLayout(value)
  try {
    const saved = await persistUiLayout(value)
    if (saved && isValid(saved)) applyUiLayout(saved)
    return true
  } catch (e) {
    console.warn('[uiLayout] 保存布局到后端失败, 已仅写入本地缓存:', e)
    return false
  }
}

/** 从后端读取布局并应用（启动时调用一次） */
export async function syncUiLayoutFromBackend(): Promise<UiLayoutMode | null> {
  try {
    const remote = await loadRemoteLayout()
    backendSynced = true
    if (remote) {
      applyUiLayout(remote)
      uiLayoutLoaded.value = true
      return remote
    }
    // 后端明确返回「没设置过」: 沿用本地缓存, 让老用户从 localStorage 平滑迁移
    const cached = readCache()
    uiLayoutLoaded.value = cached !== null
    return cached
  } catch (e) {
    console.warn('[uiLayout] 读取后端布局失败, 使用本地缓存:', e)
    return readCache()
  }
}

/** 是否已经和后端同步过布局 */
export function isUiLayoutSynced(): boolean {
  return backendSynced
}

/**
 * 重置到「未选择」状态。
 *
 * 恢复默认设置（后端 config 被 reset）后调用, 让用户重新选一次布局,
 * 否则会残留上一个布局的缓存。
 */
export function resetUiLayout() {
  clearCache()
  backendSynced = false
  uiLayoutLoaded.value = false
  uiLayout.value = DEFAULT_LAYOUT
}

/** 监听外部（其它窗口 / 后端事件）推送的布局变更 */
export function watchUiLayoutEvent(onChange: (value: UiLayoutMode) => void) {
  if (typeof window === 'undefined') return () => {}
  const handler = (event: Event) => {
    const detail = (event as CustomEvent).detail
    if (isValid(detail)) onChange(detail)
  }
  window.addEventListener('zty-ui-layout:remote', handler)
  return () => window.removeEventListener('zty-ui-layout:remote', handler)
}

/** 供其它窗口或后端事件转发使用 */
export function broadcastUiLayout(value: UiLayoutMode) {
  if (typeof window === 'undefined') return
  window.dispatchEvent(new CustomEvent('zty-ui-layout:remote', { detail: value }))
}

// 布局变化时同步 <html data-ui-layout>, 便于全局样式按布局分支
if (typeof document !== 'undefined') {
  const syncAttr = (value: UiLayoutMode) => {
    document.documentElement.dataset.uiLayout = value
  }
  syncAttr(uiLayout.value)
  watch(uiLayout, syncAttr)
}

// api 层在浏览器环境会直接返回本地值, 这里延迟 import 避免循环依赖
async function loadRemoteLayout(): Promise<UiLayoutMode | null> {
  const api = await import('@/api')
  const value = await api.getUiLayout()
  return isValid(value) ? (value as UiLayoutMode) : null
}
