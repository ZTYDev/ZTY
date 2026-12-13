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
  netplayDetectNat,
  type NetplayStatus,
  type NetplayLogs,
  type CreateRoomResult,
  type JoinRoomResult,
  type ServerStatus,
  type SignalMode,
} from '@/api'

export const useNetplayStore = defineStore('netplay', () => {
  // 状态
  const status = ref<NetplayStatus | null>(null)
  const logs = ref<NetplayLogs>({ seq: 0, lines: [] })
  const localIps = ref<string[]>([])
  const serverStatus = ref<ServerStatus>({ running: false, port: 42339, rooms: 0 })
  const isLoading = ref(false)
  const error = ref<string | null>(null)

  // 表单状态
  const roomCode = ref('')
  const minecraftPort = ref(25565)
  const peerName = ref('')
  const sigMode = ref<SignalMode>('public')
  const signalHost = ref('')
  const manualPeer = ref('')
  const localPort = ref(0)

  // 计算属性
  const isActive = computed(() => status.value?.active ?? false)
  const isHost = computed(() => status.value?.role === 'Host')
  const isGuest = computed(() => status.value?.role === 'Guest')
  const isConnected = computed(() => {
    const phase = currentPhase.value
    return phase === 'TunnelReady' || phase === 'Relaying'
  })
  const isWaiting = computed(() => currentPhase.value === 'WaitingPeer')
  const isPunching = computed(() => currentPhase.value === 'Punching')
  const isFailed = computed(() => currentPhase.value === 'Failed')
  const serverRunning = computed(() => serverStatus.value.running)

  const currentPhase = computed(() => status.value?.phase ?? 'Idle')

  const phaseLabel = computed(() => {
    const phase = currentPhase.value
    const labels: Record<string, string> = {
      'Idle': '空闲',
      'ConnectingRelay': '连接中继服务器...',
      'WaitingPeer': '等待他人加入...',
      'NatDetecting': '检测 NAT 类型...',
      'UpnpMapping': 'UPnP 端口映射...',
      'Punching': '正在穿透...',
      'Connecting': '正在建立连接...',
      'TunnelReady': 'P2P 直连已建立',
      'Relaying': '中继连接已建立',
      'Failed': '连接失败',
      'Disconnected': '已断开',
    }
    return labels[phase] || phase
  })

  const sigModeLabel = computed(() => {
    const labels: Record<string, string> = {
      'public': '公共信令（免服务器）',
      'udp': '自建信令（可中继）',
      'manual': '手动直连',
    }
    return labels[sigMode.value] || sigMode.value
  })

  async function fetchStatus() {
    try {
      status.value = await netplayGetStatus()
      if (status.value?.room_code) roomCode.value = status.value.room_code
      if (status.value?.sig_mode) sigMode.value = status.value.sig_mode as SignalMode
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
        sigMode.value,
        signalHost.value || '127.0.0.1'
      )
      if (result.success) {
        roomCode.value = result.room_code
        await fetchStatus()
      } else {
        error.value = result.message
      }
      return result
    } catch (e: any) {
      error.value = e.message || '创建房间失败'
      return {
        success: false,
        room_code: '',
        p2p_listen_port: 0,
        signal_port: 0,
        link_mode: sigMode.value,
        upnp_external_addr: null,
        public_addr: null,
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
        sigMode.value,
        signalHost.value || '127.0.0.1',
        peerName.value || '玩家',
        localPort.value,
        manualPeer.value
      )
      if (result.success) {
        await fetchStatus()
      } else {
        error.value = result.message
      }
      return result
    } catch (e: any) {
      error.value = e.message || '加入房间失败'
      return {
        success: false,
        local_port: localPort.value,
        link_mode: sigMode.value,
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
      error.value = e.message || '断开失败'
    }
  }

  async function fetchLocalIps() {
    try {
      localIps.value = await netplayGetLocalIps()
    } catch (e) {
      console.warn('获取本机 IP 失败:', e)
    }
  }

  async function startServer(port: number = 42339) {
    isLoading.value = true
    error.value = null
    try {
      serverStatus.value = await netplayServerStart(port)
      await fetchLogs()
      return serverStatus.value
    } catch (e: any) {
      error.value = e.message || '启动信令服务器失败'
      return null
    } finally {
      isLoading.value = false
    }
  }

  async function stopServer() {
    try {
      await netplayServerStop()
      serverStatus.value = { running: false, port: serverStatus.value.port, rooms: 0 }
      await fetchLogs()
    } catch (e: any) {
      error.value = (e as any)?.message || '停止信令服务器失败'
    }
  }

  async function fetchServerStatus() {
    try {
      serverStatus.value = await netplayGetServerStatus()
    } catch (e) {
      console.warn('获取信令服务器状态失败:', e)
    }
  }

  async function detectNat() {
    try {
      return await netplayDetectNat()
    } catch (e: any) {
      console.warn('NAT 检测失败:', e)
      return { nat_type: 'Unknown', public_addr: null, stun_server: '' }
    }
  }

  return {
    status, logs, localIps, serverStatus, isLoading, error,
    roomCode, minecraftPort, peerName, sigMode, signalHost, manualPeer, localPort,
    isActive, isHost, isGuest, isConnected, isWaiting, isPunching, isFailed,
    serverRunning, currentPhase, phaseLabel, sigModeLabel,
    fetchStatus, fetchLogs, createRoom, joinRoom, disconnect,
    fetchLocalIps, startServer, stopServer, fetchServerStatus, detectNat,
  }
})
