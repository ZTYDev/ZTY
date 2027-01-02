import { watch, ref, onMounted } from 'vue'
import { applyBackgroundClass } from '@/utils/appearanceBoot'

// DIY效果类型
interface DiyEffects {
  bgImage: string
  sakuraEnabled: boolean
  blurPause: boolean
  sakuraCount: number
  petalColor: string
  petalStyle: string
  themeColor: string
  blurRadius: number
  windowOpacity: number
  contentSurfaceOpacity: number
  cardOpacity: number
  modalSurfaceOpacity: number
  windowRadius: number
}

// 默认设置
const defaultDiyEffects: DiyEffects = {
  bgImage: 'bg-none',
  sakuraEnabled: false,
  blurPause: true,
  sakuraCount: 15,
  petalColor: '#ffb3c6',
  petalStyle: 'sakura',
  themeColor: 'default',
  blurRadius: 1,
  windowOpacity: 100,
  contentSurfaceOpacity: 55,
  cardOpacity: 100,
  modalSurfaceOpacity: 100,
  windowRadius: 12
}

// 主题定义
const themes: Record<string, any> = {
  pink: { h: '#ff6b8a', l: '#fff0f3', m: '#ffd6e0', d: '#ffb3c6', s: '#e84574', bg: 'rgba(255,240,243,0.92)', grad: 'linear-gradient(135deg,#ff8fab,#ff6b8a,#e84574)' },
  blue: { h: '#6ba3ff', l: '#f0f5ff', m: '#d0e0ff', d: '#a0c4ff', s: '#3b7ddd', bg: 'rgba(240,245,255,0.92)', grad: 'linear-gradient(135deg,#a0c4ff,#6ba3ff,#3b7ddd)' },
  purple: { h: '#a06bff', l: '#f5f0ff', m: '#ddd0ff', d: '#c4a0ff', s: '#7b45e8', bg: 'rgba(245,240,255,0.92)', grad: 'linear-gradient(135deg,#c4a0ff,#a06bff,#7b45e8)' },
  green: { h: '#6bcf7f', l: '#f0fff3', m: '#d0ffd6', d: '#a0e8b3', s: '#45b85a', bg: 'rgba(240,255,243,0.92)', grad: 'linear-gradient(135deg,#a0e8b3,#6bcf7f,#45b85a)' },
  orange: { h: '#ffa06b', l: '#fff5f0', m: '#ffe0d0', d: '#ffc4a0', s: '#e87445', bg: 'rgba(255,245,240,0.92)', grad: 'linear-gradient(135deg,#ffc4a0,#ffa06b,#e87445)' }
}

// ===== 模块级单例状态 =====
// 所有组件共享同一个实例
const effects = ref<DiyEffects>({ ...defaultDiyEffects })
let _initialized = false

// 可读性兜底: 内容表面/卡片/弹窗透明度过低会让深色文字直接叠在明亮壁纸上,
// 导致整页不可读. 这里设置安全下限, 同时同步到设置页滑杆的最小值.
export const MIN_CONTENT_SURFACE_OPACITY = 55
export const MIN_CARD_SURFACE_OPACITY = 85
export const MIN_MODAL_SURFACE_OPACITY = 90

function clampPercent(value: number, min: number): number {
  const n = Number.isFinite(value) ? value : min
  return Math.min(100, Math.max(min, n))
}

/** 归一化持久化设置: 旧配置可能把透明度调到不可读, 加载时抬回安全下限 */
function normalizeEffectSettings(value: DiyEffects): DiyEffects {
  return {
    ...value,
    contentSurfaceOpacity: clampPercent(value.contentSurfaceOpacity, MIN_CONTENT_SURFACE_OPACITY),
    cardOpacity: clampPercent(value.cardOpacity, MIN_CARD_SURFACE_OPACITY),
    modalSurfaceOpacity: clampPercent(value.modalSurfaceOpacity, MIN_MODAL_SURFACE_OPACITY)
  }
}

