<template>
  <div class="overlay-root">
    <!-- 收起状态: 横向椭圆悬浮条 (可拖动) -->
    <div
      v-if="!expanded"
      class="overlay-pill"
      @pointerdown="beginWindowDrag"
      @click="handlePillClick"
    >
      <span class="pill-orb"><i class="pi pi-bolt"></i></span>
      <span class="pill-title">ZTY 悬浮工具箱</span>
      <span class="pill-divider"></span>
      <span class="pill-music" :class="{ active: music.playing }">
        <i :class="music.playing ? 'pi pi-volume-up' : 'pi pi-volume-off'"></i>
        <span class="pill-music-name">{{ music.playing ? music.title : '音乐未播放' }}</span>
      </span>
      <span class="pill-stat">{{ gameMemoryText }}</span>
      <span class="pill-hotkey">Ctrl+Shift+Z</span>
    </div>

    <!-- 展开状态: 完整面板 -->
    <div v-else class="overlay-panel">
      <header class="panel-header" @pointerdown="beginWindowDrag">
        <div class="panel-title">
          <i class="pi pi-bolt"></i>
          <span>ZTY 悬浮工具箱</span>
        </div>
        <div class="panel-actions">
          <button title="收起" @click="collapsePanel"><i class="pi pi-chevron-up"></i></button>
          <button title="隐藏悬浮窗" @click="hideOverlay"><i class="pi pi-times"></i></button>
        </div>
      </header>

      <section class="stat-grid">
        <div class="stat-card">
          <span class="stat-label">FPS</span>
          <span class="stat-value">{{ fpsText }}</span>
          <span v-if="fps === null" class="stat-hint">游戏内 F3 查看</span>
        </div>
        <div class="stat-card">
          <span class="stat-label">游戏内存</span>
          <span class="stat-value">{{ gameMemoryText }}</span>
        </div>
        <div class="stat-card">
          <span class="stat-label">系统内存</span>
          <span class="stat-value">{{ memoryPercentText }}</span>
        </div>
        <div class="stat-card">
          <span class="stat-label">CPU</span>
          <span class="stat-value">{{ cpuPercentText }}</span>
        </div>
        <div class="stat-card">
          <span class="stat-label">本次游玩</span>
          <span class="stat-value">{{ sessionDurationText }}</span>
          <span v-if="!sessionActive" class="stat-hint">游戏未运行</span>
        </div>
      </section>

      <section class="music-card">
        <div class="music-info">
          <i :class="music.playing ? 'pi pi-volume-up' : 'pi pi-volume-off'"></i>
          <span class="music-name">{{ music.title }}</span>
        </div>
        <div class="music-controls">
          <button title="上一首" @click="musicAction('music-prev')">
            <i class="pi pi-step-backward"></i>
          </button>
          <button class="primary" :title="music.playing ? '暂停' : '播放'" @click="musicAction('music-toggle')">
            <i :class="music.playing ? 'pi pi-pause' : 'pi pi-play'"></i>
          </button>
          <button title="下一首" @click="musicAction('music-next')">
            <i class="pi pi-step-forward"></i>
          </button>
        </div>
      </section>

      <section class="action-grid">
        <button @click="openAiPanel"><i class="pi pi-android"></i> 问 AI</button>
        <button @click="takeScreenshot"><i class="pi pi-camera"></i> 一键截图</button>
        <button @click="toggleMods"><i class="pi pi-th-large"></i> 模组列表</button>
      </section>

      <section v-if="showMods" class="mod-list">
        <div v-if="modsLoading" class="mod-empty">加载中</div>
        <div v-else-if="mods.length === 0" class="mod-empty">暂无模组</div>
        <div v-for="mod in mods" :key="mod.mod_id" class="mod-item">
          <span class="mod-name">{{ mod.display_name || mod.mod_id }}</span>
          <span class="mod-state" :class="{ on: mod.enabled }">{{ mod.enabled ? '启用' : '禁用' }}</span>
        </div>
      </section>

      <footer class="hotkey-list">
        <span><kbd>Ctrl+Shift+Z</kbd> 显示/隐藏</span>
        <span><kbd>Ctrl+Shift+←/→</kbd> 切歌</span>
        <span><kbd>Ctrl+Shift+Space</kbd> 播放/暂停</span>
        <span><kbd>Ctrl+Shift+S</kbd> 截图</span>
      </footer>

      <Transition name="overlay-toast">
        <div v-if="toast" class="overlay-toast">{{ toast }}</div>
      </Transition>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event'

interface MusicState {
  title: string
  playing: boolean
  enabled: boolean
  loading: boolean
}

