<template>
  <div class="pcl-settings">
    <!-- ===== 启动 ===== -->
    <template v-if="tab === 'general'">
      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-play"></i>启动选项</h2>

        <div class="pcl-row">
          <span class="pcl-label">默认版本隔离</span>
          <select v-model="form.isolate" class="pcl-select" @change="saveIsolate">
            <option :value="true">隔离所有版本</option>
            <option :value="false">不隔离版本</option>
          </select>
        </div>

        <div class="pcl-row">
          <span class="pcl-label">启动时最小化</span>
          <select v-model="form.startMinimized" class="pcl-select" @change="saveStartMinimized">
            <option :value="false">否</option>
            <option :value="true">是</option>
          </select>
        </div>

        <div class="pcl-row">
          <span class="pcl-label">窗口大小</span>
          <select v-model="form.windowSize" class="pcl-select" @change="applyWindowSize">
            <option value="1280x720">默认</option>
            <option v-if="!sizeOptions.includes(form.windowSize)" :value="form.windowSize">
              {{ form.windowSize.replace('x', ' × ') }}
            </option>
            <option value="1600x900">1600 × 900</option>
            <option value="1920x1080">1920 × 1080</option>
          </select>
        </div>

        <div class="pcl-row">
          <span class="pcl-label">游戏 Java</span>
          <div class="pcl-java">
            <input v-model="form.javaPath" class="pcl-input" placeholder="自动选择适合的 Java" @change="saveJava" />
            <button type="button" class="pcl-mini-btn" :disabled="javaBusy" @click="autoFindJava">
              <i class="pi pi-search"></i>
              自动搜索
            </button>
            <button type="button" class="pcl-mini-btn" @click="importJava">
              <i class="pi pi-folder-open"></i>
              手动导入
            </button>
          </div>
        </div>
      </section>

      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-chart-line"></i>游戏内存</h2>
        <div class="pcl-radio-row">
          <label class="pcl-radio">
            <input v-model="form.memoryAuto" type="radio" :value="true" @change="onMemoryModeChange" />
            <span>自动配置</span>
          </label>
          <label class="pcl-radio">
            <input v-model="form.memoryAuto" type="radio" :value="false" @change="onMemoryModeChange" />
            <span>自定义</span>
          </label>
        </div>
        <div class="pcl-slider-row">
          <input
            v-model.number="form.memoryMax"
            type="range"
            class="pcl-slider"
            :min="memoryRange[0]"
            :max="memorySliderMax"
            step="512"
            :disabled="form.memoryAuto"
            @input="onMemoryInput"
            @change="saveMemory"
          />
          <span class="pcl-memory-value">{{ form.memoryMax }} MB</span>
        </div>
        <p class="pcl-hint">
          <template v-if="form.memoryAuto">
            按游戏版本自动分配（当前探测上限 {{ memorySliderMax }} MB，已分配 {{ currentAllocated }} MB）。
            切换选中版本时会自动重新计算。
          </template>
          <template v-else>
            手动指定堆上限；修改后立即写入全局 Java 配置，所有布局共用同一份内存设置。
          </template>
        </p>
      </section>
    </template>

    <!-- ===== 个性化 ===== -->
    <template v-else-if="tab === 'appearance'">
      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-palette"></i>主题</h2>
        <div class="pcl-segmented">
          <button
            v-for="option in themeOptions"
            :key="option.value"
            type="button"
            class="pcl-segment"
            :class="{ active: theme === option.value }"
            @click="chooseTheme(option.value)"
          >
            {{ option.label }}
          </button>
        </div>
      </section>

      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-window-maximize"></i>启动器布局</h2>
        <div class="pcl-layout-grid">
          <button
            v-for="option in UI_LAYOUT_OPTIONS"
            :key="option.value"
            type="button"
            class="pcl-layout-card"
            :class="{ active: uiLayout === option.value }"
            :disabled="switchingLayout"
            @click="chooseLayout(option.value)"
          >
            <span class="pcl-layout-shot">
              <LayoutSketch :mode="option.value" />
            </span>
            <span class="pcl-layout-name">
              {{ option.label }}
              <i v-if="uiLayout === option.value" class="pi pi-check"></i>
            </span>
            <span class="pcl-layout-detail">{{ option.detail }}</span>
          </button>
        </div>
        <p class="pcl-hint">切换后会立即重建界面外壳，选择结果会保存到配置文件，下次启动自动沿用。</p>
      </section>

      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-bolt"></i>界面切换动画</h2>
        <div class="pcl-segmented">
          <button
            v-for="option in transitionOptions"
            :key="option.value"
            type="button"
            class="pcl-segment"
            :class="{ active: transitionSpeed === option.value }"
            @click="setTransitionSpeed(option.value)"
          >
            {{ option.label }}
          </button>
        </div>
      </section>
    </template>

    <!-- ===== 其他 ===== -->
    <template v-else>
      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-shield"></i>账号安全</h2>
        <div class="pcl-row">
          <span class="pcl-label">登录有效期</span>
          <select v-model.number="form.sessionDays" class="pcl-select" @change="saveSessionDays">
            <option v-for="option in sessionDayOptions" :key="option.value" :value="option.value">
              {{ option.label }}
            </option>
          </select>
        </div>
        <p class="pcl-hint">
          超过该时间后正版与皮肤站账号需要重新登录一次，防止本机凭据被盗用；离线账号不受影响。
        </p>
        <div class="pcl-row">
          <span class="pcl-label">立即退出登录</span>
          <button type="button" class="pcl-mini-btn danger" :disabled="forcingRelogin" @click="forceReloginAll">
            <i class="pi pi-sign-out"></i>
            {{ forcingRelogin ? '正在退出…' : '全部退出登录' }}
          </button>
        </div>
      </section>

      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-info-circle"></i>启动器信息</h2>
        <div class="pcl-row">
          <span class="pcl-label">启动器版本</span>
          <span class="pcl-value">Zest To You v{{ appVersion }}</span>
        </div>
        <div class="pcl-row">
          <span class="pcl-label">当前布局</span>
          <span class="pcl-value">{{ currentLayoutLabel }}</span>
        </div>
      </section>

      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-refresh"></i>启动器更新</h2>
        <div class="pcl-tool-row">
          <span>当前版本</span>
          <span>Zest To You v{{ appVersion }}</span>
        </div>
        <div v-if="updateInfo" class="pcl-tool-row">
          <span>最新版本</span>
          <span>{{ updateInfo.has_update ? updateInfo.latest_version : '已是最新版本' }}</span>
        </div>
        <div v-if="updateInfo?.has_update && updateAssets.length" class="pcl-update-assets">
          <button
            v-for="asset in updateAssets"
            :key="asset.name"
            type="button"
            class="pcl-mini-btn"
            :disabled="downloadingUpdate === asset.name"
            @click="downloadUpdate(asset)"
          >
            <i :class="downloadingUpdate === asset.name ? 'pi pi-spin pi-spinner' : 'pi pi-download'"></i>
            下载 {{ asset.name }}
          </button>
        </div>
        <p v-if="updateDownloadedPath" class="pcl-hint">
          安装包已保存到：{{ updateDownloadedPath }}
        </p>
        <button type="button" class="pcl-mini-btn" :disabled="checkingUpdate" @click="checkUpdate">
          <i :class="checkingUpdate ? 'pi pi-spin pi-spinner' : 'pi pi-search'"></i>
          检查更新
        </button>
      </section>

      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-database"></i>数据管理</h2>
        <div class="pcl-data-actions">
          <button type="button" class="pcl-mini-btn" @click="exportSettings">
            <i class="pi pi-upload"></i>
            导出设置
          </button>
          <button type="button" class="pcl-mini-btn" @click="importSettings">
            <i class="pi pi-download"></i>
            导入设置
          </button>
          <button type="button" class="pcl-mini-btn danger" :disabled="resetting" @click="resetAll">
            <i class="pi pi-refresh"></i>
            恢复默认设置
          </button>
        </div>
      </section>
    </template>

    <Transition name="pcl-toast">
      <div v-if="toast" class="pcl-toast">
        <i class="pi pi-check"></i>
        {{ toast }}
      </div>
    </Transition>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { getCurrentWindow, LogicalSize } from '@tauri-apps/api/window'
