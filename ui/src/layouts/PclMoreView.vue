<template>
  <div class="pcl-more">
    <!-- ===== 帮助 ===== -->
    <template v-if="topic === 'help'">
      <div class="pcl-search">
        <i class="pi pi-search"></i>
        <input v-model="keyword" type="text" placeholder="搜索帮助" />
      </div>

      <section class="pcl-card">
        <button type="button" class="pcl-card-head" @click="guideOpen = !guideOpen">
          <span>指南</span>
          <i :class="guideOpen ? 'pi pi-angle-up' : 'pi pi-angle-down'"></i>
        </button>
        <div v-if="guideOpen" class="pcl-guide-list">
          <button
            v-for="guide in filteredGuides"
            :key="guide.title"
            type="button"
            class="pcl-guide-item"
            @click="router.push(guide.path)"
          >
            <span class="pcl-guide-icon grass"></span>
            <span class="pcl-guide-text">
              <strong>{{ guide.title }}</strong>
              <small>{{ guide.desc }}</small>
            </span>
          </button>
        </div>
      </section>

      <section v-for="group in groups" :key="group.label" class="pcl-card">
        <button type="button" class="pcl-card-head" @click="toggleGroup(group.label)">
          <span>{{ group.label }}</span>
          <i :class="isOpen(group.label) ? 'pi pi-angle-up' : 'pi pi-angle-down'"></i>
        </button>
        <div v-if="isOpen(group.label)" class="pcl-link-list">
          <button
            v-for="item in group.items"
            :key="item.label"
            type="button"
            class="pcl-link-item"
            @click="router.push(item.path)"
          >
            <i :class="item.icon"></i>
            <span>{{ item.label }}</span>
          </button>
        </div>
      </section>
    </template>

    <!-- ===== 关于与鸣谢 ===== -->
    <template v-else-if="topic === 'about'">
      <div class="pcl-segmented pcl-about-tabs">
        <button
          type="button"
          class="pcl-segment"
          :class="{ active: aboutTab === 'about' }"
          @click="aboutTab = 'about'"
        >
          <i class="pi pi-info-circle"></i>
          关于
        </button>
        <button
          type="button"
          class="pcl-segment"
          :class="{ active: aboutTab === 'thanks' }"
          @click="aboutTab = 'thanks'"
        >
          <i class="pi pi-heart"></i>
          鸣谢
        </button>
      </div>

      <template v-if="aboutTab === 'about'">
        <section class="pcl-card pcl-about-hero">
          <img src="/logo.png" alt="Zest To You" class="pcl-about-logo" />
          <div>
            <h2>Zest To You</h2>
            <p>现代化 Minecraft 启动器</p>
            <span class="pcl-version-badge"><i class="pi pi-tag"></i> v{{ appVersion }}</span>
          </div>
        </section>

        <section class="pcl-card">
          <h2 class="pcl-card-title"><i class="pi pi-star"></i>功能特性</h2>
          <div class="pcl-feature-grid">
            <div v-for="feature in features" :key="feature.name" class="pcl-feature">
              <i :class="feature.icon"></i>
              <span>
                <strong>{{ feature.name }}</strong>
                <small>{{ feature.desc }}</small>
              </span>
            </div>
          </div>
        </section>

        <section class="pcl-card">
          <h2 class="pcl-card-title"><i class="pi pi-code"></i>技术栈</h2>
          <div class="pcl-tech-list">
            <div v-for="tech in techStack" :key="tech.name" class="pcl-tool-row">
              <span>{{ tech.name }}</span><span>{{ tech.desc }}</span>
            </div>
          </div>
        </section>

        <section class="pcl-card">
          <h2 class="pcl-card-title"><i class="pi pi-envelope"></i>反馈与建议</h2>
          <p class="pcl-note">
            遇到 Bug、想提功能建议，或想反馈使用体验，欢迎发邮件给我。附上日志文件能更快定位问题。
          </p>
          <div class="pcl-about-actions">
            <span class="pcl-mail">{{ feedbackEmail }}</span>
            <button type="button" class="pcl-mini-btn" @click="copyEmail">
              <i :class="copied ? 'pi pi-check' : 'pi pi-copy'"></i>
              {{ copied ? '已复制' : '复制邮箱' }}
            </button>
            <button type="button" class="pcl-mini-btn" @click="sendMail">
              <i class="pi pi-send"></i>
              发送邮件
            </button>
          </div>
        </section>

        <section class="pcl-card">
          <h2 class="pcl-card-title"><i class="pi pi-heart"></i>支持开发者</h2>
          <p class="pcl-note">
            Zest To You 是免费开源的启动器，开发与维护都需要投入大量时间与精力。如果你觉得它对你有帮助，
            欢迎前往爱发电赞助我一杯咖啡。
          </p>
          <button type="button" class="pcl-mini-btn primary" @click="openSponsor">
            <i class="pi pi-heart-fill"></i>
            前往爱发电赞助
          </button>
        </section>

        <section class="pcl-card">
          <h2 class="pcl-card-title"><i class="pi pi-info-circle"></i>版权信息</h2>
          <p class="pcl-note">Zest To You 是一款开源的 Minecraft 启动器。</p>
          <p class="pcl-note">
            Minecraft 是 Mojang Studios 的商标。本启动器不隶属于 Mojang Studios 或 Microsoft。
          </p>
          <p class="pcl-note">© {{ currentYear }} Zest To You. 保留所有权利。</p>
        </section>
      </template>

      <template v-else>
        <section class="pcl-card">
          <h2 class="pcl-card-title"><i class="pi pi-users"></i>开发者</h2>
          <div v-if="developers.length" class="pcl-person-grid">
            <div v-for="(dev, index) in developers" :key="index" class="pcl-person">
              <span class="pcl-person-avatar">
                <img v-if="dev.avatar" :src="dev.avatar" :alt="dev.name" />
                <span v-else>{{ getInitials(dev.name) }}</span>
              </span>
              <div class="pcl-person-info">
                <strong>{{ dev.name }}</strong>
                <small>{{ dev.role }}</small>
                <p v-if="dev.description">{{ dev.description }}</p>
              </div>
            </div>
          </div>
          <p v-else class="pcl-note">暂无开发者信息</p>
        </section>

        <section class="pcl-card">
          <h2 class="pcl-card-title"><i class="pi pi-heart"></i>特别鸣谢</h2>
          <div v-if="specialThanks.length" class="pcl-person-grid">
            <div v-for="(entry, index) in specialThanks" :key="index" class="pcl-person">
              <span class="pcl-person-avatar">
                <img v-if="entry.avatar" :src="entry.avatar" :alt="entry.name" />
                <i v-else class="pi pi-star"></i>
              </span>
              <div class="pcl-person-info">
                <strong>{{ entry.name }}</strong>
                <small>{{ entry.reason }}</small>
                <p v-if="entry.description">{{ entry.description }}</p>
              </div>
            </div>
          </div>
          <p v-else class="pcl-note">暂无特别鸣谢</p>
        </section>

        <section class="pcl-card">
          <h2 class="pcl-card-title"><i class="pi pi-dollar"></i>赞助者</h2>
          <div v-if="sponsors.length" class="pcl-sponsor-list">
            <div class="pcl-tool-row pcl-sponsor-head">
              <span>赞助者姓名</span><span>赞助时间</span>
            </div>
            <div v-for="(sponsor, index) in sponsors" :key="index" class="pcl-tool-row">
              <span>{{ sponsor.name }}</span><span>{{ formatDate(sponsor.date) }}</span>
            </div>
          </div>
          <p v-else class="pcl-note">暂无赞助者</p>
        </section>
      </template>
    </template>

    <!-- ===== 百宝箱 ===== -->
    <template v-else-if="topic === 'toolbox'">
      <section class="pcl-card">
        <h2 class="pcl-card-title">百宝箱</h2>
        <div class="pcl-tool-list">
          <button
            v-for="tool in tools"
            :key="tool.name"
            type="button"
            class="pcl-tool"
            @click="openTool(tool.name)"
          >
            <i :class="tool.icon"></i>
            <span class="pcl-tool-text">
              <strong>{{ tool.name }}</strong>
              <small>{{ tool.desc }}</small>
            </span>
            <i class="pi pi-angle-right pcl-tool-arrow"></i>
          </button>
        </div>
      </section>
    </template>

    <!-- ===== 运行日志 ===== -->
    <template v-else-if="topic === 'logs'">
      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-list"></i>运行日志</h2>
        <div class="pcl-row">
          <span class="pcl-label">日志文件</span>
          <select v-model="selectedLog" class="pcl-select" @change="loadLog">
            <option value="__recent__">最近日志</option>
            <option v-for="file in logFiles" :key="file" :value="file">{{ shortName(file) }}</option>
          </select>
          <button type="button" class="pcl-mini-btn" @click="loadLog">
            <i class="pi pi-refresh"></i>
            刷新
          </button>
        </div>
        <pre class="pcl-log-view"><code>{{ logLines.join('\n') || '暂无日志' }}</code></pre>
      </section>
    </template>

    <!-- ===== 截图 ===== -->
    <template v-else-if="topic === 'screenshots'">
      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-image"></i>截图</h2>
        <div v-if="screenshots.length" class="pcl-shot-grid">
          <button
            v-for="shot in screenshots"
            :key="shot.path"
            type="button"
            class="pcl-shot"
            @click="openShot(shot.path)"
          >
            <img v-if="thumbs[shot.path]" :src="thumbs[shot.path]" alt="" />
            <span>{{ shot.name }}</span>
          </button>
        </div>
        <p v-else class="pcl-empty">还没有截图</p>
      </section>
    </template>

    <!-- ===== 世界 ===== -->
    <template v-else-if="topic === 'worlds'">
      <section class="pcl-card">
        <h2 class="pcl-card-title"><i class="pi pi-globe"></i>世界</h2>
        <div v-if="worlds.length" class="pcl-list">
          <div v-for="world in worlds" :key="world.id" class="pcl-list-row">
            <span class="pcl-list-text">
              <strong>{{ world.name }}</strong>
              <small>{{ world.file_name }} · {{ formatSize(world.size) }}</small>
            </span>
            <button type="button" class="pcl-mini-btn" @click="activateWorld(world)">
              <i class="pi pi-check"></i>
              设为当前
            </button>
            <button type="button" class="pcl-mini-btn danger" @click="removeWorld(world)">
              <i class="pi pi-trash"></i>
              删除
            </button>
          </div>
        </div>
        <p v-else class="pcl-empty">还没有导入世界</p>
      </section>
    </template>

    <!-- ===== Mod 管理 ===== -->
    <template v-else>
      <PclModsPanel />
    </template>

    <!-- 百宝箱弹窗 -->
    <div v-if="activeTool" class="pcl-tool-mask" @click.self="activeTool = null">
      <div class="pcl-tool-modal">
        <div class="pcl-tool-modal-head">
          <h3><i :class="activeToolIcon"></i>{{ activeTool }}</h3>
          <button type="button" title="关闭" @click="activeTool = null">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="pcl-tool-modal-body">
          <template v-if="activeTool === '今日人品'">
            <div class="pcl-luck">
              <span class="pcl-luck-score">{{ luckValue ?? '--' }}</span>
              <span class="pcl-luck-unit">/ 100</span>
            </div>
            <p class="pcl-note">{{ luckHint }}</p>
            <button
              v-if="luckValue === null"
              type="button"
              class="pcl-mini-btn"
              :disabled="luckRolling"
              @click="rollLuck"
            >
              <i class="pi pi-star"></i>
              测一测
            </button>
          </template>

          <template v-else-if="activeTool === '内存优化'">
            <div class="pcl-tool-row"><span>当前状态</span><span>{{ memText }}</span></div>
            <button
              type="button"
              class="pcl-mini-btn"
              :disabled="memOptimizing"
              @click="runOptimizeMemory"
            >
              <i :class="memOptimizing ? 'pi pi-spin pi-spinner' : 'pi pi-refresh'"></i>
              释放内存
            </button>
          </template>

          <template v-else-if="activeTool === '服务器与联机'">
            <!-- 联机状态: 空闲时显示操作表单, 已连接时显示房间信息 -->
            <div class="pcl-np-status">
              <span class="pcl-np-phase">{{ netplay.phaseLabel }}</span>
              <span v-if="netplay.isActive && netplay.roomCode" class="pcl-np-code">
                房间码 {{ netplay.roomCode }}
              </span>
            </div>

            <template v-if="!netplay.isActive">
              <div class="pcl-np-form">
                <label class="pcl-np-field">
                  <span>房间码</span>
                  <input
                    v-model="netplay.roomCode"
                    type="text"
                    placeholder="加入时填写房主给的房间码"
                  />
                </label>
                <label class="pcl-np-field">
                  <span>游戏端口</span>
                  <input v-model.number="netplay.minecraftPort" type="number" min="1" max="65535" />
                </label>
              </div>
              <div class="pcl-np-actions">
                <button
                  type="button"
                  class="pcl-mini-btn"
                  :disabled="netplay.isLoading"
                  @click="createNetplayRoom"
                >
                  <i :class="netplay.isLoading ? 'pi pi-spin pi-spinner' : 'pi pi-plus'"></i>
                  创建房间
                </button>
                <button
                  type="button"
                  class="pcl-mini-btn"
                  :disabled="netplay.isLoading || !netplay.roomCode.trim()"
                  @click="joinNetplayRoom"
                >
                  <i class="pi pi-sign-in"></i>
                  加入房间
                </button>
              </div>
            </template>
            <div v-else class="pcl-np-actions">
              <button type="button" class="pcl-mini-btn" @click="disconnectNetplay">
                <i class="pi pi-sign-out"></i>
                断开联机
              </button>
            </div>

            <p v-if="netplay.isHost && !netplay.gamePortReady" class="pcl-np-hint">
              游戏端口 {{ netplay.status?.minecraft_port || netplay.minecraftPort }} 尚未监听，请先在游戏中对局域网开放。
            </p>
            <p v-else-if="netplay.isGuest && netplay.isActive" class="pcl-np-hint">
              请在 Minecraft 中连接 127.0.0.1:{{ netplay.status?.local_tunnel_port || netplay.localPort || 25566 }}
            </p>

            <p v-if="netplay.error || npMessage" class="pcl-np-error">
              {{ netplay.error || npMessage }}
            </p>

            <!-- 服务器列表 -->
            <h3 class="pcl-tool-subtitle">服务器列表</h3>
            <div v-if="servers.length" class="pcl-tool-list">
              <div v-for="server in servers" :key="server.ip" class="pcl-tool-row">
                <span>{{ server.name }}</span><span>{{ server.ip }}</span>
              </div>
            </div>
            <p v-else class="pcl-note">还没有添加服务器。</p>

            <!-- 信令服务端: 自建信令时才需要, 普通用户可忽略 -->
            <h3 class="pcl-tool-subtitle">信令服务端</h3>
            <div class="pcl-np-actions">
              <button
                v-if="!netplay.serverRunning"
                type="button"
                class="pcl-mini-btn"
                :disabled="netplay.isLoading"
                @click="startNetplayServer"
              >
                <i class="pi pi-server"></i>
                启动服务端
              </button>
              <button v-else type="button" class="pcl-mini-btn" @click="stopNetplayServer">
                <i class="pi pi-stop-circle"></i>
                停止服务端
              </button>
              <span class="pcl-np-hint">
                {{ netplay.serverRunning ? `运行中 · 端口 ${netplay.serverStatus.port}` : '未启动' }}
              </span>
            </div>
          </template>

          <template v-else>
            <div class="pcl-tool-row"><span>当前账号</span><span>{{ accountName }}</span></div>
            <div class="pcl-tool-row"><span>已安装版本</span><span>{{ installedCount }} 个</span></div>
            <!-- 纯展示没有出路, 给出真实的管理入口 -->
            <div class="pcl-np-actions">
              <button type="button" class="pcl-mini-btn" @click="goManage('accounts')">
                <i class="pi pi-user"></i>
                账号管理
              </button>
              <button type="button" class="pcl-mini-btn" @click="goManage('versions')">
                <i class="pi pi-box"></i>
                版本管理
              </button>
            </div>
          </template>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  deleteWorld,
  getAppVersion,
  getAllWorlds,
  getLogFilesCommand,
  getScreenshotThumbnail,
  listScreenshots,
  listServers,
  openScreenshot,
  optimizeMemory,
  readRecentLogsCommand,
  readSpecificLogFileCommand,
  setActiveWorld,
  type ScreenshotEntry,
  type WorldInfo
} from '@/api'
import { askConfirm } from '@/composables/useConfirm'
import PclModsPanel from './PclModsPanel.vue'
import { useConfigStore } from '@/stores/config'
import { useAccountStore } from '@/stores/account'
import { useVersionStore } from '@/stores/version'
import { useNetplayStore } from '@/stores/netplay'
import { developers } from '@/data/about/developers'
import { specialThanks } from '@/data/about/specialThanks'
import { sponsors } from '@/data/about/sponsors'

