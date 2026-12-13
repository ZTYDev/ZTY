<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { useAccountStore, type Account } from '@/stores/account'
import {
  generateOfflineUuid,
  msaBrowserLogin,
  msaCancelLogin,
  msaDeviceLoginPoll,
  msaDeviceLoginStart,
  yggdrasilLogin,
  type DeviceCodeInfo
} from '@/api'

const emit = defineEmits<{
  (e: 'changed'): void
  (e: 'busy', value: boolean): void
  (e: 'ready', value: boolean): void
}>()

const accountStore = useAccountStore()
const accounts = computed(() => accountStore.accounts)

type Method = 'microsoft' | 'yggdrasil' | 'offline'
const open = ref<Method | null>(null)
const busy = ref(false)
const errorText = ref('')

// 微软登录
const device = ref<DeviceCodeInfo | null>(null)
const deviceRemain = ref(0)
let pollTimer: number | null = null
let countdownTimer: number | null = null

// 皮肤站
const ygg = reactive({ serverUrl: 'https://littleskin.cn', username: '', password: '' })

// 离线
const offlineName = ref('')

const brokenAvatars = reactive(new Set<string>())

watch(
  () => accounts.value.length,
  (count) => emit('ready', count > 0),
  { immediate: true }
)

watch(busy, (value) => emit('busy', value))

onMounted(() => {
  accountStore.loadAccounts().catch(() => {})
})

onUnmounted(() => {
  stopDeviceFlow()
  msaCancelLogin().catch(() => {})
})

function isActive(account: Account) {
  return account.uuid === accountStore.activeAccount?.uuid
}

function badgeOf(account: Account) {
  if (account.account_type === 'yggdrasil') return account.server_name || '皮肤站账号'
  if (account.account_type === 'microsoft') return 'Microsoft 正版'
  return '离线账号'
}

function avatarOf(account: Account) {
  return account.avatarUrl || ''
}

function markBroken(uuid: string) {
  brokenAvatars.add(uuid)
}

async function pick(account: Account) {
  if (busy.value) return
  busy.value = true
  try {
    await accountStore.setActiveAccount(account.uuid)
    emit('changed')
  } catch (e) {
    errorText.value = (e as Error).message
  } finally {
    busy.value = false
  }
}

function toggle(method: Method) {
  if (busy.value) return
  errorText.value = ''
  open.value = open.value === method ? null : method
  if (open.value !== 'microsoft') stopDeviceFlow()
}

function setBusy(value: boolean) {
  busy.value = value
}

async function finishLogin() {
  await accountStore.loadAccounts()
  emit('changed')
}

// ===== 微软登录 =====
async function startBrowserLogin() {
  if (busy.value) return
  stopDeviceFlow()
  errorText.value = ''
  setBusy(true)
  try {
    const result = await msaBrowserLogin()
    if (result.success) {
      await finishLogin()
      open.value = null
    } else {
      errorText.value = result.error || '登录失败'
    }
  } catch (e) {
    errorText.value = (e as Error).message || '登录失败'
  } finally {
    setBusy(false)
  }
}

async function startDeviceLogin() {
  if (busy.value) return
  stopDeviceFlow()
  errorText.value = ''
  setBusy(true)
  try {
    const info = await msaDeviceLoginStart()
    device.value = info
    deviceRemain.value = info.expires_in
    countdownTimer = window.setInterval(() => {
      deviceRemain.value = Math.max(0, deviceRemain.value - 1)
    }, 1000)
    schedulePoll(info.interval)
  } catch (e) {
    errorText.value = (e as Error).message || '获取验证码失败'
  } finally {
    setBusy(false)
  }
}

