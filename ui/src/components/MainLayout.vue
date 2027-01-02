<template>
  <div
    class="app-container"
    :class="{ 'dark': isDarkTheme, 'easter-egg': easterEggActive, 'is-maximized': isMaximized }"
  >
    <!-- 加载屏幕 -->
    <div v-if="isLoading" class="loading-screen">
      <div class="loading-content">
        <div class="logo-container">
          <div class="logo-icon">
            <img src="/logo.png" alt="Zest To You" class="logo-img" />
          </div>
          <h1 class="logo-text">Zest To You</h1>
        </div>
        <div class="loading-bar">
          <div class="loading-progress"></div>
        </div>
        <p class="loading-text">正在启动</p>
      </div>
    </div>

    <!-- 主应用 -->
    <div v-else class="main-layout">
      <!-- 独立背景层（窗口透明度仅作用于此） -->
      <div class="bg-layer" :style="bgLayerStyle">
        <video
          v-if="backgroundVideoUrl"
          class="bg-video"
          :src="backgroundVideoUrl"
          autoplay
          loop
          muted
          playsinline
        ></video>
      </div>
      <!-- 背景模糊层：独立成层，避免主内容区使用 backdrop-filter 后成为
           position: fixed 的包含块，导致弹窗以滚动内容顶部为参照 -->
      <div class="bg-blur-layer diy-blur-background"></div>
      <!-- 顶部导航 -->
      <header class="title-bar" data-tauri-drag-region>
        <div class="title-left" data-tauri-drag-region>
          <div class="logo">
            <img src="/logo-small.png" alt="Zest To You" class="logo-icon-small" />
            <span class="app-name">Zest To You</span>
          </div>
        </div>

        <!-- 导航已移至左侧竖向任务栏 -->

        <div class="title-right" data-tauri-drag-region-exclude>
          <!-- 快捷键帮助 -->
          <button class="icon-btn" @click="showShortcutHelp = true" title="键盘快捷键 (Ctrl + /)">
            <i class="pi pi-question-circle"></i>
          </button>

          <!-- 主题切换 -->
          <button class="icon-btn" @click="toggleTheme" title="切换主题">
            <i :class="isDarkTheme ? 'pi pi-sun' : 'pi pi-moon'"></i>
          </button>

          <!-- 最小化/关闭 -->
          <div class="window-controls">
            <button class="window-btn minimize" @click="minimizeWindow" title="最小化">
              <i class="pi pi-minus"></i>
            </button>
            <button class="window-btn maximize" @click="toggleMaximize" title="最大化">
              <i :class="isMaximized ? 'pi pi-window-restore' : 'pi pi-window-maximize'"></i>
            </button>
            <button class="window-btn close" @click="closeWindow" title="关闭">
              <i class="pi pi-times"></i>
            </button>
          </div>
        </div>
      </header>

      <!-- 主体: 左侧竖向导航 + 右侧内容区 -->
      <div
        class="shell-body"
        :style="{
          '--page-transition-duration': `${pageTransitionDuration}ms`,
          '--page-enter-duration': `${pageEnterDuration}ms`,
          '--page-leave-duration': `${pageLeaveDuration}ms`
        }"
      >
        <AxNavRail />

        <main ref="pageHost" class="main-content">
          <router-view v-slot="{ Component }">
            <Transition name="page-slide" :css="transitionEnabled">
              <component :is="Component" :key="route.path" class="page-layer" />
            </Transition>
          </router-view>
        </main>

        <!-- 拖动分隔条调整右侧栏宽度 -->
        <div
          v-if="rightSidebarOpen"
          class="rail-resizer rail-resizer-right"
          role="separator"
          aria-orientation="vertical"
          aria-label="调整右侧栏宽度"
          @pointerdown="startRightResize"
        ></div>

        <!-- 右侧边栏: 当前账号与快捷操作 (所有页面常驻) -->
        <aside v-if="rightSidebarOpen" class="right-sidebar" :style="{ width: `${rightWidth}px` }">
          <div class="right-sidebar-head">
            <span class="right-sidebar-label">当前游玩账号:</span>
            <button class="sidebar-collapse" title="收起边栏" @click="toggleRightSidebar">
              <i class="pi pi-angle-right"></i>
            </button>
          </div>

          <div class="sidebar-account">
            <div class="sidebar-account-row" @click="router.push('/accounts')">
              <div class="sidebar-avatar" :style="sidebarAvatarStyle">
                <img
                  v-if="sidebarAccount?.avatarUrl"
                  :src="sidebarAccount.avatarUrl"
                  :alt="sidebarAccount.username"
                />
                <span v-else>{{ (sidebarAccount?.username || '?').charAt(0).toUpperCase() }}</span>
              </div>
              <div class="sidebar-account-info">
                <strong>{{ sidebarAccount?.username || '未添加账号' }}</strong>
                <span>{{ sidebarAccount ? sidebarAccountTypeLabel : '添加账号后可在此快速切换' }}</span>
              </div>
            </div>
            <button class="sidebar-manage" @click="router.push('/accounts')">
              {{ sidebarAccount ? '管理账号' : '添加账号' }}
            </button>
          </div>

          <div class="sidebar-divider"></div>

          <!-- 快捷操作与当前页面无关, 只在首页出现, 其余页面把宽度让给内容区 -->
          <nav v-if="route.path === '/'" class="sidebar-section">
            <span class="right-sidebar-label">快捷操作</span>
            <button class="sidebar-link" @click="router.push('/versions')">
              <i class="pi pi-download"></i>
              <span>下载版本</span>
            </button>
            <button class="sidebar-link" @click="router.push('/mods')">
              <i class="pi pi-box"></i>
              <span>模组管理</span>
            </button>
            <button class="sidebar-link" @click="router.push('/screenshots')">
              <i class="pi pi-image"></i>
              <span>截图</span>
            </button>
            <button class="sidebar-link" @click="router.push('/logs')">
              <i class="pi pi-list"></i>
              <span>运行日志</span>
            </button>
          </nav>
        </aside>
        <button
          v-else
          class="sidebar-expand"
          title="展开边栏"
          @click="toggleRightSidebar"
        >
          <i class="pi pi-angle-left"></i>
        </button>
      </div>

      <!-- 整合包拖拽导入蒙层: 后端监听窗口 DragDropEvent 并 emit 事件 -->
      <Transition name="modpack-overlay">
        <div v-if="runtime.modpackDragging.value" class="modpack-drop-overlay">
          <div class="modpack-drop-card">
            <span class="modpack-drop-icon" aria-hidden="true"></span>
            <p class="modpack-drop-title">释放以导入整合包</p>
            <p class="modpack-drop-hint">支持 .zip / .mrpack 格式</p>
          </div>
        </div>
      </Transition>

      <!-- 整合包导入进度提示 -->
      <Transition name="modpack-overlay">
        <div v-if="runtime.modpackImporting.value" class="modpack-drop-overlay importing">
          <div class="modpack-drop-card">
            <i class="pi pi-spin pi-spinner"></i>
            <p class="modpack-drop-title">正在导入整合包</p>
            <p class="modpack-drop-hint">{{ runtime.modpackImportStatus.value }}</p>
            <div v-if="runtime.modpackImportPercent.value !== null" class="modpack-progress-track">
              <div
                class="modpack-progress-fill"
                :style="{ width: runtime.modpackImportPercent.value + '%' }"
              ></div>
            </div>
          </div>
        </div>
      </Transition>

      <!-- AI 助手浮动面板 -->
      <AiAssistantPanel />

      <!-- 全局自绘确认框: 替代 window.confirm -->
      <ConfirmDialog />

      <!-- 登录有效期到期后的重新登录弹窗(微软设备码 / 皮肤站密码) -->
      <AccountReloginDialog />

      <!-- 后台下载悬浮窗: 离开下载页后仍能看到进度 -->
      <DownloadFloating />

      <!-- 键盘快捷键帮助 -->
      <div
        v-if="showShortcutHelp"
        class="shortcut-overlay"
        @click.self="showShortcutHelp = false"
      >
        <div class="shortcut-card">
          <div class="shortcut-header">
            <h3>键盘快捷键</h3>
            <button class="icon-btn" @click="showShortcutHelp = false" title="关闭">
              <i class="pi pi-times"></i>
            </button>
          </div>
          <div class="shortcut-list">
            <div v-for="item in shortcutList" :key="item.label" class="shortcut-row">
              <span class="shortcut-desc">{{ item.label }}</span>
              <span class="shortcut-keys">
                <kbd v-for="key in item.keys" :key="key">{{ key }}</kbd>
              </span>
            </div>
          </div>
          <p class="shortcut-hint">在输入框中输入文字时，快捷键不会触发</p>
        </div>
      </div>

      <!-- 彩蛋提示 -->
      <Transition name="easter-toast">
        <div v-if="easterToast" class="easter-toast">
          <i class="pi pi-sparkles"></i>
          <span>{{ easterEggActive ? '彩蛋主题已开启，再次输入秘籍可关闭' : '彩蛋主题已关闭' }}</span>
        </div>
      </Transition>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { getCurrentWindow } from '@tauri-apps/api/window'
