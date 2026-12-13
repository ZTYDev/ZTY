<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { getFavoriteWorlds, type WorldInfo } from '@/api'
import { useVersionStore } from '@/stores/version'
import { loaderIcon } from '@/utils/mcIcons'

const router = useRouter()
const versionStore = useVersionStore()

const worlds = ref<WorldInfo[]>([])
const loadingWorlds = ref(false)
const activeTab = ref('instances')

const favoriteInstances = computed(() =>
  versionStore.versions.filter((version) => version.favorite && version.installed)
)

function openInstance(id: string) {
  void router.push(`/instance/${encodeURIComponent(id)}`)
}

onMounted(async () => {
  await versionStore.loadVersions().catch(() => {})
  loadingWorlds.value = true
  try {
    worlds.value = (await getFavoriteWorlds()) || []
  } catch {
    worlds.value = []
  } finally {
    loadingWorlds.value = false
  }
})
</script>

<template>
  <div class="ax-page ax-page-wide">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">收藏</h1>
        <p class="ax-page-sub">常用实例与世界都在这里</p>
      </div>
    </header>

    <div class="ax-tabs">
      <button class="ax-tab" :class="{ active: activeTab === 'instances' }" @click="activeTab = 'instances'">
        实例 <span class="count">{{ favoriteInstances.length }}</span>
      </button>
      <button class="ax-tab" :class="{ active: activeTab === 'worlds' }" @click="activeTab = 'worlds'">
        世界 <span class="count">{{ worlds.length }}</span>
      </button>
    </div>

    <div v-if="activeTab === 'instances'">
      <div v-if="favoriteInstances.length" class="ax-grid auto">
        <article
          v-for="version in favoriteInstances"
          :key="version.id"
          class="ax-instance-card"
          @click="openInstance(version.id)"
        >
          <div class="fav-top">
            <div class="fav-icon">
              <img :src="loaderIcon(version.mod_loader)" alt="" />
            </div>
            <div class="fav-copy">
              <strong>{{ version.display_name || version.name || version.version_id }}</strong>
              <span>{{ version.version_id }} · {{ version.mod_loader || '原版' }}</span>
            </div>
          </div>
        </article>
      </div>
      <div v-else class="ax-empty">
        <i class="pi pi-star"></i>
        <span>还没有收藏实例, 在实例库中点亮星标即可</span>
        <button class="ax-btn primary" @click="router.push('/library')">去实例库</button>
      </div>
    </div>

    <div v-else>
      <div v-if="loadingWorlds" class="ax-empty small">
        <i class="pi pi-spin pi-spinner"></i>
        <span>正在加载</span>
      </div>
      <div v-else-if="worlds.length" class="ax-grid auto">
        <article v-for="world in worlds" :key="world.id" class="ax-card fav-world">
          <i class="pi pi-globe fav-world-icon"></i>
          <div class="fav-copy">
            <strong>{{ world.name }}</strong>
            <span>{{ world.file_name }}</span>
          </div>
        </article>
      </div>
      <div v-else class="ax-empty">
        <i class="pi pi-globe"></i>
        <span>还没有收藏世界</span>
        <button class="ax-btn primary" @click="router.push('/worlds')">去世界页</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ax-instance-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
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

.fav-top {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.fav-icon {
  width: 48px;
  height: 48px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--ctl-radius);
  background: var(--surface-4);
}

.fav-icon img {
  width: 34px;
  height: 34px;
  object-fit: contain;
  image-rendering: pixelated;
}

.fav-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.fav-copy strong {
  font-size: 14px;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.fav-copy span {
  font-size: 12px;
  color: var(--text-muted);
}

.fav-world {
  display: flex;
  align-items: center;
  gap: 12px;
}

.fav-world-icon {
  font-size: 22px;
  color: var(--text-muted);
}
</style>