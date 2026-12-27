import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { openUrl } from '@tauri-apps/plugin-opener'
import {
  radminCheckMinecraft,
  radminGetStatus,
  radminLaunch,
  type MinecraftAddressCheck,
  type RadminStatus,
} from '@/api/radmin'

const EMPTY_STATUS: RadminStatus = {
  installed: false,
  version: null,
  install_path: null,
  executable_path: null,
  running: false,
  service_running: false,
  adapter_present: false,
  adapter_up: false,
  adapter_name: null,
  virtual_ip: null,
  network_name: null,
  nodes: [],
  download_url: 'https://www.radmin-vpn.com/',
  message: '正在检测 Radmin LAN…',
}

const NETWORK_KEY = 'zty-radmin-network'
const PORT_KEY = 'zty-radmin-mc-port'

function readStorage(key: string) {
  try {
    return localStorage.getItem(key) || ''
  } catch {
    return ''
  }
}

export function useRadmin() {
  const status = ref<RadminStatus>({ ...EMPTY_STATUS })
  const loading = ref(false)
  const initialized = ref(false)
  const launching = ref(false)
  const checking = ref(false)
  const error = ref('')
  const networkName = ref(readStorage(NETWORK_KEY))
  const networkPassword = ref('')
  const showPassword = ref(false)
  const port = ref(Number(readStorage(PORT_KEY)) || 25565)
  const addressCheck = ref<MinecraftAddressCheck | null>(null)
  const copied = ref('')
  let timer: ReturnType<typeof setInterval> | null = null
  let copyTimer: ReturnType<typeof setTimeout> | null = null

  const virtualIp = computed(() => status.value.virtual_ip || '')
  const address = computed(() => virtualIp.value && port.value > 0 ? `${virtualIp.value}:${port.value}` : '')
  const ready = computed(() => Boolean(
    status.value.installed &&
    status.value.service_running &&
    status.value.adapter_present &&
    status.value.adapter_up &&
    Boolean(virtualIp.value) &&
    Boolean(status.value.network_name)
  ))
  const onlineNodes = computed(() => status.value.nodes.filter(node => node.online).length)

  watch(networkName, value => {
    try { localStorage.setItem(NETWORK_KEY, value) } catch {}
  })
  watch(port, value => {
    try { localStorage.setItem(PORT_KEY, String(value)) } catch {}
    addressCheck.value = null
  })
  watch(virtualIp, () => {
    addressCheck.value = null
  })

  async function refresh(probeNodes = false) {
    if (loading.value) return
    loading.value = true
    try {
      const next = await radminGetStatus(probeNodes)
      status.value = next
      if (next.network_name) networkName.value = next.network_name
      initialized.value = true
      error.value = ''
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause)
    } finally {
      loading.value = false
    }
  }

  async function launch() {
    launching.value = true
    error.value = ''
    try {
      await radminLaunch()
      setTimeout(() => void refresh(false), 1200)
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause)
    } finally {
      launching.value = false
    }
  }

  async function openDownload() {
    try {
      await openUrl(status.value.download_url)
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause)
    }
  }

  async function checkAddress() {
    if (!virtualIp.value || !port.value) return
    checking.value = true
    try {
      addressCheck.value = await radminCheckMinecraft(virtualIp.value, port.value)
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause)
    } finally {
      checking.value = false
    }
  }

  async function copy(text: string, key: string) {
    if (!text) return
    try {
      await navigator.clipboard.writeText(text)
      copied.value = key
      if (copyTimer) clearTimeout(copyTimer)
      copyTimer = setTimeout(() => { copied.value = '' }, 1800)
    } catch {
      error.value = '复制失败，请手动选择文本复制'
    }
  }

  function copyInvite() {
    const lines = [
      '【ZTY · Radmin 联机】',
      `网络名称：${networkName.value || '在 Radmin 中查看'}`,
      `网络密码：${networkPassword.value || '在 Radmin 中查看'}`,
      `加入同一 Radmin 网络后，Minecraft 连接：${address.value || '等待获取本机虚拟 IP'}`,
      '房主需先对局域网开放，并保持游戏与 Radmin 在线。',
    ]
    return copy(lines.join('\n'), 'invite')
  }

  function handleVisibility() {
    if (document.visibilityState === 'visible') void refresh(false)
  }

  onMounted(() => {
    void refresh(false)
    timer = setInterval(() => {
      if (document.visibilityState === 'visible' && status.value.installed) void refresh(false)
    }, 10000)
    document.addEventListener('visibilitychange', handleVisibility)
  })

  onUnmounted(() => {
    if (timer) clearInterval(timer)
    if (copyTimer) clearTimeout(copyTimer)
    document.removeEventListener('visibilitychange', handleVisibility)
  })

  return {
    status,
    loading,
    initialized,
    launching,
    checking,
    error,
    networkName,
    networkPassword,
    showPassword,
    port,
    addressCheck,
    copied,
    virtualIp,
    address,
    ready,
    onlineNodes,
    refresh,
    launch,
    openDownload,
    checkAddress,
    copy,
    copyInvite,
  }
}
