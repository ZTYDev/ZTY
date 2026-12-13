import type { Directive } from 'vue'

/**
 * 滑动胶囊: 列表/页签容器共用的「平滑标签」效果。
 * 选中项背景由一层独立滑块承担, top/height 分开过渡并错峰 120ms,
 * 切换时先拉伸再收缩, 形成粘稠的拉丝感而不是直接跳变。
 *
 * 既可以通过 `v-sliding-pill` 显式使用, 也可以由 utils/smoothTabs 自动增强。
 */
interface SlidingPillState {
  update: (animate?: boolean) => void
  observer: ResizeObserver | null
  mutation: MutationObserver | null
  onClick: () => void
}

const states = new WeakMap<HTMLElement, SlidingPillState>()

export function enhanceSlidingPill(el: HTMLElement) {
  if (states.has(el) || el.classList.contains('has-sliding-pill')) return
  el.classList.add('has-sliding-pill')

  // 纵向容器用圆角矩形滑块, 不跟随横向胶囊的 999px 圆角
  if (getComputedStyle(el).flexDirection === 'column') {
    el.classList.add('vertical')
  }

  const pill = document.createElement('span')
  pill.className = 'sliding-pill'
  pill.setAttribute('aria-hidden', 'true')
  el.appendChild(pill)

  let ready = false
  let lastTop = 0

  const update = (animate = true) => {
    requestAnimationFrame(() => {
      const children = Array.from(el.children).filter(
        (node): node is HTMLElement =>
          node instanceof HTMLElement && !node.classList.contains('sliding-pill')
      )
      const active = children.find((child) => child.classList.contains('active'))
      if (!active) {
        pill.style.opacity = '0'
        return
      }

      const top = active.offsetTop
      const height = active.offsetHeight
      const left = active.offsetLeft
      const width = active.offsetWidth

      if (animate && ready) {
        const movingDown = top > lastTop
        pill.style.setProperty('--top-delay', movingDown ? 'var(--dur-fast)' : '0ms')
        pill.style.setProperty('--height-delay', movingDown ? '0ms' : 'var(--dur-fast)')
      }

      pill.style.top = `${top}px`
      pill.style.height = `${height}px`
      pill.style.left = `${left}px`
      pill.style.width = `${width}px`
      pill.style.opacity = '1'
      lastTop = top

      if (!ready) {
        requestAnimationFrame(() => {
          ready = true
          pill.classList.add('ready')
        })
      }
    })
  }

  const onClick = () => {
    window.setTimeout(() => update(true), 0)
  }
  el.addEventListener('click', onClick)

  const observer =
    typeof ResizeObserver !== 'undefined' ? new ResizeObserver(() => update(false)) : null
  observer?.observe(el)

  // 监听子节点 class 变化: 页签的 active 由 Vue 切换, 不一定触发容器自身的指令更新
  const mutation = new MutationObserver(() => update(true))
  mutation.observe(el, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ['class'],
  })

  states.set(el, { update, observer, mutation, onClick })
  update(false)
}

export const vSlidingPill: Directive<HTMLElement> = {
  mounted(el) {
    enhanceSlidingPill(el)
  },
  updated(el) {
    states.get(el)?.update(true)
  },
  unmounted(el) {
    const state = states.get(el)
    if (!state) return
    state.observer?.disconnect()
    state.mutation?.disconnect()
    el.removeEventListener('click', state.onClick)
    states.delete(el)
  }
}