const router = useRouter()
const route = useRoute()
const configStore = useConfigStore()
const accountStore = useAccountStore()
const versionStore = useVersionStore()
const netplay = useNetplayStore()

const topic = computed(() => String(route.query.topic || 'help'))
const keyword = ref('')
const guideOpen = ref(true)
const openGroups = ref<string[]>([])
const appVersion = ref('')
const activeTool = ref<string | null>(null)
const servers = ref<{ name: string; ip: string }[]>([])
/** 联机工具的操作反馈, 用完即弃 */
const npMessage = ref('')

// ===== 关于与鸣谢: 与启动器原版内容一致 =====
const aboutTab = ref<'about' | 'thanks'>('about')
const copied = ref(false)
const currentYear = new Date().getFullYear()
const feedbackEmail = 'zty0216mc@outlook.com'
const sponsorUrl = 'https://afdian.com/a/z-t-y'

const features = [
  { name: '版本管理', desc: '支持原版、Forge、Fabric、NeoForge', icon: 'pi pi-box' },
  { name: '模组管理', desc: '集成 Modrinth 模组平台', icon: 'pi pi-th-large' },
  { name: '联机功能', desc: 'P2P 联机与中继服务器支持', icon: 'pi pi-link' },
  { name: '账号管理', desc: '支持微软正版与离线登录', icon: 'pi pi-user' },
  { name: '高速下载', desc: '多线程下载与多源加速', icon: 'pi pi-download' },
  { name: 'Java 管理', desc: '自动检测与一键安装', icon: 'pi pi-code' }
]

