<template>
  <div class="ua-overlay" @click.self="close">
    <div class="ua-card" role="dialog" aria-modal="true" aria-label="启动器更新">
      <div class="ua-head">
        <span class="ua-badge"><i class="pi pi-megaphone"></i></span>
        <div class="ua-head-text">
          <h2 class="ua-title">启动器有新版本</h2>
          <p class="ua-sub">{{ versionLabel }} 已经发布，更新后再用</p>
        </div>
        <button class="ua-close" title="关闭" @click="close"><i class="pi pi-times"></i></button>
      </div>

      <div class="ua-versions">
        <div class="ua-ver">
          <span class="ua-ver-label">当前版本</span>
          <strong class="ua-ver-num">v{{ info.current_version }}</strong>
        </div>
        <i class="pi pi-arrow-right ua-ver-arrow"></i>
        <div class="ua-ver is-new">
          <span class="ua-ver-label">最新版本</span>
          <strong class="ua-ver-num">v{{ info.latest_version }}</strong>
        </div>
      </div>

      <div class="ua-body">
        <div class="ua-notes-head">更新内容</div>
        <div class="ua-notes">
          <template v-if="notesLines.length">
            <template v-for="(line, index) in notesLines" :key="index">
              <h4 v-if="line.type === 'h'" class="ua-note-h">{{ line.text }}</h4>
              <p v-else-if="line.type === 'li'" class="ua-note-li">{{ line.text }}</p>
              <p v-else class="ua-note-p">{{ line.text }}</p>
            </template>
          </template>
          <p v-else class="ua-note-p ua-muted">这个版本没有填写更新说明。</p>
        </div>
        <div v-if="error" class="ua-error">{{ error }}</div>
        <div v-if="savedPath" class="ua-saved">
          <i class="pi pi-check-circle"></i>
          <span>安装包已保存到 {{ savedPath }}，关掉启动器运行它即可完成更新。</span>
        </div>
      </div>

      <div class="ua-foot">
        <a class="ua-link" :title="manualUrl" @click.prevent="openPage">{{ manualUrl }}</a>
        <div class="ua-actions">
          <button class="ua-btn ghost" @click="close">以后再说</button>
          <button class="ua-btn primary" :disabled="downloading" @click="updateNow">
            <i :class="downloading ? 'pi pi-spin pi-spinner' : 'pi pi-download'"></i>
            <span>{{ downloading ? '正在下载' : '现在更新' }}</span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { downloadLauncherUpdate, type LauncherUpdateInfo } from '@/api'
import { openInternalBrowser } from '@/api/browser'

const props = defineProps<{ info: LauncherUpdateInfo }>()
const emit = defineEmits<{ close: [] }>()

const downloading = ref(false)
const savedPath = ref('')
const error = ref('')

const versionLabel = computed(() =>
  props.info.latest_version ? `v${props.info.latest_version}` : '新版本'
)

const manualUrl = computed(() => props.info.page_url || 'https://github.com/ZTYDev/ZTY/releases')

interface NoteLine {
  type: 'h' | 'li' | 'p'
  text: string
}

