<template>
  <div class="pcl-home">
    <!-- 左侧账号与启动面板: 对应 PCL 启动页 -->
    <aside class="pcl-home-left">
      <div class="login-type">
        <button
          v-for="option in accountTypeOptions"
          :key="option.value"
          type="button"
          class="login-pill"
          :class="{ active: accountType === option.value }"
          :title="`使用${option.label}账号`"
          @click="pickAccountType(option.value)"
        >
          <i :class="option.icon"></i>
          <span>{{ option.label }}</span>
        </button>
      </div>

      <div class="account-area">
        <button
          type="button"
          class="account-avatar"
          :class="{ empty: !account }"
          :title="account ? '切换账号' : '添加账号'"
          @click="pickAccountType(accountType)"
        >
          <img v-if="account?.avatarUrl" :src="account.avatarUrl" :alt="account.username" />
          <span v-else>{{ (account?.username || '?').charAt(0).toUpperCase() }}</span>
        </button>
        <span class="account-name">{{ account?.username || '未登录' }}</span>
        <span v-if="sessionHint" class="account-hint">
          <i :class="sessionExpired ? 'pi pi-exclamation-circle' : 'pi pi-clock'"></i>
          {{ sessionHint }}
        </span>
      </div>

      <div class="launch-area">
        <!-- 有真实游戏进程时，PCL 会把启动按钮换成"运行中 / 停止" -->
        <template v-if="runningGame">
          <button type="button" class="launch-button running" :disabled="stoppingGame" @click="stopGame">
            <span class="launch-text">
              {{ stoppingGame ? '正在结束…' : '停止游戏' }}
            </span>
            <span class="launch-version">已运行 {{ runningElapsed }}</span>
          </button>
          <div class="launch-sub">
            <button type="button" @click="openVersionPicker">版本选择</button>
            <button type="button" @click="openMods">打开 Mod 文件夹</button>
          </div>
        </template>
        <template v-else>
          <button type="button" class="launch-button" :disabled="launching" @click="launch">
            <span class="launch-text">{{ launching ? '正在启动…' : '启动游戏' }}</span>
            <span class="launch-version">{{ versionLabel }}</span>
          </button>
          <div class="launch-sub">
            <button type="button" @click="openVersionPicker">版本选择</button>
            <button type="button" @click="openVersionSettings">版本设置</button>
          </div>
        </template>
      </div>
    </aside>

    <!-- 右侧留白: PCL 默认背景渐变由外壳提供 -->
    <section class="pcl-home-right" aria-hidden="true"></section>

    <!-- 账号选择 -->
    <div v-if="accountPickerOpen" class="pcl-account-mask" @click.self="accountPickerOpen = false">
      <div class="pcl-account-modal">
        <div class="pcl-account-modal-head">
          <h3><i class="pi pi-user"></i>选择账号</h3>
          <button type="button" title="关闭" @click="accountPickerOpen = false">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="pcl-account-list">
          <button
            v-for="item in pickerAccounts"
            :key="item.uuid"
            type="button"
            class="pcl-account-item"
            :class="{ active: item.uuid === account?.uuid }"
            @click="switchAccount(item.uuid)"
          >
            <span class="pcl-account-avatar">
              <img v-if="item.avatarUrl" :src="item.avatarUrl" alt="" />
              <span v-else>{{ (item.username || '?').charAt(0).toUpperCase() }}</span>
            </span>
            <span class="pcl-account-info">
              <strong>{{ item.username }}</strong>
              <small>{{ accountTypeLabel(item.account_type) }}</small>
            </span>
            <i v-if="item.uuid === account?.uuid" class="pi pi-check"></i>
          </button>
          <p v-if="!pickerAccounts.length" class="pcl-account-empty">
            {{ accountType === 'offline' ? '还没有离线账号' : `还没有${activeTypeLabel}账号` }}
          </p>
        </div>
        <div class="pcl-account-modal-foot">
          <button type="button" class="pcl-mini-btn" @click="goAccounts()">
            <i class="pi pi-plus"></i>
            管理 / 添加账号
          </button>
        </div>
      </div>
    </div>

    <!-- 版本选择 -->
    <div v-if="versionPickerOpen" class="pcl-account-mask" @click.self="versionPickerOpen = false">
      <div class="pcl-account-modal">
        <div class="pcl-account-modal-head">
          <h3><i class="pi pi-th-large"></i>版本选择</h3>
          <button type="button" title="关闭" @click="versionPickerOpen = false">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="pcl-account-list">
          <button
            v-for="version in installedVersions"
            :key="version.id"
            type="button"
            class="pcl-account-item"
            :class="{ active: version.id === versionStore.selectedVersionId }"
            @click="selectVersion(version.id)"
          >
            <span class="pcl-version-icon"><i class="pi pi-box"></i></span>
            <span class="pcl-account-info">
              <strong>{{ version.display_name || version.name }}</strong>
              <small>{{ version.mod_loader || '原版' }} · {{ version.display_id || version.version_id }}</small>
            </span>
            <i v-if="version.id === versionStore.selectedVersionId" class="pi pi-check"></i>
          </button>
          <p v-if="!installedVersions.length" class="pcl-account-empty">还没有已安装的版本</p>
        </div>
      </div>
    </div>

    <!-- 版本设置 -->
    <div v-if="versionSettingsOpen && currentVersion" class="pcl-account-mask" @click.self="versionSettingsOpen = false">
      <div class="pcl-account-modal">
        <div class="pcl-account-modal-head">
          <h3><i class="pi pi-cog"></i>版本设置</h3>
          <button type="button" title="关闭" @click="versionSettingsOpen = false">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="pcl-version-settings">
          <div class="pcl-tool-row">
            <span>版本</span>
            <span>{{ currentVersion.display_name || currentVersion.name }}</span>
          </div>
          <div class="pcl-tool-row">
            <span>加载器</span>
            <span>{{ currentVersion.mod_loader || '原版' }}</span>
          </div>
          <div class="pcl-tool-row">
            <span>版本隔离</span>
            <button type="button" class="pcl-mini-btn" @click="toggleIsolation">
              <i :class="currentVersion.isolated ? 'pi pi-check' : 'pi pi-times'"></i>
              {{ currentVersion.isolated ? '已开启' : '已关闭' }}
            </button>
          </div>
          <div class="pcl-tool-row">
            <span>收藏</span>
            <button type="button" class="pcl-mini-btn" @click="toggleFavorite">
              <i :class="currentVersion.favorite ? 'pi pi-star-fill' : 'pi pi-star'"></i>
              {{ currentVersion.favorite ? '已收藏' : '未收藏' }}
            </button>
          </div>
          <div class="pcl-version-actions">
            <button type="button" class="pcl-mini-btn" @click="openMods">
              <i class="pi pi-folder-open"></i>
              打开 Mod 文件夹
            </button>
            <button type="button" class="pcl-mini-btn danger" @click="removeVersion">
              <i class="pi pi-trash"></i>
              删除版本
            </button>
          </div>
        </div>
      </div>
    </div>

    <Transition name="pcl-toast">
      <div v-if="toast" class="pcl-toast">
        <i class="pi pi-info-circle"></i>
        {{ toast }}
      </div>
    </Transition>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import {
  deleteVersion,
  generateOfflineUuid,
  getAccountSessionStatus,
  getRunningProcesses,
  msaGetAccountToken,
  openModsFolder,
  setVersionFavorite,
  setVersionIsolation,
  stopProcess,
  yggdrasilCheckAuthlibInjector,
  yggdrasilGetAccountToken,
  type AccountSessionStatus
} from '@/api'
import { launchGame } from '@/api/gameLaunch'
import { askConfirm } from '@/composables/useConfirm'
import { useAccountStore } from '@/stores/account'
import { useConfigStore } from '@/stores/config'
import { useVersionStore, type Version } from '@/stores/version'
import { useAccountRelogin } from '@/composables/useAccountRelogin'

