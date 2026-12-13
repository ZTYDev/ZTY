<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  getModDetail,
  getModJarPath,
  getPlatformModVersions,
  installMod,
  translateText,
  type ModPlatformDetail,
  type ModPlatformVersion
} from '@/api'
import { useVersionStore } from '@/stores/version'

const route = useRoute()
const router = useRouter()
const versionStore = useVersionStore()

const platform = computed(() => String(route.query.platform || 'Modrinth'))
const projectId = computed(() => String(route.params.id || ''))
const projectType = computed(() => String(route.query.type || 'mod'))

const detail = ref<ModPlatformDetail | null>(null)
const versions = ref<ModPlatformVersion[]>([])
const loading = ref(true)
const error = ref('')
const activeTab = ref('description')

const selectedInstance = ref('')
const installingVersion = ref('')
const installMessage = ref('')
const installError = ref('')
const installedJarPath = ref('')

const installedVersions = computed(() =>
  versionStore.versions.filter((version) => version.installed && !version.dependency_only)
)

const AUTO_TRANSLATE_KEY = 'zty_auto_translate'
const autoTranslate = ref(localStorage.getItem(AUTO_TRANSLATE_KEY) !== '0')
const translatedName = ref('')
const translatedSummary = ref('')
const translatedDescription = ref('')
const translatingIntro = ref(false)
const translatingDescription = ref(false)

const projectName = computed(() => translatedName.value || detail.value?.name || '项目详情')
const projectSummary = computed(() => translatedSummary.value || detail.value?.summary || '')

function splitTranslationChunks(text: string, maxLength = 1200): string[] {
  const paragraphs = text.split(/\n{2,}/)
  const chunks: string[] = []
  let buffer = ''
  for (const paragraph of paragraphs) {
    const next = buffer ? `${buffer}\n\n${paragraph}` : paragraph
    if (next.length > maxLength && buffer) {
      chunks.push(buffer)
      buffer = paragraph
    } else {
      buffer = next
    }
  }
  if (buffer) chunks.push(buffer)
  return chunks
}

async function translateIntro() {
  const item = detail.value
  if (!item || translatingIntro.value) return
  translatingIntro.value = true
  try {
    const [name, summary] = await Promise.all([
      item.name ? translateText(item.name, 'zh') : Promise.resolve(''),
      item.summary ? translateText(item.summary, 'zh') : Promise.resolve('')
    ])
    translatedName.value = name && name !== item.name ? name : ''
    translatedSummary.value = summary && summary !== item.summary ? summary : ''
  } catch (e) {
    console.warn('翻译项目名称/简介失败:', e)
  } finally {
    translatingIntro.value = false
  }
}

async function translateDescription() {
  const item = detail.value
  if (!item || translatingDescription.value) return
  if (translatedDescription.value) {
    translatedDescription.value = ''
    return
  }
  translatingDescription.value = true
  try {
    const chunks = splitTranslationChunks(item.description || '')
    const translated: string[] = []
    for (const chunk of chunks) {
      translated.push(await translateText(chunk, 'zh'))
    }
    translatedDescription.value = translated.join('\n\n')
  } catch (e) {
    console.warn('翻译介绍失败:', e)
  } finally {
    translatingDescription.value = false
  }
}

function toggleAutoTranslate() {
  autoTranslate.value = !autoTranslate.value
  localStorage.setItem(AUTO_TRANSLATE_KEY, autoTranslate.value ? '1' : '0')
  if (autoTranslate.value) {
    void translateIntro()
  } else {
    translatedName.value = ''
    translatedSummary.value = ''
    translatedDescription.value = ''
  }
}

