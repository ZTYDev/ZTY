<template>
  <div class="pcl-page">
    <section class="pcl-card">
      <div class="pcl-card-head-row">
        <h2 class="pcl-card-title"><i class="pi pi-book"></i>百科</h2>
        <button type="button" class="pcl-mini-btn primary" :disabled="busy" @click="openInternal">
          <i :class="busy ? 'pi pi-spin pi-spinner' : 'pi pi-external-link'"></i>
          打开百科
        </button>
      </div>
      <p class="pcl-hint">
        百科会在启动器的独立浏览窗口中打开，不影响启动器本身的操作。
      </p>
      <p v-if="error" class="pcl-hint error">{{ error }}</p>

      <div class="pcl-wiki-links">
        <button
          v-for="site in sites"
          :key="site.url"
          type="button"
          class="pcl-wiki-link"
          @click="openSite(site.url)"
        >
          <i :class="site.icon"></i>
          <span class="pcl-wiki-text">
            <strong>{{ site.name }}</strong>
            <small>{{ site.desc }}</small>
          </span>
          <i class="pi pi-angle-right pcl-wiki-arrow"></i>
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

const sites = [
  { name: '中文 Minecraft Wiki', desc: '方块、生物、合成与机制', url: WIKI_URL, icon: 'pi pi-book' },
  { name: 'Minecraft Wiki（英文）', desc: '最完整的一手资料', url: 'https://minecraft.wiki/', icon: 'pi pi-globe' },
  { name: 'Modrinth', desc: 'Mod / 整合包 / 资源包下载', url: 'https://modrinth.com/', icon: 'pi pi-box' },
  { name: 'CurseForge', desc: '老牌 Mod 社区', url: 'https://www.curseforge.com/minecraft', icon: 'pi pi-th-large' }
]

const busy = ref(false)
const error = ref('')

async function openInternal() {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    await openInternalBrowser(WIKI_URL, 'Minecraft Wiki')
  } catch (e) {
    error.value = `打开百科失败：${e instanceof Error ? e.message : String(e)}`
  } finally {
    busy.value = false
  }
}

async function openSite(url: string) {
  error.value = ''
  try {
    await openInternalBrowser(url, 'Minecraft Wiki')
  } catch (e) {
    // 内置浏览器不可用时退回系统浏览器, 不让入口变成死路
    try {
      await shellOpen(url)
    } catch {
      window.open(url, '_blank')
    }
    error.value = `内置浏览器不可用，已改用系统浏览器`
  }
}

onMounted(() => {
  void openInternal()
})
</script>

<style scoped>
.pcl-page {
  max-width: 900px;
}

.pcl-card {
  padding: 16px 18px;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-card-head-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 10px;
}

.pcl-card-title {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-card-title i {
  color: #1370f3;
}

.pcl-hint {
  margin: 0 0 12px;
  font-size: 12.5px;
  color: #8c8c8c;
  line-height: 1.6;
}

.pcl-hint.error {
  color: #e03131;
}

.pcl-wiki-links {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.pcl-wiki-link {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid #eef4fc;
  border-radius: 4px;
  background: #fff;
  text-align: left;
  cursor: pointer;
}

.pcl-wiki-link:hover {
  border-color: #4890f5;
  background: #f3f8ff;
}

.pcl-wiki-link > i:first-child {
  color: #1370f3;
  font-size: 16px;
}

.pcl-wiki-arrow {
  margin-left: auto;
  color: #c3cbd6;
  font-size: 12px;
}

.pcl-wiki-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.pcl-wiki-text strong {
  font-size: 13px;
  color: #343d4a;
}

.pcl-wiki-text small {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-mini-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  height: 28px;
  padding: 0 9px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #1370f3;
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
}

.pcl-mini-btn.primary {
  border-color: #4890f5;
  background: #1370f3;
  color: #fff;
}

.pcl-mini-btn:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}
</style>