import AiAssistantPanel from '@/components/AiAssistantPanel.vue'
import AxNavRail from '@/components/AxNavRail.vue'
import ConfirmDialog from '@/components/ConfirmDialog.vue'
import AccountReloginDialog from '@/components/AccountReloginDialog.vue'
import DownloadFloating from '@/components/DownloadFloating.vue'
import { closeWikiBrowser } from '@/api/wiki'
import { pageTransitionDuration, pageTransitionSuppressed } from '@/utils/pageTransition'
import { getBackgroundVideoUrl } from '@/utils/backgroundVideo'
import { SHORTCUT_NAV } from '@/config/navigation'
import { useAccountStore } from '@/stores/account'
import { useAvatarShape } from '@/utils/avatarShape'
import { useLauncherRuntime } from '@/composables/useLauncherRuntime'
import { usePageMotion } from '@/composables/usePageMotion'

// 页面与导航切换动画是否启用 (由「设置 → 个性化 → 界面切换动画」控制)
// 卡片展开为详情的共享元素过渡期间临时关闭，交给原生 View Transition
const transitionEnabled = computed(() => pageTransitionDuration.value > 0 && !pageTransitionSuppressed.value)
// 与美西螈一致的淡入淡出节奏: 进入稍长、离开更短
const pageEnterDuration = computed(() => Math.round(pageTransitionDuration.value * 0.75))
const pageLeaveDuration = computed(() => Math.round(pageTransitionDuration.value * 0.5))