import {
  checkLauncherUpdate,
  downloadLauncherUpdate,
  expireAccountSession,
  exportSettingsFile,
  getAppVersion,
  msaGetSavedAccounts,
  openFileDialog,
  readTextFile,
  saveFileDialog,
  scanJavaVersions,
  setAccountSessionDays,
  yggdrasilGetAccounts,
  type LauncherUpdateAsset,
  type LauncherUpdateInfo
} from '@/api'
import LayoutSketch from '@/components/LayoutSketch.vue'
import { useConfigStore } from '@/stores/config'
import { askConfirm } from '@/composables/useConfirm'
import { useTheme, type Theme } from '@/composables/useTheme'
import { usePageTransition, type PageTransitionSpeed } from '@/utils/pageTransition'
import { UI_LAYOUT_OPTIONS, setUiLayout, uiLayout, type UiLayoutMode } from '@/utils/uiLayout'

const route = useRoute()
const configStore = useConfigStore()
const { theme, setTheme } = useTheme()
const { speed: transitionSpeed, setSpeed: applyTransitionSpeed } = usePageTransition()

const tab = computed(() => String(route.query.tab || 'general'))

/** 自动内存用的物理内存上限（MB）: 探测不到时给一个保守值 */
const DETECTED_MEMORY_CAP = 8192

