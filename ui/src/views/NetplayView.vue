<template>
  <div class="netplay-view">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">
          联机
          <span class="zty-link-tag">{{ activeTab === 'ztylink' ? 'ZTY-Link' : 'FRP' }}</span>
        </h1>
        <p class="ax-page-sub">
          {{ activeTab === 'ztylink'
            ? 'MCLink：公共 MQTT 信令 + 打洞/中继 / WebRTC：数据通道直连 / EasyTier：公共节点虚拟局域网'
            : 'FRP 房主/访客穿透，不需要信令服务器，房主把房间名与密钥发给好友即可' }}
        </p>
      </div>
    </header>

    <div v-sliding-pill class="mode-tabs">
      <button class="mode-tab" :class="{ active: activeTab === 'ztylink' }" @click="switchTab('ztylink')">
        <i class="pi pi-link"></i> ZTY-Link 穿透
      </button>
      <button class="mode-tab" :class="{ active: activeTab === 'frp' }" @click="switchTab('frp')">
        <i class="pi pi-share-alt"></i> FRP 联机
      </button>
    </div>

    <div v-if="activeTab === 'ztylink'" class="tab-pane">
      <div v-if="netplayStore.error" class="error-banner">
        <i class="pi pi-exclamation-triangle"></i>
        <span>{{ netplayStore.error }}</span>
        <button @click="netplayStore.error = null" class="close-btn"><i class="pi pi-times"></i></button>
      </div>

      <div v-if="!netplayStore.isActive" class="mode-switch">
        <button
          v-for="m in modes" :key="m.value" class="mode-btn"
          :class="{ active: netplayStore.mode === m.value }"
          @click="switchMode(m.value)"
        >
          <i :class="m.icon"></i>
          <span>{{ m.label }}</span>
          <small>{{ m.desc }}</small>
        </button>
      </div>

      <div v-if="!netplayStore.isActive && netplayStore.mode === 'webrtc'" class="panel server-panel">
        <div class="panel-header">
          <h4><i class="pi pi-server"></i> WebRTC 信令服务器</h4>
          <div class="server-control">
            <input v-model.number="serverPort" type="number" min="1024" max="65535" placeholder="端口" :disabled="netplayStore.serverRunning" />
            <button v-if="!netplayStore.serverRunning" class="btn btn-primary" @click="startServer">
              <i class="pi pi-play"></i> 一键开服
            </button>
            <button v-else class="btn btn-danger" @click="stopServer">
              <i class="pi pi-stop"></i> 停止
            </button>
          </div>
        </div>
        <div class="server-status" :class="netplayStore.serverRunning ? 'on' : 'off'">
          <span class="status-dot"></span>
          <span v-if="netplayStore.serverRunning">
            ws://0.0.0.0:{{ netplayStore.serverStatus.port }} · wss://0.0.0.0:{{ netplayStore.serverStatus.tls_port }} · 当前房间 {{ netplayStore.serverStatus.rooms }}
            <template v-if="netplayStore.serverStatus.fingerprint">
              · TLS 指纹 <code class="fp" @click="copyText(netplayStore.serverStatus.fingerprint || '')">{{ netplayStore.serverStatus.fingerprint }}</code>
            </template>
          </span>
          <span v-else>WebRTC 模式需要一台可达的信令服务器：可在房主机器上「一键开服」（ws:// 与自签 wss://），或填写带有效证书的 wss:// 服务器</span>
        </div>
        <div v-if="netplayStore.localIps.length" class="ip-list">
          <span class="label">本机 IP（发给好友）:</span>
          <span v-for="ip in netplayStore.localIps" :key="ip" class="ip-chip" @click="copyText(ip)">{{ ip }}</span>
        </div>
      </div>

      <div v-if="!netplayStore.isActive" class="connect-grid">
        <div class="panel host-panel">
          <h4><i class="pi pi-home"></i> 创建房间（房主）</h4>
          <div class="form-group">
            <label>Minecraft 端口（局域网开放端口或专用服务器端口）</label>
            <input v-model.number="netplayStore.minecraftPort" type="number" min="1024" max="55535" />
            <select v-if="frp.serverList.length" class="port-select" @change="fillZtyPort($event)">
              <option value="">从服务器工具选择端口</option>
              <option v-for="s in frp.serverList" :key="s.name + s.port" :value="s.port">{{ s.name }} · {{ s.port }}</option>
            </select>
          </div>
          <div class="form-group">
            <label>昵称</label>
            <input v-model="netplayStore.peerName" placeholder="房主" maxlength="24" />
          </div>
          <div v-if="netplayStore.mode === 'webrtc'" class="form-group">
            <label>信令服务器（ws:// 或 wss://，好友需能访问）</label>
            <input v-model="netplayStore.signalServer" placeholder="ws://你的IP:8765 或 wss://域名" />
            <input v-model="netplayStore.tlsFingerprint" placeholder="自签 wss 的 TLS 指纹（可选，64 位十六进制）" />
          </div>
          <div v-if="netplayStore.mode === 'easytier'" class="form-group">
            <label>自定义节点（可选，支持 wss:// TLS，空格/逗号分隔）</label>
            <input v-model="netplayStore.peers" placeholder="留空使用内置 tcp + wss 节点" />
          </div>
          <button class="btn btn-primary btn-block" :disabled="netplayStore.isLoading" @click="createRoom">
            <i class="pi" :class="netplayStore.isLoading ? 'pi-spin pi-spinner' : 'pi-plus'"></i>
            {{ netplayStore.isLoading ? '正在创建' : '创建房间' }}
          </button>
          <p class="form-hint">{{ hostHint }}</p>
        </div>

        <div class="panel guest-panel">
          <h4><i class="pi pi-sign-in"></i> 加入房间（玩家）</h4>
          <div class="form-group">
            <label>房间码</label>
            <input v-model="netplayStore.roomCode" placeholder="8 位房间码" maxlength="8" @keyup.enter="joinRoom" />
          </div>
          <div v-if="netplayStore.mode !== 'easytier'" class="form-group">
            <label>本地隧道端口（Minecraft 连接此端口）</label>
            <input v-model.number="netplayStore.localPort" type="number" min="0" max="65535" placeholder="0 = 自动 (25566)" />
          </div>
          <div class="form-group">
            <label>昵称</label>
            <input v-model="netplayStore.peerName" placeholder="玩家" maxlength="24" />
          </div>
          <div v-if="netplayStore.mode === 'webrtc'" class="form-group">
            <label>信令服务器（房主提供或填自建地址）</label>
            <input v-model="netplayStore.signalServer" placeholder="ws://房主IP:8765 或 wss://域名" />
            <input v-model="netplayStore.tlsFingerprint" placeholder="自签 wss 的 TLS 指纹（可选，64 位十六进制）" />
          </div>
          <div v-if="netplayStore.mode === 'easytier'" class="form-group">
            <label>自定义节点（可选，需与房主一致）</label>
            <input v-model="netplayStore.peers" placeholder="留空使用内置 tcp + wss 节点" />
          </div>
          <button class="btn btn-secondary btn-block" :disabled="netplayStore.isLoading" @click="joinRoom">
            <i class="pi" :class="netplayStore.isLoading ? 'pi-spin pi-spinner' : 'pi-arrow-right'"></i>
            {{ netplayStore.isLoading ? '正在连接' : '加入房间' }}
          </button>
          <p class="form-hint">{{ guestHint }}</p>
        </div>
      </div>

      <div v-if="netplayStore.isActive" class="connected-panel">
        <div class="status-card">
          <div class="status-icon" :class="{ 'host': netplayStore.isHost, 'guest': netplayStore.isGuest }">
            <i :class="netplayStore.isHost ? 'pi pi-home' : 'pi pi-arrow-right'"></i>
          </div>
          <div class="status-info">
            <h3>{{ netplayStore.isHost ? '房主模式' : '加入者模式' }}</h3>
            <p class="phase-text">{{ netplayStore.phaseLabel }}</p>
            <p v-if="netplayStore.isHost">
              房间码: <span class="room-code" @click="copyText(netplayStore.roomCode || '')">{{ netplayStore.roomCode }}</span>
              <span class="mode-badge">{{ netplayStore.modeLabel }}</span>
            </p>
            <p v-if="netplayStore.isConnected">
              <span class="p2p-badge">{{ netplayStore.isRelay ? '中继模式' : 'P2P 直连' }}</span>
              <span v-if="netplayStore.isGuest">连接: <span class="tunnel-port">{{ mcAddress }}</span></span>
            </p>
          </div>
          <button class="btn btn-danger" @click="disconnect">
            <i class="pi pi-times"></i> 断开连接
          </button>
        </div>

        <div v-if="linkHint" class="hint-banner">
          <i class="pi pi-info-circle"></i>
          <span>{{ linkHint }}</span>
        </div>

        <div class="info-card">
          <div class="info-head">
            <h4 v-if="netplayStore.isHost">如何让好友加入</h4>
            <h4 v-else>连接说明</h4>
            <button v-if="netplayStore.isHost" class="btn btn-ghost sm" @click="copyInvite">
              <i :class="inviteCopied ? 'pi pi-check' : 'pi pi-copy'"></i>
              {{ inviteCopied ? '已复制' : '复制邀请信息' }}
            </button>
          </div>
          <ol v-if="netplayStore.isHost">
            <li>在 Minecraft 中「对局域网开放」（或启动专用服务器），确认端口为 {{ netplayStore.status?.minecraft_port || netplayStore.minecraftPort }}</li>
            <li>将房间码 <strong @click="copyText(netplayStore.roomCode || '')" class="room-code">{{ netplayStore.roomCode }}</strong> 分享给好友（点击复制）</li>
            <li v-if="netplayStore.mode === 'webrtc'">好友需要信令服务器地址：{{ netplayStore.signalServer || '（未填写）' }}</li>
            <li v-if="netplayStore.mode === 'easytier'">好友在 Minecraft 中连接 <code>{{ mcAddress }}</code>（需管理员身份运行）</li>
            <li v-else>等待好友加入，{{ netplayStore.mode === 'webrtc' ? 'WebRTC 直连建立后即可进入' : '打洞失败会自动切换 MQTT 中继' }}</li>
          </ol>
          <ol v-else>
            <li>等待状态变为「已连接」（打洞/中继自动进行）</li>
            <li>Minecraft 中连接 <code>{{ mcAddress }}</code></li>
            <li v-if="linkHint">{{ linkHint }}</li>
          </ol>
        </div>
      </div>

      <div class="panel log-panel">
        <div class="panel-header">
          <h4><i class="pi pi-list"></i> 运行日志</h4>
          <button class="btn btn-ghost sm" @click="clearLogs"><i class="pi pi-trash"></i> 清空</button>
        </div>
        <div ref="logBox" class="log-box">
          <div v-if="!netplayStore.logs.lines.length" class="log-empty">暂无日志</div>
          <div v-for="(line, i) in netplayStore.logs.lines" :key="i" class="log-line">{{ line }}</div>
        </div>
      </div>
    </div>

    <div v-else class="tab-pane">
      <div v-if="frp.error" class="error-banner">
        <i class="pi pi-exclamation-triangle"></i>
        <span>{{ frp.error }}</span>
        <button @click="frp.error = null" class="close-btn"><i class="pi pi-times"></i></button>
      </div>

      <div v-if="!frp.active" class="panel server-panel">
        <div class="panel-header">
          <h4><i class="pi pi-cloud"></i> 穿透服务器</h4>
          <span class="server-note">默认公共节点，也可填写自己的 frps</span>
        </div>
        <div class="frp-server-row">
          <input v-model="frp.serverAddr" placeholder="FRP 服务器地址" />
          <input v-model.number="frp.serverPort" type="number" min="1" max="65535" placeholder="7000" />
        </div>
      </div>

      <div v-if="!frp.active" class="connect-grid">
        <div class="panel host-panel">
          <h4><i class="pi pi-home"></i> 创建房间（房主）</h4>
          <div class="form-group">
            <label>房间名（访客需要填写相同名称）</label>
            <input v-model="frp.room" placeholder="例如 zty-room" maxlength="32" />
          </div>
          <div class="form-group">
            <label>本地端口（局域网开放端口或专用服务器端口）</label>
            <input v-model.number="frp.hostPort" type="number" min="1" max="65535" />
            <select v-if="frp.serverList.length" class="port-select" @change="fillFrpHostPort($event)">
              <option value="">从服务器工具选择端口</option>
              <option v-for="s in frp.serverList" :key="s.name + s.port" :value="s.port">{{ s.name }} · {{ s.port }}</option>
            </select>
          </div>
          <div class="form-group">
            <label>密钥（可留空自动生成）</label>
            <input v-model="frp.key" placeholder="自动生成" maxlength="32" />
          </div>
          <button class="btn btn-primary btn-block" :disabled="frp.loading" @click="startFrpHost">
            <i class="pi" :class="frp.loading ? 'pi-spin pi-spinner' : 'pi-plus'"></i>
            {{ frp.loading ? '正在创建' : '创建房间' }}
          </button>
          <p class="form-hint">
            创建后在 Minecraft 中「对局域网开放」或启动专用服务器（端口 {{ frp.hostPort }}），把房间名与密钥发给好友。流量经穿透服务器中转，双方均为出站连接，无需公网 IP 或端口映射。
          </p>
        </div>

        <div class="panel guest-panel">
          <h4><i class="pi pi-sign-in"></i> 加入房间（访客）</h4>
          <div class="form-group">
            <label>房间名</label>
            <input v-model="frp.room" placeholder="房主提供的房间名" maxlength="32" />
          </div>
          <div class="form-group">
            <label>密钥</label>
            <input v-model="frp.key" placeholder="房主提供的密钥" maxlength="32" />
          </div>
          <div class="form-group">
            <label>本地端口（Minecraft 连接此端口）</label>
            <input v-model.number="frp.guestLocalPort" type="number" min="1" max="65535" />
          </div>
          <button class="btn btn-secondary btn-block" :disabled="frp.loading" @click="startFrpGuest">
            <i class="pi" :class="frp.loading ? 'pi-spin pi-spinner' : 'pi-arrow-right'"></i>
            {{ frp.loading ? '正在连接' : '加入房间' }}
          </button>
          <p class="form-hint">加入成功后，Minecraft 中连接 <code>127.0.0.1:{{ frp.localPort || frp.guestLocalPort }}</code></p>
        </div>
      </div>

      <div v-if="frp.active" class="connected-panel">
        <div class="status-card">
          <div class="status-icon" :class="frp.role === 'host' ? 'host' : 'guest'">
            <i :class="frp.role === 'host' ? 'pi pi-home' : 'pi pi-arrow-right'"></i>
          </div>
          <div class="status-info">
            <h3>{{ frp.role === 'host' ? '房主模式' : '加入者模式' }} <span class="p2p-badge">FRP 穿透</span></h3>
            <p class="phase-text">房间 {{ frp.info?.room }} · 密钥 {{ frp.info?.key }}</p>
            <p v-if="frp.role === 'host'">游戏端口 {{ frp.info?.local_port }} · 隧道已注册到穿透服务器</p>
            <p v-else>请连接 <span class="tunnel-port">127.0.0.1:{{ frp.info?.local_port }}</span></p>
          </div>
          <button class="btn btn-danger" @click="stopFrp">
            <i class="pi pi-times"></i> 断开连接
          </button>
        </div>

        <div v-if="frp.statusMessage" class="hint-banner" :class="{ 'ready-banner': frp.gamePortReady || frp.role === 'guest' }">
          <i :class="frp.gamePortReady || frp.role === 'guest' ? 'pi pi-check-circle' : 'pi pi-info-circle'"></i>
          <span>{{ frp.statusMessage }}</span>
        </div>

        <div class="info-card">
          <div class="info-head">
            <h4>{{ frp.role === 'host' ? '邀请好友' : '连接说明' }}</h4>
            <button class="btn btn-ghost sm" @click="copyFrpInvite">
              <i :class="frpInviteCopied ? 'pi pi-check' : 'pi pi-copy'"></i>
              {{ frpInviteCopied ? '已复制' : '复制邀请信息' }}
            </button>
          </div>
          <ol v-if="frp.role === 'host'">
            <li>房间名 <strong>{{ frp.info?.room }}</strong>，密钥 <strong>{{ frp.info?.key }}</strong></li>
            <li>确认 Minecraft 已开放端口 {{ frp.info?.local_port }}（局域网开放或专用服务器）</li>
            <li>好友在「FRP 联机 → 加入房间」填写相同房间名与密钥</li>
            <li>好友连接 <code>127.0.0.1:{{ frp.info?.local_port }}</code>（以好友本地端口为准）</li>
          </ol>
          <ol v-else>
            <li>连接已建立，Minecraft 中连接 <code>127.0.0.1:{{ frp.info?.local_port }}</code></li>
            <li>如果无法连接，确认房主已开放服务器端口、双方网络可用</li>
          </ol>
        </div>
      </div>

      <div class="panel log-panel">
        <div class="panel-header">
          <h4><i class="pi pi-list"></i> FRP 联机日志</h4>
          <button class="btn btn-ghost sm" @click="frp.logs = []"><i class="pi pi-trash"></i> 清空</button>
        </div>
        <div ref="frpLogBox" class="log-box">
          <div v-if="!frp.logs.length" class="log-empty">暂无日志</div>
          <div v-for="(line, i) in frp.logs" :key="i" class="log-line">{{ line }}</div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { useNetplayStore } from '@/stores/netplay'
