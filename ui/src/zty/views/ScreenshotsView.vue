<template>
  <div class="page-container">
    <div class="page-header">
      <div class="page-header-title">
        <h1 class="page-title page-title-with-icon"><i class="pi pi-image"></i>截图管理</h1>
        <p class="page-subtitle">浏览游戏内截图与悬浮工具箱截图，支持放大预览、打开文件与删除</p>
      </div>
      <div class="header-actions">
        <button class="btn-secondary" @click="loadAll">
          <i class="pi pi-refresh"></i>
          <span>刷新</span>
        </button>
        <button class="btn-secondary" @click="openFolder">
          <i class="pi pi-folder-open"></i>
          <span>打开截图目录</span>
        </button>
      </div>
    </div>

    <div class="shot-toolbar">
      <div class="shot-filter">
        <button
          v-for="option in sourceOptions"
          :key="option.value"
          class="filter-chip"
          :class="{ active: sourceFilter === option.value }"
          @click="sourceFilter = option.value"
        >
          {{ option.label }}
        </button>
      </div>
      <span class="shot-count">共 {{ filtered.length }} 张截图</span>
    </div>

    <p v-if="errorText" class="shot-error">
      <i class="pi pi-exclamation-circle"></i>
      {{ errorText }}
    </p>

    <div v-if="loading" class="shot-empty">
      <i class="pi pi-spin pi-spinner"></i>
      <span>正在读取截图</span>
    </div>

    <div v-else-if="filtered.length === 0" class="shot-empty">
      <i class="pi pi-image"></i>
      <span>还没有截图，在游戏内按 F2 即可截图</span>
    </div>

    <div v-else class="shot-grid">
      <div v-for="shot in filtered" :key="shot.path" class="shot-card" @click="openPreview(shot)">
        <div class="shot-thumb">
          <img v-if="thumbs[shot.path]" :src="thumbs[shot.path]" :alt="shot.name" />
          <div v-else class="shot-thumb-placeholder">
            <i class="pi pi-spin pi-spinner"></i>
          </div>
          <span class="shot-source" :class="`source-${shot.source}`">
            {{ shot.source === 'overlay' ? '悬浮窗' : '游戏' }}
          </span>
        </div>
        <div class="shot-meta">
          <span class="shot-name" :title="shot.name">{{ shot.name }}</span>
          <span class="shot-info">
            {{ shot.width && shot.height ? `${shot.width}×${shot.height} · ` : '' }}{{ formatSize(shot.size) }}
          </span>
          <span class="shot-date">{{ formatDate(shot.modified) }}</span>
        </div>
        <button class="shot-delete" title="删除截图" @click.stop="removeShot(shot)">
          <i class="pi pi-trash"></i>
        </button>
      </div>
    </div>

    <!-- 大图预览 -->
    <div v-if="previewShot" class="modal-overlay" @click.self="closePreview">
      <div class="shot-preview" @click.stop>
        <div class="shot-preview-header">
          <span class="shot-preview-title">{{ previewShot.name }}</span>
          <div class="shot-preview-actions">
            <button class="btn-secondary small" @click="openWithSystem(previewShot)">
              <i class="pi pi-external-link"></i>
              <span>用默认程序打开</span>
            </button>
            <button class="btn-danger small" @click="removeShot(previewShot)">
              <i class="pi pi-trash"></i>
              <span>删除</span>
            </button>
            <button class="close-btn" @click="closePreview">
              <i class="pi pi-times"></i>
            </button>
          </div>
        </div>
        <div class="shot-preview-body">
          <div v-if="previewImage" class="shot-preview-image">
            <img :src="previewImage" :alt="previewShot.name" />
          </div>
          <div v-else class="shot-empty">
            <i class="pi pi-spin pi-spinner"></i>
            <span>正在加载原图</span>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import {
  deleteScreenshot,
  getScreenshotThumbnail,
  listScreenshots,
  openScreenshot,
  openScreenshotsFolder,
  type ScreenshotEntry
} from '@/api'

const shots = ref<ScreenshotEntry[]>([])
const thumbs = reactive<Record<string, string>>({})
const loading = ref(false)
const sourceFilter = ref<'all' | 'game' | 'overlay'>('all')
const errorText = ref('')

const previewShot = ref<ScreenshotEntry | null>(null)
const previewImage = ref('')

const sourceOptions = [
  { value: 'all', label: '全部' },
  { value: 'game', label: '游戏内' },
  { value: 'overlay', label: '悬浮窗' }
] as const

const filtered = computed(() => {
  if (sourceFilter.value === 'all') return shots.value
  return shots.value.filter((shot) => shot.source === sourceFilter.value)
})

