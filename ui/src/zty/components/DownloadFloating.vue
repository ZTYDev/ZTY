<template>
  <template v-if="visibleTasks.length > 0">
    <!-- 圆形 Z 悬浮按钮: 背景使用设置中的主题色, 字母固定白色 -->
    <button
      class="zty-download-fab"
      :style="fabStyle"
      :title="activeCount > 0 ? `正在下载 ${activeCount} 项, 点击查看` : '下载任务已完成, 点击查看'"
      aria-label="下载任务"
      @pointerdown="onPointerDown"
      @pointermove="onPointerMove"
      @pointerup="onPointerUp"
      @pointercancel="onPointerCancel"
      @click="onFabClick"
    >
      <span class="zty-download-fab-letter">Z</span>
      <span v-if="activeCount > 0" class="zty-download-fab-badge active">{{ activeCount }}</span>
      <span v-else class="zty-download-fab-badge done"><i class="pi pi-check"></i></span>
    </button>

    <!-- 点击遮罩关闭面板 -->
    <div v-if="panelOpen" class="zty-download-backdrop" @click="panelOpen = false"></div>

    <Transition name="zty-download-panel">
      <div v-if="panelOpen" class="zty-download-panel" :style="panelStyle">
        <div class="zty-download-panel-header">
          <span class="zty-download-panel-title">
            下载任务
            <small v-if="activeCount > 0">{{ activeCount }} 项进行中</small>
          </span>
          <button
            v-if="hasFinishedTasks"
            class="zty-download-panel-clear"
            title="移除所有已结束的任务"
            @click="clearFinishedTasks"
          >
            清除已结束
          </button>
          <button class="zty-download-panel-close" title="关闭" @click="panelOpen = false">
            <i class="pi pi-times"></i>
          </button>
        </div>

        <div class="zty-download-task-list">
          <div v-for="task in orderedTasks" :key="task.id" class="zty-download-task">
            <div class="zty-download-task-head">
              <span class="zty-download-task-name" :title="task.name">{{ task.name }}</span>
              <span class="zty-download-task-status" :class="task.status">
                {{ statusText(task.status, task.kind) }}
              </span>
              <button
                v-if="task.status !== 'downloading'"
                class="zty-download-task-dismiss"
                title="移除"
                @click="dismissTask(task.id)"
              >
                <i class="pi pi-times"></i>
              </button>
            </div>

            <div class="zty-download-task-track">
              <div
                class="zty-download-task-fill"
                :class="task.status"
                :style="{ width: `${task.progress}%` }"
              ></div>
            </div>

            <div class="zty-download-task-meta">
              <span>{{ kindText(task.kind) }}</span>
              <span v-if="task.status === 'downloading' && task.speed" class="zty-download-task-speed">
                {{ formatSpeed(task.speed) }}
                <template v-if="task.eta"> · 剩余 {{ formatEta(task.eta) }}</template>
              </span>
              <span v-else-if="task.status === 'paused'" class="zty-download-task-speed">已暂停</span>
              <span class="zty-download-task-percent">{{ Math.round(task.progress) }}%</span>
            </div>

            <div
              v-if="task.status === 'downloading' || task.status === 'paused'"
              class="zty-download-task-actions"
            >
              <button
                v-if="task.kind === 'game'"
                class="zty-download-task-btn"
                @click="togglePause(task)"
              >
                <i :class="task.status === 'paused' ? 'pi pi-play' : 'pi pi-pause'"></i>
                {{ task.status === 'paused' ? '继续' : '暂停' }}
              </button>
              <button
                v-if="task.kind === 'game' || task.kind === 'java' || task.kind === 'launch'"
                class="zty-download-task-btn danger"
                @click="cancelTask(task)"
              >
                <i class="pi pi-times-circle"></i>
                取消
              </button>
            </div>

            <div v-if="task.status === 'failed'" class="zty-download-task-actions">
              <button class="zty-download-task-btn" @click="retryTask(task)">
                <i class="pi pi-replay"></i>
                前往重试
              </button>
            </div>

            <p v-if="task.status === 'failed' && task.detail" class="zty-download-task-error">
              {{ task.detail }}
            </p>
          </div>
        </div>
      </div>
    </Transition>
  </template>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  cancelDownload,
  cancelJavaDownload,
  pauseDownload,
  resumeDownload
} from '@/api'
import { cancelGameLaunch } from '@/api/gameLaunch'
import {
  useDownloadCenterStore,
  type DownloadKind,
  type DownloadStatus,
  type DownloadTask
} from '@/stores/downloadCenter'

