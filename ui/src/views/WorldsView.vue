<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import {
  deleteWorld,
  getAllWorlds,
  importWorld,
  openFileDialog,
  setActiveWorld,
  type WorldInfo
} from '@/api'
import { useVersionStore } from '@/stores/version'

const versionStore = useVersionStore()

const worlds = ref<WorldInfo[]>([])
const loading = ref(false)
const message = ref('')
const error = ref('')
const keyword = ref('')
const onlyFavorite = ref(false)
const importInstance = ref('')

const installedVersions = computed(() =>
  versionStore.versions.filter((version) => version.installed && !version.dependency_only)
)

const filtered = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  return worlds.value.filter((world) => {
    if (onlyFavorite.value && !world.is_favorite) return false
    if (kw && !world.name.toLowerCase().includes(kw)) return false
    return true
  })
})

function formatSize(bytes: number) {
  if (!bytes) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB']
  let value = bytes
  let index = 0
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024
    index++
  }
  return `${value.toFixed(1)} ${units[index]}`
}

function formatDate(value?: string | null) {
  if (!value) return '尚未游玩'
  return new Date(value).toLocaleDateString()
}

async function loadWorlds() {
  loading.value = true
  error.value = ''
  try {
    worlds.value = (await getAllWorlds()) || []
  } catch (e) {
    error.value = e instanceof Error ? e.message : '读取世界失败'
  } finally {
    loading.value = false
  }
}

async function importFromFile() {
  if (!importInstance.value) {
    error.value = '请先选择导入到的实例'
    return
  }
  const path = await openFileDialog('选择世界压缩包', 'zip').catch(() => null)
  if (!path) return
  try {
    await importWorld(path, importInstance.value)
    message.value = '世界已导入'
    await loadWorlds()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '导入失败'
  }
}

async function activate(world: WorldInfo) {
  try {
    await setActiveWorld(world.id)
    message.value = `已标记「${world.name}」为当前世界`
    await loadWorlds()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '操作失败'
  }
}

async function remove(world: WorldInfo) {
  if (
    !(await askConfirm({
      title: `删除世界「${world.name}」`,
      message: '世界存档会从磁盘删除，此操作不可恢复。',
      confirmText: '删除世界',
      danger: true
    }))
  ) return
  try {
    await deleteWorld(world.id)
    message.value = '世界已删除'
    await loadWorlds()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '删除失败'
  }
}

async function openFolder(world: WorldInfo) {
  try {
    await navigator.clipboard.writeText(world.path)
  } catch {
    /* 忽略 */
  }
}

onMounted(async () => {
  await versionStore.loadVersions().catch(() => {})
  importInstance.value = installedVersions.value[0]?.id || ''
  await loadWorlds()
})
</script>

<template>
  <div class="ax-page ax-page-wide">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">世界</h1>
        <p class="ax-page-sub">浏览、导入并管理本地存档</p>
      </div>
      <div class="ax-header-actions">
        <select v-model="importInstance" class="ax-select">
          <option value="" disabled>导入到实例</option>
          <option v-for="version in installedVersions" :key="version.id" :value="version.id">
            {{ version.display_name || version.name || version.version_id }}
          </option>
        </select>
        <button class="ax-btn primary" @click="importFromFile">
          <i class="pi pi-upload"></i>
          <span>导入世界</span>
        </button>
      </div>
    </header>

    <div class="worlds-toolbar">
      <div class="ax-search">
        <i class="pi pi-search"></i>
        <input v-model="keyword" class="ax-input" type="text" placeholder="搜索世界" />
      </div>
      <button class="ax-tab" :class="{ active: onlyFavorite }" @click="onlyFavorite = !onlyFavorite">
        <i class="pi pi-star"></i>
        仅收藏
      </button>
    </div>

    <div v-if="message" class="ax-toast ok">{{ message }}</div>
    <div v-if="error" class="ax-toast err">{{ error }}</div>

    <div v-if="loading" class="ax-empty small">
      <i class="pi pi-spin pi-spinner"></i>
      <span>正在加载世界</span>
    </div>

    <div v-else-if="filtered.length" class="world-grid">
      <article v-for="world in filtered" :key="world.id" class="world-card">
        <div class="world-thumb">
          <i class="pi pi-globe"></i>
          <span v-if="world.is_active" class="world-active">当前</span>
        </div>
        <div class="world-copy">
          <strong>{{ world.name }}</strong>
          <span>{{ formatSize(world.size) }} · {{ formatDate(world.last_played) }}</span>
          <span class="world-file">{{ world.file_name }}</span>
        </div>
        <div class="world-actions">
          <button class="ax-btn tiny ghost" title="复制存档路径" @click="openFolder(world)">
            <i class="pi pi-copy"></i>
          </button>
          <button class="ax-btn tiny ghost" title="设为当前世界" @click="activate(world)">
            <i class="pi pi-check"></i>
          </button>
          <button class="ax-btn tiny ghost" title="删除" @click="remove(world)">
            <i class="pi pi-trash"></i>
          </button>
        </div>
      </article>
    </div>

    <div v-else class="ax-empty">
      <i class="pi pi-globe"></i>
      <span>没有找到世界</span>
    </div>
  </div>
</template>

<style scoped>
.ax-toast {
  padding: 10px 14px;
  border-radius: var(--ctl-radius);
  font-size: 13px;
  font-weight: 600;
}

.ax-toast.ok {
  background: color-mix(in srgb, var(--success) 14%, transparent);
  color: var(--success-ink);
}

.ax-toast.err {
  background: color-mix(in srgb, var(--danger) 12%, transparent);
  color: var(--danger-ink);
}

.worlds-toolbar {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.worlds-toolbar .ax-search {
  width: 260px;
}

.world-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
  gap: 12px;
}

.world-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px;
  background: var(--surface-2);
  border: 1px solid var(--surface-5);
  border-radius: var(--card-radius);
}

.world-thumb {
  position: relative;
  width: 56px;
  height: 56px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--ctl-radius);
  background: linear-gradient(160deg, var(--surface-4), var(--surface-3));
  color: var(--text-muted);
  font-size: 22px;
}

.world-active {
  position: absolute;
  bottom: -4px;
  right: -4px;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--primary);
  color: #fff;
  font-size: 10px;
  font-weight: 700;
}

.world-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.world-copy strong {
  font-size: 14px;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.world-copy span {
  font-size: 12px;
  color: var(--text-muted);
}

.world-file {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.world-actions {
  display: flex;
  gap: 4px;
  flex-shrink: 0;
}
</style>