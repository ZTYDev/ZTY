<template>
  <div
    class="app-container pcl-shell"
    :class="{ 'dark': isDarkTheme, 'is-maximized': isMaximized }"
  >
    <!-- 加载屏幕 -->
    <div v-if="isLoading" class="loading-screen">
      <img src="/logo-small.png" alt="Zest To You" class="loading-logo" />
      <span class="loading-text">正在启动 Zest To You</span>
    </div>

    <div v-else class="pcl-root">
      <!-- 背景层: 用户设置过背景时才铺图 -->
      <div v-if="backgroundImage || backgroundVideoUrl" class="bg-layer" :style="bgLayerStyle">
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

      <!-- 标题栏: 蓝色底, 左侧 PCL, 居中胶囊导航, 右侧最小化 / 关闭 -->
      <header class="pcl-titlebar" data-tauri-drag-region>
        <div class="pcl-logo" data-tauri-drag-region>
          <img src="/logo-small.png" alt="Zest To You" class="pcl-logo-img" />
          <span>ZTY</span>
        </div>

        <nav class="pcl-title-nav" data-tauri-drag-region-exclude aria-label="主导航">
          <button
            v-for="tab in tabs"
            :key="tab.key"
            type="button"
            class="pcl-title-tab"
            :class="{ active: section === tab.key }"
            @click="goSection(tab.path)"
          >
            <i :class="tab.icon"></i>
            <span>{{ tab.label }}</span>
          </button>
        </nav>

        <div class="pcl-window-controls" data-tauri-drag-region-exclude>
          <button class="pcl-wbtn" title="最小化" @click="minimizeWindow">
            <i class="pi pi-minus"></i>
          </button>
          <button class="pcl-wbtn close" title="关闭" @click="closeWindow">
            <i class="pi pi-times"></i>
          </button>
        </div>
      </header>

      <div class="pcl-body">
        <!-- 左侧分类栏: 与 PCL 一样按页面切换 -->
        <aside v-if="subnavGroups.length" class="pcl-subnav" aria-label="页面分类">
          <template v-for="group in subnavGroups" :key="group.label || 'root'">
            <span v-if="group.label" class="pcl-subnav-group">{{ group.label }}</span>
            <button
              v-for="item in group.items"
              :key="item.key"
              type="button"
              class="pcl-subnav-item"
              :class="{ active: isSubActive(item) }"
              @click="goSub(item)"
            >
              <i :class="item.icon"></i>
              <span>{{ item.label }}</span>
            </button>
          </template>
        </aside>

        <main ref="pageHost" class="pcl-main" :class="{ 'is-launch': section === 'launch' }">
          <div class="pcl-main-inner">
            <router-view v-slot="{ Component }">
              <Transition name="pcl-fade" :css="transitionEnabled">
                <!--
                  key 必须带上 fullPath: /versions?type=game 与 /versions?type=mod 是同一路由
                  的不同页签, 只按 path 做 key 会让 Vue 复用组件, onMounted 不再触发,
                  切换后仍显示上一个分类的列表 (看起来像「点了按钮没反应 / 跳到别处」)。
                -->
                <component :is="Component" :key="route.fullPath" class="page-layer" />
              </Transition>
            </router-view>
          </div>
        </main>
      </div>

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
import { useLauncherRuntime } from '@/composables/useLauncherRuntime'
import { usePageMotion } from '@/composables/usePageMotion'

const router = useRouter()
const route = useRoute()
const accountStore = useAccountStore()
const runtime = useLauncherRuntime(router)

// 页面级动效编排: 分区错峰入场 + 卡片鼠标跟随高光
const pageHost = ref<HTMLElement | null>(null)
usePageMotion(pageHost)

const transitionEnabled = computed(
  () => pageTransitionDuration.value > 0 && !pageTransitionSuppressed.value
)

