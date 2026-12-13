import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import {
  listenToNetplayFrpLog,
  netplayFrpDefaultServer,
  netplayFrpLogs,
  netplayFrpStartGuest,
  netplayFrpStartHost,
  netplayFrpStatus,
  netplayFrpStop,
  type FrpNetplayInfo,
} from '@/api/frp'

/**
 * FRP 联机 (xtcp 房主/访客穿透)
 *
 * 与 ZTY-Link 信令模式独立: 不需要信令服务器, 房主把房间名 + 密钥给访客即可.
 */
export const useFrpNetplayStore = defineStore('netplayFrp', () => {
  const info = ref<FrpNetplayInfo | null>(null)
  const logs = ref<string[]>([])
  const loading = ref(false)
  const error = ref<string | null>(null)

  // 表单
  const serverAddr = ref('')
  const serverPort = ref(7000)
  const room = ref('')
  const key = ref('')
  const hostPort = ref(25565)
  const guestLocalPort = ref(25566)
  const serverList = ref<{ name: string; port: number }[]>([])

  const active = computed(() => info.value?.active ?? false)
  const role = computed(() => info.value?.role ?? '')
  const localPort = computed(() => info.value?.local_port ?? 0)

  let unlisten: (() => void) | null = null
  let initialized = false

  function ensureListener() {
    if (unlisten) return
    unlisten = listenToNetplayFrpLog((payload) => {
      appendLog(payload.line)
    })
  }

  function appendLog(line: string) {
    logs.value.push(line)
    if (logs.value.length > 500) logs.value.splice(0, logs.value.length - 500)
  }

  async function init() {
    if (initialized) return
    initialized = true
    ensureListener()
    try {
      const server = await netplayFrpDefaultServer()
      if (server.addr) {
        serverAddr.value = server.addr
        serverPort.value = server.port || 7000
      }
    } catch (e) {
      console.warn('获取联机服务器地址失败:', e)
    }
    await fetchStatus()
    await fetchLogs()
  }

  async function fetchStatus() {
    try {
      const status = await netplayFrpStatus()
      info.value = status.active ? status : null
      if (status.active) {
        room.value = status.room
        key.value = status.key
      }
    } catch (e) {
      console.warn('获取 FRP 联机状态失败:', e)
    }
  }

  async function fetchLogs() {
    try {
      const lines = await netplayFrpLogs()
      if (lines.length) logs.value = lines
    } catch {
      // 忽略
    }
  }

  async function startHost() {
    if (loading.value) return
    loading.value = true
    error.value = null
    try {
      const result = await netplayFrpStartHost(
        room.value,
        hostPort.value,
        key.value,
        serverAddr.value,
        serverPort.value
      )
      info.value = result
      room.value = result.room
      key.value = result.key
      logs.value = []
      return result
    } catch (e: any) {
      error.value = e?.message || String(e)
      throw e
    } finally {
      loading.value = false
    }
  }

  async function startGuest() {
    if (loading.value) return
    loading.value = true
    error.value = null
    try {
      const result = await netplayFrpStartGuest(
        room.value,
        guestLocalPort.value,
        key.value,
        serverAddr.value,
        serverPort.value
      )
      info.value = result
      logs.value = []
      return result
    } catch (e: any) {
      error.value = e?.message || String(e)
      throw e
    } finally {
      loading.value = false
    }
  }

  async function stop() {
    try {
      await netplayFrpStop()
      info.value = null
      error.value = null
      await fetchLogs()
    } catch (e: any) {
      error.value = e?.message || String(e)
    }
  }

  async function loadServerPorts() {
    try {
      const { serverHostList } = await import('@/api/serverHost')
      const list = await serverHostList()
      serverList.value = list.map((item) => ({ name: item.name, port: item.port }))
    } catch {
      serverList.value = []
    }
  }

  return {
    info, logs, loading, error,
    serverAddr, serverPort, room, key, hostPort, guestLocalPort, serverList,
    active, role, localPort,
    init, fetchStatus, fetchLogs, startHost, startGuest, stop, appendLog, loadServerPorts,
  }
})
