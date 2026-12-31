<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import {
  DEFAULT_MCP_CONFIG,
  loadMcpConfig,
  saveMcpConfig,
  mcpGetStatus,
  mcpStart,
  mcpStop,
  type McpStatus
} from '@/api/mcp'

const config = reactive(loadMcpConfig())
const status = ref<McpStatus | null>(null)
const busy = ref(false)
const message = ref('')
const messageKind = ref<'ok' | 'error'>('ok')

const endpoint = computed(() => {
  if (status.value?.running) {
    return status.value.lan_url || status.value.local_url
  }
  return `http://127.0.0.1:${config.port}/mcp`
})

const effectiveToken = computed(() => status.value?.token || config.token.trim())

const configSnippet = computed(() => {
  const headers: Record<string, string> = {}
  if (effectiveToken.value) {
    headers.Authorization = `Bearer ${effectiveToken.value}`
  }
  const entry: Record<string, unknown> = { url: endpoint.value }
  if (Object.keys(headers).length) entry.headers = headers
  return JSON.stringify({ mcpServers: { 'zest-to-you': entry } }, null, 2)
})

function setMessage(text: string, kind: 'ok' | 'error') {
  message.value = text
  messageKind.value = kind
}

async function refreshStatus() {
  try {
    status.value = await mcpGetStatus()
  } catch (e) {
    console.warn('获取 MCP 状态失败:', e)
  }
}

async function applyConfig() {
  if (busy.value) return
  busy.value = true
  message.value = ''
  try {
    if (config.port < 1024 || config.port > 65535) {
      throw new Error('端口需在 1024 ~ 65535 之间')
    }
    const customToken = config.token.trim()
    if (customToken && customToken.length < 16) {
      throw new Error('自定义访问令牌长度至少为 16 个字符')
    }
    status.value = await mcpStart(config.port, config.allowLan, customToken, config.allowWrite)
    config.token = ''
    config.enabled = true
    saveMcpConfig({ ...config })
    setMessage(`MCP 服务器已启动，共 ${status.value.tool_count} 个工具`, 'ok')
  } catch (e) {
    setMessage(`启动失败：${(e as Error)?.message || e}`, 'error')
  } finally {
    busy.value = false
  }
}

async function stopServer() {
  if (busy.value) return
  busy.value = true
  try {
    status.value = await mcpStop()
    config.enabled = false
    saveMcpConfig({ ...config })
    setMessage('MCP 服务器已停止', 'ok')
  } catch (e) {
    setMessage(`停止失败：${(e as Error)?.message || e}`, 'error')
  } finally {
    busy.value = false
  }
}

function persist() {
  saveMcpConfig({ ...config })
}

function generateToken() {
  const bytes = new Uint8Array(24)
  crypto.getRandomValues(bytes)
  config.token = Array.from(bytes)
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('')
}

async function copySnippet() {
  try {
    await navigator.clipboard.writeText(configSnippet.value)
    setMessage('客户端配置已复制到剪贴板', 'ok')
  } catch {
    try {
      const textarea = document.createElement('textarea')
      textarea.value = configSnippet.value
      document.body.appendChild(textarea)
      textarea.select()
      document.execCommand('copy')
      document.body.removeChild(textarea)
      setMessage('客户端配置已复制到剪贴板', 'ok')
    } catch (e) {
      setMessage(`复制失败：${(e as Error)?.message || e}`, 'error')
    }
  }
}

onMounted(async () => {
  await refreshStatus()
  if (status.value?.running) {
    config.enabled = true
    config.port = status.value.port
    config.allowLan = status.value.allow_lan
    config.allowWrite = status.value.allow_write
  } else if (!config.port) {
    Object.assign(config, DEFAULT_MCP_CONFIG)
  }
})
</script>