const router = useRouter()
const accountStore = useAccountStore()
const configStore = useConfigStore()
const versionStore = useVersionStore()
const relogin = useAccountRelogin()

const launching = ref(false)
const accountPickerOpen = ref(false)
const versionPickerOpen = ref(false)
const versionSettingsOpen = ref(false)
const toast = ref('')

/**
 * 运行中的游戏进程。
 *
 * 后端进程管理器是唯一真相来源（进程可能在任何时候自然退出），
 * 所以不靠"启动成功"标记，而是每 3 秒 getRunningProcesses 轮询一次。
 */
interface RunningGame {
  pid: number
  version: string
  startedAt: number
}
const runningGame = ref<RunningGame | null>(null)
const stoppingGame = ref(false)
const nowTick = ref(Date.now())
let processTimer: number | null = null
let clockTimer: number | null = null

/** 与 PCL 一样显示「已运行 1 小时 23 分」 */
const runningElapsed = computed(() => {
  const game = runningGame.value
  if (!game) return ''
  const seconds = Math.max(0, Math.floor((nowTick.value - game.startedAt) / 1000))
  const h = Math.floor(seconds / 3600)
  const m = Math.floor((seconds % 3600) / 60)
  const s = seconds % 60
  if (h > 0) return `${h} 小时 ${m} 分`
  if (m > 0) return `${m} 分 ${s} 秒`
  return `${s} 秒`
})