const techStack = [
  { name: 'Tauri 2.0', desc: '桌面应用框架' },
  { name: 'Rust', desc: '后端核心语言' },
  { name: 'Vue 3', desc: '前端 UI 框架' },
  { name: 'TypeScript', desc: '前端类型安全' },
  { name: 'SQLite', desc: '本地数据存储' },
  { name: 'Tailwind CSS', desc: '样式工具框架' }
]

function getInitials(name: string) {
  const parts = name.trim().split(/\s+/)
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase()
  return (parts[0][0] + parts[1][0]).toUpperCase()
}

function formatDate(date: string) {
  if (!date) return ''
  const parsed = new Date(date)
  if (Number.isNaN(parsed.getTime())) return date
  return parsed.toLocaleDateString('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit'
  })
}

async function copyEmail() {
  try {
    await navigator.clipboard.writeText(feedbackEmail)
    copied.value = true
    window.setTimeout(() => (copied.value = false), 1600)
  } catch {
    // 忽略复制失败
  }
}

function sendMail() {
  window.open(`mailto:${feedbackEmail}`, '_blank')
}

function openSponsor() {
  window.open(sponsorUrl, '_blank')
}

// 运行日志
const logFiles = ref<string[]>([])
const selectedLog = ref('__recent__')
const logLines = ref<string[]>([])

