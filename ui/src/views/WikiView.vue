<template>
  <div class="ax-page">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">Minecraft Wiki</h1>
        <p class="ax-page-sub">已用启动器内置浏览器在独立窗口中打开</p>
      </div>
      <div class="ax-header-actions">
        <button class="ax-btn ghost" @click="openWiki">
          <i class="pi pi-external-link"></i>
          <span>重新打开</span>
        </button>
        <button class="ax-btn primary" @click="openSystem">
          <i class="pi pi-globe"></i>
          <span>系统浏览器</span>
        </button>
      </div>
    </header>

    <div v-if="error" class="wiki-error">{{ error }}</div>

    <section class="ax-card wiki-hint">
      <div class="wiki-hint-icon">
        <i class="pi pi-book"></i>
      </div>
      <strong>Wiki 在内置浏览器窗口中打开</strong>
      <p>
        为避免遮挡启动器界面，Wiki 现在会打开一个独立的启动器浏览窗口。
        关闭该窗口即可结束浏览，启动器页面不会受到影响。
      </p>
      <div class="wiki-hint-actions">
        <button class="ax-btn primary" @click="openWiki">
          <i class="pi pi-external-link"></i>
          <span>打开 Minecraft Wiki</span>
        </button>
        <button class="ax-btn ghost" @click="openSystem">
          <i class="pi pi-globe"></i>
          <span>改用系统浏览器</span>
        </button>
      </div>
    </section>
  </div>
</template>

<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { open as shellOpen } from '@tauri-apps/plugin-shell'
import { openInternalBrowser } from '@/api/browser'

const WIKI_URL = 'https://zh.minecraft.wiki/'

const error = ref('')

async function openWiki() {
  error.value = ''
  try {
    await openInternalBrowser(WIKI_URL, 'Minecraft Wiki')
  } catch (e) {
    error.value = `打开内置浏览器失败: ${e instanceof Error ? e.message : String(e)}`
  }
}

async function openSystem() {
  try {
    await shellOpen(WIKI_URL)
  } catch (e) {
    console.warn('打开系统浏览器失败，尝试 window.open:', e)
    window.open(WIKI_URL, '_blank')
  }
}

onMounted(() => {
  void openWiki()
})
</script>

<style scoped>
.wiki-error {
  padding: 10px 14px;
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--danger) 12%, transparent);
  color: var(--danger-ink);
  font-size: 13px;
  font-weight: 600;
}

.wiki-hint {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  padding: 48px 24px;
  text-align: center;
}

.wiki-hint-icon {
  width: 64px;
  height: 64px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--card-radius);
  background: var(--surface-4);
  color: var(--text-secondary);
  font-size: 28px;
}

.wiki-hint strong {
  font-size: 16px;
  color: var(--text-primary);
}

.wiki-hint p {
  margin: 0;
  max-width: 520px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-muted);
}

.wiki-hint-actions {
  display: flex;
  gap: 10px;
  margin-top: 6px;
  flex-wrap: wrap;
  justify-content: center;
}
</style>