<template>
  <section class="tool-section mcp-panel">
    <h2 class="section-title"><i class="pi pi-share-alt"></i> MCP 服务器</h2>
    <p class="section-desc">
      开启后，本机或局域网内支持 MCP 的 AI 客户端即可连接启动器。默认只允许只读查询类命令，
      写操作需要在下方单独开启。服务器使用 Streamable HTTP 传输，默认仅监听 127.0.0.1，所有请求都必须携带访问令牌。
    </p>

    <div class="status-card" :class="{ running: status?.running }">
      <span class="status-dot"></span>
      <div class="status-text">
        <span class="status-title">{{ status?.running ? '运行中' : '未启动' }}</span>
        <span class="status-url">{{ status?.running ? endpoint : '启动后在这里显示连接地址' }}</span>
      </div>
      <span v-if="status?.running" class="status-tools">{{ status.tool_count }} 个工具</span>
      <button class="btn-secondary small" @click="refreshStatus">
        <i class="pi pi-refresh"></i>
        <span>刷新</span>
      </button>
    </div>

    <div class="settings-card">
      <div class="setting-item">
        <div class="setting-info">
          <span class="setting-label">监听端口</span>
          <span class="setting-desc">默认 3927，需在 1024 ~ 65535 之间</span>
        </div>
        <input v-model.number="config.port" class="setting-input short" type="number" min="1024" max="65535" />
      </div>

      <div class="setting-item">
        <div class="setting-info">
          <span class="setting-label">允许局域网访问</span>
          <span class="setting-desc">开启后监听 0.0.0.0，同一局域网设备可连接，仍需携带访问令牌</span>
        </div>
        <label class="toggle-switch">
          <input v-model="config.allowLan" type="checkbox" @change="persist" />
          <span class="toggle-slider"></span>
        </label>
      </div>

      <div class="setting-item">
        <div class="setting-info">
          <span class="setting-label">允许写操作</span>
          <span class="setting-desc">开启后允许删除、写入、执行、下载、安装等写操作命令；关闭时只放行只读查询命令</span>
        </div>
        <label class="toggle-switch">
          <input v-model="config.allowWrite" type="checkbox" @change="persist" />
          <span class="toggle-slider"></span>
        </label>
      </div>

      <div class="setting-item column">
        <div class="setting-info">
          <span class="setting-label">访问令牌</span>
          <span class="setting-desc">客户端需在 Authorization: Bearer 或 x-mcp-token 请求头中携带；留空时由后端生成随机令牌并仅保存在内存中，自定义令牌至少 16 位</span>
        </div>
        <div class="token-row">
          <input
            v-model="config.token"
            class="setting-input"
            type="text"
            placeholder="留空自动生成随机令牌"
            autocomplete="off"
            @change="persist"
          />
          <button class="btn-secondary" @click="generateToken">
            <i class="pi pi-key"></i>
            <span>随机生成</span>
          </button>
        </div>
      </div>

      <div class="action-row">
        <button class="btn-primary" :disabled="busy" @click="applyConfig">
          <i :class="busy ? 'pi pi-spin pi-spinner' : 'pi pi-play'"></i>
          <span>{{ status?.running ? '应用并重启' : '启动服务器' }}</span>
        </button>
        <button class="btn-danger" :disabled="busy || !status?.running" @click="stopServer">
          <i class="pi pi-power-off"></i>
          <span>停止服务器</span>
        </button>
      </div>

      <p v-if="message" class="mcp-message" :class="messageKind">
        <i :class="messageKind === 'ok' ? 'pi pi-check-circle' : 'pi pi-exclamation-circle'"></i>
        <span>{{ message }}</span>
      </p>
    </div>

    <div class="snippet-card">
      <div class="snippet-head">
        <span class="snippet-title">客户端配置</span>
        <button class="btn-secondary small" @click="copySnippet">
          <i class="pi pi-copy"></i>
          <span>复制</span>
        </button>
      </div>
      <pre class="snippet-body">{{ configSnippet }}</pre>
      <p class="snippet-hint">
        将上述配置粘贴到支持 MCP 的 AI 客户端（如 Claude Desktop、Cursor 等）即可连接。
        若客户端要求命令行方式，可使用任意支持 Streamable HTTP 的 MCP 客户端连接到该地址。
      </p>
    </div>

    <div class="tool-list">
      <span class="tool-list-title">可用工具</span>
      <div class="tool-chip"><code>launcher_invoke</code><span>调用启动器命令（默认只读，写操作需开启）</span></div>
      <div class="tool-chip"><code>launcher_list_commands</code><span>查看全部命令目录</span></div>
      <div class="tool-chip"><code>launcher_info</code><span>读取启动器基本信息</span></div>
      <div class="tool-chip"><code>launcher_navigate</code><span>让界面跳转到指定页面</span></div>
    </div>
  </section>
</template>

<style scoped>
.mcp-panel {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 20px;
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  background: var(--surface-2);
}

