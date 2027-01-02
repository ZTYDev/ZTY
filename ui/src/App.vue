<template>
  <div id="app-container">
    <!-- 樱花粒子特效 -->
    <SakuraParticles
      v-if="sakuraEnabled"
      :enabled="sakuraEnabled"
      :count="sakuraCount"
      :color="petalColor"
      :petal-style="petalStyle"
      :blur-pause="blurPause"
      ref="sakuraRef"
    />

    <!-- 严重错误提示 -->
    <div v-if="appError" class="init-error-banner critical">
      <i class="pi pi-exclamation-triangle"></i>
      <span>启动错误: {{ appError }}</span>
      <button @click="router.push('/logs')" class="retry-btn">
        <i class="pi pi-list"></i> 查看日志
      </button>
      <button @click="retryInit" class="retry-btn">
        <i class="pi pi-refresh"></i> 重试
      </button>
    </div>

    <!-- 初始化错误提示 -->
    <div v-if="initError && !appError" class="init-error-banner">
      <i class="pi pi-exclamation-triangle"></i>
      <span>{{ initError }}</span>
      <button @click="router.push('/logs')" class="retry-btn">
        <i class="pi pi-list"></i> 查看日志
      </button>
      <button @click="retryInit" class="retry-btn">
        <i class="pi pi-refresh"></i> 重试
      </button>
    </div>

    <!-- 正在初始化提示 -->
    <div v-if="isInitializing" class="init-loading">
      <i class="pi pi-spin pi-spinner"></i>
      <span>正在初始化应用（{{ initStep }}）</span>
    </div>

    <template v-else>
      <!-- 首次启动引导显示时, 主界面保持挂载但不可交互 -->
      <div class="router-shell" :inert="showOnboarding">
        <RouterView />
      </div>
      <OnboardingHost v-if="showOnboarding" @finish="handleOnboardingFinish" />
    </template>

    <WindowResizeHandles />

    <UpdateAnnouncement
      v-if="updateAnnounce"
      :info="updateAnnounce"
      @close="updateAnnounce = null"
    />

    <!-- 背景音乐悬浮控制条: 开启后跨页面持续播放, 可拖动, 仅手动关闭 -->
    <div
      v-if="musicEnabled && musicCurrentTrack"
      ref="musicMiniRef"
      class="music-mini-player"
      :class="{ dragging: musicDragging }"
      :style="musicMiniStyle"
      @pointerdown="onMusicPointerDown"
      @pointermove="onMusicPointerMove"
      @pointerup="onMusicPointerUp"
      @pointercancel="onMusicPointerCancel"
    >
      <div class="music-mini-disc" :class="{ playing: musicPlaying }">
        <i class="pi pi-volume-up"></i>
      </div>
      <div class="music-mini-info">
        <span class="music-mini-title" :title="musicCurrentTrack.name">{{ musicCurrentTrack.name }}</span>
        <span class="music-mini-status">{{ musicLoading ? '加载中' : musicPlaying ? '正在播放' : '已暂停' }}</span>
      </div>
      <button class="music-mini-btn" title="上一首" @click="musicPlayer.playPrev()">
        <i class="pi pi-step-backward"></i>
      </button>
      <button
        class="music-mini-btn primary"
        :title="musicPlaying ? '暂停' : '播放'"
        @click="musicPlayer.togglePlay()"
      >
        <i :class="musicPlaying ? 'pi pi-pause' : 'pi pi-play'"></i>
      </button>
      <button class="music-mini-btn" title="下一首" @click="musicPlayer.playNext()">
        <i class="pi pi-step-forward"></i>
      </button>
      <button class="music-mini-btn close" title="关闭背景音乐" @click="musicPlayer.close()">
        <i class="pi pi-times"></i>
      </button>
    </div>

    <!-- 调试面板 (按反引号键 ` 打开) -->
    <div v-if="showDebug" class="debug-panel">
      <div class="debug-header">
        <h3>调试面板</h3>
        <button @click="showDebug = false" class="close-btn">
          <i class="pi pi-times"></i>
        </button>
      </div>
      <div class="debug-content">
        <div class="debug-section">
          <h4>调试权限</h4>
          <div v-if="!developerUnlocked" class="debug-password-row">
            <input
              v-model="developerPassword"
              type="password"
              class="debug-time-input"
              placeholder="输入调试密码"
              @keyup.enter="tryUnlockDeveloper"
            />
            <button class="btn-secondary" @click="tryUnlockDeveloper">解锁</button>
          </div>
          <p v-if="!developerUnlocked" class="debug-hint">
            未解锁时仅可使用时间调试功能。输入开发者密码可解锁测试功能。
          </p>
          <p v-if="developerError" class="debug-error">{{ developerError }}</p>
          <div v-if="developerUnlocked" class="debug-unlocked">
            <span>
              <i class="pi pi-unlock"></i>
              已解锁全部调试功能（{{ roleLabel }}）
            </span>
            <button class="btn-secondary" @click="lockDeveloperMode">锁定</button>
          </div>
        </div>

        <div class="debug-section">
          <h4>时间调试</h4>
          <p>系统时间: {{ formatClock(systemTime) }}</p>
          <p>应用时间: {{ formatClock(appNow) }}<span v-if="debugTime">（调试）</span></p>
          <input
            v-model="debugTimeInput"
            class="debug-time-input"
            type="datetime-local"
            step="1"
          />
          <div class="debug-time-actions">
            <button class="btn-secondary" @click="applyDebugTime">应用</button>
            <button class="btn-secondary" @click="resetDebugTime" :disabled="!debugTime">恢复</button>
          </div>
          <label class="debug-check">
            <input
              type="checkbox"
              :checked="resetOnRefresh"
              @change="handleResetOnRefreshChange"
            />
            <span>刷新不保留</span>
          </label>
          <p class="debug-hint">
            开启时刷新页面会恢复系统时间；关闭后刷新会保留调试时间（关闭启动器后失效）。
          </p>
          <p>今日农历: {{ lunarLabel || '当前环境不支持农历' }}</p>
          <p>下一个周年: {{ nextAnniversaryText }}</p>
          <button
            class="btn-secondary"
            :disabled="!nextAnniversary"
            @click="previewAnniversary"
          >
            填入并预览周年
          </button>
        </div>
        <template v-if="developerUnlocked">
        <div class="debug-section">
          <h4>悬浮工具箱</h4>
          <label class="debug-check">
            <input
              type="checkbox"
              :checked="overlayEnabled"
              @change="handleOverlayToggle"
            />
            <span>启用悬浮工具箱</span>
          </label>
          <button class="btn-secondary" style="margin-top: 8px;" @click="handleShowOverlay">
            <i class="pi pi-external-link"></i> 显示悬浮窗
          </button>
          <p class="debug-hint">
            Ctrl+Shift+Z 显示/隐藏 · Ctrl+Shift+←/→ 切歌 · Ctrl+Shift+Space 播放/暂停 · Ctrl+Shift+S 截图
          </p>
        </div>
        <div class="debug-section">
          <h4>应用状态</h4>
          <p>初始化: {{ appStore.initialized ? '是' : '否' }}</p>
          <p>错误: {{ appStore.error || '无' }}</p>
          <p>系统信息: {{ systemStore.systemInfo ? '已加载' : '未加载' }}</p>
        </div>
        <div class="debug-section">
          <h4>数据加载</h4>
          <p>版本数: {{ versionStore.versions.length }}</p>
          <p>账号数: {{ accountStore.accounts.length }}</p>
          <p>模组数: {{ modStore.mods.length }}</p>
        </div>
        <div class="debug-section">
          <h4>Store 错误</h4>
          <p v-if="versionStore.error">版本: {{ versionStore.error }}</p>
          <p v-if="accountStore.error">账号: {{ accountStore.error }}</p>
          <p v-if="modStore.error">模组: {{ modStore.error }}</p>
          <p v-if="systemStore.error">系统: {{ systemStore.error }}</p>
          <p v-if="!versionStore.error && !accountStore.error && !modStore.error && !systemStore.error">无</p>
        </div>
        <button @click="runDiagnostics" class="btn-secondary" style="margin-bottom: 8px;">
          <i class="pi pi-refresh"></i> 重新检测数据
        </button>
        <button @click="loadTestData" class="btn-secondary" style="background: var(--primary); color: white;">
          <i class="pi pi-database"></i> 加载测试数据
        </button>
        <button @click="clearAllData" class="btn-secondary" style="background: #dc2626; color: white;">
          <i class="pi pi-trash"></i> 清理所有数据
        </button>
        </template>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { RouterView } from 'vue-router'
import { useRoute, useRouter } from 'vue-router'
import { onMounted, onUnmounted, ref, nextTick, onErrorCaptured, computed, watch } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import { useAppStore } from '@/stores/app'
import { useConfigStore } from '@/stores/config'
import { useVersionStore } from '@/stores/version'
import { useAccountStore } from '@/stores/account'
import { useModStore } from '@/stores/mod'
import { useSystemStore } from '@/stores/system'
import { initDatabase, initProcessManager, getDataDir, createTestData, syncLocalMods } from '@/api'
import { checkLauncherUpdate, type LauncherUpdateInfo } from '@/api'
import SakuraParticles from '@/components/SakuraParticles.vue'
import WindowResizeHandles from '@/components/WindowResizeHandles.vue'
import UpdateAnnouncement from '@/components/UpdateAnnouncement.vue'
import OnboardingHost from '@/onboarding/OnboardingHost.vue'
import { useOnboarding } from '@/utils/onboarding'
import { useDiyEffects } from '@/composables/useDiyEffects'
import { useMusicPlayer } from '@/composables/useMusicPlayer'
import { useAppClock, toDateTimeLocalValue } from '@/utils/appClock'
import { getLunarDateLabel, getNextAnniversary } from '@/utils/homeGreeting'
import { useDeveloperMode } from '@/utils/developerMode'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { emit, listen } from '@tauri-apps/api/event'
import { useAiAssistant } from '@/composables/useAiAssistant'
import {
  overlayEnabled,
  applyOverlayEnabled,
  setOverlayEnabled,
  showOverlayNow,
  hideOverlayNow,
} from '@/utils/overlay'

const { shouldShow: showOnboarding } = useOnboarding()

const appStore = useAppStore()
const configStore = useConfigStore()
const versionStore = useVersionStore()
const accountStore = useAccountStore()
const modStore = useModStore()
const systemStore = useSystemStore()

// UI-01 修复: 消费路由守卫设置的 redirect query 参数, 初始化完成后跳回原目标路由
const route = useRoute()
const router = useRouter()

const initError = ref<string | null>(null)
const appError = ref<string | null>(null)
const isInitializing = ref(true)
const showDebug = ref(false)
const initStep = ref('开始')

const updateAnnounce = ref<LauncherUpdateInfo | null>(null)
let pendingAnnounce: LauncherUpdateInfo | null = null

async function checkUpdateOnStartup() {
  try {
    const info = await checkLauncherUpdate()
    if (!info.configured || !info.has_update) return
    if (showOnboarding.value) {
      pendingAnnounce = info
      return
    }
    updateAnnounce.value = info
  } catch (e) {
    console.warn('启动时检查更新失败:', e)
  }
}

watch(showOnboarding, (open) => {
  if (open || !pendingAnnounce) return
  updateAnnounce.value = pendingAnnounce
  pendingAnnounce = null
})

// 隐藏调试功能 (~ 键): 临时修改应用时间, 用于预览节日/周年标题
const {
  now: appNow,
  systemNow: systemTime,
  override: debugTime,
  resetOnRefresh,
  setDebugTime,
  clearDebugTime,
  setResetOnRefresh,
} = useAppClock()
const debugTimeInput = ref('')
const { unlocked: developerUnlocked, role: accessRole, unlock, lock } = useDeveloperMode()
const { openAiPanel } = useAiAssistant()
const roleLabel = computed(() => {
  if (accessRole.value === 'developer') return '开发者'
  return '未解锁'
})
const developerPassword = ref('')
const developerError = ref('')
const lunarLabel = computed(() => getLunarDateLabel(appNow.value))
const nextAnniversary = computed(() => getNextAnniversary(appNow.value))
const nextAnniversaryText = computed(() => {
  const item = nextAnniversary.value
  if (!item) return '未检测到'
  return `${toDateTimeLocalValue(item.date).slice(0, 10)}（${item.years} 周年）`
})

const formatClock = (date: Date) => date.toLocaleString('zh-CN', { hour12: false })

function applyDebugTime() {
  if (!setDebugTime(debugTimeInput.value)) {
    alert('请输入有效的时间')
  }
}

function resetDebugTime() {
  clearDebugTime()
  debugTimeInput.value = toDateTimeLocalValue(new Date())
}

function tryUnlockDeveloper() {
  if (unlock(developerPassword.value)) {
    developerPassword.value = ''
    developerError.value = ''
  } else {
    developerError.value = '密码错误，仅可使用时间调试功能'
  }
}

function lockDeveloperMode() {
  lock()
  developerPassword.value = ''
  developerError.value = ''
}

function handleResetOnRefreshChange(event: Event) {
  setResetOnRefresh((event.target as HTMLInputElement).checked)
}

function previewAnniversary() {
  const item = nextAnniversary.value
  if (!item) return
  debugTimeInput.value = toDateTimeLocalValue(item.date)
  setDebugTime(debugTimeInput.value)
}

watch(showDebug, (open) => {
  if (open) {
    debugTimeInput.value = toDateTimeLocalValue(debugTime.value ?? new Date())
  }
})

// DIY效果管理（单例，所有页面共享）
const diyEffects = useDiyEffects()
const sakuraRef = ref<InstanceType<typeof SakuraParticles>>()

// 从共享单例派生樱花参数
const sakuraEnabled = computed(() => diyEffects.effects.value.sakuraEnabled)
const sakuraCount = computed(() => diyEffects.effects.value.sakuraCount)
const petalColor = computed(() => diyEffects.effects.value.petalColor)
const petalStyle = computed(() => diyEffects.effects.value.petalStyle)
const blurPause = computed(() => diyEffects.effects.value.blurPause)

// 背景音乐播放器 (全局单例, 悬浮控制条)
const musicPlayer = useMusicPlayer()
const {
  enabled: musicEnabled,
  currentTrack: musicCurrentTrack,
  playing: musicPlaying,
  loading: musicLoading
} = musicPlayer

// ===== 背景音乐悬浮条拖动 =====
const MUSIC_POS_KEY = 'zty-music-mini-pos'
const MUSIC_MARGIN = 8
const musicMiniRef = ref<HTMLElement | null>(null)
const musicPos = ref<{ x: number; y: number } | null>(null)
const musicDragging = ref(false)
let musicDragState: {
  pointerId: number
  startX: number
  startY: number
  originX: number
  originY: number
  moved: boolean
} | null = null

function clampMusicPos(x: number, y: number) {
  const el = musicMiniRef.value
  const width = el?.offsetWidth || el?.getBoundingClientRect().width || 420
  const height = el?.offsetHeight || el?.getBoundingClientRect().height || 52
  const maxX = Math.max(MUSIC_MARGIN, window.innerWidth - width - MUSIC_MARGIN)
  const maxY = Math.max(MUSIC_MARGIN, window.innerHeight - height - MUSIC_MARGIN)
  return {
    x: Math.min(Math.max(x, MUSIC_MARGIN), maxX),
    y: Math.min(Math.max(y, MUSIC_MARGIN), maxY)
  }
}

const musicMiniStyle = computed(() => {
  if (!musicPos.value) return {}
  return {
    left: `${musicPos.value.x}px`,
    top: `${musicPos.value.y}px`,
    right: 'auto',
    bottom: 'auto'
  }
})

function restoreMusicPosition() {
  const el = musicMiniRef.value
  const width = el?.offsetWidth || 420
  const height = el?.offsetHeight || 52
  try {
    const raw = localStorage.getItem(MUSIC_POS_KEY)
    if (raw) {
      const parsed = JSON.parse(raw)
      if (typeof parsed?.x === 'number' && typeof parsed?.y === 'number') {
        musicPos.value = clampMusicPos(parsed.x, parsed.y)
        return
      }
    }
  } catch {
    // 忽略解析失败
  }
  musicPos.value = clampMusicPos(
    window.innerWidth - width - 20,
    window.innerHeight - height - 20
  )
}

function saveMusicPosition() {
  if (!musicPos.value) return
  try {
    localStorage.setItem(MUSIC_POS_KEY, JSON.stringify(musicPos.value))
  } catch {
    // 忽略隐私模式下的存储失败
  }
}

function onMusicResize() {
  if (musicPos.value) {
    musicPos.value = clampMusicPos(musicPos.value.x, musicPos.value.y)
  }
}

function onMusicPointerDown(event: PointerEvent) {
  if (event.button !== 0) return
  const target = event.target as HTMLElement | null
  // 点击播放控制按钮时不触发拖动
  if (target?.closest('button')) return
  const container = musicMiniRef.value
  if (!container) return
  if (!musicPos.value) restoreMusicPosition()
  if (!musicPos.value) return

  musicDragging.value = false
  musicDragState = {
    pointerId: event.pointerId,
    startX: event.clientX,
    startY: event.clientY,
    originX: musicPos.value.x,
    originY: musicPos.value.y,
    moved: false
  }
  try {
    container.setPointerCapture(event.pointerId)
  } catch {
    // 忽略
  }
}

function onMusicPointerMove(event: PointerEvent) {
  if (!musicDragState || musicDragState.pointerId !== event.pointerId) return
  const dx = event.clientX - musicDragState.startX
  const dy = event.clientY - musicDragState.startY
  if (!musicDragState.moved && Math.abs(dx) < 4 && Math.abs(dy) < 4) return

  musicDragState.moved = true
  musicDragging.value = true
  musicPos.value = clampMusicPos(
    musicDragState.originX + dx,
    musicDragState.originY + dy
  )
}

function onMusicPointerUp(event: PointerEvent) {
  if (!musicDragState || musicDragState.pointerId !== event.pointerId) return
  const moved = musicDragState.moved
  musicDragState = null
  musicDragging.value = false
  if (moved) saveMusicPosition()
}

function onMusicPointerCancel() {
  musicDragState = null
  musicDragging.value = false
}

// ===== 悬浮工具箱: 音乐状态同步与快捷键 =====
let unlistenOverlayHotkey: (() => void) | null = null
let unlistenOverlayMusic: (() => void) | null = null
let unlistenOverlayOpenAi: (() => void) | null = null
let unlistenOverlayRequest: (() => void) | null = null
let unlistenLaunchForOverlay: (() => void) | null = null

function emitMusicStateToOverlay() {
  try {
    emit('overlay-music-state', {
      title: musicCurrentTrack.value?.name || '未播放',
      playing: musicPlaying.value,
      enabled: musicEnabled.value,
      loading: musicLoading.value
    }).catch(() => {
      // 浏览器调试环境没有 Tauri 事件系统
    })
  } catch (e) {
    // 忽略
  }
}

function handleOverlayMusicAction(action: string | undefined) {
  switch (action) {
    case 'music-prev':
      void musicPlayer.playPrev()
      break
    case 'music-next':
      void musicPlayer.playNext()
      break
    case 'music-toggle':
      void musicPlayer.togglePlay()
      break
    default:
      break
  }
}

async function handleOverlayToggle(event: Event) {
  const enabled = (event.target as HTMLInputElement).checked
  await setOverlayEnabled(enabled)
  if (enabled) await showOverlayNow()
}

async function handleShowOverlay() {
  if (!overlayEnabled.value) {
    await setOverlayEnabled(true)
  } else {
    await showOverlayNow()
  }
}

async function setupOverlayIntegration() {
  try {
    unlistenOverlayHotkey = await listen<{ action?: string }>('overlay-hotkey', (event) => {
      handleOverlayMusicAction(event.payload?.action)
    })
    unlistenOverlayMusic = await listen<{ action?: string }>('overlay-music-command', (event) => {
      handleOverlayMusicAction(event.payload?.action)
    })
    unlistenOverlayOpenAi = await listen('overlay-open-ai', () => {
      openAiPanel()
    })
    unlistenOverlayRequest = await listen('overlay-request-music-state', emitMusicStateToOverlay)
    // 游戏窗口出现后自动弹出悬浮工具箱, 启动失败/取消时收起
    unlistenLaunchForOverlay = await listen<{ phase?: string }>('launch-progress', (event) => {
      const phase = event.payload?.phase
      // 启动游戏时最小化启动器 (沿用"启动时最小化窗口"设置)
      if (phase === 'launching' || phase === 'completed') {
        void minimizeForGameLaunch()
      } else if (phase === 'error' || phase === 'cancelled') {
        void restoreAfterLaunchFailure()
      }
      if (phase === 'completed') {
        if (overlayEnabled.value) void showOverlayNow()
      } else if (phase === 'error' || phase === 'cancelled') {
        void hideOverlayNow()
      }
    })
  } catch (e) {
    // 浏览器调试环境没有 Tauri 事件系统
  }

  // 悬浮工具箱开关直接生效, 不再依赖调试权限
  await applyOverlayEnabled(overlayEnabled.value);
}

// 音乐状态变化时广播给悬浮窗
watch(
  [musicEnabled, musicCurrentTrack, musicPlaying, musicLoading],
  emitMusicStateToOverlay,
  { immediate: true }
)

// 捕获组件级错误
onErrorCaptured((err, _instance, info) => {
  console.error('组件错误:', err, info)
  appError.value = `渲染错误: ${err instanceof Error ? err.message : String(err)}`
  return false
})

// Bug-046 修复: 全局错误监听器需在 onUnmounted 中移除, 避免热重载时累积泄漏
// 将回调定义为具名函数, 以便后续 removeEventListener
const handleGlobalError = (event: ErrorEvent) => {
  console.error('全局 JS 错误:', event.error || event.message)
  appError.value = event.message || (event.error?.message) || '未知错误'
}
const handleUnhandledRejection = (event: PromiseRejectionEvent) => {
  console.error('未处理的 Promise 拒绝:', event.reason)
  initError.value = `初始化错误: ${event.reason instanceof Error ? event.reason.message : String(event.reason)}`
}

if (typeof window !== 'undefined') {
  window.addEventListener('error', handleGlobalError)
  window.addEventListener('unhandledrejection', handleUnhandledRejection)
}

async function doInit() {
  isInitializing.value = true
  initError.value = null

  try {
    initStep.value = '检查环境'
    // 检查是否在 Tauri 环境中
    let isTauriAvailable = false
    try {
      initStep.value = '初始化 Store'
      await appStore.initialize()
      isTauriAvailable = true
    } catch (e) {
      console.warn('不在 Tauri 环境中，跳过后端初始化:', e)
    }

    if (isTauriAvailable) {
      initStep.value = '获取数据目录'
      let dataDir = '.'
      try {
        dataDir = await getDataDir() || '.'
      } catch (e) {
        console.warn('获取数据目录失败:', e)
      }

      initStep.value = '初始化数据库'
      try {
        await initDatabase(dataDir)
        console.log('数据库初始化成功')
      } catch (e) {
        const msg = e instanceof Error ? e.message : String(e)
        initError.value = `数据库初始化失败: ${msg}`
        console.error('数据库初始化失败:', msg)
        isInitializing.value = false
        return
      }

      initStep.value = '初始化进程管理器'
      try {
        await initProcessManager(dataDir)
        console.log('进程管理器初始化成功')
      } catch (e) {
        const msg = e instanceof Error ? e.message : String(e)
        initError.value = `进程管理器初始化失败: ${msg}`
        console.error('进程管理器初始化失败:', msg)
        isInitializing.value = false
        return
      }

      // 启动时自动扫描本地版本与模组, 让 UI 直接反映磁盘现状
      initStep.value = '扫描本地版本与模组'
      try {
        await syncLocalMods()
      } catch (e) {
        console.warn('启动扫描本地模组失败:', e)
      }
      try {
        await versionStore.loadVersions()
      } catch (e) {
        console.warn('启动扫描本地版本失败:', e)
      }

      initStep.value = '加载配置'
      try {
        await configStore.loadConfig()
        console.log('配置加载成功')
      } catch (e) {
        console.warn('配置加载失败:', e)
      }

      initStep.value = '加载系统信息'
      try {
        await systemStore.loadSystemInfo()
        console.log('系统信息加载成功')
      } catch (e) {
        console.warn('系统信息加载失败:', e)
      }

      console.log('Zest To You 初始化完成')
    } else {
      // 在浏览器开发环境中，直接完成初始化
      appStore.$patch({ initialized: true })
      console.log('浏览器开发环境，跳过后端初始化')
    }
  } catch (error) {
    console.error('初始化失败:', error)
    initError.value = error instanceof Error ? error.message : String(error)
  } finally {
    isInitializing.value = false
  }
}

/** 引导流程结束后刷新主界面依赖的数据 */
async function handleOnboardingFinish() {
  await Promise.allSettled([
    accountStore.loadAccounts(),
    versionStore.loadVersions(),
    configStore.loadConfig()
  ])
}

async function runDiagnostics() {
  console.log('=== 调试信息 ===')
  console.log('appStore.initialized:', appStore.initialized)
  console.log('appStore.error:', appStore.error)
  console.log('versionStore.versions.length:', versionStore.versions.length)
  console.log('accountStore.accounts.length:', accountStore.accounts.length)
  console.log('modStore.mods.length:', modStore.mods.length)
  console.log('systemStore.systemInfo:', systemStore.systemInfo)
  console.log('versionStore.error:', versionStore.error)
  console.log('accountStore.error:', accountStore.error)
  console.log('modStore.error:', modStore.error)
  console.log('systemStore.error:', systemStore.error)

  // 重新加载数据
  try {
    await versionStore.loadVersions()
    console.log('版本加载完成')
  } catch (e) {
    console.error('版本加载失败:', e)
  }

  try {
    await accountStore.loadAccounts()
    console.log('账号加载完成')
  } catch (e) {
    console.error('账号加载失败:', e)
  }

  try {
    await modStore.loadMods()
    console.log('模组加载完成')
  } catch (e) {
    console.error('模组加载失败:', e)
  }

  try {
    await systemStore.loadSystemInfo()
    console.log('系统信息加载完成')
  } catch (e) {
    console.error('系统信息加载失败:', e)
  }
}

async function loadTestData() {
  try {
    console.log('正在创建测试数据...')
    const result = await createTestData()
    console.log('测试数据创建成功！', result)

    // 重新加载数据
    console.log('正在重新加载数据...')
    await versionStore.loadVersions()
    console.log('版本数据加载完成')
    await accountStore.loadAccounts()
    console.log('账号数据加载完成')
    await modStore.loadMods()
    console.log('模组数据加载完成')

    alert('测试数据创建成功！')
  } catch (e) {
    console.error('创建测试数据失败:', e)
    console.error('错误类型:', typeof e)
    console.error('错误详情:', JSON.stringify(e))
    let errorMsg = '未知错误'
    if (e) {
      if (typeof e === 'string') {
        errorMsg = e
      } else if ((e as any).message) {
        errorMsg = (e as any).message
      } else {
        errorMsg = JSON.stringify(e)
      }
    }
    alert('创建测试数据失败: ' + errorMsg)
  }
}

async function clearAllData() {
  const ok = await askConfirm({
    title: '清理所有数据',
    message: `将删除全部已安装版本、账号与模组信息，此操作无法撤销。\n存档与截图会保留，但版本需要重新下载。`,
    confirmText: '全部删除',
    danger: true
  })
  if (!ok) return

  try {
    console.log('正在清理所有数据...')

    // 删除所有版本
    const versions = [...versionStore.versions]
    for (const version of versions) {
      if (version.version_id) {
        await versionStore.deleteVersion(version.version_id)
        console.log('已删除版本:', version.version_id)
      }
    }

    // 删除所有账号
    const accounts = [...accountStore.accounts]
    for (const account of accounts) {
      await accountStore.deleteAccount(account.uuid)
      console.log('已删除账号:', account.uuid)
    }

    // 删除所有模组
    const mods = [...modStore.mods]
    for (const mod of mods) {
      await modStore.deleteMod(mod.mod_id)
      console.log('已删除模组:', mod.mod_id)
    }

    // 重新加载数据
    await versionStore.loadVersions()
    await accountStore.loadAccounts()
    await modStore.loadMods()

    alert('所有数据已清理完成！')
  } catch (e) {
    console.error('清理数据失败:', e)
    alert('清理数据失败: ' + (e instanceof Error ? e.message : String(e)))
  }
}

function handleKeydown(e: KeyboardEvent) {
  // UI-20 修复: 输入框/文本域聚焦时不触发调试面板, 避免影响用户输入反引号字符
  const target = e.target as HTMLElement | null
  if (target) {
    const tag = target.tagName
    if (tag === 'INPUT' || tag === 'TEXTAREA' || target.isContentEditable) {
      return
    }
  }
  if (e.key === '`' || e.key === '~') {
    showDebug.value = !showDebug.value
  }
}

