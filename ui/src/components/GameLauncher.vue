<template>
  <div class="game-launcher">
    <!-- 启动配置 -->
    <div class="launch-config">
      <div class="config-item">
        <label>游戏版本</label>
        <select v-model="selectedVersion">
          <option v-for="ver in versions" :key="ver.id" :value="ver.id">
            {{ ver.id }} - {{ ver.type }}
          </option>
        </select>
      </div>

      <div class="config-item">
        <label>用户名</label>
        <input v-model="username" type="text" placeholder="Player" />
      </div>

      <div class="config-item">
        <label>Java 发行版</label>
        <select v-model="preferredDistribution">
          <option value="temurin">Eclipse Temurin</option>
          <option value="zulu">Azul Zulu</option>
          <option value="liberica">BellSoft Liberica</option>
          <option value="corretto">Amazon Corretto</option>
          <option value="mojang">Mojang 官方</option>
        </select>
      </div>

      <div class="config-item">
        <label>
          <input v-model="autoDownloadJava" type="checkbox" />
          自动下载 Java
        </label>
        <small v-if="selectedVersion">
          需要 Java {{ recommendedJavaVersion }}
        </small>
      </div>
    </div>

    <!-- Java 状态 -->
    <div class="java-status">
      <h3>Java 状态</h3>
      <div v-if="checkingJava" class="checking">
        <i class="pi pi-spin pi-spinner"></i>
        <span>正在检查</span>
      </div>
      <div v-else-if="javaInstalled" class="installed">
        <i class="pi pi-check-circle"></i>
        <span>已安装 Java {{ recommendedJavaVersion }}</span>
        <small>{{ javaPath }}</small>
      </div>
      <div v-else class="not-installed">
        <i class="pi pi-times-circle"></i>
        <span>未安装 Java {{ recommendedJavaVersion }}</span>
        <button @click="downloadJavaManually" :disabled="downloadingJava">
          {{ downloadingJava ? '下载中' : '手动下载' }}
        </button>
      </div>
    </div>

    <!-- 进度条 -->
    <div v-if="launching || downloadingJava" class="progress-container">
      <div class="progress-header">
        <span class="phase">{{ currentPhase }}</span>
        <span class="percentage">{{ totalProgress.toFixed(1) }}%</span>
      </div>

      <div class="progress-bar">
        <div 
          class="progress-fill" 
          :style="{ width: totalProgress + '%' }"
          :class="progressClass"
        ></div>
      </div>

      <div class="progress-details">
        <div class="phase-progress">
          <small>{{ progressMessage }}</small>
        </div>
        <div v-if="progressDetails" class="details">
          <small>{{ progressDetails }}</small>
        </div>
      </div>
    </div>

    <!-- 启动按钮 -->
    <div class="launch-actions">
      <button 
        @click="startLaunch" 
        :disabled="launching || downloadingJava || !selectedVersion"
        class="launch-button"
      >
        {{ launching ? '启动中' : '启动游戏' }}
      </button>

      <button 
        v-if="launching" 
        @click="cancelLaunch" 
        class="cancel-button"
      >
        取消
      </button>
    </div>

    <!-- 启动结果 -->
    <div v-if="launchResult" class="launch-result">
      <div v-if="launchResult.success" class="success">
        <span class="result-title">
          <i class="pi pi-check-circle"></i>
          游戏启动成功
        </span>
        <div class="result-details">
          <p>PID: {{ launchResult.pid }}</p>
          <p>Java: {{ launchResult.java_version }}</p>
          <p>日志: {{ launchResult.log_file }}</p>
        </div>
      </div>
      <div v-else class="error">
        <span class="result-title">
          <i class="pi pi-times-circle"></i>
          启动失败
        </span>
        <p>{{ launchResult.error_message }}</p>
      </div>
    </div>

    <!-- 已安装的 Java -->
    <div class="installed-javas">
      <h3>已安装的 Java</h3>
      <div v-if="installedJavas.length === 0" class="empty">
        暂无已安装的 Java
      </div>
      <div v-else class="java-list">
        <div v-for="[version, path] in installedJavas" :key="path" class="java-item">
          <span class="version">Java {{ version }}</span>
          <span class="path">{{ path }}</span>
        </div>
      </div>
    </div>

    <!-- UI-11 修复: Java 获取方式选择对话框 (needs_java_choice=true 时显示) -->
    <div v-if="showJavaChoiceDialog" class="java-choice-overlay">
      <div class="java-choice-modal">
        <h3>选择 Java 获取方式</h3>
        <p>启动 {{ selectedVersion }} 需要 Java {{ recommendedJavaVersion }}</p>
        <div class="java-choice-actions">
          <button @click="confirmJavaChoice('auto_download')" class="choice-btn primary">
            自动下载 Java {{ recommendedJavaVersion }}
          </button>
          <button @click="confirmJavaChoice('scan_system')" class="choice-btn">
            检查整台电脑
          </button>
          <button @click="cancelJavaChoice" class="choice-btn cancel">
            取消
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted, watch } from 'vue'
import {
  launchGame,
  launchGameWithChoice,
  getRecommendedJavaForVersion,
  getInstalledJavasForGame,
  checkJavaInstalled,
  downloadJavaForGame,
  getJavaDirectory,
  listenToLaunchProgress,
  listenToJavaDownloadProgress,
  cancelGameLaunch,
  type LaunchProgress,
  type GameLaunchResult,
  type JavaChoice
} from '@/api/gameLaunch'
import { cancelJavaDownload, generateOfflineUuid as apiGenerateOfflineUuid, msaGetAccountToken as apiGetAccountToken, yggdrasilGetAccountToken as apiGetYggdrasilToken, yggdrasilInstallAuthlibInjector as apiInstallAuthlibInjector } from '@/api'
import { useConfigStore } from '@/stores/config'
import { useVersionStore } from '@/stores/version'
import { useAccountStore } from '@/stores/account'
import { useDownloadCenterStore } from '@/stores/downloadCenter'
import { useRoute } from 'vue-router'

