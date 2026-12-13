import { onMounted, onUnmounted, type Ref } from 'vue'
import { DUR, EASE, STAGGER, prefersReducedMotion, readMotionScale } from '@/styles/motion'

/**
 * 页面级动效编排
 *
 * 三套布局外壳（美西螈 / ZTY / PCL）共用：
 * - 路由切换后，页面分区与列表项按视觉权重错峰入场；
 * - 鼠标在卡片上移动时写入 --mx/--my，由 motion.css 画跟随高光。
 *
 * 全部效果只涉及 opacity / transform，不改布局；
 * 系统开启「减少动态效果」或「界面切换动画」关闭时自动跳过入场编排。
 */

/** 常见的列表 / 网格容器：命中后对其直接子元素做错峰 */
const LIST_SELECTOR = '[class*="grid"], [class*="list"], [class*="cards"]'

/** 需要鼠标跟随高光的可点击卡片 */
const GLOW_SELECTOR = [
  '.ax-instance-card',
  '.ax-account-card',
  '.mod-card',
  '.search-result-card',
  '.version-card',
  '.skin-card',
  '.layout-card',
  '.lab-card',
].join(',')

const ENTER_OFFSET = 16

export function usePageMotion(hostRef: Ref<HTMLElement | null | undefined>) {
  /** 已编排过的页面，避免异步数据刷新时反复播放入场 */
  const animatedPages = new WeakSet<Element>()
  /** 已入场的具体节点 */
  const animatedItems = new WeakSet<Element>()

  let observer: MutationObserver | null = null
  let lateTimer: number | null = null
  let hostEl: HTMLElement | null = null

  function canAnimate(): boolean {
    return readMotionScale() > 0 && !prefersReducedMotion()
  }

  function isAnimatable(el: Element): el is HTMLElement {
    if (!(el instanceof HTMLElement)) return false
    const tag = el.tagName
    if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'LINK') return false
    if (el.hasAttribute('data-motion-skip')) return false
    const style = getComputedStyle(el)
    if (style.display === 'none' || style.display === 'contents') return false
    // 固定定位元素（模态框、浮层）不参与位移编排，避免影响 fixed 参照
    if (style.position === 'fixed') return false
    // 已经有 CSS 关键帧动画的节点交给它自己
    if (style.animationName !== 'none') return false
    return true
  }

  function animateItems(items: Element[], baseStepMs: number, scale: number) {
    // 项目过多时压缩步长，避免末尾元素等待过久；整体入场控制在 600ms 内
    const step = items.length > 12 ? Math.min(baseStepMs, 480 / items.length) : baseStepMs
    let index = 0

    for (const el of items) {
      if (animatedItems.has(el) || !isAnimatable(el)) continue
      animatedItems.add(el)

      // 起始延迟上限 360ms，加上 240ms 入场，整体控制在 600ms 内
      const delay = Math.min(index * step, 360) * scale
      index += 1

      el.animate(
        [
          { opacity: 0, transform: `translate3d(0, ${ENTER_OFFSET}px, 0)` },
          { opacity: 1, transform: 'translate3d(0, 0, 0)' },
        ],
        {
          duration: DUR.base * 1000 * scale,
          delay,
          easing: EASE.out,
          // backwards：延迟期间保持起始态，结束后不残留样式
          fill: 'backwards',
        }
      )
    }
  }

  function animateLists(page: Element, scale: number) {
    page.querySelectorAll(LIST_SELECTOR).forEach((container) => {
      const items = Array.from(container.children)
      if (items.length < 3 || items.length > 60) return
      animateItems(items, STAGGER * 1000, scale)
    })
  }

  function animatePage(page: Element) {
    if (animatedPages.has(page)) return
    animatedPages.add(page)
    if (!canAnimate()) return

    const scale = readMotionScale()
    // 页面顶层分区按视觉权重依次入场
    animateItems(Array.from(page.children), 60, scale)
    animateLists(page, scale)

    // 部分页面首屏数据是异步加载的，稍后再补一次（WeakSet 保证不重复）
    if (lateTimer !== null) window.clearTimeout(lateTimer)
    lateTimer = window.setTimeout(() => {
      lateTimer = null
      if (!canAnimate()) return
      animateLists(page, readMotionScale())
    }, 420)
  }

  function handleAddedNode(node: Node) {
    if (!(node instanceof Element)) return
    if (node.classList.contains('page-layer')) {
      animatePage(node)
      return
    }
    node.querySelectorAll('.page-layer').forEach((page) => animatePage(page))
  }

  function handlePointerMove(event: PointerEvent) {
    const target = event.target as Element | null
    const card = target?.closest?.(GLOW_SELECTOR)
    if (!(card instanceof HTMLElement)) return

    if (!card.classList.contains('motion-glow')) {
      card.classList.add('motion-glow')
    }
    const rect = card.getBoundingClientRect()
    card.style.setProperty('--mx', `${event.clientX - rect.left}px`)
    card.style.setProperty('--my', `${event.clientY - rect.top}px`)
  }

  onMounted(() => {
    const host = hostRef.value
    if (!host) return
    hostEl = host

    host.querySelectorAll('.page-layer').forEach((page) => animatePage(page))
    host.addEventListener('pointermove', handlePointerMove, { passive: true })

    observer = new MutationObserver((mutations) => {
      for (const mutation of mutations) {
        mutation.addedNodes.forEach((node) => handleAddedNode(node))
      }
    })
    observer.observe(host, { childList: true, subtree: true })
  })

  onUnmounted(() => {
    observer?.disconnect()
    observer = null
    if (lateTimer !== null) {
      window.clearTimeout(lateTimer)
      lateTimer = null
    }
    hostEl?.removeEventListener('pointermove', handlePointerMove)
    hostEl = null
  })
}