function schedulePoll(intervalSec: number) {
  pollTimer = window.setTimeout(async () => {
    try {
      const result = await msaDeviceLoginPoll()
      if (result.done) {
        stopDeviceFlow()
        if (result.account) {
          await finishLogin()
          open.value = null
        } else {
          errorText.value = result.error || '授权失败'
        }
      } else {
        schedulePoll(result.interval && result.interval > 0 ? result.interval : intervalSec)
      }
    } catch (e) {
      stopDeviceFlow()
      errorText.value = (e as Error).message || '轮询失败'
    }
  }, intervalSec * 1000)
}

function stopDeviceFlow() {
  if (pollTimer !== null) {
    clearTimeout(pollTimer)
    pollTimer = null
  }
  if (countdownTimer !== null) {
    clearInterval(countdownTimer)
    countdownTimer = null
  }
  device.value = null
  deviceRemain.value = 0
}

function cancelDeviceLogin() {
  stopDeviceFlow()
  msaCancelLogin().catch(() => {})
}

// ===== 皮肤站登录 =====
async function submitYggdrasil() {
  if (busy.value) return
  if (!ygg.serverUrl.trim() || !ygg.username.trim() || !ygg.password) {
    errorText.value = '请填写皮肤站地址、账号与密码'
    return
  }
  errorText.value = ''
  setBusy(true)
  try {
    const result = await yggdrasilLogin(ygg.serverUrl.trim(), ygg.username.trim(), ygg.password)
    if (result.success) {
      ygg.password = ''
      await finishLogin()
      open.value = null
    } else {
      errorText.value = result.error || '登录失败，请检查账号密码'
    }
  } catch (e) {
    errorText.value = (e as Error).message || '登录失败'
  } finally {
    setBusy(false)
  }
}

// ===== 离线账号 =====
async function addOffline() {
  const username = offlineName.value.trim()
  if (!username) {
    errorText.value = '请输入玩家名'
    return
  }
  errorText.value = ''
  setBusy(true)
  try {
    const uuid = await generateOfflineUuid(username)
    await accountStore.saveAccount({
      account_type: 'offline',
      username,
      uuid,
      is_selected: accounts.value.length === 0,
      created_at: new Date().toISOString()
    } as Account)
    await accountStore.loadAccounts()
    await accountStore.setActiveAccount(uuid)
    offlineName.value = ''
    emit('changed')
    open.value = null
  } catch (e) {
    errorText.value = (e as Error).message || '添加离线账号失败'
  } finally {
    setBusy(false)
  }
}
</script>