async function refreshRunningGame() {
  try {
    const list = await getRunningProcesses()
    const alive = Array.isArray(list) ? list : []
    if (!alive.length) {
      runningGame.value = null
      return
    }
    const first = alive[0]
    const pid = Number(first.pid)
    // 同一个进程保持原启动时间, 否则计时器会每秒归零
    if (runningGame.value?.pid === pid) return
    runningGame.value = {
      pid,
      version: String(first.version || first.version_id || ''),
      startedAt: Date.now()
    }
  } catch {
    // 进程管理器未初始化时当作没有游戏在跑
    runningGame.value = null
  }
}

/** 终止当前运行中的游戏（PCL 的"强制结束游戏"） */
async function stopGame() {
  const game = runningGame.value
  if (!game || stoppingGame.value) return
  const confirmed = await askConfirm({
    title: '结束游戏进程',
    message: '游戏会被强制结束，未保存的进度会丢失。',
    confirmText: '结束游戏',
    danger: true
  })
  if (!confirmed) return
  stoppingGame.value = true
  try {
    await stopProcess(game.pid, 5)
    runningGame.value = null
    showToast('已发送结束指令')
  } catch (e) {
    showToast('结束游戏失败，请到任务管理器手动关闭')
  } finally {
    stoppingGame.value = false
  }
}
/** 登录会话状态: 仅对有有效期的账号展示提示 */
const session = ref<AccountSessionStatus | null>(null)
let toastTimer: number | null = null

/** 用户点过账号类型胶囊之后固定用这个类型筛选, 否则跟随当前账号 */
const preferredType = ref<string | null>(null)

const account = computed(
  () => accountStore.selectedAccount || accountStore.activeAccount || accountStore.accounts[0] || null
)

const accountType = computed(() => preferredType.value || account.value?.account_type || 'offline')

const accountTypeOptions = [
  { value: 'microsoft', label: '正版', icon: 'pi pi-shield' },
  { value: 'offline', label: '离线', icon: 'pi pi-link' },
  { value: 'yggdrasil', label: '皮肤站', icon: 'pi pi-server' }
]

const activeTypeLabel = computed(
  () => accountTypeOptions.find((option) => option.value === accountType.value)?.label || '离线'
)

/** 账号选择弹窗里只列当前类型的账号, 避免三种账号混在一起 */
const pickerAccounts = computed(() =>
  accountStore.accounts.filter((item) => (item.account_type || 'offline') === accountType.value)
)

const sessionExpired = computed(() => session.value?.expired === true)

const sessionHint = computed(() => {
  const info = session.value
  if (!info) return ''
  if (info.expired) return '登录已过期，请重新登录'
  if (info.session_days === 0 || info.remaining_seconds === null) return ''
  const days = Math.floor(info.remaining_seconds / 86400)
  if (days >= 1) return `登录有效期剩余 ${days} 天`
  const hours = Math.max(1, Math.floor(info.remaining_seconds / 3600))
  return `登录有效期剩余 ${hours} 小时`
})