function retryInit() {
  doInit()
}

/** 读取"启动时最小化"设置: 配置已加载时以配置为准, 否则回退到本地标记 */
function startMinimizedSetting(): boolean {
  const cfgValue = (configStore.config?.game as any)?.startMinimized
  if (typeof cfgValue === 'boolean') return cfgValue
  try {
    return localStorage.getItem('zty-start-minimized') === '1'
  } catch {
    return false
  }
}

/** 启动游戏时最小化启动器窗口 */
async function minimizeForGameLaunch() {
  if (!startMinimizedSetting()) return
  try {
    await getCurrentWindow().minimize()
  } catch (e) {
    console.warn('启动游戏时最小化窗口失败:', e)
  }
}

/** 启动失败/取消时恢复启动器窗口, 方便用户看到错误信息 */
async function restoreAfterLaunchFailure() {
  try {
    const win = getCurrentWindow()
    await win.unminimize()
    await win.show()
    await win.setFocus()
  } catch (e) {
    console.warn('恢复启动器窗口失败:', e)
  }
}
/** 启动时最小化: 尽早执行, 并在窗口首次显示后补一次 */
async function applyStartMinimized() {
  if (!startMinimizedSetting()) return
  try {
    await getCurrentWindow().minimize()
    setTimeout(() => {
      getCurrentWindow().minimize().catch(() => {})
    }, 800)
  } catch (e) {
    console.warn('启动时最小化窗口失败:', e)
  }
}