function formatSize(bytes: number): string {
  if (!bytes) return '未知大小'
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

async function loadAll() {
  loading.value = true
  errorText.value = ''
  try {
    shots.value = await listScreenshots()
    // 缩略图串行加载, 避免一次性解码几十张大图把界面卡住
    for (const shot of shots.value) {
      if (thumbs[shot.path]) continue
      try {
        thumbs[shot.path] = await getScreenshotThumbnail(shot.path, 360)
      } catch (e) {
        console.warn('读取缩略图失败:', shot.path, e)
      }
    }
  } catch (e) {
    errorText.value = '读取截图失败: ' + (e as Error).message
    shots.value = []
  } finally {
    loading.value = false
  }
}

async function openFolder() {
  try {
    await openScreenshotsFolder()
  } catch (e) {
    errorText.value = '打开截图目录失败: ' + (e as Error).message
  }
}

async function openPreview(shot: ScreenshotEntry) {
  previewShot.value = shot
  previewImage.value = ''
  try {
    previewImage.value = await getScreenshotThumbnail(shot.path, 1600)
  } catch (e) {
    errorText.value = '加载原图失败: ' + (e as Error).message
  }
}

function closePreview() {
  previewShot.value = null
  previewImage.value = ''
}

async function openWithSystem(shot: ScreenshotEntry) {
  try {
    await openScreenshot(shot.path)
  } catch (e) {
    errorText.value = '打开截图失败: ' + (e as Error).message
  }
}

async function removeShot(shot: ScreenshotEntry) {
  if (!confirm(`确定删除截图 ${shot.name} 吗？此操作无法撤销。`)) return
  try {
    await deleteScreenshot(shot.path)
    delete thumbs[shot.path]
    shots.value = shots.value.filter((item) => item.path !== shot.path)
    if (previewShot.value?.path === shot.path) closePreview()
  } catch (e) {
    errorText.value = '删除失败: ' + (e as Error).message
  }
}

onMounted(() => {
  void loadAll()
})
</script>

<style scoped>
.page-container {
  max-width: 1400px;
  margin: 0 auto;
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
.btn-secondary,
.btn-danger {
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

.btn-secondary {
  background: var(--bg-primary);
  border-color: var(--border);
  color: var(--text-primary);
}

.btn-secondary:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.btn-danger {
  background: #dc2626;
  color: #fff;
}

.btn-danger:hover:not(:disabled) {
  background: #b91c1c;
}

.btn-primary:disabled,
.btn-secondary:disabled,
.btn-danger:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-primary i,
.btn-secondary i,
.btn-danger i {
  font-size: 14px;
  color: inherit;
}

.btn-secondary.small,
.btn-danger.small {
  height: 30px;
  padding: 0 10px;
  font-size: 12px;
}

/* 工具条 */
.shot-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 12px;
  margin-bottom: 16px;
}

.shot-filter {
  display: flex;
  gap: 4px;
}

.filter-chip {
  height: 30px;
  padding: 0 10px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.filter-chip:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.filter-chip.active {
  background: var(--accent-soft);
  border-color: var(--accent-line);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.shot-count {
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.shot-error {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0 0 12px;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, var(--danger) 28%, transparent);
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  color: var(--danger-ink);
  font-size: 12px;
}

.shot-error i {
  font-size: 14px;
  color: inherit;
}

/* 缩略图网格 */
.shot-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: 12px;
}

.shot-card {
  position: relative;
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  cursor: pointer;
  transition: border-color 0.15s ease;
}

.shot-card:hover {
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

.shot-thumb {
  position: relative;
  aspect-ratio: 16 / 9;
  background: var(--bg-tertiary);
  display: flex;
  align-items: center;
  justify-content: center;
}

.shot-thumb img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.shot-thumb-placeholder {
  color: var(--text-muted);
  font-size: 16px;
}

/* 来源标签: 统一的深色小标, 不做彩色区分 */
.shot-source {
  position: absolute;
  top: 8px;
  left: 8px;
  padding: 2px 6px;
  border-radius: 4px;
  font-size: 11px;
  line-height: 1.5;
  color: #fff;
  background: rgba(17, 24, 39, 0.72);
}

.shot-source.source-overlay {
  background: rgba(17, 24, 39, 0.72);
}

.shot-meta {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 10px 12px 12px;
}

.shot-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.shot-info,
.shot-date {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.shot-delete {
  position: absolute;
  top: 8px;
  right: 8px;
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 6px;
  background: rgba(17, 24, 39, 0.72);
  color: #fff;
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.15s ease, background-color 0.15s ease;
}

.shot-delete i {
  font-size: 13px;
  color: inherit;
}

.shot-card:hover .shot-delete,
.shot-delete:focus-visible {
  opacity: 1;
}

.shot-delete:hover {
  background: #dc2626;
}

.shot-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 12px;
  padding: 64px 24px;
  color: var(--text-secondary);
  font-size: 13px;
}

.shot-empty i {
  font-size: 24px;
  color: var(--text-muted);
}

/* 大图预览: 去掉封面遮罩与发光, 只留面板和中性底 */
.shot-preview {
  width: min(92vw, 1500px);
  max-height: 90vh;
  display: flex;
  flex-direction: column;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  overflow: hidden;
  box-shadow: var(--shadow-lg);
}

.shot-preview-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--border);
}

.shot-preview-title {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.shot-preview-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.close-btn {
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.close-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.close-btn i {
  font-size: 14px;
  color: inherit;
}

.shot-preview-body {
  flex: 1;
  min-height: 120px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-secondary);
  overflow: auto;
}

.shot-preview-image img {
  max-width: 100%;
  max-height: calc(90vh - 64px);
  display: block;
  object-fit: contain;
}

.modal-overlay {
  position: fixed;
  inset: 0;
  z-index: 1000;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(17, 24, 39, 0.55);
}
</style>