interface ModItem {
  mod_id: string
  display_name: string | null
  enabled: boolean
}

const expanded = ref(false)
const music = ref<MusicState>({ title: '未播放', playing: false, enabled: false, loading: false })
const fps = ref<number | null>(null)
const gameMemory = ref<number | null>(null)
const gameCpu = ref<number | null>(null)
const systemMemoryPercent = ref(0)
const systemCpu = ref(0)
const mods = ref<ModItem[]>([])
const modsLoading = ref(false)
const showMods = ref(false)
const toast = ref('')

let toastTimer: ReturnType<typeof setTimeout> | null = null
let statsTimer: ReturnType<typeof setInterval> | null = null
const unlisteners: UnlistenFn[] = []

const fpsText = computed(() => (fps.value === null ? '—' : String(fps.value)))
const gameMemoryText = computed(() => {
  if (gameMemory.value === null) return '—'
  const mb = gameMemory.value / 1024 / 1024
  if (mb >= 1024) return `${(mb / 1024).toFixed(1)} GB`
  return `${Math.round(mb)} MB`
})
const memoryPercentText = computed(() => `${Math.round(systemMemoryPercent.value)}%`)
const cpuPercentText = computed(() => {
  const value = gameCpu.value !== null ? gameCpu.value : systemCpu.value
  return `${Math.round(value)}%`
})

/** 本次游玩时长: 以"检测到游戏进程"为起点, 进程消失后清零 */
const sessionStart = ref<number | null>(null)
let sessionTimer: ReturnType<typeof setInterval> | null = null
const sessionSeconds = ref(0)
const sessionActive = computed(() => sessionStart.value !== null)

