<template>
  <div class="home-view">
    <template v-if="!isMinimalHome">
      <div class="ax-home">
        <header class="ax-home-head">
          <div class="ax-home-copy">
            <span class="ax-date">{{ todayLabel }}</span>
            <h1 class="ax-home-title">{{ heroTitle }}</h1>
            <p class="ax-home-subtitle">{{ heroSubtitle }}</p>
          </div>
          <div class="ax-home-actions">
            <button class="ax-btn ghost" @click="$router.push('/versions')">
              <i class="pi pi-download"></i>
              <span>下载版本</span>
            </button>
          </div>
        </header>

        <div class="ax-home-grid">
          <section class="ax-launch-card">
            <div class="ax-launch-top">
              <div class="ax-instance-art" :class="getVersionClass(activeVersion?.version_type)">
                <img
                  v-if="activeVersion"
                  :src="loaderIcon(activeVersion.mod_loader)"
                  alt=""
                  class="mc-icon"
                />
                <i v-else class="pi pi-box"></i>
              </div>
              <div class="ax-launch-info">
                <span class="ax-kicker">{{ activeVersion ? '继续游玩' : '开始新的冒险' }}</span>
                <h2>{{ activeVersion ? (activeVersion.name || activeVersion.version_id) : '还没有安装版本' }}</h2>
                <p>
                  {{
                    activeVersion
                      ? `${getVersionTypeLabel(activeVersion.version_type)} · ${activeVersion.mod_loader || '原版'}`
                      : '先去下载一个版本，之后就能从这里一键启动'
                  }}
                </p>
              </div>
              <button
                class="ax-launch-play"
                :disabled="isLaunching"
                @click="activeVersion ? launchVersion(activeVersion) : $router.push('/versions')"
              >
                <i :class="isLaunching ? 'pi pi-spin pi-spinner' : 'pi pi-play'"></i>
                <span>
                  {{
                    isLaunching
                      ? launchProgress
                        ? `启动中 ${Math.round(launchProgressPercent)}%`
                        : '启动中'
                      : activeVersion
                        ? '启动'
                        : '选择版本'
                  }}
                </span>
              </button>
            </div>
            <div class="ax-launch-meta">
              <div>
                <span>账号</span>
                <strong>
                  {{ accountStore.activeAccount?.username || '未添加' }}
                  <span
                    v-if="isAccountSessionExpired(accountStore.activeAccount)"
                    class="ax-session-flag"
                    title="登录状态已超过有效期，启动时会要求重新登录"
                  >需重登</span>
                </strong>
              </div>
              <div>
                <span>上次游玩</span>
                <strong>{{ lastPlayedText }}</strong>
              </div>
              <div>
                <span>游戏时长</span>
                <strong>{{ totalPlayTime }}</strong>
              </div>
              <button class="ax-link" @click="$router.push('/versions')">切换版本</button>
            </div>
          </section>

          <aside class="ax-side-stack">
            <section class="ax-widget ax-account-card">
              <div class="ax-widget-head">
                <h3>当前账号</h3>
                <button class="ax-link" @click="$router.push('/accounts')">管理</button>
              </div>
              <div v-if="accountStore.activeAccount" class="ax-account-row">
                <div class="ax-avatar" :style="getAvatarStyle(accountStore.activeAccount)">
                  <img
                    v-if="activeAccountAvatar"
                    :src="activeAccountAvatar"
                    :alt="accountStore.activeAccount.username"
                    class="ax-avatar-img"
                  />
                  <span v-else>{{ accountStore.activeAccount.username?.charAt(0).toUpperCase() }}</span>
                </div>
                <div class="ax-account-info">
                  <strong>{{ accountStore.activeAccount.username }}</strong>
                  <span>{{ getAccountTypeLabel(accountStore.activeAccount?.account_type) }}</span>
                </div>
              </div>
              <div v-else class="ax-empty">
                <i class="pi pi-user-plus"></i>
                <span>还没有添加账号</span>
                <button class="ax-btn tiny" @click="$router.push('/accounts')">添加账号</button>
              </div>
            </section>

            <div class="ax-stat-row">
              <div class="ax-stat-card">
                <span>已安装版本</span>
                <strong>{{ versionStore.versions.length }}</strong>
              </div>
              <div class="ax-stat-card">
                <span>账号数量</span>
                <strong>{{ accountStore.accounts.length }}</strong>
              </div>
            </div>
          </aside>

          <section class="ax-widget ax-system-card">
            <div class="ax-widget-head">
              <h3>系统状态</h3>
              <span class="ax-status">运行中</span>
            </div>
            <div class="ax-meter-grid">
              <div class="ax-meter">
                <div class="ax-meter-label">
                  <span>CPU</span>
                  <span>{{ Math.round(cpuUsagePercent) }}%</span>
                </div>
                <div class="ax-meter-track">
                  <div class="ax-meter-fill" :style="{ width: cpuUsagePercent + '%' }"></div>
                </div>
                <small>{{ cpuCoreText }}</small>
              </div>
              <div class="ax-meter">
                <div class="ax-meter-label">
                  <span>内存</span>
                  <span>{{ Math.round(memoryUsagePercent) }}%</span>
                </div>
                <div class="ax-meter-track">
                  <div class="ax-meter-fill" :style="{ width: memoryUsagePercent + '%' }"></div>
                </div>
                <small>{{ memoryInfoText }}</small>
              </div>
            </div>
            <div class="ax-info-line">
              <span>{{ systemStore.systemInfo?.os_name || '加载中' }}</span>
              <span class="ax-dot"></span>
              <span class="ax-ellipsis">{{ systemStore.systemInfo?.cpu_brand || '加载中' }}</span>
            </div>
          </section>

          <section class="ax-widget ax-recent-card">
            <div class="ax-widget-head">
              <h3>最近游玩</h3>
              <button class="ax-link" @click="$router.push('/versions')">全部</button>
            </div>
            <div v-if="recentVersions.length > 0" class="ax-recent-list">
              <button
                v-for="version in recentVersions"
                :key="version.id"
                class="ax-recent-item"
                @click="launchVersion(version)"
              >
                <span class="ax-recent-icon" :class="getVersionClass(version.type)">
                  <img :src="loaderIcon(version.loader)" alt="" class="mc-icon" />
                </span>
                <span class="ax-recent-info">
                  <strong>{{ version.name }}</strong>
                  <small>{{ version.time }}</small>
                </span>
                <i class="pi pi-play"></i>
              </button>
            </div>
            <div v-else class="ax-empty small">
              <i class="pi pi-history"></i>
              <span>暂无游戏记录</span>
            </div>
          </section>
        </div>
      </div>
    </template>

    <!-- 极简首页: 居中问候语 + 单个启动台 -->
    <section v-else class="minimal-home">
      <div class="minimal-inner">
        <header class="minimal-greeting">
          <span class="minimal-date">{{ todayLabel }}</span>
          <h1 class="minimal-title">{{ heroTitle }}</h1>
          <p class="minimal-subtitle">{{ heroSubtitle }}</p>
        </header>

        <div class="minimal-launch-card">
          <div class="minimal-instance">
            <div class="version-icon" :class="getVersionClass(activeVersion?.version_type)">
              <img
                v-if="activeVersion"
                :src="loaderIcon(activeVersion.mod_loader)"
                alt=""
                class="mc-icon version-icon-img"
              />
              <i v-else class="pi pi-box"></i>
            </div>
            <div class="minimal-instance-info">
              <span class="minimal-instance-name">
                {{ activeVersion ? (activeVersion.name || activeVersion.version_id) : '还没有选择版本' }}
              </span>
              <span class="minimal-instance-sub">
                {{ activeVersion ? getVersionTypeLabel(activeVersion.version_type) : '先去挑一个版本下载吧' }}
              </span>
            </div>
            <button
              class="minimal-play"
              :disabled="isLaunching"
              @click="activeVersion ? launchVersion(activeVersion) : $router.push('/versions')"
            >
              <i :class="isLaunching ? 'pi pi-spin pi-spinner' : 'pi pi-play'"></i>
              <span>
                {{
                  isLaunching
                    ? launchProgress
                      ? `启动中 ${Math.round(launchProgressPercent)}%`
                      : '启动中'
                    : activeVersion
                      ? '启动游戏'
                      : '选择版本'
                }}
              </span>
            </button>
          </div>

          <div class="minimal-meta">
            <span class="minimal-meta-item">
              <i class="pi pi-user"></i>
              {{ accountStore.activeAccount?.username || '未添加账号' }}
            </span>
            <span class="minimal-meta-item">
              <i class="pi pi-clock"></i>
              {{ lastPlayedText }}
            </span>
            <span class="minimal-meta-spacer"></span>
            <button class="minimal-link" @click="$router.push('/versions')">切换版本</button>
            <button class="minimal-link" @click="$router.push('/accounts')">账号</button>
          </div>
        </div>
      </div>
    </section>

    <!-- Bug F-04 修复(方案B): 启动进度对话框 -->
    <div v-if="showLaunchProgress" class="launch-progress-overlay">
      <div class="launch-progress-modal">
        <div class="launch-modal-header">
          <h3>启动游戏</h3>
          <button class="launch-close-btn" @click="cancelLaunch">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="launch-modal-body">
          <h4>{{ launchingVersionId }}</h4>
          <p class="launch-status-text">{{ getLaunchPhaseName(launchProgress?.phase || 'checking_java') }}</p>
          <div class="launch-progress-bar-container">
            <div
              class="launch-progress-bar"
              :style="{ width: launchProgressPercent + '%' }"
              :class="{
                'progress-error': launchProgress?.phase === 'error',
                'progress-success': launchProgress?.phase === 'completed'
              }"
            ></div>
          </div>
          <div class="launch-progress-info">
            <span>{{ launchProgress?.message || '检查中' }}</span>
            <span>{{ launchProgressPercent.toFixed(1) }}%</span>
          </div>
        </div>
        <div class="launch-modal-footer">
          <button class="btn-danger" @click="cancelLaunch">取消启动</button>
        </div>
      </div>
    </div>

    <!-- 游戏闪退提示窗口: 只展示原因, 不塞日志 -->
    <CrashReportDialog
      :visible="showCrashDialog"
      :title="crashTitle"
      :reason="crashReason"
      @close="showCrashDialog = false"
      @view-logs="goToCrashLogs"
    />

    <!-- Toast 通知 -->
    <Transition name="toast">
      <div v-if="toast.show" class="toast" :class="toast.type">
        <i :class="toast.icon"></i>
        <span>{{ toast.message }}</span>
      </div>
    </Transition>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { useAccountRelogin } from '@/composables/useAccountRelogin'
