<template>
  <div class="page-container logs-page">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">运行日志</h1>
        <p class="ax-page-sub">实时查看启动器与游戏日志，定位启动失败、闪退等问题</p>
      </div>
      <div class="header-actions">
        <button class="btn-secondary" @click="reload">
          <i class="pi pi-refresh"></i>
          <span>刷新</span>
        </button>
        <button class="btn-secondary" :class="{ 'btn-active': autoRefresh }" @click="toggleAutoRefresh">
          <i :class="autoRefresh ? 'pi pi-pause' : 'pi pi-play'"></i>
          <span>{{ autoRefresh ? '自动刷新中' : '自动刷新' }}</span>
        </button>
        <button class="btn-secondary" @click="exportCurrentLogs">
          <i class="pi pi-download"></i>
          <span>导出</span>
        </button>
        <button class="btn-danger" :disabled="clearing" @click="clearLogs">
          <i :class="clearing ? 'pi pi-spin pi-spinner' : 'pi pi-trash'"></i>
          <span>清空</span>
        </button>
      </div>
    </header>

    <div class="log-toolbar">
      <label class="toolbar-field">
        <span>日志文件</span>
        <select v-model="selectedFile" class="filter-select" @change="loadContent()">
          <option value="__recent__">最近日志（最新写入）</option>
          <option v-for="file in logFiles" :key="file" :value="file">
            {{ fileLabel(file) }}
          </option>
        </select>
      </label>
      <label class="toolbar-field">
        <span>显示行数</span>
        <input
          v-model.number="lineLimit"
          type="number"
          min="100"
          max="5000"
          step="100"
          class="line-input"
          @change="loadContent()"
        />
      </label>
      <label class="toolbar-field toolbar-check">
        <input v-model="onlyProblems" type="checkbox" />
        <span>只看 WARN / ERROR</span>
      </label>
      <button class="btn-secondary small" @click="copyLogs">
        <i class="pi pi-copy"></i>
        <span>复制</span>
      </button>
      <span class="log-path" :title="selectedFilePath">{{ selectedFilePath }}</span>
    </div>

    <div class="log-viewer" ref="viewerRef">
      <div v-if="loading" class="log-empty">
        <i class="pi pi-spin pi-spinner"></i>
        <span>正在读取日志</span>
      </div>
      <div v-else-if="displayLines.length === 0" class="log-empty">暂无日志内容</div>
      <template v-else>
        <div
          v-for="(line, index) in displayLines"
          :key="index"
          class="log-line"
          :class="levelClass(line)"
        >
          {{ line }}
        </div>
      </template>
    </div>

    <p v-if="errorText" class="log-error">
      <i class="pi pi-exclamation-circle"></i>
      {{ errorText }}
    </p>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, nextTick } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import {
  clearLogsCommand,
  exportLogsCommand,
  getLogFilePathCommand,
  getLogFilesCommand,
  readRecentLogsCommand,
  readSpecificLogFileCommand,
  saveFileDialog
} from '@/api'

const RECENT = '__recent__'

const logFiles = ref<string[]>([])
const selectedFile = ref<string>(RECENT)
const logLines = ref<string[]>([])
const lineLimit = ref(500)
const loading = ref(false)
const clearing = ref(false)
const autoRefresh = ref(false)
const onlyProblems = ref(false)
const logFilePath = ref('')
const errorText = ref('')
const viewerRef = ref<HTMLElement | null>(null)

let timer: ReturnType<typeof setInterval> | null = null

const selectedFilePath = computed(() => {
  if (selectedFile.value === RECENT) return logFilePath.value
  return selectedFile.value
})

/** 只显示 WARN / ERROR 时过滤掉普通信息行 */
const displayLines = computed(() => {
  if (!onlyProblems.value) return logLines.value
  return logLines.value.filter((line) =>
    /(^|\s)(WARN|ERROR|FATAL|panic|error|warn)(\s|:|$)/i.test(line)
  )
})

function shortName(path: string): string {
  const parts = path.split(/[\\/]/)
  return parts[parts.length - 1] || path
}

/** 游戏日志加标记, 便于和启动器日志区分 */
function fileLabel(path: string): string {
  const name = shortName(path)
  return /^game_/i.test(name) ? `游戏 · ${name}` : name
}

/** 按日志级别给行着色 */
function levelClass(line: string): string {
  if (/\bERROR\b|\bFATAL\b|panic/i.test(line)) return 'level-error'
  if (/\bWARN\b/i.test(line)) return 'level-warn'
  if (/\bDEBUG\b|\bTRACE\b/i.test(line)) return 'level-debug'
  return ''
}

async function loadFiles() {
  try {
    logFiles.value = await getLogFilesCommand()
    logFilePath.value = await getLogFilePathCommand()
  } catch (e) {
    errorText.value = '读取日志文件列表失败: ' + (e as Error).message
  }
}