// 悬浮控制条显示后按实际尺寸重新约束位置, 避免超出窗口
watch([musicEnabled, musicCurrentTrack], async () => {
  if (!musicEnabled.value || !musicCurrentTrack.value) return
  await nextTick()
  if (musicPos.value) {
    musicPos.value = clampMusicPos(musicPos.value.x, musicPos.value.y)
  }
})

onMounted(async () => {
  window.addEventListener('keydown', handleKeydown)
  window.addEventListener('resize', onMusicResize)
  restoreMusicPosition()
  // 尽早尝试最小化, 避免初始化耗时导致窗口长时间可见
  await applyStartMinimized()
  await nextTick()
  await doInit()
  // 配置加载完成后再次确认 (以持久化配置为准)
  await applyStartMinimized()
  void checkUpdateOnStartup()
  // 恢复上次开启的背景音乐 (不受初始化结果影响)
  void musicPlayer.restore()
  try {
    await setupOverlayIntegration()
  } catch (e) {
    console.warn('悬浮工具箱初始化失败:', e)
  }
})

// UI-01 修复: 监听初始化状态, 完成后若存在 redirect query 则跳回原目标路由
// 使用 immediate: true 是为了在 doInit 已完成的场景下 (如热重载后) 也能立即触发
watch(() => appStore.isInitialized, (initialized) => {
  if (!initialized) return
  const redirect = route.query.redirect
  if (typeof redirect === 'string' && redirect && redirect !== '/' && redirect !== route.path) {
    // 使用 replace 而非 push, 避免在浏览器历史中留下带 redirect 参数的中间记录
    router.replace(redirect)
  }
}, { immediate: true })