function plain(text: string): string {
  return text
    .replace(/<!--[\s\S]*?-->/g, ' ')
    .replace(/!\[[^\]]*\]\([^)]*\)/g, ' ')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/`{1,3}/g, '')
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/__([^_]+)__/g, '$1')
    .replace(/^\s*>\s?/, '')
    .replace(/\s+/g, ' ')
    .trim()
}

const notesLines = computed<NoteLine[]>(() => {
  const raw = (props.info.notes || '').replace(/\r\n/g, '\n')
  if (!raw.trim()) return []
  const lines: NoteLine[] = []
  for (const source of raw.split('\n')) {
    const trimmed = source.trim()
    if (!trimmed) continue
    if (/^([-*_])\1{2,}$/.test(trimmed) || /^=+$/.test(trimmed)) continue
    if (/^#{1,6}\s+/.test(trimmed)) {
      const text = plain(trimmed.replace(/^#{1,6}\s+/, ''))
      if (text) lines.push({ type: 'h', text })
      continue
    }
    if (/^([-*+]|\d+[.)])\s+/.test(trimmed)) {
      const text = plain(trimmed.replace(/^([-*+]|\d+[.)])\s+/, ''))
      if (text) lines.push({ type: 'li', text })
      continue
    }
    const text = plain(trimmed)
    if (text) lines.push({ type: 'p', text })
  }
  return lines
})

const asset = computed(() => {
  const list = props.info.assets || []
  if (!list.length) return null
  const portable = list.find((item) => /x64-portable\.exe$/i.test(item.name))
  if (portable) return portable
  const exe = list.find((item) => /\.exe$/i.test(item.name))
  if (exe) return exe
  const msi = list.find((item) => /\.msi$/i.test(item.name))
  return msi ?? null
})

async function updateNow() {
  if (downloading.value) return
  const target = asset.value
  if (!target) {
    openPage()
    return
  }
  downloading.value = true
  error.value = ''
  savedPath.value = ''
  try {
    savedPath.value = await downloadLauncherUpdate(
      target.url,
      target.name,
      target.digest ?? null,
      target.size ?? null
    )
  } catch (e) {
    error.value = '下载失败: ' + (e instanceof Error ? e.message : String(e))
  } finally {
    downloading.value = false
  }
}

function openPage() {
  void openInternalBrowser(manualUrl.value, '手动更新')
}

function close() {
  if (downloading.value) return
  emit('close')
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    close()
  }
}

onMounted(() => window.addEventListener('keydown', onKeydown))
onUnmounted(() => window.removeEventListener('keydown', onKeydown))
</script>

<style scoped>
.ua-overlay {
  position: fixed;
  inset: 0;
  z-index: 9600;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 32px;
  background: rgba(15, 18, 24, 0.55);
  backdrop-filter: blur(2px);
}

.ua-card {
  width: min(760px, 94vw);
  max-height: 88vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: var(--radius-lg, 16px);
  background: var(--bg-primary);
  box-shadow: var(--shadow-lg);
}

.ua-head {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 22px 24px 18px;
  background: linear-gradient(135deg, var(--accent-soft), transparent 70%);
}

.ua-badge {
  width: 44px;
  height: 44px;
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 12px;
  background: var(--primary);
  color: #fff;
  font-size: 20px;
}

.ua-head-text {
  flex: 1;
  min-width: 0;
}

.ua-title {
  margin: 0 0 4px;
  font-size: 20px;
  font-weight: 600;
  line-height: 1.2;
  color: var(--text-primary);
}

.ua-sub {
  margin: 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.ua-close {
  width: 30px;
  height: 30px;
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 8px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.ua-close:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.ua-versions {
  display: flex;
  align-items: center;
  gap: 14px;
  margin: 0 24px;
  padding: 14px 18px;
  border: 1px solid var(--border);
  border-radius: 12px;
  background: var(--bg-secondary);
}

.ua-ver {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.ua-ver-label {
  font-size: 11px;
  color: var(--text-muted);
}

.ua-ver-num {
  font-size: 17px;
  font-weight: 600;
  color: var(--text-primary);
  font-family: var(--font-mono);
}

.ua-ver.is-new .ua-ver-num {
  color: var(--primary);
}

.ua-ver-arrow {
  font-size: 12px;
  color: var(--text-muted);
}

.ua-body {
  flex: 1;
  min-height: 0;
  padding: 18px 24px 6px;
  overflow-y: auto;
}

.ua-notes-head {
  margin-bottom: 8px;
  font-size: 12px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--text-muted);
}

.ua-notes {
  max-height: 300px;
  overflow-y: auto;
  padding-right: 6px;
}

.ua-note-h {
  margin: 12px 0 6px;
  font-size: 13.5px;
  font-weight: 600;
  color: var(--text-primary);
}

.ua-note-h:first-child {
  margin-top: 0;
}

.ua-note-p {
  margin: 0 0 6px;
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-secondary);
  word-break: break-word;
}

.ua-note-li {
  position: relative;
  margin: 0 0 5px;
  padding-left: 16px;
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-secondary);
  word-break: break-word;
}

.ua-note-li::before {
  content: '';
  position: absolute;
  left: 4px;
  top: 9px;
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: var(--text-muted);
}

.ua-muted {
  color: var(--text-muted);
}

.ua-error {
  margin-top: 10px;
  padding: 8px 10px;
  border-radius: 8px;
  background: color-mix(in srgb, #dc2626 10%, transparent);
  color: #dc2626;
  font-size: 12px;
  line-height: 1.6;
}

.ua-saved {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  margin-top: 10px;
  padding: 8px 10px;
  border-radius: 8px;
  background: var(--accent-soft);
  color: var(--text-primary);
  font-size: 12px;
  line-height: 1.6;
  word-break: break-all;
}

.ua-saved i {
  color: var(--success, #16a34a);
  margin-top: 1px;
}

.ua-foot {
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 14px 24px 18px;
  border-top: 1px solid var(--border);
}

.ua-link {
  flex: 1;
  min-width: 0;
  font-size: 12px;
  color: color-mix(in srgb, var(--primary) 86%, var(--text-primary));
  text-decoration: underline;
  text-underline-offset: 2px;
  cursor: pointer;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ua-link:hover {
  color: var(--primary);
}

.ua-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex: 0 0 auto;
}

.ua-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 34px;
  padding: 0 18px;
  border-radius: var(--ctl-radius, 8px);
  border: 1px solid transparent;
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, opacity 0.15s ease;
}

.ua-btn.ghost {
  border-color: var(--border);
  background: transparent;
  color: var(--text-secondary);
}

.ua-btn.ghost:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.ua-btn.primary {
  background: var(--primary);
  color: #fff;
}

.ua-btn.primary:hover:not(:disabled) {
  background: var(--primary-dark, var(--primary));
}

.ua-btn:disabled {
  opacity: 0.6;
  cursor: default;
}

@media (max-width: 720px) {
  .ua-foot {
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
  }

  .ua-actions {
    justify-content: flex-end;
  }
}
</style>