.section-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  font-size: 16px;
  font-weight: 600;
  color: var(--text-primary);
}

.section-desc {
  margin: 0 0 4px;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-muted);
}

.status-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px;
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-md);
  background: var(--surface-3);
}

.status-dot {
  width: 10px;
  height: 10px;
  flex-shrink: 0;
  border-radius: 50%;
  background: var(--text-muted);
}

.status-card.running .status-dot {
  background: #22c55e;
  box-shadow: 0 0 0 4px rgb(34 197 94 / 0.18);
}

.status-text {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.status-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.status-url {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.status-tools {
  flex-shrink: 0;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--surface-4);
  font-size: 11px;
  color: var(--text-secondary);
}

.settings-card {
  display: flex;
  flex-direction: column;
  padding: 4px 16px 8px;
  border: 1px solid var(--surface-4);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
}

.setting-item {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 24px;
  padding: 12px 0;
  border-bottom: 1px solid var(--surface-4);
}

.setting-item.column {
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
}

.setting-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.setting-label {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.setting-desc {
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-muted);
}

.setting-input {
  width: 100%;
  height: 36px;
  padding: 0 10px;
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-md);
  background: var(--surface-3);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
}

.setting-input.short {
  width: 150px;
}

.setting-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.token-row {
  display: flex;
  gap: 8px;
}

.action-row {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  padding: 12px 0 4px;
}

.btn-primary,
.btn-secondary,
.btn-danger {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 36px;
  padding: 0 16px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  font-family: inherit;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  transition: filter 0.15s ease, background-color 0.15s ease;
}

.btn-primary {
  background: var(--primary-dark);
  color: #fff;
}

.btn-danger {
  background: #dc2626;
  color: #fff;
}

.btn-secondary {
  background: var(--surface-3);
  border-color: var(--surface-4);
  color: var(--text-primary);
}

.btn-primary:hover:not(:disabled),
.btn-danger:hover:not(:disabled),
.btn-secondary:hover:not(:disabled) {
  filter: brightness(var(--hover-brightness, 0.96));
}

.btn-primary:disabled,
.btn-danger:disabled,
.btn-secondary:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-secondary.small {
  height: 30px;
  padding: 0 10px;
  font-size: 12px;
}

.mcp-message {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 6px 0 0;
  font-size: 12px;
}

.mcp-message.ok {
  color: #059669;
}

.mcp-message.error {
  color: var(--danger-ink, #b91c1c);
}

.snippet-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-md);
  background: var(--surface-3);
}

.snippet-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.snippet-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-primary);
}

.snippet-body {
  margin: 0;
  padding: 10px;
  max-height: 180px;
  overflow: auto;
  border-radius: var(--radius-md);
  background: var(--surface-2);
  font-family: var(--font-mono);
  font-size: 11px;
  line-height: 1.55;
  color: var(--text-secondary);
  white-space: pre-wrap;
  word-break: break-all;
}

.snippet-hint {
  margin: 0;
  font-size: 11px;
  line-height: 1.5;
  color: var(--text-muted);
}

.tool-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 8px;
  border-top: 1px solid var(--surface-4);
}

.tool-list-title {
  font-size: 11px;
  color: var(--text-muted);
}

.tool-chip {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 11px;
  color: var(--text-secondary);
}

.tool-chip code {
  padding: 2px 6px;
  border-radius: 4px;
  background: var(--surface-4);
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-primary);
}

.toggle-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
  cursor: pointer;
}

.toggle-switch input {
  position: absolute;
  opacity: 0;
  width: 0;
  height: 0;
}

.toggle-slider {
  position: relative;
  width: 44px;
  height: 24px;
  background: var(--surface-4);
  border-radius: var(--radius-md);
  transition: background-color 0.15s ease;
}

.toggle-slider::after {
  content: '';
  position: absolute;
  top: 3px;
  left: 3px;
  width: 18px;
  height: 18px;
  background: #fff;
  border-radius: 50%;
  transition: left 0.15s ease;
}

.toggle-switch input:checked + .toggle-slider {
  background: var(--primary);
}

.toggle-switch input:checked + .toggle-slider::after {
  left: 23px;
}

@media (max-width: 640px) {
  .setting-item {
    grid-template-columns: minmax(0, 1fr);
    gap: 8px;
  }
  .setting-input.short {
    width: 100%;
  }
  .token-row {
    flex-direction: column;
  }
}
</style>