<template>
  <div class="step-stack">
    <section v-if="accounts.length > 0" class="step-section">
      <h2 class="step-heading">已在本机</h2>
      <p class="step-desc">选择一个账号作为默认登录账号。</p>
      <div class="choice-list" role="radiogroup" aria-label="已保存的账号">
        <button
          v-for="account in accounts"
          :key="`${account.account_type}:${account.uuid}`"
          type="button"
          role="radio"
          class="choice"
          :class="{ selected: isActive(account) }"
          :aria-checked="isActive(account)"
          :disabled="busy"
          @click="pick(account)"
        >
          <span class="choice-avatar">
            <img
              v-if="avatarOf(account) && !brokenAvatars.has(account.uuid)"
              :src="avatarOf(account)"
              :alt="account.username"
              @error="markBroken(account.uuid)"
            />
            <span v-else>{{ (account.username || '?').charAt(0).toUpperCase() }}</span>
          </span>
          <span class="choice-main">
            <span class="choice-title">{{ account.username }}</span>
            <span class="choice-sub">{{ badgeOf(account) }}</span>
          </span>
          <i v-if="isActive(account)" class="pi pi-check-circle choice-check"></i>
        </button>
      </div>
    </section>

    <section class="step-section">
      <h2 class="step-heading">{{ accounts.length > 0 ? '再添加一个账号' : '添加账号' }}</h2>
      <p class="step-desc">账号类型与启动器「账号」页保持一致，也可以直接跳过。</p>

      <div class="choice-list">
        <button
          type="button"
          class="choice"
          :class="{ selected: open === 'microsoft' }"
          :disabled="busy && open !== 'microsoft'"
          @click="toggle('microsoft')"
        >
          <span class="choice-icon brand"><i class="pi pi-microsoft"></i></span>
          <span class="choice-main">
            <span class="choice-title">
              Microsoft 账号
              <span class="tag">推荐</span>
            </span>
            <span class="choice-sub">使用拥有 Minecraft: Java Edition 的微软账号登录</span>
          </span>
          <i class="pi pi-angle-right choice-arrow" :class="{ rotated: open === 'microsoft' }"></i>
        </button>
        <div v-if="open === 'microsoft'" class="reveal">
          <div class="inline-actions">
            <button type="button" class="btn btn-primary" :disabled="busy" @click="startBrowserLogin">
              <i :class="busy ? 'pi pi-spin pi-spinner' : 'pi pi-external-link'"></i>
              浏览器登录
            </button>
            <button type="button" class="btn" :disabled="busy" @click="startDeviceLogin">
              <i class="pi pi-key"></i>
              设备码登录
            </button>
          </div>
          <div v-if="device" class="device-box">
            <p class="device-hint">在浏览器打开 <strong>{{ device.verification_uri }}</strong> 并输入下面的代码：</p>
            <div class="device-code">{{ device.user_code }}</div>
            <p class="device-expire">剩余 {{ deviceRemain }} 秒</p>
            <button type="button" class="btn btn-small" @click="cancelDeviceLogin">取消</button>
          </div>
        </div>

        <button
          type="button"
          class="choice"
          :class="{ selected: open === 'yggdrasil' }"
          :disabled="busy && open !== 'yggdrasil'"
          @click="toggle('yggdrasil')"
        >
          <span class="choice-icon"><i class="pi pi-cloud"></i></span>
          <span class="choice-main">
            <span class="choice-title">皮肤站账号</span>
            <span class="choice-sub">LittleSkin 或其他 Yggdrasil 皮肤站</span>
          </span>
          <i class="pi pi-angle-right choice-arrow" :class="{ rotated: open === 'yggdrasil' }"></i>
        </button>
        <div v-if="open === 'yggdrasil'" class="reveal">
          <label class="field">
            <span>皮肤站地址</span>
            <input v-model="ygg.serverUrl" type="text" class="text-input" placeholder="https://littleskin.cn" />
          </label>
          <div class="field-row">
            <label class="field">
              <span>账号或邮箱</span>
              <input v-model="ygg.username" type="text" class="text-input" autocomplete="username" />
            </label>
            <label class="field">
              <span>密码</span>
              <input
                v-model="ygg.password"
                type="password"
                class="text-input"
                autocomplete="current-password"
                @keyup.enter="submitYggdrasil"
              />
            </label>
          </div>
          <div class="inline-actions end">
            <button type="button" class="btn btn-primary" :disabled="busy" @click="submitYggdrasil">
              <i :class="busy ? 'pi pi-spin pi-spinner' : 'pi pi-sign-in'"></i>
              登录
            </button>
          </div>
        </div>

        <button
          type="button"
          class="choice"
          :class="{ selected: open === 'offline' }"
          :disabled="busy && open !== 'offline'"
          @click="toggle('offline')"
        >
          <span class="choice-icon"><i class="pi pi-user"></i></span>
          <span class="choice-main">
            <span class="choice-title">离线账号</span>
            <span class="choice-sub">只填写玩家名，仅能进入允许离线玩家的服务器</span>
          </span>
          <i class="pi pi-angle-right choice-arrow" :class="{ rotated: open === 'offline' }"></i>
        </button>
        <div v-if="open === 'offline'" class="reveal">
          <div class="field-row">
            <label class="field">
              <span>玩家名</span>
              <input
                v-model="offlineName"
                type="text"
                class="text-input"
                maxlength="16"
                placeholder="1-16 位字母、数字或下划线"
                @keyup.enter="addOffline"
              />
            </label>
            <button type="button" class="btn btn-primary field-submit" :disabled="busy" @click="addOffline">
              <i :class="busy ? 'pi pi-spin pi-spinner' : 'pi pi-plus'"></i>
              添加
            </button>
          </div>
        </div>
      </div>

      <p v-if="errorText" class="step-error">{{ errorText }}</p>
    </section>
  </div>
