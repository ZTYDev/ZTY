<template>
  <div class="tool-section frp-panel">
    <h2 class="section-title"><i class="pi pi-share-alt"></i> 网络映射</h2>
    <p class="section-desc">
      把本机端口通过 FRP 映射到公网。支持两种方式，都不需要登录 MSL 平台：
      「自定义 frps」填写自己的服务器地址与 Token；「OpenFrp」填写自己的 OpenFrp 访问令牌。
    </p>

    <div class="toolbar">
      <button class="btn-ghost" :disabled="clientBusy" @click="prepareClient">
        <i class="pi" :class="clientBusy ? 'pi-spin pi-spinner' : 'pi-download'"></i>
        {{ clientBusy ? '准备客户端' : '下载 / 检查 frpc' }}
      </button>
      <button class="btn-ghost" @click="openFrpDir">
        <i class="pi pi-folder-open"></i> 打开映射目录
      </button>
      <span class="toolbar-hint">{{ clientHint }}</span>
    </div>

    <div class="frp-layout">
      <aside class="tunnel-list">
        <div
          v-for="tunnel in config.tunnels"
          :key="tunnel.id"
          class="tunnel-item"
          :class="{ active: selectedId === tunnel.id }"
          @click="selectTunnel(tunnel.id)"
        >
          <span class="status-dot" :class="{ on: runningMap[tunnel.id] }"></span>
          <div class="tunnel-info">
            <span class="tunnel-name">{{ tunnel.name || '未命名隧道' }}</span>
            <span class="tunnel-meta">
              {{ tunnel.mode === 'openfrp' ? 'OpenFrp' : '自定义' }} · {{ tunnel.local_port }} → {{ tunnel.remote_port }}
            </span>
          </div>
        </div>
        <div v-if="!config.tunnels.length" class="list-empty">还没有映射隧道</div>
        <button class="btn-primary add-btn" @click="startCreate">
          <i class="pi pi-plus"></i> 新建映射
        </button>
      </aside>

      <div class="frp-main">
        <div v-if="editing" class="card">
          <h4 class="card-title">{{ editing.id ? '编辑映射' : '新建映射' }}</h4>

          <div class="form-grid">
            <label class="field">
              <span>名称</span>
              <input v-model="editing.name" placeholder="我的映射" />
            </label>
            <label class="field">
              <span>方式</span>
              <select v-model="editing.mode">
                <option value="custom">自定义 frps</option>
                <option value="openfrp">OpenFrp 令牌</option>
              </select>
            </label>
            <label class="field">
              <span>本地端口</span>
              <input v-model.number="editing.local_port" type="number" min="1" max="65535" />
            </label>
            <label class="field">
              <span>远程端口</span>
              <input v-model.number="editing.remote_port" type="number" min="1" max="65535" />
            </label>
            <label class="field">
              <span>协议</span>
              <select v-model="editing.protocol">
                <option value="tcp">TCP</option>
                <option value="udp">UDP</option>
              </select>
            </label>
          </div>

          <template v-if="editing.mode === 'custom'">
            <div class="form-grid">
              <label class="field">
                <span>FRP 服务器地址</span>
                <input v-model="editing.server_addr" placeholder="frps.example.com" />
              </label>
              <label class="field">
                <span>FRP 服务器端口</span>
                <input v-model.number="editing.server_port" type="number" min="1" max="65535" />
              </label>
            </div>
            <label class="field">
              <span>frps Token（与服务端 auth.token 一致）</span>
              <input v-model="editing.token" type="password" placeholder="留空表示服务端未设置 Token" />
            </label>
            <div class="check-row">
              <label class="check"><input v-model="editing.use_tls" type="checkbox" /> 启用 TLS</label>
              <label class="check"><input v-model="editing.compression" type="checkbox" /> 启用压缩</label>
            </div>
          </template>

          <template v-else>
            <label class="field">
              <span>OpenFrp 访问令牌</span>
              <div class="input-row">
                <input v-model="config.openfrp_token" type="password" placeholder="在 OpenFrp 控制台获取" />
                <button class="btn-ghost" :disabled="openfrpBusy" @click="verifyOpenFrp">
                  {{ openfrpBusy ? '查询中' : '验证 / 刷新' }}
                </button>
              </div>
            </label>
            <p v-if="openfrpUser" class="hint-ok">
              已连接 OpenFrp：{{ openfrpUser.username }} · 已用隧道 {{ openfrpUser.used }} 条
            </p>
            <label class="field">
              <span>选择 OpenFrp 隧道（请先在 OpenFrp 控制台创建 TCP 隧道）</span>
              <select v-model="editing.openfrp_proxy_id" @change="applyProxy">
                <option value="">请选择</option>
                <option v-for="proxy in openfrpProxies" :key="proxy.id" :value="proxy.id">
                  {{ proxy.name }} · {{ proxy.proxy_type }} · {{ proxy.local_port }} → {{ proxy.remote_port }}
                </option>
              </select>
            </label>
            <label class="field">
              <span>OpenFrp 隧道 ID（列表为空时可手动填写）</span>
              <input v-model="editing.openfrp_proxy_id" placeholder="隧道 ID" />
            </label>
          </template>

          <div class="action-row">
            <button class="btn-primary" :disabled="saving" @click="saveTunnel">
              {{ saving ? '保存中' : '保存' }}
            </button>
            <button class="btn-ghost" @click="editing = null">取消</button>
          </div>
        </div>

        <div v-else-if="selectedTunnel" class="card">
          <div class="detail-head">
            <div>
              <strong>{{ selectedTunnel.name || '未命名隧道' }}</strong>
              <p class="detail-meta">
                {{ selectedTunnel.mode === 'openfrp'
                  ? `OpenFrp 隧道 ${selectedTunnel.openfrp_proxy_id}`
                  : `${selectedTunnel.server_addr}:${selectedTunnel.server_port} · ${selectedTunnel.local_port} → ${selectedTunnel.remote_port}/${selectedTunnel.protocol}` }}
              </p>
            </div>
            <div class="detail-actions">
              <button v-if="!runningMap[selectedTunnel.id]" class="btn-primary sm" @click="startSelected">
                <i class="pi pi-play"></i> 启动
              </button>
              <button v-else class="btn-danger sm" @click="stopSelected">
                <i class="pi pi-stop"></i> 停止
              </button>
              <button class="btn-ghost sm" @click="editSelected"><i class="pi pi-pencil"></i> 编辑</button>
              <button class="btn-ghost sm" @click="deleteSelected"><i class="pi pi-trash"></i> 删除</button>
            </div>
          </div>

          <p v-if="selectedTunnel.mode === 'custom' && runningMap[selectedTunnel.id]" class="hint-ok">
            映射运行中，公网访问：{{ selectedTunnel.server_addr }}:{{ selectedTunnel.remote_port }}
          </p>

          <div ref="logBox" class="log-box">
            <div v-if="!logs.length" class="log-empty">暂无输出，启动映射后可查看 frpc 日志</div>
            <div v-for="(line, i) in logs" :key="i" class="log-line">{{ line }}</div>
          </div>
        </div>

        <div v-else class="card empty-card">
          <i class="pi pi-share-alt"></i>
          <p>选择左侧映射查看状态，或新建一个映射</p>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, reactive, ref } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import {
  frpEnsureClient,
  frpGetConfig,
  frpGetLogs,
  frpGetStatus,
  frpOpenDir,
  frpSaveConfig,
  frpStartTunnel,
  frpStopTunnel,
  listenToFrpLog,
  openfrpListProxies,
  openfrpVerifyToken,
  type FrpConfig,
  type FrpTunnel,
  type OpenFrpProxy,
  type OpenFrpUser,
} from '@/api/frp'

