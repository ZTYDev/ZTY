<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { useVersionStore } from '@/stores/version'
import {
  importModpack,
  importVersionArchive,
  inspectVersionArchive,
  openFileDialog,
  type ModpackImportProgress
} from '@/api'
import { describeModpackProgress } from '@/utils/modpackImport'
import { MC_ICONS, loaderIcon } from '@/utils/mcIcons'

const emit = defineEmits<{
  (e: 'changed'): void
  (e: 'busy', value: boolean): void
  (e: 'ready', value: boolean): void
}>()

const versionStore = useVersionStore()
const loading = ref(false)
const status = ref('')
const percent = ref<number | null>(null)
const errorText = ref('')

const installedVersions = computed(() =>
  versionStore.versions.filter((version) => version.installed).slice(0, 12)
)

let unlistenProgress: (() => void) | null = null

onMounted(async () => {
  emit('ready', true)
  await refresh()
  try {
    unlistenProgress = await listen<ModpackImportProgress>('modpack_import_progress', (event) => {
      if (!event.payload) return
      const view = describeModpackProgress(event.payload)
      if (view.percent !== null) percent.value = view.percent
      if (view.text) status.value = view.text
    })
  } catch {
    // 浏览器环境没有 Tauri 事件
  }
})

onUnmounted(() => {
  unlistenProgress?.()
  unlistenProgress = null
})

async function refresh() {
  try {
    await versionStore.loadVersions()
  } catch {
    // 版本扫描失败不影响跳步
  }
}

async function rescan() {
  if (loading.value) return
  loading.value = true
  status.value = '正在扫描本机版本...'
  try {
    await refresh()
    status.value =
      installedVersions.value.length > 0
        ? `已发现 ${installedVersions.value.length} 个本地版本`
        : '没有发现本地版本'
    if (installedVersions.value.length > 0) emit('changed')
  } finally {
    loading.value = false
  }
}

async function importPack() {
  if (loading.value) return
  errorText.value = ''
  const filePath = await openFileDialog('选择整合包文件', 'zip,mrpack')
  if (!filePath) return

  loading.value = true
  emit('busy', true)
  percent.value = null
  status.value = '正在解析整合包...'
  try {
    const result = await importModpack(filePath, 'global', true)
    const installed = result?.mods_installed ?? 0
    const errors = Array.isArray(result?.errors) ? result.errors : []
    percent.value = 100
    status.value =
      errors.length > 0
        ? `导入完成：安装 ${installed} 个模组，${errors.length} 个文件失败`
        : `导入完成：安装 ${installed} 个模组`
    await refresh()
    emit('changed')
  } catch (e) {
    errorText.value = (e as Error).message || '导入失败'
    status.value = ''
  } finally {
    loading.value = false
    emit('busy', false)
  }
}

async function importVersion() {
  if (loading.value) return
  errorText.value = ''
  const filePath = await openFileDialog('选择版本归档', 'zip')
  if (!filePath) return

  loading.value = true
  emit('busy', true)
  status.value = '正在读取版本归档...'
  try {
    const info = await inspectVersionArchive(filePath)
    if (info.exists) {
      errorText.value = `版本 ${info.version_id} 已存在，请先在版本管理中删除它再导入`
      status.value = ''
      return
    }
    status.value = `正在导入「${info.name || info.version_id}」...`
    const result = await importVersionArchive(filePath)
    status.value = `版本 ${result.version_id} 导入完成，共恢复 ${result.files_restored} 个文件`
    await refresh()
    emit('changed')
  } catch (e) {
    errorText.value = (e as Error).message || '导入失败'
    status.value = ''
  } finally {
    loading.value = false
    emit('busy', false)
  }
}

function versionIcon(version: { mod_loader?: string | null }) {
  return loaderIcon(version.mod_loader) || MC_ICONS.anvil
}
</script>