// 截图
const screenshots = ref<ScreenshotEntry[]>([])
const thumbs = ref<Record<string, string>>({})

// 世界
const worlds = ref<WorldInfo[]>([])

function shortName(path: string) {
  const parts = path.split(/[\\/]/)
  return parts[parts.length - 1] || path
}

function formatSize(size: number) {
  if (size >= 1024 * 1024 * 1024) return `${(size / 1024 / 1024 / 1024).toFixed(1)} GB`
  if (size >= 1024 * 1024) return `${(size / 1024 / 1024).toFixed(1)} MB`
  if (size >= 1024) return `${(size / 1024).toFixed(1)} KB`
  return `${size} B`
}

async function loadLog() {
  try {
    logFiles.value = await getLogFilesCommand()
    if (selectedLog.value === '__recent__') {
      logLines.value = await readRecentLogsCommand(500)
    } else {
      logLines.value = await readSpecificLogFileCommand(selectedLog.value, 500)
    }
  } catch (e) {
    console.warn('读取日志失败:', e)
    logLines.value = ['当前环境无法读取运行日志']
  }
}

async function loadScreenshots() {
  try {
    screenshots.value = await listScreenshots()
    const next: Record<string, string> = {}
    for (const shot of screenshots.value.slice(0, 24)) {
      try {
        next[shot.path] = await getScreenshotThumbnail(shot.path, 260)
      } catch {
        // 缩略图失败时显示占位
      }
    }
    thumbs.value = next
  } catch (e) {
    console.warn('读取截图失败:', e)
  }
}

