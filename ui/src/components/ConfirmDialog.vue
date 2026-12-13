<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { settleConfirm, useConfirmState } from '@/composables/useConfirm'

const state = useConfirmState()
const cardEl = ref<HTMLElement | null>(null)
const cancelEl = ref<HTMLButtonElement | null>(null)
const confirmEl = ref<HTMLButtonElement | null>(null)

const titleId = 'ax-confirm-title'
const descId = 'ax-confirm-desc'

const confirmClass = computed(() => (state.danger ? 'ax-btn danger' : 'ax-btn primary'))

function cancel() {
  settleConfirm(false)
}

function accept() {
  settleConfirm(true)
}

function setFocusVisible(target: HTMLButtonElement) {
  // 程序化聚焦后手动触发 :focus-visible 样式, 确保焦点可见
  target.classList.add('has-focus-visible')
}

function removeFocusVisible(target: HTMLButtonElement) {
  target.classList.remove('has-focus-visible')
}

function onOverlayClick() {
  // 破坏性操作不允许点遮罩关闭, 避免误触后「以为取消了其实没有」
  if (state.danger) return
  cancel()
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    cancel()
    return
  }
  if (event.key !== 'Tab') return
  // 焦点锁在两个按钮之间
  const focusables = [cancelEl.value, confirmEl.value].filter(Boolean) as HTMLButtonElement[]
  if (focusables.length === 0) return
  const first = focusables[0]
  const last = focusables[focusables.length - 1]
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault()
    first.focus()
  }
}

watch(
  () => state.open,
  (open) => {
    if (!open) return
    // 等过渡动画挂载完成后再聚焦
    window.setTimeout(() => {
      // 把触发确认框的按钮失焦, 否则浏览器可能在 click 末尾把焦点还回去
      const active = document.activeElement as HTMLElement | null
      if (active && active !== cardEl.value && !cardEl.value?.contains(active)) {
        active.blur()
      }
      // 直接聚焦目标按钮, dialog 容器仅作为 fallback
      // 破坏性操作默认焦点给「取消」，其余给主操作
      const target = state.danger ? cancelEl.value : confirmEl.value
      if (target) {
        target.focus()
        setFocusVisible(target)
      } else {
        cardEl.value?.focus({ preventScroll: true })
      }
    }, 120)
  }
)
</script>

<template>
  <Teleport to="body">
    <Transition name="ax-confirm">
      <div
        v-if="state.open"
        class="ax-confirm-overlay"
        @click.self="onOverlayClick"
        @keydown="onKeydown"
      >
        <div
          ref="cardEl"
          class="ax-confirm-card"
          role="dialog"
          aria-modal="true"
          :aria-labelledby="titleId"
          :aria-describedby="descId"
          tabindex="-1"
        >
          <h2 :id="titleId" class="ax-confirm-title">{{ state.title }}</h2>
          <p :id="descId" class="ax-confirm-message">{{ state.message }}</p>
          <div class="ax-confirm-actions">
            <button ref="cancelEl" type="button" class="ax-btn" @click="cancel" @blur="e => removeFocusVisible(e.currentTarget as HTMLButtonElement)">
              {{ state.cancelText }}
            </button>
            <button ref="confirmEl" type="button" :class="confirmClass" @click="accept" @blur="e => removeFocusVisible(e.currentTarget as HTMLButtonElement)">
              {{ state.confirmText }}
            </button>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.ax-confirm-overlay {
  position: fixed;
  inset: 0;
  z-index: 1000;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background: var(--scrim, rgb(15 18 22 / 0.45));
  animation: ax-confirm-overlay-in var(--dur-control, 150ms) ease both;
}

.ax-confirm-card {
  width: 400px;
  max-width: 100%;
  padding: 24px;
  background: var(--bg-primary);
  border: 1px solid var(--surface-5);
  border-radius: var(--panel-radius);
  box-shadow: var(--shadow-lg);
  animation: ztyModalIn var(--dur-enter, 180ms) var(--ease-fluid, ease) both;
}

.ax-confirm-title {
  margin: 0 0 8px;
  font-size: 16px;
  font-weight: 700;
  line-height: 1.4;
  color: var(--text-primary);
}

.ax-confirm-message {
  margin: 0;
  font-size: 13.5px;
  line-height: 1.55;
  color: var(--text-secondary);
  white-space: pre-line;
}

.ax-confirm-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 20px;
}

.ax-confirm-actions .ax-btn.has-focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}

.ax-confirm-actions .ax-btn.danger.has-focus-visible {
  outline-color: var(--danger-strong);
}

.ax-confirm-card:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 4px;
}

/* 危险确认按钮: 用 --danger-strong 保证白字对比度 */
.ax-confirm-card :deep(.ax-btn.danger) {
  background: var(--danger-strong, #dc2626);
  color: #fff;
}

.ax-confirm-card :deep(.ax-btn.danger:hover:not(:disabled)) {
  filter: brightness(1.06);
}

@keyframes ax-confirm-overlay-in {
  from {
    opacity: 0;
  }
  to {
    opacity: 1;
  }
}

.ax-confirm-enter-active,
.ax-confirm-leave-active {
  transition: opacity var(--dur-control, 150ms) ease;
}

.ax-confirm-enter-from,
.ax-confirm-leave-to {
  opacity: 0;
}
</style>
