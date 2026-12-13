<template>
  <div class="page-container">
    <div class="page-header">
      <div class="page-header-title">
        <h1 class="page-title page-title-with-icon"><i class="pi pi-comments"></i>回声洞</h1>
        <p class="page-subtitle">本地留言离线可用；配置 GitHub Token 后，留言会同步到 ZTY 仓库，与其他玩家共享。</p>
      </div>
      <div class="header-actions">
        <button v-if="echoRepoUrl" class="btn-secondary" @click="openRepo">
          <i class="pi pi-github"></i>
          <span>GitHub 仓库</span>
        </button>
        <button class="btn-secondary" @click="loadEchoes">
          <i class="pi pi-refresh"></i>
          <span>刷新</span>
        </button>
      </div>
    </div>

    <div class="echo-composer">
      <div class="echo-composer-top">
        <input
          v-model="author"
          type="text"
          class="echo-author-input"
          maxlength="32"
          placeholder="昵称（留空则匿名）"
        />
        <span class="echo-count" :class="{ over: contentLength > maxLength }">
          {{ contentLength }} / {{ maxLength }}
        </span>
      </div>
      <textarea
        v-model="content"
        class="echo-textarea"
        rows="3"
        :maxlength="maxLength"
        placeholder="写点什么吧，比如今天开的新档、遇到的 bug、想对作者说的话"
        @keydown.ctrl.enter="submitEcho"
        @keydown.meta.enter="submitEcho"
      ></textarea>
      <div class="echo-composer-bottom">
        <span class="echo-hint">Ctrl + Enter 快速发布</span>
        <button class="btn-primary" :disabled="submitting || !content.trim()" @click="submitEcho">
          <i :class="submitting ? 'pi pi-spin pi-spinner' : 'pi pi-send'"></i>
          <span>{{ submitting ? '发布中' : '发布' }}</span>
        </button>
      </div>
    </div>

    <p v-if="errorText" class="echo-error">
      <i class="pi pi-exclamation-circle"></i>
      {{ errorText }}
    </p>

    <p v-if="noticeText" class="echo-notice" :class="noticeType">
      <i :class="noticeType === 'success' ? 'pi pi-check-circle' : 'pi pi-info-circle'"></i>
      {{ noticeText }}
    </p>

    <div v-if="loading" class="echo-empty">
      <i class="pi pi-spin pi-spinner"></i>
      <span>正在读取留言</span>
    </div>

    <div v-else-if="echoes.length === 0" class="echo-empty">
      <i class="pi pi-comment"></i>
      <span>还没有留言，来写下第一条吧</span>
    </div>

    <div v-else class="echo-list">
      <div v-for="echo in echoes" :key="echoKey(echo)" class="echo-card">
        <div class="echo-card-header">
          <div class="echo-avatar">{{ avatarLetter(echo.author) }}</div>
          <div class="echo-meta">
            <span class="echo-name">
              {{ echo.author }}
              <span v-if="echo.source === 'github'" class="echo-source-badge">
                <i class="pi pi-github"></i> 共享
              </span>
            </span>
            <span class="echo-time">{{ formatTime(echo.created_at) }}</span>
          </div>
          <button
            v-if="echo.url"
            class="echo-github-link"
            title="在 GitHub 打开"
            @click="openLink(echo.url)"
          >
            <i class="pi pi-external-link"></i>
          </button>
          <button v-if="echo.can_delete" class="echo-delete" title="删除留言" @click="removeEcho(echo)">
            <i class="pi pi-trash"></i>
          </button>
        </div>
        <p class="echo-content">{{ echo.content }}</p>
        <div class="echo-actions">
          <button
            class="echo-like"
            :class="{ active: likedIds.has(echoKey(echo)) }"
            :disabled="echo.source === 'github' && likedIds.has(echoKey(echo))"
            @click="toggleLike(echo)"
          >
            <i :class="likedIds.has(echoKey(echo)) ? 'pi pi-heart-fill' : 'pi pi-heart'"></i>
            <span>{{ echo.likes }}</span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import { openInternalBrowser } from '@/api/browser'
import {
  addEcho,
  deleteEcho,
  likeEcho,
  likeGithubEcho,
  listEchoes,
  getEchoRepoUrl,
  type EchoEntry
} from '@/api'

const AUTHOR_KEY = 'zty-echo-author'
const LIKED_KEY = 'zty-echo-liked'
const maxLength = 500

const echoes = ref<EchoEntry[]>([])
const author = ref('')
const content = ref('')
const loading = ref(false)
const submitting = ref(false)
const errorText = ref('')
const noticeText = ref('')
const noticeType = ref<'info' | 'success'>('info')
const echoRepoUrl = ref('')