// ===== 顶部四个板块: 启动 / 下载 / 设置 / 更多 =====
const tabs = [
  { key: 'launch', label: '启动', icon: 'pi pi-play', path: '/' },
  { key: 'download', label: '下载', icon: 'pi pi-download', path: '/versions?type=game' },
  { key: 'netplay', label: '联机', icon: 'pi pi-users', path: '/multiplayer' },
  { key: 'settings', label: '设置', icon: 'pi pi-cog', path: '/settings?tab=general' },
  { key: 'more', label: '更多', icon: 'pi pi-th-large', path: '/help?topic=help' }
] as const

type SectionKey = (typeof tabs)[number]['key']

const section = computed<SectionKey>(() => {
  const path = route.path
  if (path === '/') return 'launch'
  if (path.startsWith('/settings')) return 'settings'
  if (path.startsWith('/multiplayer') || path.startsWith('/netplay') || path.startsWith('/radmin')) return 'netplay'
  if (
    path.startsWith('/versions') ||
    path.startsWith('/mods') ||
    path.startsWith('/library') ||
    path.startsWith('/instance')
  ) {
    return 'download'
  }
  return 'more'
})

function goSection(path: string) {
  if (path.startsWith('/versions')) activeDownloadKey.value = null
  void router.push(path)
}

// ===== 左侧分类: 与截图一致的条目 =====
interface SubItem {
  key: string
  label: string
  icon: string
  path: string
  tab?: string
  /** 附加查询参数, 例如 { tool: '服务器与联机' } */
  query?: Record<string, string>
}

interface SubGroup {
  label?: string
  items: SubItem[]
}

const downloadGroups: SubGroup[] = [
  {
    label: 'Minecraft',
    items: [
      { key: 'game', label: '游戏下载', icon: 'pi pi-box', path: '/versions?type=game' },
      { key: 'manual', label: '手动安装包', icon: 'pi pi-wrench', path: '/versions?type=manual' }
    ]
  },
  {
    label: '社区资源',
    items: [
      { key: 'mod', label: 'Mod', icon: 'pi pi-puzzle', path: '/versions?type=mod' },
      { key: 'modpack', label: '整合包', icon: 'pi pi-th-large', path: '/versions?type=modpack' },
      { key: 'datapack', label: '数据包', icon: 'pi pi-database', path: '/versions?type=datapack' },
      { key: 'resourcepack', label: '资源包', icon: 'pi pi-image', path: '/versions?type=resourcepack' },
      { key: 'shader', label: '光影包', icon: 'pi pi-sun', path: '/versions?type=shader' }
    ]
  }
]

const netplayGroups: SubGroup[] = [
  {
    items: [
      { key: 'servers', label: '服务器列表', icon: 'pi pi-server', path: '/multiplayer' },
      { key: 'radmin', label: 'Radmin 联机', icon: 'pi pi-wifi', path: '/radmin' },
      // 创建/加入房间、信令服务端都在百宝箱的联机工具里, 这里给一个直达入口,
      // 否则联机能力只能从「更多 → 百宝箱」翻出来, 等于没有入口。
      {
        key: 'netplay',
        label: '创建 / 加入房间',
        icon: 'pi pi-share-alt',
        path: '/help',
        query: { topic: 'toolbox', tool: '服务器与联机' }
      }
    ]
  }
]

const settingsGroups: SubGroup[] = [
  {
    items: [
      { key: 'start', label: '启动', icon: 'pi pi-play', path: '/settings', tab: 'general' },
      { key: 'personal', label: '个性化', icon: 'pi pi-palette', path: '/settings', tab: 'appearance' },
      { key: 'other', label: '其他', icon: 'pi pi-ellipsis-h', path: '/settings', tab: 'update' }
    ]
  }
]

