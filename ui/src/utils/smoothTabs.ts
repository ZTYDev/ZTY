import { enhanceSlidingPill } from '@/directives/slidingPill'

/**
 * 全局「平滑标签」增强
 *
 * 三套布局（美西螈 / ZTY / PCL）的导航标签与各页面标签栏统一挂上滑动胶囊。
 * 用 MutationObserver 监听路由切换后新增的容器，无需在每个页面单独加指令。
 */
const TAB_SELECTOR = [
  // 美西螈页面标签
  '.ax-tabs',
  // 版本创建 / 升级的加载器选项
  '.loader-pills',
  '.upgrade-loader-pills',
  // 通用页签（模组、联机、帮助、资源包、版本编辑、账号头像模式）
  '.tabs',
  '.mode-tabs',
  '.help-tabs',
  '.pack-tabs',
  '.edit-tabs',
  '.avatar-mode-tabs',
  // 设置侧栏 / 关于侧栏
  '.tab-nav',
  '.about-sidebar',
  // ZTY 顶部主导航
  '.nav-center',
  // PCL 顶部胶囊、左侧分类、分段控件
  '.pcl-title-nav',
  '.pcl-subnav',
  '.pcl-segmented',
].join(',')

function enhanceWithin(root: ParentNode) {
  if (root instanceof Element) {
    if (root.matches(TAB_SELECTOR)) enhanceSlidingPill(root as HTMLElement)
    root.querySelectorAll<HTMLElement>(TAB_SELECTOR).forEach(enhanceSlidingPill)
    return
  }
  root.querySelectorAll<HTMLElement>(TAB_SELECTOR).forEach(enhanceSlidingPill)
}

let observer: MutationObserver | null = null

export function initSmoothTabs() {
  if (typeof document === 'undefined' || observer) return

  enhanceWithin(document)

  observer = new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      mutation.addedNodes.forEach((node) => {
        if (node instanceof Element) enhanceWithin(node)
      })
    }
  })
  observer.observe(document.body, { childList: true, subtree: true })
}