const config = ref<FrpConfig>({ openfrp_token: '', tunnels: [] })
const selectedId = ref('')
const runningMap = reactive<Record<string, boolean>>({})
const logs = ref<string[]>([])
const logBox = ref<HTMLElement | null>(null)

const editing = ref<FrpTunnel | null>(null)
const saving = ref(false)
const clientBusy = ref(false)
const clientHint = ref('首次使用需要下载 frpc 客户端')

const openfrpBusy = ref(false)
const openfrpUser = ref<OpenFrpUser | null>(null)
const openfrpProxies = ref<OpenFrpProxy[]>([])

let unlisteners: Array<() => void> = []
let statusTimer: ReturnType<typeof setInterval> | null = null

function emptyTunnel(): FrpTunnel {
  return {
    id: '',
    name: '',
    mode: 'custom',
    server_addr: '',
    server_port: 7000,
    token: '',
    local_ip: '127.0.0.1',
    local_port: 25565,
    remote_port: 25565,
    protocol: 'tcp',
    use_tls: false,
    compression: false,
    openfrp_proxy_id: '',
  }
}

async function loadConfig() {
  try {
    config.value = await frpGetConfig()
    for (const tunnel of config.value.tunnels) {
      if (runningMap[tunnel.id] === undefined) runningMap[tunnel.id] = false
    }
    if (!selectedId.value && config.value.tunnels.length) {
      await selectTunnel(config.value.tunnels[0].id)
    }
  } catch (e) {
    console.warn('读取映射配置失败:', e)
  }
}