function formatDownloads(value?: number | null) {
  if (!value) return '0'
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`
  if (value >= 1_000) return `${(value / 1_000).toFixed(1)}K`
  return String(value)
}

function formatDate(value?: string | null) {
  if (!value) return '未知'
  return new Date(value).toLocaleDateString()
}

function loaderLabel(loaders?: string[]) {
  if (!loaders?.length) return '通用'
  return loaders.map((l) => l.charAt(0).toUpperCase() + l.slice(1)).join(', ')
}

async function loadAll() {
  loading.value = true
  error.value = ''
  try {
    const [detailData, versionData] = await Promise.all([
      getModDetail(platform.value, projectId.value),
      getPlatformModVersions(platform.value, projectId.value)
    ])
    detail.value = detailData
    versions.value = versionData || []
    if (autoTranslate.value) void translateIntro()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '加载项目失败'
  } finally {
    loading.value = false
  }
}

async function install(version: ModPlatformVersion) {
  if (!selectedInstance.value) {
    installError.value = '请先选择要安装到的实例'
    return
  }
  const file = version.files.find((item) => item.is_primary) || version.files[0]
  if (!file) {
    installError.value = '该版本没有可下载的文件'
    return
  }
  installingVersion.value = version.version_id
  installError.value = ''
  installMessage.value = ''
  installedJarPath.value = ''
  try {
    await installMod(
      file.download_url,
      file.file_name,
      selectedInstance.value,
      platform.value,
      projectId.value,
      version.version_id,
      file.sha1 || undefined,
      file.sha512 || undefined,
      detail.value?.logo_url || undefined
    )
    installMessage.value = `已安装 ${version.name || version.version_number}`
    void getModJarPath(selectedInstance.value, file.file_name)
      .then((path) => {
        installedJarPath.value = path
      })
      .catch(() => {
        installedJarPath.value = ''
      })
  } catch (e) {
    installError.value = e instanceof Error ? e.message : '安装失败'
  } finally {
    installingVersion.value = ''
  }
}

function translateInstalled() {
  if (!installedJarPath.value) return
  void router.push({
    path: '/lab/mod-translation',
    query: { path: installedJarPath.value }
  })
}

onMounted(async () => {
  await versionStore.loadVersions().catch(() => {})
  selectedInstance.value = installedVersions.value[0]?.id || ''
  await loadAll()
})

function escapeHtml(text: string) {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
}

function descriptionHtml() {
  const raw = translatedDescription.value || detail.value?.description || ''
  if (!raw) return ''
  const escaped = escapeHtml(raw)
  return escaped
    .replace(/^###### (.*)$/gm, '<h6>$1</h6>')
    .replace(/^##### (.*)$/gm, '<h5>$1</h5>')
    .replace(/^#### (.*)$/gm, '<h4>$1</h4>')
    .replace(/^### (.*)$/gm, '<h3>$1</h3>')
    .replace(/^## (.*)$/gm, '<h2>$1</h2>')
    .replace(/^# (.*)$/gm, '<h2>$1</h2>')
    .replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
    .replace(/`([^`]+)`/g, '<code>$1</code>')
    .replace(
      /\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)/g,
      '<a href="$2" target="_blank" rel="noreferrer">$1</a>'
    )
    .replace(/\r?\n\r?\n/g, '</p><p>')
    .replace(/\r?\n/g, '<br/>')
    .replace(/^/, '<p>')
    .replace(/$/, '</p>')
}
</script>

<template>
  <div class="ax-page ax-page-wide">
    <button class="ax-back" @click="router.back()">
      <i class="pi pi-arrow-left"></i>
      <span>返回</span>
    </button>

    <div v-if="loading" class="ax-discover-status">
      <i class="pi pi-spin pi-spinner"></i>
      <span>正在加载项目详情</span>
    </div>

    <div v-else-if="error" class="ax-empty">
      <i class="pi pi-exclamation-triangle"></i>
      <span>{{ error }}</span>
      <button class="ax-btn" @click="loadAll">重试</button>
    </div>

    <template v-else-if="detail">
      <header class="ax-project-hero">
        <div class="ax-project-hero-logo">
          <img v-if="detail.logo_url" :src="detail.logo_url" alt="" />
          <i v-else class="pi pi-box"></i>
        </div>
        <div class="ax-project-hero-copy">
          <span class="ax-hero-kicker">{{ platform }} · {{ projectType }}</span>
          <h1 class="ax-project-hero-title">{{ projectName }}</h1>
          <p class="ax-project-hero-summary">{{ projectSummary }}</p>
          <div class="ax-hero-meta">
            <span class="ax-chip">
              <i class="pi pi-download"></i>
              {{ formatDownloads(detail.downloads) }}
            </span>
            <span v-if="detail.author" class="ax-chip">作者 {{ detail.author }}</span>
            <span v-if="detail.license" class="ax-chip">{{ detail.license }}</span>
            <button
              class="ax-chip action-chip"
              :class="{ active: autoTranslate }"
              :title="autoTranslate ? '自动把英文名称与简介翻译为中文' : '关闭自动翻译'"
              @click="toggleAutoTranslate"
            >
              <i :class="autoTranslate ? 'pi pi-language' : 'pi pi-globe'"></i>
              自动翻译{{ autoTranslate ? '：开' : '：关' }}
            </button>
            <button
              v-if="autoTranslate && !translatedName"
              class="ax-chip action-chip"
              :disabled="translatingIntro"
              @click="translateIntro"
            >
              <i :class="translatingIntro ? 'pi pi-spin pi-spinner' : 'pi pi-refresh'"></i>
              翻译名称与简介
            </button>
          </div>
        </div>
      </header>

      <div class="ax-tabs">
        <button class="ax-tab" :class="{ active: activeTab === 'description' }" @click="activeTab = 'description'">
          介绍
        </button>
        <button class="ax-tab" :class="{ active: activeTab === 'versions' }" @click="activeTab = 'versions'">
          版本 <span class="count">{{ versions.length }}</span>
        </button>
        <button
          v-if="activeTab === 'description' && detail.description"
          class="ax-tab description-translate"
          :disabled="translatingDescription"
          @click="translateDescription"
        >
          <i :class="translatingDescription ? 'pi pi-spin pi-spinner' : 'pi pi-language'"></i>
          {{ translatedDescription ? '显示原文' : '翻译介绍' }}
        </button>
      </div>

      <section v-if="activeTab === 'description'" class="ax-card ax-description">
        <div v-if="descriptionHtml()" class="ax-markdown" v-html="descriptionHtml()"></div>
        <div v-else class="ax-empty small">
          <i class="pi pi-file-text"></i>
          <span>暂无详细介绍</span>
        </div>
      </section>

      <section v-else class="ax-version-section">
        <div class="ax-install-bar ax-card flat">
          <label>安装到实例</label>
          <select v-model="selectedInstance" class="ax-select">
            <option value="" disabled>选择实例</option>
            <option v-for="version in installedVersions" :key="version.id" :value="version.id">
              {{ version.display_name || version.name || version.version_id }}
            </option>
          </select>
          <span v-if="installMessage" class="ax-install-ok">{{ installMessage }}</span>
          <span v-if="installError" class="ax-install-error">{{ installError }}</span>
          <button v-if="installedJarPath" class="ax-btn tiny" @click="translateInstalled">
            <i class="pi pi-globe"></i>
            <span>翻译此模组</span>
          </button>
        </div>

        <article v-for="version in versions" :key="version.version_id" class="ax-version-row ax-card">
          <div class="ax-version-main">
            <strong>{{ version.name || version.version_number }}</strong>
            <span class="ax-version-sub">
              {{ version.version_number }} · {{ loaderLabel(version.loaders) }} ·
              {{ version.game_versions?.slice(-1)[0] || '通用' }}
            </span>
            <div class="ax-version-chips">
              <span class="ax-chip">{{ version.release_type }}</span>
              <span class="ax-chip">
                <i class="pi pi-download"></i>
                {{ formatDownloads(version.downloads) }}
              </span>
              <span class="ax-chip">{{ formatDate(version.date_published) }}</span>
            </div>
          </div>
          <button
            class="ax-btn primary tiny"
            :disabled="!!installingVersion"
            @click="install(version)"
          >
            <i :class="installingVersion === version.version_id ? 'pi pi-spin pi-spinner' : 'pi pi-download'"></i>
            <span>{{ installingVersion === version.version_id ? '安装中' : '安装' }}</span>
          </button>
        </article>

        <div v-if="!versions.length" class="ax-empty small">
          <i class="pi pi-inbox"></i>
          <span>暂无可用版本</span>
        </div>
      </section>
    </template>
  </div>