const form = reactive({
  isolate: true,
  startMinimized: false,
  windowSize: '1280x720',
  javaPath: '',
  memoryAuto: true,
  memoryMax: 4096,
  sessionDays: 7
})

const javaBusy = ref(false)
const resetting = ref(false)
const checkingUpdate = ref(false)
const switchingLayout = ref(false)
const forcingRelogin = ref(false)
const updateInfo = ref<LauncherUpdateInfo | null>(null)
/** 发现新版本时可供下载的安装包 */
const updateAssets = computed<LauncherUpdateAsset[]>(() => updateInfo.value?.assets ?? [])
const downloadingUpdate = ref('')
const updateDownloadedPath = ref('')
const appVersion = ref('')
const toast = ref('')
const sizeOptions = ['1280x720', '1600x900', '1920x1080']
let toastTimer: ReturnType<typeof setTimeout> | null = null

const memoryRange: [number, number] = [1024, 32768]
/** 滑块上限: 优先用后端探测到的物理内存, 否则用保守值, 夹在 2G~32G */
const memorySliderMax = computed(() => {
  const cap = (configStore.config?.ui as any)?.pclAutoMemoryCap
  const detected = typeof cap === 'number' && cap >= memoryRange[0] ? cap : DETECTED_MEMORY_CAP
  return Math.min(32768, Math.max(2048, detected))
})

const currentAllocated = computed(() => Number((configStore.config?.java as any)?.maxMemory ?? form.memoryMax))

const currentLayoutLabel = computed(
  () => UI_LAYOUT_OPTIONS.find((option) => option.value === uiLayout.value)?.label || '未知'
)

const themeOptions: { value: Theme; label: string }[] = [
  { value: 'light', label: '浅色' },
  { value: 'dark', label: '深色' },
  { value: 'system', label: '跟随系统' }
]

const transitionOptions: { value: PageTransitionSpeed; label: string }[] = [
  { value: 'off', label: '关闭' },
  { value: 'fast', label: '快速' },
  { value: 'normal', label: '标准' },
  { value: 'slow', label: '慢速' }
]