function openShot(path: string) {
  openScreenshot(path).catch(() => {})
}

async function loadWorlds() {
  try {
    worlds.value = await getAllWorlds()
  } catch (e) {
    console.warn('读取世界失败:', e)
  }
}

async function activateWorld(world: WorldInfo) {
  try {
    await setActiveWorld(world.id)
    await loadWorlds()
  } catch (e) {
    console.warn('设置当前世界失败:', e)
  }
}

async function removeWorld(world: WorldInfo) {
  const confirmed = await askConfirm({
    title: `删除世界「${world.name}」`,
    message: '世界存档会从磁盘删除，此操作不可恢复。',
    confirmText: '删除世界',
    danger: true
  })
  if (!confirmed) return
  try {
    await deleteWorld(world.id)
    await loadWorlds()
  } catch (e) {
    console.warn('删除世界失败:', e)
  }
}

function loadTopic(topicName: string) {
  if (topicName === 'logs') void loadLog()
  else if (topicName === 'screenshots') void loadScreenshots()
  else if (topicName === 'worlds') void loadWorlds()
  // topic === 'mods' 时由 PclModsPanel 自己加载数据
}

watch(topic, loadTopic, { immediate: true })

/**
 * 支持从其它页面直接打开某个百宝箱工具, 例如左栏「联机」分组指向
 * /help?topic=toolbox&tool=服务器与联机, 这样联机功能有了真正的入口,
 * 而不是只能从百宝箱里翻出来。
 */
watch(
  () => route.query.tool,
  (name) => {
    if (typeof name === 'string' && name) openTool(name)
  },
  { immediate: true }
)

const activeToolIcon = computed(
  () => tools.find((tool) => tool.name === activeTool.value)?.icon || 'pi pi-briefcase'
)

// ===== 今日人品: 与工具箱同一份存储, 一天只能测一次 =====
const LUCK_STORAGE_KEY = 'zty-toolbox-daily-luck'
const luckValue = ref<number | null>(null)
const luckRolling = ref(false)

function todayKey() {
  const d = new Date()
  return `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`
}

function luckTier(value: number) {
  if (value < 20) return '大凶'
  if (value < 40) return '凶'
  if (value < 60) return '平'
  if (value < 80) return '吉'
  if (value < 95) return '大吉'
  return '欧皇'
}

const luckHint = computed(() => {
  if (luckRolling.value) return '测算中…'
  if (luckValue.value === null) return '点一下，测今日运势'
  return `今日人品 ${luckValue.value} · ${luckTier(luckValue.value)}`
})

function loadLuck() {
  try {
    const raw = localStorage.getItem(LUCK_STORAGE_KEY)
    if (!raw) return
    const saved = JSON.parse(raw) as { date: string; value: number }
    if (saved.date === todayKey() && typeof saved.value === 'number') {
      luckValue.value = saved.value
    }
  } catch {
    // 忽略存储失败
  }
}

function rollLuck() {
  if (luckRolling.value || luckValue.value !== null) return
  luckRolling.value = true
  const timer = window.setInterval(() => {
    luckValue.value = Math.floor(Math.random() * 101)
  }, 80)
  window.setTimeout(() => {
    window.clearInterval(timer)
    const final = Math.floor(Math.random() * 101)
    luckValue.value = final
    luckRolling.value = false
    try {
      localStorage.setItem(LUCK_STORAGE_KEY, JSON.stringify({ date: todayKey(), value: final }))
    } catch {
      // 忽略存储失败
    }
  }, 800)
}

// ===== 内存优化: 调用后端真实收缩工作集 =====
const memOptimizing = ref(false)
const memDetail = ref('')

const memText = computed(() => {
  if (memOptimizing.value) return '正在释放…'
  return memDetail.value || '点击释放运行内存'
})

async function runOptimizeMemory() {
  if (memOptimizing.value) return
  memOptimizing.value = true
  memDetail.value = ''
  try {
    const result = await optimizeMemory()
    memDetail.value = `已释放 ${result.freed_mb} MB · ${result.before_mb} → ${result.after_mb} MB`
  } catch (e) {
    memDetail.value = `优化失败：${(e as Error)?.message || e}`
  } finally {
    memOptimizing.value = false
  }
}

const accountName = computed(
  () =>
    accountStore.selectedAccount?.username ||
    accountStore.activeAccount?.username ||
    accountStore.accounts[0]?.username ||
    '未登录'
)
const installedCount = computed(
  () => versionStore.versions.filter((version) => version.installed && !version.dependency_only).length
)

function isOpen(label: string) {
  return openGroups.value.includes(label)
}

function toggleGroup(label: string) {
  openGroups.value = isOpen(label)
    ? openGroups.value.filter((item) => item !== label)
    : [...openGroups.value, label]
}

const guides = [
  { title: 'Minecraft 新手指南', desc: '针对 Minecraft 新玩家的入门教程', path: '/versions?type=game' },
  { title: '整合包制作指南', desc: '介绍对整合包制作可能有用的 PCL 相关功能', path: '/versions?type=modpack' },
  { title: '资源安装指南', desc: '介绍如何安装下载到的各种游戏资源，例如 Mod、存档、纹理包（材质包）、光影等', path: '/versions?type=mod' }
]

