<template>
  <section class="pcl-card">
    <div class="pcl-card-head-row">
      <h2 class="pcl-card-title"><i class="pi pi-box"></i>Mod 管理</h2>
      <div class="pcl-head-actions">
        <select v-if="instances.length" v-model="instanceFilter" class="pcl-select" @change="load">
          <option value="">全部实例</option>
          <option v-for="item in instances" :key="item" :value="item">{{ instanceName(item) }}</option>
        </select>
        <button type="button" class="pcl-mini-btn" :disabled="loading" @click="load">
          <i :class="loading ? 'pi pi-spin pi-spinner' : 'pi pi-refresh'"></i>
          刷新
        </button>
      </div>
    </div>

    <p v-if="error" class="pcl-inline-error">
      <i class="pi pi-exclamation-triangle"></i>
      {{ error }}
    </p>

    <div v-if="visibleMods.length" class="pcl-list">
      <div v-for="mod in visibleMods" :key="rowKey(mod)" class="pcl-list-row">
        <span class="pcl-list-text">
          <strong>{{ mod.display_name || mod.file_name }}</strong>
          <small>
            v{{ mod.version || '未知版本' }} · {{ mod.enabled ? '已启用' : '已禁用' }}
            <template v-if="mod.instance_id"> · {{ instanceName(mod.instance_id) }}</template>
          </small>
        </span>
        <button
          type="button"
          class="pcl-mini-btn"
          :disabled="busyKey === rowKey(mod)"
          @click="toggle(mod)"
        >
          <i :class="mod.enabled ? 'pi pi-pause' : 'pi pi-play'"></i>
          {{ mod.enabled ? '禁用' : '启用' }}
        </button>
        <button
          type="button"
          class="pcl-mini-btn danger"
          :disabled="busyKey === rowKey(mod)"
          @click="remove(mod)"
        >
          <i class="pi pi-trash"></i>
          删除
        </button>
      </div>
    </div>
    <p v-else class="pcl-empty">{{ loading ? '正在读取 Mod 列表…' : '还没有安装 Mod' }}</p>
  </section>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { deleteMod, getAllMods, updateModStatus } from '@/api'
import { askConfirm } from '@/composables/useConfirm'
import { useVersionStore } from '@/stores/version'

const versionStore = useVersionStore()

const mods = ref<any[]>([])
const loading = ref(false)
const error = ref('')
const busyKey = ref<string | null>(null)
const instanceFilter = ref('')

const instances = computed(() =>
  Array.from(
    new Set(mods.value.map((m) => m.instance_id).filter((id): id is string => Boolean(id)))
  )
)

const visibleMods = computed(() =>
  instanceFilter.value
    ? mods.value.filter((m) => m.instance_id === instanceFilter.value)
    : mods.value
)

function rowKey(mod: any) {
  return `${mod.mod_id}@${mod.instance_id || ''}`
}

function instanceName(id: string) {
  const hit = versionStore.versions.find((v) => v.id === id)
  return hit ? hit.name : id
}

function errorText(e: unknown) {
  return e instanceof Error ? e.message : String(e)
}

async function load() {
  loading.value = true
  error.value = ''
  try {
    mods.value = await getAllMods()
  } catch (e) {
    error.value = `读取 Mod 列表失败：${errorText(e)}`
  } finally {
    loading.value = false
  }
}

async function toggle(mod: any) {
  busyKey.value = rowKey(mod)
  try {
    // instance_id 必传: 同一个 mod_id 可能在多个版本里都有, 不带实例会改错文件
    await updateModStatus(mod.mod_id, !mod.enabled, mod.instance_id)
    await load()
  } catch (e) {
    error.value = `切换状态失败：${errorText(e)}`
  } finally {
    busyKey.value = null
  }
}

async function remove(mod: any) {
  const confirmed = await askConfirm({
    title: `删除 Mod「${mod.display_name || mod.file_name}」`,
    message: 'Mod 文件会从磁盘删除，此操作不可恢复。',
    confirmText: '删除',
    danger: true
  })
  if (!confirmed) return
  busyKey.value = rowKey(mod)
  try {
    await deleteMod(mod.mod_id, mod.instance_id)
    await load()
  } catch (e) {
    error.value = `删除失败：${errorText(e)}`
  } finally {
    busyKey.value = null
  }
}

onMounted(() => {
  if (!versionStore.versions.length) {
    void versionStore.loadVersions().catch(() => {})
  }
  void load()
})
</script>

<style scoped>
.pcl-card {
  padding: 16px 18px;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-card-head-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 10px;
}

.pcl-card-title {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-card-title i {
  color: #1370f3;
}

.pcl-head-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}

.pcl-select {
  height: 28px;
  max-width: 180px;
  padding: 0 6px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #343d4a;
  font-family: inherit;
  font-size: 12px;
}

.pcl-inline-error {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0 0 10px;
  padding: 7px 10px;
  border: 1px solid #ffc9c9;
  border-radius: 3px;
  background: #fff5f5;
  color: #e03131;
  font-size: 12.5px;
}

.pcl-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.pcl-list-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border: 1px solid #eef4fc;
  border-radius: 4px;
  background: #fff;
}

.pcl-list-row:hover {
  border-color: #cfe1f5;
  background: #f8fbff;
}

.pcl-list-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
  min-width: 0;
}

.pcl-list-text strong {
  overflow: hidden;
  font-size: 13px;
  color: #343d4a;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pcl-list-text small {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-empty {
  margin: 10px 0;
  font-size: 12.5px;
  color: #8c8c8c;
}

.pcl-mini-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  height: 28px;
  padding: 0 9px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #1370f3;
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
}

.pcl-mini-btn:hover:not(:disabled) {
  background: #f3f8ff;
  border-color: #4890f5;
}

.pcl-mini-btn.danger {
  border-color: #ffc9c9;
  color: #e03131;
}

.pcl-mini-btn.danger:hover:not(:disabled) {
  background: #fff5f5;
  border-color: #ff8787;
}

.pcl-mini-btn:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}
</style>
