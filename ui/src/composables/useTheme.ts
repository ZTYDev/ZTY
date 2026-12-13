import { ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'

// Bug F-07 修复(方案B): 后端为唯一真相源, 移除 localStorage 主题存储
// 全局 useTheme composable 统一管理主题状态

type Theme = 'light' | 'dark' | 'system'

const currentTheme = ref<Theme>('system')
let initialized = false
// Bug NF-02 修复(方案B): 跟踪"用户是否已手动设置主题"标志, 防止异步加载的旧值覆盖用户选择.
// 例如: 用户在 loadThemeFromBackend 的 promise resolve 前调用 setTheme('dark'),
// 旧实现会用后端旧值 'system' 覆盖 'dark', 导致主题回退闪烁.
// 现在 load resolve 时先检查 userHasSetTheme, 若用户已设置则不覆盖.
let userHasSetTheme = false

async function loadThemeFromBackend(): Promise<Theme> {
  try {
    const config = await invoke<{ ui?: { theme?: Theme } }>('get_config')
    return config?.ui?.theme ?? 'system'
  } catch {
    return 'system'
  }
}

async function saveThemeToBackend(theme: Theme): Promise<void> {
  try {
    await invoke('update_ui_config', { config: { theme } })
  } catch (err) {
    console.error('[useTheme] Failed to save theme to backend:', err)
  }
}

function applyThemeToDom(theme: Theme): void {
  const root = document.documentElement
  if (theme === 'dark') {
    root.classList.add('dark')
  } else if (theme === 'light') {
    root.classList.remove('dark')
  } else {
    // system - check prefers-color-scheme
    const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches
    if (prefersDark) root.classList.add('dark')
    else root.classList.remove('dark')
  }
}

// UI-13 修复: 提供重置模块级状态的函数, 供测试环境或多 Vue 应用实例场景调用
// 旧代码的 initialized / userHasSetTheme 模块级变量不会在模块重新加载前重置,
// 导致第二次 useTheme() 不会重新加载主题, 测试环境或 HMR 后状态不正确.
// 使用方法: 在测试 beforeEach 或多实例切换时调用 resetThemeState()
export function resetThemeState() {
  initialized = false
  userHasSetTheme = false
  currentTheme.value = 'system'
}

export function useTheme() {
  if (!initialized) {
    initialized = true
    loadThemeFromBackend().then(t => {
      // Bug NF-02 修复(方案B): 仅当用户尚未手动设置主题时, 才用后端旧值覆盖默认 'system'
      if (!userHasSetTheme) {
        currentTheme.value = t
        applyThemeToDom(t)
      }
    })

    // Watch for theme changes and apply to DOM + persist to backend
    watch(currentTheme, (newTheme) => {
      applyThemeToDom(newTheme)
    })
  }

  const setTheme = async (theme: Theme) => {
    // Bug NF-02 修复(方案B): 标记用户已手动设置, 阻止后续异步加载覆盖
    userHasSetTheme = true
    currentTheme.value = theme
    await saveThemeToBackend(theme)
  }

  return {
    theme: currentTheme,
    setTheme,
    applyTheme: applyThemeToDom,
  }
}

export type { Theme }