const versionLabel = computed(() => {
  const version = versionStore.selectedVersion
  if (!version) return '未选择版本'
  return version.display_name || version.name || version.display_id || version.version_id || '未选择版本'
})

const installedVersions = computed(() =>
  versionStore.versions.filter((version) => version.installed && !version.dependency_only)
)

const currentVersion = computed<Version | null>(() => versionStore.selectedVersion)

function openVersionPicker() {
  versionPickerOpen.value = true
  if (!installedVersions.value.length) {
    void versionStore.loadVersions().catch(() => {})
  }
}

function selectVersion(id: string) {
  versionStore.selectVersion(id)
  versionPickerOpen.value = false
  showToast('已切换版本')
}

function openVersionSettings() {
  if (!currentVersion.value) {
    showToast('请先选择版本')
    openVersionPicker()
    return
  }
  versionSettingsOpen.value = true
}

async function toggleIsolation() {
  const version = currentVersion.value
  if (!version) return
  try {
    await setVersionIsolation(version.id, !version.isolated)
    await versionStore.loadVersions()
  } catch (e) {
    showToast('切换版本隔离失败')
  }
}

async function toggleFavorite() {
  const version = currentVersion.value
  if (!version) return
  try {
    await setVersionFavorite(version.id, !version.favorite)
    await versionStore.loadVersions()
  } catch (e) {
    showToast('切换收藏失败')
  }
}

async function openMods() {
  const version = currentVersion.value
  if (!version) return
  try {
    await openModsFolder(version.id)
  } catch {
    showToast('无法打开 Mod 文件夹')
  }
}

async function removeVersion() {
  const version = currentVersion.value
  if (!version) return
  const confirmed = await askConfirm({
    title: `删除版本「${version.display_name || version.name}」`,
    message: '版本文件会从磁盘删除，此操作不可恢复。',
    confirmText: '删除版本',
    danger: true
  })
  if (!confirmed) return
  try {
    await deleteVersion(version.id)
    await versionStore.loadVersions()
    versionSettingsOpen.value = false
    showToast('版本已删除')
  } catch {
    showToast('删除失败')
  }
}

function accountTypeLabel(type?: string) {
  if (type === 'microsoft') return '正版账号'
  if (type === 'yggdrasil') return '皮肤站账号'
  return '离线账号'
}

function showToast(message: string) {
  toast.value = message
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = window.setTimeout(() => {
    toast.value = ''
    toastTimer = null
  }, 2400)
}

function goVersions() {
  void router.push('/versions?type=game')
}

function goAccounts(type?: string) {
  accountPickerOpen.value = false
  void router.push({ path: '/accounts', query: type ? { type } : undefined })
}

/**
 * 点击账号类型胶囊 / 头像: 该类型下有账号就弹出选择, 没有就带去账号页添加。
 */
function pickAccountType(type: string) {
  preferredType.value = type
  const list = accountStore.accounts.filter((item) => (item.account_type || 'offline') === type)
  if (!list.length) {
    const label = accountTypeOptions.find((option) => option.value === type)?.label || '离线'
    showToast(`还没有${label}账号，正在打开账号页`)
    goAccounts(type)
    return
  }
  accountPickerOpen.value = true
}

function switchAccount(uuid: string) {
  accountStore.setActiveAccount(uuid)
  accountStore.selectAccount(uuid)
  accountPickerOpen.value = false
  preferredType.value = null
  showToast('已切换账号')
  void loadSession()
}

/** 读取当前账号的登录有效期, 用于给出「几天后需要重新登录」的提示 */
async function loadSession() {
  const current = accountStore.activeAccount || account.value
  if (!current?.uuid) {
    session.value = null
    return
  }
  // 离线账号没有登录有效期概念
  if ((current.account_type || 'offline') === 'offline') {
    session.value = null
    return
  }
  session.value = await getAccountSessionStatus(
    current.account_type || 'offline',
    current.uuid,
    current.server_url ?? null
  ).catch(() => null)
}