const moreGroups: SubGroup[] = [
  {
    label: '帮助',
    items: [
      { key: 'help', label: '帮助', icon: 'pi pi-question-circle', path: '/help?topic=help' },
      { key: 'wiki', label: '百科', icon: 'pi pi-book', path: '/wiki' },
      { key: 'about', label: '关于与鸣谢', icon: 'pi pi-info-circle', path: '/help?topic=about' }
    ]
  },
  {
    label: '工具',
    items: [
      { key: 'toolbox', label: '百宝箱', icon: 'pi pi-briefcase', path: '/help?topic=toolbox' },
      { key: 'logs', label: '运行日志', icon: 'pi pi-list', path: '/help?topic=logs' },
      { key: 'screenshots', label: '截图', icon: 'pi pi-image', path: '/help?topic=screenshots' },
      { key: 'worlds', label: '世界', icon: 'pi pi-globe', path: '/help?topic=worlds' },
      { key: 'mods', label: 'Mod 管理', icon: 'pi pi-box', path: '/help?topic=mods' }
    ]
  },
  {
    label: '资源',
    items: [
      { key: 'versions', label: '版本管理', icon: 'pi pi-th-large', path: '/version-manage' },
      { key: 'tasks', label: '下载任务', icon: 'pi pi-cloud-download', path: '/downloads' },
      { key: 'skins', label: '皮肤', icon: 'pi pi-user', path: '/skins' },
      { key: 'resources', label: '资源管理', icon: 'pi pi-image', path: '/packs' },
      { key: 'accounts', label: '账号管理', icon: 'pi pi-id-card', path: '/accounts' }
    ]
  }
]

const subnavGroups = computed<SubGroup[]>(() => {
  if (section.value === 'download') return downloadGroups
  if (section.value === 'netplay') return netplayGroups
  if (section.value === 'settings') return settingsGroups
  if (section.value === 'more') return moreGroups
  return []
})

// 下载分类里存在多个入口指向同一页面, 用点击记录保持高亮准确
const activeDownloadKey = ref<string | null>(null)

watch(section, (value) => {
  if (value !== 'download') activeDownloadKey.value = null
})

function isSubActive(item: SubItem) {
  if (section.value === 'settings') {
    const tab = String(route.query.tab || 'general')
    return item.tab === tab
  }
  if (section.value === 'download') {
    if (activeDownloadKey.value) return activeDownloadKey.value === item.key
    return route.fullPath === item.path
  }
  if (section.value === 'more') {
    // /help 下的多个条目共用同一路径, 需要用 query 精确匹配
    if (item.path.startsWith('/help')) {
      return route.path === '/help' && route.fullPath === item.path
    }
    return route.path === item.path
  }
  return item.path === route.path
}

function goSub(item: SubItem) {
  if (section.value === 'download') activeDownloadKey.value = item.key
  if (item.tab) {
    void router.push({ path: item.path, query: { tab: item.tab, ...(item.query || {}) } })
    return
  }
  if (item.query) {
    // 带 query 的条目不能用 path 判重: 同一路径下不同 query 是不同目标,
    // 例如 /help?tool=服务器与联机 要在已处于 /help 时仍能切过去。
    void router.push({ path: item.path, query: item.query })
    return
  }
  if (route.path === item.path) return
  void router.push(item.path)
}

// ===== 主题 =====
const isLoading = ref(true)
const isMaximized = ref(false)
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

// ===== 窗口: PCL 只有最小化与关闭 =====
async function minimizeWindow() {
  try {
    await getCurrentWindow().minimize()
  } catch (e) {
    console.error('最小化失败:', e)
  }
}

async function closeWindow() {
  try {
    await getCurrentWindow().close()
  } catch (e) {
    console.error('关闭窗口失败:', e)
  }
}

watch(
  () => route.path,
  (path, previous) => {
    if (previous === '/wiki' && path !== '/wiki') {
      closeWikiBrowser().catch(() => {})
    }
  }
)

onMounted(async () => {
  applyTheme()
  if (currentTheme.value === 'system') {
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', handleSystemThemeChange)
  }
  window.addEventListener('zty-theme-changed', handleExternalThemeChange)
  window.addEventListener('diy-background-changed', bgHandler)

  const initialBackground = readBackgroundConfig()
  void applyBackgroundState(initialBackground.bgValue, initialBackground.image)

  try {
    const win = getCurrentWindow()
    isMaximized.value = await win.isMaximized()
  } catch (e) {
    console.warn('读取窗口状态失败 (可能在浏览器环境):', e)
  }

  if (accountStore.accounts.length === 0 && !accountStore.loading) {
    void accountStore.loadAccounts().catch(() => {})
  }

  setTimeout(() => {
    isLoading.value = false
  }, 100)
})