const route = useRoute()
const router = useRouter()
const store = useDownloadCenterStore()

const FAB_SIZE = 54
const MARGIN = 20
const PANEL_WIDTH = 320

const panelOpen = ref(false)
const pos = ref({ x: 0, y: 0 })
const dragging = ref(false)
let dragState: {
  pointerId: number
  startX: number
  startY: number
  originX: number
  originY: number
  moved: boolean
} | null = null
// 拖动结束后浏览器仍会派发 click, 用它避免误触发面板
let suppressClick = false

// 进行中的任务(下载/暂停)始终展示, 保证回到主界面后也能看到悬浮窗;
// 已结束的任务只在离开发起页或用户主动后台化后展示, 避免与发起页自带的进度弹窗重复
const visibleTasks = computed(() =>
  store.tasks.filter((task) => {
    // 启动游戏任务: 只有用户点击"最小化到后台"后才展示, 避免与页面内启动弹窗重复
    if (task.hiddenUntilBackground && !task.background) return false
    if (task.status === 'downloading' || task.status === 'paused') return true
    return task.background || route.path !== task.origin
  })
)

// 进行中的排在前面, 其次按更新时间倒序
const orderedTasks = computed(() =>
  [...visibleTasks.value].sort((a, b) => {
    if (isActive(a) && !isActive(b)) return -1
    if (!isActive(a) && isActive(b)) return 1
    return b.updatedAt - a.updatedAt
  })
)

const activeCount = computed(() => visibleTasks.value.filter(isActive).length)

/** 是否存在已结束的任务 (用于显示"清除已结束"按钮) */
const hasFinishedTasks = computed(() => visibleTasks.value.some((task) => !isActive(task)))

/** 清空所有已结束的任务 (进行中/暂停中的保留) */
function clearFinishedTasks() {
  for (const task of visibleTasks.value) {
    if (!isActive(task)) store.dismiss(task.id)
  }
}

/**
 * 失败任务: 跳回发起页面重试。
 * 重试参数 (版本 ID / 实例 / 下载源等) 只存在于发起页的表单上下文里,
 * 因此这里不做"凭空重发", 而是引导用户回到原页面。
 */
function retryTask(task: DownloadTask) {
  store.dismiss(task.id)
  panelOpen.value = false
  router.push(task.origin)
}

function isActive(task: DownloadTask) {
  return task.status === 'downloading' || task.status === 'paused'
}

const fabStyle = computed(() => ({
  left: `${pos.value.x}px`,
  top: `${pos.value.y}px`
}))

const panelStyle = computed(() => {
  let left = pos.value.x + FAB_SIZE - PANEL_WIDTH
  if (left < MARGIN) left = pos.value.x
  left = Math.min(Math.max(left, MARGIN), window.innerWidth - PANEL_WIDTH - MARGIN)

  const nearBottom = pos.value.y > window.innerHeight / 2
  if (nearBottom) {
    return {
      left: `${left}px`,
      bottom: `${window.innerHeight - pos.value.y + 8}px`,
      width: `${PANEL_WIDTH}px`
    }
  }
  return {
    left: `${left}px`,
    top: `${pos.value.y + FAB_SIZE + 8}px`,
    width: `${PANEL_WIDTH}px`
  }
})

function statusText(status: DownloadStatus, kind: DownloadKind) {
  if (kind === 'launch') {
    switch (status) {
      case 'downloading':
        return '启动中'
      case 'paused':
        return '已暂停'
      case 'completed':
        return '启动完成'
      case 'failed':
        return '启动失败'
      case 'cancelled':
        return '已取消'
    }
  }
  switch (status) {
    case 'downloading':
      return '下载中'
    case 'paused':
      return '已暂停'
    case 'completed':
      return '已完成'
    case 'failed':
      return '失败'
    case 'cancelled':
      return '已取消'
  }
}

