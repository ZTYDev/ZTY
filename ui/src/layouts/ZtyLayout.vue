<template>
  <div
    class="app-container zty-shell"
    :class="{ 'dark': isDarkTheme, 'is-maximized': isMaximized }"
  >
    <!-- 加载屏幕 -->
    <div v-if="isLoading" class="loading-screen">
      <div class="loading-content">
        <div class="logo-container">
          <img src="/logo.png" alt="Zest To You" class="logo-img" />
        </div>
        <h1 class="logo-text">Zest To You</h1>
        <div class="loading-bar">
          <div class="loading-progress"></div>
        </div>
        <p class="loading-text">正在启动</p>
      </div>
    </div>

    <div v-else class="main-layout">
      <!-- 背景层 -->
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

      <!-- 顶部导航: 沿用 ZTY 原本的「品牌 / 横排导航 / 工具」三段结构 -->
      <header class="top-nav" data-tauri-drag-region>
        <div class="nav-left" data-tauri-drag-region>
          <div class="logo">
            <img src="/logo-small.png" alt="Zest To You" class="logo-icon-small" />
            <span class="app-name">ZTY</span>
          </div>
        </div>

        <nav class="nav-center" aria-label="主导航">
          <router-link
            v-for="item in navItems"
            :key="item.path"
            :to="item.path"
            :title="item.label"
            class="nav-item"
            :class="{ active: isActive(item.path) }"
          >
            <img v-if="item.iconImg" :src="item.iconImg" alt="" class="mc-icon nav-item-icon" />
            <i v-else :class="item.icon" class="nav-item-icon"></i>
            <span>{{ item.label }}</span>
          </router-link>
        </nav>

        <div class="nav-right" data-tauri-drag-region>
          <div ref="moreWrap" class="nav-more">
            <button
              ref="moreBtnEl"
              type="button"
              class="icon-btn more-icon-btn"
              :class="{ 'is-active': moreActive, 'is-open': showMore }"
              title="更多页面"
              aria-haspopup="menu"
              :aria-expanded="showMore"
              @click="toggleMore"
            >
              <i class="pi pi-ellipsis-h"></i>
            </button>

            <Teleport to="body">
              <Transition name="more-fade">
                <div
                  v-if="showMore"
                  ref="morePanelEl"
                  class="more-panel"
                  :style="moreStyle"
                  role="menu"
                  aria-label="更多页面"
                >
                  <div class="more-quick">
                    <router-link
                      v-for="item in moreQuick"
                      :key="item.path"
                      :to="item.path"
                      class="more-quick-item"
                      :class="{ active: isMoreItemActive(item) }"
                      role="menuitem"
                      @click="showMore = false"
                    >
                      <img :src="item.icon" alt="" class="more-icon" />
                      <span>{{ item.label }}</span>
                    </router-link>
                  </div>

                  <div v-for="group in MORE_NAV" :key="group.label" class="more-group">
                    <span class="more-group-label">{{ group.label }}</span>
                    <router-link
                      v-for="item in group.items"
                      :key="item.path"
                      :to="item.path"
                      class="more-item"
                      :class="{ active: isMoreItemActive(item) }"
                      role="menuitem"
                      @click="showMore = false"
                    >
                      <img :src="item.icon" alt="" class="more-icon" />
                      <span class="more-text">
                        <strong>{{ item.label }}</strong>
                        <small v-if="item.hint">{{ item.hint }}</small>
                      </span>
                    </router-link>
                  </div>
                </div>
              </Transition>
            </Teleport>
          </div>

          <button class="icon-btn" @click="showShortcutHelp = true" title="键盘快捷键 (Ctrl + /)">
            <i class="pi pi-question-circle"></i>
          </button>
          <button class="icon-btn" @click="toggleTheme" title="切换主题">
            <i :class="isDarkTheme ? 'pi pi-sun' : 'pi pi-moon'"></i>
          </button>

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

      <main ref="pageHost" class="main-content">
        <router-view v-slot="{ Component }">
          <Transition :name="transitionName" :css="transitionEnabled">
            <component :is="Component" :key="route.path" class="page-layer" />
          </Transition>
        </router-view>
      </main>

      <!-- 整合包拖拽导入蒙层 -->
      <Transition name="modpack-overlay">
        <div v-if="runtime.modpackDragging.value" class="modpack-drop-overlay">
          <div class="modpack-drop-card">
            <span class="modpack-drop-icon" aria-hidden="true"></span>
            <p class="modpack-drop-title">释放以导入整合包</p>
            <p class="modpack-drop-hint">支持 .zip / .mrpack 格式</p>
          </div>
        </div>
      </Transition>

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

      <AiAssistantPanel />
      <ConfirmDialog />
      <AccountReloginDialog />
      <DownloadFloating />

      <div v-if="showShortcutHelp" class="shortcut-overlay" @click.self="showShortcutHelp = false">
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
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { getCurrentWindow } from '@tauri-apps/api/window'
import AiAssistantPanel from '@/components/AiAssistantPanel.vue'
import ConfirmDialog from '@/components/ConfirmDialog.vue'
import AccountReloginDialog from '@/components/AccountReloginDialog.vue'
import DownloadFloating from '@/components/DownloadFloating.vue'
import { closeWikiBrowser } from '@/api/wiki'
import { pageTransitionDuration, pageTransitionSuppressed } from '@/utils/pageTransition'
import { getBackgroundVideoUrl } from '@/utils/backgroundVideo'
import { useAccountStore } from '@/stores/account'
import { MC_ICONS } from '@/utils/mcIcons'
import { MORE_NAV, PRIMARY_NAV, type NavEntry } from '@/config/navigation'
import { useLauncherRuntime } from '@/composables/useLauncherRuntime'
import { usePageMotion } from '@/composables/usePageMotion'