const configStore = useConfigStore()
const versionStore = useVersionStore()
const accountStore = useAccountStore()
const downloadCenter = useDownloadCenterStore()
const route = useRoute()

// Bug F-01 修复(方案B): 保存 unlisten 函数, 在 onUnmounted 中清理
let unlistenLaunch: (() => void) | null = null
let unlistenJavaDownload: (() => void) | null = null
// 启动运行序号: 取消后立刻重新启动时, 旧启动的收尾不能覆盖新启动的状态
let launchRunId = 0

// 状态
// Bug F-05 修复(方案B): 从 versionStore 加载已安装版本, 替代硬编码列表
const versions = computed(() =>
  versionStore.versions.map(v => ({
    id: v.version_id || v.id,
    type: v.version_type || 'release'
  }))
)
const selectedVersion = ref('')
const username = ref('Player')
const preferredDistribution = ref('temurin')
const autoDownloadJava = ref(true)

const launching = ref(false)
const downloadingJava = ref(false)
const checkingJava = ref(false)

const currentPhase = ref('')
const phaseProgress = ref(0)
const totalProgress = ref(0)
const progressMessage = ref('')
const progressDetails = ref('')

const launchResult = ref<GameLaunchResult | null>(null)
const javaInstalled = ref(false)
const javaPath = ref('')
const recommendedJavaVersion = ref(17)
const installedJavas = ref<Array<[number, string]>>([])

// UI-11 修复: Java 获取方式选择对话框状态
const showJavaChoiceDialog = ref(false)
// 缓存 needs_java_choice 时启动所需的参数, 以便用户选择后继续启动
const pendingLaunchArgs = ref<{
  gameDir: string
  uuid: string | null
  accessToken: string | null
  authlibInjectorArgs: string[] | null
} | null>(null)

// 计算属性
const progressClass = computed(() => {
  if (currentPhase.value === 'error') return 'error'
  if (currentPhase.value === 'completed') return 'completed'
  return 'active'
})

// Bug F-05 修复(方案B): 从 accountStore 获取当前选中账号
const activeAccount = computed(() => accountStore.activeAccount)

// UI-22 修复: 移除 { immediate: true }, 避免 watch 在 loadAccounts 之前触发
// 旧代码 immediate 回调拿到空账号列表, username 保持默认值 'Player', 短暂显示与实际选中账号不符
// 改为在 onMounted 的 loadAccounts 完成后手动设置 username
watch(activeAccount, (acc) => {
  if (acc) {
    username.value = acc.username || 'Player'
  }
})

