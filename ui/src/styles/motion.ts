/**
 * 统一动效常量
 *
 * CSS 侧使用 styles/motion.css 的同名 token，JS 驱动的动画读取这里，
 * 避免两套数值打架。所有时长单位均为秒。
 */
export const EASE = {
  out: 'cubic-bezier(.16,1,.3,1)',
  in: 'cubic-bezier(.7,0,.84,0)',
  inOut: 'cubic-bezier(.65,0,.35,1)',
  spring: 'cubic-bezier(.34,1.56,.64,1)',
} as const

export const DUR = {
  micro: 0.1,
  fast: 0.16,
  base: 0.24,
  slow: 0.38,
  hero: 0.64,
} as const

/** 列表错峰步长（秒） */
export const STAGGER = 0.04

/** 读取「外观 → 界面切换动画」写入的全局缩放系数 */
export function readMotionScale(): number {
  if (typeof document === 'undefined') return 1
  const raw = getComputedStyle(document.documentElement).getPropertyValue('--motion-scale')
  const value = Number.parseFloat(raw)
  return Number.isFinite(value) ? value : 1
}

/** 系统是否开启「减少动态效果」 */
export function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || !window.matchMedia) return false
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches
}
