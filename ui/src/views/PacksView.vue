<template>
  <div class="page-container">
    <div class="page-header">
      <div class="page-header-title">
        <h1 class="page-title page-title-with-icon"><img :src="UI_ICONS.sun" alt="" class="mc-icon" />光影与数据包</h1>
        <p class="page-subtitle">管理 shaderpacks 与存档 datapacks，支持导入、启用/禁用与删除</p>
      </div>
      <div class="header-actions">
        <button class="btn-secondary" @click="refresh">
          <i class="pi pi-refresh"></i>
          <span>刷新</span>
        </button>
        <button class="btn-secondary" @click="openFolder">
          <i class="pi pi-folder-open"></i>
          <span>打开目录</span>
        </button>
        <button class="btn-primary" :disabled="!canImport" @click="importPack">
          <i class="pi pi-upload"></i>
          <span>导入</span>
        </button>
      </div>
    </div>

    <div class="pack-tabs">
      <button class="pack-tab" :class="{ active: kind === 'shaderpacks' }" @click="switchKind('shaderpacks')">
        <i class="pi pi-sun"></i>
        <span>光影包</span>
      </button>
      <button class="pack-tab" :class="{ active: kind === 'datapacks' }" @click="switchKind('datapacks')">
        <i class="pi pi-database"></i>
        <span>数据包</span>
      </button>
    </div>

    <div v-if="kind === 'datapacks'" class="world-bar">
      <label class="world-label">
        <span>存档世界</span>
        <select v-model="selectedWorld" class="world-select" @change="loadPacks">
          <option :value="null" disabled>请选择世界</option>
          <option v-for="world in worlds" :key="world.name" :value="world.name">
            {{ world.name }}{{ world.pack_count ? ` (${world.pack_count} 个数据包)` : '' }}
          </option>
        </select>
      </label>
      <span v-if="worlds.length === 0" class="world-hint">还没有存档世界，进入游戏创建一个世界后再来管理数据包。</span>
    </div>

    <p class="pack-note">
      <i class="pi pi-info-circle"></i>
      <span v-if="kind === 'shaderpacks'">光影包需要 Iris 或 OptiFine 等光影加载器才能生效。禁用的光影包会以 .disabled 后缀保留在原目录。</span>
      <span v-else>数据包会安装到所选存档的 datapacks 目录，只对该世界生效。</span>
    </p>

    <div v-if="loading" class="pack-empty">
      <i class="pi pi-spin pi-spinner"></i>
      <span>正在读取</span>
    </div>

    <div v-else-if="packs.length === 0" class="pack-empty">
      <i class="pi pi-inbox"></i>
      <span>{{ emptyText }}</span>
    </div>

    <div v-else class="pack-list">
      <div v-for="pack in packs" :key="pack.path" class="pack-card" :class="{ disabled: !pack.enabled }">
        <div class="pack-icon">
          <i :class="pack.is_dir ? 'pi pi-folder' : 'pi pi-file-archive'"></i>
        </div>
        <div class="pack-info">
          <span class="pack-name" :title="pack.name">{{ pack.name }}</span>
          <span class="pack-meta">{{ formatSize(pack.size) }} · {{ formatDate(pack.modified) }}</span>
        </div>
        <div class="pack-actions">
          <button
            class="action-btn"
            :title="pack.enabled ? '禁用' : '启用'"
            @click="togglePack(pack)"
          >
            <i :class="pack.enabled ? 'pi pi-check-circle' : 'pi pi-circle'"></i>
          </button>
          <button class="action-btn danger" title="删除" @click="removePack(pack)">
            <i class="pi pi-trash"></i>
          </button>
        </div>
      </div>
    </div>

    <p v-if="errorText" class="pack-error">
      <i class="pi pi-exclamation-circle"></i>
      {{ errorText }}
    </p>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import {
  deleteGamePack,
  importGamePack,
  listDatapackWorlds,
  listGamePacks,
  openFileDialog,
  openGamePacksFolder,
  toggleGamePack,
  type DatapackWorld,
  type GamePackEntry
} from '@/api'
import { UI_ICONS } from '@/utils/mcIcons'

type PackKind = 'shaderpacks' | 'datapacks'