const route = useRoute()
const router = useRouter()
// 全局下载进度 / 整合包拖拽 / MCP 桥接: 三套布局外壳共用的运行期能力
const runtime = useLauncherRuntime(router)

// 页面级动效编排: 分区错峰入场 + 卡片鼠标跟随高光
const pageHost = ref<HTMLElement | null>(null)
usePageMotion(pageHost)

// 左侧导航为固定宽度的图标+文字栏, 由 AxNavRail 自己维护宽度

// ===== 右侧边栏: 当前账号与快捷操作, 宽度可拖动 =====
const accountStore = useAccountStore()

const sidebarAccount = computed(
  () =>
    // 用户刚切换的账号优先, 其次是后端标记的激活账号, 最后回退到列表第一个
    accountStore.selectedAccount ||
    accountStore.activeAccount ||
    accountStore.accounts[0] ||
    null
)

const sidebarAccountTypeLabel = computed(() => {
  const type = sidebarAccount.value?.account_type
  // 术语表: 微软账号 / 离线账号 / 皮肤站账号
  if (type === 'microsoft' || type === 'mojang') return '微软账号'
  if (type === 'yggdrasil') return sidebarAccount.value?.server_name || '皮肤站账号'
  return '离线账号'
})

// 右侧账号头像跟随「头像形状」设置 (44px 预览尺寸)
const avatarShape = useAvatarShape()
const sidebarAvatarStyle = computed(() => ({
  borderRadius: avatarShape.radius(44)
}))

// 右侧栏显示/收起, 状态持久化; 所有页面都保留, 由用户自行收起
const rightSidebarOpen = ref(localStorage.getItem('zty-right-sidebar') !== '0')

function toggleRightSidebar() {
  rightSidebarOpen.value = !rightSidebarOpen.value
  localStorage.setItem('zty-right-sidebar', rightSidebarOpen.value ? '1' : '0')
}

const savedRightWidth = Number(localStorage.getItem('zty-right-width') || 0)
const rightWidth = ref(
  savedRightWidth >= 220 && savedRightWidth <= 420 ? savedRightWidth : 300
)

let rightResizing = false
let rightStartX = 0
let rightStartWidth = 0

function onRightResizeMove(event: PointerEvent) {
  if (!rightResizing) return
  const next = Math.min(420, Math.max(220, rightStartWidth + (rightStartX - event.clientX)))
  rightWidth.value = next
}

function stopRightResize() {
  if (!rightResizing) return
  rightResizing = false
  localStorage.setItem('zty-right-width', String(rightWidth.value))
  window.removeEventListener('pointermove', onRightResizeMove)
  window.removeEventListener('pointerup', stopRightResize)
}

function startRightResize(event: PointerEvent) {
  rightResizing = true
  rightStartX = event.clientX
  rightStartWidth = rightWidth.value
  window.addEventListener('pointermove', onRightResizeMove)
  window.addEventListener('pointerup', stopRightResize)
  event.preventDefault()
}

// 键盘快捷键帮助面板
const showShortcutHelp = ref(false)
// 导航页数量直接取自导航配置, 不再写死 "1 ~ 7"
const shortcutList = computed(() => [
  { label: '切换导航页', keys: ['Ctrl', `1 ~ ${SHORTCUT_NAV.length}`] },
  { label: '运行日志', keys: ['Ctrl', 'L'] },
  { label: '截图管理', keys: ['Ctrl', 'Shift', 'S'] },
  { label: '切换明暗主题', keys: ['Ctrl', 'Shift', 'T'] },
  { label: '显示快捷键', keys: ['Ctrl', '/'] },
  { label: '关闭弹窗 / 帮助', keys: ['Esc'] }
])

