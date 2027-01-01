<template>
  <div class="pcl-page">
    <!-- ===== 账号列表 ===== -->
    <section class="pcl-card">
      <div class="pcl-card-head-row">
        <h2 class="pcl-card-title"><i class="pi pi-id-card"></i>账号管理</h2>
        <div class="pcl-head-actions">
          <button type="button" class="pcl-mini-btn" :disabled="busy !== null" @click="reload">
            <i :class="busy === 'reload' ? 'pi pi-spin pi-spinner' : 'pi pi-refresh'"></i>
            刷新
          </button>
          <button type="button" class="pcl-mini-btn primary" @click="openAdd">
            <i class="pi pi-plus"></i>
            添加账号
          </button>
        </div>
      </div>

      <p v-if="message.text" class="pcl-hint" :class="message.kind">{{ message.text }}</p>
      <p v-if="accountStore.error" class="pcl-hint error">{{ accountStore.error }}</p>

      <div v-if="accountStore.loading && !accountStore.accounts.length" class="pcl-empty">
        正在读取账号列表…
      </div>

      <div v-else-if="accountStore.accounts.length" class="pcl-account-list">
        <div
          v-for="account in accountStore.accounts"
          :key="accountKey(account)"
          class="pcl-account"
          :class="{ active: isActive(account), 'needs-relogin': account.needs_relogin }"
        >
          <div class="pcl-account-avatar">
            <img v-if="account.avatarUrl" :src="account.avatarUrl" alt="" @error="onAvatarError(account)" />
            <i v-else class="pi pi-user"></i>
          </div>

          <div class="pcl-account-main">
            <div class="pcl-account-name-row">
              <strong>{{ account.username || account.name || '未命名' }}</strong>
              <span class="pcl-tag" :class="typeClass(account)">{{ typeLabel(account) }}</span>
              <span v-if="isActive(account)" class="pcl-tag on">当前使用</span>
              <span v-if="isExpired(account)" class="pcl-tag warn">登录已过期</span>
              <span v-if="account.needs_relogin" class="pcl-tag warn" title="本地令牌已丢失, 需要重新登录一次">需重新登录</span>
            </div>
            <small class="pcl-account-sub">
              {{ account.uuid }}
              <template v-if="account.server_url"> · {{ account.server_name || account.server_url }}</template>
            </small>
            <small v-if="account.expires_at" class="pcl-account-sub">
              有效期至 {{ formatTime(account.expires_at) }}
            </small>
          </div>

          <div class="pcl-account-actions">
            <button
              v-if="!isActive(account) && !account.needs_relogin"
              type="button"
              class="pcl-mini-btn"
              :disabled="busy === 'select:' + accountKey(account)"
              @click="setActive(account)"
            >
              <i
                :class="busy === 'select:' + accountKey(account) ? 'pi pi-spin pi-spinner' : 'pi pi-check'"
              ></i>
              设为当前
            </button>
            <button
              v-if="canRefresh(account)"
              type="button"
              class="pcl-mini-btn"
              :disabled="busy === 'refresh:' + accountKey(account)"
              @click="refresh(account)"
            >
              <i
                :class="busy === 'refresh:' + accountKey(account) ? 'pi pi-spin pi-spinner' : 'pi pi-sync'"
              ></i>
              刷新登录
            </button>
            <button
              type="button"
              class="pcl-mini-btn danger"
              :disabled="busy === 'delete:' + accountKey(account)"
              @click="remove(account)"
            >
              <i
                :class="busy === 'delete:' + accountKey(account) ? 'pi pi-spin pi-spinner' : 'pi pi-trash'"
              ></i>
              删除
            </button>
          </div>
        </div>
      </div>

      <p v-else class="pcl-empty">还没有添加任何账号，点右上角「添加账号」开始</p>
    </section>

    <!-- ===== 离线账号表单（内联，不用弹窗） ===== -->
    <section v-if="mode === 'offline'" class="pcl-card">
      <div class="pcl-card-head-row">
        <h2 class="pcl-card-title"><i class="pi pi-user-plus"></i>添加离线账号</h2>
        <button type="button" class="pcl-mini-btn" @click="closeAdd">
          <i class="pi pi-times"></i>
          取消
        </button>
      </div>
      <p class="pcl-hint">
        离线账号不需要密码，用户名将决定游戏内 UUID（同名账号 UUID 固定）。登录正版服务器需购买正版。
      </p>
      <div class="pcl-row">
        <span class="pcl-label">用户名</span>
        <input
          v-model="offlineName"
          class="pcl-input"
          type="text"
          maxlength="16"
          placeholder="3~16 位字母、数字或下划线"
          @keyup.enter="submitOffline"
        />
        <button
          type="button"
          class="pcl-mini-btn primary"
          :disabled="busy === 'offline'"
          @click="submitOffline"
        >
          <i :class="busy === 'offline' ? 'pi pi-spin pi-spinner' : 'pi pi-check'"></i>
          创建
        </button>
      </div>
    </section>

    <!-- ===== 微软账号（设备码） ===== -->
    <section v-if="mode === 'microsoft'" class="pcl-card">
      <div class="pcl-card-head-row">
        <h2 class="pcl-card-title"><i class="pi pi-microsoft"></i>登录正版账号</h2>
        <button type="button" class="pcl-mini-btn" @click="closeAdd">
          <i class="pi pi-times"></i>
          取消
        </button>
      </div>

      <template v-if="msPhase === 'idle'">
        <p class="pcl-hint">点击开始后会给出一个验证码，在浏览器里输入即可完成登录。</p>
        <button type="button" class="pcl-mini-btn primary" :disabled="busy === 'ms-start'" @click="startMsLogin">
          <i :class="busy === 'ms-start' ? 'pi pi-spin pi-spinner' : 'pi pi-sign-in'"></i>
          开始登录
        </button>
      </template>

      <template v-else-if="msPhase === 'waiting'">
        <p class="pcl-hint">请打开下面的页面并输入验证码，完成后这里会自动继续。</p>
        <div class="pcl-code-box">
          <span class="pcl-code">{{ msCode.user_code }}</span>
          <button type="button" class="pcl-mini-btn" @click="copyCode">
            <i class="pi pi-copy"></i>
            复制
          </button>
        </div>
        <div class="pcl-row">
          <span class="pcl-label">验证地址</span>
          <span class="pcl-link" @click="openVerifyUrl">{{ msCode.verification_uri }}</span>
          <button type="button" class="pcl-mini-btn" :disabled="busy === 'ms-cancel'" @click="cancelMsLogin">
            <i class="pi pi-times"></i>
            取消
          </button>
        </div>
        <p class="pcl-hint">{{ msHint }}</p>
      </template>

      <template v-else-if="msPhase === 'done'">
        <p class="pcl-hint">登录成功，账号已加入列表。</p>
        <button type="button" class="pcl-mini-btn primary" @click="closeAdd">
          <i class="pi pi-check"></i>
          完成
        </button>
      </template>

      <template v-else>
        <p class="pcl-hint error">{{ msHint || '登录失败' }}</p>
        <button type="button" class="pcl-mini-btn" @click="resetMsLogin">
          <i class="pi pi-refresh"></i>
          重试
        </button>
      </template>
    </section>

    <!-- ===== 皮肤站账号 ===== -->
    <section v-if="mode === 'yggdrasil'" class="pcl-card">
      <div class="pcl-card-head-row">
        <h2 class="pcl-card-title"><i class="pi pi-globe"></i>登录皮肤站账号</h2>
        <button type="button" class="pcl-mini-btn" @click="closeAdd">
          <i class="pi pi-times"></i>
          取消
        </button>
      </div>
      <p class="pcl-hint">支持 Blessing Skin Server / LittleSkin 等第三方 Yggdrasil 皮肤站。</p>

      <div class="pcl-row">
        <span class="pcl-label">常用站</span>
        <button
          v-for="preset in yggPresets"
          :key="preset.url"
          type="button"
          class="pcl-mini-btn"
          :class="{ primary: ygg.server_url === preset.url }"
          @click="ygg.server_url = preset.url"
        >
          {{ preset.name }}
        </button>
      </div>

      <div class="pcl-row">
        <span class="pcl-label">站点地址</span>
        <input
          v-model="ygg.server_url"
          class="pcl-input"
          type="text"
          placeholder="https://littleskin.cn"
          :disabled="busy === 'ygg'"
        />
      </div>
      <div class="pcl-row">
        <span class="pcl-label">用户名</span>
        <input
          v-model="ygg.username"
          class="pcl-input"
          type="text"
          placeholder="用户名或邮箱"
          :disabled="busy === 'ygg'"
        />
      </div>
      <div class="pcl-row">
        <span class="pcl-label">密码</span>
        <input
          v-model="ygg.password"
          class="pcl-input"
          type="password"
          placeholder="密码"
          :disabled="busy === 'ygg'"
          @keyup.enter="submitYgg"
        />
        <button type="button" class="pcl-mini-btn primary" :disabled="busy === 'ygg'" @click="submitYgg">
          <i :class="busy === 'ygg' ? 'pi pi-spin pi-spinner' : 'pi pi-sign-in'"></i>
          登录
        </button>
      </div>
      <p v-if="yggError" class="pcl-hint error">{{ yggError }}</p>
    </section>

    <!-- ===== 选择账号类型 ===== -->
    <div v-if="mode === 'pick'" class="pcl-tool-mask" @click.self="mode = null">
      <div class="pcl-tool-modal">
        <div class="pcl-tool-modal-head">
          <h3><i class="pi pi-plus"></i>添加账号</h3>
          <button type="button" title="关闭" @click="mode = null">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="pcl-tool-modal-body">
          <div class="pcl-type-list">
            <button type="button" class="pcl-type" @click="mode = 'microsoft'">
              <i class="pi pi-microsoft"></i>
              <span class="pcl-type-text">
                <strong>正版账号</strong>
                <small>Microsoft 账号，可进入正版服务器</small>
              </span>
            </button>
            <button type="button" class="pcl-type" @click="mode = 'yggdrasil'">
              <i class="pi pi-globe"></i>
              <span class="pcl-type-text">
                <strong>皮肤站账号</strong>
                <small>第三方 Yggdrasil 认证，支持自定义皮肤</small>
              </span>
            </button>
            <button type="button" class="pcl-type" @click="mode = 'offline'">
              <i class="pi pi-user"></i>
              <span class="pcl-type-text">
                <strong>离线账号</strong>
                <small>仅本地使用，不需要密码</small>
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- ===== 删除确认 ===== -->
    <div v-if="confirmVisible" class="pcl-confirm-mask" @click.self="answerConfirm(false)">
      <div class="pcl-confirm">
        <p>{{ confirmText }}</p>
        <div class="pcl-confirm-actions">
          <button type="button" class="pcl-mini-btn" @click="answerConfirm(false)">取消</button>
          <button type="button" class="pcl-mini-btn danger" @click="answerConfirm(true)">删除</button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { open as openExternal } from '@tauri-apps/plugin-shell'