import { useFrpNetplayStore } from '@/stores/netplayFrp'
import type { NetplayMode } from '@/api'

const netplayStore = useNetplayStore()
const frp = useFrpNetplayStore()

const modes: { value: NetplayMode; label: string; desc: string; icon: string }[] = [
  { value: 'mclink', label: 'MCLink', desc: '免服务器 · 打洞/中继', icon: 'pi pi-globe' },
  { value: 'webrtc', label: 'WebRTC', desc: '数据通道 · 需信令服务器', icon: 'pi pi-server' },
  { value: 'easytier', label: 'EasyTier', desc: '公共节点 · 虚拟局域网', icon: 'pi pi-sitemap' },
]

const serverPort = ref(8765)
const logBox = ref<HTMLElement | null>(null)
const frpLogBox = ref<HTMLElement | null>(null)
const activeTab = ref<'ztylink' | 'frp'>('ztylink')
const inviteCopied = ref(false)
const frpInviteCopied = ref(false)

const effectiveLocalPort = computed(() => netplayStore.localPort || 25566)
const mcAddress = computed(() =>
  netplayStore.mode === 'easytier'
    ? '10.144.144.1:25655'
    : `127.0.0.1:${netplayStore.status?.local_tunnel_port || effectiveLocalPort.value}`
)