// 隐藏彩蛋主题: 输入 ↑↑↓↓←→←→ 解锁, 再次输入关闭
const KONAMI_SEQUENCE = [
  'ArrowUp',
  'ArrowUp',
  'ArrowDown',
  'ArrowDown',
  'ArrowLeft',
  'ArrowRight',
  'ArrowLeft',
  'ArrowRight'
]
let konamiIndex = 0
const easterEggActive = ref(localStorage.getItem('zty-easter-egg') === '1')
const easterToast = ref(false)
let easterTimer: ReturnType<typeof setTimeout> | null = null

function toggleEasterEgg() {
  easterEggActive.value = !easterEggActive.value
  localStorage.setItem('zty-easter-egg', easterEggActive.value ? '1' : '0')
  easterToast.value = true
  if (easterTimer) clearTimeout(easterTimer)
  easterTimer = setTimeout(() => {
    easterToast.value = false
    easterTimer = null
  }, 3000)
}

/** 判断事件目标是否为可输入控件: 在输入框里不劫持快捷键 */
function isEditableTarget(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null
  if (!el) return false
  const tag = el.tagName
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable
}

function handleGlobalShortcut(event: KeyboardEvent) {
  // 彩蛋秘籍: 方向键序列 (输入框内不触发)
  if (!isEditableTarget(event.target)) {
    if (event.key === KONAMI_SEQUENCE[konamiIndex]) {
      konamiIndex += 1
      if (konamiIndex === KONAMI_SEQUENCE.length) {
        konamiIndex = 0
        toggleEasterEgg()
      }
    } else {
      konamiIndex = event.key === KONAMI_SEQUENCE[0] ? 1 : 0
    }
  }

  if (event.key === 'Escape') {
    if (showShortcutHelp.value) {
      showShortcutHelp.value = false
      event.preventDefault()
      return
    }
    return
  }

  const withCtrl = event.ctrlKey || event.metaKey
  if (!withCtrl) return
  if (isEditableTarget(event.target)) return
  if (event.altKey) return

  const key = event.key.toLowerCase()

  // Ctrl + 1~9: 按左侧导航顺序切换页面 (与图标顺序同源)
  if (!event.shiftKey && key >= '1' && key <= '9') {
    const index = Number(key) - 1
    const target = SHORTCUT_NAV[index]
    if (target) {
      event.preventDefault()
      void router.push(target.path)
    }
    return
  }

  if (event.shiftKey && key === 's') {
    event.preventDefault()
    void router.push('/screenshots')
  } else if (event.shiftKey && key === 't') {
    event.preventDefault()
    toggleTheme()
  } else if (!event.shiftKey && key === 'l') {
    event.preventDefault()
    void router.push('/logs')
  } else if (key === '/') {
    event.preventDefault()
    showShortcutHelp.value = !showShortcutHelp.value
  }
}

const isLoading = ref(true)
const isMaximized = ref(false)
const currentTheme = ref(localStorage.getItem('zty-theme') || 'system')

// 背景: 从 localStorage 读取个性化设置 (图片 / 视频)
function readBackgroundConfig(): { bgValue: string; image: string } {
  try {
    const saved = localStorage.getItem('zty-personalization')
    if (!saved) return { bgValue: '', image: '' }
    const parsed = JSON.parse(saved)
    const bgVal: string = parsed.bgImage || ''
    if (!bgVal || bgVal === 'bg-none') return { bgValue: bgVal, image: '' }
    if (bgVal === 'custom') {
      return { bgValue: bgVal, image: localStorage.getItem('zty-custom-bg') || '' }
    }
    if (bgVal === 'custom-video') {
      return { bgValue: bgVal, image: '' }
    }
    return { bgValue: bgVal, image: `/assets/${bgVal}.webp` }
  } catch {
    return { bgValue: '', image: '' }
  }
}

const backgroundImage = ref('')
const backgroundVideoUrl = ref('')

/** 按当前背景类型应用图片或视频 */
async function applyBackgroundState(bgValue: string, imageUrl: string) {
  if (bgValue === 'custom-video') {
    backgroundImage.value = ''
    backgroundVideoUrl.value = await getBackgroundVideoUrl()
    return
  }
  backgroundVideoUrl.value = ''
  backgroundImage.value = imageUrl
}

// 背景层样式（图片 + 窗口透明度，不影响内容）
const bgLayerStyle = computed(() => {
  const style: Record<string, string> = { opacity: 'var(--window-opacity, 1)' }
  if (backgroundImage.value) {
    style.backgroundImage = `url(${backgroundImage.value})`
    style.backgroundSize = 'cover'
    style.backgroundPosition = 'center'
    style.backgroundRepeat = 'no-repeat'
    style.backgroundAttachment = 'fixed'
  }
  return style
})