const sessionDayOptions = [
  { value: 7, label: '7 天' },
  { value: 14, label: '14 天' },
  { value: 30, label: '30 天' },
  { value: 90, label: '90 天' },
  { value: 0, label: '永不过期' }
]

function showToast(message: string) {
  toast.value = message
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = setTimeout(() => {
    toast.value = ''
    toastTimer = null
  }, 2200)
}

function chooseTheme(value: Theme) {
  void setTheme(value)
  showToast('主题已更新')
}

async function chooseLayout(value: UiLayoutMode) {
  if (uiLayout.value === value || switchingLayout.value) return
  switchingLayout.value = true
  try {
    const ok = await setUiLayout(value)
    showToast(ok ? `已切换到「${layoutLabel(value)}」布局` : '布局已切换，但未能写入配置')
  } finally {
    switchingLayout.value = false
  }
}

function layoutLabel(value: UiLayoutMode) {
  return UI_LAYOUT_OPTIONS.find((option) => option.value === value)?.label || value
}

function setTransitionSpeed(value: PageTransitionSpeed) {
  applyTransitionSpeed(value)
  showToast('动画速度已更新')
}

// ===== 逐项保存: 只写对应字段, 避免整体覆盖触发后端校验失败 =====
async function saveIsolate() {
  await patch('game', { defaultIsolateVersion: form.isolate }, '版本隔离已更新')
}

async function saveStartMinimized() {
  await patch('game', { startMinimized: form.startMinimized }, '启动时最小化已更新')
}

async function saveJava() {
  await patch(
    'java',
    { path: form.javaPath, autoDetect: !form.javaPath },
    form.javaPath ? '已指定 Java 路径' : '已改为自动选择 Java'
  )
}

async function saveWindowSize() {
  const [width, height] = form.windowSize.split('x').map(Number)
  if (!width || !height) return
  await patch('ui', { windowWidth: width, windowHeight: height }, '')
}

async function saveMemory() {
  const maxMemory = clamp(form.memoryMax, memoryRange[0], memorySliderMax.value)
  const minMemory = Math.min(Math.min(2048, maxMemory), Math.max(512, Math.floor(maxMemory / 2)))
  await patch(
    'java',
    { maxMemory, minMemory },
    form.memoryAuto ? '已按版本重新计算内存' : '内存上限已更新'
  )
}

/** 拖动时只更新本地数值, 松手（change）才落库, 避免滑一次写几十次配置 */
function onMemoryInput() {
  form.memoryMax = clamp(form.memoryMax, memoryRange[0], memorySliderMax.value)
}

async function onMemoryModeChange() {
  await patch(
    'ui',
    {
      pclMemoryAuto: form.memoryAuto,
      pclMemoryMode: form.memoryAuto ? 'auto' : 'custom',
      pclLastMemory: clamp(form.memoryMax, memoryRange[0], memoryRange[1])
    },
    form.memoryAuto ? '已开启自动配置内存' : '已切换为自定义内存'
  )
  if (form.memoryAuto) {
    // 后端已经按版本推导过一次, 这里把结果同步到滑块
    await configStore.loadConfig().catch(() => {})
    syncFormFromConfig()
  }
}

async function saveSessionDays() {
  try {
    const affected = await setAccountSessionDays(form.sessionDays)
    await configStore.loadConfig().catch(() => {})
    showToast(affected > 0 ? `有效期已更新，${affected} 个账号重新起算` : '登录有效期已更新')
  } catch (e) {
    console.error('保存登录有效期失败:', e)
    showToast('登录有效期保存失败')
  }
}

async function patch(section: 'game' | 'java' | 'ui', payload: Record<string, unknown>, successText: string) {
  try {
    await configStore.batchUpdateConfig({ [section]: payload })
    syncFormFromConfig()
    if (successText) showToast(successText)
  } catch (e) {
    console.error(`保存 PCL 设置(${section})失败:`, e)
    showToast((e as Error)?.message || '设置保存失败')
  }
}