import {
  generateOfflineUuid,
  msaCancelLogin,
  msaDeviceLoginPoll,
  msaDeviceLoginStart,
  yggdrasilLogin,
  type DeviceCodeInfo
} from '@/api'
import { useAccountStore, isAccountSessionExpired, type Account } from '@/stores/account'

const accountStore = useAccountStore()
const route = useRoute()

/** null = 没有进行中的表单; pick = 正在选类型 */
type Mode = 'pick' | 'offline' | 'microsoft' | 'yggdrasil' | null
const mode = ref<Mode>(null)

/** 当前正在跑的操作标识, 用来禁用按钮并显示 spinner */
const busy = ref<string | null>(null)

const message = reactive<{ text: string; kind: 'ok' | 'error' }>({ text: '', kind: 'ok' })

const offlineName = ref('')

const yggPresets = [
  { name: 'LittleSkin', url: 'https://littleskin.cn' },
  { name: 'Blessing Skin', url: 'https://skin.example.com' }
]
const ygg = reactive({ server_url: '', username: '', password: '' })
const yggError = ref('')

const msPhase = ref<'idle' | 'waiting' | 'done' | 'error'>('idle')
const msCode = ref<DeviceCodeInfo>({
  user_code: '',
  verification_uri: '',
  expires_in: 0,
  interval: 5,
  message: ''
})
const msHint = ref('')
let msTimer: number | null = null