// 应用效果
function applyEffects() {
  const root = document.documentElement

  const contentSurfaceOpacity = clampPercent(effects.value.contentSurfaceOpacity, MIN_CONTENT_SURFACE_OPACITY)
  const cardSurfaceOpacity = clampPercent(effects.value.cardOpacity, MIN_CARD_SURFACE_OPACITY)
  const modalSurfaceOpacity = clampPercent(effects.value.modalSurfaceOpacity, MIN_MODAL_SURFACE_OPACITY)
  
  // 应用CSS变量（始终应用，默认值不改变原有外观）
  root.style.setProperty('--window-opacity', (effects.value.windowOpacity / 100).toString())
  root.style.setProperty('--window-radius', `${effects.value.windowRadius}px`)
  root.style.setProperty('--blur-radius', `${effects.value.blurRadius}px`)
  root.style.setProperty('--content-surface-opacity', (contentSurfaceOpacity / 100).toString())
  root.style.setProperty('--card-surface-opacity', (cardSurfaceOpacity / 100).toString())
  root.style.setProperty('--modal-surface-opacity', (modalSurfaceOpacity / 100).toString())
  
  // 窗口圆角按比例驱动界面圆角令牌: 以 12px 为基准, 保持默认外观等于 8/12/14
  const wr = effects.value.windowRadius
  const scaleRadius = (base: number, max: number) =>
    Math.max(0, Math.min(max, Math.round((base * wr) / 12)))
  root.style.setProperty('--radius', `${wr}px`)
  root.style.setProperty('--radius-sm', `${scaleRadius(8, 18)}px`)
  root.style.setProperty('--radius-md', `${scaleRadius(12, 26)}px`)
  root.style.setProperty('--radius-lg', `${Math.min(Math.round(wr * 1.3), 40)}px`)
  root.style.setProperty('--radius-xl', `${scaleRadius(20, 44)}px`)
  root.style.setProperty('--ctl-radius', `${scaleRadius(8, 24)}px`)
  root.style.setProperty('--card-radius', `${scaleRadius(16, 30)}px`)
  root.style.setProperty('--panel-radius', `${scaleRadius(20, 34)}px`)
  
  // 应用主题色（只在选择非默认主题时）
  const themeName = effects.value.themeColor
  if (themeName && themeName !== 'default') {
    const theme = themes[themeName] || themes.pink
    
    root.style.setProperty('--pink-100', theme.l)
    root.style.setProperty('--pink-200', theme.m)
    root.style.setProperty('--pink-300', theme.d)
    root.style.setProperty('--pink-400', theme.h)
    root.style.setProperty('--pink-500', theme.h)
    root.style.setProperty('--pink-600', theme.s)
    root.style.setProperty('--pink-700', theme.s)
    root.style.setProperty('--rose-gradient', theme.grad)
    
    // 也设置 ZTY 的 CSS 变量使主题色实际生效
    root.style.setProperty('--accent', theme.h)
    root.style.setProperty('--accent-hover', theme.s)
    root.style.setProperty('--accent-glow', `${theme.h}40`)
    root.style.setProperty('--primary', theme.h)
    root.style.setProperty('--primary-dark', theme.s)
    root.style.setProperty('--accent-rgb', hexToRgb(theme.h))
  } else {
    // 恢复默认
    root.style.removeProperty('--pink-100')
    root.style.removeProperty('--pink-200')
    root.style.removeProperty('--pink-300')
    root.style.removeProperty('--pink-400')
    root.style.removeProperty('--pink-500')
    root.style.removeProperty('--pink-600')
    root.style.removeProperty('--pink-700')
    root.style.removeProperty('--rose-gradient')
    root.style.removeProperty('--accent')
    root.style.removeProperty('--accent-hover')
    root.style.removeProperty('--accent-glow')
    root.style.removeProperty('--primary')
    root.style.removeProperty('--primary-dark')
    root.style.removeProperty('--accent-rgb')
  }
  
  // 应用背景模糊
  applyBackgroundBlur()
  
  // 触发背景图片更新事件
  const bgValue = effects.value.bgImage
  let bgUrl = ''
  if (bgValue === 'custom') {
    // 自定义背景: 尝试从 localStorage 读取 base64 数据
    try {
      const saved = localStorage.getItem('zty-custom-bg')
      if (saved) bgUrl = saved
    } catch {}
  } else if (bgValue && bgValue !== 'bg-none' && bgValue !== 'custom-video') {
    bgUrl = `/assets/${bgValue}.webp`
  }
  window.dispatchEvent(new CustomEvent('diy-background-changed', { 
    detail: { bgImage: bgUrl, bgValue } 
  }))

  // 有背景图/视频时底色退回纯色, 没背景时用竖向渐变
  applyBackgroundClass(bgValue)
  
  // 触发樱花效果更新事件
  window.dispatchEvent(new CustomEvent('diy-sakura-changed', { 
    detail: { 
      enabled: effects.value.sakuraEnabled,
      count: effects.value.sakuraCount,
      color: effects.value.petalColor,
      style: effects.value.petalStyle,
      blurPause: effects.value.blurPause
    } 
  }))
}

// 十六进制转RGB
function hexToRgb(hex: string): string {
  const raw = String(hex || '').replace('#', '').trim()
  if (raw.length !== 6) return '26, 26, 26'
  const num = parseInt(raw, 16)
  return `${(num >> 16) & 255}, ${(num >> 8) & 255}, ${num & 255}`
}