import { askConfirm } from '@/composables/useConfirm'
import { useRoute, useRouter } from 'vue-router'
import { useVersionStore } from '@/stores/version'
import { useAccountStore, isAccountSessionExpired } from '@/stores/account'
import { useSystemStore } from '@/stores/system'
import { useConfigStore } from '@/stores/config'
import {
  msaGetAccountToken as apiGetAccountToken,
  generateOfflineUuid as apiGenerateOfflineUuid,
  yggdrasilGetAccountToken as apiGetYggdrasilToken,
  yggdrasilCheckAuthlibInjector as apiCheckAuthlibInjector
} from '@/api'
import {
  launchGame,
  listenToLaunchProgress,
  listenToPlayStatsUpdated,
  cancelGameLaunch,
  type LaunchProgress,
  type LaunchOutcome
} from '@/api/gameLaunch'
import { useAppClock } from '@/utils/appClock'
import { getHomeGreeting } from '@/utils/homeGreeting'
import { accessRole } from '@/utils/developerMode'
import { avatarShapeSettings, avatarBorderRadius } from '@/utils/avatarShape'
import { loaderIcon } from '@/utils/mcIcons'
import CrashReportDialog from '@/components/CrashReportDialog.vue'
import { useHomeLayout } from '@/utils/homeLayout'
import { currentUiLayout } from '@/utils/uiLayout'

const router = useRouter()
const route = useRoute()
const { homeLayout } = useHomeLayout()
// ZTY / PCL 外壳里已经有独立的标题与启动入口, 首页统一用完整的信息版, 避免出现两个"开始"按钮
const isMinimalHome = computed(() => homeLayout.value === 'minimal' && currentUiLayout() === 'axolotl')
const versionStore = useVersionStore()
const accountStore = useAccountStore()
/** 登录有效期到期后的重新登录流程（弹窗由 MainLayout 全局渲染） */
const relogin = useAccountRelogin()
const systemStore = useSystemStore()
const configStore = useConfigStore()
const clock = useAppClock()

const toast = ref({
  show: false,
  message: '',
  type: 'info' as 'success' | 'error' | 'info',
  icon: 'pi pi-info-circle'
})
// UI-18 修复: 保存 toast timer, 避免组件卸载后回调仍执行状态更新
let toastTimer: ReturnType<typeof setTimeout> | null = null

// Bug F-04 修复(方案B): 首页快速启动状态
const showLaunchProgress = ref(false)
const launchProgress = ref<LaunchProgress | null>(null)
const launchingVersionId = ref('')
const isLaunching = ref(false)

// 游戏闪退提示窗口: 只展示原因, 日志通过按钮跳转日志页
const showCrashDialog = ref(false)
const crashTitle = ref('游戏闪退')
const crashReason = ref('')

function goToCrashLogs() {
  showCrashDialog.value = false
  router.push('/logs')
}

let unlistenLaunch: (() => void) | null = null
let unlistenPlayStats: (() => void) | null = null
// 启动运行序号: 取消后立刻重新启动时, 旧启动的收尾逻辑不能影响新启动的状态
let launchRunId = 0

const selectedVersion = computed(() => versionStore.selectedVersion)

// 已安装版本检测: 优先 store 的选择, 否则回退到最近游玩 / 最新安装的版本
const installedVersions = computed(() => versionStore.versions.filter((version) => version.installed))

const activeVersion = computed(() => {
  const selected = selectedVersion.value
  if (selected && selected.installed) return selected
  return installedVersions.value[0] || null
})

// 自定义主页文案 (设置 → 个性化 → 自定义主页文案)
const customHome = ref({ title: '', subtitle: '' })

function loadHomeCopy() {
  try {
    const saved = localStorage.getItem('zty-personalization')
    if (!saved) return
    const parsed = JSON.parse(saved)
    customHome.value = {
      title: typeof parsed.homeTitle === 'string' ? parsed.homeTitle.trim() : '',
      subtitle: typeof parsed.homeSubtitle === 'string' ? parsed.homeSubtitle.trim() : ''
    }
  } catch {
    customHome.value = { title: '', subtitle: '' }
  }
}

function handleHomeCopyChanged(event: Event) {
  const detail = (event as CustomEvent).detail
  customHome.value = {
    title: typeof detail?.title === 'string' ? detail.title : '',
    subtitle: typeof detail?.subtitle === 'string' ? detail.subtitle : ''
  }
}

// 首页标题: 读取电脑日期, 按普通日 / 节日 / ZTY 周年规则生成
const greeting = computed(() => getHomeGreeting(clock.now.value, installedVersions.value.length > 0))
// 解锁调试权限后, 欢迎语切换为对应身份
const heroTitle = computed(() => {
  if (customHome.value.title) return customHome.value.title
  if (accessRole.value === 'developer') return '尊贵的开发者，你好'
  return greeting.value.title
})

// 首页顶部的日期行, 与美西螈 Home 一致
const todayLabel = computed(() =>
  new Intl.DateTimeFormat('zh-CN', {
    weekday: 'long',
    month: 'long',
    day: 'numeric'
  }).format(clock.now.value)
)

const versionStatusText = computed(() => {
  const version = activeVersion.value
  if (!version) return '还没有可用的版本，先去挑一个下载吧。'
  if (version.last_played) {
    return `${version.name} 已就绪，上次游玩在 ${formatLastPlayed(version.last_played)}。`
  }
  return `${version.name} 已就绪，随时可以进游戏。`
})

const heroSubtitle = computed(() => {
  if (customHome.value.subtitle) return customHome.value.subtitle
  return greeting.value.subtitle ?? versionStatusText.value
})

const lastPlayedText = computed(() =>
  activeVersion.value?.last_played ? formatLastPlayed(activeVersion.value.last_played) : '还没有记录'
)

const totalPlayTime = computed(() => {
  // 从数据库加载的游戏时长统计
  const totalSeconds = versionStore.versions.reduce((sum, v) => sum + (v.play_time || 0), 0)
  const hours = Math.floor(totalSeconds / 3600)
  const minutes = Math.floor((totalSeconds % 3600) / 60)
  if (hours > 0) {
    return `${hours}h ${minutes}m`
  }
  if (minutes > 0) {
    return `${minutes}m`
  }
  return `${Math.floor(totalSeconds)}s`
})