// diy-background-changed 事件处理器
const bgHandler = (e: Event) => {
  const detail = (e as CustomEvent).detail
  void applyBackgroundState(detail?.bgValue || '', detail?.bgImage || '')
}

const isDarkTheme = computed(() => {
  if (currentTheme.value === 'system') {
    return window.matchMedia('(prefers-color-scheme: dark)').matches
  }
  return currentTheme.value === 'dark'
})

// 导航项与快捷键共用 @/config/navigation 的一份配置, 不再各自维护

// 离开 Wiki 页面时立即销毁内置 WebView.
// 该控件是原生子窗口, 会浮在所有 HTML 之上; 若残留会挡住其它标签页的点击.
watch(
  () => route.path,
  (path, previous) => {
    // 仅在"从 Wiki 页离开"时销毁, 避免每次切页都无意义地调用一次命令
    if (previous === '/wiki' && path !== '/wiki') {
      closeWikiBrowser().catch(() => {})
    }
  }
)

function toggleTheme() {
  if (currentTheme.value === 'light') {
    currentTheme.value = 'dark'
  } else if (currentTheme.value === 'dark') {
    currentTheme.value = 'system'
  } else {
    currentTheme.value = 'light'
  }
  localStorage.setItem('zty-theme', currentTheme.value)
  applyTheme()
}

function applyTheme() {
  if (isDarkTheme.value) {
    document.documentElement.classList.add('dark')
  } else {
    document.documentElement.classList.remove('dark')
  }
}

async function minimizeWindow() {
  try {
    const window = getCurrentWindow()
    await window.minimize()
  } catch (e) {
    console.error('最小化失败:', e)
  }
}

async function toggleMaximize() {
  try {
    const window = getCurrentWindow()
    const maximized = await window.isMaximized()
    if (maximized) {
      await window.unmaximize()
    } else {
      await window.maximize()
    }
    isMaximized.value = !maximized
  } catch (e) {
    console.error('最大化切换失败:', e)
  }
}

async function closeWindow() {
  try {
    const window = getCurrentWindow()
    await window.close()
  } catch (e) {
    console.error('关闭窗口失败:', e)
  }
}

// Bug F-09 修复(方案B): 响应式主题系统
// 使用具名函数 (非匿名箭头函数) 以便 removeEventListener
function handleSystemThemeChange() {
  applyTheme()
}

// 引导页 / 设置页切换主题时同步顶部图标与 .dark 类
function handleExternalThemeChange(event: Event) {
  const value = (event as CustomEvent).detail
  if (value === 'light' || value === 'dark' || value === 'system') {
    currentTheme.value = value
    applyTheme()
  }
}

// Bug F-15 修复(方案B): 窗口事件清理函数引用
// Tauri 2.0 无 onMaximized/onUnmaximized 事件, 使用 onResized 内部检查 isMaximized()
let unlistenResized: (() => void) | null = null

onMounted(async () => {
  // 全局键盘快捷键
  window.addEventListener('keydown', handleGlobalShortcut)
  window.addEventListener('zty-theme-changed', handleExternalThemeChange)
  // 加载保存的主题
  const savedTheme = localStorage.getItem('zty-theme')
  if (savedTheme) {
    currentTheme.value = savedTheme
  }
  applyTheme()

  // Bug F-09 修复(方案B): 如果初始主题为 system, 立即注册系统主题变化监听器
  if (currentTheme.value === 'system') {
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', handleSystemThemeChange)
  }

  // Bug F-15 修复(方案B): 初始状态从后端窗口获取, 并注册 Tauri 窗口事件监听器
  // onResized 在最大化/还原时也会触发 (窗口尺寸变化), 在此同步 isMaximized 状态
  try {
    const window = getCurrentWindow()
    isMaximized.value = await window.isMaximized()
    unlistenResized = await window.onResized(() => {
      window.isMaximized().then(max => { isMaximized.value = max }).catch(() => {})
    })
  } catch (e) {
    console.warn('注册窗口事件监听器失败 (可能在浏览器环境):', e)
  }

  // 初始化背景: 图片或视频背景
  const initialBackground = readBackgroundConfig()
  void applyBackgroundState(initialBackground.bgValue, initialBackground.image)

  // 监听 diy-background-changed 事件 (由 useDiyEffects.applyEffects 触发)
  window.addEventListener('diy-background-changed', bgHandler)

  // 模拟加载 - 缩短时间
  setTimeout(() => {
    isLoading.value = false
  }, 100)

  // 右侧边栏需要当前账号信息; 账号页尚未打开时在后台加载一次
  if (accountStore.accounts.length === 0 && !accountStore.loading) {
    void accountStore.loadAccounts().catch(() => {})
  }
})

