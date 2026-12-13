import { onUnmounted } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

/**
 * Bug F-04/F-05 修复: 统一的 Tauri 事件监听 composable.
 * 自动在组件卸载时清理监听器, 避免内存泄漏和竞态条件.
 *
 * Bug NF-01 修复(方案B): 引入 per-listener 的 isCleanedUp 标志位,
 * 解决"组件在 `await listen()` resolve 之前卸载, 导致监听器永久泄漏"的竞态.
 * 之前的实现仅在 Promise resolve 后才将 unlisten 推入数组, 若组件在 resolve
 * 之前卸载, onUnmounted 看到空数组, 后续 resolve 的 unlisten 永远不会被调用.
 *
 * 现在采用与 `api/index.ts` 的 `safeListen` 一致的标志位模式:
 * - 注册时立即创建 state { unlisten, isCleanedUp }
 * - Promise resolve 后检查 isCleanedUp: 若已清理则立即调用 unlisten
 * - onUnmounted 设置 isCleanedUp=true 并调用已知的 unlisten
 */
export function useTauriEvent() {
  // 每个监听器对应一个 state, 持有 unlisten 函数和清理标志
  const states: Array<{
    unlisten: UnlistenFn | null
    isCleanedUp: boolean
  }> = []

  async function listenEvent<T>(
    event: string,
    handler: (payload: T) => void
  ): Promise<void> {
    // 为本次注册创建独立 state, 立即推入数组 (无论 Promise 是否 resolve, onUnmounted
    // 都能看到这个 state 并设置 isCleanedUp=true, 从而让后续 resolve 的 .then 知道
    // 应该立即调用 unlisten)
    const state = { unlisten: null as UnlistenFn | null, isCleanedUp: false }
    states.push(state)

    try {
      const unlisten = await listen<T>(event, (e) => handler(e.payload))
      // Bug NF-01 修复(方案B): resolve 后检查组件是否已卸载
      if (state.isCleanedUp) {
        // 组件已卸载, 立即调用 unlisten 避免泄漏
        try {
          unlisten()
        } catch (err) {
          console.error(`[useTauriEvent] cleanup-after-unmount failed for ${event}:`, err)
        }
      } else {
        state.unlisten = unlisten
      }
    } catch (err) {
      console.error(`[useTauriEvent] Failed to listen to ${event}:`, err)
    }
  }

  onUnmounted(() => {
    // Bug NF-01 修复(方案B): 设置 isCleanedUp=true, 让任何尚未 resolve 的
    // listen() 在 .then 中立即调用 unlisten; 已 resolve 的直接调用 unlisten.
    for (const state of states) {
      state.isCleanedUp = true
      if (state.unlisten) {
        try {
          state.unlisten()
        } catch (err) {
          console.error('[useTauriEvent] cleanup on unmount failed:', err)
        }
        state.unlisten = null
      }
    }
  })

  return { listenEvent }
}