const router = useRouter()
const route = useRoute()
const accountStore = useAccountStore()
const runtime = useLauncherRuntime(router)

// 页面级动效编排: 分区错峰入场 + 卡片鼠标跟随高光
const pageHost = ref<HTMLElement | null>(null)
usePageMotion(pageHost)

// 与美西螈一致的切换节奏, 但方向改为"水平横移", 与顶部导航方向一致
const transitionName = 'page-fade'
const transitionEnabled = computed(
  () => pageTransitionDuration.value > 0 && !pageTransitionSuppressed.value
)

// ZTY 原本的六个一级入口, 顺序与原版一致
interface NavItem {
  path: string
  label: string
  iconImg?: string
  icon?: string
}

const navItems: NavItem[] = [
  { path: '/', label: '首页', iconImg: MC_ICONS.grass },
  { path: '/accounts', label: '账号', icon: 'pi pi-user' },
  { path: '/versions', label: '版本', iconImg: MC_ICONS.anvil },
  { path: '/netplay', label: '联机', iconImg: MC_ICONS.redstoneLampOn },
  { path: '/settings', label: '设置', icon: 'pi pi-cog' },
  { path: '/about', label: '关于', icon: 'pi pi-info-circle' }
]

// ===== 「更多」浮层: 与美西螈共用 MORE_NAV 定义 =====
const showMore = ref(false)
const moreWrap = ref<HTMLElement | null>(null)
const moreBtnEl = ref<HTMLElement | null>(null)
const morePanelEl = ref<HTMLElement | null>(null)
const moreStyle = ref<Record<string, string>>({})

function placeMore() {
  const btn = moreBtnEl.value
  if (!btn) return
  const rect = btn.getBoundingClientRect()
  const width = Math.min(620, window.innerWidth - 24)
  const left = Math.max(12, window.innerWidth - width - 16)
  moreStyle.value = {
    top: `${Math.round(rect.bottom + 10)}px`,
    left: `${Math.round(left)}px`,
    width: `${Math.round(width)}px`,
    maxHeight: `${Math.round(Math.max(220, window.innerHeight - rect.bottom - 24))}px`
  }
}

function toggleMore() {
  if (showMore.value) {
    showMore.value = false
    return
  }
  placeMore()
  showMore.value = true
}

function onMoreResize() {
  if (showMore.value) placeMore()
}