async function launch() {
  if (launching.value) return
  const version = versionStore.selectedVersion
  if (!version) {
    showToast('请先选择一个版本')
    goVersions()
    return
  }

  const canContinue = await relogin.ensureSession(accountStore.activeAccount)
  if (!canContinue) {
    showToast('账号需要重新登录，已取消启动')
    return
  }

  const versionId = (version as any).version_id || version.id
  if (!versionId) {
    showToast('无法获取版本 ID')
    return
  }

  launching.value = true
  try {
    versionStore.selectVersion(versionId)

    const acc = accountStore.activeAccount
    const username = acc?.username || 'Player'
    const type = acc?.account_type || 'offline'
    const skinCfg = configStore.config?.skin || {}
    const skinEnabled = skinCfg.authlib_injector_enabled !== false

    let uuid: string | null = null
    let accessToken: string | null = null
    let authlibInjectorArgs: string[] | null = null

    if (type === 'offline') {
      uuid = await generateOfflineUuid(username)
      accessToken = 'offline_token'
      if (skinEnabled) {
        const serverUrl = skinCfg.offline_skin_server_url || 'https://littleskin.cn'
        const installed = await yggdrasilCheckAuthlibInjector()
        if (installed) {
          const token = await yggdrasilGetAccountToken(serverUrl, uuid).catch(() => null)
          if (token?.authlib_injector_jar) {
            authlibInjectorArgs = [`-javaagent:${token.authlib_injector_jar}=${token.server_url}`]
            if (token.prefetched_metadata) {
              authlibInjectorArgs.push(
                `-Dauthlibinjector.yggdrasil.prefetched=${token.prefetched_metadata}`
              )
            }
          }
        }
      }
    } else if (type === 'microsoft') {
      const tokenInfo = await msaGetAccountToken(acc!.uuid)
      if (!tokenInfo) throw new Error('获取微软账号令牌失败，请重新登录')
      uuid = tokenInfo.uuid
      accessToken = tokenInfo.access_token
    } else if (type === 'yggdrasil' && acc?.server_url) {
      const token = await yggdrasilGetAccountToken(acc.server_url, acc.uuid)
      if (!token) throw new Error('获取皮肤站账号令牌失败，请重新登录')
      uuid = token.uuid
      accessToken = token.access_token
      if (skinEnabled && token.authlib_injector_jar) {
        authlibInjectorArgs = [`-javaagent:${token.authlib_injector_jar}=${token.server_url}`]
        if (token.prefetched_metadata) {
          authlibInjectorArgs.push(
            `-Dauthlibinjector.yggdrasil.prefetched=${token.prefetched_metadata}`
          )
        }
      }
    } else {
      uuid = acc?.uuid || null
      accessToken = (acc as any)?.access_token || null
    }

    const gameDir =
      configStore.config?.game?.gameDirectory ||
      configStore.config?.game?.game_directory ||
      '.minecraft'

    const outcome = await launchGame(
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

    if (outcome.needs_java_choice) {
      showToast('该版本还没选好 Java，正在打开版本设置')
      versionSettingsOpen.value = true
      return
    }

    if (outcome.result?.success) {
      showToast(`已启动 ${version.name || versionId}`)
      // 立刻切到"运行中"状态, 不用等下一轮轮询
      runningGame.value = {
        pid: Number(outcome.result.pid ?? 0),
        version: String(version.name || versionId),
        startedAt: Date.now()
      }
      nowTick.value = Date.now()
      void refreshRunningGame()
    } else {
      const message = outcome.result?.error_message || outcome.error || '启动失败'
      showToast(describeLaunchError(message))
    }
  } catch (e) {
    showToast(describeLaunchError((e as Error)?.message || '启动失败'))
  } finally {
    launching.value = false
  }
}

/** 把后端的原始错误翻成 PCL 风格的短提示, 太长时保留原文 */
function describeLaunchError(raw: string): string {
  const text = String(raw || '').trim()
  if (!text) return '启动失败，请查看运行日志'
  if (/java/i.test(text) && /(not found|missing|未找到|找不到)/i.test(text)) {
    return '没有找到可用的 Java，请到「设置 → 启动」选择 Java'
  }
  if (/(version|版本).*(not found|missing|不存在|未找到)/i.test(text)) {
    return '版本文件缺失，请在「版本管理」里重新安装'
  }
  if (/(memory|内存)/i.test(text) && /(too|不足|exceed)/i.test(text)) {
    return '分配的内存过大，请在「设置 → 启动」里调小内存'
  }
  if (/(auth|token|token|登录|401|403)/i.test(text)) {
    return '账号验证失败，请重新登录后再试'
  }
  return text.length > 80 ? text : `启动失败：${text}`
}

onMounted(() => {
  if (accountStore.accounts.length === 0 && !accountStore.loading) {
    void accountStore.loadAccounts().catch(() => {})
  }
  void configStore.loadConfig().catch(() => {})
  void versionStore.loadVersions().catch(() => {})
  void loadSession()

  // 运行状态: 进页面先查一次, 之后每 3 秒轮询; 另用 1 秒的时钟驱动"已运行 x 分"
  void refreshRunningGame()
  processTimer = window.setInterval(() => void refreshRunningGame(), 3000)
  clockTimer = window.setInterval(() => {
    if (runningGame.value) nowTick.value = Date.now()
  }, 1000)
})

onUnmounted(() => {
  if (processTimer !== null) {
    clearInterval(processTimer)
    processTimer = null
  }
  if (clockTimer !== null) {
    clearInterval(clockTimer)
    clockTimer = null
  }
  if (toastTimer) {
    clearTimeout(toastTimer)
    toastTimer = null
  }
})
</script>

<style scoped>
.pcl-home {
  display: flex;
  height: 100%;
  min-height: 0;
}

/* ===== 左侧 300px 白色面板 ===== */
.pcl-home-left {
  display: flex;
  flex-direction: column;
  width: 300px;
  flex-shrink: 0;
  padding: 24px 20px 18px;
  background: rgba(255, 255, 255, 0.94);
  border-right: 1px solid rgba(72, 144, 245, 0.12);
}

.login-type {
  display: flex;
  justify-content: center;
  gap: 6px;
}

.login-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 27px;
  padding: 0 12px;
  border: none;
  border-radius: 13.5px;
  background: transparent;
  color: #404040;
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.login-pill i {
  font-size: 13px;
  color: #1370f3;
}

.login-pill.active {
  background: #1370f3;
  color: #fff;
}

.login-pill.active i {
  color: #fff;
}

.account-area {
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 16px;
  min-height: 0;
}

.account-avatar {
  width: 56px;
  height: 56px;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  padding: 0;
  border: none;
  background: #e0eafd;
  color: #4890f5;
  font-family: inherit;
  font-size: 22px;
  font-weight: 700;
  cursor: pointer;
  image-rendering: pixelated;
  transition: box-shadow 0.15s ease;
}

.account-avatar:hover {
  box-shadow: 0 0 0 2px #a9cbfa;
}

.account-avatar.empty {
  background: #f0f4fa;
  color: #b8c4d4;
}

.account-avatar img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.account-name {
  font-size: 16px;
  color: #404040;
  font-weight: 500;
}

.account-hint {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-top: -8px;
  font-size: 11.5px;
  color: #8c8c8c;
}

.account-hint i {
  font-size: 11px;
}

.launch-area {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.launch-button {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2px;
  height: 54px;
  border: 1px solid #4890f5;
  border-radius: 4px;
  background: #fff;
  color: #1370f3;
  font-family: inherit;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.launch-button:hover:not(:disabled) {
  background: #f3f8ff;
}

.launch-button:disabled {
  opacity: 0.7;
  cursor: wait;
}

/* 运行中: PCL 用暖色区分"启动"与"停止"两种语义 */
.launch-button.running {
  border-color: #e6a23c;
  color: #b8781f;
}

.launch-button.running:hover:not(:disabled) {
  background: #fdf6ec;
}

.launch-button.running:disabled {
  cursor: progress;
}

.launch-text {
  font-size: 15px;
  font-weight: 500;
}

.launch-version {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  color: #8c8c8c;
}

.launch-sub {
  display: flex;
  gap: 10px;
}

.launch-sub button {
  flex: 1;
  height: 35px;
  border: 1px solid #c9dcf2;
  border-radius: 4px;
  background: #fff;
  color: #404040;
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease, border-color 0.15s ease;
}

.launch-sub button:hover {
  background: #f3f8ff;
  border-color: #4890f5;
  color: #1370f3;
}

.pcl-home-right {
  flex: 1;
  min-width: 0;
}

/* ===== 账号选择弹窗 ===== */
.pcl-account-mask {
  position: fixed;
  inset: 0;
  z-index: 80;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(19, 60, 120, 0.28);
}

.pcl-account-modal {
  width: min(360px, 90vw);
  max-height: 70vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
  box-shadow: 0 20px 48px -24px rgba(19, 112, 243, 0.45);
}

.pcl-account-modal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 12px 16px;
  border-bottom: 1px solid #eef4fc;
}

.pcl-account-modal-head h3 {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-account-modal-head h3 i {
  color: #1370f3;
}

.pcl-account-modal-head button {
  width: 26px;
  height: 26px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 3px;
  background: transparent;
  color: #8c8c8c;
  cursor: pointer;
}

.pcl-account-modal-head button:hover {
  background: #f3f8ff;
  color: #1370f3;
}

.pcl-account-list {
  overflow-y: auto;
  padding: 6px;
}

.pcl-account-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 8px;
  border: none;
  border-radius: 3px;
  background: transparent;
  font-family: inherit;
  text-align: left;
  cursor: pointer;
}

.pcl-account-item:hover {
  background: #f3f8ff;
}

.pcl-account-item.active {
  background: #eaf2fe;
}

.pcl-account-avatar {
  width: 32px;
  height: 32px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  background: #e0eafd;
  color: #4890f5;
  font-size: 13px;
  font-weight: 700;
}

.pcl-account-avatar img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  image-rendering: pixelated;
}

.pcl-account-info {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.pcl-account-info strong {
  font-size: 13px;
  color: #343d4a;
}

.pcl-account-info small {
  font-size: 11px;
  color: #8c8c8c;
}

.pcl-account-item > i {
  margin-left: auto;
  font-size: 12px;
  color: #1370f3;
}

.pcl-account-empty {
  margin: 12px;
  font-size: 12.5px;
  color: #8c8c8c;
  text-align: center;
}

.pcl-account-modal-foot {
  display: flex;
  justify-content: flex-end;
  padding: 8px 12px 10px;
  border-top: 1px solid #eef4fc;
}

.pcl-version-icon {
  width: 32px;
  height: 32px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 3px;
  background: #eaf2fe;
  color: #1370f3;
}

.pcl-version-settings {
  padding: 12px 16px 16px;
}

.pcl-tool-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 6px 0;
  font-size: 12.5px;
  color: #343d4a;
}

.pcl-version-actions {
  display: flex;
  gap: 8px;
  margin-top: 12px;
}

.pcl-mini-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 30px;
  padding: 0 10px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #1370f3;
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
}

.pcl-mini-btn:hover {
  background: #f3f8ff;
  border-color: #4890f5;
}

.pcl-mini-btn.danger {
  color: #e81123;
  border-color: #f3c2c2;
}

.pcl-toast {
  position: fixed;
  right: 22px;
  bottom: 22px;
  z-index: 90;
  display: flex;
  align-items: center;
  gap: 7px;
  max-width: 420px;
  padding: 8px 14px;
  border: 1px solid #cfe1f5;
  border-radius: 4px;
  background: #fff;
  color: #1370f3;
  font-size: 12.5px;
  box-shadow: 0 8px 24px -14px rgba(19, 112, 243, 0.5);
}

.pcl-toast-enter-active,
.pcl-toast-leave-active {
  transition: opacity 0.15s ease, transform 0.15s ease;
}

.pcl-toast-enter-from,
.pcl-toast-leave-to {
  opacity: 0;
  transform: translateY(6px);
}
</style>