async function loadContent(keepScroll = false) {
  loading.value = true
  errorText.value = ''
  try {
    const lines =
      selectedFile.value === RECENT
        ? await readRecentLogsCommand(lineLimit.value)
        : await readSpecificLogFileCommand(selectedFile.value, lineLimit.value)
    const changed = lines.length !== logLines.value.length
    logLines.value = lines || []
    if (changed && !keepScroll) {
      await nextTick()
      scrollToBottom()
    }
  } catch (e) {
    errorText.value = '读取日志内容失败: ' + (e as Error).message
    logLines.value = []
  } finally {
    loading.value = false
  }
}

function scrollToBottom() {
  const el = viewerRef.value
  if (!el) return
  el.scrollTop = el.scrollHeight
}

async function reload() {
  await loadFiles()
  await loadContent()
}

function toggleAutoRefresh() {
  autoRefresh.value = !autoRefresh.value
  if (timer) {
    clearInterval(timer)
    timer = null
  }
  if (autoRefresh.value) {
    timer = setInterval(() => void loadContent(true), 3000)
  }
}

async function exportCurrentLogs() {
  try {
    const defaultName = `zty-logs-${new Date().toISOString().slice(0, 10)}.zip`
    const path = await saveFileDialog('导出日志', defaultName, 'zip')
    if (!path) return
    await exportLogsCommand(path, true)
    errorText.value = ''
    alert(`日志已导出到: ${path}`)
  } catch (e) {
    errorText.value = '导出日志失败: ' + (e as Error).message
  }
}

async function clearLogs() {
  if (
    !(await askConfirm({
      title: '清空全部日志',
      message: '所有日志文件会被清空，之后无法回看历史记录。',
      confirmText: '清空日志',
      danger: true
    }))
  ) return
  clearing.value = true
  try {
    await clearLogsCommand()
    await reload()
  } catch (e) {
    errorText.value = '清空日志失败: ' + (e as Error).message
  } finally {
    clearing.value = false
  }
}

async function copyLogs() {
  const text = displayLines.value.join('\n')
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
    alert('日志内容已复制到剪贴板')
  } catch (e) {
    errorText.value = '复制失败: ' + (e as Error).message
  }
}

onMounted(async () => {
  await reload()
})

onUnmounted(() => {
  if (timer) clearInterval(timer)
  timer = null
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

.btn-secondary i,
.btn-danger i {
  font-size: 14px;
  color: inherit;
}

.btn-secondary.small {
  height: 30px;
  padding: 0 10px;
  font-size: 12px;
}

.btn-active {
  border-color: var(--accent-line);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

/* 工具条 */
.log-toolbar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px;
  padding: 12px 16px;
  margin-bottom: 12px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}

.toolbar-field {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: var(--text-secondary);
}

.toolbar-check {
  cursor: pointer;
}

.toolbar-check input {
  cursor: pointer;
}

.filter-select,
.line-input {
  height: 32px;
  padding: 0 10px;
  font-family: inherit;
  font-size: 12px;
  color: var(--text-primary);
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: 6px;
  transition: border-color 0.15s ease;
}

.filter-select:focus,
.line-input:focus {
  outline: none;
  border-color: var(--primary);
}

.line-input {
  width: 88px;
  font-family: var(--font-mono);
}

.log-path {
  flex: 1 1 200px;
  min-width: 0;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 日志正文: 等宽, 只保留中性底 */
.log-viewer {
  height: calc(100vh - 280px);
  min-height: 360px;
  overflow: auto;
  padding: 12px 16px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.7;
}

.log-line {
  white-space: pre-wrap;
  word-break: break-all;
  color: var(--text-primary);
}

.level-warn {
  color: var(--warning-ink);
}

.level-error {
  color: var(--danger-ink);
}

.level-debug {
  color: var(--text-muted);
}

.log-empty {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 40px 0;
  color: var(--text-muted);
  font-size: 12px;
}

.log-empty i {
  font-size: 14px;
  color: inherit;
}

.log-error {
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

.log-error i {
  font-size: 14px;
  color: inherit;
}

/* ===== Axolotl 风格重构 ===== */
.ax-page-header {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  padding-bottom: 16px;
  margin-bottom: 16px;
  border-bottom: 1px solid var(--border);
}

.ax-page-heading {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}

.ax-page-title {
  margin: 0;
  font-size: 24px;
  font-weight: 600;
  line-height: 1.1;
  color: var(--text-primary);
}

.ax-page-sub {
  margin: 0;
  max-width: 44rem;
  font-size: 14px;
  line-height: 1.5;
  color: var(--text-secondary);
}

.logs-page .log-toolbar {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.logs-page .filter-select,
.logs-page .line-input {
  background: var(--surface-4);
  border: 1px solid transparent;
  border-radius: var(--radius-md);
}

.logs-page .btn-secondary,
.logs-page .btn-danger {
  height: 36px;
  border-radius: var(--radius-md);
  font-size: 14px;
  font-weight: 600;
}

.logs-page .btn-secondary {
  background: var(--surface-4);
  box-shadow: inset 0 0 0 1px var(--surface-5);
}

.logs-page .btn-secondary:hover:not(:disabled) {
  background: var(--surface-4);
  filter: brightness(var(--hover-brightness, 0.96));
}

.logs-page .log-viewer {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.logs-page .log-error {
  border-radius: 10px;
}
</style>
