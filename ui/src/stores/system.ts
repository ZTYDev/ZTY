import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import * as api from '@/api'

export const useSystemStore = defineStore('system', () => {
  const systemInfo = ref<any>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)

  const memoryUsage = computed(() => {
    if (!systemInfo.value) return 0
    return (systemInfo.value.used_memory / systemInfo.value.total_memory) * 100
  })

  const memoryTotalGB = computed(() => {
    if (!systemInfo.value) return 0
    return (systemInfo.value.total_memory / 1024 / 1024 / 1024).toFixed(1)
  })

  async function loadSystemInfo() {
    loading.value = true
    error.value = null

    try {
      systemInfo.value = await api.getSystemInfo()
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      loading.value = false
    }
  }

  function clearError() {
    error.value = null
  }

  return {
    systemInfo,
    loading,
    error,
    memoryUsage,
    memoryTotalGB,
    loadSystemInfo,
    clearError
  }
})
