<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useVersionStore, type Version } from '@/stores/version'
import { loaderIcon, UI_ICONS } from '@/utils/mcIcons'
import { openModsFolder } from '@/api'
import { openVersionLogsDir } from '@/api/versionLogs'

const route = useRoute()
const router = useRouter()
const versionStore = useVersionStore()

const activeTab = ref('overview')
const tabs = [
  { id: 'overview', label: '概览' },
  { id: 'worlds', label: '世界' },
  { id: 'screenshots', label: '截图' },
  { id: 'mods', label: '模组' },
  { id: 'files', label: '文件' },
  { id: 'logs', label: '日志' }
]

onMounted(() => {
  versionStore.loadVersions().catch(() => {})
})

const version = computed<Version | null>(() => {
  const id = String(route.params.id || '')
  return versionStore.versions.find((item) => item.id === id || item.version_id === id) || null
})

const displayName = computed(
  () => version.value?.display_name || version.value?.name || version.value?.version_id || '实例'
)

function loaderLabel(v?: Version | null) {
  const loader = (v?.mod_loader || '').toLowerCase()
  if (loader.includes('neoforge') || loader.includes('neo-forge')) return 'NeoForge'
  if (loader.includes('fabric')) return 'Fabric'
  if (loader.includes('quilt')) return 'Quilt'
  if (loader.includes('forge')) return 'Forge'
  if (loader.includes('optifine')) return 'OptiFine'
  return '原版'
}

function versionTypeLabel(v?: Version | null) {
  const type = (v?.version_type || v?.type || '').toLowerCase()
  if (type === 'release') return '正式版'
  if (type === 'snapshot') return '快照'
  if (type.startsWith('old')) return '远古版'
  return type || '正式版'
}

function playTimeText(seconds?: number) {
  if (!seconds) return '暂无记录'
  const hours = Math.floor(seconds / 3600)
  const minutes = Math.floor((seconds % 3600) / 60)
  if (hours > 0) return `${hours} 小时 ${minutes} 分钟`
  return `${minutes} 分钟`
}

function lastPlayedText(v?: Version | null) {
  if (!v?.last_played) return '尚未游玩'
  return new Date(v.last_played).toLocaleString()
}

function play() {
  if (!version.value) return
  versionStore.selectVersion(version.value.id)
  void router.push({ path: '/', query: { play: version.value.id } })
}

async function openMods() {
  if (!version.value) return
  try {
    await openModsFolder(version.value.id)
  } catch {
    /* 忽略打开文件夹失败 */
  }
}

async function openLogs() {
  if (!version.value) return
  try {
    await openVersionLogsDir(version.value.id)
  } catch {
    /* 忽略打开日志目录失败 */
  }
}

function goTab(tab: string) {
  if (tab === 'worlds') return void router.push('/worlds')
  if (tab === 'screenshots') return void router.push('/screenshots')
  if (tab === 'mods') return void router.push({ path: '/mods', query: { instance: version.value?.id } })
  if (tab === 'logs') return void router.push('/logs')
  activeTab.value = tab
}
</script>

