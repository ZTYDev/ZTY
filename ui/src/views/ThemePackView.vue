<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { readTextFile, openFileDialog } from '@/api'

interface ThemePage {
  title: string
  html: string
}

const STORAGE_KEY = 'zty-theme-pack-pages'

const route = useRoute()
const packId = computed(() => decodeURIComponent(String(route.params.packId || '')))
const pageId = computed(() => decodeURIComponent(String(route.params.pageId || '')))
const pageKey = computed(() => `${packId.value}:${pageId.value}`)

const pages = ref<Record<string, ThemePage>>({})
const error = ref('')
const importing = ref(false)

function readPages() {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    pages.value = raw ? JSON.parse(raw) : {}
  } catch {
    pages.value = {}
  }
}

const currentPage = computed(() => pages.value[pageKey.value] || null)

async function importPage() {
  const path = await openFileDialog('选择主题页面 HTML', 'html').catch(() => null)
  if (!path) return
  importing.value = true
  error.value = ''
  try {
    const html = await readTextFile(path)
    pages.value = {
      ...pages.value,
      [pageKey.value]: { title: `${packId.value} / ${pageId.value}`, html }
    }
    localStorage.setItem(STORAGE_KEY, JSON.stringify(pages.value))
  } catch (e) {
    error.value = e instanceof Error ? e.message : '导入主题页面失败'
  } finally {
    importing.value = false
  }
}

function removePage() {
  const next = { ...pages.value }
  delete next[pageKey.value]
  pages.value = next
  localStorage.setItem(STORAGE_KEY, JSON.stringify(next))
}

watch(pageKey, readPages, { immediate: true })
</script>

<template>
  <div class="ax-page ax-page-wide">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">{{ currentPage?.title || pageKey }}</h1>
        <p class="ax-page-sub">主题包自定义页面 · {{ pageKey }}</p>
      </div>
      <div class="ax-header-actions">
        <button v-if="currentPage" class="ax-btn ghost" @click="removePage">
          <i class="pi pi-trash"></i>
          <span>移除页面</span>
        </button>
        <button class="ax-btn primary" :disabled="importing" @click="importPage">
          <i :class="importing ? 'pi pi-spin pi-spinner' : 'pi pi-upload'"></i>
          <span>{{ currentPage ? '替换 HTML' : '导入页面 HTML' }}</span>
        </button>
      </div>
    </header>

    <div v-if="error" class="ax-toast err">{{ error }}</div>

    <section v-if="currentPage" class="theme-frame">
      <iframe
        class="theme-frame-body"
        sandbox="allow-scripts"
        referrerpolicy="no-referrer"
        :srcdoc="currentPage.html"
      ></iframe>
    </section>

    <div v-else class="ax-empty" style="min-height: 40vh">
      <i class="pi pi-window-maximize"></i>
      <span>这个主题包页面还没有内容, 导入一个 HTML 文件即可显示</span>
      <button class="ax-btn primary" @click="importPage">导入页面 HTML</button>
    </div>
  </div>
</template>

<style scoped>
.ax-toast.err {
  padding: 10px 14px;
  border-radius: var(--ctl-radius);
  font-size: 13px;
  font-weight: 600;
  background: color-mix(in srgb, var(--danger) 12%, transparent);
  color: var(--danger-ink);
}

.theme-frame {
  border: 1px solid var(--surface-5);
  border-radius: var(--panel-radius);
  background: var(--surface-2);
  overflow: hidden;
}

.theme-frame-body {
  display: block;
  width: 100%;
  min-height: 60vh;
  border: 0;
  background: transparent;
  padding: 20px;
  font-size: 13.5px;
  line-height: 1.65;
  color: var(--text-secondary);
}

.theme-frame-body :deep(img) {
  max-width: 100%;
}
</style>