const hostHint = computed(() => {
  if (netplayStore.mode === 'mclink') {
    return 'MCLink：公共 MQTT 信令免服务器，打洞失败会自动经 MQTT 中继，无需公网 IP。'
  }
  if (netplayStore.mode === 'easytier') {
    return 'EasyTier：使用公共节点组建虚拟局域网（内置 wss:// TLS 节点），需以管理员身份运行启动器；好友在 MC 连 10.144.144.1:25655。'
  }
  return 'WebRTC：需 WebSocket 信令服务器（支持 wss:// TLS）；自签 wss 需把指纹一起发给好友。'
})
const guestHint = computed(() => {
  if (netplayStore.mode === 'easytier') {
    return '加入后等待状态变为「已连接」，Minecraft 连接 10.144.144.1:25655（需以管理员身份运行启动器）'
  }
  return `加入成功后，Minecraft 中连接 127.0.0.1:${effectiveLocalPort.value}`
})

const linkHint = computed(() => {
  if (netplayStore.isHost && !netplayStore.gamePortReady) {
    return `隧道已启动，但游戏端口 ${netplayStore.status?.minecraft_port || netplayStore.minecraftPort} 尚未监听。请先在游戏中对局域网开放，或填写正确的专用服务器端口；开放后无需重建房间。`
  }
  if (netplayStore.isHost && netplayStore.gamePortReady) {
    return '游戏端口已就绪，好友现在可以加入。若仍无法进入，请检查双方游戏版本、模组以及房间码是否一致。'
  }
  const phase = netplayStore.currentPhase
  if (phase.startsWith('Failed')) {
    return '连接失败：请确认防火墙已放行；WebRTC 在对称 NAT 下可能无法直连，可改用 MCLink（支持中继兜底）。'
  }
  if (phase === 'Punching') {
    return '正在打洞：对称 NAT 或运营商大内网（CGNAT）无法直连，MCLink 会自动切换中继。'
  }
  if (phase === 'WaitingPeer') {
    return '等待好友加入：请把房间码发给好友，并确认双方选择相同的联机方式。'
  }
  return ''
})