// 应用背景模糊效果 + 全局界面调整样式
function applyBackgroundBlur() {
  const styleId = 'diy-background-blur'
  let style = document.getElementById(styleId) as HTMLStyleElement | null
  
  if (!style) {
    style = document.createElement('style')
    style.id = styleId
    document.head.appendChild(style)
  }
  
  const blurRadius = effects.value.blurRadius
  const modalOpacity = clampPercent(effects.value.modalSurfaceOpacity, MIN_MODAL_SURFACE_OPACITY) / 100
  const cardOpacity = clampPercent(effects.value.cardOpacity, MIN_CARD_SURFACE_OPACITY) / 100
  // 遮罩至少保留 45% 暗度, 避免弹窗与背景页面控件"双重曝光"
  const overlayAlpha = Math.max(modalOpacity * 0.5, 0.45)

  style.textContent = `
    .diy-blur-background {
      backdrop-filter: blur(${blurRadius}px);
      -webkit-backdrop-filter: blur(${blurRadius}px);
    }
    .glass-effect {
      backdrop-filter: blur(${blurRadius * 2}px) saturate(180%);
      -webkit-backdrop-filter: blur(${blurRadius * 2}px) saturate(180%);
    }
    /* 弹窗背景透明度 */
    .modal-overlay,
    .shortcut-overlay,
    .modpack-overlay,
    .shot-preview-overlay {
      background: rgba(0,0,0,${overlayAlpha}) !important;
    }
    .java-choice-modal,
    .modal,
    .launch-progress-modal,
    .shortcut-card,
    .p-dialog {
      background: color-mix(in srgb, var(--bg-primary) ${modalOpacity * 100}%, transparent) !important;
    }
    /* 卡片/面板背景透明度（仅背景，文字保持不透明） */
    .card,
    .panel,
    .setting-card,
    .settings-card,
    .settings-sidebar,
    .status-card,
    .info-card,
    .node-card,
    .lan-section,
    .section,
    .stat-card,
    .stat-item,
    .version-card,
    .account-card,
    .mod-card,
    .search-result-card,
    .instance-bar,
    .download-progress-banner,
    .loader-mismatch-banner,
    .preset-menu,
    .pack-card,
    .shot-card,
    .server-card,
    .echo-card,
    .echo-composer,
    .help-card,
    .about-card,
    .about-sidebar,
    .ack-section,
    .tunnel-list,
    .server-list,
    .log-toolbar,
    .tool-section,
    .result-card,
    .track-list,
    .music-card,
    .installed-javas,
    .launch-result {
      background: color-mix(in srgb, var(--bg-primary) ${cardOpacity * 100}%, transparent) !important;
    }
  `
}

// 移除效果
// 移除背景模糊样式
export function removeBackgroundBlur() {
  const style = document.getElementById('diy-background-blur')
  if (style) {
    style.remove()
  }
}

// 加载设置
function loadSettings() {
  try {
    const savedEffects = localStorage.getItem('zty-personalization')
    if (savedEffects) {
      const parsed = JSON.parse(savedEffects)
      // 旧版本默认值 bg-1 没有对应资源, 归一为无背景
      if (parsed.bgImage === 'bg-1') parsed.bgImage = 'bg-none'
      effects.value = normalizeEffectSettings({ ...defaultDiyEffects, ...parsed })
    }
    applyEffects()
  } catch (error) {
    console.warn('加载DIY设置失败:', error)
  }
}

// 监听存储变化
function setupStorageListener() {
  const handleStorageChange = (event: StorageEvent) => {
    if (event.key === 'zty-personalization') {
      try {
        effects.value = normalizeEffectSettings({ ...defaultDiyEffects, ...JSON.parse(event.newValue || '{}') })
        applyEffects()
      } catch (error) {
        console.warn('解析DIY设置失败:', error)
      }
    }
  }
  
  window.addEventListener('storage', handleStorageChange)
  return () => window.removeEventListener('storage', handleStorageChange)
}

// 初始化（只执行一次）
function initOnce() {
  if (_initialized) return
  _initialized = true
  
  onMounted(() => {
    loadSettings()
    setupStorageListener()
  })
  
  watch(effects, () => {
    applyEffects()
  }, { deep: true })
}

// DIY效果管理器 (单例)
export function useDiyEffects() {
  initOnce()

  // 更新效果设置
  function updateEffects(newEffects: Partial<DiyEffects>) {
    effects.value = normalizeEffectSettings({ ...effects.value, ...newEffects })
    localStorage.setItem('zty-personalization', JSON.stringify(effects.value))
    applyEffects()
  }
  
  // 重置为默认设置
  function resetToDefaults() {
    effects.value = { ...defaultDiyEffects }
    localStorage.setItem('zty-personalization', JSON.stringify(effects.value))
    applyEffects()
  }
  
  return {
    effects,
    updateEffects,
    resetToDefaults,
    loadSettings,
    applyEffects
  }
}

// 导出 effects 供响应式绑定
export const diyEffects = {
  effects
}
