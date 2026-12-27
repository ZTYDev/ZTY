import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import {
  netplayGetStatus,
  netplayGetLogs,
  netplayCreateRoom,
  netplayJoinRoom,
  netplayDisconnect,
  netplayServerStart,
  netplayServerStop,
  netplayGetServerStatus,
  netplayGetLocalIps,
  type NetplayStatus,
  type NetplayLogs,
  type CreateRoomResult,
  type JoinRoomResult,
  type ServerStatus,
  type NetplayMode,
} from '@/api'

export const useNetplayStore = defineStore('netplay', () => {
  const status = ref<NetplayStatus | null>(null)
  const logs = ref<NetplayLogs>({ seq: 0, lines: [] })
  const localIps = ref<string[]>([])
  const serverStatus = ref<ServerStatus>({ running: false, port: 8765, tls_port: 8766, rooms: 0, fingerprint: null })
  const isLoading = ref(false)
  const error = ref<string | null>(null)

  const roomCode = ref('')
  const minecraftPort = ref(25565)
  const peerName = ref('')
  const mode = ref<NetplayMode>('mclink')
  const signalServer = ref('')
  const tlsFingerprint = ref('')
  const peers = ref('')
  const localPort = ref(0)

  const isActive = computed(() => status.value?.active ?? false)
  const isHost = computed(() => status.value?.role === 'Host')
  const isGuest = computed(() => status.value?.role === 'Guest')
  const currentPhase = computed(() => status.value?.phase ?? 'Idle')
  const isConnected = computed(() => {
    const phase = currentPhase.value
    return phase === 'TunnelReady' || phase === 'Relaying'
  })
  const isRelay = computed(() => status.value?.relay ?? false)
  const gamePortReady = computed(() => status.value?.game_port_ready ?? false)
  const serverRunning = computed(() => serverStatus.value.running)

  const phaseLabel = computed(() => {
    const phase = currentPhase.value
    const labels: Record<string, string> = {
      'Idle': '空闲',
      'WaitingPeer': '等待玩家加入...',
      'Punching': '正在打洞...',
      'Connecting': '正在建立连接...',
      'TunnelReady': 'P2P 直连已建立',
      'Relaying': '中继连接已建立',
      'Failed': '连接失败',
      'Disconnected': '已断开',
    }
    if (phase.startsWith('Failed(')) return '连接失败'
    return labels[phase] || phase
  })

  const modeLabel = computed(() => {
    if (mode.value === 'webrtc') return 'WebRTC 数据通道'
    if (mode.value === 'easytier') return 'EasyTier 虚拟局域网'
    return 'MCLink 打洞/中继'
  })

  async function fetchStatus() {
    try {
      status.value = await netplayGetStatus()
      if (status.value?.room_code) roomCode.value = status.value.room_code
      if (status.value?.mode === 'Webrtc') mode.value = 'webrtc'
      if (status.value?.mode === 'Easytier') mode.value = 'easytier'
      if (status.value?.mode === 'Mclink') mode.value = 'mclink'
      if (status.value?.minecraft_port) minecraftPort.value = status.value.minecraft_port
    } catch (e) {
      console.warn('获取联机状态失败:', e)
    }
  }

  async function fetchLogs() {
    try {
      logs.value = await netplayGetLogs()
    } catch (e) {
      console.warn('获取联机日志失败:', e)
    }
  }

  async function createRoom(): Promise<CreateRoomResult> {
    isLoading.value = true
    error.value = null
    try {
      const result = await netplayCreateRoom(
        minecraftPort.value,
        peerName.value || '房主',
        mode.value,
        mode.value === 'webrtc' ? signalServer.value : '',
        mode.value === 'easytier' ? peers.value : '',
        mode.value === 'webrtc' ? tlsFingerprint.value : ''
      )
      if (result.success) {
        roomCode.value = result.room_code
        await fetchStatus()
      } else {
        error.value = result.message
      }
      return result
    } catch (e: any) {
      error.value = e?.message || String(e) || '创建房间失败'
      return {
        success: false,
        room_code: '',
        p2p_listen_port: 0,
        signal_port: 0,
        link_mode: mode.value,
        signal_server: null,
        message: error.value || '创建房间失败',
      }
    } finally {
      isLoading.value = false
    }
  }

  async function joinRoom(): Promise<JoinRoomResult> {
    isLoading.value = true
    error.value = null
    try {
      const result = await netplayJoinRoom(
        roomCode.value,
        peerName.value || '玩家',
        localPort.value,
        mode.value,
        mode.value === 'webrtc' ? signalServer.value : '',
        mode.value === 'easytier' ? peers.value : '',
        mode.value === 'webrtc' ? tlsFingerprint.value : ''
      )
      if (result.success) {
        localPort.value = result.local_port
        await fetchStatus()
      } else {
        error.value = result.message
      }
      return result
    } catch (e: any) {
      error.value = e?.message || String(e) || '加入房间失败'
      return {
        success: false,
        local_port: localPort.value,
        link_mode: mode.value,
        message: error.value || '加入房间失败',
      }
    } finally {
      isLoading.value = false
    }
  }

  async function disconnect() {
    try {
      await netplayDisconnect()
      status.value = null
      roomCode.value = ''
      error.value = null
      await fetchLogs()
    } catch (e: any) {
      error.value = e?.message || '断开失败'
    }
  }

  async function fetchLocalIps() {
    try {
      localIps.value = await netplayGetLocalIps()
    } catch (e) {
      console.warn('获取本机 IP 失败:', e)
    }
  }

  async function startServer(port: number = 8765) {
    isLoading.value = true
    error.value = null
    try {
      serverStatus.value = await netplayServerStart(port)
      if (!signalServer.value) {
        signalServer.value = `ws://127.0.0.1:${serverStatus.value.port}`
      }
      await fetchLogs()
      return serverStatus.value
    } catch (e: any) {
      error.value = e?.message || '启动信令服务器失败'
      return null
    } finally {
      isLoading.value = false
    }
  }

  async function stopServer() {
    try {
      await netplayServerStop()
      serverStatus.value = { running: false, port: serverStatus.value.port, tls_port: serverStatus.value.tls_port, rooms: 0, fingerprint: null }
      await fetchLogs()
    } catch (e: any) {
      error.value = e?.message || '停止信令服务器失败'
    }
  }

  async function fetchServerStatus() {
    try {
      serverStatus.value = await netplayGetServerStatus()
    } catch (e) {
      console.warn('获取信令服务器状态失败:', e)
    }
  }

  return {
    status, logs, localIps, serverStatus, isLoading, error,
    roomCode, minecraftPort, peerName, mode, signalServer, tlsFingerprint, peers, localPort,
    isActive, isHost, isGuest, isConnected, isRelay, gamePortReady, serverRunning,
    currentPhase, phaseLabel, modeLabel,
    fetchStatus, fetchLogs, createRoom, joinRoom, disconnect,
    fetchLocalIps, startServer, stopServer, fetchServerStatus,
  }
})