const cpuUsagePercent = computed(() => {
  // Bug-062 修复: 使用后端提供的真实 CPU 使用率 (0-100)
  if (!systemStore.systemInfo) return 0
  return Math.min(100, Math.max(0, systemStore.systemInfo.cpu_usage_percent || 0))
})

// 逻辑核心 (线程) 数
const cpuCores = computed(() => {
  if (!systemStore.systemInfo) return 0
  return systemStore.systemInfo.cpu_cores || 0
})

// 物理核心数, 取不到时回退到线程数
const cpuPhysicalCores = computed(() => {
  const info = systemStore.systemInfo
  if (!info) return 0
  return info.cpu_physical_cores || info.cpu_cores || 0
})

// 展示 "6 核 / 12 线程"; 无超线程时只显示 "X 核"
const cpuCoreText = computed(() => {
  const physical = cpuPhysicalCores.value
  const threads = cpuCores.value
  if (!physical) return '...'
  return threads > physical ? `${physical} 核 / ${threads} 线程` : `${physical} 核`
})

const memoryUsagePercent = computed(() => {
  if (!systemStore.systemInfo) return 0
  const pct = systemStore.systemInfo.memory_usage_percent
  return Math.min(100, Math.max(0, pct))
})

// 格式化内存信息
const memoryInfoText = computed(() => {
  if (!systemStore.systemInfo) return '加载中...'
  const usedGB = (systemStore.systemInfo.used_memory / (1024 * 1024 * 1024)).toFixed(1)
  const totalGB = (systemStore.systemInfo.total_memory / (1024 * 1024 * 1024)).toFixed(1)
  return `${usedGB} / ${totalGB} GB`
})

const recentVersions = computed(() => {
  // 从已安装版本中筛选最近玩过的版本，按最后游玩时间倒序
  return versionStore.versions
    .filter(v => v.last_played)
    .sort((a, b) => {
      const timeA = a.last_played ? new Date(a.last_played).getTime() : 0
      const timeB = b.last_played ? new Date(b.last_played).getTime() : 0
      return timeB - timeA
    })
    .slice(0, 5)
    .map(v => ({
      id: v.id,
      name: v.name || v.version_id || v.id,
      type: v.type || v.version_type || 'release',
      loader: v.mod_loader,
      time: formatLastPlayed(v.last_played)
    }))
})

// 当前账号头像: 优先使用自定义头像缓存, 其次使用账号自带的 avatarUrl
const activeAccountAvatar = computed(() => {
  const account = accountStore.activeAccount
  if (!account) return ''
  try {
    const raw = localStorage.getItem('zty_custom_skins')
    if (raw) {
      const data = JSON.parse(raw)
      const head = data?.[account.uuid]?.head
      if (typeof head === 'string' && head) return head
    }
  } catch {
    // 读取失败时回退到账号头像
  }
  return account.avatarUrl || ''
})

const avatarColors = [
  '#3b82f6', '#10b981', '#f59e0b', '#ef4444', '#8b5cf6',
  '#ec4899', '#06b6d4', '#84cc16', '#f97316', '#6366f1'
]

function getAvatarStyle(account: any): Record<string, string> {
  const hash = account.username?.charCodeAt(0) || 0
  const color = avatarColors[hash % avatarColors.length]
  // 读取账号管理中的头像形状设置, 使首页头像保持一致
  void avatarShapeSettings.shape
  return {
    background: `linear-gradient(135deg, ${color}, ${adjustColor(color, -20)})`,
    borderRadius: avatarBorderRadius(64)
  }
}

function adjustColor(color: string, amount: number): string {
  const hex = color.replace('#', '')
  const r = Math.max(0, Math.min(255, parseInt(hex.substr(0, 2), 16) + amount))
  const g = Math.max(0, Math.min(255, parseInt(hex.substr(2, 2), 16) + amount))
  const b = Math.max(0, Math.min(255, parseInt(hex.substr(4, 2), 16) + amount))
  return `#${r.toString(16).padStart(2, '0')}${g.toString(16).padStart(2, '0')}${b.toString(16).padStart(2, '0')}`
}

function getAccountTypeLabel(type?: string): string {
  const labels: Record<string, string> = {
    offline: '离线账号',
    mojang: 'Mojang 正版',
    microsoft: 'Microsoft 正版'
  }
  return type ? (labels[type] || type) : '未知类型'
}

function formatLastPlayed(lastPlayed: string | null | undefined): string {
  if (!lastPlayed) return '未知'
  try {
    const date = new Date(lastPlayed)
    const now = new Date()
    const diffMs = now.getTime() - date.getTime()
    const diffMins = Math.floor(diffMs / 60000)
    const diffHours = Math.floor(diffMs / 3600000)
    const diffDays = Math.floor(diffMs / 86400000)

    if (diffMins < 1) return '刚刚'
    if (diffMins < 60) return `${diffMins} 分钟前`
    if (diffHours < 24) return `${diffHours} 小时前`
    if (diffDays < 7) return `${diffDays} 天前`
    return date.toLocaleDateString('zh-CN')
  } catch {
    return '未知'
  }
}

function getVersionClass(type?: string): string {
  const classes: Record<string, string> = {
    release: 'green',
    snapshot: 'blue',
    beta: 'orange',
    old: 'gray',
  }
  return type ? (classes[type] || 'blue') : 'blue'
}

function getVersionTypeLabel(type?: string): string {
  const labels: Record<string, string> = {
    release: '正式版',
    snapshot: '快照版',
    beta: '测试版',
    old: '远古版'
  }
  return type ? (labels[type] || type) : '未知类型'
}

function showToast(message: string, type: 'success' | 'error' | 'info' = 'info') {
  toast.value.message = message
  toast.value.type = type
  toast.value.icon = type === 'success' ? 'pi pi-check-circle' : type === 'error' ? 'pi pi-exclamation-circle' : 'pi pi-info-circle'
  toast.value.show = true
  // UI-18 修复: 清除旧 timer, 保存新 timer id, 避免组件卸载后回调仍执行状态更新
  if (toastTimer) {
    clearTimeout(toastTimer)
  }
  toastTimer = setTimeout(() => {
    toast.value.show = false
    toastTimer = null
  }, 3000)
}

