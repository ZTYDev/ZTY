<template>
  <Transition name="crash-fade">
    <div v-if="visible" class="crash-overlay">
      <div class="crash-modal" role="dialog" aria-modal="true">
        <div class="crash-head">
          <div class="crash-icon">
            <i class="pi pi-exclamation-triangle"></i>
          </div>
          <div class="crash-head-text">
            <h3>{{ title || '游戏闪退' }}</h3>
            <p>游戏没有正常启动，下面是检测到的可能原因</p>
          </div>
        </div>

        <div class="crash-body">
          <pre class="crash-reason">{{ reason }}</pre>
        </div>

        <div class="crash-footer">
          <button class="crash-btn ghost" @click="$emit('view-logs')">
            <i class="pi pi-file-edit"></i>
            <span>查看日志</span>
          </button>
          <button class="crash-btn primary" @click="$emit('close')">
            <span>关闭</span>
          </button>
        </div>
      </div>
    </div>
  </Transition>
</template>

<script setup lang="ts">
interface Props {
  visible: boolean
  title?: string
  reason: string
}

withDefaults(defineProps<Props>(), {
  title: '游戏闪退',
  reason: ''
})

defineEmits<{
  (e: 'close'): void
  (e: 'view-logs'): void
}>()
</script>

<style scoped>
.crash-overlay {
  position: fixed;
  inset: 0;
  z-index: 3200;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background: rgba(0, 0, 0, 0.45);
}

.crash-modal {
  width: min(560px, 100%);
  max-height: 80vh;
  display: flex;
  flex-direction: column;
  background: var(--bg-primary, #fff);
  color: var(--text-primary, #111827);
  border: 1px solid var(--border, #e5e7eb);
  border-radius: var(--panel-radius, 14px);
  box-shadow: var(--shadow-lg, 0 12px 32px -12px rgb(0 0 0 / 0.28));
  overflow: hidden;
}

.crash-head {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 20px 20px 12px;
}

.crash-icon {
  width: 36px;
  height: 36px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--ctl-radius, 8px);
  background: color-mix(in srgb, var(--danger, #ef4444) 10%, transparent);
  color: var(--danger-ink, #b91c1c);
  font-size: 16px;
}

.crash-head-text h3 {
  margin: 0 0 4px;
  font-size: 16px;
  font-weight: 600;
}

.crash-head-text p {
  margin: 0;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-secondary, #6b7280);
}

.crash-body {
  padding: 0 20px 16px;
  overflow-y: auto;
}

.crash-reason {
  margin: 0;
  padding: 12px 14px;
  font-family: inherit;
  font-size: 13px;
  line-height: 1.7;
  white-space: pre-wrap;
  word-break: break-word;
  color: var(--text-primary, #111827);
  background: var(--bg-secondary, #f9fafb);
  border: 1px solid var(--border, #e5e7eb);
  border-radius: var(--ctl-radius, 8px);
}

.crash-footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 12px 20px 16px;
  border-top: 1px solid var(--border, #e5e7eb);
}

.crash-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 36px;
  padding: 0 16px;
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  line-height: 1;
  border-radius: var(--ctl-radius, 8px);
  border: 1px solid transparent;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.crash-btn i {
  font-size: 14px;
}

.crash-btn.ghost {
  background: var(--bg-primary, #fff);
  border-color: var(--border, #e5e7eb);
  color: var(--text-primary, #111827);
}

.crash-btn.ghost:hover {
  background: var(--bg-tertiary, #f3f4f6);
}

.crash-btn.primary {
  background: var(--primary-dark, #2563eb);
  color: #fff;
}

.crash-btn.primary:hover {
  background: #1d4ed8;
}

.crash-fade-enter-active,
.crash-fade-leave-active {
  transition: opacity 0.15s ease;
}

.crash-fade-enter-from,
.crash-fade-leave-to {
  opacity: 0;
}
</style>