onUnmounted(() => {
  window.removeEventListener('zty-theme-changed', handleExternalThemeChange)
  window.removeEventListener('diy-background-changed', bgHandler)
  if (currentTheme.value === 'system') {
    window.matchMedia('(prefers-color-scheme: dark)').removeEventListener('change', handleSystemThemeChange)
  }
})
</script>

<style scoped>
/* ===== PCL 原版配色 ===== */
.pcl-shell {
  --pcl-blue: #4890f5;
  --pcl-blue-deep: #1370f3;
  --pcl-text: #343d4a;
  --pcl-gray: #8c8c8c;
  --pcl-line: #d6e6f7;
  --pcl-sidebar: rgba(255, 255, 255, 0.94);

  /* 跟随「个性化 → 窗口圆角」，与另外两套布局保持一致 */
  border-radius: var(--window-radius);
  overflow: hidden;
  font-family: 'Microsoft YaHei UI', 'Microsoft YaHei', 'PingFang SC', sans-serif;
}

.pcl-shell.is-maximized {
  border-radius: 0;
}

.loading-screen {
  position: fixed;
  inset: 0;
  z-index: 9999;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 14px;
  background: #eaf2fe;
  /* 与外壳窗口圆角保持一致 */
  border-radius: var(--window-radius);
}

.loading-logo {
  width: 64px;
  height: 64px;
  object-fit: contain;
}

.loading-text {
  font-size: 13px;
  color: var(--pcl-gray);
  letter-spacing: 0.04em;
}

.pcl-root {
  position: relative;
  display: flex;
  flex-direction: column;
  height: 100vh;
  background: #eaf2fe;
}

/* absolute 跟随外壳圆角裁剪, 避免背景图盖到窗口四角 */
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
  width: 100%;
  height: 100%;
  object-fit: cover;
}

