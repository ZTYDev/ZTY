<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import {
  searchMods,
  type ModPlatformSearchResult
} from '@/api'

const router = useRouter()

const tabs = [
  { id: 'mod', label: '模组' },
  { id: 'modpack', label: '整合包' },
  { id: 'resourcepack', label: '资源包' },
  { id: 'shader', label: '光影' },
  { id: 'datapack', label: '数据包' }
]

const activeType = ref('mod')
const keyword = ref('')
const sortBy = ref('downloads')
const loading = ref(false)
const error = ref('')
const results = ref<ModPlatformSearchResult[]>([])

const AUTO_TRANSLATE_KEY = 'zty_auto_translate'
const autoTranslate = ref(localStorage.getItem(AUTO_TRANSLATE_KEY) !== '0')

let requestToken = 0

async function load() {
  const token = ++requestToken
  loading.value = true
  error.value = ''
  try {
    const data = await searchMods('Modrinth', keyword.value.trim(), {
      project_type: activeType.value,
      sort_by: sortBy.value,
      limit: 40,
      offset: 0,
      auto_translate: autoTranslate.value
    })
    if (token !== requestToken) return
    results.value = data || []
  } catch (e) {
    if (token !== requestToken) return
    results.value = []
    error.value = e instanceof Error ? e.message : '加载失败'
  } finally {
    if (token === requestToken) loading.value = false
  }
}

function openProject(project: ModPlatformSearchResult) {
  void router.push({
    path: `/project/${encodeURIComponent(project.project_id)}`,
    query: { platform: project.platform, type: activeType.value, slug: project.slug }
  })
}

function formatDownloads(value: number) {
  if (!value) return '0'
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`
  if (value >= 1_000) return `${(value / 1_000).toFixed(1)}K`
  return String(value)
}

function projectTitle(project: ModPlatformSearchResult) {
  return project.translated_name || project.name
}

function projectSummary(project: ModPlatformSearchResult) {
  return project.translated_summary || project.summary
}

onMounted(load)
watch([activeType, sortBy], load)

function toggleAutoTranslate() {
  autoTranslate.value = !autoTranslate.value
  localStorage.setItem(AUTO_TRANSLATE_KEY, autoTranslate.value ? '1' : '0')
  void load()
}

let searchTimer: ReturnType<typeof setTimeout> | null = null
function onSearchInput() {
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(load, 400)
}

const activeLabel = computed(() => tabs.find((tab) => tab.id === activeType.value)?.label || '内容')
</script>

<template>
  <div class="ax-page ax-page-wide">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">发现内容</h1>
        <p class="ax-page-sub">从 Modrinth 浏览模组、整合包、资源包与光影</p>
      </div>
      <div class="ax-header-actions">
        <div class="ax-search discover-search">
          <i class="pi pi-search"></i>
          <input
            v-model="keyword"
            class="ax-input"
            type="text"
            :placeholder="`搜索${activeLabel}`"
            @input="onSearchInput"
            @keyup.enter="load"
          />
        </div>
        <select v-model="sortBy" class="ax-select">
          <option value="downloads">下载量</option>
          <option value="relevance">相关度</option>
          <option value="newest">最新发布</option>
          <option value="updated">最近更新</option>
        </select>
        <button
          class="ax-btn auto-translate-btn"
          :class="{ active: autoTranslate }"
          :title="autoTranslate ? '已开启：自动把英文名称与简介翻译为中文' : '已关闭自动翻译'"
          @click="toggleAutoTranslate"
        >
          <i class="pi pi-language"></i>
          自动翻译{{ autoTranslate ? '：开' : '：关' }}
        </button>
        <button class="ax-btn" @click="router.push('/lab/mod-translation')">
          <i class="pi pi-globe"></i>
          模组翻译
        </button>
      </div>
    </header>

    <div class="ax-tabs">
      <button
        v-for="tab in tabs"
        :key="tab.id"
        class="ax-tab"
        :class="{ active: activeType === tab.id }"
        @click="activeType = tab.id"
      >
        {{ tab.label }}
      </button>
    </div>

    <div v-if="loading" class="ax-discover-status">
      <i class="pi pi-spin pi-spinner"></i>
      <span>正在加载 {{ activeLabel }}</span>
    </div>

    <div v-else-if="error" class="ax-empty">
      <i class="pi pi-exclamation-triangle"></i>
      <span>{{ error }}</span>
      <button class="ax-btn" @click="load">重试</button>
    </div>

    <div v-else-if="results.length" class="ax-grid auto">
      <article
        v-for="project in results"
        :key="project.project_id"
        class="ax-project-card"
        @click="openProject(project)"
      >
        <div class="ax-project-logo">
          <img v-if="project.logo_url" :src="project.logo_url" alt="" loading="lazy" />
          <i v-else class="pi pi-box"></i>
        </div>
        <div class="ax-project-body">
          <strong class="ax-project-name">{{ projectTitle(project) }}</strong>
          <span class="ax-project-author">{{ project.author || '未知作者' }}</span>
          <p class="ax-project-summary">{{ projectSummary(project) }}</p>
          <div class="ax-project-foot">
            <span class="ax-chip">
              <i class="pi pi-download"></i>
              {{ formatDownloads(project.downloads) }}
            </span>
            <span v-if="project.categories?.length" class="ax-chip">
              {{ project.categories[0] }}
            </span>
          </div>
        </div>
      </article>
    </div>

    <div v-else class="ax-empty">
      <i class="pi pi-search"></i>
      <span>没有找到相关内容</span>
    </div>
  </div>
</template>

<style scoped>
.discover-search {
  width: 260px;
}

.auto-translate-btn.active {
  border-color: var(--accent-line);
  color: var(--accent);
  background: color-mix(in srgb, var(--accent) 12%, transparent);
}

.ax-discover-status {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 60px;
  color: var(--text-muted);
  font-size: 14px;
}

.ax-project-card {
  display: flex;
  gap: 14px;
  padding: 14px;
  background: var(--surface-2);
  border: 1px solid var(--surface-5);
  border-radius: var(--card-radius);
  cursor: pointer;
  transition: border-color 0.15s ease, transform 0.12s ease, background-color 0.15s ease;
}

.ax-project-card:hover {
  border-color: var(--accent-line);
  background: var(--surface-3);
  transform: translateY(-1px);
}

.ax-project-logo {
  width: 64px;
  height: 64px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--ctl-radius);
  background: var(--surface-4);
  overflow: hidden;
}

.ax-project-logo img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.ax-project-logo i {
  font-size: 26px;
  color: var(--text-muted);
}

.ax-project-body {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
  flex: 1;
}

.ax-project-name {
  font-size: 15px;
  font-weight: 700;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ax-project-author {
  font-size: 12px;
  color: var(--text-muted);
}

.ax-project-summary {
  margin: 2px 0 6px;
  font-size: 12.5px;
  line-height: 1.45;
  color: var(--text-secondary);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.ax-project-foot {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  margin-top: auto;
}
</style>