let statusTimer: ReturnType<typeof setInterval> | null = null
let serverTimer: ReturnType<typeof setInterval> | null = null
let frpTimer: ReturnType<typeof setInterval> | null = null
let unlistenLog: (() => void) | null = null
let unlistenLogReplace: (() => void) | null = null
let pageVisible = true

async function createRoom() {
  await netplayStore.createRoom()
}

async function joinRoom() {
  await netplayStore.joinRoom()
}

async function disconnect() {
  await netplayStore.disconnect()
}

function switchMode(mode: NetplayMode) {
  netplayStore.mode = mode
}

async function startServer() {
  await netplayStore.startServer(serverPort.value || 8765)
}

async function stopServer() {
  await netplayStore.stopServer()
}

function clearLogs() {
  netplayStore.logs.lines = []
}

function switchTab(tab: 'ztylink' | 'frp') {
  activeTab.value = tab
  if (tab === 'frp') {
    void frp.loadServerPorts()
  }
}

function fillZtyPort(event: Event) {
  const value = Number((event.target as HTMLSelectElement).value)
  if (value) netplayStore.minecraftPort = value
}

function fillFrpHostPort(event: Event) {
  const value = Number((event.target as HTMLSelectElement).value)
  if (value) frp.hostPort = value
}

async function startFrpHost() {
  try {
    await frp.startHost()
  } catch (e) {
    frp.error = (e as Error).message
  }
}