/** 字节大小格式化 */
function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

function formatSpeed(bytesPerSec: number): string {
  return `${formatSize(bytesPerSec)}/s`
}

function formatEta(seconds: number): string {
  if (seconds < 60) return `${seconds}秒`
  if (seconds < 3600) return `${Math.floor(seconds / 60)}分${seconds % 60}秒`
  return `${Math.floor(seconds / 3600)}小时${Math.floor((seconds % 3600) / 60)}分`
}

/** 版本下载任务 id 形如 game:<version_id> */
function versionIdOf(task: DownloadTask): string {
  return task.id.replace(/^game:/, '')
}

/** 暂停 / 继续 (仅版本下载支持) */
async function togglePause(task: DownloadTask) {
  const versionId = versionIdOf(task)
  if (task.status === 'paused') {
    store.updateTask(task.id, { status: 'downloading' })
    try {
      await resumeDownload(versionId)
    } catch (e) {
      console.error('恢复下载失败:', e)
    }
    return
  }
  store.updateTask(task.id, { status: 'paused', speed: 0, eta: 0 })
  try {
    await pauseDownload(versionId)
  } catch (e) {
    console.error('暂停下载失败:', e)
  }
}

/** 取消任务 */
async function cancelTask(task: DownloadTask) {
  try {
    if (task.kind === 'game') {
      await cancelDownload(versionIdOf(task))
    } else if (task.kind === 'java') {
      await cancelJavaDownload()
    } else if (task.kind === 'launch') {
      await cancelGameLaunch()
    }
  } catch (e) {
    console.error('取消下载失败:', e)
  }
  // Java 下载/启动游戏取消后没有独立的任务终态事件, 这里直接标记为已取消
  if (task.kind === 'java' || task.kind === 'launch') {
    store.finishTask(task.id, 'cancelled')
  }
}

function kindText(kind: DownloadKind) {
  switch (kind) {
    case 'game':
      return '游戏版本'
    case 'mod':
      return '模组'
    case 'java':
      return 'Java'
    case 'launch':
      return '启动游戏'
  }
}

function clampPosition(x: number, y: number) {
  const maxX = Math.max(MARGIN, window.innerWidth - FAB_SIZE - MARGIN)
  const maxY = Math.max(MARGIN, window.innerHeight - FAB_SIZE - MARGIN)
  return {
    x: Math.min(Math.max(x, MARGIN), maxX),
    y: Math.min(Math.max(y, MARGIN), maxY)
  }
}

function savePosition() {
  try {
    localStorage.setItem('zty-download-fab-pos', JSON.stringify(pos.value))
  } catch {
    // 忽略隐私模式下的存储失败
  }
}

function restorePosition() {
  try {
    const raw = localStorage.getItem('zty-download-fab-pos')
    if (raw) {
      const parsed = JSON.parse(raw)
      if (typeof parsed?.x === 'number' && typeof parsed?.y === 'number') {
        pos.value = clampPosition(parsed.x, parsed.y)
        return
      }
    }
  } catch {
    // 忽略解析失败
  }
  pos.value = clampPosition(
    window.innerWidth - FAB_SIZE - 24,
    window.innerHeight - FAB_SIZE - 88
  )
}

function onResize() {
  pos.value = clampPosition(pos.value.x, pos.value.y)
}

function onPointerDown(event: PointerEvent) {
  if (event.button !== 0) return
  const target = event.currentTarget as HTMLElement
  target.setPointerCapture(event.pointerId)
  dragging.value = false
  dragState = {
    pointerId: event.pointerId,
    startX: event.clientX,
    startY: event.clientY,
    originX: pos.value.x,
    originY: pos.value.y,
    moved: false
  }
}

function onPointerMove(event: PointerEvent) {
  if (!dragState || dragState.pointerId !== event.pointerId) return
  const dx = event.clientX - dragState.startX
  const dy = event.clientY - dragState.startY
  if (!dragState.moved && Math.abs(dx) < 4 && Math.abs(dy) < 4) return

  dragState.moved = true
  dragging.value = true
  pos.value = clampPosition(dragState.originX + dx, dragState.originY + dy)
}

