<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import { useRoute } from 'vue-router'
import {
  createDirectory,
  deleteFile,
  listDirectory,
  openDirectoryDialog,
  readTextFile,
  writeTextFile
} from '@/api'
import { useVersionStore } from '@/stores/version'

interface DirEntry {
  name: string
  path: string
  isFile: boolean
  size: number
}

const route = useRoute()
const versionStore = useVersionStore()

const STORAGE_KEY = 'zty-file-studio-root'

const rootPath = ref(localStorage.getItem(STORAGE_KEY) || '')
const currentPath = ref('')
const entries = ref<DirEntry[]>([])
const loading = ref(false)
const error = ref('')
const message = ref('')

const editingPath = ref('')
const editingContent = ref('')
const editingDirty = ref(false)
const savingFile = ref(false)

const version = computed(() => {
  const id = String(route.params.id || '')
  return versionStore.versions.find((item) => item.id === id || item.version_id === id) || null
})

const breadcrumbs = computed(() => {
  if (!rootPath.value) return []
  const root = rootPath.value.replace(/[\\/]+$/, '')
  const relative = currentPath.value.startsWith(root)
    ? currentPath.value.slice(root.length).replace(/^[\\/]+/, '')
    : ''
  const parts = relative ? relative.split(/[\\/]/) : []
  const crumbs = [{ name: '实例根目录', path: root }]
  let acc = root
  for (const part of parts) {
    acc = `${acc}\\${part}`
    crumbs.push({ name: part, path: acc })
  }
  return crumbs
})

function normalizeEntry(entry: any): DirEntry {
  return {
    name: entry.name,
    path: entry.path,
    isFile: entry.is_file ?? entry.isFile ?? false,
    size: entry.size || 0
  }
}

async function pickRoot() {
  const picked = await openDirectoryDialog('选择实例目录').catch(() => null)
  if (!picked) return
  rootPath.value = picked
  localStorage.setItem(STORAGE_KEY, picked)
  await openDir(picked)
}

async function openDir(path: string) {
  loading.value = true
  error.value = ''
  try {
    const list = await listDirectory(path)
    currentPath.value = path
    entries.value = (list || [])
      .map(normalizeEntry)
      .sort((a, b) => {
        if (a.isFile !== b.isFile) return a.isFile ? 1 : -1
        return a.name.localeCompare(b.name)
      })
  } catch (e) {
    error.value = e instanceof Error ? e.message : '读取目录失败'
    entries.value = []
  } finally {
    loading.value = false
  }
}

function enter(entry: DirEntry) {
  if (entry.isFile) {
    void openFile(entry)
    return
  }
  void openDir(entry.path)
}

async function goUp() {
  if (!breadcrumbs.value.length) return
  const parent = breadcrumbs.value[breadcrumbs.value.length - 2]
  if (parent) await openDir(parent.path)
}

async function openFile(entry: DirEntry) {
  const isText = /\.(json|txt|log|cfg|toml|yaml|yml|properties|mcmeta|md|js|ts|xml|ini)$/i.test(
    entry.name
  )
  if (!isText) {
    error.value = '该文件类型不支持文本编辑'
    return
  }
  try {
    editingContent.value = await readTextFile(entry.path)
    editingPath.value = entry.path
    editingDirty.value = false
    error.value = ''
  } catch (e) {
    error.value = e instanceof Error ? e.message : '读取文件失败'
  }
}

async function saveFile() {
  if (!editingPath.value) return
  savingFile.value = true
  try {
    await writeTextFile(editingPath.value, editingContent.value)
    editingDirty.value = false
    message.value = '文件已保存'
    setTimeout(() => (message.value = ''), 1800)
  } catch (e) {
    error.value = e instanceof Error ? e.message : '保存失败'
  } finally {
    savingFile.value = false
  }
}

async function addFolder() {
  const name = window.prompt('新文件夹名称')
  if (!name) return
  try {
    await createDirectory(`${currentPath.value}\\${name}`)
    await openDir(currentPath.value)
  } catch (e) {
    error.value = e instanceof Error ? e.message : '创建失败'
  }
}

async function removeEntry(entry: DirEntry) {
  if (
    !(await askConfirm({
      title: `删除「${entry.name}」`,
      message: '文件会从实例目录中移除，此操作不可撤销。',
      confirmText: '删除',
      danger: true
    }))
  ) return
  try {
    await deleteFile(entry.path)
    await openDir(currentPath.value)
  } catch (e) {
    error.value = e instanceof Error ? e.message : '删除失败'
  }
}

