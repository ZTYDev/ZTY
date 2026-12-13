<template>
  <div class="tool-section server-host">
    <h2 class="section-title"><i class="pi pi-server"></i> 开服务器</h2>
    <p class="section-desc">
      下载服务端核心并管理本地服务器：支持原版、Paper、Purpur、Fabric、Forge、NeoForge 等核心，
      可启动 / 停止、发送指令并实时查看控制台输出。
    </p>

    <div class="server-layout">
      <!-- 左侧: 服务器列表 -->
      <aside class="server-list">
        <div
          v-for="server in servers"
          :key="server.id"
          class="server-item"
          :class="{ active: selectedId === server.id }"
          @click="selectServer(server.id)"
        >
          <span class="status-dot" :class="{ on: runningMap[server.id] }"></span>
          <div class="server-info">
            <span class="server-name">{{ server.name }}</span>
            <span class="server-meta">{{ server.core_type }} {{ server.mc_version }} · 端口 {{ server.port }}</span>
          </div>
        </div>
        <div v-if="!servers.length" class="list-empty">还没有服务器</div>
        <button class="btn-primary add-btn" @click="toggleCreate">
          <i class="pi" :class="showCreate ? 'pi-times' : 'pi-plus'"></i>
          <span>{{ showCreate ? '取消新建' : '新建服务器' }}</span>
        </button>
      </aside>

      <!-- 右侧: 新建表单 / 控制台 -->
      <div class="server-main">
        <!-- 新建 -->
        <div v-if="showCreate" class="card">
          <h4 class="card-title">新建服务器</h4>

          <div class="form-grid">
            <label class="field">
              <span>服务器名称</span>
              <input v-model="form.name" placeholder="我的服务器" />
            </label>
            <label class="field">
              <span>核心类型</span>
              <select v-model="form.core_type" @change="onCoreTypeChange">
                <option v-for="type in coreTypes" :key="type" :value="type">{{ type }}</option>
              </select>
            </label>
            <label class="field">
              <span>游戏版本</span>
              <select v-model="form.mc_version" @change="onVersionChange">
                <option v-for="v in coreVersions" :key="v" :value="v">{{ v }}</option>
              </select>
            </label>
            <label class="field">
              <span>构建版本</span>
              <select v-model="form.build">
                <option v-for="b in coreBuilds" :key="b" :value="b">{{ b }}</option>
              </select>
            </label>
            <label class="field">
              <span>端口</span>
              <input v-model.number="form.port" type="number" min="1" max="65535" />
            </label>
            <label class="field">
              <span>内存 (MB)</span>
              <input v-model.number="form.memory_mb" type="number" min="512" step="512" />
            </label>
          </div>

          <label class="field">
            <span>服务器目录（留空自动创建到 ZTY/servers）</span>
            <div class="input-row">
              <input v-model="form.dir" placeholder="留空自动创建" />
              <button class="btn-ghost" @click="chooseDir">选择</button>
            </div>
          </label>

          <label class="field">
            <span>Java 路径（留空使用系统 PATH 中的 java）</span>
            <div class="input-row">
              <input v-model="form.java_path" placeholder="留空自动使用 java" />
              <button class="btn-ghost" @click="chooseJava">选择</button>
            </div>
          </label>

          <label class="field">
            <span>额外 JVM 参数（可选）</span>
            <input v-model="form.jvm_args" placeholder="-XX:+UseG1GC" />
          </label>

          <p v-if="coreDescription" class="core-desc">{{ coreDescription }}</p>
          <p class="core-desc">
            创建时会自动生成 eula.txt（已同意 EULA）与 server.properties（默认离线模式、端口 {{ form.port }}），
            可在服务器目录中自行修改。
          </p>

          <div v-if="createProgress" class="progress-box">
            <div class="progress-info">
              <span>{{ stageLabel(createProgress.stage) }}</span>
              <span>{{ createProgress.file }}</span>
              <span>{{ createProgress.percent }}%</span>
            </div>
            <div class="progress-track">
              <div class="progress-bar" :style="{ width: createProgress.percent + '%' }"></div>
            </div>
          </div>

          <button class="btn-primary block" :disabled="creating" @click="createServer">
            <i class="pi" :class="creating ? 'pi-spin pi-spinner' : 'pi-download'"></i>
            <span>{{ creating ? '正在安装' : '下载核心并创建' }}</span>
          </button>
        </div>

        <!-- 控制台 -->
        <div v-else-if="selectedServer" class="card console-card">
          <div class="console-head">
            <div class="console-title">
              <span class="status-dot" :class="{ on: runningMap[selectedServer.id] }"></span>
              <strong>{{ selectedServer.name }}</strong>
              <span class="console-meta">{{ selectedServer.core_type }} {{ selectedServer.mc_version }} · 端口 {{ selectedServer.port }}</span>
            </div>
            <div class="console-actions">
              <button v-if="!runningMap[selectedServer.id]" class="btn-primary sm" :disabled="busy" @click="startServer">
                <i class="pi pi-play"></i> 启动
              </button>
              <button v-else class="btn-danger sm" :disabled="busy" @click="stopServer">
                <i class="pi pi-stop"></i> 停止
              </button>
              <button class="btn-ghost sm" @click="openDir"><i class="pi pi-folder-open"></i> 目录</button>
              <button class="btn-ghost sm" @click="removeServer"><i class="pi pi-trash"></i> 删除</button>
            </div>
          </div>

          <p v-if="selectedServer.core_file.startsWith('@')" class="console-note">
            已通过 Forge/NeoForge 安装器生成启动参数，启动时会自动使用对应的 args 文件。
          </p>

          <div ref="logBox" class="log-box">
            <div v-if="!consoleLines.length" class="log-empty">暂无输出，启动服务器后可查看控制台日志</div>
            <div v-for="(line, i) in consoleLines" :key="i" class="log-line">{{ line }}</div>
          </div>

          <div class="command-row">
            <input
              v-model="commandInput"
              placeholder="输入服务器指令，例如 say hello / op 玩家名"
              :disabled="!runningMap[selectedServer.id]"
              @keyup.enter="sendCommand"
            />
            <button class="btn-primary sm" :disabled="!runningMap[selectedServer.id]" @click="sendCommand">发送</button>
          </div>
        </div>

        <div v-else class="card empty-card">
          <i class="pi pi-server"></i>
          <p>选择左侧服务器查看控制台，或新建一个服务器</p>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, reactive, ref } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import { openDirectoryDialog, openFileDialog } from '@/api'