function onPointerUp(event: PointerEvent) {
  if (!dragState || dragState.pointerId !== event.pointerId) return
  const wasMoved = dragState.moved
  dragState = null
  dragging.value = false
  if (wasMoved) {
    savePosition()
    suppressClick = true
  }
}

/** 点击(未拖动)时展开/收起任务面板 */
function onFabClick() {
  if (suppressClick) {
    suppressClick = false
    return
  }
  panelOpen.value = !panelOpen.value
}

function onPointerCancel() {
  dragState = null
  dragging.value = false
}

function dismissTask(id: string) {
  store.dismiss(id)
  if (visibleTasks.value.length === 0) {
    panelOpen.value = false
  }
}

onMounted(() => {
  restorePosition()
  window.addEventListener('resize', onResize)
})

// 离开下载页后完成的任务保留在悬浮窗中, 直到用户确认
function preserveFinishedTasks() {
  for (const task of store.tasks) {
    if (
      task.status !== 'downloading' &&
      !task.background &&
      route.path !== task.origin
    ) {
      store.setBackground(task.id)
    }
  }
}

watch(
  () => store.tasks.map((task) => `${task.id}:${task.status}`).join('|'),
  preserveFinishedTasks,
  { flush: 'post' }
)

watch(() => route.path, preserveFinishedTasks, { flush: 'post' })

onUnmounted(() => {
  window.removeEventListener('resize', onResize)
})
</script>