onUnmounted(() => {
  window.removeEventListener('keydown', handleKeydown)
  window.removeEventListener('resize', onMusicResize)
  // Bug-046 修复: 移除全局错误监听器, 避免热重载时累积泄漏
  window.removeEventListener('error', handleGlobalError)
  window.removeEventListener('unhandledrejection', handleUnhandledRejection)
  // 清理悬浮工具箱事件监听
  if (unlistenOverlayHotkey) { unlistenOverlayHotkey(); unlistenOverlayHotkey = null }
  if (unlistenOverlayMusic) { unlistenOverlayMusic(); unlistenOverlayMusic = null }
  if (unlistenOverlayOpenAi) { unlistenOverlayOpenAi(); unlistenOverlayOpenAi = null }
  if (unlistenOverlayRequest) { unlistenOverlayRequest(); unlistenOverlayRequest = null }
  if (unlistenLaunchForOverlay) { unlistenLaunchForOverlay(); unlistenLaunchForOverlay = null }
})
</script>

<style>
#app-container {
  min-height: 100vh;
}

.router-shell {
  height: 100vh;
}

.init-error-banner {
  position: fixed;
  top: 0;
  left: 0;
  right: 0;
  background: #fee2e2;
  border-bottom: 1px solid #ef4444;
  padding: 12px 20px;
  display: flex;
  align-items: center;
  gap: 12px;
  z-index: 9999;
  color: #dc2626;
}