const kind = ref<PackKind>('shaderpacks')
const packs = ref<GamePackEntry[]>([])
const worlds = ref<DatapackWorld[]>([])
const selectedWorld = ref<string | null>(null)
const loading = ref(false)
const errorText = ref('')

const canImport = computed(() => {
  if (kind.value === 'shaderpacks') return true
  return selectedWorld.value != null
})

const emptyText = computed(() => {
  if (kind.value === 'shaderpacks') return '还没有光影包，点击「导入」添加 .zip 光影包'
  if (!selectedWorld.value) return '请先选择一个存档世界'
  return '该世界还没有数据包，点击「导入」添加 .zip 数据包'
})

function formatSize(bytes: number): string {
  if (!bytes) return '0 B'
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`
}

function formatDate(value: string): string {
  if (!value) return ''
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`
}

async function loadWorlds() {
  try {
    worlds.value = await listDatapackWorlds()
    if (worlds.value.length > 0 && !selectedWorld.value) {
      selectedWorld.value = worlds.value[0].name
    }
  } catch (e) {
    errorText.value = '读取存档世界失败: ' + (e as Error).message
  }
}

async function loadPacks() {
  if (kind.value === 'datapacks' && !selectedWorld.value) {
    packs.value = []
    return
  }
  loading.value = true
  errorText.value = ''
  try {
    packs.value = await listGamePacks(kind.value, kind.value === 'datapacks' ? selectedWorld.value : null)
  } catch (e) {
    errorText.value = '读取列表失败: ' + (e as Error).message
    packs.value = []
  } finally {
    loading.value = false
  }
}

async function refresh() {
  if (kind.value === 'datapacks') await loadWorlds()
  await loadPacks()
}

async function switchKind(next: PackKind) {
  if (kind.value === next) return
  kind.value = next
  packs.value = []
  await refresh()
}

async function openFolder() {
  try {
    await openGamePacksFolder(kind.value, kind.value === 'datapacks' ? selectedWorld.value : null)
  } catch (e) {
    errorText.value = '打开目录失败: ' + (e as Error).message
  }
}

async function importPack() {
  if (!canImport.value) return
  try {
    const file = await openFileDialog(
      kind.value === 'shaderpacks' ? '选择光影包 (.zip)' : '选择数据包 (.zip)',
      'zip'
    )
    if (!file) return
    await importGamePack(kind.value, kind.value === 'datapacks' ? selectedWorld.value : null, file)
    await loadPacks()
  } catch (e) {
    errorText.value = '导入失败: ' + (e as Error).message
  }
}

async function togglePack(pack: GamePackEntry) {
  try {
    await toggleGamePack(
      kind.value,
      kind.value === 'datapacks' ? selectedWorld.value : null,
      pack.path,
      !pack.enabled
    )
    await loadPacks()
  } catch (e) {
    errorText.value = '切换状态失败: ' + (e as Error).message
  }
}

async function removePack(pack: GamePackEntry) {
  if (
    !(await askConfirm({
      title: `删除整合包 ${pack.name}`,
      message: '整合包及其文件会被删除，此操作不可撤销。',
      confirmText: '删除整合包',
      danger: true
    }))
  ) return
  try {
    await deleteGamePack(
      kind.value,
      kind.value === 'datapacks' ? selectedWorld.value : null,
      pack.path
    )
    await loadPacks()
  } catch (e) {
    errorText.value = '删除失败: ' + (e as Error).message
  }
}

onMounted(() => {
  void refresh()
})
</script>

<style scoped>
.page-container {
  width: 100%;
}

.page-header {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: flex-start;
  gap: 12px 16px;
  margin-bottom: 24px;
}

.page-header-title {
  min-width: 200px;
}

.page-title {
  font-size: 22px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.page-subtitle {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0;
}

.header-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  flex-shrink: 0;
  margin-left: auto;
}

/* 按钮: 一个主色, 无渐变, 无发光, 悬停不位移 */
.btn-primary,
.btn-secondary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 36px;
  padding: 0 16px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  line-height: 1;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.btn-primary {
  background: var(--primary-dark);
  color: #fff;
}

.btn-primary:hover:not(:disabled) {
  background: #1d4ed8;
}