// Bug F-04 修复(方案B): 完整的快速启动功能
// 调用与 VersionsView.vue 相同的启动逻辑, 无需导航到版本页
async function launchVersion(version: any) {
  if (isLaunching.value) {
    showToast('已有版本正在启动中，请稍候', 'info')
    return
  }

  // 获取版本 ID (兼容 recentVersions 映射后的 id 字段和原始 version_id)
  const versionId = version.version_id || version.id
  if (!versionId) {
    showToast('无法获取版本 ID', 'error')
    return
  }

  // 登录有效期校验: 正版/皮肤站账号到期后必须先重新登录, 否则不静默续期
  const canContinue = await relogin.ensureSession(accountStore.activeAccount)
  if (!canContinue) {
    showToast('账号未重新登录，已取消启动', 'info')
    return
  }

  isLaunching.value = true
  showLaunchProgress.value = true
  launchProgress.value = null
  launchingVersionId.value = version.name || versionId
  const myRunId = ++launchRunId

  // 同步选中版本: 模组页据此决定默认实例, 避免启动后模组页仍停留在全局目录
  versionStore.selectVersion(versionId)

  try {
    // 获取当前选中账号
    const acc = accountStore.activeAccount
    const username = acc?.username || 'Player'
    const accountType = acc?.account_type || 'offline'

    // 获取皮肤站互通配置
    const skinCfg = configStore.config?.skin || {}
    const skinEnabled = skinCfg.authlib_injector_enabled !== false

    // 获取账号的 UUID, access_token, 以及 authlib-injector 参数
    let uuid: string | null = null
    let accessToken: string | null = null
    let authlibInjectorArgs: string[] | null = null

    if (accountType === 'offline') {
      uuid = await apiGenerateOfflineUuid(username)
      accessToken = 'offline_token'
      // 皮肤开关开启时, 离线账号自动注入 authlib-injector 代理
      if (skinEnabled) {
        const offlineSkinServerUrl = skinCfg.offline_skin_server_url || 'https://littleskin.cn'
        const jarInstalled = await apiCheckAuthlibInjector()
        if (jarInstalled) {
          const token = await apiGetYggdrasilToken(offlineSkinServerUrl, uuid).catch(() => null)
          if (token?.authlib_injector_jar) {
            authlibInjectorArgs = [
              `-javaagent:${token.authlib_injector_jar}=${token.server_url}`
            ]
            if (token.prefetched_metadata) {
              authlibInjectorArgs.push(`-Dauthlibinjector.yggdrasil.prefetched=${token.prefetched_metadata}`)
            }
          }
        }
      }
    } else if (accountType === 'microsoft') {
      const tokenInfo = await apiGetAccountToken(acc!.uuid)
      if (tokenInfo) {
        uuid = tokenInfo.uuid
        accessToken = tokenInfo.access_token
      } else {
        throw new Error('获取微软账号令牌失败，请重新登录')
      }
      // 微软正版: 皮肤开关开启时加 Mojang 兼容模式, 不追加 authlib-injector
      // 正版账号走原生 Mojang 接口, 不需要额外参数
    } else if (accountType === 'yggdrasil' && acc?.server_url) {
      // 皮肤站账号: 皮肤开关开启时才注入 authlib-injector
      if (skinEnabled) {
        const token = await apiGetYggdrasilToken(acc.server_url, acc.uuid)
        if (!token) {
          throw new Error('获取皮肤站账号令牌失败，请重新登录')
        }
        if (token.authlib_injector_jar) {
          authlibInjectorArgs = [
            `-javaagent:${token.authlib_injector_jar}=${token.server_url}`
          ]
          if (token.prefetched_metadata) {
            authlibInjectorArgs.push(`-Dauthlibinjector.yggdrasil.prefetched=${token.prefetched_metadata}`)
          }
        }
        uuid = token.uuid
        accessToken = token.access_token
      } else {
        // 皮肤开关关闭, 仅获取令牌不注入代理
        const token = await apiGetYggdrasilToken(acc.server_url, acc.uuid)
        uuid = token?.uuid || null
        accessToken = token?.access_token || null
      }
    } else {
      uuid = acc?.uuid || null
      accessToken = (acc as any)?.access_token || null
    }

    // 获取游戏目录
    const gameDir = configStore.config?.game?.gameDirectory || configStore.config?.game?.game_directory || '.minecraft'

    // 设置进度监听
    unlistenLaunch = listenToLaunchProgress((progress: LaunchProgress) => {
      launchProgress.value = progress
      console.log('[Home Launch]', progress.phase, progress.total_progress.toFixed(1) + '%', progress.message)
    })

    // 调用后端启动
    const outcome: LaunchOutcome = await launchGame(
      versionId,
      username,
      gameDir,
      undefined,
      undefined,
      undefined,
      uuid,
      accessToken,
      authlibInjectorArgs
    )

    // 处理需要选择 Java 的情况 - 首页无 Java 选择弹窗, 引导到版本页
    if (outcome.needs_java_choice) {
      showToast('需要选择 Java 获取方式，正在跳转到版本页…', 'info')
      setTimeout(() => {
        router.push('/versions')
      }, 800)
      return
    }

    // 启动结果处理
    if (outcome.result && outcome.result.success) {
      showToast(`已启动 ${version.name || versionId}`, 'success')
    } else {
      const errMsg = outcome.result?.error_message || outcome.error || '未知错误'
      // 用户主动取消启动时不再弹出错误提示
      if (errMsg === '启动已取消') return

      // 游戏闪退 / 进程异常退出: 后端只返回原因, 用窗口展示, 日志交给「查看日志」按钮
      const crashMatch = /^(游戏闪退|游戏启动失败)[：:]\s*([\s\S]+)$/.exec(errMsg)
      if (crashMatch) {
        crashTitle.value = crashMatch[1]
        crashReason.value = crashMatch[2].trim()
        showLaunchProgress.value = false
        showCrashDialog.value = true
        return
      }

      // 其他启动失败, 提供导航到版本页排查的选项
      showToast('启动失败: ' + errMsg, 'error')
      if (
        await askConfirm({
          title: '启动失败',
          message: `${errMsg}\n\n要跳到版本页排查吗？`,
          confirmText: '去版本页',
          cancelText: '留在这里'
        })
      ) {
        router.push('/versions')
      }
    }
  } catch (e) {
    console.error('[Home Launch] 启动异常:', e)
    showToast('启动异常: ' + (e as Error).message, 'error')
  } finally {
    // 已被取消或已有新的启动接管时, 旧启动的收尾不再修改界面状态
    if (launchRunId === myRunId) {
      // 清理监听
      if (unlistenLaunch) {
        unlistenLaunch()
        unlistenLaunch = null
      }
      isLaunching.value = false
      // 延迟关闭进度框, 让用户看到最终状态
      setTimeout(() => {
        showLaunchProgress.value = false
        launchingVersionId.value = ''
      }, 1500)
    }
  }
}

// Bug F-04 修复(方案B): 取消启动
async function cancelLaunch() {
  // 先让旧启动的收尾失效, 允许用户马上重新启动
  launchRunId++
  try {
    await cancelGameLaunch()
    showToast('已取消启动', 'info')
  } catch (e) {
    console.warn('[Home Launch] 取消启动失败:', e)
  }
  showLaunchProgress.value = false
  isLaunching.value = false
  launchingVersionId.value = ''
  if (unlistenLaunch) {
    unlistenLaunch()
    unlistenLaunch = null
  }
}

// 启动进度百分比
const launchProgressPercent = computed(() => {
  return launchProgress.value?.total_progress ?? 0
})

// 启动阶段显示名称
function getLaunchPhaseName(phase: string): string {
  const names: Record<string, string> = {
    'checking_java': '检查 Java',
    'downloading_java': '下载 Java',
    'extracting_java': '解压 Java',
    'preparing_launch': '准备启动',
    'downloading_libraries': '下载库文件',
    'launching': '启动游戏',
    'waiting_for_window': '等待游戏窗口',
    'awaiting_java_choice': '等待选择 Java 获取方式',
    'completed': '完成',
    'error': '错误',
    'cancelled': '已取消'
  }
  return names[phase] || phase
}

let refreshInterval: number

onMounted(async () => {
  loadHomeCopy()
  window.addEventListener('zty-home-copy-changed', handleHomeCopyChanged)
  await Promise.all([
    versionStore.loadVersions(),
    accountStore.loadAccounts(),
    // Bug F-04 修复(方案B): 加载配置以获取游戏目录
    configStore.loadConfig(),
  ])

  // 游戏启动/退出后刷新真实游玩统计 (最近游戏 + 累计时长)
  unlistenPlayStats = listenToPlayStatsUpdated(() => {
    versionStore.loadVersions()
  })

  // 实例库/详情页通过 ?play=实例ID 请求启动
  if (route.query.play) {
    const target = versionStore.versions.find(
      (version) => version.id === String(route.query.play)
    )
    if (target) {
      versionStore.selectVersion(target.id)
      void launchVersion(target)
    }
  }

  // 定时刷新系统信息
  systemStore.loadSystemInfo()
  refreshInterval = window.setInterval(() => {
    systemStore.loadSystemInfo()
  }, 5000)
})

onUnmounted(() => {
  window.removeEventListener('zty-home-copy-changed', handleHomeCopyChanged)
  if (refreshInterval) {
    clearInterval(refreshInterval)
  }
  // Bug F-04 修复(方案B): 清理启动监听器
  if (unlistenLaunch) {
    unlistenLaunch()
    unlistenLaunch = null
  }
  // 清理游玩统计刷新监听器
  if (unlistenPlayStats) {
    unlistenPlayStats()
    unlistenPlayStats = null
  }
  // UI-18 修复: 清理 toast timer, 避免组件卸载后回调仍执行状态更新
  if (toastTimer) {
    clearTimeout(toastTimer)
    toastTimer = null
  }
})
</script>

<style scoped>
.home-view {
  width: 100%;
  position: relative;
}

/* 世界启动台: 像素风景 + 物品栏槽位, 替代通用渐变欢迎卡 */
.world-hero {
  position: relative;
  overflow: hidden;
  min-height: 270px;
  margin-bottom: 24px;
  padding: 24px 28px 16px;
  border: 2px solid #26331c;
  border-radius: 4px;
  background: #a9cfe8;
  box-shadow: 0 6px 0 rgba(38, 51, 28, 0.16);
  isolation: isolate;
}