function isMoreItemActive(item: NavEntry): boolean {
  const [path, queryStr] = item.path.split('?')
  if (route.path !== path) return false
  if (!queryStr) return true
  const params = new URLSearchParams(queryStr)
  return Array.from(params.entries()).every(
    ([key, value]) => String(route.query[key] ?? '') === value
  )
}

const moreQuick = computed(() => {
  const topPaths = navItems.map((item) => item.path)
  return PRIMARY_NAV.filter((item) => !topPaths.includes(item.path))
})

const moreActive = computed(() => {
  const inQuick = moreQuick.value.some((item) => isMoreItemActive(item))
  return inQuick || MORE_NAV.some((group) => group.items.some((item) => isMoreItemActive(item)))
})

function onMorePointerDown(event: PointerEvent) {
  if (!showMore.value) return
  const target = event.target as Node | null
  if (!target) return
  if (moreBtnEl.value?.contains(target)) return
  if (morePanelEl.value?.contains(target)) return
  showMore.value = false
}

function onMoreKeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape' || !showMore.value) return
  showMore.value = false
  event.preventDefault()
}

watch(
  () => route.path,
  () => {
    showMore.value = false
  }
)

function isActive(path: string) {
  if (path === '/') return route.path === '/'
  if (path === '/netplay') {
    return route.path.startsWith('/netplay') || route.path.startsWith('/radmin')
  }
  return route.path.startsWith(path)
}

const isLoading = ref(true)
const isMaximized = ref(false)

// ===== 主题 =====
const currentTheme = ref(localStorage.getItem('zty-theme') || 'system')
const isDarkTheme = computed(() => {
  if (currentTheme.value === 'system') {
    return window.matchMedia('(prefers-color-scheme: dark)').matches
  }
  return currentTheme.value === 'dark'
})

function applyTheme() {
  document.documentElement.classList.toggle('dark', isDarkTheme.value)
}

function toggleTheme() {
  // 与原版一致: 浅色 -> 深色 -> 跟随系统 -> 浅色
  if (currentTheme.value === 'light') {
    currentTheme.value = 'dark'
  } else if (currentTheme.value === 'dark') {
    currentTheme.value = 'system'
  } else {
    currentTheme.value = 'light'
  }
  localStorage.setItem('zty-theme', currentTheme.value)
  window.dispatchEvent(new CustomEvent('zty-theme-changed', { detail: currentTheme.value }))
  applyTheme()
}

function handleExternalThemeChange(event: Event) {
  const value = (event as CustomEvent).detail
  if (value === 'light' || value === 'dark' || value === 'system') {
    currentTheme.value = value
    applyTheme()
  }
}

function handleSystemThemeChange() {
  applyTheme()
}

// ===== 背景 =====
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
    if (bgVal === 'custom-video') return { bgValue: bgVal, image: '' }
    return { bgValue: bgVal, image: `/assets/${bgVal}.webp` }
  } catch {
    return { bgValue: '', image: '' }
  }
}

const backgroundImage = ref('')
const backgroundVideoUrl = ref('')

async function applyBackgroundState(bgValue: string, imageUrl: string) {
  if (bgValue === 'custom-video') {
    backgroundImage.value = ''
    backgroundVideoUrl.value = await getBackgroundVideoUrl()
    return
  }
  backgroundVideoUrl.value = ''
  backgroundImage.value = imageUrl
}

const bgLayerStyle = computed(() => {
  const style: Record<string, string> = { opacity: 'var(--window-opacity, 1)' }
  if (backgroundImage.value) {
    style.backgroundImage = `url(${backgroundImage.value})`
    style.backgroundSize = 'cover'
    style.backgroundPosition = 'center'
    style.backgroundRepeat = 'no-repeat'
  }
  return style
})

const bgHandler = (e: Event) => {
  const detail = (e as CustomEvent).detail
  void applyBackgroundState(detail?.bgValue || '', detail?.bgImage || '')
}

// ===== 窗口 =====
async function minimizeWindow() {
  try {
    await getCurrentWindow().minimize()
  } catch (e) {
    console.error('最小化失败:', e)
  }
}

async function toggleMaximize() {
  try {
    const win = getCurrentWindow()
    const maximized = await win.isMaximized()
    if (maximized) await win.unmaximize()
    else await win.maximize()
    isMaximized.value = !maximized
  } catch (e) {
    console.error('最大化切换失败:', e)
  }
}