const filteredGuides = computed(() => {
  const key = keyword.value.trim().toLowerCase()
  if (!key) return guides
  return guides.filter(
    (guide) =>
      guide.title.toLowerCase().includes(key) || guide.desc.toLowerCase().includes(key)
  )
})

const groups = [
  {
    label: 'Minecraft',
    items: [
      { label: '游戏下载', icon: 'pi pi-box', path: '/versions?type=game' },
      { label: 'Mod 下载', icon: 'pi pi-box', path: '/versions?type=mod' },
      { label: '整合包下载', icon: 'pi pi-th-large', path: '/versions?type=modpack' }
    ]
  },
  {
    label: '启动器',
    items: [
      { label: '启动设置', icon: 'pi pi-play', path: '/settings?tab=general' },
      { label: '个性化', icon: 'pi pi-palette', path: '/settings?tab=appearance' },
      { label: '其他设置', icon: 'pi pi-cog', path: '/settings?tab=update' }
    ]
  },
  {
    label: '百科',
    items: [
      { label: 'Minecraft 指南', icon: 'pi pi-book', path: '/help?topic=help' },
      { label: '帮助中心', icon: 'pi pi-question-circle', path: '/help?topic=help' }
    ]
  },
  {
    label: '个性化',
    items: [
      { label: '启动器布局', icon: 'pi pi-window-maximize', path: '/settings?tab=appearance' },
      { label: '主题与背景', icon: 'pi pi-image', path: '/settings?tab=appearance' }
    ]
  }
]

const tools = [
  { name: '今日人品', icon: 'pi pi-star', desc: '看看今天的运气怎么样' },
  { name: '内存优化', icon: 'pi pi-chart-line', desc: '释放启动器占用的运行内存' },
  { name: '服务器与联机', icon: 'pi pi-server', desc: '管理服务器列表与联机房间' },
  { name: '账号与版本', icon: 'pi pi-user', desc: '快速查看当前账号与已安装版本' }
]

function openTool(name: string) {
  activeTool.value = name
  if (name === '服务器与联机') {
    listServers()
      .then((list) => (servers.value = list))
      .catch(() => (servers.value = []))
    // 打开时同步一次真实联机状态, 否则界面显示的是上次的残留
    void netplay.fetchStatus()
    void netplay.fetchServerStatus()
    void netplay.fetchLogs()
  }
}

/** 创建房间: 成功后后端返回房间码, 房主把它发给朋友即可 */
async function createNetplayRoom() {
  npMessage.value = ''
  // minecraft_port 后端是 u16: 空值/越界会让反序列化直接报错, 先兜住
  const port = Number(netplay.minecraftPort)
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    npMessage.value = '游戏端口需为 1~65535 的整数'
    return
  }
  netplay.minecraftPort = port
  const result = await netplay.createRoom()
  if (result.success) {
    npMessage.value = result.message || `房间已创建，房间码 ${result.room_code}`
  } else if (result.message) {
    npMessage.value = result.message
  }
}

/** 加入房间: 需要先填房间码 */
async function joinNetplayRoom() {
  if (!netplay.roomCode.trim()) {
    npMessage.value = '请先填写房间码'
    return
  }
  npMessage.value = ''
  const result = await netplay.joinRoom()
  if (result.success) {
    npMessage.value = `已加入房间，本机端口 ${result.local_port}`
  } else if (result.message) {
    npMessage.value = result.message
  }
}

async function disconnectNetplay() {
  await netplay.disconnect()
  npMessage.value = '已断开联机'
}

async function startNetplayServer() {
  npMessage.value = ''
  const status = await netplay.startServer()
  if (status?.running) npMessage.value = `信令服务端已启动，端口 ${status.port}`
  else npMessage.value = netplay.error || '启动失败'
}

async function stopNetplayServer() {
  await netplay.stopServer()
  npMessage.value = netplay.error || '信令服务端已停止'
}

/** 「账号与版本」的跳转入口, 替换原来只有文字没有出路的展示 */
function goManage(target: 'accounts' | 'versions') {
  activeTool.value = null
  router.push(target === 'accounts' ? '/accounts' : '/versions?type=game')
}

onMounted(() => {
  loadLuck()
  getAppVersion().then((version) => (appVersion.value = version)).catch(() => {})
  void configStore.loadConfig().catch(() => {})
  void accountStore.loadAccounts().catch(() => {})
  void versionStore.loadVersions().catch(() => {})
})
</script>

<style scoped>
.pcl-more {
  display: flex;
  flex-direction: column;
  gap: 10px;
  max-width: 720px;
}

.pcl-search {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 38px;
  padding: 0 12px;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-search i {
  font-size: 14px;
  color: #1370f3;
}

.pcl-search input {
  flex: 1;
  min-width: 0;
  border: none;
  outline: none;
  background: transparent;
  color: #343d4a;
  font-family: inherit;
  font-size: 13px;
}

.pcl-search input::placeholder {
  color: #a6a6a6;
}

.pcl-card {
  overflow: hidden;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  width: 100%;
  height: 42px;
  padding: 0 14px;
  border: none;
  background: #fff;
  color: #343d4a;
  font-family: inherit;
  font-size: 13.5px;
  font-weight: 600;
  cursor: pointer;
}

.pcl-card-head i {
  font-size: 12px;
  color: #1370f3;
}

.pcl-card-title {
  margin: 0;
  padding: 14px 16px;
  font-size: 14px;
  font-weight: 600;
  color: #343d4a;
  border-bottom: 1px solid #eef4fc;
}

.pcl-guide-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px 8px 10px;
}

