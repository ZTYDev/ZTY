import { ref, readonly, watch } from 'vue'

const PANEL_STATE_KEY = 'zty-ai-panel-state'

/** 从 localStorage 恢复面板状态 */
function loadPanelState(): { open: boolean; minimized: boolean } {
  try {
    const saved = localStorage.getItem(PANEL_STATE_KEY)
    if (saved) {
      const data = JSON.parse(saved)
      return {
        open: typeof data.open === 'boolean' ? data.open : false,
        minimized: typeof data.minimized === 'boolean' ? data.minimized : true
      }
    }
  } catch (e) {
    console.warn('恢复 AI 面板状态失败:', e)
  }
  return { open: false, minimized: true }
}

const saved = loadPanelState()

/** AI 助手面板的全局单例状态 */
const isAiPanelOpen = ref(saved.open)
const aiPanelMinimized = ref(saved.minimized)

/** 持久化面板状态到 localStorage */
function persistPanelState() {
  try {
    localStorage.setItem(PANEL_STATE_KEY, JSON.stringify({
      open: isAiPanelOpen.value,
      minimized: aiPanelMinimized.value
    }))
  } catch (e) {
    console.warn('保存 AI 面板状态失败:', e)
  }
}

// 监听变化自动保存
watch(isAiPanelOpen, persistPanelState)
watch(aiPanelMinimized, persistPanelState)

export function useAiAssistant() {
  function openAiPanel() {
    isAiPanelOpen.value = true
    aiPanelMinimized.value = false
  }

  function closeAiPanel() {
    isAiPanelOpen.value = false
    aiPanelMinimized.value = true
  }

  function toggleMinimize() {
    aiPanelMinimized.value = !aiPanelMinimized.value
  }

  return {
    isAiPanelOpen: readonly(isAiPanelOpen),
    aiPanelMinimized: readonly(aiPanelMinimized),
    openAiPanel,
    closeAiPanel,
    toggleMinimize
  }
}