// 监听版本变化
watch(selectedVersion, async (newVersion) => {
  if (newVersion) {
    checkingJava.value = true
    
    // 获取推荐的 Java 版本
    recommendedJavaVersion.value = await getRecommendedJavaForVersion(newVersion)
    
    // 检查是否已安装
    const installedPath = await checkJavaInstalled(recommendedJavaVersion.value)
    javaInstalled.value = installedPath !== null
    javaPath.value = installedPath || ''
    
    checkingJava.value = false
  }
})

// 初始化
onMounted(async () => {
  // 获取已安装的 Java
  installedJavas.value = await getInstalledJavasForGame()
  
  // 获取 Java 目录
  const javaDir = await getJavaDirectory()
  console.log('Java 目录:', javaDir)

  // Bug F-05 修复: 从 versionStore 加载已安装版本
  await versionStore.loadVersions()
  // 自动选中第一个版本
  if (versions.value.length > 0 && !selectedVersion.value) {
    selectedVersion.value = versions.value[0].id
  }

  // Bug F-05 修复: 从 accountStore 加载账号
  await accountStore.loadAccounts()
  // UI-22 修复: loadAccounts 完成后手动设置 username (因为 watch 已移除 immediate)
  if (activeAccount.value) {
    username.value = activeAccount.value.username || 'Player'
  }

  // Bug F-01 修复(方案B): 设置进度监听并保存 unlisten 函数
  unlistenLaunch = listenToLaunchProgress((progress: LaunchProgress) => {
    currentPhase.value = getPhaseDisplayName(progress.phase)
    phaseProgress.value = progress.phase_progress
    totalProgress.value = progress.total_progress
    progressMessage.value = progress.message
    progressDetails.value = progress.details || ''
  })
  
  unlistenJavaDownload = listenToJavaDownloadProgress((progress: LaunchProgress) => {
    currentPhase.value = getPhaseDisplayName(progress.phase)
    phaseProgress.value = progress.phase_progress
    totalProgress.value = progress.total_progress
    progressMessage.value = progress.message
    progressDetails.value = progress.details || ''
  })
})

// Bug F-01 修复(方案B): 在组件卸载时清理事件监听器
onUnmounted(() => {
  if (unlistenLaunch) {
    unlistenLaunch()
    unlistenLaunch = null
  }
  if (unlistenJavaDownload) {
    unlistenJavaDownload()
    unlistenJavaDownload = null
  }
})

// 获取阶段显示名称
function getPhaseDisplayName(phase: string): string {
  const names: Record<string, string> = {
    'checking_java': '检查 Java',
    'downloading_java': '下载 Java',
    'extracting_java': '解压 Java',
    'preparing_launch': '准备启动',
    'launching': '启动游戏',
    'completed': '完成',
    'error': '错误'
  }
  return names[phase] || phase
}

// Bug F-05 修复(方案B): 获取账号的 UUID 和 access_token
// Yggdrasil 扩展: 同时返回 authlib_injector_args 用于第三方皮肤站登录
async function getAccountAuth(): Promise<{
  uuid: string | null
  accessToken: string | null
  authlibInjectorArgs: string[] | null
}> {
  const acc = activeAccount.value
  if (!acc) {
    return { uuid: null, accessToken: null, authlibInjectorArgs: null }
  }

  const accountType = acc.account_type || 'offline'
  if (accountType === 'offline') {
    const uuid = await apiGenerateOfflineUuid(acc.username || 'Player')
    return { uuid, accessToken: 'offline_token', authlibInjectorArgs: null }
  } else if (accountType === 'microsoft') {
    const tokenInfo = await apiGetAccountToken(acc.uuid)
    if (tokenInfo) {
      return { uuid: tokenInfo.uuid, accessToken: tokenInfo.access_token, authlibInjectorArgs: null }
    }
    return { uuid: null, accessToken: null, authlibInjectorArgs: null }
  } else if (accountType === 'yggdrasil' && acc.server_url) {
    // 皮肤站账号: 获取令牌 + authlib-injector 参数
    let token = await apiGetYggdrasilToken(acc.server_url, acc.uuid)
    if (!token) {
      throw new Error('获取皮肤站账号令牌失败，请重新登录')
    }
    if (!token.authlib_injector_jar) {
      // 后端已尝试自动安装, 仍失败时再显式安装一次并反馈具体原因
      const install = await apiInstallAuthlibInjector().catch(() => null)
      if (install?.success) {
        token = await apiGetYggdrasilToken(acc.server_url, acc.uuid)
      }
      if (!token?.authlib_injector_jar) {
        throw new Error(
          'authlib-injector 自动下载失败：' +
            (install?.message || '请检查网络后重试')
        )
      }
    }
    const args = buildAuthlibInjectorArgs(
      token.authlib_injector_jar,
      token.server_url,
      token.prefetched_metadata
    )
    return {
      uuid: token.uuid,
      accessToken: token.access_token,
      authlibInjectorArgs: args
    }
  } else {
    return { uuid: acc.uuid || null, accessToken: (acc as any)?.access_token || null, authlibInjectorArgs: null }
  }
}

