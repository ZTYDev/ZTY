<template>
  <div class="pcl-page">
    <section class="pcl-card">
      <div class="pcl-card-head-row">
        <h2 class="pcl-card-title"><i class="pi pi-th-large"></i>资源管理</h2>
        <button type="button" class="pcl-mini-btn primary" @click="importPack">
          <i class="pi pi-upload"></i>
          导入
        </button>
      </div>

      <div class="pcl-segmented">
        <button
          v-for="tab in tabs"
          :key="tab.value"
          type="button"
          class="pcl-segment"
          :class="{ active: activeTab === tab.value }"
          @click="switchTab(tab.value)"
        >
          <i :class="tab.icon"></i>
          {{ tab.label }}
        </button>
      </div>

      <div v-if="activeTab === 'datapacks'" class="pcl-row">
        <span class="pcl-label">存档</span>
        <select v-model="selectedWorld" class="pcl-select" @change="loadPacks">
          <option v-for="world in worlds" :key="world.name" :value="world.name">{{ world.name }}</option>
        </select>
      </div>

      <div v-if="items.length" class="pcl-list">
        <div v-for="item in items" :key="item.path" class="pcl-list-row">
          <span class="pcl-list-icon"><i :class="iconForTab"></i></span>
          <span class="pcl-list-text">
            <strong>{{ item.name }}</strong>
            <small>{{ item.is_dir ? '文件夹' : '文件' }} · {{ formatSize(item.size) }}</small>
          </span>
          <button type="button" class="pcl-mini-btn" @click="toggle(item)">
            <i :class="item.enabled ? 'pi pi-pause' : 'pi pi-play'"></i>
            {{ item.enabled ? '禁用' : '启用' }}
          </button>
          <button type="button" class="pcl-mini-btn danger" @click="remove(item)">
            <i class="pi pi-trash"></i>
          </button>
        </div>
      </div>
      <p v-else class="pcl-empty">{{ emptyText }}</p>
    </section>

    <p v-if="toast" class="pcl-toast">{{ toast }}</p>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  deleteGamePack,
  importGamePack,
  listDatapackWorlds,
  listGamePacks,
  openFileDialog,
  toggleGamePack,
  type DatapackWorld,
  type GamePackEntry
} from '@/api'
import { useConfigStore } from '@/stores/config'
import { askConfirm } from '@/composables/useConfirm'

type Tab = 'shaderpacks' | 'datapacks'

const configStore = useConfigStore()

const toast = ref('')
let toastTimer: number | null = null

function showToast(message: string) {
  toast.value = message
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = window.setTimeout(() => {
    toast.value = ''
    toastTimer = null
  }, 2600)
}

const tabs: { value: Tab; label: string; icon: string }[] = [
  { value: 'shaderpacks', label: '光影', icon: 'pi pi-sun' },
  { value: 'datapacks', label: '数据包', icon: 'pi pi-database' }
]

const activeTab = ref<Tab>('shaderpacks')
const items = ref<GamePackEntry[]>([])
const worlds = ref<DatapackWorld[]>([])
const selectedWorld = ref('')

const iconForTab = computed(() =>
  activeTab.value === 'shaderpacks' ? 'pi pi-sun' : 'pi pi-database'
)

const emptyText = computed(() =>
  activeTab.value === 'shaderpacks' ? '还没有安装光影' : '当前存档还没有数据包'
)

function formatSize(size: number) {
  if (size >= 1024 * 1024) return `${(size / 1024 / 1024).toFixed(1)} MB`
  if (size >= 1024) return `${(size / 1024).toFixed(1)} KB`
  return `${size} B`
}

function switchTab(tab: Tab) {
  activeTab.value = tab
  void loadPacks()
}