async function startFrpGuest() {
  try {
    await frp.startGuest()
  } catch (e) {
    frp.error = (e as Error).message
  }
}

async function stopFrp() {
  await frp.stop()
}

async function copyText(text: string) {
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    const ta = document.createElement('textarea')
    ta.value = text
    document.body.appendChild(ta)
    ta.select()
    document.execCommand('copy')
    document.body.removeChild(ta)
  }
}

async function copyInvite() {
  const status = netplayStore.status
  if (!status) return
  const lines = [
    '【ZTY 联机邀请】',
    `房间码：${netplayStore.roomCode}`,
    `联机方式：${netplayStore.modeLabel}`,
  ]
  if (netplayStore.mode === 'webrtc') {
    lines.push(`信令服务器：${netplayStore.signalServer || '（请向房主索取）'}`)
    if (netplayStore.tlsFingerprint) lines.push(`TLS 指纹：${netplayStore.tlsFingerprint}`)
  }
  if (netplayStore.mode === 'easytier') {
    lines.push('连接地址：10.144.144.1:25655（EasyTier 虚拟局域网）')
  }
  lines.push(`Minecraft 端口：${status.minecraft_port || netplayStore.minecraftPort}`)
  lines.push('打开 Minecraft「对局域网开放」后即可加入')
  await copyText(lines.join('\n'))
  inviteCopied.value = true
  setTimeout(() => (inviteCopied.value = false), 1500)
}