/**
 * 构建 authlib-injector JVM 参数
 * - -javaagent:<jar>=<server_url>  注入 authlib-injector 并指定目标皮肤站
 * - -Dauthlibinjector.yggdrasil.prefetched=<metadata>  预取的服务器元数据 (Base64)
 *   避免每次启动都向皮肤站请求元数据
 */
function buildAuthlibInjectorArgs(
  jarPath: string,
  serverUrl: string,
  prefetchedMetadata: string | null
): string[] {
  const args: string[] = [`-javaagent:${jarPath}=${serverUrl}`]
  if (prefetchedMetadata) {
    args.push(`-Dauthlibinjector.yggdrasil.prefetched=${prefetchedMetadata}`)
  }
  return args
}

// 启动游戏
async function startLaunch() {
  if (!selectedVersion.value) return

  launching.value = true
  launchResult.value = null
  currentPhase.value = '准备启动'
  totalProgress.value = 0
  const myRunId = ++launchRunId

  try {
    const gameDir = configStore.config?.game?.gameDirectory || configStore.config?.game?.game_directory || '.minecraft'

    // Bug F-05 修复(方案B): 获取账号认证信息并传递给 launchGame
    const { uuid, accessToken, authlibInjectorArgs } = await getAccountAuth()

    const outcome = await launchGame(
      selectedVersion.value,
      username.value,
      gameDir,
      (progress) => {
        // 进度回调
        console.log('进度:', progress)
      },
      autoDownloadJava.value,
      preferredDistribution.value,
      uuid,
      accessToken,
      authlibInjectorArgs
    )

    if (outcome.needs_java_choice) {
      // UI-11 修复: 显示 Java 获取方式选择对话框, 而非仅设置 phase 文字让用户陷入死锁
      // 缓存启动参数以便用户选择后继续启动
      pendingLaunchArgs.value = { gameDir, uuid, accessToken, authlibInjectorArgs }
      showJavaChoiceDialog.value = true
      launching.value = false  // 等待用户选择, 不算启动中
      return
    }

    if (outcome.result) {
      launchResult.value = outcome.result
      if (outcome.result.success) {
        // 更新已安装的 Java
        installedJavas.value = await getInstalledJavasForGame()
      }
    } else if (outcome.error) {
      // 用户主动取消启动时不再展示失败结果
      if (outcome.error === '启动已取消') {
        return
      }
      launchResult.value = {
        success: false,
        pid: null,
        java_path: '',
        java_version: 0,
        error_message: outcome.error,
        log_file: ''
      }
    }
  } catch (error: any) {
    launchResult.value = {
      success: false,
      pid: null,
      java_path: '',
      java_version: 0,
      error_message: error.message || '启动失败',
      log_file: ''
    }
  } finally {
    if (launchRunId === myRunId) {
      launching.value = false
    }
  }
}

// 手动下载 Java
async function downloadJavaManually() {
  downloadingJava.value = true
  currentPhase.value = '下载 Java'
  totalProgress.value = 0
  downloadCenter.startTask({
    id: 'java:runtime',
    kind: 'java',
    name: `Java ${recommendedJavaVersion.value} (${preferredDistribution.value})`,
    origin: route.path
  })
  
  try {
    const downloadedJavaPath = await downloadJavaForGame(
      recommendedJavaVersion.value,
      preferredDistribution.value
    )
    
    if (downloadedJavaPath) {
      javaInstalled.value = true
      javaPath.value = downloadedJavaPath
      
      // 更新已安装的 Java
      installedJavas.value = await getInstalledJavasForGame()
    }
    downloadCenter.finishTask('java:runtime', 'completed')
  } catch (error: any) {
    console.error('下载 Java 失败:', error)
    downloadCenter.finishTask(
      'java:runtime',
      'failed',
      error?.message || String(error)
    )
  } finally {
    downloadingJava.value = false
  }
}

