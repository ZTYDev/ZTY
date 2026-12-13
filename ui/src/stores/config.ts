import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import * as api from '@/api'
import { physicalMemoryMb } from '@/utils/physicalMemory'

export interface ConfigState {
  game?: any
  java?: any
  download?: any
  ui?: any
  launch?: any
  skin?: any
}

export const useConfigStore = defineStore('config', () => {
  const config = ref<ConfigState | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)
  const presets = ref<string[]>([])

  /**
   * 配置写入代次。
   *
   * 任何一次写操作（updateXxxConfig / batchUpdateConfig / resetConfig …）都会自增，
   * 用来识别"读到的结果是不是已经被后续写入覆盖了"。典型的坑是 syncDetectedMemory：
   * 它在后台写 `pcl_auto_memory_cap` 后重新 getConfig 并赋值给 config，
   * 如果此时用户正在改设置，用户刚保存的值就会被这份旧快照冲掉。
   */
  let writeEpoch = 0

  const gameConfig = computed(() => config.value?.game || {})
  const javaConfig = computed(() => config.value?.java || {})
  const downloadConfig = computed(() => config.value?.download || {})
  const uiConfig = computed(() => config.value?.ui || {})

  async function loadConfig() {
    loading.value = true
    error.value = null

    try {
      const epochAtStart = writeEpoch
      const fresh = await api.getConfig()
      // 请求期间有别的写入完成过 → 这份数据可能已过期，丢弃以免覆盖新值
      if (epochAtStart === writeEpoch) {
        config.value = fresh
        void syncDetectedMemory()
      }
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      loading.value = false
    }
  }

  /**
   * 把前端探测到的物理内存总量同步给后端。
   *
   * 后端的「自动配置内存」需要物理容量来算比例, 但 sysinfo 只能给出当前可用量,
   * 所以由前端探测后写进 `ui.pcl_auto_memory_cap`。只在数值不同时才写盘,
   * 避免每次启动都改一次配置文件。写失败不影响任何界面功能。
   */
  let memorySyncInFlight = false
  async function syncDetectedMemory() {
    if (memorySyncInFlight) return
    const current = config.value?.ui as { pclAutoMemoryCap?: number } | undefined
    const detected = physicalMemoryMb()
    if (typeof current?.pclAutoMemoryCap === 'number' && current.pclAutoMemoryCap === detected) {
      return
    }
    const epochAtStart = writeEpoch
    memorySyncInFlight = true
    try {
      await api.updateUiConfig({ pclAutoMemoryCap: detected })
      const fresh = await api.getConfig()
      // 期间用户改过配置 → 不回写, 让用户那次写入的结果生效
      if (epochAtStart === writeEpoch) config.value = fresh
    } catch (e) {
      console.warn('[Config] 同步物理内存上限失败:', e)
    } finally {
      memorySyncInFlight = false
    }
  }

  async function updateGameConfig(newConfig: any) {
    // Bug F-11 修复(方案B): 统一的 store 错误处理
    try {
      writeEpoch++
      await api.updateGameConfig(newConfig)
      await loadConfig()
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      console.error('[Config] updateGameConfig 失败:', e)
      throw e
    }
  }

  async function updateJavaConfig(newConfig: any) {
    // Bug F-11 修复(方案B): 统一的 store 错误处理
    try {
      writeEpoch++
      await api.updateJavaConfig(newConfig)
      await loadConfig()
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      console.error('[Config] updateJavaConfig 失败:', e)
      throw e
    }
  }

  async function updateDownloadConfig(newConfig: any) {
    // Bug F-11 修复(方案B): 统一的 store 错误处理
    try {
      writeEpoch++
      await api.updateDownloadConfig(newConfig)
      await loadConfig()
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      console.error('[Config] updateDownloadConfig 失败:', e)
      throw e
    }
  }

  async function updateUiConfig(newConfig: any) {
    // Bug F-11 修复(方案B): 统一的 store 错误处理
    try {
      writeEpoch++
      await api.updateUiConfig(newConfig)
      await loadConfig()
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      console.error('[Config] updateUiConfig 失败:', e)
      throw e
    }
  }

  // UI-15 修复: 批量更新多个配置模块, 只触发一次 loadConfig
  // 旧实现: saveSettings 顺序调用 updateUiConfig/updateJavaConfig/updateDownloadConfig/updateGameConfig,
  // 每个方法内部都 await loadConfig(), 导致 4 次后端 reload, 存在并发竞态可能丢失部分配置项.
  // 新实现: 直接调用 api 层并行更新所有模块, 完成后只 reload 一次.
  // 单个 updateXxxConfig 方法保持不变 (仍各自 reload), 供主题切换等单字段更新场景使用.
  async function batchUpdateConfig(updates: {
    game?: any
    java?: any
    download?: any
    ui?: any
    skin?: any
  }) {
    loading.value = true
    error.value = null
    try {
      // 并行更新所有配置 (后端各模块独立, 无 read-modify-write 竞争)
      writeEpoch++
      const promises: Promise<void>[] = []
      if (updates.game) promises.push(api.updateGameConfig(updates.game))
      if (updates.java) promises.push(api.updateJavaConfig(updates.java))
      if (updates.download) promises.push(api.updateDownloadConfig(updates.download))
      if (updates.ui) promises.push(api.updateUiConfig(updates.ui))
      if (updates.skin) promises.push(api.updateSkinConfig(updates.skin))
      await Promise.all(promises)
      // 所有更新完成后只 reload 一次, 避免多次 reload 竞态
      await loadConfig()
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      console.error('[Config] batchUpdateConfig 失败:', e)
      throw e
    } finally {
      loading.value = false
    }
  }

  async function applyPreset(presetName: string) {
    // Bug F-11 修复(方案B): 统一的 store 错误处理
    try {
      writeEpoch++
      await api.applyPreset(presetName)
      await loadConfig()
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      console.error('[Config] applyPreset 失败:', e)
      throw e
    }
  }

  async function resetConfig() {
    // Bug F-11 修复(方案B): 统一的 store 错误处理
    try {
      writeEpoch++
      await api.resetConfig()
      await loadConfig()
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      console.error('[Config] resetConfig 失败:', e)
      throw e
    }
  }

  async function loadPresets() {
    // Bug F-11 修复(方案B): 统一的 store 错误处理
    try {
      presets.value = await api.getPresetList()
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      console.error('[Config] loadPresets 失败:', e)
      throw e
    }
  }

  function clearError() {
    error.value = null
  }

  return {
    config,
    loading,
    error,
    presets,
    gameConfig,
    javaConfig,
    downloadConfig,
    uiConfig,
    loadConfig,
    updateGameConfig,
    updateJavaConfig,
    updateDownloadConfig,
    updateUiConfig,
    batchUpdateConfig,
    applyPreset,
    loadPresets,
    resetConfig,
    clearError
  }
})