async function refreshStatus() {
  try {
    const list = await frpGetStatus()
    for (const tunnel of config.value.tunnels) runningMap[tunnel.id] = false
    for (const item of list) runningMap[item.id] = item.running
  } catch {
  }
}

async function loadLogs(id: string) {
  try {
    logs.value = await frpGetLogs(id)
    scrollLogs()
  } catch {
    logs.value = []
  }
}

function scrollLogs() {
  void nextTick(() => {
    if (logBox.value) logBox.value.scrollTop = logBox.value.scrollHeight
  })
}

const selectedTunnel = ref<FrpTunnel | null>(null)

async function selectTunnel(id: string) {
  selectedId.value = id
  editing.value = null
  selectedTunnel.value = config.value.tunnels.find((t) => t.id === id) || null
  await loadLogs(id)
}

function startCreate() {
  editing.value = emptyTunnel()
  if (config.value.openfrp_token) {
    void loadOpenFrpProxies()
  }
}

function editSelected() {
  if (selectedTunnel.value) editing.value = { ...selectedTunnel.value }
}

async function saveTunnel() {
  if (!editing.value) return
  if (!editing.value.name.trim()) {
    alert('请填写映射名称')
    return
  }
  if (!editing.value.local_port) {
    alert('请填写本地端口')
    return
  }
  saving.value = true
  try {
    const draft = { ...editing.value }
    if (!draft.id) {
      draft.id = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`
      config.value.tunnels.push(draft)
    } else {
      const index = config.value.tunnels.findIndex((t) => t.id === draft.id)
      if (index >= 0) config.value.tunnels[index] = draft
    }
    await frpSaveConfig(config.value)
    editing.value = null
    await loadConfig()
    await selectTunnel(draft.id)
  } catch (e) {
    alert('保存映射失败: ' + (e as Error).message)
  } finally {
    saving.value = false
  }
}

async function deleteSelected() {
  const tunnel = selectedTunnel.value
  if (!tunnel) return
  if (
    !(await askConfirm({
      title: `删除映射「${tunnel.name || tunnel.id}」`,
      message: '映射会先停止再删除，正在使用该端口的玩家会断开连接。',
      confirmText: '删除映射',
      danger: true
    }))
  ) return
  try {
    await frpStopTunnel(tunnel.id)
    runningMap[tunnel.id] = false
    config.value.tunnels = config.value.tunnels.filter((t) => t.id !== tunnel.id)
    await frpSaveConfig(config.value)
    selectedTunnel.value = null
    selectedId.value = ''
    await loadConfig()
  } catch (e) {
    alert('删除映射失败: ' + (e as Error).message)
  }
}

async function startSelected() {
  const tunnel = selectedTunnel.value
  if (!tunnel) return
  try {
    if (tunnel.mode === 'openfrp') {
      if (!config.value.openfrp_token.trim()) {
        alert('请先在编辑页填写 OpenFrp 访问令牌')
        return
      }
      if (!tunnel.openfrp_proxy_id) {
        alert('请先在编辑页选择 OpenFrp 隧道')
        return
      }
    }
    await frpStartTunnel(tunnel.id)
    runningMap[tunnel.id] = true
    logs.value = []
    setTimeout(() => void loadLogs(tunnel.id), 600)
  } catch (e) {
    alert('启动映射失败: ' + (e as Error).message)
  }
}

async function stopSelected() {
  const tunnel = selectedTunnel.value
  if (!tunnel) return
  try {
    await frpStopTunnel(tunnel.id)
    runningMap[tunnel.id] = false
  } catch (e) {
    alert('停止映射失败: ' + (e as Error).message)
  }
}

async function prepareClient() {
  clientBusy.value = true
  try {
    const path = await frpEnsureClient('official')
    clientHint.value = `客户端就绪: ${path}`
  } catch (e) {
    clientHint.value = '客户端下载失败'
    alert('下载 frpc 失败: ' + (e as Error).message)
  } finally {
    clientBusy.value = false
  }
}

async function openFrpDir() {
  try {
    await frpOpenDir(selectedTunnel.value?.id)
  } catch (e) {
    alert((e as Error).message)
  }
}

async function verifyOpenFrp() {
  if (!config.value.openfrp_token.trim()) {
    alert('请填写 OpenFrp 访问令牌')
    return
  }
  openfrpBusy.value = true
  try {
    const tokenInput = config.value.openfrp_token.trim()
    const tokenPayload = tokenInput.startsWith('****') ? '' : tokenInput
    openfrpUser.value = await openfrpVerifyToken(tokenPayload)
    await frpSaveConfig(config.value)
    await loadOpenFrpProxies()
  } catch (e) {
    openfrpUser.value = null
    alert('OpenFrp 验证失败: ' + (e as Error).message)
  } finally {
    openfrpBusy.value = false
  }
}

async function loadOpenFrpProxies() {
  const tokenInput = config.value.openfrp_token.trim()
  if (!tokenInput) return
  try {
    const tokenPayload = tokenInput.startsWith('****') ? '' : tokenInput
    openfrpProxies.value = await openfrpListProxies(tokenPayload)
  } catch (e) {
    openfrpProxies.value = []
    console.warn('获取 OpenFrp 隧道失败:', e)
  }
}

function applyProxy() {
  if (!editing.value) return
  const proxy = openfrpProxies.value.find((p) => p.id === editing.value?.openfrp_proxy_id)
  if (!proxy) return
  editing.value.local_port = proxy.local_port || editing.value.local_port
  editing.value.remote_port = proxy.remote_port || editing.value.remote_port
  editing.value.protocol = proxy.proxy_type || editing.value.protocol
  if (!editing.value.name.trim()) editing.value.name = proxy.name
}

onMounted(async () => {
  await loadConfig()
  await refreshStatus()
  unlisteners.push(
    listenToFrpLog((payload) => {
      if (payload.tunnel_id !== selectedId.value) return
      logs.value.push(payload.line)
      if (logs.value.length > 500) logs.value.splice(0, logs.value.length - 500)
      scrollLogs()
    })
  )
  statusTimer = setInterval(() => void refreshStatus(), 4000)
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
  margin: 0 0 12px;
  color: var(--text-secondary);
  font-size: 13px;
  line-height: 1.6;
}
.toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 12px;
  flex-wrap: wrap;
}
.toolbar-hint { font-size: 12px; color: var(--text-muted); }
.frp-layout {
  display: grid;
  grid-template-columns: 240px 1fr;
  gap: 12px;
  align-items: start;
}
.tunnel-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}
.tunnel-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}
.tunnel-item:hover { background: var(--bg-secondary); }
.tunnel-item.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}
.status-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--text-muted);
}
.status-dot.on { background: var(--success); }
.tunnel-info { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.tunnel-name {
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tunnel-meta {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.list-empty { padding: 8px 4px; font-size: 12px; color: var(--text-muted); }
.add-btn { margin-top: 4px; width: 100%; }
.frp-main { min-width: 0; }
.card {
  padding: 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}
.card-title { margin: 0 0 12px; font-size: 14px; font-weight: 600; }
.form-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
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
.input-row { display: flex; gap: 8px; align-items: center; }
.input-row input { flex: 1; }
.check-row { display: flex; gap: 16px; margin-bottom: 12px; }
.check { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--text-secondary); }
.action-row { display: flex; gap: 8px; margin-top: 4px; }
.hint-ok { margin: 0 0 8px; font-size: 12px; line-height: 1.6; color: var(--success-ink); }
.detail-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 12px;
}
.detail-head strong { font-weight: 500; }
.detail-meta {
  margin: 4px 0 0;
  font-family: var(--font-mono);
  font-size: 11px;
  line-height: 1.6;
  color: var(--text-muted);
}
.detail-actions { display: flex; gap: 4px; flex-wrap: wrap; }

.log-box {
  height: 320px;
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
@media (max-width: 900px) {
  .frp-layout { grid-template-columns: 1fr; }
  .form-grid { grid-template-columns: 1fr; }
}
</style>
