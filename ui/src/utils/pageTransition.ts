import { computed, ref, watch } from 'vue'

// 页面切换动画速度: 同时驱动页面过渡、导航滑块、树展开、页签胶囊与弹窗.
export type PageTransitionSpeed = 'off' | 'fast' | 'normal' | 'slow'

const STORAGE_KEY = 'zty-page-transition-speed'

const DURATIONS: Record<PageTransitionSpeed, number> = {
  off: 0,
  fast: 120,
  normal: 240,
  slow: 420,
}

// 以「标准 240ms」为 1, 统一缩放全部界面动效
const MOTION_SCALE: Record<PageTransitionSpeed, number> = {
  off: 0,
  fast: 0.5,
  normal: 1,
  slow: 1.75,
}

function readSpeed(): PageTransitionSpeed {
  if (typeof window === 'undefined') return 'normal'
  try {
    const saved = localStorage.getItem(STORAGE_KEY)
    if (saved === 'off' || saved === 'fast' || saved === 'normal' || saved === 'slow') {
      return saved
    }
  } catch {
    // 忽略存储失败
  }
  return 'normal'
}

const speed = ref<PageTransitionSpeed>(readSpeed())

export const pageTransitionSpeed = computed(() => speed.value)
export const pageTransitionDuration = computed(() => DURATIONS[speed.value])

/** 原生 View Transition（卡片展开为详情）期间临时关闭页面切换动画，避免旧页面残影混入快照 */
export const pageTransitionSuppressed = ref(false)

// 把速度系数写到根节点, 供 CSS 动效统一读取
function applyMotionScale(value: PageTransitionSpeed) {
  if (typeof document === 'undefined') return
  document.documentElement.style.setProperty('--motion-scale', String(MOTION_SCALE[value]))
}

applyMotionScale(speed.value)
watch(speed, applyMotionScale)

export function setPageTransitionSpeed(value: PageTransitionSpeed) {
  speed.value = value
  try {
    localStorage.setItem(STORAGE_KEY, value)
  } catch {
    // 忽略存储失败
  }
}

export function usePageTransition() {
  return {
    speed: pageTransitionSpeed,
    duration: pageTransitionDuration,
    setSpeed: setPageTransitionSpeed,
  }
}