async function applyWindowSize() {
  const [width, height] = form.windowSize.split('x').map(Number)
  if (!width || !height) return
  try {
    await getCurrentWindow().setSize(new LogicalSize(width, height))
  } catch {
    // 浏览器环境
  }
  await saveWindowSize()
}

async function autoFindJava() {
  if (javaBusy.value) return
  javaBusy.value = true
  try {
    const result = await scanJavaVersions()
    const java = result.recommended_java || result.found_javas[0]
    if (java) {
      form.javaPath = java.path
      await saveJava()
    } else {
      showToast('未找到可用的 Java')
    }
  } catch (e) {
    console.error('自动搜索 Java 失败:', e)
    showToast('自动搜索失败')
  } finally {
    javaBusy.value = false
  }
}

async function importJava() {
  const file = await openFileDialog('选择 Java 可执行文件', 'exe')
  if (!file) return
  form.javaPath = file
  await saveJava()
}

async function forceReloginAll() {
  const days = form.sessionDays
  const confirmed = await askConfirm({
    title: '全部退出登录',
    message: `所有正版与皮肤站账号会立即需要重新登录${
      days === 0 ? '（当前设置为永不过期，仍会强制退出一次）' : `（有效期按 ${days} 天重新计算）`
    }。离线账号不受影响。`,
    confirmText: '确认'
  })
  if (!confirmed) return
  forcingRelogin.value = true
  try {
    const [msAccounts, yggAccounts] = await Promise.all([
      msaGetSavedAccounts().catch(() => ({ accounts: [] })),
      yggdrasilGetAccounts().catch(() => ({ accounts: [] }))
    ])
    let count = 0
    for (const account of msAccounts.accounts || []) {
      await expireAccountSession('microsoft', account.uuid)
        .then(() => count++)
        .catch((e) => console.warn('使微软账号失效失败:', e))
    }
    for (const account of yggAccounts.accounts || []) {
      await expireAccountSession('yggdrasil', account.uuid, account.server_url)
        .then(() => count++)
        .catch((e) => console.warn('使皮肤站账号失效失败:', e))
    }
    showToast(count > 0 ? `已让 ${count} 个账号退出登录` : '当前没有需要退出的账号')
  } finally {
    forcingRelogin.value = false
  }
}

async function resetAll() {
  const confirmed = await askConfirm({
    title: '恢复默认设置',
    message: '所有配置会重置为出厂默认值（包含内存、Java、下载与界面设置），该操作不可撤销。',
    confirmText: '恢复默认',
    danger: true
  })
  if (!confirmed) return
  resetting.value = true
  try {
    await configStore.resetConfig()
    syncFormFromConfig()
    showToast('已恢复默认设置')
  } catch (e) {
    console.error('恢复默认设置失败:', e)
    showToast('恢复默认设置失败')
  } finally {
    resetting.value = false
  }
}

async function exportSettings() {
  try {
    const path = await saveFileDialog('导出设置', 'zty-settings.json', 'json')
    if (!path) return
    const content = JSON.stringify(
      {
        version: '1.0',
        exportedAt: new Date().toISOString(),
        layout: uiLayout.value,
        config: configStore.config
      },
      null,
      2
    )
    await exportSettingsFile(path, content)
    showToast('设置已导出')
  } catch (e) {
    console.error('导出设置失败:', e)
    showToast('导出失败')
  }
}