const likedIds = ref<Set<string>>(new Set())

function echoKey(echo: EchoEntry): string {
  return `${echo.source}:${echo.id}`
}

/** 用启动器内置浏览器打开链接 (独立窗口) */
function openLink(url: string | null) {
  if (!url) return
  void openInternalBrowser(url)
}

function openRepo() {
  openLink(echoRepoUrl.value || null)
}

const contentLength = computed(() => content.value.length)

function avatarLetter(name: string): string {
  return (name || '匿').trim().charAt(0).toUpperCase() || '匿'
}

function formatTime(value: string): string {
  if (!value) return ''
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`
}

function loadLiked() {
  try {
    const saved = localStorage.getItem(LIKED_KEY)
    if (saved) {
      const ids = JSON.parse(saved) as Array<string | number>
      likedIds.value = new Set(
        Array.isArray(ids) ? ids.map((id) => String(id)) : []
      )
    }
  } catch {
    likedIds.value = new Set()
  }
}

function saveLiked() {
  try {
    localStorage.setItem(LIKED_KEY, JSON.stringify([...likedIds.value]))
  } catch {
    // 忽略存储失败
  }
}

async function loadEchoes() {
  loading.value = true
  errorText.value = ''
  try {
    echoes.value = await listEchoes()
  } catch (e) {
    errorText.value = '读取留言失败: ' + (e as Error).message
    echoes.value = []
  } finally {
    loading.value = false
  }
}

async function submitEcho() {
  if (submitting.value) return
  const text = content.value.trim()
  if (!text) return
  submitting.value = true
  errorText.value = ''
  noticeText.value = ''
  try {
    const name = author.value.trim()
    if (name) localStorage.setItem(AUTHOR_KEY, name)
    else localStorage.removeItem(AUTHOR_KEY)
    const result = await addEcho(name, text)
    content.value = ''
    if (result.github_posted) {
      noticeType.value = 'success'
      noticeText.value = '已发布到共享回声洞（GitHub）'
    } else {
      noticeType.value = 'info'
      noticeText.value = result.github_error || '已保存到本机'
    }
    await loadEchoes()
  } catch (e) {
    errorText.value = '发布失败: ' + (e as Error).message
  } finally {
    submitting.value = false
  }
}

async function toggleLike(echo: EchoEntry) {
  const key = echoKey(echo)
  const liked = likedIds.value.has(key)
  try {
    if (echo.source === 'github') {
      // GitHub reaction 只能添加, 不能撤销, 已点赞后按钮不再响应
      if (liked || !echo.number) return
      await likeGithubEcho(echo.number)
      echo.likes += 1
      likedIds.value.add(key)
      saveLiked()
      return
    }
    const likes = await likeEcho(echo.id, !liked)
    echo.likes = likes
    if (liked) likedIds.value.delete(key)
    else likedIds.value.add(key)
    saveLiked()
  } catch (e) {
    errorText.value = '点赞失败: ' + (e as Error).message
  }
}

async function removeEcho(echo: EchoEntry) {
  if (!echo.can_delete) return
  if (
    !(await askConfirm({
      title: '删除这条留言',
      message: '留言会从回声洞移除，无法恢复。',
      confirmText: '删除留言',
      danger: true
    }))
  ) return
  try {
    await deleteEcho(echo.id)
    echoes.value = echoes.value.filter((item) => item !== echo)
  } catch (e) {
    errorText.value = '删除失败: ' + (e as Error).message
  }
}

onMounted(async () => {
  author.value = localStorage.getItem(AUTHOR_KEY) || ''
  loadLiked()
  try {
    echoRepoUrl.value = await getEchoRepoUrl()
  } catch {
    echoRepoUrl.value = ''
  }
  void loadEchoes()
})
</script>

<style scoped>
.page-container {
  width: 100%;
}

.page-header {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: flex-start;
  gap: 12px 16px;
  margin-bottom: 24px;
}

.page-header-title {
  min-width: 200px;
}

.page-title {
  font-size: 22px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.page-subtitle {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0;
}

.header-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
  margin-left: auto;
}

/* 按钮: 一个主色, 无渐变, 无发光, 悬停不位移 */
.btn-primary,
.btn-secondary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 36px;
  padding: 0 16px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  line-height: 1;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.btn-primary {
  background: var(--primary-dark);
  color: #fff;
}

.btn-primary:hover:not(:disabled) {
  background: #1d4ed8;
}

.btn-secondary {
  background: var(--bg-primary);
  border-color: var(--border);
  color: var(--text-primary);
}

.btn-secondary:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.btn-primary:disabled,
.btn-secondary:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-primary i,
.btn-secondary i {
  font-size: 14px;
  color: inherit;
}

/* 发布区 */
.echo-composer {
  padding: 16px;
  margin-bottom: 16px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
}

.echo-composer-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 12px;
}

.echo-author-input {
  flex: 1;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.echo-author-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.echo-count {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-muted);
  flex-shrink: 0;
}

.echo-count.over {
  color: var(--danger-ink);
}

.echo-textarea {
  width: 100%;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  line-height: 1.7;
  resize: vertical;
  min-height: 80px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.echo-textarea:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.echo-composer-bottom {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-top: 12px;
}

.echo-hint {
  font-size: 12px;
  color: var(--text-muted);
}

/* 留言列表 */
.echo-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.echo-card {
  padding: 16px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
}

.echo-card-header {
  display: flex;
  align-items: center;
  gap: 12px;
}

/* 头像保留圆形, 但只用中性底 */
.echo-avatar {
  width: 36px;
  height: 36px;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  border-radius: 50%;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
  font-size: 13px;
  font-weight: 500;
}

.echo-meta {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.echo-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.echo-time {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.echo-delete,
.echo-github-link {
  width: 30px;
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease, opacity 0.15s ease;
}

.echo-delete i,
.echo-github-link i {
  font-size: 14px;
  color: inherit;
}

.echo-github-link:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.echo-delete {
  opacity: 0;
}

.echo-card:hover .echo-delete {
  opacity: 1;
}

.echo-delete:hover {
  background: color-mix(in srgb, var(--danger) 10%, transparent);
  color: var(--danger-ink);
}

.echo-source-badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-left: 6px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 75%, var(--text-primary));
  font-size: 11px;
  font-weight: 500;
  vertical-align: middle;
}

.echo-source-badge i {
  font-size: 11px;
  color: inherit;
}

.echo-content {
  margin: 12px 0;
  color: var(--text-primary);
  font-size: 13px;
  line-height: 1.7;
  white-space: pre-wrap;
  word-break: break-word;
}

.echo-actions {
  display: flex;
  justify-content: flex-end;
}

.echo-like {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.echo-like i {
  font-size: 13px;
  color: inherit;
}

.echo-like:hover:not(:disabled) {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

/* 已点赞: 只借用语义红的文字色与淡底 */
.echo-like.active {
  border-color: color-mix(in srgb, var(--danger) 34%, transparent);
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  color: var(--danger-ink);
}

.echo-like:disabled {
  opacity: 0.6;
  cursor: default;
}

.echo-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  padding: 64px 24px;
  color: var(--text-secondary);
  font-size: 13px;
}

.echo-empty i {
  font-size: 24px;
  color: var(--text-muted);
}

.echo-error,
.echo-notice {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0 0 16px;
  padding: 10px 12px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  font-size: 13px;
  line-height: 1.6;
}

.echo-error i,
.echo-notice i {
  font-size: 14px;
  color: inherit;
}

.echo-error {
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  border-color: color-mix(in srgb, var(--danger) 28%, transparent);
  color: var(--danger-ink);
}

.echo-notice.info {
  background: var(--bg-secondary);
  border-color: var(--border);
  color: var(--text-secondary);
}

.echo-notice.success {
  background: color-mix(in srgb, var(--success) 8%, transparent);
  border-color: color-mix(in srgb, var(--success) 28%, transparent);
  color: var(--success-ink);
}

/* ===== 美西螈布局对齐 ===== */
.page-header {
  padding-bottom: 16px;
  margin-bottom: 20px;
  border-bottom: 1px solid var(--border);
}

.page-title {
  font-size: 24px;
  font-weight: 600;
  line-height: 1.1;
  margin: 0 0 6px;
}

.page-subtitle {
  font-size: 14px;
  line-height: 1.5;
}

.btn-primary,
.btn-secondary {
  height: 36px;
  padding: 0 14px;
  border-radius: var(--radius-md);
  font-size: 14px;
  font-weight: 600;
  gap: 6px;
  transition: filter 0.15s ease, transform 0.05s ease;
}

.btn-primary {
  background: var(--primary-dark);
  box-shadow:
    0 0 0 1px color-mix(in srgb, var(--primary) 30%, transparent),
    0 2px 4px rgb(0 0 0 / 0.04),
    0 5px 8px rgb(0 0 0 / 0.04);
}

.btn-primary:hover:not(:disabled),
.btn-secondary:hover:not(:disabled) {
  filter: brightness(var(--hover-brightness, 0.96));
}

.btn-secondary {
  background: var(--surface-4);
  border-color: transparent;
  box-shadow: inset 0 0 0 1px var(--surface-5);
}

.echo-card {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.echo-avatar {
  width: 40px;
  height: 40px;
  background: var(--surface-3);
}
</style>