<style scoped>
.zty-download-fab {
  position: fixed;
  z-index: 4000;
  width: 54px;
  height: 54px;
  border-radius: var(--panel-radius, 14px);
  border: none;
  background: var(--primary, #3b82f6);
  color: #ffffff;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: grab;
  touch-action: none;
  user-select: none;
  box-shadow: var(--shadow-lg, 0 12px 32px -12px rgb(0 0 0 / 0.28));
  transition: background-color 0.15s ease;
}

.zty-download-fab:hover {
  background: var(--primary-dark, #2563eb);
}

.zty-download-fab:active {
  cursor: grabbing;
}

.zty-download-fab-letter {
  font-size: 20px;
  font-weight: 600;
  line-height: 1;
  color: #ffffff;
}

.zty-download-fab-badge {
  position: absolute;
  top: -4px;
  right: -4px;
  min-width: 18px;
  height: 18px;
  padding: 0 4px;
  border-radius: 4px;
  background: var(--bg-primary, #ffffff);
  color: var(--primary, #3b82f6);
  border: 1px solid var(--border, #e5e7eb);
  font-size: 11px;
  font-weight: 500;
  line-height: 16px;
  text-align: center;
  font-family: var(--font-mono, ui-monospace, Consolas, monospace);
}

.zty-download-fab-badge i {
  font-size: 9px;
}

.zty-download-fab-badge.done {
  color: var(--success-ink, #047857);
}

.zty-download-backdrop {
  position: fixed;
  inset: 0;
  z-index: 3999;
  background: transparent;
}

.zty-download-panel {
  position: fixed;
  z-index: 4001;
  max-height: 60vh;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  padding: 14px;
  border-radius: var(--panel-radius, 14px);
  border: 1px solid var(--border, #e5e7eb);
  background: var(--bg-primary, #ffffff);
  color: var(--text-primary, #111827);
  box-shadow: var(--shadow-lg, 0 12px 32px -12px rgb(0 0 0 / 0.28));
}

.zty-download-panel-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--border, #e5e7eb);
}

.zty-download-panel-title {
  display: flex;
  align-items: baseline;
  gap: 6px;
  font-size: 13px;
  font-weight: 600;
}

.zty-download-panel-title small {
  font-size: 11px;
  font-weight: 500;
  color: var(--text-secondary, #6b7280);
}

.zty-download-panel-clear {
  height: 24px;
  padding: 0 8px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary, #6b7280);
  font-family: inherit;
  font-size: 11px;
  font-weight: 500;
  cursor: pointer;
  white-space: nowrap;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.zty-download-panel-clear:hover {
  background: var(--bg-tertiary, #f3f4f6);
  color: var(--text-primary, #111827);
}

.zty-download-panel-close {
  width: 24px;
  height: 24px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary, #6b7280);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 11px;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.zty-download-panel-close:hover {
  background: var(--bg-tertiary, #f3f4f6);
  color: var(--text-primary, #111827);
}

.zty-download-task-list {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding-top: 10px;
  overflow-y: auto;
}

.zty-download-task-head {
  display: flex;
  align-items: center;
  gap: 6px;
}

.zty-download-task-name {
  flex: 1;
  min-width: 0;
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.zty-download-task-status {
  flex-shrink: 0;
  font-size: 11px;
  font-weight: 500;
  color: var(--text-secondary, #6b7280);
}

.zty-download-task-status.completed {
  color: var(--success-ink, #047857);
}

.zty-download-task-status.failed {
  color: var(--danger-ink, #b91c1c);
}

.zty-download-task-status.cancelled {
  color: var(--text-muted, #9ca3af);
}

.zty-download-task-status.paused {
  color: var(--warning-ink, #b45309);
}

.zty-download-task-dismiss {
  flex-shrink: 0;
  width: 20px;
  height: 20px;
  border: none;
  border-radius: 4px;
  background: transparent;
  color: var(--text-muted, #9ca3af);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 10px;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.zty-download-task-dismiss:hover {
  background: var(--bg-tertiary, #f3f4f6);
  color: var(--text-primary, #111827);
}

.zty-download-task-track {
  margin-top: 6px;
  height: 6px;
  border-radius: 3px;
  background: var(--bg-tertiary, #f3f4f6);
  overflow: hidden;
}

.zty-download-task-fill {
  height: 100%;
  border-radius: 3px;
  background: var(--primary, #3b82f6);
  transition: width 0.2s ease;
}

.zty-download-task-fill.completed {
  background: var(--success, #10b981);
}

.zty-download-task-fill.failed {
  background: var(--danger, #ef4444);
}

.zty-download-task-fill.cancelled {
  background: var(--text-muted, #9ca3af);
}

.zty-download-task-fill.paused {
  background: var(--warning, #f59e0b);
}

.zty-download-task-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  margin-top: 4px;
  font-size: 11px;
  color: var(--text-secondary, #6b7280);
}

.zty-download-task-speed {
  flex: 1;
  text-align: center;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  font-family: var(--font-mono, ui-monospace, Consolas, monospace);
}

.zty-download-task-percent {
  flex-shrink: 0;
  font-family: var(--font-mono, ui-monospace, Consolas, monospace);
  font-variant-numeric: tabular-nums;
}

.zty-download-task-actions {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
  margin-top: 6px;
}

.zty-download-task-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 28px;
  padding: 0 10px;
  border-radius: var(--ctl-radius, 8px);
  border: 1px solid var(--border, #e5e7eb);
  background: transparent;
  color: var(--text-primary, #111827);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.zty-download-task-btn:hover {
  background: var(--bg-tertiary, #f3f4f6);
  border-color: color-mix(in srgb, var(--text-muted, #9ca3af) 45%, transparent);
}

.zty-download-task-btn i {
  font-size: 11px;
}

.zty-download-task-btn.danger {
  color: var(--danger-ink, #b91c1c);
  border-color: color-mix(in srgb, var(--danger, #ef4444) 34%, transparent);
}

.zty-download-task-btn.danger:hover {
  background: color-mix(in srgb, var(--danger, #ef4444) 8%, transparent);
  border-color: color-mix(in srgb, var(--danger, #ef4444) 50%, transparent);
}

.zty-download-task-error {
  margin: 4px 0 0;
  font-size: 11px;
  line-height: 1.5;
  color: var(--danger-ink, #b91c1c);
  word-break: break-all;
}

.zty-download-panel-enter-active,
.zty-download-panel-leave-active {
  transition: opacity 0.15s ease, transform 0.15s ease;
}

.zty-download-panel-enter-from,
.zty-download-panel-leave-to {
  opacity: 0;
  transform: translateY(4px);
}
</style>