// 取消启动
async function cancelLaunch() {
  // 先让旧启动的收尾失效, 允许用户马上重新启动
  launchRunId++
  // 调用后端取消游戏启动（同时取消可能并发的 Java 下载）
  try {
    await cancelGameLaunch()
  } catch (e) {
    console.warn('取消游戏启动失败:', e)
  }
  // 兜底：直接取消 Java 下载（cancel_game_launch 内部已调用，此处为双保险）
  try {
    await cancelJavaDownload()
  } catch (e) {
    console.warn('取消 Java 下载失败:', e)
  }
  const javaTask = downloadCenter.tasks.find(
    (task) => task.id === 'java:runtime' && task.status === 'downloading'
  )
  if (javaTask) downloadCenter.finishTask('java:runtime', 'cancelled')
  launching.value = false
  downloadingJava.value = false
  currentPhase.value = ''
  totalProgress.value = 0
  phaseProgress.value = 0
  // UI-19 修复: 清理遗漏的 progressMessage 和 progressDetails,
  // 否则下次启动时进度框会残留显示上次的消息
  progressMessage.value = ''
  progressDetails.value = ''
}

// UI-11 修复: 用户确认 Java 获取方式后, 使用 launchGameWithChoice 继续启动
async function confirmJavaChoice(choice: JavaChoice) {
  const args = pendingLaunchArgs.value
  if (!args || !selectedVersion.value) {
    showJavaChoiceDialog.value = false
    pendingLaunchArgs.value = null
    return
  }

  showJavaChoiceDialog.value = false
  launching.value = true
  currentPhase.value = choice === 'auto_download' ? '下载 Java' : '检查系统 Java'
  const myRunId = ++launchRunId

  try {
    const outcome = await launchGameWithChoice(
      selectedVersion.value,
      username.value,
      args.gameDir,
      choice,
      (progress) => {
        // 进度回调: 更新进度显示
        currentPhase.value = getPhaseDisplayName(progress.phase)
        phaseProgress.value = progress.phase_progress
        totalProgress.value = progress.total_progress
        progressMessage.value = progress.message
        progressDetails.value = progress.details || ''
      },
      autoDownloadJava.value,
      preferredDistribution.value,
      args.uuid,
      args.accessToken,
      args.authlibInjectorArgs
    )

    if (outcome.result) {
      launchResult.value = outcome.result
      if (outcome.result.success) {
        // 更新已安装的 Java
        installedJavas.value = await getInstalledJavasForGame()
      }
    } else if (outcome.error) {
      // 用户主动取消启动时不再展示失败结果
      if (outcome.error === '启动已取消') {
        return
      }
      launchResult.value = {
        success: false,
        pid: null,
        java_path: '',
        java_version: 0,
        error_message: outcome.error,
        log_file: ''
      }
    }
  } catch (error: any) {
    launchResult.value = {
      success: false,
      pid: null,
      java_path: '',
      java_version: 0,
      error_message: error.message || '启动失败',
      log_file: ''
    }
  } finally {
    if (launchRunId === myRunId) {
      pendingLaunchArgs.value = null
      launching.value = false
    }
  }
}

// UI-11 修复: 用户取消 Java 选择对话框
function cancelJavaChoice() {
  showJavaChoiceDialog.value = false
  pendingLaunchArgs.value = null
  currentPhase.value = ''
  totalProgress.value = 0
  phaseProgress.value = 0
  progressMessage.value = ''
  progressDetails.value = ''
}
</script>

<style scoped>
.game-launcher {
  max-width: 600px;
  margin: 0 auto;
  padding: 20px;
  font-size: 13px;
  color: var(--text-primary);
}

.launch-config {
  display: flex;
  flex-direction: column;
  gap: 12px;
  margin-bottom: 20px;
}