async function copyFrpInvite() {
  const info = frp.info
  if (!info) return
  const lines = [
    '【ZTY FRP 联机邀请】',
    `房间名：${info.room}`,
    `密钥：${info.key}`,
    `穿透服务器：${info.server_addr}:${info.server_port}`,
    `房主 MC 端口：${info.local_port}`,
    '在启动器「联机 → FRP 联机 → 加入房间」中填写房间名与密钥即可',
  ]
  await copyText(lines.join('\n'))
  frpInviteCopied.value = true
  setTimeout(() => (frpInviteCopied.value = false), 1500)
}

function startTimers() {
  stopTimers()
  statusTimer = setInterval(() => {
    if (pageVisible && activeTab.value === 'ztylink') void netplayStore.fetchStatus()
  }, 2000)
  serverTimer = setInterval(() => {
    if (pageVisible && activeTab.value === 'ztylink') void netplayStore.fetchServerStatus()
  }, 2000)
  frpTimer = setInterval(async () => {
    if (!pageVisible || activeTab.value !== 'frp') return
    await frp.fetchStatus()
    void nextTick(() => {
      if (frpLogBox.value) frpLogBox.value.scrollTop = frpLogBox.value.scrollHeight
    })
  }, 2000)
}

function stopTimers() {
  if (statusTimer) clearInterval(statusTimer)
  if (serverTimer) clearInterval(serverTimer)
  if (frpTimer) clearInterval(frpTimer)
  statusTimer = null
  serverTimer = null
  frpTimer = null
}

function handleVisibility() {
  pageVisible = document.visibilityState === 'visible'
}

onMounted(async () => {
  await netplayStore.fetchStatus()
  await netplayStore.fetchLogs()
  await netplayStore.fetchLocalIps()
  await netplayStore.fetchServerStatus()
  await frp.init()
  await frp.loadServerPorts()

  try {
    unlistenLog = await listen<{ seq: number; line: string }>('netplay_log', (event) => {
      const line = event.payload?.line
      if (!line) return
      netplayStore.logs.lines.push(line)
      if (netplayStore.logs.lines.length > 300) {
        netplayStore.logs.lines.splice(0, netplayStore.logs.lines.length - 300)
      }
      void nextTick(() => {
        if (logBox.value) logBox.value.scrollTop = logBox.value.scrollHeight
      })
    })
    unlistenLogReplace = await listen<{ seq: number; line: string }>(
      'netplay_log_replace',
      (event) => {
        const payload = event.payload
        if (!payload?.line) return
        const prefix = `[${String(payload.seq).padStart(6, '0')}] `
        const lines = netplayStore.logs.lines
        const index = lines.findIndex((existing) => existing.startsWith(prefix))
        if (index >= 0) lines[index] = payload.line
        else lines.push(payload.line)
        void nextTick(() => {
          if (logBox.value) logBox.value.scrollTop = logBox.value.scrollHeight
        })
      }
    )
  } catch (e) {
    console.debug('注册联机日志监听失败:', e)
  }

  document.addEventListener('visibilitychange', handleVisibility)
  startTimers()
})

onUnmounted(() => {
  stopTimers()
  if (unlistenLog) {
    unlistenLog()
    unlistenLog = null
  }
  if (unlistenLogReplace) {
    unlistenLogReplace()
    unlistenLogReplace = null
  }
  document.removeEventListener('visibilitychange', handleVisibility)
})
</script>

