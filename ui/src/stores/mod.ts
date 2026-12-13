import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import * as api from '@/api'
import type { ModPreset } from '@/api'

export interface Mod {
  id: number
  instance_id: string
  mod_id: string
  file_name: string
  display_name: string | null
  version: string | null
  authors: string | null
  description: string | null
  file_size: number
  enabled: boolean
  mod_loader: string | null
  platform: string | null
  project_id: string | null
  version_id: string | null
  source_path: string | null
  installed_at: string
  updated_at: string
}

export const useModStore = defineStore('mod', () => {
  const mods = ref<Mod[]>([])
  const selectedModId = ref<string | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)
  const filter = ref<{
    enabled?: boolean
    mod_loader?: string
    search?: string
    instance_id?: string
  }>({})

  // 批量选择
  const selectedModIds = ref<Set<string>>(new Set())

  // 模组预设
  const presets = ref<ModPreset[]>([])

  const selectedMod = computed(() =>
    mods.value.find(m => m.mod_id === selectedModId.value) || null
  )

  const filteredMods = computed(() => {
    let result = mods.value

    // 按实例过滤 (getAllMods 返回所有实例的模组, 需在前端按当前实例筛选)
    if (filter.value.instance_id) {
      result = result.filter(m => m.instance_id === filter.value.instance_id)
    }

    if (filter.value.enabled !== undefined) {
      result = result.filter(m => m.enabled === filter.value.enabled)
    }

    if (filter.value.mod_loader) {
      // 大小写不敏感比较: 后端存储 "Forge"/"Fabric" 等, 前端筛选 "forge"/"fabric"
      const loader = filter.value.mod_loader.toLowerCase()
      result = result.filter(m => {
        const ml = (m.mod_loader || '').toLowerCase()
        return ml === loader || ml.includes(loader)
      })
    }

    if (filter.value.search) {
      const search = filter.value.search.toLowerCase()
      result = result.filter(m =>
        (m.display_name || '').toLowerCase().includes(search) ||
        (m.file_name || '').toLowerCase().includes(search) ||
        (m.description || '').toLowerCase().includes(search) ||
        (m.authors || '').toLowerCase().includes(search) ||
        (m.mod_id || '').toLowerCase().includes(search)
      )
    }

    return result
  })

  // 当前实例的模组 (统计与导出都应基于当前实例, 而非所有实例总和)
  const instanceMods = computed(() => {
    if (!filter.value.instance_id) return mods.value
    return mods.value.filter(m => m.instance_id === filter.value.instance_id)
  })

  const enabledMods = computed(() =>
    instanceMods.value.filter(m => m.enabled)
  )

  const modStats = computed(() => ({
    total: instanceMods.value.length,
    enabled: instanceMods.value.filter(m => m.enabled).length,
    disabled: instanceMods.value.filter(m => !m.enabled).length,
    totalSize: instanceMods.value.reduce((acc, m) => acc + m.file_size, 0)
  }))

  const allFilteredSelected = computed(() => {
    const list = filteredMods.value
    return list.length > 0 && list.every(m => selectedModIds.value.has(m.mod_id))
  })

  const hasSelection = computed(() => selectedModIds.value.size > 0)

  async function loadMods() {
    loading.value = true
    error.value = null

    try {
      const data = await api.getAllMods()
      mods.value = data as unknown as Mod[]
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      loading.value = false
    }
  }

  async function saveMod(mod: Mod) {
    await api.saveMod(mod)
    await loadMods()
  }

  async function deleteMod(modId: string, instanceId?: string) {
    // 使用 batch_delete_mods: 后端自动查 instance_id, 同时删除 DB 记录 + 级联数据 + 实际文件
    await api.batchDeleteMods([modId], instanceId)
    if (selectedModId.value === modId) {
      selectedModId.value = null
    }
    selectedModIds.value.delete(modId)
    await loadMods()
  }

  async function toggleMod(modId: string, instanceId?: string) {
    const mod = mods.value.find(m => m.mod_id === modId && (!instanceId || m.instance_id === instanceId))
    if (mod) {
      await api.updateModStatus(modId, !mod.enabled, instanceId)
      await loadMods()
    }
  }

  async function enableMod(modId: string, instanceId?: string) {
    await api.updateModStatus(modId, true, instanceId)
    await loadMods()
  }

  async function disableMod(modId: string, instanceId?: string) {
    await api.updateModStatus(modId, false, instanceId)
    await loadMods()
  }

  async function batchToggleMods(modIds: string[], enabled: boolean, instanceId?: string) {
    const result = await api.batchToggleMods(modIds, enabled, instanceId)
    // 清理选择集中可能不存在的项
    await loadMods()
    return result
  }

  async function batchDeleteMods(modIds: string[], instanceId?: string) {
    const result = await api.batchDeleteMods(modIds, instanceId)
    modIds.forEach(id => selectedModIds.value.delete(id))
    await loadMods()
    return result
  }

  function selectMod(modId: string) {
    selectedModId.value = modId
  }

  function toggleSelectMod(modId: string) {
    const next = new Set(selectedModIds.value)
    if (next.has(modId)) {
      next.delete(modId)
    } else {
      next.add(modId)
    }
    selectedModIds.value = next
  }

  function selectAllFiltered() {
    const next = new Set<string>()
    filteredMods.value.forEach(m => next.add(m.mod_id))
    selectedModIds.value = next
  }

  function clearSelection() {
    selectedModIds.value = new Set()
  }

  function setFilter(newFilter: typeof filter.value) {
    filter.value = { ...newFilter }
  }

  function clearFilter() {
    filter.value = {}
  }

  function clearError() {
    error.value = null
  }

  // ===== 模组预设管理 =====

  async function loadPresets(instanceId: string) {
    try {
      presets.value = await api.getModPresets(instanceId)
    } catch (e) {
      console.error('加载模组预设失败:', e)
      presets.value = []
    }
  }

  async function savePreset(name: string, instanceId: string, modIds: string[], modLoader?: string) {
    await api.saveModPreset(name, instanceId, modIds, modLoader)
    await loadPresets(instanceId)
  }

  async function applyPreset(name: string, instanceId: string) {
    const preset = await api.loadModPreset(name, instanceId)
    await loadMods()
    return preset
  }

  async function deletePreset(name: string, instanceId: string) {
    await api.deleteModPreset(name, instanceId)
    await loadPresets(instanceId)
  }

  return {
    mods,
    selectedModId,
    loading,
    error,
    filter,
    selectedModIds,
    presets,
    selectedMod,
    filteredMods,
    enabledMods,
    modStats,
    allFilteredSelected,
    hasSelection,
    loadMods,
    saveMod,
    deleteMod,
    toggleMod,
    enableMod,
    disableMod,
    batchToggleMods,
    batchDeleteMods,
    selectMod,
    toggleSelectMod,
    selectAllFiltered,
    clearSelection,
    setFilter,
    clearFilter,
    clearError,
    loadPresets,
    savePreset,
    applyPreset,
    deletePreset
  }
})