.config-item {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.config-item label {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
  line-height: 1.4;
}

.config-item input[type="text"],
.config-item select {
  width: 100%;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.config-item input[type="text"]:focus,
.config-item select:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.config-item input[type="checkbox"] {
  width: 14px;
  height: 14px;
  margin: 0 6px 0 0;
  vertical-align: -2px;
  accent-color: var(--primary);
}

.config-item small {
  font-size: 12px;
  color: var(--text-muted);
}

.java-status,
.progress-container,
.installed-javas {
  margin-bottom: 16px;
  padding: 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}

.java-status h3,
.installed-javas h3 {
  margin: 0 0 12px;
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.checking {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  color: var(--text-secondary);
}

.checking i {
  font-size: 14px;
}

.installed,
.not-installed {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  font-size: 13px;
}

.installed i,
.not-installed i {
  font-size: 14px;
  flex-shrink: 0;
}

.installed i {
  color: var(--success-ink);
}

.not-installed i {
  color: var(--danger-ink);
}

.installed small {
  flex-basis: 100%;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  word-break: break-all;
}

.not-installed button {
  height: 30px;
  padding: 0 10px;
  margin-left: 4px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.not-installed button:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.not-installed button:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.progress-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 8px;
}

.phase {
  font-size: 13px;
  font-weight: 500;
}

.percentage {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
}

.progress-bar {
  height: 6px;
  background: var(--bg-tertiary);
  border-radius: 3px;
  overflow: hidden;
}

.progress-fill {
  height: 100%;
  border-radius: 3px;
  background: var(--primary);
  transition: width 0.3s ease;
}

.progress-fill.completed {
  background: var(--success);
}

.progress-fill.error {
  background: var(--danger);
}

.progress-details {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin-top: 8px;
  font-size: 12px;
  color: var(--text-secondary);
}

.progress-details small {
  font-size: 12px;
  line-height: 1.5;
}

.launch-actions {
  display: flex;
  flex-direction: column;
  margin-bottom: 20px;
}

.launch-button,
.cancel-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 100%;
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

.launch-button {
  background: var(--primary-dark);
  color: #fff;
}

.launch-button:hover:not(:disabled) {
  background: #1d4ed8;
}

.launch-button:disabled {
  background: var(--bg-tertiary);
  border-color: var(--border);
  color: var(--text-muted);
  cursor: not-allowed;
}

.cancel-button {
  margin-top: 8px;
  background: var(--bg-primary);
  border-color: var(--border);
  color: var(--text-primary);
}

.cancel-button:hover {
  background: var(--bg-tertiary);
}

.launch-result {
  margin-bottom: 16px;
  padding: 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  font-size: 13px;
}

.launch-result .success,
.launch-result .error {
  display: flex;
  flex-direction: column;
}

.result-title {
  display: flex;
  align-items: center;
  gap: 6px;
  font-weight: 500;
}

.result-title i {
  font-size: 14px;
}

.success .result-title i {
  color: var(--success-ink);
}

.error .result-title i {
  color: var(--danger-ink);
}

.result-details {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin-top: 8px;
}

.result-details p {
  margin: 0;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-secondary);
  word-break: break-all;
}

.error > p {
  margin: 8px 0 0;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.empty {
  font-size: 12px;
  color: var(--text-muted);
}

.java-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.java-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 10px;
  background: var(--bg-secondary);
  border-radius: var(--ctl-radius);
}

.java-item .version {
  font-family: var(--font-mono);
  font-size: 12px;
  font-weight: 500;
  flex-shrink: 0;
}

.java-item .path {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* Java 获取方式选择对话框 */
.java-choice-overlay {
  position: fixed;
  inset: 0;
  z-index: 1000;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(0, 0, 0, 0.45);
}

.java-choice-modal {
  width: 420px;
  max-width: 90vw;
  padding: 20px;
  background: var(--bg-primary);
  color: var(--text-primary);
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  box-shadow: var(--shadow-lg);
}

.java-choice-modal h3 {
  margin: 0 0 8px;
  font-size: 16px;
  font-weight: 600;
}

.java-choice-modal p {
  margin: 0 0 16px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.java-choice-actions {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.choice-btn {
  height: 36px;
  padding: 0 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.choice-btn:hover {
  background: var(--bg-tertiary);
}

.choice-btn.primary {
  background: var(--primary-dark);
  border-color: var(--primary-dark);
  color: #fff;
}

.choice-btn.primary:hover {
  background: #1d4ed8;
  border-color: #1d4ed8;
}

.choice-btn.cancel {
  background: transparent;
  border-color: transparent;
  color: var(--text-secondary);
}

.choice-btn.cancel:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}
</style>