import {
  serverHostCoreBuilds,
  serverHostCoreTypes,
  serverHostCoreVersions,
  serverHostCreate,
  serverHostDelete,
  serverHostList,
  serverHostLogs,
  serverHostOpenDir,
  serverHostSendCommand,
  serverHostStart,
  serverHostStatus,
  serverHostStop,
  listenToServerCoreProgress,
  listenToServerExit,
  listenToServerLog,
  type ServerCoreProgress,
  type ServerInstance,
} from '@/api/serverHost'

const servers = ref<ServerInstance[]>([])
const selectedId = ref('')
const runningMap = reactive<Record<string, boolean>>({})
const consoleLines = ref<string[]>([])
const commandInput = ref('')
const busy = ref(false)
const logBox = ref<HTMLElement | null>(null)

const showCreate = ref(false)
const creating = ref(false)
const createProgress = ref<ServerCoreProgress | null>(null)

const coreTypes = ref<string[]>([])
const coreVersions = ref<string[]>([])
const coreBuilds = ref<string[]>([])
const coreDescription = ref('')

const form = reactive({
  name: '我的服务器',
  core_type: '',
  mc_version: '',
  build: 'latest',
  port: 25565,
  memory_mb: 2048,
  dir: '',
  java_path: '',
  jvm_args: '',
})

const selectedServer = computed(() => servers.value.find((s) => s.id === selectedId.value) || null)

let unlisteners: Array<() => void> = []
let statusTimer: ReturnType<typeof setInterval> | null = null

function stageLabel(stage: string): string {
  switch (stage) {
    case 'preparing':
      return '准备中'
    case 'downloading':
      return '下载中'
    case 'installing':
      return '安装中'
    case 'completed':
      return '完成'
    default:
      return stage
  }
}

async function loadServers() {
  try {
    servers.value = await serverHostList()
    if (!selectedId.value && servers.value.length) {
      selectedId.value = servers.value[0].id
      void loadLogs(selectedId.value)
    }
    for (const server of servers.value) {
      if (runningMap[server.id] === undefined) runningMap[server.id] = false
      void refreshStatus(server.id)
    }
  } catch (e) {
    console.warn('加载服务器列表失败:', e)
  }
}

async function refreshStatus(id: string) {
  try {
    const info = await serverHostStatus(id)
    runningMap[id] = info.running
  } catch {
    runningMap[id] = false
  }
}

async function loadLogs(id: string) {
  try {
    consoleLines.value = await serverHostLogs(id)
    scrollLogs()
  } catch (e) {
    console.warn('读取服务器日志失败:', e)
  }
}

function scrollLogs() {
  void nextTick(() => {
    if (logBox.value) logBox.value.scrollTop = logBox.value.scrollHeight
  })
}

async function selectServer(id: string) {
  selectedId.value = id
  showCreate.value = false
  await loadLogs(id)
  await refreshStatus(id)
}

function toggleCreate() {
  showCreate.value = !showCreate.value
  if (showCreate.value && !coreTypes.value.length) void loadCoreTypes()
}

