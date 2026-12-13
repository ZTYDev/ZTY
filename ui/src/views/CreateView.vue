<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import {
  downloadVersionWithLoaders,
  fetchModLoaderVersions,
  fetchVersionManifest,
  type ModLoaderSpec,
  type ModLoaderType
} from '@/api'
import { useVersionStore } from '@/stores/version'

const router = useRouter()
const versionStore = useVersionStore()

const name = ref('')
const mcVersion = ref('')
const loader = ref<'vanilla' | ModLoaderType>('vanilla')
const loaderVersion = ref('')
const isolated = ref(true)

const versions = ref<{ id: string; type: string; releaseTime: string }[]>([])
const loaderVersions = ref<{ version: string; display_name: string; stable: boolean }[]>([])
const loadingManifest = ref(false)
const loadingLoaders = ref(false)
const creating = ref(false)
const error = ref('')
const message = ref('')

const loaderOptions = [
  { id: 'vanilla', label: '原版' },
  { id: 'fabric', label: 'Fabric' },
  { id: 'forge', label: 'Forge' },
  { id: 'quilt', label: 'Quilt' },
  { id: 'neoforge', label: 'NeoForge' }
]

const releaseVersions = computed(() => versions.value.filter((v) => v.type === 'release'))
const canCreate = computed(() => !!mcVersion.value && !creating.value)

async function loadManifest() {
  loadingManifest.value = true
  try {
    const manifest = await fetchVersionManifest()
    versions.value = (manifest.versions || []).map((v) => ({
      id: v.id,
      type: v.type,
      releaseTime: v.releaseTime
    }))
    mcVersion.value = releaseVersions.value[0]?.id || versions.value[0]?.id || ''
  } catch (e) {
    error.value = e instanceof Error ? e.message : '获取版本清单失败'
  } finally {
    loadingManifest.value = false
  }
}

async function loadLoaderVersions() {
  if (loader.value === 'vanilla' || !mcVersion.value) {
    loaderVersions.value = []
    loaderVersion.value = ''
    return
  }
  loadingLoaders.value = true
  try {
    const result = await fetchModLoaderVersions(mcVersion.value, loader.value as ModLoaderType)
    loaderVersions.value = result.versions || []
    loaderVersion.value =
      loaderVersions.value.find((v) => v.stable)?.version || loaderVersions.value[0]?.version || ''
    if (!result.supported) error.value = result.reason || '该加载器不支持此版本'
  } catch (e) {
    error.value = e instanceof Error ? e.message : '获取加载器版本失败'
  } finally {
    loadingLoaders.value = false
  }
}

async function create() {
  if (!mcVersion.value) {
    error.value = '请选择游戏版本'
    return
  }
  if (loader.value !== 'vanilla' && !loaderVersion.value) {
    error.value = '请选择加载器版本'
    return
  }
  creating.value = true
  error.value = ''
  message.value = ''
  try {
    const specs: ModLoaderSpec[] | null =
      loader.value === 'vanilla'
        ? null
        : [{ loader: loader.value as ModLoaderType, loader_version: loaderVersion.value }]
    await downloadVersionWithLoaders(
      mcVersion.value,
      specs,
      isolated.value,
      name.value.trim() || undefined
    )
    message.value = '已开始创建实例，下载进度可在下载中心查看'
    await versionStore.loadVersions().catch(() => {})
    setTimeout(() => router.push('/library'), 1200)
  } catch (e) {
    error.value = e instanceof Error ? e.message : '创建实例失败'
  } finally {
    creating.value = false
  }
}

watch([mcVersion, loader], loadLoaderVersions)

onMounted(loadManifest)
</script>

<template>
  <div class="ax-page">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">创建实例</h1>
        <p class="ax-page-sub">选择原版或加载器版本，创建一个新的游戏实例</p>
      </div>
    </header>

    <div v-if="message" class="ax-toast ok">{{ message }}</div>
    <div v-if="error" class="ax-toast err">{{ error }}</div>

    <section class="ax-card create-card">
      <div class="create-field">
        <label>实例名称</label>
        <input v-model="name" class="ax-input" type="text" placeholder="留空则使用版本名称" />
      </div>

      <div class="create-field">
        <label>游戏版本</label>
        <select v-model="mcVersion" class="ax-select" :disabled="loadingManifest">
          <option v-if="loadingManifest" value="">正在加载版本清单</option>
          <option v-for="version in releaseVersions" :key="version.id" :value="version.id">
            {{ version.id }}
          </option>
        </select>
      </div>

      <div class="create-field">
        <label>模组加载器</label>
        <div class="loader-pills">
          <button
            v-for="option in loaderOptions"
            :key="option.id"
            class="ax-tab"
            :class="{ active: loader === option.id }"
            @click="loader = option.id as any"
          >
            {{ option.label }}
          </button>
        </div>
      </div>

      <div v-if="loader !== 'vanilla'" class="create-field">
        <label>加载器版本</label>
        <select v-model="loaderVersion" class="ax-select" :disabled="loadingLoaders">
          <option v-if="loadingLoaders" value="">正在加载</option>
          <option v-for="item in loaderVersions" :key="item.version" :value="item.version">
            {{ item.display_name || item.version }}
          </option>
        </select>
      </div>

      <label class="create-check">
        <input v-model="isolated" type="checkbox" />
        <span>启用版本隔离 (存档、模组与配置独立存放)</span>
      </label>

      <div class="create-actions">
        <button class="ax-btn ghost" @click="router.push('/library')">取消</button>
        <button class="ax-btn primary" :disabled="!canCreate" @click="create">
          <i :class="creating ? 'pi pi-spin pi-spinner' : 'pi pi-plus'"></i>
          <span>{{ creating ? '创建中' : '创建实例' }}</span>
        </button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.ax-toast {
  padding: 10px 14px;
  border-radius: var(--ctl-radius);
  font-size: 13px;
  font-weight: 600;
}

.ax-toast.ok {
  background: color-mix(in srgb, var(--success) 14%, transparent);
  color: var(--success-ink);
}

.ax-toast.err {
  background: color-mix(in srgb, var(--danger) 12%, transparent);
  color: var(--danger-ink);
}

.create-card {
  display: flex;
  flex-direction: column;
  gap: 18px;
  max-width: 680px;
}

.create-field {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.create-field label {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.loader-pills {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}

.loader-pills .ax-tab {
  border: 1px solid var(--surface-5);
}

.create-check {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  color: var(--text-secondary);
  cursor: pointer;
}

.create-actions {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
}
</style>