.btn-secondary {
  background: var(--bg-primary);
  border-color: var(--border);
  color: var(--text-primary);
}

.btn-secondary:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.btn-primary:disabled,
.btn-secondary:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-primary i,
.btn-secondary i {
  font-size: 14px;
  color: inherit;
}

/* 下划线页签 */
.pack-tabs {
  display: flex;
  gap: 20px;
  margin-bottom: 16px;
  border-bottom: 1px solid var(--border);
}

.pack-tab {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  height: 36px;
  padding: 0 2px;
  border: none;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: color 0.15s ease, border-color 0.15s ease;
}

.pack-tab i {
  font-size: 14px;
  color: inherit;
}

.pack-tab:hover {
  color: var(--text-primary);
}

.pack-tab.active {
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
  border-bottom-color: var(--primary);
}

.world-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px;
  margin-bottom: 12px;
}

.world-label {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: var(--text-secondary);
}

.world-select {
  min-width: 220px;
  height: 32px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 12px;
  transition: border-color 0.15s ease;
}

.world-select:focus {
  outline: none;
  border-color: var(--primary);
}

.world-hint {
  font-size: 12px;
  color: var(--text-muted);
}

/* 说明条: 中性底 */
.pack-note {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin: 0 0 16px;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 1.7;
}

.pack-note i {
  margin-top: 2px;
  font-size: 14px;
  color: inherit;
}

.pack-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.pack-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px 16px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  transition: border-color 0.15s ease;
}

.pack-card:hover {
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

.pack-card.disabled {
  opacity: 0.55;
}

/* 图标块: 扁平, 中性色 */
.pack-icon {
  width: 40px;
  height: 40px;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  border-radius: var(--ctl-radius);
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.pack-icon i {
  font-size: 16px;
  color: inherit;
}

.pack-info {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.pack-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.pack-meta {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.pack-actions {
  display: flex;
  gap: 4px;
}

.action-btn {
  width: 30px;
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.action-btn i {
  font-size: 14px;
  color: inherit;
}

.action-btn:hover:not(:disabled) {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.action-btn.danger:hover:not(:disabled) {
  background: color-mix(in srgb, var(--danger) 10%, transparent);
  color: var(--danger-ink);
}

.pack-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  padding: 64px 24px;
  color: var(--text-secondary);
  font-size: 13px;
}

.pack-empty i {
  font-size: 24px;
  color: var(--text-muted);
}

.pack-error {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 12px 0 0;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, var(--danger) 28%, transparent);
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  color: var(--danger-ink);
  font-size: 12px;
}

.pack-error i {
  font-size: 14px;
  color: inherit;
}

/* ===== 美西螈布局对齐 ===== */
.page-header {
  padding-bottom: 16px;
  margin-bottom: 20px;
  border-bottom: 1px solid var(--border);
}

.page-title {
  font-size: 24px;
  font-weight: 600;
  line-height: 1.1;
  margin: 0 0 6px;
}

.page-subtitle {
  font-size: 14px;
  line-height: 1.5;
}

.btn-primary,
.btn-secondary {
  height: 36px;
  padding: 0 14px;
  border-radius: var(--radius-md);
  font-size: 14px;
  font-weight: 600;
  gap: 6px;
  transition: filter 0.15s ease, transform 0.05s ease;
}

.btn-primary {
  background: var(--primary-dark);
  box-shadow:
    0 0 0 1px color-mix(in srgb, var(--primary) 30%, transparent),
    0 2px 4px rgb(0 0 0 / 0.04),
    0 5px 8px rgb(0 0 0 / 0.04);
}

.btn-primary:hover:not(:disabled),
.btn-secondary:hover:not(:disabled) {
  filter: brightness(var(--hover-brightness, 0.96));
}

.btn-secondary {
  background: var(--surface-4);
  border-color: transparent;
  box-shadow: inset 0 0 0 1px var(--surface-5);
}

.pack-card {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  transition: border-color 0.15s ease, filter 0.15s ease;
}

.pack-card:hover {
  border-color: var(--surface-5);
  filter: brightness(var(--hover-brightness, 0.96));
}

.pack-icon {
  width: 44px;
  height: 44px;
  border-radius: var(--radius-md);
  background: var(--surface-3);
}
</style>