async function loadCoreTypes() {
  try {
    coreTypes.value = await serverHostCoreTypes()
    if (!form.core_type && coreTypes.value.length) {
      form.core_type = coreTypes.value.includes('paper') ? 'paper' : coreTypes.value[0]
      await onCoreTypeChange()
    }
  } catch (e) {
    alert('获取核心列表失败: ' + (e as Error).message)
  }
}

async function onCoreTypeChange() {
  coreVersions.value = []
  coreBuilds.value = []
  coreDescription.value = ''
  if (!form.core_type) return
  try {
    const info = await serverHostCoreVersions(form.core_type)
    coreDescription.value = info.description
    coreVersions.value = info.versions
    form.mc_version = info.versions[0] || ''
    await onVersionChange()
  } catch (e) {
    alert('获取游戏版本失败: ' + (e as Error).message)
  }
}

async function onVersionChange() {
  coreBuilds.value = []
  if (!form.core_type || !form.mc_version) return
  try {
    coreBuilds.value = await serverHostCoreBuilds(form.core_type, form.mc_version)
    form.build = coreBuilds.value[0] || 'latest'
  } catch (e) {
    alert('获取构建版本失败: ' + (e as Error).message)
  }
}

async function chooseDir() {
  const dir = await openDirectoryDialog('选择服务器目录')
  if (dir) form.dir = dir
}

async function chooseJava() {
  const file = await openFileDialog('选择 java.exe', 'exe')
  if (file) form.java_path = file
}

async function createServer() {
  if (creating.value) return
  if (!form.core_type || !form.mc_version) {
    alert('请先选择核心类型与游戏版本')
    return
  }
  creating.value = true
  createProgress.value = null
  try {
    const instance = await serverHostCreate({
      name: form.name.trim() || '我的服务器',
      dir: form.dir.trim(),
      core_type: form.core_type,
      mc_version: form.mc_version,
      build: form.build,
      port: form.port,
      memory_mb: form.memory_mb,
      java_path: form.java_path,
      jvm_args: form.jvm_args,
    })
    showCreate.value = false
    await loadServers()
    await selectServer(instance.id)
    alert(`服务器「${instance.name}」创建完成，可以点击启动`)
  } catch (e) {
    alert('创建服务器失败: ' + (e as Error).message)
  } finally {
    creating.value = false
    createProgress.value = null
  }
}

async function startServer() {
  const server = selectedServer.value
  if (!server || busy.value) return
  busy.value = true
  try {
    await serverHostStart(server.id)
    runningMap[server.id] = true
    consoleLines.value = []
    await loadLogs(server.id)
  } catch (e) {
    alert((e as Error).message)
  } finally {
    busy.value = false
  }
}

async function stopServer() {
  const server = selectedServer.value
  if (!server || busy.value) return
  busy.value = true
  try {
    await serverHostStop(server.id)
    runningMap[server.id] = false
    consoleLines.value.push('[ZTY] 已发送停止指令')
    scrollLogs()
  } catch (e) {
    alert('停止服务器失败: ' + (e as Error).message)
  } finally {
    busy.value = false
  }
}

async function sendCommand() {
  const server = selectedServer.value
  const command = commandInput.value.trim()
  if (!server || !command) return
  try {
    await serverHostSendCommand(server.id, command)
    commandInput.value = ''
  } catch (e) {
    alert('发送指令失败: ' + (e as Error).message)
  }
}

async function openDir() {
  const server = selectedServer.value
  if (!server) return
  try {
    await serverHostOpenDir(server.id)
  } catch (e) {
    alert((e as Error).message)
  }
}

async function removeServer() {
  const server = selectedServer.value
  if (!server) return
  if (
    !(await askConfirm({
      title: `删除服务器「${server.name}」`,
      message: '服务器目录及其中所有文件会一并删除，此操作不可撤销。',
      confirmText: '删除服务器',
      danger: true
    }))
  ) return
  try {
    await serverHostDelete(server.id, true)
    selectedId.value = ''
    consoleLines.value = []
    await loadServers()
  } catch (e) {
    alert('删除服务器失败: ' + (e as Error).message)
  }
}

onMounted(async () => {
  await loadServers()
  unlisteners.push(
    listenToServerCoreProgress((payload) => {
      createProgress.value = payload
    }),
    listenToServerLog((payload) => {
      if (payload.id !== selectedId.value) return
      consoleLines.value.push(payload.line)
      if (consoleLines.value.length > 2000) {
        consoleLines.value.splice(0, consoleLines.value.length - 2000)
      }
      scrollLogs()
    }),
    listenToServerExit((payload) => {
      runningMap[payload.id] = false
      if (payload.id === selectedId.value) {
        consoleLines.value.push(`[ZTY] 服务器已退出（退出码 ${payload.code}）`)
        scrollLogs()
      }
    })
  )
  statusTimer = setInterval(() => {
    for (const server of servers.value) {
      if (runningMap[server.id]) void refreshStatus(server.id)
    }
  }, 3000)
})

