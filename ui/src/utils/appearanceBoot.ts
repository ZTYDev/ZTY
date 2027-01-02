/**
 * 启动阶段的外观引导。
 *
 * 首屏（第一次打开启动器的选布局页、引导流程、加载屏）还没有挂载任何布局外壳,
 * 以前只有外壳会读 localStorage 里的 zty-theme, 于是深色主题在首屏永远表现为浅色。
 * 这里在 mount 之前就把判定结果写到 <html>, 同时把「是否设置了自定义背景」也标出来,
 * 供全局样式决定用渐变底还是纯色底。
 */

const THEME_KEY = 'zty-theme'
const PERSONALIZATION_KEY = 'zty-personalization'
const CUSTOM_BG_CLASS = 'has-custom-bg'

type ThemePreference = 'light' | 'dark' | 'system'

function readThemePreference(): ThemePreference {
  try {
    const saved = localStorage.getItem(THEME_KEY)
    if (saved === 'light' || saved === 'dark' || saved === 'system') return saved
  } catch {
    // 隐私模式下读不到存储, 跟随系统
  }
  return 'system'
}

function systemPrefersDark(): boolean {
  try {
    return window.matchMedia('(prefers-color-scheme: dark)').matches
  } catch {
    return false
  }
}

function readBackgroundValue(): string {
  try {
    const saved = localStorage.getItem(PERSONALIZATION_KEY)
    if (!saved) return ''
    const parsed = JSON.parse(saved)
    const value = typeof parsed?.bgImage === 'string' ? parsed.bgImage : ''
    return value
  } catch {
    return ''
  }
}

/** 把明暗判定写到 <html> 的 dark 类, 三套外壳与首屏页面共用这一个结果 */
export function applyThemeClass() {
  const theme = readThemePreference()
  const dark = theme === 'dark' || (theme === 'system' && systemPrefersDark())
  document.documentElement.classList.toggle('dark', dark)
}

/** 标记是否设置了自定义背景图/视频: 有背景走纯色底, 没背景走竖向渐变 */
export function applyBackgroundClass(bgValue?: string) {
  const value = bgValue ?? readBackgroundValue()
  const hasCustomBg = !!value && value !== 'bg-none'
  document.documentElement.classList.toggle(CUSTOM_BG_CLASS, hasCustomBg)
}

export function isDarkThemeActive(): boolean {
  return document.documentElement.classList.contains('dark')
}

/** 挂载前调用一次, 让首屏直接拿到正确的底色 */
export function initAppearance() {
  applyThemeClass()
  applyBackgroundClass()

  window.addEventListener('zty-theme-changed', applyThemeClass)
  window.addEventListener('diy-background-changed', () => applyBackgroundClass())

  try {
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
      if (readThemePreference() === 'system') applyThemeClass()
    })
  } catch {
    // 老内核没有 addEventListener, 系统主题变化时不做实时跟随
  }

  window.addEventListener('storage', (event) => {
    if (!event.key || event.key === THEME_KEY) applyThemeClass()
    if (!event.key || event.key === PERSONALIZATION_KEY) applyBackgroundClass()
  })
}