/* 底部草方块切面 */
.world-hero::after {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 10px;
  background-image: repeating-linear-gradient(90deg, #4f7d3a 0 16px, #416b2f 16px 32px);
  z-index: 3;
  pointer-events: none;
}

.hero-sky {
  position: absolute;
  inset: 0;
  z-index: 0;
  background: linear-gradient(180deg, #86bfe8 0%, #b6dbee 52%, #d9ecc9 100%);
}

.pixel-sun {
  position: absolute;
  top: 26px;
  right: 23%;
  width: 46px;
  height: 46px;
  background: #ffe873;
  box-shadow: 0 0 0 6px rgba(255, 232, 115, 0.28), 0 0 0 12px rgba(255, 232, 115, 0.12);
}

.pixel-cloud {
  position: absolute;
  width: 42px;
  height: 14px;
  background: #f7fcff;
  opacity: 0.78;
  box-shadow: 18px -14px 0 #f7fcff, 62px 0 0 #f7fcff, 80px -12px 0 #f7fcff;
}

.cloud-one { top: 48px; left: 50%; }
.cloud-two { top: 98px; right: 30%; }

.hero-hills {
  position: absolute;
  left: -2%;
  right: -2%;
  bottom: -1px;
  display: block;
}

.hero-hills.back {
  height: 38%;
  background: #6f9c58;
  clip-path: polygon(0 58%, 7% 58%, 7% 46%, 15% 46%, 15% 33%, 23% 33%, 23% 46%, 32% 46%, 32% 58%, 41% 58%, 41% 43%, 49% 43%, 49% 29%, 57% 29%, 57% 43%, 65% 43%, 65% 57%, 73% 57%, 73% 39%, 81% 39%, 81% 23%, 88% 23%, 88% 41%, 95% 41%, 95% 57%, 100% 57%, 100% 100%, 0 100%);
}

.hero-hills.front {
  height: 28%;
  background: #54803f;
  clip-path: polygon(0 46%, 9% 46%, 9% 55%, 18% 55%, 18% 44%, 30% 44%, 30% 58%, 42% 58%, 42% 45%, 51% 45%, 51% 60%, 64% 60%, 64% 47%, 75% 47%, 75% 60%, 88% 60%, 88% 49%, 100% 49%, 100% 100%, 0 100%);
}

.hero-body {
  position: relative;
  z-index: 2;
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 32px;
  padding-bottom: 14px;
}

.hero-copy {
  max-width: 560px;
}

.hero-eyebrow {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0 0 12px;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  color: #1c3d17;
}

.block-mark {
  width: 14px;
  height: 14px;
  background: #5d9a3d;
  border: 2px solid #2e5a1c;
  box-shadow: inset -3px -3px 0 rgba(0, 0, 0, 0.22);
}

.eyebrow-slash {
  opacity: 0.45;
}

.hero-title {
  margin: 0 0 8px;
  font-family: 'Segoe UI Variable Display', 'Microsoft YaHei UI', 'PingFang SC', sans-serif;
  font-size: clamp(26px, 3.2vw, 36px);
  font-weight: 600;
  line-height: 1.2;
  color: #15240f;
  text-shadow: 0 2px 0 rgba(255, 255, 255, 0.24);
}

.hero-subtitle {
  margin: 0;
  max-width: 480px;
  font-size: 13px;
  font-weight: 400;
  line-height: 1.7;
  color: #294226;
}

.hero-actions {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 10px;
}

.mc-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  min-width: 168px;
  height: 44px;
  padding: 0 18px;
  border: 2px solid;
  border-radius: 2px;
  font-family: 'Segoe UI', 'Microsoft YaHei UI', 'PingFang SC', sans-serif;
  font-size: 14px;
  font-weight: 600;
  cursor: pointer;
  transition: filter 0.15s ease, box-shadow 0.1s steps(2, end);
}

.mc-btn.play {
  color: #f7ffe9;
  background: #63a13c;
  border-color: #2d571b;
  box-shadow: inset -4px -4px 0 rgba(38, 72, 16, 0.55), inset 4px 4px 0 rgba(255, 255, 255, 0.3), 0 5px 0 #2d571b;
  text-shadow: 1px 1px 0 rgba(24, 48, 10, 0.6);
}

.mc-btn.stone {
  color: #f7f7f4;
  background: #7f7f7f;
  border-color: #333333;
  box-shadow: inset -4px -4px 0 rgba(30, 30, 30, 0.5), inset 4px 4px 0 rgba(255, 255, 255, 0.28), 0 5px 0 #333333;
  text-shadow: 1px 1px 0 rgba(0, 0, 0, 0.5);
}

.mc-btn:hover:not(:disabled) {
  filter: brightness(1.06);
}

.mc-btn:active:not(:disabled) {
  transform: translateY(4px);
  box-shadow: inset -4px -4px 0 rgba(0, 0, 0, 0.35), inset 4px 4px 0 rgba(255, 255, 255, 0.18), 0 1px 0 rgba(0, 0, 0, 0.45);
}

.mc-btn:disabled {
  cursor: default;
  opacity: 0.72;
}

.mc-btn i {
  font-size: 14px;
}

.hero-hint {
  font-family: var(--font-mono);
  font-size: 11px;
  color: #2c4527;
  opacity: 0.82;
}

/* 物品栏式状态槽位 */
.hero-slots {
  position: relative;
  z-index: 2;
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 6px;
}

.hot-slot {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 34px;
  padding: 6px 12px;
  background: rgba(18, 28, 14, 0.76);
  border: 2px solid #4b3d26;
  border-radius: 2px;
  box-shadow: inset -2px -2px 0 rgba(0, 0, 0, 0.45), inset 2px 2px 0 rgba(255, 255, 255, 0.1);
}

.hot-slot i {
  font-size: 12px;
  color: #7fb05c;
}

.slot-key {
  font-family: var(--font-mono);
  font-size: 10px;
  color: #b9c6a5;
}

.slot-val {
  font-size: 12px;
  font-weight: 500;
  color: #f3f7ec;
  max-width: 190px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.slot-val.dim {
  color: #8f9c84;
}

/* 夜色主题 */
.dark .world-hero {
  background: #0d1724;
  border-color: #060a10;
  box-shadow: 0 7px 0 rgba(0, 0, 0, 0.4);
}

.dark .hero-sky {
  background: linear-gradient(180deg, #0b1626 0%, #15263c 52%, #1d2d24 100%);
}

.dark .hero-sky::before {
  content: '';
  position: absolute;
  top: 24px;
  left: 9%;
  width: 3px;
  height: 3px;
  background: #dfe9f5;
  box-shadow: 46px 26px 0 #dfe9f5, 92px -10px 0 #dfe9f5, 150px 34px 0 #dfe9f5, 214px 4px 0 #dfe9f5, 286px 30px 0 #dfe9f5, 340px -8px 0 #dfe9f5;
  opacity: 0.55;
}

.dark .pixel-sun {
  background: #f5eed3;
  box-shadow: 0 0 0 6px rgba(245, 238, 211, 0.1), 0 0 0 12px rgba(245, 238, 211, 0.05);
}

.dark .pixel-cloud {
  background: #7e93ab;
  opacity: 0.3;
  box-shadow: 18px -14px 0 #7e93ab, 62px 0 0 #7e93ab, 80px -12px 0 #7e93ab;
}

.dark .hero-hills.back {
  background: #22391f;
}

.dark .hero-hills.front {
  background: #193018;
}

.dark .world-hero::after {
  background-image: repeating-linear-gradient(90deg, #2e4d28 0 16px, #274323 16px 32px);
}

.dark .hero-eyebrow {
  color: #a8c39b;
}

.dark .block-mark {
  background: #3f6b2f;
  border-color: #22391f;
}

.dark .hero-title {
  color: #f3f8e8;
  text-shadow: 0 2px 0 rgba(0, 0, 0, 0.45);
}

.dark .hero-subtitle {
  color: #c3d2bd;
}

.dark .hero-hint {
  color: #b7c6ae;
}

/* ============ 时段天空: 黎明 / 白天 / 黄昏 / 黑夜 ============ */
.hero-sky,
.pixel-sun {
  transition: background 2.4s ease, box-shadow 2.4s ease, color 2.4s ease;
}

/* 黎明: 06:00 - 07:00 */
.world-hero.hero-dawn .hero-sky {
  background: linear-gradient(180deg, #6b7fb0 0%, #d89a86 42%, #f6d7a8 72%, #dfe8c2 100%);
}

.world-hero.hero-dawn .pixel-sun {
  background: #ffd9a0;
  box-shadow: 0 0 0 8px rgba(255, 217, 160, 0.3), 0 0 0 18px rgba(255, 190, 150, 0.16);
}

/* 白天: 07:00 - 18:30 */
.world-hero.hero-day .hero-sky {
  background: linear-gradient(180deg, #86bfe8 0%, #b6dbee 52%, #d9ecc9 100%);
}

.world-hero.hero-day .pixel-sun {
  background: #ffe873;
  box-shadow: 0 0 0 6px rgba(255, 232, 115, 0.28), 0 0 0 12px rgba(255, 232, 115, 0.12);
}

/* 黄昏: 18:30 - 19:30 */
.world-hero.hero-dusk .hero-sky {
  background: linear-gradient(180deg, #3f3f6e 0%, #a95d74 44%, #ee9a58 78%, #f2d19a 100%);
}

.world-hero.hero-dusk .pixel-sun {
  background: #ff9e5a;
  box-shadow: 0 0 0 8px rgba(255, 158, 90, 0.28), 0 0 0 18px rgba(255, 120, 80, 0.14);
}

/* 黑夜: 19:30 - 次日 06:00 */
.world-hero.hero-night .hero-sky {
  background: linear-gradient(180deg, #0b1626 0%, #15263c 52%, #1d2d24 100%);
}

.world-hero.hero-night .hero-sky::before {
  content: '';
  position: absolute;
  top: 24px;
  left: 9%;
  width: 3px;
  height: 3px;
  background: #dfe9f5;
  box-shadow: 46px 26px 0 #dfe9f5, 92px -10px 0 #dfe9f5, 150px 34px 0 #dfe9f5, 214px 4px 0 #dfe9f5, 286px 30px 0 #dfe9f5, 340px -8px 0 #dfe9f5;
  opacity: 0.65;
}

.world-hero.hero-night .pixel-sun {
  background: #f5eed3;
  box-shadow: 0 0 0 6px rgba(245, 238, 211, 0.12), 0 0 0 14px rgba(245, 238, 211, 0.06);
}

/* 白天文字配色 (深色主题下也保持可读) */
.world-hero.hero-day .hero-title {
  color: #15240f;
  text-shadow: 0 2px 0 rgba(255, 255, 255, 0.24);
}

.world-hero.hero-day .hero-subtitle {
  color: #294226;
}

.world-hero.hero-day .hero-eyebrow {
  color: #1c3d17;
}

.world-hero.hero-day .hero-hint {
  color: #2c4527;
}

/* 黑夜与黄昏的文字/山体配色 */
.world-hero.hero-dusk .hero-title {
  color: #fff6e6;
  text-shadow: 0 2px 0 rgba(48, 24, 20, 0.5);
}

.world-hero.hero-dusk .hero-subtitle {
  color: #ffe6cf;
}

.world-hero.hero-dusk .hero-eyebrow {
  color: #ffd9b0;
}

.world-hero.hero-dusk .hero-hint {
  color: #f3dcc4;
}

.world-hero.hero-dusk .hero-hills.back {
  background: #4b6b3d;
}

.world-hero.hero-dusk .hero-hills.front {
  background: #36512c;
}

.world-hero.hero-night .hero-title {
  color: #f3f8e8;
  text-shadow: 0 2px 0 rgba(0, 0, 0, 0.45);
}

.world-hero.hero-night .hero-subtitle {
  color: #c3d2bd;
}

.world-hero.hero-night .hero-eyebrow {
  color: #a8c39b;
}

.world-hero.hero-night .hero-hint {
  color: #b7c6ae;
}

.world-hero.hero-night .hero-hills.back {
  background: #22391f;
}

.world-hero.hero-night .hero-hills.front {
  background: #193018;
}

.world-hero.hero-night .block-mark {
  background: #3f6b2f;
  border-color: #22391f;
}

.world-hero.hero-night::after {
  background-image: repeating-linear-gradient(90deg, #2e4d28 0 16px, #274323 16px 32px);
}

/* 黎明时文字略暖, 保证与霞光背景的对比 */
.world-hero.hero-dawn .hero-title {
  color: #2b1d22;
  text-shadow: 0 2px 0 rgba(255, 255, 255, 0.28);
}

.world-hero.hero-dawn .hero-subtitle {
  color: #43303a;
}

@media (prefers-reduced-motion: reduce) {
  .hero-sky,
  .pixel-sun {
    transition: none;
  }
}

@keyframes hero-rise {
  from {
    opacity: 0;
    transform: translateY(6px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}

.hero-copy > *,
.hero-actions,
.hero-slots {
  animation: hero-rise 0.4s ease-out both;
}

.hero-copy > :nth-child(2) { animation-delay: 0.05s; }
.hero-copy > :nth-child(3) { animation-delay: 0.1s; }
.hero-actions { animation-delay: 0.15s; }
.hero-slots { animation-delay: 0.2s; }

@media (prefers-reduced-motion: reduce) {
  .hero-copy > *,
  .hero-actions,
  .hero-slots {
    animation: none;
  }
}

/* 统计卡片 */
.stats-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 16px;
  margin-bottom: 24px;
}

.stat-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 20px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}

.stat-icon {
  width: 40px;
  height: 40px;
  border-radius: var(--ctl-radius);
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.stat-icon i {
  font-size: 18px;
  color: inherit;
}

.stat-icon.blue,
.stat-icon.green,
.stat-icon.purple,
.stat-icon.orange {
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.stat-info {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.stat-value {
  font-size: 24px;
  font-weight: 600;
  line-height: 1.2;
  color: var(--text-primary);
}

.stat-label {
  font-size: 12px;
  color: var(--text-secondary);
}

/* 内容网格 */
.content-grid {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 16px;
}

.card {
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  overflow: hidden;
}

.card-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  padding: 14px 20px;
  border-bottom: 1px solid var(--border);
}

.card-header h3 {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0;
}

.card-header h3 i {
  font-size: 14px;
  color: var(--text-muted);
}

.link-btn {
  background: none;
  border: none;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
  padding: 4px 8px;
  border-radius: 6px;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.link-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.card-body {
  padding: 20px;
}

/* 账号卡片 */
.current-account {
  display: flex;
  align-items: center;
  gap: 12px;
}

.account-avatar {
  width: 48px;
  height: 48px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: white;
  font-size: 18px;
  font-weight: 600;
  overflow: hidden;
}

.home-avatar-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  image-rendering: pixelated;
  display: block;
}

.account-info {
  display: flex;
  flex-direction: column;
}

.account-name {
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
}

.account-type {
  font-size: 12px;
  color: var(--text-secondary);
}

/* 版本卡片 */
.selected-version {
  display: flex;
  align-items: center;
  gap: 12px;
}

.version-icon {
  width: 44px;
  height: 44px;
  border-radius: var(--ctl-radius);
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.version-icon i {
  font-size: 20px;
  color: inherit;
}

.version-icon.green,
.version-icon.blue,
.version-icon.orange,
.version-icon.gray {
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.version-info {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.version-name {
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
}

.version-type {
  font-size: 12px;
  color: var(--text-secondary);
}

/* 系统信息卡片 */
.status-badge {
  padding: 2px 8px;
  border-radius: 4px;
  font-size: 11px;
  font-weight: 500;
}

.status-badge.online {
  background: color-mix(in srgb, var(--success) 12%, transparent);
  color: var(--success-ink);
}

.system-stats {
  display: flex;
  flex-direction: column;
  gap: 12px;
  margin-bottom: 16px;
}

.system-stat {
  display: flex;
  align-items: center;
  gap: 12px;
}

.stat-name {
  width: 72px;
  font-size: 12px;
  color: var(--text-secondary);
}

.progress-bar {
  flex: 1;
  height: 6px;
  background: var(--bg-tertiary);
  border-radius: 3px;
  overflow: hidden;
}

.progress-fill {
  height: 100%;
  background: var(--primary);
  border-radius: 3px;
}

.stat-percent {
  width: 36px;
  text-align: right;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-primary);
}

.system-info {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.info-row {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 16px;
  min-width: 0;
}

.info-label {
  flex-shrink: 0;
  font-size: 12px;
  color: var(--text-secondary);
}

.info-value {
  min-width: 0;
  font-size: 12px;
  color: var(--text-primary);
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 最近游戏列表 */
.recent-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.recent-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 8px;
  border-radius: var(--ctl-radius);
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.recent-item:hover {
  background: var(--bg-tertiary);
}

.recent-icon {
  width: 32px;
  height: 32px;
  border-radius: 6px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.recent-icon i {
  font-size: 14px;
  color: inherit;
}

.version-icon-img {
  width: 28px;
  height: 28px;
}

.recent-icon-img {
  width: 22px;
  height: 22px;
}

.recent-info {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.recent-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.recent-time {
  font-size: 11px;
  color: var(--text-muted);
}

.recent-play {
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.recent-play:hover {
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

/* 空状态 */
.empty-state {
  text-align: center;
  padding: 24px;
}

.empty-state i {
  font-size: 28px;
  color: var(--text-muted);
  margin-bottom: 12px;
}

.empty-state p {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0 0 12px;
}

.empty-state.small {
  padding: 20px;
}

.empty-state.small i {
  font-size: 24px;
}

.btn-primary,
.btn-danger {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  height: 36px;
  padding: 0 16px;
  color: #fff;
  border: none;
  border-radius: var(--ctl-radius);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.btn-primary {
  background: var(--primary-dark);
}

.btn-primary:hover {
  background: #1d4ed8;
}

/* Bug F-04 修复(方案B): 取消按钮样式 */
.btn-danger {
  background: #dc2626;
}

.btn-danger:hover {
  background: #b91c1c;
}

/* Toast */
.toast {
  position: fixed;
  bottom: 24px;
  right: 24px;
  padding: 10px 14px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: 10px;
  box-shadow: var(--shadow-lg);
  display: flex;
  align-items: center;
  gap: 8px;
  z-index: 1000;
}

.toast.success i { color: var(--success-ink); }
.toast.error i { color: var(--danger); }
.toast.info i { color: var(--primary); }
.toast span {
  font-size: 13px;
  font-weight: 400;
  color: var(--text-primary);
}

.toast-enter-active, .toast-leave-active {
  transition: opacity 0.18s ease, transform 0.18s ease;
}

.toast-enter-from, .toast-leave-to {
  opacity: 0;
  transform: translateY(8px);
}

@media (max-width: 1024px) {
  .stats-grid {
    grid-template-columns: repeat(2, 1fr);
  }

  .content-grid {
    grid-template-columns: 1fr;
  }

  .world-hero {
    min-height: 0;
  }

  .hero-body {
    flex-direction: column;
    gap: 20px;
    padding-bottom: 8px;
  }

  .hero-actions {
    flex-direction: row;
    align-items: center;
    flex-wrap: wrap;
  }

  .hero-hint {
    width: 100%;
    text-align: right;
  }

  .hero-hills.back { height: 26%; }
  .hero-hills.front { height: 20%; }

  .hero-slots {
    margin-top: 14px;
  }
}

@media (max-width: 640px) {
  .world-hero {
    padding: 20px 18px 16px;
  }

  .hero-actions {
    flex-direction: column;
    align-items: stretch;
  }

  .mc-btn {
    width: 100%;
  }

  .hero-hint {
    text-align: center;
  }

  .hot-slot {
    flex: 1 1 45%;
  }

  .pixel-sun {
    right: 10%;
  }
}

/* Bug F-04 修复(方案B): 启动进度对话框样式 */
.launch-progress-overlay {
  position: fixed;
  inset: 0;
  background: rgba(17, 24, 39, 0.55);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.launch-progress-modal {
  width: 90%;
  max-width: 440px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  overflow: hidden;
  box-shadow: var(--shadow-lg);
}

.launch-modal-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 16px 20px;
  border-bottom: 1px solid var(--border);
}

.launch-modal-header h3 {
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0;
}

.launch-close-btn {
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.launch-close-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.launch-modal-body {
  padding: 20px;
  text-align: left;
}

.launch-modal-body h4 {
  font-family: var(--font-mono);
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.launch-status-text {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0 0 12px;
}

.launch-progress-bar-container {
  height: 6px;
  background: var(--bg-tertiary);
  border-radius: 3px;
  overflow: hidden;
  margin-bottom: 8px;
}

.launch-progress-bar {
  height: 100%;
  background: var(--primary);
  border-radius: 3px;
}

.launch-progress-bar.progress-error {
  background: var(--danger);
}

.launch-progress-bar.progress-success {
  background: var(--success);
}

.launch-progress-info {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  color: var(--text-muted);
  font-size: 12px;
}

.launch-modal-footer {
  display: flex;
  gap: 8px;
  padding: 16px 20px;
  border-top: 1px solid var(--border);
  justify-content: flex-end;
}

/* ===== 极简首页 ===== */
.minimal-home {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: calc(100vh - var(--top-bar-height, 48px) - 4rem);
  padding: 32px 24px 14vh;
}

.minimal-inner {
  display: flex;
  flex-direction: column;
  gap: 2rem;
  width: 100%;
  max-width: 54rem;
}

.minimal-greeting {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  text-align: center;
}

.minimal-date {
  font-size: 12px;
  font-weight: 700;
  letter-spacing: 0.02em;
  color: var(--text-muted);
}

.minimal-title {
  margin: 0;
  max-width: 100%;
  font-size: 2.25rem;
  font-weight: 800;
  line-height: 1.18;
  letter-spacing: -0.02em;
  color: var(--text-primary);
  text-wrap: balance;
}

.minimal-subtitle {
  margin: 0;
  font-size: 0.95rem;
  line-height: 1.5;
  color: var(--text-secondary);
}

.minimal-launch-card {
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 24px;
  border: 1px solid var(--surface-4);
  border-radius: var(--panel-radius);
  background: var(--surface-card);
  box-shadow: var(--shadow);
}

.minimal-instance {
  display: flex;
  align-items: center;
  gap: 14px;
  min-width: 0;
}

.minimal-instance-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.minimal-instance-name {
  font-size: 1rem;
  font-weight: 600;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.minimal-instance-sub {
  font-size: 0.8rem;
  color: var(--text-secondary);
}

.minimal-play {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 44px;
  padding: 0 26px;
  border: none;
  border-radius: var(--radius-md);
  background: var(--primary);
  color: #fff;
  font-size: 15px;
  font-weight: 700;
  cursor: pointer;
  flex-shrink: 0;
  box-shadow:
    0 0 0 1px color-mix(in srgb, var(--primary) 30%, transparent),
    0 2px 4px rgb(0 0 0 / 0.04),
    0 5px 8px rgb(0 0 0 / 0.04);
  transition: filter 0.15s ease, transform 0.05s ease;
}

.minimal-play:hover:not(:disabled) {
  filter: brightness(var(--hover-brightness, 0.96));
}

.minimal-play:active:not(:disabled) {
  transform: scale(0.98);
}

.minimal-play:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.minimal-meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px 16px;
  padding-top: 14px;
  border-top: 1px solid var(--border);
  font-size: 0.8rem;
  color: var(--text-secondary);
}

.minimal-meta-item {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.minimal-meta-item i {
  font-size: 0.8rem;
  color: var(--text-muted);
}

.minimal-meta-spacer {
  flex: 1;
}

.minimal-link {
  border: none;
  background: transparent;
  color: color-mix(in srgb, var(--primary) 82%, var(--text-primary));
  font-size: 0.8rem;
  font-weight: 500;
  cursor: pointer;
  padding: 2px 4px;
}

.minimal-link:hover {
  text-decoration: underline;
}

@media (max-width: 720px) {
  .minimal-title {
    font-size: 1.8rem;
  }

  .minimal-instance {
    flex-wrap: wrap;
  }

  .minimal-play {
    width: 100%;
    justify-content: center;
  }
}

/* ===== 美西螈风格首页仪表盘 ===== */
.ax-home {
  display: flex;
  flex-direction: column;
  gap: 16px;
  width: 100%;
  max-width: 1536px;
  margin: 0 auto;
  padding-bottom: 56px;
}

.ax-home-head {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 24px;
  flex-wrap: wrap;
}

.ax-date {
  font-size: 12px;
  font-weight: 700;
  letter-spacing: 0.02em;
  color: var(--text-muted);
}

.ax-home-title {
  margin: 6px 0 0;
  font-size: 2rem;
  font-weight: 800;
  line-height: 1.15;
  letter-spacing: -0.02em;
  color: var(--text-primary);
}

.ax-home-subtitle {
  margin: 6px 0 0;
  max-width: 52rem;
  font-size: 0.9rem;
  line-height: 1.5;
  color: var(--text-secondary);
}

.ax-home-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.ax-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 36px;
  padding: 0 14px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  background: var(--surface-4);
  color: var(--text-primary);
  font: inherit;
  font-size: 14px;
  font-weight: 600;
  line-height: 1;
  cursor: pointer;
  box-shadow:
    inset 0 0 0 1px var(--surface-5),
    0 1px 1px rgb(0 0 0 / 0.12);
  transition: filter 0.15s ease, transform 0.05s ease;
}

.ax-btn:hover:not(:disabled) {
  filter: brightness(var(--hover-brightness, 0.96));
}

.ax-btn:active:not(:disabled) {
  transform: scale(0.97);
}

.ax-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.ax-btn.primary {
  border-color: transparent;
  background: var(--primary-dark);
  color: #fff;
  box-shadow:
    0 0 0 1px color-mix(in srgb, var(--primary) 30%, transparent),
    0 2px 4px rgb(0 0 0 / 0.04),
    0 5px 8px rgb(0 0 0 / 0.04);
}

.ax-btn.primary:hover:not(:disabled) {
  filter: brightness(var(--hover-brightness, 0.96));
}

.ax-btn.tiny {
  height: 30px;
  padding: 0 12px;
  font-size: 12px;
  box-shadow: none;
}

/* 首页只有一套 12 列栅格: 两行共用同一条列线, 中缝不再错位 */
.ax-home-grid {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  gap: 16px;
  align-items: stretch;
}

.ax-launch-card {
  grid-column: 1 / span 8;
  grid-row: 1;
}

.ax-side-stack {
  grid-column: 9 / span 4;
  grid-row: 1;
}

.ax-recent-card {
  grid-column: 1 / span 8;
  grid-row: 2;
}

.ax-system-card {
  grid-column: 9 / span 4;
  grid-row: 2;
  /* 与左侧「最近游玩」同高时, 把仪表盘垂直居中, 避免底部留一块空卡面 */
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.ax-system-card .ax-meter-grid {
  flex: 1;
  align-content: center;
}

.ax-launch-card,
.ax-widget,
.ax-stat-card {
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  background: var(--surface-2);
}

.ax-launch-card {
  display: flex;
  flex-direction: column;
  gap: 18px;
  padding: 20px;
}

.ax-launch-top {
  display: flex;
  align-items: center;
  gap: 16px;
  min-width: 0;
}

.ax-instance-art {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 92px;
  height: 92px;
  flex-shrink: 0;
  border-radius: var(--radius-lg);
  background: var(--surface-3);
  color: var(--text-muted);
  font-size: 2rem;
}

.ax-instance-art img {
  width: 62px;
  height: 62px;
  object-fit: contain;
  image-rendering: pixelated;
}

.ax-launch-info {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1;
}

.ax-kicker {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.05em;
  text-transform: uppercase;
  color: var(--text-muted);
}

.ax-launch-info h2 {
  margin: 4px 0 4px;
  font-size: 1.45rem;
  font-weight: 800;
  line-height: 1.2;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ax-launch-info p {
  margin: 0;
  font-size: 0.82rem;
  color: var(--text-secondary);
}

.ax-launch-play {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: 40px;
  padding: 0 22px;
  flex-shrink: 0;
  border: none;
  border-radius: var(--radius-md);
  background: var(--primary-dark);
  color: #fff;
  font: inherit;
  font-size: 14px;
  font-weight: 700;
  cursor: pointer;
  box-shadow:
    0 0 0 1px color-mix(in srgb, var(--primary) 30%, transparent),
    0 2px 4px rgb(0 0 0 / 0.04),
    0 5px 8px rgb(0 0 0 / 0.04);
  transition: filter 0.15s ease, transform 0.05s ease;
}

.ax-launch-play:hover:not(:disabled) {
  filter: brightness(var(--hover-brightness, 0.96));
}

.ax-launch-play:active:not(:disabled) {
  transform: scale(0.97);
}

.ax-launch-play:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.ax-session-flag {
  display: inline-block;
  margin-left: 6px;
  padding: 1px 6px;
  border-radius: 4px;
  background: color-mix(in srgb, var(--danger, #dc2626) 10%, transparent);
  color: color-mix(in srgb, var(--danger, #dc2626) 85%, #000);
  font-size: 11px;
  font-weight: 500;
  vertical-align: middle;
}

.ax-launch-meta {
  display: flex;
  align-items: flex-end;
  gap: 26px;
  flex-wrap: wrap;
  padding-top: 14px;
  border-top: 1px solid var(--border);
}

.ax-launch-meta div {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.ax-launch-meta span {
  font-size: 11px;
  font-weight: 700;
  color: var(--text-muted);
}

.ax-launch-meta strong {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 16rem;
}

.ax-link {
  margin-left: auto;
  padding: 0;
  border: none;
  background: transparent;
  color: var(--text-secondary);
  font: inherit;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}

.ax-link:hover {
  color: var(--text-primary);
  text-decoration: underline;
}

.ax-side-stack {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}

.ax-widget {
  padding: 16px;
  min-width: 0;
}

.ax-widget-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 12px;
}

.ax-widget-head h3 {
  margin: 0;
  font-size: 13px;
  font-weight: 700;
  color: var(--text-primary);
}

.ax-widget-head .ax-link {
  margin-left: 0;
}

.ax-account-row {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.ax-avatar {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 44px;
  height: 44px;
  flex-shrink: 0;
  overflow: hidden;
  border-radius: var(--radius-md);
  background: var(--surface-3);
  color: var(--text-secondary);
  font-weight: 700;
}

.ax-avatar-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  image-rendering: pixelated;
}

.ax-account-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.ax-account-info strong {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ax-account-info span {
  font-size: 12px;
  color: var(--text-muted);
}

.ax-stat-row {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
}

.ax-stat-card {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 16px;
}

.ax-stat-card span {
  font-size: 11px;
  font-weight: 700;
  color: var(--text-muted);
}

.ax-stat-card strong {
  font-size: 1.5rem;
  font-weight: 800;
  line-height: 1.1;
  color: var(--text-primary);
}

.ax-meter-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 18px;
}

.ax-meter-label {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
  font-weight: 600;
  color: var(--text-secondary);
}

.ax-meter-track {
  height: 8px;
  margin: 6px 0 4px;
  overflow: hidden;
  border-radius: 999px;
  background: var(--surface-4);
}

.ax-meter-fill {
  height: 100%;
  border-radius: 999px;
  background: var(--primary);
  transition: width 0.4s ease;
}

.ax-meter small {
  font-size: 11px;
  color: var(--text-muted);
}

.ax-info-line {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 14px;
  font-size: 12px;
  color: var(--text-muted);
  min-width: 0;
}

.ax-dot {
  width: 3px;
  height: 3px;
  flex-shrink: 0;
  border-radius: 50%;
  background: currentColor;
  opacity: 0.6;
}

.ax-ellipsis {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ax-status {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11px;
  font-weight: 700;
  color: var(--success-ink);
}

.ax-status::before {
  content: '';
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--success);
}

.ax-recent-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.ax-recent-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 7px 8px;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.ax-recent-item:hover {
  background: var(--surface-3);
}

.ax-recent-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  flex-shrink: 0;
  border-radius: 8px;
  background: var(--surface-3);
}

.ax-recent-icon img {
  width: 22px;
  height: 22px;
  object-fit: contain;
  image-rendering: pixelated;
}

.ax-recent-info {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  flex: 1;
}

.ax-recent-info strong {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ax-recent-info small {
  font-size: 11px;
  color: var(--text-muted);
}

.ax-recent-item > i {
  font-size: 11px;
  color: var(--text-muted);
}

.ax-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 16px 8px;
  text-align: center;
  font-size: 12px;
  color: var(--text-muted);
}

.ax-empty.small {
  padding: 22px 8px;
}

.ax-empty i {
  font-size: 20px;
}

@media (max-width: 1100px) {
  /* 窄窗时四块卡片全部单列, 取消显式行列定位 */
  .ax-launch-card,
  .ax-side-stack,
  .ax-recent-card,
  .ax-system-card {
    grid-column: 1 / -1;
    grid-row: auto;
  }
}

@media (max-width: 720px) {
  .ax-home-head {
    align-items: flex-start;
  }

  .ax-home-title {
    font-size: 1.6rem;
  }

  .ax-launch-top {
    flex-wrap: wrap;
  }

  .ax-launch-play {
    width: 100%;
    justify-content: center;
  }
}
</style>
