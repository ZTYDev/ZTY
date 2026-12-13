import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import * as api from '@/api'

export const useAppStore = defineStore('app', () => {
  const appName = ref('Zest To You')
  const version = ref('0.0.0')
  const initialized = ref(false)
  const loading = ref(false)
  const error = ref<string | null>(null)
  const appPaths = ref<{ app_data: string; config: string; cache: string; logs: string; temp: string } | null>(null)

  const isInitialized = computed(() => initialized.value)

  async function initialize() {
    if (initialized.value) return

    loading.value = true
    error.value = null

    try {
      const [info, paths] = await Promise.all([
        api.getAppInfo(),
        api.ensureAppDirs()
      ])

      appName.value = info.name
      version.value = info.version
      appPaths.value = paths
      initialized.value = true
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
    appName,
    version,
    initialized,
    loading,
    error,
    appPaths,
    isInitialized,
    initialize,
    clearError
  }
})