onUnmounted(() => {
  unlisteners.forEach((fn) => fn())
  unlisteners = []
  if (statusTimer) clearInterval(statusTimer)
})
</script>

<style scoped>
.section-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0 0 4px;
  font-size: 18px;
  font-weight: 600;
}
.section-title i { font-size: 18px; color: var(--text-secondary); }
.section-desc {
  margin: 0 0 16px;
  color: var(--text-secondary);
  font-size: 13px;
  line-height: 1.6;
}
.server-layout {
  display: grid;
  grid-template-columns: 240px 1fr;
  gap: 12px;
  align-items: start;
}
.server-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}
.server-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}
.server-item:hover { background: var(--bg-secondary); }
.server-item.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}
/* 运行状态: 小圆点, 无发光 */
.status-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--text-muted);
}
.status-dot.on { background: var(--success); }
.server-info { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.server-name {
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.server-meta {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.list-empty { padding: 8px 4px; font-size: 12px; color: var(--text-muted); }
.add-btn { margin-top: 4px; width: 100%; }

.server-main { min-width: 0; }
.card {
  padding: 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}
.card-title { margin: 0 0 12px; font-size: 14px; font-weight: 600; }
.form-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}
.field { display: flex; flex-direction: column; gap: 4px; margin-bottom: 12px; min-width: 0; }
.field > span { font-size: 12px; color: var(--text-secondary); }
.field input,
.field select {
  width: 100%;
  height: 36px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  box-sizing: border-box;
  outline: none;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}
.field input[type='number'] { font-family: var(--font-mono); }
.field input:focus,
.field select:focus {
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}
.input-row { display: flex; gap: 8px; }
.core-desc {
  margin: 0 0 12px;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-muted);
}

.progress-box { margin-bottom: 12px; }
.progress-info {
  display: flex;
  gap: 8px;
  margin-bottom: 6px;
  font-size: 12px;
  color: var(--text-secondary);
}
.progress-info span:nth-child(2) {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.progress-info span:last-child {
  margin-left: auto;
  font-family: var(--font-mono);
  color: var(--text-primary);
}
.progress-track {
  height: 6px;
  border-radius: 3px;
  background: var(--bg-tertiary);
  overflow: hidden;
}
.progress-bar {
  height: 100%;
  background: var(--primary);
  transition: width 0.15s ease;
}

.btn-primary,
.btn-danger,
.btn-ghost {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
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
.btn-primary i,
.btn-danger i,
.btn-ghost i { font-size: 14px; }
.btn-primary { background: var(--primary-dark); color: #fff; }
.btn-primary:hover:not(:disabled) { background: #1d4ed8; }
.btn-danger { background: #dc2626; color: #fff; }
.btn-danger:hover:not(:disabled) { background: #b91c1c; }
.btn-ghost {
  background: var(--bg-primary);
  border-color: var(--border);
  color: var(--text-primary);
}
.btn-ghost:hover:not(:disabled) { background: var(--bg-tertiary); }
.btn-primary:disabled,
.btn-danger:disabled,
.btn-ghost:disabled { opacity: 0.5; cursor: not-allowed; }
.btn-primary.sm,
.btn-danger.sm,
.btn-ghost.sm { height: 30px; padding: 0 10px; font-size: 12px; }
.block { width: 100%; }

.console-card { display: flex; flex-direction: column; gap: 12px; }
.console-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}
.console-title { display: flex; align-items: center; gap: 8px; font-size: 13px; min-width: 0; }
.console-title strong { font-weight: 500; }
.console-meta { font-family: var(--font-mono); font-size: 11px; color: var(--text-muted); }
.console-actions { display: flex; gap: 4px; flex-wrap: wrap; }
.console-note { margin: 0; font-size: 12px; line-height: 1.6; color: var(--text-muted); }

/* 控制台: 深底 + 等宽 + 中性色正文 */
.log-box {
  height: 280px;
  overflow-y: auto;
  padding: 10px 12px;
  background: #0b1020;
  border-radius: var(--ctl-radius);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.6;
}
.log-line { color: #cbd5e1; white-space: pre-wrap; word-break: break-all; }
.log-empty { color: #7c8798; }
.command-row { display: flex; gap: 8px; }
.command-row input {
  flex: 1;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: var(--font-mono);
  font-size: 12px;
  outline: none;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}
.command-row input:focus {
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}
.command-row input:disabled { opacity: 0.6; cursor: not-allowed; }
.empty-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 220px;
  color: var(--text-muted);
  font-size: 13px;
}
.empty-card i { font-size: 24px; color: var(--text-muted); }

@media (max-width: 900px) {
  .server-layout { grid-template-columns: 1fr; }
  .form-grid { grid-template-columns: 1fr; }
}
</style>
