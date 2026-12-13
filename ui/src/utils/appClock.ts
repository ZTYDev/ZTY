import { computed, ref } from 'vue'

// 全局应用时钟: 正常读取电脑时间, 调试面板可临时覆盖.
const RESET_ON_REFRESH_KEY = 'zty-debug-reset-on-refresh'
const DEBUG_TIME_KEY = 'zty-debug-time'

function readResetOnRefresh(): boolean {
  if (typeof window === 'undefined') return true
  try {
    return localStorage.getItem(RESET_ON_REFRESH_KEY) !== '0'
  } catch {
    return true
  }
}

function readSavedDebugTime(): Date | null {
  if (typeof window === 'undefined') return null
  if (readResetOnRefresh()) return null
  try {
    const raw = sessionStorage.getItem(DEBUG_TIME_KEY)
    if (!raw) return null
    const date = new Date(raw)
    return Number.isNaN(date.getTime()) ? null : date
  } catch {
    return null
  }
}

const systemNow = ref(new Date())
// true: 刷新页面后恢复系统时间 (默认); false: 刷新后保留调试时间
const resetOnRefresh = ref(readResetOnRefresh())
const debugTime = ref<Date | null>(readSavedDebugTime())
let tickerStarted = false

function startTicker() {
  if (tickerStarted || typeof window === 'undefined') return
  tickerStarted = true
  // 每 30 秒同步一次系统时间, 跨天/跨节日时首页标题会自动更新
  window.setInterval(() => {
    systemNow.value = new Date()
  }, 30_000)
}

function persistDebugTime() {
  if (typeof window === 'undefined') return
  try {
    if (debugTime.value && !resetOnRefresh.value) {
      sessionStorage.setItem(DEBUG_TIME_KEY, debugTime.value.toISOString())
    } else {
      sessionStorage.removeItem(DEBUG_TIME_KEY)
    }
  } catch {
    // 浏览器禁用存储时忽略, 只保留当前会话内的调试时间
  }
}

export const appNow = computed(() => debugTime.value ?? systemNow.value)
export const systemTime = computed(() => systemNow.value)
export const activeDebugTime = computed(() => debugTime.value)

/** 设置调试时间, 非法日期返回 false */
export function setDebugTime(value: Date | string): boolean {
  const date = value instanceof Date ? value : new Date(value)
  if (Number.isNaN(date.getTime())) return false
  debugTime.value = date
  persistDebugTime()
  return true
}

/** 恢复为电脑系统时间 */
export function clearDebugTime() {
  debugTime.value = null
  persistDebugTime()
}

/** 设置"刷新不保留": 开启时刷新即恢复系统时间, 关闭时刷新仍保留调试时间 */
export function setResetOnRefresh(enabled: boolean) {
  resetOnRefresh.value = enabled
  if (typeof window !== 'undefined') {
    try {
      localStorage.setItem(RESET_ON_REFRESH_KEY, enabled ? '1' : '0')
    } catch {
      // 忽略存储失败
    }
  }
  persistDebugTime()
}

/** 转为 datetime-local 输入框使用的本地时间字符串 */
export function toDateTimeLocalValue(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`
}

export function useAppClock() {
  startTicker()
  return {
    now: appNow,
    systemNow: systemTime,
    override: activeDebugTime,
    resetOnRefresh,
    setDebugTime,
    clearDebugTime,
    setResetOnRefresh,
  }
}