.init-error-banner i {
  font-size: 18px;
}

.init-error-banner span {
  flex: 1;
  font-weight: 500;
}

.retry-btn {
  background: #dc2626;
  color: white;
  border: none;
  padding: 6px 16px;
  border-radius: 4px;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 14px;
}

.retry-btn:hover {
  background: #b91c1c;
}

.init-loading {
  position: fixed;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  background: var(--bg-primary);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 16px;
  z-index: 9998;
}

.init-loading i {
  font-size: 48px;
  color: var(--primary);
}

/* 深色主题: 初始化遮罩跟随应用底色, 不再是一整块纯色 */
html.dark .init-loading {
  background: var(--app-bg);
}

.init-loading span {
  font-size: 18px;
  color: var(--text-secondary);
}

/* ============ 背景音乐悬浮控制条 ============ */
.music-mini-player {
  position: fixed;
  right: 20px;
  bottom: 20px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  max-width: 460px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-lg);
  z-index: 9000;
  cursor: grab;
  user-select: none;
  touch-action: none;
}

.music-mini-player.dragging {
  cursor: grabbing;
}

.music-mini-disc {
  width: 32px;
  height: 32px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
  font-size: 14px;
  flex-shrink: 0;
}

.music-mini-disc.playing {
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.music-mini-info {
  display: flex;
  flex-direction: column;
  min-width: 0;
  margin-right: 4px;
}

.music-mini-title {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-primary);
  max-width: 200px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.music-mini-status {
  font-size: 10px;
  color: var(--text-muted);
}

.music-mini-btn {
  width: 28px;
  height: 28px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  font-size: 12px;
  cursor: pointer;
  flex-shrink: 0;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.music-mini-btn:hover {
  color: var(--text-primary);
  background: var(--bg-tertiary);
}

.music-mini-btn.primary {
  background: var(--primary-dark);
  color: #fff;
}

.music-mini-btn.primary:hover {
  color: #fff;
  opacity: 0.9;
}

.music-mini-btn.close {
  background: transparent;
}

.music-mini-btn.close:hover {
  color: var(--danger);
}

.debug-panel {
  position: fixed;
  bottom: 20px;
  left: 20px;
  width: 350px;
  max-height: 400px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  box-shadow: var(--shadow-lg);
  z-index: 9999;
  overflow: hidden;
}

.debug-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 12px 16px;
  background: var(--bg-secondary);
  border-bottom: 1px solid var(--border);
}

.debug-header h3 {
  margin: 0;
  font-size: 14px;
}

.debug-content {
  padding: 16px;
  max-height: 340px;
  overflow-y: auto;
}

.debug-section {
  margin-bottom: 16px;
}

.debug-section h4 {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
  margin: 0 0 8px;
}

.debug-section p {
  margin: 4px 0;
  font-size: 12px;
  font-family: var(--font-mono);
}

.debug-section .btn-secondary {
  width: 100%;
  margin-top: 8px;
  padding: 7px 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
  color: var(--text-primary);
  font-size: 12px;
  cursor: pointer;
}

.debug-section .btn-secondary:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.debug-time-input {
  width: 100%;
  padding: 6px 8px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
  color: var(--text-primary);
  font-family: var(--font-mono);
  font-size: 12px;
}

.debug-time-actions {
  display: flex;
  gap: 8px;
}

.debug-time-actions .btn-secondary {
  flex: 1;
  width: auto;
}

.debug-section .btn-secondary:disabled {
  opacity: 0.5;
  cursor: default;
}

.debug-password-row {
  display: flex;
  gap: 8px;
  margin-top: 8px;
}

.debug-password-row .debug-time-input {
  flex: 1;
}

.debug-password-row .btn-secondary {
  width: auto;
  margin-top: 0;
  flex: 0 0 auto;
}

.debug-error {
  color: var(--danger);
  font-size: 12px;
  margin-top: 6px;
}

.debug-unlocked {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: 8px;
  font-size: 12px;
  color: var(--success);
}

.debug-unlocked .btn-secondary {
  width: auto;
  margin-top: 0;
}

.debug-check {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 10px;
  font-size: 12px;
  color: var(--text-primary);
  cursor: pointer;
}

.debug-check input {
  accent-color: var(--primary);
  cursor: pointer;
}

.debug-section .debug-hint {
  margin-top: 6px;
  font-size: 11px;
  line-height: 1.5;
  color: var(--text-muted);
}
</style>
