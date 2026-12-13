<template>
  <div v-if="visible" class="relogin-overlay" @click.self="onCancel">
    <div class="relogin-modal" role="dialog" aria-modal="true" aria-labelledby="relogin-title">
      <header class="relogin-head">
        <div class="relogin-head-copy">
          <span class="relogin-kicker"><i class="pi pi-shield"></i> 账号安全</span>
          <h3 id="relogin-title">{{ title }}</h3>
          <p>{{ subtitle }}</p>
        </div>
        <button class="relogin-close" title="取消" aria-label="取消" @click="onCancel">
          <i class="pi pi-times"></i>
        </button>
      </header>

      <!-- 微软: 设备码 -->
      <div v-if="isMicrosoft" class="relogin-body">
        <template v-if="phase === 'starting'">
          <div class="relogin-loading">
            <i class="pi pi-spin pi-spinner"></i>
            <span>正在申请登录验证码…</span>
          </div>
        </template>

        <template v-else-if="phase === 'device_waiting' && deviceCode">
          <ol class="relogin-steps">
            <li>浏览器会自动打开微软授权页面</li>
            <li>输入下面的验证码，并用<strong>该账号本人</strong>的微软账号登录</li>
            <li>授权完成后本窗口会自动继续启动游戏</li>
          </ol>
          <div class="relogin-code" @click="copyCode" title="点击复制">
            {{ deviceCode.user_code }}
          </div>
          <div class="relogin-code-meta">
            <span><i class="pi pi-clock"></i> 验证码剩余 {{ deviceRemain }} 秒</span>
            <button class="ax-link" @click="copyCode">复制验证码</button>
            <button class="ax-link" @click="reopenVerification">重新打开验证页面</button>
          </div>
          <div class="relogin-waiting">
            <i class="pi pi-spin pi-spinner"></i>
            <span>等待授权完成…</span>
          </div>
        </template>
      </div>

      <!-- 皮肤站: 账号密码 -->
      <div v-else-if="isYggdrasil" class="relogin-body">
        <template v-if="phase === 'password' || phase === 'error'">
          <div class="relogin-field">
            <label>皮肤站地址</label>
            <input v-model="yggServerUrl" class="relogin-input" type="text" placeholder="https://littleskin.cn" />
          </div>
          <div class="relogin-field">
            <label>用户名</label>
            <input v-model="yggUsername" class="relogin-input" type="text" placeholder="皮肤站用户名" />
          </div>
          <div class="relogin-field">
            <label>密码</label>
            <input
              v-model="yggPassword"
              class="relogin-input"
              type="password"
              placeholder="皮肤站密码"
              @keyup.enter="submitYggdrasil"
            />
          </div>
          <p class="relogin-hint">
            <i class="pi pi-info-circle"></i>
            密码只用于向皮肤站换取新的登录令牌，不会保存在启动器里。
          </p>
        </template>
      </div>

      <div v-if="phase === 'success'" class="relogin-success">
        <i class="pi pi-check-circle"></i>
        <span>登录成功，即将继续启动…</span>
      </div>

      <p v-if="error" class="relogin-error">
        <i class="pi pi-exclamation-circle"></i>
        {{ error }}
      </p>

      <footer class="relogin-foot">
        <button class="relogin-btn ghost" @click="onCancel">取消</button>
        <button
          v-if="isMicrosoft && (phase === 'error' || phase === 'starting')"
          class="relogin-btn primary"
          :disabled="phase === 'starting'"
          @click="startMicrosoft"
        >
          {{ phase === 'starting' ? '申请中…' : '重新获取验证码' }}
        </button>
        <button
          v-else-if="isYggdrasil"
          class="relogin-btn primary"
          :disabled="yggSubmitting"
          @click="submitYggdrasil"
        >
          <i :class="yggSubmitting ? 'pi pi-spin pi-spinner' : 'pi pi-sign-in'"></i>
          <span>{{ yggSubmitting ? '登录中…' : '登录' }}</span>
        </button>
      </footer>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, watch } from 'vue'
import { useAccountRelogin } from '@/composables/useAccountRelogin'

const relogin = useAccountRelogin()

const visible = relogin.visible
const phase = relogin.phase
const account = relogin.account
const error = relogin.error
const deviceCode = relogin.deviceCode
const deviceRemain = relogin.deviceRemain
const isMicrosoft = relogin.isMicrosoft
const isYggdrasil = relogin.isYggdrasil
const yggServerUrl = relogin.yggServerUrl
const yggUsername = relogin.yggUsername
const yggPassword = relogin.yggPassword
const yggSubmitting = relogin.yggSubmitting
const submitYggdrasil = relogin.submitYggdrasil
const startMicrosoft = relogin.startMicrosoft
const copyCode = relogin.copyCode
const reopenVerification = relogin.reopenVerification
const cancel = relogin.cancel

const title = computed(() =>
  isMicrosoft.value ? '微软账号需要重新登录' : '皮肤站账号需要重新登录'
)

