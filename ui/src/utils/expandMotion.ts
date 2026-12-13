import { nextTick } from 'vue'
import { startTransition } from 'motion-v'
import { pageTransitionSuppressed } from '@/utils/pageTransition'

/**
 * 卡片展开为详情的共享元素动画
 *
 * 实例库的版本卡片与模组搜索结果卡片共用同一套流程：
 * 只在「起点元素」和「终点元素」上手动挂 view-transition-name，
 * 其余卡片保持无名称，避免整屏卡片都被截成快照层盖在新页面上面。
 */

export interface SharedTransitionOptions {
  /** 起点元素（卡片 / 弹窗） */
  source: HTMLElement
  /** view-transition-name，新旧两侧必须一致 */
  name: string
  /** 触发状态更新的函数（路由跳转 / 打开关闭弹窗） */
  apply: () => unknown | Promise<unknown>
  /** 状态更新后返回终点元素 */
  resolveTarget: () => HTMLElement | null | undefined
  /** 过渡结束后的清理 */
  onDone?: () => void
}

/**
 * 固定名称：同一时刻只会有一个实例卡片 / 模组卡片参与过渡，
 * 用固定名便于在 CSS 里单独控制两类过渡的时长。
 */
export const INSTANCE_EXPAND_NAME = 'ax-expand-instance'
export const MOD_EXPAND_NAME = 'ax-expand-mod'

function supportsViewTransition(): boolean {
  return (
    typeof document !== 'undefined' &&
    typeof (document as Document & { startViewTransition?: unknown }).startViewTransition === 'function'
  )
}

/**
 * 在原生 View Transition 中把 source 展开/收拢到 target。
 * 更新期间暂时关闭布局的页面切换动画，结束后清理两侧名称。
 */
export function startSharedTransition(options: SharedTransitionOptions) {
  const { source, name, apply, resolveTarget, onDone } = options

  if (!supportsViewTransition()) {
    void apply()
    onDone?.()
    return
  }

  let targetEl: HTMLElement | null = null
  source.style.viewTransitionName = name
  pageTransitionSuppressed.value = true

  const finish = () => {
    source.style.viewTransitionName = ''
    if (targetEl) targetEl.style.viewTransitionName = ''
    pageTransitionSuppressed.value = false
    onDone?.()
  }

  try {
    const vt = startTransition(async () => {
      try {
        await apply()
        await nextTick()
      } finally {
        source.style.viewTransitionName = ''
      }
      targetEl = resolveTarget() ?? null
      if (targetEl) targetEl.style.viewTransitionName = name
      await nextTick()
    })

    if (vt) {
      void vt.finished.finally(finish)
    } else {
      finish()
    }
  } catch (error) {
    finish()
    throw error
  }
}