<template>
  <div v-if="version" class="ax-page ax-page-wide">
    <header class="ax-instance-hero">
      <div class="ax-hero-icon">
        <img :src="loaderIcon(version.mod_loader)" alt="" />
      </div>
      <div class="ax-hero-copy">
        <span class="ax-hero-kicker">{{ versionTypeLabel(version) }} · {{ loaderLabel(version) }}</span>
        <h1 class="ax-hero-title">{{ displayName }}</h1>
        <div class="ax-hero-meta">
          <span class="ax-chip">{{ version.version_id || version.id }}</span>
          <span v-if="version.java_version" class="ax-chip">Java {{ version.java_version }}</span>
          <span v-if="version.isolated" class="ax-chip">版本隔离</span>
        </div>
      </div>
      <div class="ax-hero-actions">
        <button class="ax-btn ghost" @click="router.push(`/instance/${encodeURIComponent(version.id)}/files`)">
          <i class="pi pi-folder-open"></i>
          <span>文件</span>
        </button>
        <button class="ax-btn ghost" @click="router.push(`/instance/${encodeURIComponent(version.id)}/upgrade`)">
          <i class="pi pi-arrow-up"></i>
          <span>升级</span>
        </button>
        <button class="ax-btn primary" @click="play">
          <i class="pi pi-play"></i>
          <span>启动</span>
        </button>
      </div>
    </header>

    <div class="ax-tabs">
      <button
        v-for="tab in tabs"
        :key="tab.id"
        class="ax-tab"
        :class="{ active: activeTab === tab.id }"
        @click="goTab(tab.id)"
      >
        {{ tab.label }}
      </button>
    </div>

    <section v-if="activeTab === 'overview'" class="ax-overview">
      <div class="ax-card ax-stat-card">
        <span>总游玩时长</span>
        <strong>{{ playTimeText(version.play_time) }}</strong>
      </div>
      <div class="ax-card ax-stat-card">
        <span>上次游玩</span>
        <strong class="small">{{ lastPlayedText(version) }}</strong>
      </div>
      <div class="ax-card ax-stat-card">
        <span>游戏版本</span>
        <strong>{{ version.version_id || version.id }}</strong>
      </div>
      <div class="ax-card ax-stat-card">
        <span>加载器</span>
        <strong>{{ loaderLabel(version) }} {{ version.mod_loader_version || '' }}</strong>
      </div>

      <div class="ax-card ax-detail-card">
        <div class="ax-card-head">
          <h3>实例信息</h3>
          <button class="ax-link" @click="openLogs">
            <i class="pi pi-file-text"></i> 打开日志目录
          </button>
        </div>
        <dl class="ax-detail-list">
          <div><dt>实例 ID</dt><dd>{{ version.id }}</dd></div>
          <div><dt>安装目录隔离</dt><dd>{{ version.isolated ? '已开启' : '未开启' }}</dd></div>
          <div><dt>继承版本</dt><dd>{{ version.inherits_from || '无' }}</dd></div>
          <div><dt>安装日期</dt><dd>{{ version.downloadTime || version.date || '未知' }}</dd></div>
        </dl>
      </div>

      <div class="ax-card ax-detail-card">
        <div class="ax-card-head">
          <h3>快捷入口</h3>
        </div>
        <div class="ax-quick-links">
          <button class="ax-quick-link" @click="router.push('/worlds')">
            <img :src="UI_ICONS.worlds" alt="" />
            <span>世界</span>
          </button>
          <button class="ax-quick-link" @click="router.push('/screenshots')">
            <img :src="UI_ICONS.screenshots" alt="" />
            <span>截图</span>
          </button>
          <button class="ax-quick-link" @click="openMods">
            <img :src="UI_ICONS.blocks" alt="" />
            <span>模组</span>
          </button>
          <button class="ax-quick-link" @click="router.push('/logs')">
            <img :src="UI_ICONS.fileText" alt="" />
            <span>日志</span>
          </button>
        </div>
      </div>
    </section>
  </div>

  <div v-else class="ax-empty" style="min-height: 60vh">
    <i class="pi pi-box"></i>
    <span>未找到该实例</span>
    <button class="ax-btn primary" @click="router.push('/library')">返回实例库</button>
  </div>
</template>

<style scoped>
.ax-instance-hero {
  display: flex;
  align-items: center;
  gap: 18px;
  padding: 22px;
  background: var(--surface-2);
  border: 1px solid var(--surface-5);
  border-radius: var(--panel-radius);
  flex-wrap: wrap;
}

.ax-hero-icon {
  width: 84px;
  height: 84px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--card-radius);
  background: var(--surface-4);
}

.ax-hero-icon img {
  width: 56px;
  height: 56px;
  object-fit: contain;
  image-rendering: pixelated;
}

.ax-hero-copy {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
  flex: 1;
}

.ax-hero-kicker {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-muted);
}

.ax-hero-title {
  margin: 0;
  font-size: 26px;
  font-weight: 700;
  color: var(--text-primary);
}

.ax-hero-meta {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  margin-top: 2px;
}

.ax-hero-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}

.ax-overview {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 14px;
}

.ax-stat-card {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.ax-stat-card span {
  font-size: 12.5px;
  color: var(--text-muted);
}

.ax-stat-card strong {
  font-size: 18px;
  font-weight: 700;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ax-stat-card strong.small {
  font-size: 14px;
}

.ax-detail-card {
  grid-column: 1 / -1;
}

.ax-detail-list {
  margin: 0;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px 24px;
}

.ax-detail-list div {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  font-size: 13px;
  border-bottom: 1px dashed var(--surface-5);
  padding-bottom: 8px;
}

.ax-detail-list dt {
  color: var(--text-muted);
}

.ax-detail-list dd {
  margin: 0;
  color: var(--text-primary);
  font-weight: 600;
  text-align: right;
  word-break: break-all;
}

.ax-quick-links {
  display: flex;
  gap: 10px;
  flex-wrap: wrap;
}

.ax-quick-link {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 40px;
  padding: 0 14px;
  border: 1px solid var(--surface-5);
  border-radius: 999px;
  background: var(--surface-4);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13.5px;
  font-weight: 600;
  cursor: pointer;
}

.ax-quick-link img {
  width: 18px;
  height: 18px;
  object-fit: contain;
}

.ax-quick-link:hover {
  border-color: var(--accent-line);
}

@media (max-width: 900px) {
  .ax-overview {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>