// Bug F-09 修复(方案B): 使用 watch 在主题切换为 system 时注册监听器, 切换为其他值时移除监听器
watch(currentTheme, (newTheme, oldTheme) => {
  if (oldTheme === 'system' && newTheme !== 'system') {
    // 从 system 切换到其他值: 移除监听器
    window.matchMedia('(prefers-color-scheme: dark)').removeEventListener('change', handleSystemThemeChange)
  } else if (oldTheme !== 'system' && newTheme === 'system') {
    // 从其他值切换到 system: 注册监听器
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', handleSystemThemeChange)
  }
})

onUnmounted(() => {
  stopRightResize()
  // Bug F-09 修复(方案B): 移除系统主题变化监听器
  if (currentTheme.value === 'system') {
    window.matchMedia('(prefers-color-scheme: dark)').removeEventListener('change', handleSystemThemeChange)
  }
  // Bug F-15 修复(方案B): 清理 Tauri 窗口事件监听器
  if (unlistenResized) { unlistenResized(); unlistenResized = null }
  // 移除背景事件监听
  window.removeEventListener('diy-background-changed', bgHandler)
  // 移除全局快捷键监听
  window.removeEventListener('keydown', handleGlobalShortcut)
  window.removeEventListener('zty-theme-changed', handleExternalThemeChange)
  // 清理彩蛋提示定时器
  if (easterTimer) { clearTimeout(easterTimer); easterTimer = null }
})
</script>

<style scoped>
/* 加载屏幕 */
.loading-screen {
  position: fixed;
  inset: 0;
  background: var(--app-bg);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 9999;
}

.loading-content {
  text-align: center;
}

.logo-container {
  margin-bottom: 40px;
}

.logo-icon {
  width: 260px;
  height: 100px;
  margin: 0 auto 16px;
}

.logo-img {
  width: 100%;
  height: 100%;
  object-fit: contain;
}

.logo-text {
  margin: 0;
  font-size: 24px;
  font-weight: 600;
  color: var(--text-primary);
}

.loading-bar {
  width: 200px;
  height: 4px;
  background: var(--bg-tertiary);
  border-radius: 2px;
  margin: 0 auto 12px;
  overflow: hidden;
}

.loading-progress {
  height: 100%;
  background: var(--primary);
  border-radius: 2px;
  animation: loading 1.5s ease-in-out infinite;
}

.loading-text {
  color: var(--text-secondary);
  font-size: 13px;
}

@keyframes loading {
  0% { width: 0; margin-left: 0; }
  50% { width: 100%; margin-left: 0; }
  100% { width: 0; margin-left: 100%; }
}

/* 窗口圆角: 跟随「个性化 → 窗口圆角」, 最大化时取消 */
.app-container {
  border-radius: var(--window-radius);
  overflow: hidden;
}

.app-container.is-maximized {
  border-radius: 0;
}

/* 主布局 */
.main-layout {
  height: 100vh;
  display: flex;
  flex-direction: column;
  position: relative;
  background: var(--bg-primary);
}

/* 深色主题: 底色换成上深下浅的竖向渐变, 浅色主题不受影响 */
html.dark .main-layout {
  background: var(--app-bg);
}

/* 独立背景层：图片按 window-opacity 透明，不影响内容
 * 用 absolute 而不是 fixed: fixed 以视口为包含块, 不受外壳圆角裁切,
 * 背景图会盖到窗口四角的圆角外面 (看起来像小脚) */
.bg-layer {
  position: absolute;
  inset: 0;
  z-index: 0;
  pointer-events: none;
  overflow: hidden;
  background-size: cover;
  background-position: center;
  background-repeat: no-repeat;
  transition: opacity 0.3s;
}

