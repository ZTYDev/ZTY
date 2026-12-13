<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useVersionStore, type Version } from '@/stores/version'
import { loaderIcon } from '@/utils/mcIcons'
import { INSTANCE_EXPAND_NAME, startSharedTransition } from '@/utils/expandMotion'

const router = useRouter()
const versionStore = useVersionStore()

const activeTab = ref('all')
const search = ref('')

const tabs = [
  { id: 'all', label: '全部' },
  { id: 'installed', label: '已下载' },
  { id: 'modpacks', label: '整合包' },
  { id: 'servers', label: '服务器' },
  { id: 'custom', label: '自定义' }
]

onMounted(() => {
  versionStore.loadVersions().catch(() => {})
})

const allVersions = computed(() =>
  versionStore.versions.filter((version) => version.installed && !version.dependency_only)
)

const filtered = computed(() => {
  const keyword = search.value.trim().toLowerCase()
  let list = allVersions.value
  if (activeTab.value === 'installed') {
    list = list.filter((version) => version.installed)
  } else if (activeTab.value === 'modpacks') {
    list = list.filter((version) => !!version.mod_loader)
  } else if (activeTab.value === 'servers') {
    list = []
  } else if (activeTab.value === 'custom') {
    list = list.filter((version) => version.isolated)
  }
  if (keyword) {
    list = list.filter((version) =>
      `${version.name} ${version.version_id} ${version.mod_loader || ''}`
        .toLowerCase()
        .includes(keyword)
    )
  }
  return list
})

function counts(id: string) {
  if (id === 'all') return allVersions.value.length
  if (id === 'installed') return allVersions.value.filter((v) => v.installed).length
  if (id === 'modpacks') return allVersions.value.filter((v) => !!v.mod_loader).length
  if (id === 'servers') return 0
  return allVersions.value.filter((v) => v.isolated).length
}

function displayName(version: Version) {
  return version.display_name || version.name || version.version_id || version.id
}

function loaderLabel(version: Version) {
  const loader = (version.mod_loader || '').toLowerCase()
  if (loader.includes('neoforge') || loader.includes('neo-forge')) return 'NeoForge'
  if (loader.includes('fabric')) return 'Fabric'
  if (loader.includes('quilt')) return 'Quilt'
  if (loader.includes('forge')) return 'Forge'
  if (loader.includes('optifine')) return 'OptiFine'
  return '原版'
}

function versionTypeLabel(version: Version) {
  const type = (version.version_type || version.type || '').toLowerCase()
  if (type === 'release') return '正式版'
  if (type === 'snapshot') return '快照'
  if (type.startsWith('old')) return '远古版'
  return type || '正式版'
}

function lastPlayedText(version: Version) {
  if (!version.last_played) return '尚未游玩'
  const diff = Date.now() - new Date(version.last_played).getTime()
  const mins = Math.floor(diff / 60000)
  if (mins < 1) return '刚刚'
  if (mins < 60) return `${mins} 分钟前`
  const hours = Math.floor(mins / 60)
  if (hours < 24) return `${hours} 小时前`
  const days = Math.floor(hours / 24)
  if (days < 30) return `${days} 天前`
  return new Date(version.last_played).toLocaleDateString()
}

/** 卡片展开为详情页：卡片本身就是共享元素，由浏览器过渡到详情页顶部 */
function openInstance(version: Version, event: MouseEvent) {
  const card = event.currentTarget
  if (!(card instanceof HTMLElement)) {
    void router.push(`/instance/${encodeURIComponent(version.id)}`)
    return
  }
  startSharedTransition({
    source: card,
    name: INSTANCE_EXPAND_NAME,
    apply: () => router.push(`/instance/${encodeURIComponent(version.id)}`),
    resolveTarget: () => document.querySelector<HTMLElement>('.ax-instance-hero'),
  })
}

function play(version: Version) {
  versionStore.selectVersion(version.id)
  void router.push({ path: '/', query: { play: version.id } })
}
</script>

<template>
  <div class="ax-page ax-page-wide">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">实例库</h1>
        <p class="ax-page-sub">管理所有已安装的游戏实例，直接启动或查看详情</p>
      </div>
      <div class="ax-header-actions">
        <div class="ax-search">
          <i class="pi pi-search"></i>
          <input v-model="search" class="ax-input" type="text" placeholder="搜索实例" />
        </div>
        <button class="ax-btn primary" @click="router.push('/create')">
          <i class="pi pi-plus"></i>
          <span>创建实例</span>
        </button>
      </div>
    </header>

    <div class="ax-tabs">
      <button
        v-for="tab in tabs"
        :key="tab.id"
        class="ax-tab"
        :class="{ active: activeTab === tab.id }"
        @click="activeTab = tab.id"
      >
        {{ tab.label }}
        <span class="count">{{ counts(tab.id) }}</span>
      </button>
    </div>

    <div v-if="filtered.length" class="ax-grid auto">
      <article
        v-for="version in filtered"
        :key="version.id"
        class="ax-instance-card"
        @click="openInstance(version, $event)"
      >
        <div class="ax-instance-top">
          <div class="ax-instance-icon">
            <img :src="loaderIcon(version.mod_loader)" alt="" />
          </div>
          <div class="ax-instance-copy">
            <strong class="ax-instance-name">{{ displayName(version) }}</strong>
            <span class="ax-instance-sub">
              {{ versionTypeLabel(version) }} · {{ loaderLabel(version) }}
            </span>
          </div>
          <button class="ax-instance-play" title="启动" @click.stop="play(version)">
            <i class="pi pi-play"></i>
          </button>
        </div>
        <div class="ax-instance-meta">
          <span class="ax-chip">
            <img src="/axolotl-icons/instances/grass-block.webp" alt="" />
            {{ version.version_id || version.id }}
          </span>
          <span class="ax-chip">
            <i class="pi pi-clock"></i>
            {{ lastPlayedText(version) }}
          </span>
        </div>
      </article>
    </div>

    <div v-else class="ax-empty">
      <i class="pi pi-box"></i>
      <span>{{ allVersions.length ? '没有匹配的实例' : '还没有实例，先创建一个吧' }}</span>
      <button class="ax-btn primary" @click="router.push('/create')">创建实例</button>
    </div>
  </div>
</template>

<style scoped>
.ax-instance-card {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 14px;
  background: var(--surface-2);
  border: 1px solid var(--surface-5);
  border-radius: var(--card-radius);
  cursor: pointer;
  transition: border-color 0.15s ease, transform 0.12s ease, background-color 0.15s ease;
}

.ax-instance-card:hover {
  border-color: var(--accent-line);
  background: var(--surface-3);
  transform: translateY(-1px);
}

.ax-instance-top {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.ax-instance-icon {
  width: 52px;
  height: 52px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--ctl-radius);
  background: var(--surface-4);
}

.ax-instance-icon img {
  width: 36px;
  height: 36px;
  object-fit: contain;
  image-rendering: pixelated;
}

.ax-instance-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.ax-instance-name {
  font-size: 14.5px;
  font-weight: 700;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ax-instance-sub {
  font-size: 12.5px;
  color: var(--text-muted);
}

.ax-instance-play {
  width: 36px;
  height: 36px;
  flex-shrink: 0;
  border: none;
  border-radius: 999px;
  background: var(--primary);
  color: #fff;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: filter 0.15s ease, transform 0.1s ease;
}

.ax-instance-play:hover {
  filter: brightness(1.08);
}

.ax-instance-play:active {
  transform: scale(0.94);
}

.ax-instance-play i {
  font-size: 14px;
}

.ax-instance-meta {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
</style>