async function importSettings() {
  const path = await openFileDialog('选择设置文件', 'json')
  if (!path) return
  try {
    const text = await readTextFile(path)
    const data = JSON.parse(text)
    // 兼容两种格式: { version, exportedAt, layout, config } 与直接存 config 对象
    const config = data?.config ?? data
    if (!config || typeof config !== 'object') {
      throw new Error('文件内容不是有效的设置对象')
    }
    // 只提交文件里真实存在的模块: batchUpdateConfig 用 `if (updates.x)` 判断,
    // 传 undefined 等于跳过, 但如果传空对象会把该模块整体覆盖为空, 所以要挑出来。
    const updates: Record<string, unknown> = {}
    let modules = 0
    for (const key of ['game', 'java', 'download', 'ui', 'skin'] as const) {
      const section = config[key]
      if (section && typeof section === 'object' && Object.keys(section).length > 0) {
        updates[key] = section
        modules += 1
      }
    }
    if (modules === 0) {
      throw new Error('文件里没有任何可导入的配置项')
    }
    await configStore.batchUpdateConfig(updates)
    if (data?.layout === 'axolotl' || data?.layout === 'zty' || data?.layout === 'pcl') {
      await setUiLayout(data.layout)
    }
    syncFormFromConfig()
    showToast(`设置已导入（${modules} 个模块）`)
  } catch (e) {
    console.error('导入设置失败:', e)
    const reason = e instanceof Error ? e.message : ''
    showToast(reason ? `导入失败：${reason}` : '导入失败，请检查文件格式')
  }
}

async function checkUpdate() {
  if (checkingUpdate.value) return
  checkingUpdate.value = true
  updateDownloadedPath.value = ''
  try {
    updateInfo.value = await checkLauncherUpdate()
    if (!updateInfo.value.configured) {
      showToast('尚未配置更新源')
    } else if (updateInfo.value.has_update) {
      showToast(`发现新版本 ${updateInfo.value.latest_version}`)
    } else {
      showToast('已是最新版本')
    }
  } catch (e) {
    // 检查失败时清空旧结果, 否则界面上会残留上一次的"最新版本"造成误导
    updateInfo.value = null
    showToast('检查更新失败')
  } finally {
    checkingUpdate.value = false
  }
}

/** 下载更新安装包到 downloads 目录，下载完把保存路径显示出来 */
async function downloadUpdate(asset: LauncherUpdateAsset) {
  if (downloadingUpdate.value) return
  downloadingUpdate.value = asset.name
  try {
    updateDownloadedPath.value = await downloadLauncherUpdate(asset.url, asset.name, asset.digest ?? null, asset.size ?? null)
    showToast('更新安装包已下载')
  } catch (e) {
    console.error('下载更新失败:', e)
    showToast('下载更新失败')
  } finally {
    downloadingUpdate.value = ''
  }
}

function clamp(value: number, min: number, max: number) {
  if (!Number.isFinite(value)) return min
  return Math.min(max, Math.max(min, Math.round(value)))
}

/** 把 store 里的配置回填到表单（保存成功后统一调用, 保证显示的是后端真实值） */
function syncFormFromConfig() {
  const config = configStore.config
  if (!config) return
  const ui = config.ui || {}
  const game = config.game || {}
  const java = config.java || {}

  form.isolate = config.download?.defaultIsolateVersion ?? true
  form.startMinimized = game.startMinimized === true
  form.javaPath = java.path || ''
  form.memoryAuto = ui.pclMemoryAuto !== false
  form.memoryMax = clamp(
    Number(java.maxMemory ?? ui.pclLastMemory ?? 4096),
    memoryRange[0],
    memoryRange[1]
  )
  form.sessionDays = ui.accountSessionDays ?? 7
  const width = ui.windowWidth ?? 1280
  const height = ui.windowHeight ?? 720
  form.windowSize = `${width}x${height}`

  // 启动时最小化有"窗口初始化阶段就要生效"的要求, 额外存一份本地标记
  try {
    localStorage.setItem('zty-start-minimized', form.startMinimized ? '1' : '0')
  } catch {
    // 忽略隐私模式存储失败
  }
}

async function load() {
  await configStore.loadConfig().catch(() => {})
  syncFormFromConfig()
}

watch(
  () => configStore.config?.ui?.accountSessionDays,
  (value) => {
    if (typeof value === 'number') form.sessionDays = value
  }
)

onMounted(async () => {
  await load()
  getAppVersion()
    .then((version) => (appVersion.value = version))
    .catch(() => {})
})
</script>

<style scoped>
.pcl-settings {
  display: flex;
  flex-direction: column;
  gap: 10px;
  max-width: 760px;
}

