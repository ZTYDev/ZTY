import { ref, computed } from 'vue'
import * as api from '@/api'
import { openInternalBrowser } from '@/api/browser'

/**
 * 登录有效期到期后的「主动重新登录」流程
 *
 * 背景: 正版（微软）与皮肤站账号的登录状态有硬性有效期（设置里可选 7/14/30/90 天或永不过期）。
 * 到期后后端会拒绝静默续期，所以启动游戏前必须让用户重新登录一次：
 * 这里把「微软设备码登录」和「皮肤站密码登录」封装成同一套状态机，
 * 由首页 / 版本页在启动游戏前调用 `ensureSession()`，成功后继续原来的启动流程。
 */

export type ReloginPhase =
  | 'idle'
  /** 正在向后端申请设备码 */
  | 'starting'
  /** 等待用户在浏览器中输入验证码 */
  | 'device_waiting'
  /** 等待用户输入皮肤站密码 */
  | 'password'
  | 'success'
  | 'error'

export interface ReloginAccount {
  account_type?: string
  uuid: string
  username?: string
  server_url?: string
  server_name?: string
}

export function useAccountRelogin() {
  const visible = ref(false)
  const phase = ref<ReloginPhase>('idle')
  const account = ref<ReloginAccount | null>(null)
  const error = ref('')
  /** 正在等待解决的 Promise（resolve(true) 表示登录成功，可以继续启动） */
  let pending: ((ok: boolean) => void) | null = null

  // ---- 微软设备码 ----
  const deviceCode = ref<api.DeviceCodeInfo | null>(null)
  const deviceRemain = ref(0)
  const verifying = ref(false)
  let countdownTimer: number | null = null
  let pollTimer: number | null = null
  let pollBusy = false

  // ---- 皮肤站密码 ----
  const yggServerUrl = ref('')
  const yggUsername = ref('')
  const yggPassword = ref('')
  const yggSubmitting = ref(false)

  const isMicrosoft = computed(() => account.value?.account_type === 'microsoft')
  const isYggdrasil = computed(() => account.value?.account_type === 'yggdrasil')

  function stopTimers() {
    if (countdownTimer !== null) {
      clearInterval(countdownTimer)
      countdownTimer = null
    }
    if (pollTimer !== null) {
      clearInterval(pollTimer)
      pollTimer = null
    }
    pollBusy = false
  }

  function resetState() {
    stopTimers()
    phase.value = 'idle'
    error.value = ''
    deviceCode.value = null
    deviceRemain.value = 0
    verifying.value = false
    yggPassword.value = ''
    yggSubmitting.value = false
  }

  /**
   * 检查账号登录状态，必要时拉起重新登录流程
   * @returns true 表示可以继续启动（没过期或刚登录成功），false 表示用户取消 / 登录失败
   */
  async function ensureSession(target: ReloginAccount | null | undefined): Promise<boolean> {
    const accountType = target?.account_type
    if (!target || (accountType !== 'microsoft' && accountType !== 'yggdrasil')) {
      return true
    }
    let status: api.AccountSessionStatus
    try {
      status = await api.getAccountSessionStatus(
        accountType,
        target.uuid,
        target.server_url ?? null
      )
    } catch (e) {
      // 查不到状态不阻断启动（例如账号刚被删除，后续取令牌会给出准确错误）
      console.warn('查询登录有效期失败:', e)
      return true
    }
    if (!status.expired) return true

    account.value = target
    resetState()
    visible.value = true
    error.value = ''
    const ok = await new Promise<boolean>((resolve) => {
      pending = resolve
    })
    return ok
  }

  function settle(ok: boolean) {
    const resolve = pending
    pending = null
    visible.value = false
    stopTimers()
    resolve?.(ok)
  }

  /** 登录成功后统一收尾：刷新账号列表并继续启动 */
  async function finishSuccess() {
    phase.value = 'success'
    try {
      const store = await import('@/stores/account')
      await store.useAccountStore().loadAccounts()
    } catch (e) {
      console.warn('刷新账号列表失败:', e)
    }
    // 给用户一瞬间看到「登录成功」，然后继续启动
    setTimeout(() => settle(true), 600)
  }

  // ==================== 微软设备码 ====================

  async function startMicrosoft() {
    phase.value = 'starting'
    error.value = ''
    try {
      const info = await api.msaDeviceLoginStart()
      deviceCode.value = info
      deviceRemain.value = info.expires_in
      phase.value = 'device_waiting'
      countdownTimer = window.setInterval(() => {
        if (deviceRemain.value > 0) deviceRemain.value--
      }, 1000)
      await pollMicrosoft(info.interval || 5)
    } catch (e) {
      error.value = (e as Error).message || '获取验证码失败'
      phase.value = 'error'
    }
  }

  async function pollMicrosoft(intervalSec: number) {
    if (pollTimer !== null) clearInterval(pollTimer)
    const tick = async () => {
      if (pollBusy) return
      pollBusy = true
      try {
        const result = await api.msaDeviceLoginPoll()
        if (result.done) {
          stopTimers()
          if (result.account) {
            await finishSuccess()
          } else {
            error.value = result.error || '授权失败'
            phase.value = 'error'
          }
        }
      } catch (e) {
        console.warn('轮询登录状态失败:', e)
      } finally {
        pollBusy = false
      }
    }
    await tick()
    if (visible.value && phase.value === 'device_waiting') {
      pollTimer = window.setInterval(tick, intervalSec * 1000)
    }
  }

  async function copyCode() {
    if (!deviceCode.value) return
    try {
      await navigator.clipboard.writeText(deviceCode.value.user_code)
    } catch (e) {
      console.warn('复制验证码失败:', e)
    }
  }

  /** 重新把验证码页面拉回前台（用户可能已经关掉浏览器窗口） */
  async function reopenVerification() {
    if (!deviceCode.value) return
    try {
      openInternalBrowser(deviceCode.value.verification_uri)
    } catch (e) {
      console.warn('打开验证页面失败:', e)
    }
  }

  // ==================== 皮肤站密码 ====================

  function beginYggdrasilPassword() {
    yggServerUrl.value = account.value?.server_url || ''
    yggUsername.value = account.value?.username || ''
    yggPassword.value = ''
    error.value = ''
    phase.value = 'password'
  }

  async function submitYggdrasil() {
    if (yggSubmitting.value) return
    if (!yggServerUrl.value.trim() || !yggUsername.value.trim() || !yggPassword.value) {
      error.value = '请填写皮肤站地址、用户名和密码'
      return
    }
    yggSubmitting.value = true
    error.value = ''
    try {
      const result = await api.yggdrasilLogin(
        yggServerUrl.value.trim(),
        yggUsername.value.trim(),
        yggPassword.value
      )
      if (result.success && result.account) {
        await finishSuccess()
      } else {
        error.value = result.error || '登录失败'
        phase.value = 'error'
      }
    } catch (e) {
      error.value = (e as Error).message || '登录失败'
      phase.value = 'error'
    } finally {
      yggSubmitting.value = false
    }
  }

  // ==================== 公共 ====================

  function retry() {
    if (!account.value) return
    if (isMicrosoft.value) {
      startMicrosoft()
    } else {
      beginYggdrasilPassword()
    }
  }

  function cancel() {
    stopTimers()
    if (isMicrosoft.value) {
      api.msaCancelLogin().catch(() => {})
    }
    settle(false)
  }

  return {
    visible,
    phase,
    account,
    error,
    deviceCode,
    deviceRemain,
    verifying,
    isMicrosoft,
    isYggdrasil,
    yggServerUrl,
    yggUsername,
    yggPassword,
    yggSubmitting,
    ensureSession,
    startMicrosoft,
    beginYggdrasilPassword,
    submitYggdrasil,
    copyCode,
    reopenVerification,
    retry,
    cancel
  }
}