async function closeWindow() {
  try {
    await getCurrentWindow().close()
  } catch (e) {
    console.error('关闭窗口失败:', e)
  }
}

// ===== 快捷键 =====
const showShortcutHelp = ref(false)

const shortcutList = computed(() => [
  { label: '切换导航页', keys: ['Ctrl', '1 ~ 6'] },
  { label: '运行日志', keys: ['Ctrl', 'L'] },
  { label: '截图管理', keys: ['Ctrl', 'Shift', 'S'] },
  { label: '切换明暗主题', keys: ['Ctrl', 'Shift', 'T'] },
  { label: '显示快捷键', keys: ['Ctrl', '/'] },
  { label: '关闭弹窗 / 帮助', keys: ['Esc'] }
])

function isEditableTarget(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null
  if (!el) return false
  const tag = el.tagName
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable
}

function handleGlobalShortcut(event: KeyboardEvent) {
  if (event.key === 'Escape' && showShortcutHelp.value) {
    showShortcutHelp.value = false
    event.preventDefault()
    return
  }

  const withCtrl = event.ctrlKey || event.metaKey
  if (!withCtrl || event.altKey) return
  if (isEditableTarget(event.target)) return

  const key = event.key.toLowerCase()

  if (!event.shiftKey && key >= '1' && key <= '9') {
    const target = navItems[Number(key) - 1]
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

watch(
  () => route.path,
  (path, previous) => {
    // 仅在"从 Wiki 页离开"时销毁内置 WebView, 避免原生子窗口挡住其它页面
    if (previous === '/wiki' && path !== '/wiki') {
      closeWikiBrowser().catch(() => {})
    }
  }
)

let unlistenResized: (() => void) | null = null

onMounted(async () => {
  applyTheme()
  if (currentTheme.value === 'system') {
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', handleSystemThemeChange)
  }
  window.addEventListener('keydown', handleGlobalShortcut)
  window.addEventListener('zty-theme-changed', handleExternalThemeChange)
  window.addEventListener('diy-background-changed', bgHandler)
  document.addEventListener('pointerdown', onMorePointerDown)
  window.addEventListener('keydown', onMoreKeydown)
  window.addEventListener('resize', onMoreResize)

  const initialBackground = readBackgroundConfig()
  void applyBackgroundState(initialBackground.bgValue, initialBackground.image)

  try {
    const win = getCurrentWindow()
    isMaximized.value = await win.isMaximized()
    unlistenResized = await win.onResized(() => {
      win.isMaximized().then((max) => { isMaximized.value = max }).catch(() => {})
    })
  } catch (e) {
    console.warn('注册窗口事件监听器失败 (可能在浏览器环境):', e)
  }

  if (accountStore.accounts.length === 0 && !accountStore.loading) {
    void accountStore.loadAccounts().catch(() => {})
  }

  setTimeout(() => {
    isLoading.value = false
  }, 100)
})

onUnmounted(() => {
  if (unlistenResized) { unlistenResized(); unlistenResized = null }
  window.removeEventListener('keydown', handleGlobalShortcut)
  window.removeEventListener('zty-theme-changed', handleExternalThemeChange)
  window.removeEventListener('diy-background-changed', bgHandler)
  document.removeEventListener('pointerdown', onMorePointerDown)
  window.removeEventListener('keydown', onMoreKeydown)
  window.removeEventListener('resize', onMoreResize)
  if (currentTheme.value === 'system') {
    window.matchMedia('(prefers-color-scheme: dark)').removeEventListener('change', handleSystemThemeChange)
  }
})
</script>

<style scoped>
.zty-shell {
  border-radius: var(--window-radius);
  overflow: hidden;
}

.zty-shell.is-maximized {
  border-radius: 0;
}

/* ===== 加载屏 ===== */
.loading-screen {
  position: fixed;
  inset: 0;
  z-index: 9999;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--app-bg);
}

.loading-content {
  text-align: center;
}

.logo-img {
  width: 240px;
  height: 90px;
  object-fit: contain;
}

.logo-text {
  margin: 12px 0 20px;
  font-size: 22px;
  font-weight: 600;
  color: var(--text-primary);
}

.loading-bar {
  width: 200px;
  height: 3px;
  margin: 0 auto 12px;
  border-radius: 2px;
  overflow: hidden;
  background: var(--bg-tertiary);
}

.loading-progress {
  height: 100%;
  background: var(--primary);
  animation: zty-loading 1.4s ease-in-out infinite;
}

@keyframes zty-loading {
  0% { width: 0; margin-left: 0; }
  50% { width: 100%; margin-left: 0; }
  100% { width: 0; margin-left: 100%; }
}

.loading-text {
  font-size: 12.5px;
  color: var(--text-muted);
}

/* ===== 主框架 ===== */
.main-layout {
  position: relative;
  display: flex;
  flex-direction: column;
  height: 100vh;
  background: var(--app-bg);
}

/* 背景层用 absolute 而不是 fixed:
   固定定位会以视口为包含块, 不受外壳 border-radius + overflow 裁切,
   导致背景图盖到圆角外面; 顶部导航则因为缺少层级被背景层压住. */
.bg-layer {
  position: absolute;
  inset: 0;
  z-index: 0;
  pointer-events: none;
  overflow: hidden;
  background-size: cover;
  background-position: center;
  background-repeat: no-repeat;
}

.bg-video {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

/* ===== 顶部标题栏: 品牌 / 导航 / 工具 三段式 ===== */
.title-bar {
  position: relative;
  z-index: 5;
  display: flex;
  align-items: center;
  gap: 16px;
  height: 48px;
  flex-shrink: 0;
  padding: 0 10px 0 16px;
  background: var(--surface-2);
  border-bottom: 1px solid var(--surface-5);
}

.title-left {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.logo-icon-small {
  width: 22px;
  height: 22px;
  object-fit: contain;
}

.app-name {
  font-size: 14px;
  font-weight: 700;
  color: var(--text-primary);
  white-space: nowrap;
}

/* 水平导航: 与美西螈的图标栏同源, 只是转向 */
.top-nav {
  display: flex;
  align-items: center;
  gap: 2px;
  flex: 1;
  min-width: 0;
  height: 34px;
  padding: 3px;
  overflow-x: auto;
  scrollbar-width: none;
  border-radius: var(--radius-md);
  background: var(--surface-3);
}

.top-nav::-webkit-scrollbar {
  display: none;
}

.top-nav-item {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 28px;
  padding: 0 10px;
  flex-shrink: 0;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12.5px;
  font-weight: 600;
  text-decoration: none;
  white-space: nowrap;
  cursor: pointer;
  transition: background-color var(--dur-control, 0.16s) ease, color var(--dur-control, 0.16s) ease;
}

.top-nav-item:hover {
  background: var(--surface-4);
  color: var(--text-primary);
}

.top-nav-item.active {
  background: var(--surface-4);
  color: var(--text-primary);
  box-shadow: var(--shadow-button);
}

.top-nav-item.active::after {
  content: '';
  position: absolute;
  left: 50%;
  bottom: -3px;
  width: 14px;
  height: 2px;
  border-radius: 1px;
  background: var(--primary);
  transform: translateX(-50%);
}

.top-nav-icon {
  width: 15px;
  height: 15px;
  object-fit: contain;
  filter: var(--ax-icon-filter, none);
  opacity: 0.8;
}

.top-nav-item.active .top-nav-icon {
  opacity: 1;
}

html.dark .top-nav-icon {
  --ax-icon-filter: invert(1);
}

.more-caret {
  font-size: 9px;
  opacity: 0.6;
}

/* ===== 右侧工具区 ===== */
.title-right {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

.icon-btn {
  width: 30px;
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.icon-btn:hover {
  background: var(--surface-4);
  color: var(--text-primary);
}

.icon-btn i {
  font-size: 14px;
}

.account-chip {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: 30px;
  max-width: 168px;
  padding: 0 10px 0 3px;
  border: none;
  border-radius: 999px;
  background: var(--surface-3);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.account-chip:hover {
  background: var(--surface-4);
}

.account-avatar {
  width: 24px;
  height: 24px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  background: var(--surface-4);
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 700;
}

.account-avatar img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  image-rendering: pixelated;
}

.account-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.window-controls {
  display: flex;
  gap: 2px;
  margin-left: 4px;
}

.window-btn {
  width: 32px;
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.window-btn:hover {
  background: var(--surface-4);
  color: var(--text-primary);
}

.window-btn.close:hover {
  background: var(--danger);
  color: #fff;
}

.window-btn i {
  font-size: 12px;
}

/* ===== 内容区 ===== */
.main-content {
  position: relative;
  z-index: 2;
  flex: 1;
  min-height: 0;
  padding: 20px 24px 24px;
  overflow-y: auto;
  overflow-x: hidden;
  background: color-mix(in srgb, var(--surface-1) calc(var(--content-surface-opacity, 1) * 100%), transparent);
}

.page-layer {
  min-width: 0;
  min-height: 100%;
  height: 100%;
}

/* 页面切换: 擦除式揭示 (骨架扫光 → 内容), 三套布局共用同一套关键帧 */
.page-fade-enter-active {
  animation: pageWipeReveal var(--d-slow) var(--ease-out) both;
  will-change: clip-path, opacity;
}

.page-fade-leave-active {
  position: absolute;
  inset: 24px;
  z-index: 2;
  animation: pageWipeHide var(--d-base) var(--ease-in-out) both;
  pointer-events: none;
  will-change: clip-path, opacity;
}

/* ===== 整合包蒙层 / 快捷键面板: 与美西螈保持一致的字形与留白 ===== */
.modpack-drop-overlay {
  position: fixed;
  inset: 0;
  z-index: 9998;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  background: color-mix(in srgb, var(--primary) 8%, transparent);
}

.modpack-drop-overlay.importing {
  pointer-events: auto;
  background: rgba(17, 24, 39, 0.55);
}

.modpack-drop-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 28px 40px;
  border: 1px dashed var(--accent-line);
  border-radius: var(--panel-radius);
  background: var(--bg-primary);
  box-shadow: var(--shadow-lg);
  text-align: center;
}

.modpack-drop-icon {
  display: inline-block;
  width: 30px;
  height: 30px;
  background-color: var(--primary);
  -webkit-mask: url('/axolotl-file-icons/mrpack.svg') center / contain no-repeat;
  mask: url('/axolotl-file-icons/mrpack.svg') center / contain no-repeat;
}

.modpack-drop-card i {
  font-size: 26px;
  color: var(--primary);
}

.modpack-drop-title {
  margin: 2px 0 0;
  font-size: 15px;
  font-weight: 600;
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
  overflow: hidden;
  border-radius: 3px;
  background: var(--bg-tertiary);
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
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  background: var(--bg-primary);
  box-shadow: var(--shadow-lg);
}

.shortcut-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 10px;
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
}

.shortcut-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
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
  gap: 4px;
}

.shortcut-keys kbd {
  min-width: 22px;
  padding: 2px 6px;
  border: 1px solid var(--border);
  border-radius: 4px;
  background: var(--bg-tertiary);
  color: var(--text-primary);
  font-family: var(--font-mono);
  font-size: 11px;
  text-align: center;
}

.shortcut-hint {
  margin: 12px 0 0;
  font-size: 12px;
  color: var(--text-muted);
}

/* 窄窗口: 收起文字标签只留图标, 保证导航与工具区不换行 */
@media (max-width: 1080px) {
  .top-nav-item span {
    display: none;
  }

  .top-nav-item {
    padding: 0 8px;
  }

  .account-name {
    display: none;
  }

  .account-chip {
    padding: 0 3px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .page-fade-enter-active,
  .page-fade-leave-active {
    animation: none;
  }

  .more-fade-enter-active,
  .more-fade-leave-active {
    transition: none;
  }
}

/* ===== ZTY 原版顶部导航样式: 覆盖上面美西螈风格的胶囊导航 ===== */
.top-nav {
  position: relative;
  z-index: 30;
  flex: 0 0 auto;
  height: 56px;
  min-width: 0;
  padding: 0 20px;
  gap: 0;
  overflow: visible;
  border-radius: 0;
  background: var(--bg-secondary);
  border-bottom: 1px solid var(--border);
}

/* 深色主题: 导航条融进外壳的渐变底, 只留一条分隔线, 让顶部保持最深 */
html.dark .top-nav {
  background: transparent;
}

.nav-left,
.nav-right {
  flex: 1;
  display: flex;
  align-items: center;
  min-width: 0;
}

.nav-right {
  justify-content: flex-end;
  gap: 12px;
}

.logo {
  display: flex;
  align-items: center;
  gap: 10px;
}

.logo-icon-small {
  width: 24px;
  height: 24px;
}

.app-name {
  font-size: 15px;
  font-weight: 600;
}

.nav-center {
  display: flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
}

.nav-center::-webkit-scrollbar {
  display: none;
}

.nav-item {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 34px;
  padding: 0 12px;
  flex-shrink: 0;
  border-radius: var(--ctl-radius);
  color: var(--text-secondary);
  text-decoration: none;
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.nav-item:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.nav-item.active {
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.nav-item-icon {
  width: 18px;
  height: 18px;
  object-fit: contain;
  filter: none;
  opacity: 1;
}

.nav-item i.nav-item-icon {
  width: auto;
  height: auto;
  font-size: 16px;
}

/* ===== 「更多」浮层 ===== */
.nav-more {
  position: relative;
  display: flex;
  align-items: center;
}

.more-icon-btn.is-open,
.more-icon-btn.is-active {
  background: var(--accent-soft);
  color: var(--primary);
}

.more-panel {
  position: fixed;
  padding: 8px;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px 10px;
  align-items: start;
  align-content: start;
  overflow-y: auto;
  overscroll-behavior: contain;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg, 12px);
  box-shadow: var(--shadow-lg);
  z-index: 800;
}

.more-quick {
  grid-column: 1 / -1;
  display: flex;
  gap: 4px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--border);
}

.more-quick-item {
  flex: 1 1 0;
  min-width: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 32px;
  padding: 0 6px;
  border: none;
  background: transparent;
  font-family: inherit;
  cursor: pointer;
  border-radius: var(--ctl-radius);
  color: var(--text-primary);
  font-size: 12.5px;
  font-weight: 500;
  text-decoration: none;
  white-space: nowrap;
  transition: background-color 0.15s ease;
}

.more-quick-item:hover {
  background: var(--bg-tertiary);
}

.more-quick-item.active {
  background: var(--accent-soft);
  color: var(--primary);
}

.more-group {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.more-group-label {
  padding: 2px 8px 3px;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--text-muted);
}

.more-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 8px;
  border-radius: var(--ctl-radius);
  color: var(--text-primary);
  text-decoration: none;
  font-size: 13px;
  transition: background-color 0.15s ease;
}

.more-item:hover {
  background: var(--bg-tertiary);
}

.more-item.active {
  background: var(--accent-soft);
}

.more-item.active strong {
  color: var(--primary);
}

.more-icon {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  object-fit: contain;
  opacity: 0.85;
}

html.dark .more-icon {
  filter: invert(1);
}

.more-text {
  display: flex;
  align-items: baseline;
  gap: 6px;
  min-width: 0;
  line-height: 1.35;
}

.more-text strong {
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
}

.more-text small {
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.more-fade-enter-active,
.more-fade-leave-active {
  transition: opacity 0.14s ease, transform 0.14s ease;
}

.more-fade-enter-from,
.more-fade-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}

@media (prefers-reduced-motion: reduce) {
  .more-fade-enter-active,
  .more-fade-leave-active {
    transition: none;
  }
}

.nav-right .icon-btn {
  width: 32px;
  height: 32px;
}

.nav-right .window-controls {
  gap: 4px;
  margin-left: 8px;
}

.nav-right .window-btn {
  height: 32px;
}

.main-content {
  padding: 24px;
  background: color-mix(
    in srgb,
    var(--bg-secondary) calc(var(--content-surface-opacity, 1) * 100%),
    transparent
  );
}

@media (max-width: 1080px) {
  .nav-item {
    padding: 8px 10px;
  }

  .nav-item span {
    display: none;
  }
}
</style>