const sessionDurationText = computed(() => {
  if (sessionStart.value === null) return '—'
  const total = sessionSeconds.value
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  const pad = (n: number) => String(n).padStart(2, '0')
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`
})

function tickSessionDuration() {
  if (sessionStart.value === null) {
    sessionSeconds.value = 0
    return
  }
  sessionSeconds.value = Math.floor((Date.now() - sessionStart.value) / 1000)
}

function beginSessionTimer() {
  if (sessionStart.value !== null) return
  sessionStart.value = Date.now()
  sessionSeconds.value = 0
  sessionTimer = setInterval(tickSessionDuration, 1000)
}

function endSessionTimer() {
  if (sessionTimer) {
    clearInterval(sessionTimer)
    sessionTimer = null
  }
  sessionStart.value = null
  sessionSeconds.value = 0
}

function showToast(message: string) {
  toast.value = message
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = setTimeout(() => {
    toast.value = ''
    toastTimer = null
  }, 3200)
}

async function invokeSafe<T = unknown>(command: string, args?: Record<string, unknown>): Promise<T | null> {
  try {
    return await invoke<T>(command, args)
  } catch (e) {
    console.warn('悬浮窗调用失败:', command, e)
    return null
  }
}

async function refreshStats() {
  const [info, processes] = await Promise.all([
    invokeSafe<any>('get_system_info'),
    invokeSafe<any[]>('get_running_processes')
  ])

  if (info) {
    systemMemoryPercent.value = Number(info.memory_usage_percent) || 0
    systemCpu.value = Number(info.cpu_usage_percent) || 0
  }

  const gameProcess = Array.isArray(processes) && processes.length > 0 ? processes[0] : null
  if (gameProcess?.process_id) {
    beginSessionTimer()
    const stats = await invokeSafe<any[]>('get_process_resource_stats', { pid: gameProcess.process_id })
    const latest = Array.isArray(stats) && stats.length > 0 ? stats[stats.length - 1] : null
    gameMemory.value = typeof latest?.memory_usage === 'number' ? latest.memory_usage : null
    gameCpu.value = typeof latest?.cpu_usage === 'number' ? latest.cpu_usage : null
  } else {
    endSessionTimer()
    gameMemory.value = null
    gameCpu.value = null
  }

  const fpsValue = await invokeSafe<number | null>('overlay_get_fps')
  fps.value = typeof fpsValue === 'number' ? fpsValue : null
}

function startStats() {
  stopStats()
  void refreshStats()
  statsTimer = setInterval(() => void refreshStats(), 2000)
}

function stopStats() {
  if (statsTimer) {
    clearInterval(statsTimer)
    statsTimer = null
  }
}

async function expandPanel() {
  expanded.value = true
  await invokeSafe('overlay_set_expanded', { expanded: true })
  startStats()
  // 展开时重新请求一次音乐状态, 避免错过主窗口的初始广播
  try {
    await emit('overlay-request-music-state', {})
  } catch {
    // 忽略
  }
}

// ===== 拖动整个桌面悬浮窗 =====
// 用屏幕坐标手动移动窗口: 悬浮窗是"不激活"窗口, 系统级 startDragging 无法生效.
// 按下后超过 5px 才算拖动, 保证单击仍能展开面板.
interface DragState {
  startScreenX: number
  startScreenY: number
  startWinX: number
  startWinY: number
  scale: number
  moved: boolean
  captureEl: HTMLElement | null
  pointerId: number
}

let dragState: DragState | null = null
let windowDragStarted = false
let suppressClickUntil = 0
let dragFrame = 0
let pendingPos: { x: number; y: number } | null = null

async function beginWindowDrag(event: PointerEvent) {
  const target = event.target as HTMLElement | null
  if (target?.closest('button')) return

  try {
    const win = getCurrentWindow()
    const [pos, scale] = await Promise.all([win.outerPosition(), win.scaleFactor()])
    dragState = {
      startScreenX: event.screenX,
      startScreenY: event.screenY,
      startWinX: pos.x,
      startWinY: pos.y,
      scale,
      moved: false,
      captureEl: target,
      pointerId: event.pointerId,
    }
    windowDragStarted = false
    // 捕获指针, 窗口移动时鼠标仍能持续收到事件
    try {
      target?.setPointerCapture(event.pointerId)
    } catch {
      // 忽略
    }
    window.addEventListener('pointermove', onWindowDragMove)
    window.addEventListener('pointerup', endWindowDrag)
    window.addEventListener('pointercancel', endWindowDrag)
  } catch (e) {
    // 浏览器调试环境没有 Tauri 窗口 API
    dragState = null
  }
}

function onWindowDragMove(event: PointerEvent) {
  if (!dragState) return
  const dx = event.screenX - dragState.startScreenX
  const dy = event.screenY - dragState.startScreenY
  if (!dragState.moved && Math.hypot(dx, dy) < 5) return

  dragState.moved = true
  windowDragStarted = true
  pendingPos = {
    x: Math.round(dragState.startWinX + dx * dragState.scale),
    y: Math.round(dragState.startWinY + dy * dragState.scale)
  }
  if (!dragFrame) {
    dragFrame = requestAnimationFrame(flushDrag)
  }
}

async function flushDrag() {
  dragFrame = 0
  if (!pendingPos) return
  const target = pendingPos
  pendingPos = null
  try {
    const win = getCurrentWindow()
    const { PhysicalPosition } = await import('@tauri-apps/api/dpi')
    await win.setPosition(new PhysicalPosition(target.x, target.y))
  } catch {
    // 忽略
  }
}

function endWindowDrag() {
  if (dragState?.captureEl) {
    try {
      dragState.captureEl.releasePointerCapture(dragState.pointerId)
    } catch {
      // 忽略
    }
  }
  if (dragState?.moved) {
    suppressClickUntil = Date.now() + 300
  }
  dragState = null
  if (dragFrame) {
    cancelAnimationFrame(dragFrame)
    dragFrame = 0
  }
  window.removeEventListener('pointermove', onWindowDragMove)
  window.removeEventListener('pointerup', endWindowDrag)
  window.removeEventListener('pointercancel', endWindowDrag)
}

function handlePillClick() {
  // 刚刚拖动过窗口时不要误触展开
  if (windowDragStarted || Date.now() < suppressClickUntil) {
    windowDragStarted = false
    return
  }
  void expandPanel()
}

async function collapsePanel() {
  expanded.value = false
  showMods.value = false
  stopStats()
  await invokeSafe('overlay_set_expanded', { expanded: false })
}

async function hideOverlay() {
  expanded.value = false
  stopStats()
  await invokeSafe('overlay_hide')
}

async function musicAction(action: string) {
  try {
    await emit('overlay-music-command', { action })
  } catch (e) {
    console.warn('发送音乐命令失败:', e)
  }
}

async function toggleMods() {
  showMods.value = !showMods.value
  if (!showMods.value) return
  modsLoading.value = true
  const list = await invokeSafe<ModItem[]>('get_all_mods')
  mods.value = Array.isArray(list) ? list : []
  modsLoading.value = false
}

async function takeScreenshot() {
  const result = await invokeSafe<{ path: string }>('overlay_capture_screenshot')
  if (result?.path) {
    const name = result.path.split(/[\\/]/).pop() || result.path
    showToast(`截图已保存: ${name}`)
  } else {
    showToast('截图失败, 请查看日志')
  }
}

async function openAiPanel() {
  await collapsePanel()
  await invokeSafe('overlay_focus_main')
  showToast('已切换回启动器并打开 AI 助手')
}

async function handleScreenshotEvent(payload: { success?: boolean; path?: string; error?: string }) {
  if (payload?.success && payload.path) {
    const name = payload.path.split(/[\\/]/).pop() || payload.path
    showToast(`截图已保存: ${name}`)
  } else if (payload?.error) {
    showToast(payload.error)
  }
}

onMounted(async () => {
  // 浏览器调试环境没有 Tauri 事件系统, 监听失败时忽略
  try {
    // 监听主窗口广播的音乐状态
    unlisteners.push(
      await listen<MusicState>('overlay-music-state', (event) => {
        if (event.payload) music.value = event.payload
      })
    )
    // 悬浮窗被全局快捷键重新显示时, 重置为收起状态
    unlisteners.push(
      await listen('overlay-collapsed', () => {
        expanded.value = false
        showMods.value = false
        stopStats()
      })
    )
    unlisteners.push(
      await listen<{ success?: boolean; path?: string; error?: string }>(
        'overlay-screenshot-result',
        (event) => void handleScreenshotEvent(event.payload)
      )
    )
  } catch (e) {
    console.warn('悬浮窗事件监听不可用:', e)
  }

  // 请求一次当前音乐状态
  try {
    await emit('overlay-request-music-state', {})
  } catch {
    // 忽略
  }
})

onUnmounted(() => {
  stopStats()
  endSessionTimer()
  if (toastTimer) clearTimeout(toastTimer)
  unlisteners.forEach((fn) => fn())
})
</script>

<style scoped>
/* 悬浮窗独立渲染, 不继承主界面主题, 这里定义一套中性深色令牌 */
.overlay-root {
  --ctl-radius: 8px;
  --card-radius: 12px;
  --panel-radius: 14px;
  --font-mono: ui-monospace, 'Cascadia Mono', Consolas, 'Courier New', monospace;
  --primary: #3b82f6;
  --primary-dark: #2563eb;
  --ov-bg: #14181f;
  --ov-surface: #1b2129;
  --ov-surface-2: #222932;
  --ov-border: #2b333e;
  --ov-border-strong: #3a434f;
  --ov-text: #e6e9ee;
  --ov-text-dim: #9aa3af;
  --ov-text-mute: #6f7885;
  --ov-success: #34d399;
  --ov-danger: #f87171;
  --shadow-lg: 0 12px 32px -12px rgb(0 0 0 / 0.55);

  width: 100vw;
  height: 100vh;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding: 4px;
  background: transparent;
  color: var(--ov-text);
  font-size: 12px;
}

/* 悬浮条与面板头部均为拖动区域 */
.overlay-pill,
.panel-header {
  cursor: grab;
  user-select: none;
  touch-action: none;
}

.overlay-pill:active,
.panel-header:active {
  cursor: grabbing;
}

/* ===== 收起状态: 横向悬浮条 ===== */
.overlay-pill {
  width: 100%;
  height: 48px;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 14px;
  border-radius: var(--panel-radius);
  background: var(--ov-bg);
  border: 1px solid var(--ov-border);
  box-shadow: var(--shadow-lg);
  color: var(--ov-text);
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.overlay-pill:hover {
  border-color: var(--ov-border-strong);
}

.pill-orb {
  width: 28px;
  height: 28px;
  flex-shrink: 0;
  border-radius: var(--ctl-radius);
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--ov-surface-2);
  color: var(--ov-text-dim);
  font-size: 14px;
}

.pill-title {
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
}

.pill-divider {
  width: 1px;
  height: 16px;
  flex-shrink: 0;
  background: var(--ov-border);
}

.pill-music {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  flex: 1;
  font-size: 12px;
  color: var(--ov-text-mute);
}

.pill-music.active {
  color: var(--ov-text-dim);
}

.pill-music i {
  font-size: 12px;
}

.pill-music-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pill-stat {
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--ov-text);
  white-space: nowrap;
}

.pill-hotkey {
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: 10px;
  color: var(--ov-text-mute);
  white-space: nowrap;
}

/* ===== 展开状态: 竖向面板 ===== */
.overlay-panel {
  position: relative;
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  border-radius: var(--panel-radius);
  background: var(--ov-bg);
  border: 1px solid var(--ov-border);
  box-shadow: var(--shadow-lg);
  color: var(--ov-text);
}

.panel-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-shrink: 0;
}

.panel-title {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  font-weight: 600;
  color: var(--ov-text);
}

.panel-title i {
  font-size: 14px;
  color: var(--ov-text-dim);
}

.panel-actions {
  display: flex;
  gap: 4px;
}

.panel-actions button {
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 6px;
  background: var(--ov-surface-2);
  color: var(--ov-text-dim);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.panel-actions button:hover {
  background: var(--ov-border-strong);
  color: var(--ov-text);
}

.stat-grid {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 8px;
  flex-shrink: 0;
}

.stat-card {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 8px 10px;
  border-radius: var(--ctl-radius);
  background: var(--ov-surface);
  border: 1px solid var(--ov-border);
}

.stat-label {
  font-size: 10px;
  color: var(--ov-text-dim);
}

.stat-value {
  font-family: var(--font-mono);
  font-size: 16px;
  font-weight: 500;
  line-height: 1.2;
  color: var(--ov-text);
}

.stat-hint {
  font-size: 10px;
  color: var(--ov-text-mute);
}

.music-card {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 10px;
  border-radius: var(--card-radius);
  background: var(--ov-surface);
  border: 1px solid var(--ov-border);
  flex-shrink: 0;
}

.music-info {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  color: var(--ov-text-dim);
}

.music-info i {
  font-size: 12px;
  flex-shrink: 0;
}

.music-name {
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.music-controls {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

.music-controls button {
  width: 28px;
  height: 28px;
  border: 1px solid var(--ov-border);
  border-radius: 6px;
  background: transparent;
  color: var(--ov-text-dim);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.music-controls button:hover {
  background: var(--ov-surface-2);
  border-color: var(--ov-border-strong);
  color: var(--ov-text);
}

.music-controls button.primary {
  width: 32px;
  height: 32px;
  border: none;
  background: var(--primary);
  color: #fff;
}

.music-controls button.primary:hover {
  background: var(--primary-dark);
  color: #fff;
}

.action-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
  flex-shrink: 0;
}

.action-grid button {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 30px;
  padding: 0 4px;
  border: 1px solid var(--ov-border);
  border-radius: var(--ctl-radius);
  background: var(--ov-surface);
  color: var(--ov-text-dim);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  white-space: nowrap;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.action-grid button:hover {
  background: var(--ov-surface-2);
  border-color: var(--ov-border-strong);
  color: var(--ov-text);
}

.action-grid i {
  font-size: 12px;
}

.mod-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 6px;
  border-radius: var(--ctl-radius);
  background: var(--ov-surface);
  border: 1px solid var(--ov-border);
}

.mod-list::-webkit-scrollbar {
  width: 4px;
}

.mod-list::-webkit-scrollbar-thumb {
  background: color-mix(in srgb, var(--ov-text-mute) 55%, transparent);
  border-radius: 2px;
}

.mod-empty {
  padding: 10px;
  text-align: center;
  font-size: 11px;
  color: var(--ov-text-mute);
}

.mod-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 4px 6px;
  font-size: 11px;
}

.mod-item + .mod-item {
  border-top: 1px solid var(--ov-border);
}

.mod-name {
  color: var(--ov-text-dim);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.mod-state {
  flex-shrink: 0;
  padding: 1px 6px;
  border-radius: 4px;
  font-size: 10px;
  font-weight: 500;
  background: color-mix(in srgb, var(--ov-danger) 14%, transparent);
  color: var(--ov-danger);
}

.mod-state.on {
  background: color-mix(in srgb, var(--ov-success) 14%, transparent);
  color: var(--ov-success);
}

.hotkey-list {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 10px;
  flex-shrink: 0;
  padding-top: 2px;
  font-size: 10px;
  color: var(--ov-text-mute);
}

.hotkey-list kbd {
  font-family: var(--font-mono);
  font-size: 10px;
  padding: 1px 4px;
  border-radius: 4px;
  background: var(--ov-surface-2);
  border: 1px solid var(--ov-border);
  color: var(--ov-text-dim);
}

.overlay-toast {
  position: absolute;
  left: 14px;
  right: 14px;
  bottom: 10px;
  padding: 6px 10px;
  border-radius: var(--ctl-radius);
  background: var(--ov-surface-2);
  border: 1px solid var(--ov-border);
  box-shadow: var(--shadow-lg);
  color: var(--ov-text);
  font-size: 12px;
  text-align: center;
}

.overlay-toast-enter-active,
.overlay-toast-leave-active {
  transition: opacity 0.15s ease, transform 0.15s ease;
}

.overlay-toast-enter-from,
.overlay-toast-leave-to {
  opacity: 0;
  transform: translateY(4px);
}
</style>