</template>

<style scoped>
.step-stack {
  display: flex;
  flex-direction: column;
  gap: 1.5rem;
}

.step-section {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.step-heading {
  margin: 0;
  font-size: 1rem;
  font-weight: 600;
  color: var(--text-primary);
}

.step-desc {
  margin: 0;
  font-size: 0.86rem;
  color: var(--text-secondary);
}

.choice-list {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  margin-top: 0.25rem;
}

.choice {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  width: 100%;
  padding: 0.7rem 0.9rem;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease, box-shadow 0.15s ease;
}

.choice:hover:not(:disabled) {
  border-color: color-mix(in srgb, var(--primary) 45%, var(--border));
  background: var(--bg-secondary);
}

.choice.selected {
  border-color: var(--primary);
  background: var(--accent-soft);
}

.choice:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.choice-avatar {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 36px;
  flex-shrink: 0;
  border-radius: 8px;
  overflow: hidden;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
  font-weight: 700;
}

.choice-avatar img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  image-rendering: pixelated;
}

.choice-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 36px;
  flex-shrink: 0;
  border-radius: 50%;
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.choice-icon.brand {
  background: var(--primary);
  color: #fff;
}

.choice-main {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1;
  gap: 2px;
}

.choice-title {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  font-size: 0.9rem;
  font-weight: 600;
}

.choice-sub {
  font-size: 0.78rem;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tag {
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
  font-size: 0.68rem;
  font-weight: 600;
}

.choice-check {
  color: var(--primary);
  font-size: 1.05rem;
}

.choice-arrow {
  color: var(--text-muted);
  transition: transform 0.18s ease;
}

.choice-arrow.rotated {
  transform: rotate(90deg);
}

.reveal {
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
  padding: 0.9rem;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-secondary);
  animation: reveal-in 0.22s cubic-bezier(0.22, 1, 0.36, 1);
}

.inline-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.inline-actions.end {
  justify-content: flex-end;
}

.btn {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  padding: 0.45rem 0.8rem;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 0.82rem;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.btn:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.btn:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.btn-primary {
  border-color: transparent;
  background: var(--primary-dark);
  color: #fff;
}

.btn-primary:hover:not(:disabled) {
  background: var(--primary-dark);
}

.btn-small {
  align-self: flex-start;
  padding: 0.3rem 0.6rem;
  font-size: 0.75rem;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  flex: 1;
  min-width: 0;
  font-size: 0.8rem;
  font-weight: 500;
  color: var(--text-primary);
}

.field-row {
  display: flex;
  gap: 0.6rem;
  align-items: flex-end;
}

.field-submit {
  flex-shrink: 0;
}

.text-input {
  width: 100%;
  padding: 0.45rem 0.6rem;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 0.84rem;
  font-family: inherit;
}

.text-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.device-box {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
  padding: 0.7rem;
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  border: 1px solid var(--border);
}

.device-hint,
.device-expire {
  margin: 0;
  font-size: 0.8rem;
  color: var(--text-secondary);
}

.device-code {
  font-family: var(--font-mono);
  font-size: 1.4rem;
  letter-spacing: 0.25em;
  font-weight: 700;
  color: var(--primary);
}

.step-error {
  margin: 0.25rem 0 0;
  font-size: 0.8rem;
  color: var(--danger);
}

@keyframes reveal-in {
  from {
    opacity: 0;
    transform: translateY(-6px);
  }
}

@media (prefers-reduced-motion: reduce) {
  .reveal {
    animation: none;
  }
  .choice-arrow {
    transition: none;
  }
}
</style>