function formatSize(bytes: number) {
  if (!bytes) return ''
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(0)} KB`
  return `${bytes} B`
}

function fileIcon(entry: DirEntry) {
  if (!entry.isFile) return 'pi pi-folder'
  if (/\.(jar)$/i.test(entry.name)) return 'pi pi-box'
  if (/\.(png|jpg|jpeg)$/i.test(entry.name)) return 'pi pi-image'
  if (/\.(json|toml|cfg|properties)$/i.test(entry.name)) return 'pi pi-cog'
  return 'pi pi-file'
}

function closeEditor() {
  editingPath.value = ''
  editingContent.value = ''
  editingDirty.value = false
}

onMounted(async () => {
  await versionStore.loadVersions().catch(() => {})
  if (rootPath.value) await openDir(rootPath.value)
})
</script>

<template>
  <div class="ax-page ax-page-wide">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">文件工作室</h1>
        <p class="ax-page-sub">
          {{ version ? (version.display_name || version.name || version.version_id) : '浏览并编辑实例文件' }}
        </p>
      </div>
      <div class="ax-header-actions">
        <button class="ax-btn ghost" @click="pickRoot">
          <i class="pi pi-folder-open"></i>
          <span>{{ rootPath ? '更换目录' : '选择实例目录' }}</span>
        </button>
        <button class="ax-btn" :disabled="!currentPath" @click="addFolder">
          <i class="pi pi-folder"></i>
          <span>新建文件夹</span>
        </button>
      </div>
    </header>

    <div v-if="message" class="ax-toast ok">{{ message }}</div>
    <div v-if="error" class="ax-toast err">{{ error }}</div>

    <div v-if="!rootPath" class="ax-empty" style="min-height: 40vh">
      <i class="pi pi-folder-open"></i>
      <span>先选择一个实例目录, 即可在这里浏览和编辑文件</span>
      <button class="ax-btn primary" @click="pickRoot">选择实例目录</button>
    </div>

    <template v-else>
      <div class="file-toolbar">
        <button class="ax-btn tiny ghost" :disabled="breadcrumbs.length <= 1" @click="goUp">
          <i class="pi pi-arrow-left"></i>
        </button>
        <nav class="file-crumbs">
          <button
            v-for="crumb in breadcrumbs"
            :key="crumb.path"
            class="file-crumb"
            @click="openDir(crumb.path)"
          >
            {{ crumb.name }}
          </button>
        </nav>
      </div>

      <div class="file-layout">
        <section class="ax-card file-list">
          <div v-if="loading" class="ax-empty small">
            <i class="pi pi-spin pi-spinner"></i>
            <span>正在读取</span>
          </div>
          <div v-else-if="entries.length" class="file-rows">
            <article
              v-for="entry in entries"
              :key="entry.path"
              class="file-row"
              :class="{ active: editingPath === entry.path }"
              @click="enter(entry)"
            >
              <img
                v-if="!entry.isFile && entry.name === 'mods'"
                src="/axolotl-icons/instances/grass-block.webp"
                alt=""
                class="file-row-icon-img"
              />
              <i v-else :class="fileIcon(entry)" class="file-row-icon"></i>
              <span class="file-row-name">{{ entry.name }}</span>
              <span class="file-row-size">{{ formatSize(entry.size) }}</span>
              <button class="file-row-del" title="删除" @click.stop="removeEntry(entry)">
                <i class="pi pi-trash"></i>
              </button>
            </article>
          </div>
          <div v-else class="ax-empty small">
            <i class="pi pi-inbox"></i>
            <span>目录为空</span>
          </div>
        </section>

        <section class="ax-card file-editor">
          <div class="ax-card-head">
            <h3>{{ editingPath ? editingPath.split(/[\\/]/).pop() : '文件编辑' }}</h3>
            <div class="file-editor-actions">
              <button v-if="editingPath" class="ax-btn tiny ghost" @click="closeEditor">关闭</button>
              <button
                v-if="editingPath"
                class="ax-btn tiny primary"
                :disabled="savingFile"
                @click="saveFile"
              >
                <i :class="savingFile ? 'pi pi-spin pi-spinner' : 'pi pi-save'"></i>
                <span>保存</span>
              </button>
            </div>
          </div>
          <textarea
            v-if="editingPath"
            v-model="editingContent"
            class="file-textarea"
            spellcheck="false"
            @input="editingDirty = true"
          ></textarea>
          <div v-else class="ax-empty small">
            <i class="pi pi-pencil"></i>
            <span>点击左侧文本文件即可编辑</span>
          </div>
          <span v-if="editingDirty" class="file-dirty">未保存</span>
        </section>
      </div>
    </template>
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

.file-toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
}

.file-crumbs {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-wrap: wrap;
}

.file-crumb {
  border: none;
  background: transparent;
  color: var(--text-muted);
  font-family: inherit;
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
  padding: 2px 6px;
  border-radius: 6px;
}

.file-crumb:hover {
  background: var(--surface-3);
  color: var(--text-primary);
}

.file-layout {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1.1fr);
  gap: 14px;
  align-items: start;
}

.file-rows {
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-height: 62vh;
  overflow-y: auto;
}

.file-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7px 10px;
  border-radius: var(--ctl-radius);
  cursor: pointer;
}

.file-row:hover {
  background: var(--surface-3);
}

.file-row.active {
  background: var(--accent-soft);
}

.file-row-icon {
  width: 18px;
  text-align: center;
  color: var(--text-muted);
}

.file-row-icon-img {
  width: 18px;
  height: 18px;
  object-fit: contain;
}

.file-row-name {
  flex: 1;
  min-width: 0;
  font-size: 13px;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.file-row-size {
  font-size: 11.5px;
  color: var(--text-muted);
}

.file-row-del {
  border: none;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.15s ease;
}

.file-row:hover .file-row-del {
  opacity: 1;
}

.file-row-del:hover {
  color: var(--danger);
}

.file-editor {
  display: flex;
  flex-direction: column;
  gap: 10px;
  position: sticky;
  top: 0;
}

.file-editor-actions {
  display: flex;
  gap: 6px;
}

.file-textarea {
  width: 100%;
  min-height: 52vh;
  padding: 12px;
  border-radius: var(--ctl-radius);
  border: 1px solid var(--surface-5);
  background: var(--surface-3);
  color: var(--text-primary);
  font-family: var(--font-mono);
  font-size: 12.5px;
  line-height: 1.6;
  resize: vertical;
  outline: none;
  white-space: pre;
}

.file-textarea:focus {
  border-color: var(--primary);
}

.file-dirty {
  font-size: 11.5px;
  color: var(--warning-ink);
}

@media (max-width: 900px) {
  .file-layout {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>