<template>
  <div class="step-stack">
    <section class="step-section">
      <h2 class="step-heading">已发现的本地版本</h2>
      <p class="step-desc">启动器会自动扫描游戏目录中已有的版本，也可以手动重新扫描。</p>

      <div v-if="installedVersions.length > 0" class="version-grid">
        <div v-for="version in installedVersions" :key="version.id" class="version-chip">
          <img :src="versionIcon(version)" alt="" class="version-icon" />
          <span class="version-meta">
            <span class="version-name">{{ version.name }}</span>
            <span class="version-sub">{{ version.mod_loader ? version.mod_loader : '原版' }}</span>
          </span>
        </div>
      </div>
      <p v-else class="empty-note">还没有发现本地版本，可以继续导入，或先点击「跳过」稍后再安装。</p>

      <div class="inline-actions">
        <button type="button" class="btn" :disabled="loading" @click="rescan">
          <i :class="loading ? 'pi pi-spin pi-spinner' : 'pi pi-search'"></i>
          重新扫描
        </button>
      </div>
    </section>

    <section class="step-section">
      <h2 class="step-heading">从文件导入</h2>
      <p class="step-desc">支持整合包与启动器导出的版本归档，导入后可以在「版本」页继续管理。</p>
      <div class="choice-list">
        <button type="button" class="choice" :disabled="loading" @click="importPack">
          <span class="choice-icon brand"><i class="pi pi-box"></i></span>
          <span class="choice-main">
            <span class="choice-title">导入整合包</span>
            <span class="choice-sub">.mrpack / .zip，模组会安装到全局实例</span>
          </span>
          <i class="pi pi-angle-right choice-arrow"></i>
        </button>
        <button type="button" class="choice" :disabled="loading" @click="importVersion">
          <span class="choice-icon"><i class="pi pi-file-import"></i></span>
          <span class="choice-main">
            <span class="choice-title">导入版本归档</span>
            <span class="choice-sub">.ztyversion.zip / .zip，恢复完整版本与模组配置</span>
          </span>
          <i class="pi pi-angle-right choice-arrow"></i>
        </button>
      </div>

      <div v-if="loading || status" class="import-status" role="status">
        <div class="status-row">
          <i v-if="loading" class="pi pi-spin pi-spinner"></i>
          <i v-else class="pi pi-check-circle status-ok"></i>
          <span>{{ status || '正在处理...' }}</span>
        </div>
        <div v-if="percent !== null" class="progress-track">
          <div class="progress-fill" :style="{ width: `${percent}%` }"></div>
        </div>
      </div>

      <p v-if="errorText" class="step-error">{{ errorText }}</p>
    </section>
  </div>
</template>

<style scoped>
.step-stack {
  display: flex;
  flex-direction: column;
  gap: 1.5rem;
}

.step-section {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.step-heading {
  margin: 0;
  font-size: 1rem;
  font-weight: 600;
  color: var(--text-primary);
}

.step-desc {
  margin: 0;
  font-size: 0.86rem;
  color: var(--text-secondary);
}

.version-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
  gap: 0.5rem;
  margin-top: 0.25rem;
}

.version-chip {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.55rem 0.7rem;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  min-width: 0;
}

.version-icon {
  width: 26px;
  height: 26px;
  object-fit: contain;
  flex-shrink: 0;
}

.version-meta {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.version-name {
  font-size: 0.82rem;
  font-weight: 600;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.version-sub {
  font-size: 0.7rem;
  color: var(--text-secondary);
}

.empty-note {
  margin: 0.25rem 0 0;
  padding: 0.7rem 0.9rem;
  border-radius: var(--card-radius);
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 0.82rem;
}

.choice-list {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  margin-top: 0.25rem;
}

.choice {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  width: 100%;
  padding: 0.7rem 0.9rem;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.choice:hover:not(:disabled) {
  border-color: color-mix(in srgb, var(--primary) 45%, var(--border));
  background: var(--bg-secondary);
}

.choice:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.choice-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 36px;
  flex-shrink: 0;
  border-radius: 50%;
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.choice-icon.brand {
  background: var(--primary);
  color: #fff;
}

.choice-main {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1;
  gap: 2px;
}

.choice-title {
  font-size: 0.9rem;
  font-weight: 600;
}

.choice-sub {
  font-size: 0.78rem;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.choice-arrow {
  color: var(--text-muted);
}

.inline-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin-top: 0.25rem;
}

.btn {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  padding: 0.45rem 0.8rem;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 0.82rem;
  cursor: pointer;
}

.btn:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.btn:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.import-status {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  padding: 0.75rem 0.9rem;
  border-radius: var(--card-radius);
  background: var(--bg-secondary);
  border: 1px solid var(--border);
}

.status-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 0.82rem;
  color: var(--text-primary);
}

.status-ok {
  color: var(--primary);
}

.progress-track {
  height: 6px;
  border-radius: 3px;
  background: var(--bg-tertiary);
  overflow: hidden;
}

.progress-fill {
  height: 100%;
  border-radius: 3px;
  background: var(--primary);
  transition: width 0.2s ease;
}

.step-error {
  margin: 0.25rem 0 0;
  font-size: 0.8rem;
  color: var(--danger);
}
</style>