<style scoped>
.netplay-view {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.view-header { margin-bottom: 16px; }
.view-header h2 {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  font-size: 22px;
  font-weight: 600;
  color: var(--text-primary);
}
.zty-link-tag {
  padding: 2px 6px;
  border: 1px solid var(--border);
  border-radius: 4px;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 400;
  color: var(--text-muted);
}
.subtitle {
  margin: 4px 0 0;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.mode-tabs {
  display: flex;
  gap: 4px;
  margin-bottom: 16px;
  border-bottom: 1px solid var(--border);
}
.mode-tab {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 8px 10px;
  margin-bottom: -1px;
  border: none;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: color 0.15s ease, border-color 0.15s ease;
}
.mode-tab i { font-size: 14px; }
.mode-tab:hover { color: var(--text-primary); }
.mode-tab.active {
  color: var(--text-primary);
  border-bottom-color: var(--primary);
}

.error-banner {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  margin-bottom: 12px;
  border: 1px solid color-mix(in srgb, var(--danger) 34%, transparent);
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  color: var(--danger-ink);
  font-size: 13px;
}
.error-banner i { font-size: 14px; }
.error-banner .close-btn {
  margin-left: auto;
  padding: 0 4px;
  border: none;
  background: none;
  color: inherit;
  cursor: pointer;
}

.mode-switch {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
  margin-bottom: 16px;
}
.mode-btn {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 2px;
  padding: 12px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  color: var(--text-primary);
  font-family: inherit;
  cursor: pointer;
  text-align: left;
  transition: border-color 0.15s ease, background-color 0.15s ease;
}
.mode-btn i { font-size: 16px; color: var(--text-secondary); }
.mode-btn:hover { border-color: color-mix(in srgb, var(--text-muted) 45%, transparent); }
.mode-btn.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}
.mode-btn.active i { color: var(--primary); }
.mode-btn span { font-size: 14px; font-weight: 500; }
.mode-btn small { font-size: 12px; color: var(--text-muted); }

.panel {
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  padding: 16px;
}
.panel-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 12px;
}
.panel-header h4 {
  margin: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
  font-weight: 600;
}
.panel-header h4 i { font-size: 14px; color: var(--text-secondary); }
.server-panel { margin-bottom: 12px; }
.server-note { font-size: 12px; color: var(--text-muted); }
.server-control { display: flex; align-items: center; gap: 8px; }
.server-control input { width: 88px; }
.server-status {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  margin-bottom: 12px;
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 1.6;
}
.server-status .status-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--text-muted);
}
.server-status.on { color: var(--text-primary); }
.server-status.on .status-dot { background: var(--success); }
.server-status .fp {
  font-family: var(--font-mono);
  font-size: 11px;
  word-break: break-all;
  cursor: pointer;
}

.frp-server-row { display: flex; gap: 8px; }
.frp-server-row input {
  flex: 1;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  outline: none;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}
.frp-server-row input:focus {
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}
.frp-server-row input:nth-child(2) { flex: 0 0 120px; font-family: var(--font-mono); }

.connect-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
.host-panel h4,
.guest-panel h4 {
  margin: 0 0 12px;
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
  font-weight: 600;
}
.form-group { margin-bottom: 12px; }
.form-group label {
  display: block;
  margin-bottom: 4px;
  font-size: 12px;
  color: var(--text-secondary);
}
.form-group input,
.form-group select {
  width: 100%;
  height: 36px;
  padding: 0 12px;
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
.form-group input[type='number'] { font-family: var(--font-mono); }
.form-group input:focus,
.form-group select:focus {
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}
.port-select { margin-top: 4px; height: 30px; font-size: 12px; }
.form-hint {
  margin: 8px 0 0;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-muted);
}
.form-hint code {
  padding: 1px 4px;
  border-radius: 4px;
  background: var(--bg-tertiary);
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-primary);
}

.btn {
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
.btn i { font-size: 14px; }
.btn:disabled { opacity: 0.5; cursor: not-allowed; }
.btn-primary { background: var(--primary-dark); color: #fff; }
.btn-primary:hover:not(:disabled) { background: #1d4ed8; }
.btn-secondary {
  background: var(--bg-primary);
  border-color: var(--border);
  color: var(--text-primary);
}
.btn-secondary:hover:not(:disabled) { background: var(--bg-tertiary); }
.btn-danger { background: #dc2626; color: #fff; }
.btn-danger:hover:not(:disabled) { background: #b91c1c; }
.btn-ghost { background: transparent; color: var(--text-secondary); }
.btn-ghost:hover:not(:disabled) { color: var(--text-primary); }
.btn-block { width: 100%; }
.btn.sm { height: 30px; padding: 0 10px; font-size: 12px; }

.connected-panel { display: flex; flex-direction: column; gap: 12px; }
.status-card {
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}
.status-icon {
  width: 40px;
  height: 40px;
  border-radius: 8px;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
  font-size: 18px;
}
.status-icon.host,
.status-icon.guest { background: var(--bg-tertiary); color: var(--text-secondary); }
.status-info { flex: 1; min-width: 0; }
.status-info h3 {
  margin: 0 0 4px;
  font-size: 16px;
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 8px;
}
.phase-text { margin: 0 0 4px; font-size: 13px; color: var(--text-secondary); }
.status-info p { margin: 2px 0; font-size: 13px; }
.room-code {
  font-family: var(--font-mono);
  font-weight: 500;
  color: var(--primary);
  cursor: pointer;
}
.mode-badge,
.p2p-badge { margin-left: 8px; font-size: 12px; font-weight: 400; }
.mode-badge { color: var(--text-muted); }
.p2p-badge { color: var(--success-ink); }
.tunnel-port {
  font-family: var(--font-mono);
  font-weight: 500;
  color: var(--text-primary);
}

.hint-banner {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, var(--warning) 34%, transparent);
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--warning) 8%, transparent);
  color: var(--warning-ink);
  font-size: 12px;
  line-height: 1.6;
}
.hint-banner i { font-size: 14px; }
.hint-banner.ready-banner {
  border-color: color-mix(in srgb, var(--success) 34%, transparent);
  background: color-mix(in srgb, var(--success) 8%, transparent);
  color: var(--success-ink);
}

.info-card {
  padding: 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}
.info-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.info-head h4 { margin: 0 0 8px; font-size: 14px; font-weight: 600; }
.info-card ol { margin: 0; padding-left: 20px; }
.info-card li {
  margin-bottom: 4px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary);
}
.info-card code {
  padding: 1px 4px;
  border-radius: 4px;
  background: var(--bg-tertiary);
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-primary);
}

