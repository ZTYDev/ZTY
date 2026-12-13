<template>
  <div class="wiki-view">
    <div class="wiki-header">
      <div>
        <h1 class="page-title page-title-with-icon"><i class="pi pi-book"></i>Minecraft Wiki</h1>
        <p class="page-subtitle">启动器内置浏览器 · zh.minecraft.wiki</p>
      </div>
      <div class="wiki-actions">
        <button class="wiki-btn" title="重新加载页面" @click="reload">
          <i class="pi pi-refresh"></i>
          刷新
        </button>
        <button class="wiki-btn" title="回到 Wiki 首页" @click="goHome">
          <i class="pi pi-home"></i>
          首页
        </button>
        <button class="wiki-btn" title="在系统浏览器中打开" @click="openExternal">
          <i class="pi pi-external-link"></i>
          在浏览器打开
        </button>
      </div>
    </div>

    <!-- 原生子 WebView 的实际渲染区域; 加载完成前显示占位内容 -->
    <div ref="frameRef" class="wiki-frame">
      <div class="wiki-placeholder">
        <i v-if="!error" class="pi pi-spin pi-spinner"></i>
        <i v-else class="pi pi-exclamation-triangle"></i>
        <p class="wiki-placeholder-title">{{ error || '正在加载 Minecraft Wiki' }}</p>
        <p v-if="!error" class="wiki-placeholder-hint">首次打开需要联网加载，请稍候</p>
        <div class="wiki-placeholder-actions">
          <button v-if="error" class="wiki-btn" @click="retry">
            <i class="pi pi-replay"></i>
            重试
          </button>
          <button class="wiki-btn" @click="openExternal">
            <i class="pi pi-external-link"></i>
            在浏览器打开
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { onMounted, onUnmounted, ref, nextTick } from 'vue'
import { open as shellOpen } from '@tauri-apps/plugin-shell'
import {
  openWikiBrowser,
  updateWikiBrowserBounds,
  showWikiBrowser,
  closeWikiBrowser,
  reloadWikiBrowser,
  goWikiBrowserHome,
  type WikiBounds
} from '@/api/wiki'
import { pageTransitionDuration } from '@/utils/pageTransition'

const WIKI_URL = 'https://zh.minecraft.wiki/'
// 页面加载事件可能因人机验证 / 网络异常长时间不触发, 超时后直接显示原生视图
const SHOW_FALLBACK_DELAY = 8000

const frameRef = ref<HTMLElement | null>(null)
const error = ref('')

let resizeObserver: ResizeObserver | null = null
let rafId = 0
let showFallbackTimer: ReturnType<typeof setTimeout> | null = null
let settleTimer: ReturnType<typeof setTimeout> | null = null
let disposed = false

function formatError(e: unknown): string {
  if (e instanceof Error) return e.message
  return String(e)
}

/** 读取内容区相对窗口客户区的矩形 (逻辑像素) */
function measure(): WikiBounds | null {
  const el = frameRef.value
  if (!el) return null
  const rect = el.getBoundingClientRect()
  const width = Math.round(rect.width)
  const height = Math.round(rect.height)
  if (width <= 0 || height <= 0) return null
  return {
    x: Math.round(rect.left),
    y: Math.round(rect.top),
    width,
    height
  }
}

async function syncBounds() {
  const bounds = measure()
  if (!bounds) return
  await updateWikiBrowserBounds(bounds).catch(() => {})
}

/** 合并同一帧内的多次尺寸变化, 避免频繁调用后端 */
function scheduleSync() {
  if (rafId) return
  rafId = requestAnimationFrame(() => {
    rafId = 0
    void syncBounds()
  })
}

async function createBrowser() {
  const bounds = measure()
  if (!bounds) return
  try {
    await openWikiBrowser(bounds)
  } catch (e) {
    error.value = `内置浏览器创建失败: ${formatError(e)}`
    return
  }
  // 创建过程中用户可能已切换到其它页面, 此时立即销毁, 避免原生视图残留遮挡其它页面
  if (disposed) {
    void closeWikiBrowser().catch(() => {})
    return
  }
  if (showFallbackTimer) clearTimeout(showFallbackTimer)
  showFallbackTimer = setTimeout(() => {
    if (!disposed) void showWikiBrowser().catch(() => {})
  }, SHOW_FALLBACK_DELAY)
}

async function retry() {
  error.value = ''
  await nextTick()
  await createBrowser()
}

async function reload() {
  await reloadWikiBrowser().catch((e) => {
    error.value = `刷新失败: ${formatError(e)}`
  })
}

async function goHome() {
  await goWikiBrowserHome().catch((e) => {
    error.value = `返回首页失败: ${formatError(e)}`
  })
}

async function openExternal() {
  try {
    await shellOpen(WIKI_URL)
  } catch (e) {
    console.warn('打开系统浏览器失败, 尝试 window.open:', e)
    window.open(WIKI_URL, '_blank')
  }
}

onMounted(async () => {
  await nextTick()
  void createBrowser()

  // 页面切换动画带位移, 动画结束后重新测量一次避免原生视图错位
  settleTimer = setTimeout(() => {
    void syncBounds()
  }, pageTransitionDuration.value + 80)

  window.addEventListener('resize', scheduleSync)
  if (typeof ResizeObserver !== 'undefined' && frameRef.value) {
    resizeObserver = new ResizeObserver(scheduleSync)
    resizeObserver.observe(frameRef.value)
  }
})

onUnmounted(() => {
  disposed = true
  if (showFallbackTimer) clearTimeout(showFallbackTimer)
  if (settleTimer) clearTimeout(settleTimer)
  if (rafId) cancelAnimationFrame(rafId)
  resizeObserver?.disconnect()
  resizeObserver = null
  window.removeEventListener('resize', scheduleSync)
  // 销毁而不是隐藏: 子 WebView 是原生控件, 销毁能彻底释放窗口句柄,
  // 避免它继续覆盖在页面内容之上导致其它标签页无法点击.
  void closeWikiBrowser().catch(() => {})
})
</script>

<style scoped>
.wiki-view {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}

.wiki-header {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 16px;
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

.wiki-actions {
  display: flex;
  gap: 4px;
  flex-shrink: 0;
}

.wiki-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 36px;
  padding: 0 16px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  line-height: 1;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.wiki-btn i { font-size: 14px; }

.wiki-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

/* 原生子 WebView 会覆盖这块区域, 占位内容仅在加载完成前可见 */
.wiki-frame {
  flex: 1;
  min-height: 0;
  position: relative;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  overflow: hidden;
}

.wiki-placeholder {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 24px;
  text-align: center;
  color: var(--text-secondary);
}

.wiki-placeholder > i {
  font-size: 24px;
  color: var(--text-muted);
}

.wiki-placeholder > i.pi-exclamation-triangle {
  color: var(--danger-ink);
}

.wiki-placeholder-title {
  margin: 0;
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
}

.wiki-placeholder-hint {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.wiki-placeholder-actions {
  display: flex;
  gap: 8px;
  margin-top: 4px;
}
</style>