</template>

<style scoped>
.ax-back {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  width: fit-content;
  border: none;
  background: transparent;
  color: var(--text-muted);
  font-family: inherit;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}

.ax-back:hover {
  color: var(--text-primary);
}

.ax-discover-status {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 60px;
  color: var(--text-muted);
}

.ax-project-hero {
  display: flex;
  gap: 20px;
  align-items: center;
  padding: 22px;
  background: var(--surface-2);
  border: 1px solid var(--surface-5);
  border-radius: var(--panel-radius);
}

.ax-project-hero-logo {
  width: 96px;
  height: 96px;
  flex-shrink: 0;
  border-radius: var(--card-radius);
  background: var(--surface-4);
  overflow: hidden;
  display: flex;
  align-items: center;
  justify-content: center;
}

.ax-project-hero-logo img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.ax-project-hero-logo i {
  font-size: 36px;
  color: var(--text-muted);
}

.ax-project-hero-copy {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.ax-project-hero-title {
  margin: 0;
  font-size: 26px;
  font-weight: 700;
  color: var(--text-primary);
}

.ax-project-hero-summary {
  margin: 0;
  font-size: 13.5px;
  color: var(--text-secondary);
  max-width: 720px;
}

.ax-description {
  line-height: 1.65;
  font-size: 13.5px;
  color: var(--text-secondary);
  overflow-x: auto;
}

.ax-markdown :deep(img) {
  max-width: 100%;
}

.ax-markdown :deep(h2),
.ax-markdown :deep(h3) {
  margin: 18px 0 8px;
  font-size: 16px;
  font-weight: 700;
  color: var(--text-primary);
}

.ax-markdown :deep(p) {
  margin: 0 0 10px;
}

.ax-markdown :deep(a) {
  color: var(--primary);
  text-decoration: none;
}

.ax-markdown :deep(a:hover) {
  text-decoration: underline;
}

.ax-markdown :deep(code) {
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--surface-4);
  font-family: var(--font-mono);
  font-size: 12px;
}

.ax-version-section {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.ax-install-bar {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}

.ax-install-bar label {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.ax-install-ok {
  font-size: 12.5px;
  color: var(--success-ink);
  font-weight: 600;
}

.ax-install-error {
  font-size: 12.5px;
  color: var(--danger-ink);
  font-weight: 600;
}

.ax-version-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 14px 18px;
}

.ax-version-main {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.ax-version-main strong {
  font-size: 14px;
  color: var(--text-primary);
}

.ax-version-sub {
  font-size: 12.5px;
  color: var(--text-muted);
}

.ax-version-chips {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  margin-top: 4px;
}

.action-chip {
  cursor: pointer;
  font-family: inherit;
  font-size: 12px;
}

.action-chip.active {
  border-color: var(--accent-line);
  color: var(--accent);
  background: color-mix(in srgb, var(--accent) 12%, transparent);
}

.action-chip:disabled {
  cursor: wait;
  opacity: 0.65;
}

.description-translate {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
</style>