.pcl-guide-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 8px;
  border: none;
  border-radius: 3px;
  background: transparent;
  text-align: left;
  cursor: pointer;
}

.pcl-guide-item:hover {
  background: #f3f8ff;
}

.pcl-guide-icon {
  width: 30px;
  height: 30px;
  flex-shrink: 0;
  border-radius: 3px;
  background: #d5e6fd center / 22px no-repeat;
}

.pcl-guide-icon.grass {
  background-image: url('/axolotl-icons/instances/grass-block.webp');
}

.pcl-guide-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.pcl-guide-text strong {
  font-size: 13px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-guide-text small {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-link-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px 8px 10px;
}

.pcl-link-item {
  display: flex;
  align-items: center;
  gap: 9px;
  height: 32px;
  padding: 0 10px;
  border: none;
  border-radius: 3px;
  background: transparent;
  color: #404040;
  font-family: inherit;
  font-size: 13px;
  text-align: left;
  cursor: pointer;
}

.pcl-link-item i {
  font-size: 13px;
  color: #1370f3;
}

.pcl-link-item:hover {
  background: #f3f8ff;
  color: #1370f3;
}

.pcl-about {
  padding-bottom: 14px;
}

.pcl-about-name {
  margin: 0 0 12px;
  padding: 0 16px;
  font-size: 15px;
  font-weight: 600;
  color: #1370f3;
}

.pcl-about-row {
  display: flex;
  justify-content: space-between;
  padding: 7px 16px;
  font-size: 12.5px;
  color: #404040;
}

.pcl-about-row span:last-child {
  color: #8c8c8c;
}

.pcl-note {
  margin: 10px 16px;
  font-size: 12px;
  line-height: 1.6;
  color: #8c8c8c;
}

.pcl-tool-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px 8px 10px;
}

.pcl-tool {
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

.pcl-tool:hover {
  background: #f3f8ff;
}

.pcl-tool-arrow {
  margin-left: auto;
  font-size: 12px;
  color: #a6a6a6;
}

.pcl-tool i {
  font-size: 16px;
  color: #1370f3;
}

.pcl-tool-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.pcl-tool-text strong {
  font-size: 13px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-tool-text small {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-textarea {
  width: calc(100% - 32px);
  margin: 0 16px 10px;
  padding: 8px 10px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  outline: none;
  resize: vertical;
  color: #343d4a;
  font-family: inherit;
  font-size: 12.5px;
}

.pcl-textarea:focus {
  border-color: #4890f5;
}

.pcl-data-actions {
  display: flex;
  gap: 8px;
  padding: 0 16px 14px;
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

.pcl-vote-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px 8px 10px;
}

.pcl-vote {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 7px 8px;
  font-size: 13px;
  color: #343d4a;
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

/* 日志 / 截图 / 世界 / Mod */
.pcl-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 16px 12px;
}

.pcl-label {
  flex-shrink: 0;
  font-size: 12.5px;
  color: #404040;
}

.pcl-select {
  flex: 1;
  min-width: 0;
  max-width: 320px;
  height: 30px;
  padding: 0 8px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #343d4a;
  font-family: inherit;
  font-size: 12px;
  outline: none;
}

.pcl-log-view {
  margin: 0 16px 16px;
  padding: 10px 12px;
  max-height: 420px;
  overflow: auto;
  border: 1px solid #eef4fc;
  border-radius: 3px;
  background: #f7fbff;
  color: #404040;
  font-family: Consolas, 'Courier New', monospace;
  font-size: 11.5px;
  line-height: 1.6;
  white-space: pre-wrap;
  word-break: break-all;
}

.pcl-shot-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
  gap: 8px;
  padding: 0 16px 16px;
}

.pcl-shot {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 4px;
  border: 1px solid #eef4fc;
  border-radius: 3px;
  background: #fff;
  color: #404040;
  font-family: inherit;
  font-size: 11px;
  text-align: left;
  cursor: pointer;
}

.pcl-shot:hover {
  border-color: #4890f5;
}

.pcl-shot img {
  width: 100%;
  aspect-ratio: 16 / 9;
  object-fit: cover;
  border-radius: 2px;
  background: #eaf2fe;
}

.pcl-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 0 8px 10px;
}

.pcl-list-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 8px;
  border-radius: 3px;
}

.pcl-list-row:hover {
  background: #f3f8ff;
}

.pcl-list-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  flex: 1;
}

.pcl-list-text strong {
  font-size: 13px;
  font-weight: 600;
  color: #343d4a;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pcl-list-text small {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-mini-btn.danger {
  color: #e81123;
  border-color: #f3c2c2;
}

.pcl-empty {
  margin: 8px 16px 16px;
  font-size: 12.5px;
  color: #8c8c8c;
}

.pcl-inline-error {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 8px 16px 4px;
  padding: 6px 10px;
  border-radius: 4px;
  font-size: 12.5px;
  color: #d9534f;
  background: #fdf1f0;
  border: 1px solid #f6d5d2;
}