/* ===== 蓝色标题栏 ===== */
.pcl-titlebar {
  position: relative;
  z-index: 6;
  display: flex;
  align-items: center;
  height: 48px;
  flex-shrink: 0;
  padding: 0 12px;
  background: linear-gradient(90deg, var(--pcl-blue) 0%, #4a8ef2 100%);
  color: #fff;
  -webkit-app-region: drag;
}

.pcl-logo {
  position: relative;
  z-index: 2;
  display: flex;
  align-items: center;
  gap: 7px;
  margin-left: 6px;
  font-size: 20px;
  font-weight: 700;
  font-style: italic;
  letter-spacing: -0.03em;
  color: #fff;
}

.pcl-logo-img {
  width: 24px;
  height: 24px;
  object-fit: contain;
}

.pcl-title-nav {
  position: absolute;
  left: 50%;
  display: flex;
  align-items: center;
  height: 100%;
  transform: translateX(-50%);
  -webkit-app-region: no-drag;
}

.pcl-title-tab {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 27px;
  margin: 0 5px;
  padding: 0 12px;
  border: none;
  border-radius: 13.5px;
  background: transparent;
  color: #fff;
  font-family: inherit;
  font-size: 14px;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.pcl-title-tab i {
  font-size: 14px;
}

.pcl-title-tab:hover {
  background: rgba(255, 255, 255, 0.14);
}

.pcl-title-tab.active {
  background: #fff;
  color: var(--pcl-blue-deep);
}

.pcl-window-controls {
  display: flex;
  align-items: center;
  gap: 4px;
  margin-left: auto;
  -webkit-app-region: no-drag;
}

.pcl-wbtn {
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 4px;
  background: transparent;
  color: #fff;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.pcl-wbtn i {
  font-size: 12px;
}

.pcl-wbtn:hover {
  background: rgba(255, 255, 255, 0.18);
}

.pcl-wbtn.close:hover {
  background: #e81123;
}

/* ===== 主体: 左侧分类 + 浅蓝内容区 ===== */
.pcl-body {
  position: relative;
  z-index: 1;
  display: flex;
  flex: 1;
  min-height: 0;
  background: linear-gradient(135deg, #eef6ff 0%, #dcecfe 45%, #cfe4fb 100%);
}

.pcl-subnav {
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  min-width: 132px;
  padding: 14px 8px;
  overflow-y: auto;
  background: var(--pcl-sidebar);
  border-right: 1px solid rgba(72, 144, 245, 0.14);
}

.pcl-subnav-group {
  margin: 12px 10px 4px;
  font-size: 11px;
  color: var(--pcl-gray);
}

.pcl-subnav-group:first-child {
  margin-top: 0;
}

.pcl-subnav-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  height: 33px;
  padding: 0 10px;
  border: none;
  border-radius: 4px;
  background: transparent;
  color: var(--pcl-text);
  font-family: inherit;
  font-size: 13px;
  text-align: left;
  white-space: nowrap;
  cursor: pointer;
  transition: color 0.12s ease, background-color 0.12s ease;
}

.pcl-subnav-item i {
  width: 16px;
  font-size: 15px;
  color: var(--pcl-blue-deep);
}

.pcl-subnav-item:hover {
  background: rgba(72, 144, 245, 0.08);
}

.pcl-subnav-item.active {
  color: var(--pcl-blue-deep);
  font-weight: 600;
}

.pcl-subnav-item.active::before {
  content: '';
  position: absolute;
  top: 5px;
  bottom: 5px;
  left: -8px;
  width: 3px;
  border-radius: 0 2px 2px 0;
  background: var(--pcl-blue);
}

.pcl-main {
  flex: 1;
  min-width: 0;
  overflow-y: auto;
  overflow-x: hidden;
}

.pcl-main-inner {
  position: relative;
  min-height: 100%;
  padding: 16px;
}

.pcl-main.is-launch {
  overflow: hidden;
}

.pcl-main.is-launch .pcl-main-inner {
  height: 100%;
  padding: 0;
}

.page-layer {
  min-width: 0;
  min-height: 100%;
}

/* 页面切换: 擦除式揭示 (骨架扫光 → 内容), 三套布局共用同一套关键帧 */
.pcl-fade-enter-active {
  animation: pageWipeReveal var(--d-slow) var(--ease-out) both;
  will-change: clip-path, opacity;
}

.pcl-fade-leave-active {
  position: absolute;
  inset: 16px;
  z-index: 2;
  animation: pageWipeHide var(--d-base) var(--ease-in-out) both;
  pointer-events: none;
  will-change: clip-path, opacity;
}

/* ===== 蒙层 ===== */
.modpack-drop-overlay {
  position: fixed;
  inset: 0;
  z-index: 9998;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  background: rgba(72, 144, 245, 0.08);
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
  padding: 26px 36px;
  border: 1px dashed var(--pcl-blue);
  border-radius: 6px;
  background: #fff;
  box-shadow: 0 12px 32px -16px rgba(19, 112, 243, 0.4);
  text-align: center;
}

.modpack-drop-icon {
  display: inline-block;
  width: 30px;
  height: 30px;
  background-color: var(--pcl-blue-deep);
  -webkit-mask: url('/axolotl-file-icons/mrpack.svg') center / contain no-repeat;
  mask: url('/axolotl-file-icons/mrpack.svg') center / contain no-repeat;
}

.modpack-drop-card i {
  font-size: 26px;
  color: var(--pcl-blue-deep);
}

.modpack-drop-title {
  margin: 2px 0 0;
  font-size: 15px;
  font-weight: 600;
  color: var(--pcl-text);
}

.modpack-drop-hint {
  margin: 0;
  font-size: 12px;
  color: var(--pcl-gray);
}

.modpack-progress-track {
  width: 100%;
  min-width: 240px;
  height: 5px;
  margin-top: 6px;
  overflow: hidden;
  border-radius: 2px;
  background: #e0eafd;
}

.modpack-progress-fill {
  height: 100%;
  background: var(--pcl-blue);
}

.modpack-overlay-enter-active,
.modpack-overlay-leave-active {
  transition: opacity 0.18s ease;
}

.modpack-overlay-enter-from,
.modpack-overlay-leave-to {
  opacity: 0;
}

@media (prefers-reduced-motion: reduce) {
  .pcl-fade-enter-active,
  .pcl-fade-leave-active {
    animation: none;
  }
}
</style>