async function loadPacks() {
  try {
    if (activeTab.value === 'datapacks') {
      if (!worlds.value.length) worlds.value = await listDatapackWorlds()
      if (!selectedWorld.value && worlds.value.length) selectedWorld.value = worlds.value[0].name
      items.value = await listGamePacks('datapacks', selectedWorld.value || null)
      return
    }
    items.value = await listGamePacks('shaderpacks', null)
  } catch (e) {
    items.value = []
  }
}

async function toggle(item: GamePackEntry) {
  try {
    await toggleGamePack(activeTab.value, activeTab.value === 'datapacks' ? selectedWorld.value : null, item.path, !item.enabled)
    await loadPacks()
  } catch (e) {
    showToast(`${item.enabled ? '禁用' : '启用'}失败：${errorText(e)}`)
  }
}

async function remove(item: GamePackEntry) {
  const ok = await askConfirm({
    title: `删除 ${item.name}`,
    message: '文件会从磁盘删除，此操作不可恢复。',
    confirmText: '删除',
    danger: true
  })
  if (!ok) return
  try {
    await deleteGamePack(activeTab.value, activeTab.value === 'datapacks' ? selectedWorld.value : null, item.path)
    await loadPacks()
  } catch (e) {
    showToast(`删除失败：${errorText(e)}`)
  }
}

async function importPack() {
  const file = await openFileDialog('选择压缩包', 'zip')
  if (!file) return
  try {
    await importGamePack(activeTab.value, activeTab.value === 'datapacks' ? selectedWorld.value : null, file)
    await loadPacks()
  } catch (e) {
    showToast(`导入失败：${errorText(e)}`)
  }
}

function errorText(e: unknown) {
  if (e instanceof Error) return e.message
  return String(e)
}

onMounted(async () => {
  await configStore.loadConfig().catch(() => {})
  await loadPacks()
})
</script>

<style scoped>
.pcl-page {
  max-width: 820px;
}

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
  margin-bottom: 12px;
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

.pcl-segmented {
  display: flex;
  gap: 6px;
  margin-bottom: 12px;
}

.pcl-segment {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 30px;
  padding: 0 14px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #404040;
  font-family: inherit;
  font-size: 12.5px;
  cursor: pointer;
}

.pcl-segment:hover {
  background: #f3f8ff;
}

.pcl-segment.active {
  border-color: #4890f5;
  background: #1370f3;
  color: #fff;
}

.pcl-row {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
}

.pcl-label {
  font-size: 12.5px;
  color: #404040;
}

.pcl-select {
  flex: 1;
  max-width: 260px;
  height: 30px;
  padding: 0 8px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #343d4a;
  font-family: inherit;
  font-size: 12px;
}

.pcl-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.pcl-list-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 8px;
  border-radius: 3px;
}

.pcl-list-row:hover {
  background: #f3f8ff;
}

.pcl-list-icon {
  width: 30px;
  height: 30px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 3px;
  background: #eaf2fe;
  color: #1370f3;
}

.pcl-list-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  flex: 1;
}

.pcl-list-text strong {
  font-size: 13px;
  color: #343d4a;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pcl-list-text small {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-mini-btn {
  display: inline-flex;
  align-items: center;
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

.pcl-mini-btn:hover {
  background: #f3f8ff;
  border-color: #4890f5;
}

.pcl-mini-btn.primary {
  border-color: #4890f5;
  background: #1370f3;
  color: #fff;
}

.pcl-mini-btn.danger {
  color: #e81123;
  border-color: #f3c2c2;
}

.pcl-empty {
  margin: 10px 0;
  font-size: 12.5px;
  color: #8c8c8c;
}

.pcl-toast {
  position: fixed;
  right: 20px;
  bottom: 20px;
  z-index: 60;
  margin: 0;
  padding: 8px 14px;
  border: 1px solid #cfe1f5;
  border-radius: 4px;
  background: #fff;
  box-shadow: 0 4px 12px rgba(19, 112, 243, 0.12);
  font-size: 12.5px;
  color: #343d4a;
}
</style>