.log-panel { margin-top: 12px; }
.log-box {
  max-height: 200px;
  overflow-y: auto;
  padding: 10px 12px;
  background: var(--bg-tertiary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.7;
}
.log-line {
  color: var(--text-secondary);
  white-space: pre-wrap;
  word-break: break-all;
}
.log-empty { color: var(--text-muted); }

.ip-list { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
.ip-list .label { font-size: 12px; color: var(--text-secondary); }
.ip-chip {
  padding: 2px 6px;
  border-radius: 4px;
  background: var(--bg-tertiary);
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-secondary);
  cursor: pointer;
}
.ip-chip:hover { color: var(--text-primary); }

@media (max-width: 860px) {
  .connect-grid { grid-template-columns: 1fr; }
  .mode-switch { grid-template-columns: 1fr; }
}

.ax-page-header {
  padding-bottom: 16px;
  margin-bottom: 16px;
  border-bottom: 1px solid var(--border);
}

.ax-page-heading {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}

.ax-page-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  font-size: 24px;
  font-weight: 600;
  line-height: 1.1;
  color: var(--text-primary);
}

.ax-page-title .zty-link-tag {
  font-size: 11px;
  font-weight: 600;
}

.ax-page-sub {
  margin: 0;
  max-width: 44rem;
  font-size: 14px;
  line-height: 1.5;
  color: var(--text-secondary);
}

.netplay-view .mode-tabs {
  display: inline-flex;
  width: fit-content;
  gap: 2px;
  padding: 4px;
  border: none;
  border-radius: 999px;
  background: var(--surface-3);
}

.netplay-view .mode-tab {
  height: 32px;
  padding: 0 16px;
  margin-bottom: 0;
  border: none;
  border-radius: 999px;
  font-size: 14px;
  font-weight: 700;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.netplay-view .mode-tab.active {
  background: var(--primary);
  color: #fff;
  border-bottom-color: transparent;
}

.netplay-view .panel,
.netplay-view .status-card,
.netplay-view .info-card,
.netplay-view .mode-btn {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.netplay-view .mode-btn {
  transition: border-color 0.15s ease, filter 0.15s ease;
}

.netplay-view .mode-btn:hover {
  border-color: var(--surface-5);
  filter: brightness(var(--hover-brightness, 0.96));
}

.netplay-view .mode-btn.active {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--primary) 8%, var(--surface-2));
}

.netplay-view .form-group input,
.netplay-view .form-group select,
.netplay-view .frp-server-row input,
.netplay-view .server-control input {
  height: 36px;
  padding: 0 12px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  background: var(--surface-4);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 14px;
  box-sizing: border-box;
  outline: none;
  transition: box-shadow 0.15s ease;
}

.netplay-view .server-control input {
  width: 88px;
  height: 32px;
  font-family: var(--font-mono);
}

.netplay-view .form-group input:focus,
.netplay-view .form-group select:focus,
.netplay-view .frp-server-row input:focus,
.netplay-view .server-control input:focus {
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--primary) 22%, transparent);
}

.netplay-view .server-status {
  background: var(--surface-3);
  border-radius: 10px;
}

.netplay-view .status-icon {
  border-radius: var(--radius-md);
  background: var(--surface-3);
  color: var(--text-secondary);
}

.netplay-view .btn {
  height: 36px;
  border-radius: var(--radius-md);
  font-size: 14px;
  font-weight: 600;
}

.netplay-view .btn-primary {
  background: var(--primary-dark);
}

.netplay-view .btn-secondary {
  background: var(--surface-4);
  box-shadow: inset 0 0 0 1px var(--surface-5);
}

.netplay-view .btn-secondary:hover:not(:disabled) {
  background: var(--surface-4);
  filter: brightness(var(--hover-brightness, 0.96));
}

.netplay-view .ip-chip,
.netplay-view .form-hint code,
.netplay-view .info-card code {
  background: var(--surface-3);
}
</style>