.bg-video {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

/* 背景模糊层：只负责模糊背景层，本身不参与内容布局 */
.bg-blur-layer {
  position: fixed;
  inset: 0;
  z-index: 0;
  pointer-events: none;
}

/* 顶部标题栏: 拖拽区域 + 窗口控制 */
.title-bar {
  height: 48px;
  flex-shrink: 0;
  background: var(--surface-3);
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 16px 0 20px;
  -webkit-app-region: drag;
  position: relative;
  z-index: 2;
}

.title-left {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.title-right {
  display: flex;
  align-items: center;
  gap: 8px;
  -webkit-app-region: no-drag;
}

.logo {
  display: flex;
  align-items: center;
  gap: 10px;
}

.logo-icon-small {
  width: 24px;
  height: 24px;
  object-fit: contain;
}

.app-name {
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
}

/* 左侧竖向任务栏与右侧内容区 */
.shell-body {
  flex: 1;
  min-height: 0;
  display: flex;
  position: relative;
  z-index: 1;
  background: var(--surface-3);
}

/* 图标按钮 */
.icon-btn {
  width: 32px;
  height: 32px;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.icon-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.icon-btn i {
  font-size: 15px;
}

/* 窗口控制按钮 */
.window-controls {
  display: flex;
  gap: 4px;
  margin-left: 8px;
}

.window-btn {
  width: 32px;
  height: 32px;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.window-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.window-btn.close:hover {
  background: var(--danger);
  color: white;
}

.window-btn i {
  font-size: 12px;
}

/* 主内容区 */
.main-content {
  flex: 1;
  min-width: 0;
  overflow: auto;
  padding: 24px;
  background: color-mix(in srgb, var(--surface-1) calc(var(--content-surface-opacity, 1) * 100%), transparent);
  position: relative;
  z-index: 1;
  border-top-left-radius: var(--radius-xl);
  overflow-x: hidden;
}

/* 左右两栏分隔条: 拖动自定义左侧导航宽度 */
.rail-resizer {
  position: relative;
  z-index: 20;
  width: 4px;
  flex-shrink: 0;
  cursor: col-resize;
  background: transparent;
}

.rail-resizer::after {
  content: '';
  position: absolute;
  top: 0;
  bottom: 0;
  left: 1px;
  width: 2px;
  background: transparent;
  transition: background-color 0.15s ease;
}

.rail-resizer:hover::after,
.rail-resizer:active::after {
  background: var(--primary);
}

.rail-resizer-right::after {
  left: auto;
  right: 1px;
}

/* 右侧边栏: 当前账号与快捷操作 */
.right-sidebar {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 16px;
  min-width: 0;
  overflow-y: auto;
  overflow-x: hidden;
  background: var(--surface-2);
  border-left: 1px solid var(--surface-4);
}

.right-sidebar-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.right-sidebar-label {
  font-size: 14px;
  font-weight: 600;
  letter-spacing: 0;
  color: var(--color-text-default);
}

.sidebar-collapse {
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color var(--dur-control) ease, color var(--dur-control) ease;
}

.sidebar-collapse:hover {
  background: var(--surface-3);
  color: var(--text-primary);
}

.sidebar-expand {
  position: absolute;
  top: 50%;
  right: 0;
  z-index: 3;
  width: 18px;
  height: 56px;
  display: flex;
  align-items: center;
  justify-content: center;
  transform: translateY(-50%);
  border: 1px solid var(--surface-4);
  border-right: none;
  border-radius: var(--radius-sm) 0 0 var(--radius-sm);
  background: var(--surface-2);
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color var(--dur-control) ease, color var(--dur-control) ease;
}

.sidebar-expand:hover {
  background: var(--surface-3);
  color: var(--text-primary);
}

.sidebar-account {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 10px 12px;
  border-radius: var(--ctl-radius);
  background: var(--surface-4);
  border: none;
  margin-top: 10px;
}

.sidebar-account-row {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
  cursor: pointer;
}

.sidebar-account-row::after {
  content: '';
  width: 8px;
  height: 8px;
  margin-left: auto;
  flex-shrink: 0;
  border-right: 2px solid var(--text-muted);
  border-bottom: 2px solid var(--text-muted);
  transform: rotate(45deg);
  opacity: 0.7;
}

.sidebar-manage {
  display: none;
}

.sidebar-avatar {
  width: 44px;
  height: 44px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  border-radius: var(--radius-md);
  background: var(--surface-4);
  color: var(--text-secondary);
  font-size: 16px;
  font-weight: 700;
}

.sidebar-avatar img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  image-rendering: pixelated;
}

.sidebar-account-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.sidebar-account-info strong {
  font-size: 14px;
  font-weight: 700;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sidebar-account-info span {
  font-size: 12px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sidebar-manage {
  width: 100%;
  height: 32px;
  border: none;
  border-radius: var(--radius-md);
  background: var(--surface-4);
  box-shadow: inset 0 0 0 1px var(--surface-5);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  transition: filter 0.15s ease;
}

.sidebar-manage:hover {
  filter: brightness(var(--hover-brightness, 0.96));
}

.sidebar-divider {
  height: 1px;
  background: var(--surface-4);
}

.sidebar-section {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.sidebar-section .right-sidebar-label {
  padding: 0 4px 6px;
}

.sidebar-link {
  display: flex;
  align-items: center;
  gap: 10px;
  height: 36px;
  padding: 0 10px;
  border: none;
  border-radius: var(--radius-md);
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 14px;
  font-weight: 500;
  text-align: left;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.sidebar-link i {
  font-size: 15px;
}

.sidebar-link:hover {
  background: var(--surface-3);
  color: var(--text-primary);
}

@media (max-width: 1000px) {
  .right-sidebar,
  .rail-resizer-right,
  .sidebar-expand {
    display: none;
  }
}

/* 页面根节点撑满可用高度, 保证 Wiki 等使用 height:100% 的页面尺寸正确 */
.page-layer {
  min-width: 0;
  min-height: 100%;
  height: 100%;
}

/* 页面切换过渡: 擦除式揭示 (骨架扫光 → 内容)
 * 旧页面被一道从左向右的擦除带吃掉, 同时新页面沿同一边界显现 */
.page-slide-enter-active {
  animation: pageWipeReveal var(--page-enter-duration, var(--d-slow)) var(--ease-out) both;
  will-change: clip-path, opacity;
}

.page-slide-leave-active {
  position: absolute;
  inset: 0;
  z-index: 2;
  animation: pageWipeHide var(--page-leave-duration, var(--d-base)) var(--ease-in-out) both;
  pointer-events: none;
  will-change: clip-path, opacity;
}

@media (prefers-reduced-motion: reduce) {
  .page-slide-enter-active,
  .page-slide-leave-active {
    animation: none;
  }
}

/* 整合包拖拽导入蒙层 */
.modpack-drop-overlay {
  position: fixed;
  inset: 0;
  background: color-mix(in srgb, var(--primary) 8%, transparent);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 9998;
  pointer-events: none;
}

.modpack-drop-overlay.importing {
  background: rgba(17, 24, 39, 0.55);
  pointer-events: auto;
}

.modpack-drop-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 28px 40px;
  background: var(--bg-primary);
  border: 1px dashed var(--accent-line);
  border-radius: var(--panel-radius);
  box-shadow: var(--shadow-lg);
  text-align: center;
}

.modpack-drop-card i {
  font-size: 28px;
  color: var(--primary);
}

.modpack-drop-icon {
  display: inline-block;
  width: 30px;
  height: 30px;
  background-color: var(--primary);
  -webkit-mask: url('/axolotl-file-icons/mrpack.svg') center / contain no-repeat;
  mask: url('/axolotl-file-icons/mrpack.svg') center / contain no-repeat;
}

.modpack-drop-title {
  margin: 4px 0 0;
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
}

.modpack-drop-hint {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.modpack-progress-track {
  width: 100%;
  min-width: 260px;
  height: 6px;
  margin-top: 6px;
  border-radius: 3px;
  background: var(--bg-tertiary);
  overflow: hidden;
}

.modpack-progress-fill {
  height: 100%;
  border-radius: 3px;
  background: var(--primary);
}

.modpack-overlay-enter-active,
.modpack-overlay-leave-active {
  transition: opacity 0.2s ease;
}

.modpack-overlay-enter-from,
.modpack-overlay-leave-to {
  opacity: 0;
}

/* 键盘快捷键帮助面板 */
.shortcut-overlay {
  position: fixed;
  inset: 0;
  z-index: 999;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(0, 0, 0, 0.45);
}

.shortcut-card {
  width: min(420px, 90vw);
  padding: 20px;
  border-radius: var(--panel-radius);
  border: 1px solid var(--border);
  background: var(--bg-primary);
  box-shadow: var(--shadow-lg);
}

.shortcut-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 12px;
}

.shortcut-header h3 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
}

.shortcut-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.shortcut-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 0;
  border-bottom: 1px solid var(--border);
}

.shortcut-row:last-child {
  border-bottom: none;
}

.shortcut-desc {
  font-size: 13px;
  color: var(--text-secondary);
}

.shortcut-keys {
  display: flex;
  align-items: center;
  gap: 4px;
}

.shortcut-keys kbd {
  min-width: 22px;
  padding: 2px 6px;
  border-radius: 4px;
  border: 1px solid var(--border);
  background: var(--bg-tertiary);
  color: var(--text-primary);
  font-size: 11px;
  font-family: var(--font-mono);
  text-align: center;
}

.shortcut-hint {
  margin: 12px 0 0;
  font-size: 12px;
  color: var(--text-muted);
}

/* 隐藏彩蛋主题 */
.app-container.easter-egg .logo-icon-small {
  animation: easter-hue 6s linear infinite;
}

.app-container.easter-egg :deep(.rail-item.active) {
  background: linear-gradient(90deg, #ff6b8a, #a06bff, #6ba3ff);
  color: #fff;
}

.app-container.easter-egg :deep(.page-title) {
  background: linear-gradient(90deg, #ff6b8a, #a06bff, #6ba3ff);
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
}

@keyframes easter-hue {
  to {
    filter: hue-rotate(360deg);
  }
}

.easter-toast {
  position: fixed;
  left: 50%;
  bottom: 24px;
  transform: translateX(-50%);
  z-index: 1000;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 14px;
  border-radius: var(--radius-md);
  background: var(--bg-primary);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-lg);
  color: var(--text-primary);
  font-size: 13px;
}

.easter-toast i {
  color: var(--text-secondary);
}

.easter-toast-enter-active,
.easter-toast-leave-active {
  transition: opacity 0.25s ease, transform 0.25s ease;
}

.easter-toast-enter-from,
.easter-toast-leave-to {
  opacity: 0;
  transform: translateX(-50%) translateY(12px);
}
</style>