/* ===== 关于与鸣谢 ===== */
.pcl-about-tabs {
  display: flex;
  gap: 6px;
}

.pcl-segment {
  display: inline-flex;
  align-items: center;
  gap: 5px;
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

.pcl-mini-btn.primary {
  border-color: #4890f5;
  background: #1370f3;
  color: #fff;
}

.pcl-about-hero {
  display: flex;
  align-items: center;
  gap: 16px;
}

.pcl-about-logo {
  width: 96px;
  height: 48px;
  object-fit: contain;
}

.pcl-about-hero h2 {
  margin: 0;
  font-size: 18px;
  color: #343d4a;
}

.pcl-about-hero p {
  margin: 4px 0 8px;
  font-size: 12.5px;
  color: #8c8c8c;
}

.pcl-version-badge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 8px;
  border-radius: 999px;
  background: #eaf2fe;
  color: #1370f3;
  font-size: 11px;
}

.pcl-feature-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: 8px;
  padding: 0 16px 16px;
}

.pcl-feature {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 8px;
  border-radius: 3px;
}

.pcl-feature:hover {
  background: #f3f8ff;
}

.pcl-feature i {
  margin-top: 2px;
  color: #1370f3;
}

.pcl-feature span {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.pcl-feature strong {
  font-size: 12.5px;
  color: #343d4a;
}

.pcl-feature small {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-tech-list {
  display: flex;
  flex-direction: column;
  padding: 0 16px 10px;
}

.pcl-about-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 0 16px 16px;
}

.pcl-mail {
  font-size: 12.5px;
  color: #1370f3;
}

.pcl-person-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
  gap: 8px;
  padding: 0 16px 16px;
}

.pcl-person {
  display: flex;
  gap: 10px;
  padding: 10px;
  border: 1px solid #eef4fc;
  border-radius: 4px;
}

.pcl-person-avatar {
  width: 42px;
  height: 42px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  border-radius: 50%;
  background: #eaf2fe;
  color: #1370f3;
  font-weight: 700;
  font-size: 13px;
}

.pcl-person-avatar img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.pcl-person-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.pcl-person-info strong {
  font-size: 13px;
  color: #343d4a;
}

.pcl-person-info small {
  font-size: 11.5px;
  color: #1370f3;
}

.pcl-person-info p {
  margin: 2px 0 0;
  font-size: 11.5px;
  line-height: 1.5;
  color: #8c8c8c;
}

.pcl-sponsor-list {
  display: flex;
  flex-direction: column;
  padding: 0 16px 12px;
}

.pcl-sponsor-head {
  border-bottom: 1px solid #eef4fc;
  font-weight: 600;
  color: #343d4a;
}

.pcl-sponsor-head span:last-child {
  color: #343d4a;
}



/* 百宝箱弹窗 */
.pcl-tool-mask {
  position: fixed;
  inset: 0;
  z-index: 80;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(19, 60, 120, 0.28);
}

.pcl-tool-modal {
  width: min(420px, 90vw);
  overflow: hidden;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
  box-shadow: 0 20px 48px -24px rgba(19, 112, 243, 0.45);
}

.pcl-tool-modal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 12px 16px;
  border-bottom: 1px solid #eef4fc;
}

.pcl-tool-modal-head h3 {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-tool-modal-head h3 i {
  color: #1370f3;
}

.pcl-tool-modal-head button {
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

.pcl-tool-modal-head button:hover {
  background: #f3f8ff;
  color: #1370f3;
}

.pcl-tool-modal-body {
  padding: 16px;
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

/* ===== 联机工具 ===== */
.pcl-tool-subtitle {
  margin: 14px 0 6px;
  font-size: 12.5px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-np-status {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px;
  margin-bottom: 10px;
  border-radius: 3px;
  background: #f3f8ff;
  border: 1px solid #d6e6f7;
  font-size: 12.5px;
}

.pcl-np-phase {
  color: #1370f3;
  font-weight: 600;
}

.pcl-np-code {
  margin-left: auto;
  font-family: var(--font-mono, monospace);
  color: #343d4a;
}

.pcl-np-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.pcl-np-field {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
  color: #404040;
}

.pcl-np-field > span {
  width: 60px;
  flex-shrink: 0;
  color: #8c8c8c;
}

.pcl-np-field input {
  flex: 1;
  min-width: 0;
  height: 26px;
  padding: 0 8px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  font-family: inherit;
  font-size: 12.5px;
  color: #343d4a;
}

.pcl-np-field input:focus {
  outline: none;
  border-color: #4890f5;
}

.pcl-np-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 10px;
  flex-wrap: wrap;
}

.pcl-np-hint {
  font-size: 12px;
  color: #8c8c8c;
}

.pcl-np-error {
  margin: 10px 0 0;
  padding: 6px 10px;
  border-radius: 3px;
  border: 1px solid #f5c9c9;
  background: #fdf3f3;
  font-size: 12px;
  color: #c0392b;
  line-height: 1.6;
}

.pcl-luck {
  display: flex;
  align-items: baseline;
  justify-content: center;
  gap: 6px;
  padding: 8px 0;
}

.pcl-luck-score {
  font-size: 44px;
  font-weight: 700;
  color: #1370f3;
  line-height: 1;
}

.pcl-luck-unit {
  font-size: 13px;
  color: #8c8c8c;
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