function accountKey(account: Account) {
  // 皮肤站账号可能同名不同站, 用 server_url 参与去重
  return account.account_type === 'yggdrasil'
    ? `${account.server_url || ''}#${account.uuid}`
    : account.uuid
}

function isActive(account: Account) {
  if (account.account_type === 'yggdrasil') {
    const selected = accountStore.selectedAccount
    return Boolean(
      account.is_selected ||
      account.active ||
      (selected && selected.account_type === 'yggdrasil' && selected.uuid === account.uuid)
    )
  }
  return Boolean(account.is_selected || account.active)
}

function isExpired(account: Account) {
  return isAccountSessionExpired(account)
}

function canRefresh(account: Account) {
  if (account.account_type === 'microsoft') return true
  if (account.account_type === 'yggdrasil') return Boolean(account.server_url)
  return false
}

function typeLabel(account: Account) {
  if (account.account_type === 'microsoft') return '正版'
  if (account.account_type === 'yggdrasil') return '皮肤站'
  return '离线'
}

function typeClass(account: Account) {
  if (account.account_type === 'microsoft') return 'ms'
  if (account.account_type === 'yggdrasil') return 'ygg'
  return 'offline'
}

function formatTime(value?: string | null) {
  if (!value) return '永久'
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return String(value)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(
    date.getHours()
  )}:${pad(date.getMinutes())}`
}

function onAvatarError(account: Account) {
  account.avatarUrl = undefined
}

function setMessage(text: string, kind: 'ok' | 'error' = 'ok') {
  message.text = text
  message.kind = kind
}

function errorText(e: unknown, fallback: string) {
  if (e instanceof Error && e.message) return e.message
  if (typeof e === 'string' && e) return e
  return fallback
}

async function reload() {
  if (busy.value) return
  busy.value = 'reload'
  try {
    await accountStore.loadAccounts()
    setMessage('账号列表已刷新')
  } catch (e) {
    setMessage(errorText(e, '刷新账号列表失败'), 'error')
  } finally {
    busy.value = null
  }
}

async function setActive(account: Account) {
  const key = accountKey(account)
  busy.value = `select:${key}`
  try {
    await accountStore.setActiveAccount(account.id ?? account.uuid)
    accountStore.selectAccount(account.id ?? account.uuid)
    setMessage(`已切换到 ${account.username || account.name || '账号'}`)
  } catch (e) {
    setMessage(errorText(e, '切换账号失败'), 'error')
  } finally {
    busy.value = null
  }
}

async function refresh(account: Account) {
  const key = accountKey(account)
  busy.value = `refresh:${key}`
  try {
    const ok =
      account.account_type === 'microsoft'
        ? await accountStore.refreshMsAccount(account.uuid)
        : await accountStore.refreshYggdrasilAccount(account.server_url || '', account.uuid)
    setMessage(
      ok ? '登录状态已刷新' : '刷新失败，可能需要重新登录',
      ok ? 'ok' : 'error'
    )
  } catch (e) {
    setMessage(errorText(e, '刷新登录失败'), 'error')
  } finally {
    busy.value = null
  }
}

async function remove(account: Account) {
  const name = account.username || account.name || '该账号'
  const confirmed = await requestConfirm(name)
  if (!confirmed) return
  const key = accountKey(account)
  busy.value = `delete:${key}`
  try {
    await accountStore.deleteAccount(account.id ?? account.uuid)
    setMessage(`已删除 ${name}`)
  } catch (e) {
    setMessage(errorText(e, '删除账号失败'), 'error')
  } finally {
    busy.value = null
  }
}

/** 删除前确认。沿用页面内联确认框, 避免依赖全局 ConfirmDialog 的挂载位置。 */
const pendingConfirm = ref<((value: boolean) => void) | null>(null)
const confirmVisible = ref(false)
const confirmText = ref('')

async function requestConfirm(name: string): Promise<boolean> {
  confirmText.value = `确定要删除账号「${name}」吗？删除后需要重新登录。`
  confirmVisible.value = true
  return await new Promise<boolean>((resolve) => {
    pendingConfirm.value = resolve
  })
}

function answerConfirm(value: boolean) {
  confirmVisible.value = false
  const resolve = pendingConfirm.value
  pendingConfirm.value = null
  resolve?.(value)
}

function openAdd() {
  setMessage('')
  mode.value = 'pick'
}

function closeAdd() {
  cancelMsLogin()
  mode.value = null
  offlineName.value = ''
  ygg.server_url = ''
  ygg.username = ''
  ygg.password = ''
  yggError.value = ''
  msPhase.value = 'idle'
  msHint.value = ''
}

async function submitOffline() {
  const name = offlineName.value.trim()
  if (!/^[A-Za-z0-9_]{3,16}$/.test(name)) {
    setMessage('用户名需为 3~16 位字母、数字或下划线', 'error')
    return
  }
  busy.value = 'offline'
  try {
    // 离线 UUID 统一由后端按 MD5("OfflinePlayer:" + name) 生成, 与游戏内一致
    const uuid = await generateOfflineUuid(name)
    await accountStore.saveAccount({
      account_type: 'offline',
      type: 'offline',
      username: name,
      name,
      uuid,
      is_selected: accountStore.accounts.length === 0,
      created_at: new Date().toISOString()
    } as Account)
    offlineName.value = ''
    mode.value = null
    setMessage(`离线账号 ${name} 已添加`)
  } catch (e) {
    setMessage(errorText(e, '添加离线账号失败'), 'error')
  } finally {
    busy.value = null
  }
}

function copyCode() {
  const code = msCode.value.user_code
  if (!code) return
  void navigator.clipboard
    .writeText(code)
    .then(() => setMessage('验证码已复制'))
    .catch(() => setMessage('复制失败，请手动抄写', 'error'))
}

function openVerifyUrl() {
  const url = msCode.value.verification_uri
  if (!url) return
  void openExternal(url).catch(() => {
    setMessage('无法打开浏览器，请手动访问该地址', 'error')
  })
}

function stopMsPolling() {
  if (msTimer !== null) {
    window.clearInterval(msTimer)
    msTimer = null
  }
}

async function startMsLogin() {
  busy.value = 'ms-start'
  msHint.value = ''
  try {
    const code = await msaDeviceLoginStart()
    msCode.value = code
    msPhase.value = 'waiting'
    msHint.value = code.message || '等待授权…'
    stopMsPolling()
    // 后端也可能给出建议间隔, 至少 3 秒, 避免打爆接口
    const interval = Math.max(3, code.interval || 5) * 1000
    msTimer = window.setInterval(() => {
      void pollMsLogin()
    }, interval)
  } catch (e) {
    msPhase.value = 'error'
    msHint.value = errorText(e, '无法获取验证码')
  } finally {
    busy.value = null
  }
}

async function pollMsLogin() {
  if (msPhase.value !== 'waiting') return
  try {
    const result = await msaDeviceLoginPoll()
    if (!result.done) {
      if (result.expires_in !== undefined) msHint.value = `等待授权…（剩余约 ${result.expires_in} 秒）`
      return
    }
    stopMsPolling()
    if (result.account) {
      msPhase.value = 'done'
      setMessage(`${result.account.username} 登录成功`)
      await accountStore.loadAccounts()
    } else {
      msPhase.value = 'error'
      msHint.value = result.error || '登录未完成'
    }
  } catch (e) {
    stopMsPolling()
    msPhase.value = 'error'
    msHint.value = errorText(e, '轮询登录状态失败')
  }
}

async function cancelMsLogin() {
  stopMsPolling()
  if (msPhase.value === 'waiting') {
    busy.value = 'ms-cancel'
    try {
      await msaCancelLogin()
    } catch {
      // 取消失败不影响前端关表单
    } finally {
      busy.value = null
    }
  }
}

function resetMsLogin() {
  stopMsPolling()
  msPhase.value = 'idle'
  msHint.value = ''
}

async function submitYgg() {
  yggError.value = ''
  if (!ygg.server_url.trim()) {
    yggError.value = '请输入皮肤站地址'
    return
  }
  if (!ygg.username.trim()) {
    yggError.value = '请输入用户名或邮箱'
    return
  }
  if (!ygg.password) {
    yggError.value = '请输入密码'
    return
  }
  busy.value = 'ygg'
  try {
    const result = await yggdrasilLogin(ygg.server_url.trim(), ygg.username.trim(), ygg.password)
    if (result.success && result.account) {
      await accountStore.loadAccounts()
      setMessage(`皮肤站账号 ${result.account.username} 已登录`)
      closeAdd()
    } else {
      yggError.value = result.error || '登录失败，请检查站点地址、用户名和密码'
    }
  } catch (e) {
    yggError.value = errorText(e, '网络请求失败')
  } finally {
    busy.value = null
  }
}

// 从启动页带 ?type=xxx 过来时直接展开对应表单
watch(
  () => route.query.type,
  (type) => {
    if (mode.value || typeof type !== 'string' || !type) return
    if (type === 'offline' || type === 'microsoft' || type === 'yggdrasil') {
      mode.value = type
    }
  },
  { immediate: true }
)

onMounted(async () => {
  if (!accountStore.accounts.length && !accountStore.loading) {
    await accountStore.loadAccounts().catch((e) => {
      setMessage(errorText(e, '读取账号列表失败'), 'error')
    })
  }
})

onUnmounted(() => {
  stopMsPolling()
  answerConfirm(false)
})
</script>

<style scoped>
.pcl-page {
  display: flex;
  flex-direction: column;
  gap: 12px;
  max-width: 900px;
}

.pcl-card {
  padding: 16px 18px;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-card-head-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 10px;
}

.pcl-card-title {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-card-title i {
  color: #1370f3;
}

.pcl-head-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}

.pcl-hint {
  margin: 0 0 10px;
  font-size: 12.5px;
  color: #8c8c8c;
  line-height: 1.6;
}

.pcl-hint.ok {
  color: #2f9e44;
}

.pcl-hint.error {
  color: #e03131;
}

.pcl-empty {
  margin: 10px 0;
  font-size: 12.5px;
  color: #8c8c8c;
}

/* ===== 账号卡片 ===== */
.pcl-account-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.pcl-account {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
  border: 1px solid #eef4fc;
  border-radius: 4px;
  background: #fff;
  transition: border-color 0.15s, background 0.15s;
}

.pcl-account:hover {
  border-color: #cfe1f5;
  background: #f8fbff;
}

.pcl-account.active {
  border-color: #4890f5;
  background: #f3f8ff;
}

.pcl-account.needs-relogin {
  opacity: 0.72;
}

.pcl-account-avatar {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 40px;
  width: 40px;
  height: 40px;
  overflow: hidden;
  border-radius: 3px;
  background: #eaf2fe;
  color: #96c0f9;
  font-size: 18px;
}

.pcl-account-avatar img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  image-rendering: pixelated;
}

.pcl-account-main {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.pcl-account-name-row {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}

.pcl-account-name-row strong {
  font-size: 13.5px;
  color: #343d4a;
}

.pcl-account-sub {
  overflow: hidden;
  font-size: 11.5px;
  color: #9aa4b2;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pcl-tag {
  padding: 0 5px;
  border: 1px solid #d6e6f7;
  border-radius: 2px;
  background: #f2f3f5;
  color: #6b7280;
  font-size: 10.5px;
  line-height: 16px;
}

.pcl-tag.ms {
  border-color: #cfe1f5;
  background: #eaf2fe;
  color: #1370f3;
}

.pcl-tag.ygg {
  border-color: #cdeedd;
  background: #eafaf1;
  color: #2f9e44;
}

.pcl-tag.on {
  border-color: #4890f5;
  background: #1370f3;
  color: #fff;
}

.pcl-tag.warn {
  border-color: #ffd8a8;
  background: #fff4e6;
  color: #e8590c;
}

.pcl-account-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  justify-content: flex-end;
}

/* ===== 表单行 ===== */
.pcl-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
  flex-wrap: wrap;
}

.pcl-label {
  flex: 0 0 62px;
  font-size: 12.5px;
  color: #6b7280;
}

.pcl-input {
  flex: 1;
  min-width: 160px;
  height: 28px;
  padding: 0 8px;
  border: 1px solid #d6e6f7;
  border-radius: 3px;
  outline: none;
  background: #fff;
  color: #343d4a;
  font-family: inherit;
  font-size: 12.5px;
}

.pcl-input:focus {
  border-color: #4890f5;
}

.pcl-link {
  flex: 1;
  overflow: hidden;
  color: #1370f3;
  font-size: 12.5px;
  text-overflow: ellipsis;
  white-space: nowrap;
  cursor: pointer;
}

.pcl-link:hover {
  text-decoration: underline;
}

/* ===== 设备码 ===== */
.pcl-code-box {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
  padding: 8px 10px;
  border: 1px dashed #cfe1f5;
  border-radius: 4px;
  background: #f8fbff;
}

.pcl-code {
  color: #1370f3;
  font-family: var(--font-mono, monospace);
  font-size: 20px;
  font-weight: 700;
  letter-spacing: 2px;
}

/* ===== 按钮 ===== */
.pcl-mini-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  height: 28px;
  padding: 0 9px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #1370f3;
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
}

.pcl-mini-btn:hover:not(:disabled) {
  background: #f3f8ff;
  border-color: #4890f5;
}

.pcl-mini-btn.primary {
  border-color: #4890f5;
  background: #1370f3;
  color: #fff;
}

.pcl-mini-btn.primary:hover:not(:disabled) {
  background: #0f62d6;
}

.pcl-mini-btn.danger {
  border-color: #ffc9c9;
  color: #e03131;
}

.pcl-mini-btn.danger:hover:not(:disabled) {
  background: #fff5f5;
  border-color: #ff8787;
}

.pcl-mini-btn:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

/* ===== 类型选择弹窗 ===== */
.pcl-tool-mask {
  position: fixed;
  inset: 0;
  z-index: 60;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(20, 30, 45, 0.35);
}

.pcl-tool-modal {
  width: min(440px, 92vw);
  overflow: hidden;
  border-radius: 4px;
  background: #fff;
  box-shadow: 0 12px 32px rgba(20, 40, 80, 0.2);
}

.pcl-tool-modal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 14px;
  border-bottom: 1px solid #eef4fc;
}

.pcl-tool-modal-head h3 {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  font-size: 14px;
  color: #343d4a;
}

.pcl-tool-modal-head h3 i {
  color: #1370f3;
}

.pcl-tool-modal-head > button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border: none;
  border-radius: 3px;
  background: transparent;
  color: #8c8c8c;
  cursor: pointer;
}

.pcl-tool-modal-head > button:hover {
  background: #f2f3f5;
  color: #343d4a;
}

.pcl-tool-modal-body {
  padding: 14px;
}

.pcl-type-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.pcl-type {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid #eef4fc;
  border-radius: 4px;
  background: #fff;
  text-align: left;
  cursor: pointer;
}

.pcl-type:hover {
  border-color: #4890f5;
  background: #f3f8ff;
}

.pcl-type > i {
  color: #1370f3;
  font-size: 17px;
}

.pcl-type-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.pcl-type-text strong {
  font-size: 13px;
  color: #343d4a;
}

.pcl-type-text small {
  font-size: 11.5px;
  color: #8c8c8c;
}

/* ===== 确认框 ===== */
.pcl-confirm-mask {
  position: fixed;
  inset: 0;
  z-index: 70;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(20, 30, 45, 0.35);
}

.pcl-confirm {
  width: min(360px, 90vw);
  padding: 16px 18px;
  border-radius: 4px;
  background: #fff;
  box-shadow: 0 12px 32px rgba(20, 40, 80, 0.2);
}

.pcl-confirm p {
  margin: 0 0 14px;
  font-size: 13px;
  color: #343d4a;
  line-height: 1.7;
}

.pcl-confirm-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