.pcl-card {
  padding: 16px 18px;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-card-title {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0 0 12px;
  font-size: 14px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-card-title i {
  color: #1370f3;
}

.pcl-row {
  display: flex;
  align-items: center;
  gap: 12px;
  min-height: 34px;
  margin-bottom: 8px;
}

.pcl-row:last-child {
  margin-bottom: 0;
}

.pcl-label {
  width: 108px;
  flex-shrink: 0;
  font-size: 13px;
  color: #404040;
}

.pcl-select,
.pcl-input {
  flex: 1;
  min-width: 0;
  height: 32px;
  padding: 0 10px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #343d4a;
  font-family: inherit;
  font-size: 12.5px;
  outline: none;
}

.pcl-select:focus,
.pcl-input:focus {
  border-color: #4890f5;
}

.pcl-input::placeholder {
  color: #a6a6a6;
}

.pcl-java {
  display: flex;
  flex: 1;
  align-items: center;
  gap: 8px;
  min-width: 0;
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
  white-space: nowrap;
  cursor: pointer;
}

.pcl-mini-btn:hover:not(:disabled) {
  background: #f3f8ff;
  border-color: #4890f5;
}

.pcl-mini-btn:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.pcl-radio-row {
  display: flex;
  align-items: center;
  gap: 20px;
  margin-bottom: 12px;
}

.pcl-radio {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  color: #404040;
  cursor: pointer;
}

.pcl-radio input {
  accent-color: #1370f3;
}

.pcl-slider-row {
  display: flex;
  align-items: center;
  gap: 12px;
}

.pcl-slider {
  flex: 1;
  accent-color: #4890f5;
}

.pcl-memory-value {
  width: 82px;
  text-align: right;
  font-size: 12.5px;
  color: #1370f3;
}

.pcl-hint {
  margin: 10px 0 0;
  font-size: 11.5px;
  line-height: 1.6;
  color: #8c8c8c;
}

.pcl-segmented {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.pcl-segment {
  height: 30px;
  padding: 0 14px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #404040;
  font-family: inherit;
  font-size: 12.5px;
  cursor: pointer;
}

.pcl-segment:hover {
  background: #f3f8ff;
}

.pcl-segment.active {
  border-color: #4890f5;
  background: #1370f3;
  color: #fff;
}

/* ===== 布局选择卡片 ===== */
.pcl-layout-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
}

.pcl-layout-card {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 8px;
  border: 2px solid #e3eefb;
  border-radius: 4px;
  background: #fff;
  color: inherit;
  font-family: inherit;
  text-align: left;
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.pcl-layout-card:hover:not(:disabled) {
  border-color: #a7cbf7;
}

.pcl-layout-card.active {
  border-color: #1370f3;
  background: #f3f8ff;
}

.pcl-layout-card:disabled {
  cursor: progress;
}

.pcl-layout-shot {
  display: block;
  overflow: hidden;
  border-radius: 3px;
}

.pcl-layout-name {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 12.5px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-layout-name i {
  font-size: 11px;
  color: #1370f3;
}

.pcl-layout-detail {
  font-size: 11px;
  line-height: 1.5;
  color: #8c8c8c;
}

.pcl-value {
  font-size: 12.5px;
  color: #8c8c8c;
}

.pcl-tool-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 6px 0;
  font-size: 12.5px;
  color: #404040;
}

.pcl-tool-row span:last-child {
  color: #8c8c8c;
}

.pcl-mini-btn.danger {
  color: #e81123;
  border-color: #f3c2c2;
}

.pcl-data-actions {
  display: flex;
  gap: 8px;
}

.pcl-update-assets {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin: 4px 0 8px;
}

.pcl-toast {
  position: fixed;
  right: 22px;
  bottom: 22px;
  z-index: 50;
  display: flex;
  align-items: center;
  gap: 7px;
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

@media (max-width: 1100px) {
  .pcl-layout-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>