const subtitle = computed(() => {
  const who = account.value?.username ? `「${account.value.username}」` : '当前账号'
  return `${who} 的登录状态已超过有效期。为了保护账号安全，需要重新登录一次后才能继续启动游戏。`
})

// 打开弹窗时按账号类型选择登录方式
watch(visible, (open) => {
  if (!open) return
  if (relogin.isMicrosoft.value) {
    startMicrosoft()
  } else {
    relogin.beginYggdrasilPassword()
  }
})

function onCancel() {
  cancel()
}
</script>

<style scoped>
.relogin-overlay {
  position: fixed;
  inset: 0;
  z-index: var(--z-modal, 1000);
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--scrim, rgba(15, 23, 42, 0.42));
  backdrop-filter: blur(4px);
}

.relogin-modal {
  width: min(520px, calc(100vw - 48px));
  max-height: calc(100vh - 80px);
  overflow-y: auto;
  padding: 24px;
  border-radius: var(--radius-xl, 16px);
  border: 1px solid var(--border-subtle, rgba(0, 0, 0, 0.08));
  background: var(--surface, #fff);
  box-shadow: var(--shadow-xl, 0 24px 60px rgba(15, 23, 42, 0.18));
  color: var(--text-primary, #0f172a);
}

.relogin-head {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  margin-bottom: 18px;
}

.relogin-head-copy {
  flex: 1;
  min-width: 0;
}

.relogin-kicker {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 6px;
  font-size: 12px;
  font-weight: 600;
  color: var(--primary-dark, #2563eb);
}

.relogin-head h3 {
  margin: 0 0 6px;
  font-size: 18px;
  font-weight: 600;
}

.relogin-head p {
  margin: 0;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary, #5b6270);
}

.relogin-close {
  flex-shrink: 0;
  width: 30px;
  height: 30px;
  border: none;
  border-radius: var(--radius-md, 8px);
  background: transparent;
  color: var(--text-secondary, #5b6270);
  cursor: pointer;
}

.relogin-close:hover {
  background: var(--surface-2, rgba(0, 0, 0, 0.05));
}

.relogin-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.relogin-loading,
.relogin-waiting {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 18px;
  border-radius: var(--radius-md, 8px);
  background: var(--surface-2, rgba(0, 0, 0, 0.03));
  color: var(--text-secondary, #5b6270);
  font-size: 13px;
}

.relogin-steps {
  margin: 0;
  padding-left: 20px;
  font-size: 13px;
  line-height: 1.8;
  color: var(--text-secondary, #5b6270);
}

.relogin-code {
  padding: 14px;
  border: 1px dashed var(--border-strong, rgba(0, 0, 0, 0.16));
  border-radius: var(--radius-md, 8px);
  background: var(--surface-2, rgba(0, 0, 0, 0.03));
  font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
  font-size: 26px;
  font-weight: 700;
  letter-spacing: 6px;
  text-align: center;
  cursor: pointer;
  user-select: all;
}

.relogin-code-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 12px;
  font-size: 12px;
  color: var(--text-secondary, #5b6270);
}

.ax-link {
  border: none;
  background: none;
  padding: 0;
  color: var(--primary-dark, #2563eb);
  font-size: 12px;
  cursor: pointer;
}

.relogin-field {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.relogin-field label {
  font-size: 13px;
  font-weight: 500;
}

.relogin-input {
  height: 38px;
  padding: 0 12px;
  border: 1px solid var(--border-subtle, rgba(0, 0, 0, 0.12));
  border-radius: var(--radius-md, 8px);
  background: var(--surface, #fff);
  color: var(--text-primary, #0f172a);
  font-size: 13px;
}

.relogin-input:focus-visible {
  outline: 2px solid var(--color-focus-ring, #2563eb);
  outline-offset: 1px;
}

.relogin-hint {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  margin: 0;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-tertiary, #6b7280);
}

.relogin-success {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 14px;
  border-radius: var(--radius-md, 8px);
  background: color-mix(in srgb, var(--success, #16a34a) 12%, transparent);
  color: color-mix(in srgb, var(--success, #16a34a) 85%, #000);
  font-size: 13px;
  font-weight: 500;
}

.relogin-error {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  margin: 0;
  font-size: 12px;
  line-height: 1.6;
  color: color-mix(in srgb, var(--danger, #dc2626) 85%, #000);
}

.relogin-foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 18px;
}

.relogin-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 36px;
  padding: 0 16px;
  border-radius: var(--radius-md, 8px);
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
}

.relogin-btn.ghost {
  border: 1px solid var(--border-subtle, rgba(0, 0, 0, 0.12));
  background: transparent;
  color: var(--text-primary, #0f172a);
}

.relogin-btn.primary {
  border: none;
  background: var(--primary-dark, #2563eb);
  color: #fff;
}

.relogin-btn.primary:disabled,
.relogin-btn.ghost:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}
</style>
