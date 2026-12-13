<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  downloadVersionWithLoaders,
  fetchModLoaderVersions,
  fetchVersionManifest,
  type ModLoaderSpec,
  type ModLoaderType
} from '@/api'
import { useVersionStore } from '@/stores/version'
import { loaderIcon } from '@/utils/mcIcons'

const route = useRoute()
const router = useRouter()
const versionStore = useVersionStore()

const step = ref(1)
const targetVersion = ref('')
const loader = ref<'vanilla' | ModLoaderType>('vanilla')
const loaderVersion = ref('')
const newName = ref('')

const versions = ref<{ id: string; type: string }[]>([])
const loaderVersions = ref<{ version: string; display_name: string; stable: boolean }[]>([])
const loadingManifest = ref(false)
const loadingLoaders = ref(false)
const upgrading = ref(false)
const error = ref('')
const message = ref('')

const loaderOptions = [
  { id: 'vanilla', label: '原版' },
  { id: 'fabric', label: 'Fabric' },
  { id: 'forge', label: 'Forge' },
  { id: 'quilt', label: 'Quilt' },
  { id: 'neoforge', label: 'NeoForge' }
]

const sourceVersion = computed(() => {
  const id = String(route.params.id || '')
  return versionStore.versions.find((item) => item.id === id || item.version_id === id) || null
})

const releaseVersions = computed(() => versions.value.filter((v) => v.type === 'release'))

const canExecute = computed(() => !!targetVersion.value && !upgrading.value)

async function loadManifest() {
  loadingManifest.value = true
  try {
    const manifest = await fetchVersionManifest()
    versions.value = (manifest.versions || []).map((v) => ({ id: v.id, type: v.type }))
  } catch (e) {
    error.value = e instanceof Error ? e.message : '获取版本清单失败'
  } finally {
    loadingManifest.value = false
  }
}

async function loadLoaderVersions() {
  if (loader.value === 'vanilla' || !targetVersion.value) {
    loaderVersions.value = []
    loaderVersion.value = ''
    return
  }
  loadingLoaders.value = true
  try {
    const result = await fetchModLoaderVersions(targetVersion.value, loader.value as ModLoaderType)
    loaderVersions.value = result.versions || []
    loaderVersion.value =
      loaderVersions.value.find((v) => v.stable)?.version || loaderVersions.value[0]?.version || ''
  } catch (e) {
    error.value = e instanceof Error ? e.message : '获取加载器版本失败'
  } finally {
    loadingLoaders.value = false
  }
}

function next() {
  if (step.value === 1 && !targetVersion.value) {
    error.value = '请选择目标游戏版本'
    return
  }
  error.value = ''
  step.value = Math.min(3, step.value + 1)
}

function back() {
  error.value = ''
  step.value = Math.max(1, step.value - 1)
}

async function execute() {
  if (!targetVersion.value) return
  upgrading.value = true
  error.value = ''
  message.value = ''
  try {
    const specs: ModLoaderSpec[] | null =
      loader.value === 'vanilla'
        ? null
        : [{ loader: loader.value as ModLoaderType, loader_version: loaderVersion.value }]
    const name =
      newName.value.trim() ||
      `${sourceVersion.value?.display_name || sourceVersion.value?.name || '实例'} (${targetVersion.value})`
    await downloadVersionWithLoaders(targetVersion.value, specs, true, name)
    message.value = '新实例已开始创建，下载进度可在下载中心查看'
    await versionStore.loadVersions().catch(() => {})
    setTimeout(() => router.push('/library'), 1400)
  } catch (e) {
    error.value = e instanceof Error ? e.message : '创建新实例失败'
  } finally {
    upgrading.value = false
  }
}

watch([targetVersion, loader], loadLoaderVersions)

onMounted(async () => {
  await versionStore.loadVersions().catch(() => {})
  await loadManifest()
  targetVersion.value = releaseVersions.value[0]?.id || ''
})
</script>

<template>
  <div class="ax-page">
    <button class="ax-back" @click="router.back()">
      <i class="pi pi-arrow-left"></i>
      <span>返回</span>
    </button>

    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">升级实例</h1>
        <p class="ax-page-sub">
          把
          {{ sourceVersion ? (sourceVersion.display_name || sourceVersion.name) : '当前实例' }}
          迁移到一个新版本, 旧实例会完整保留
        </p>
      </div>
    </header>

    <div v-if="message" class="ax-toast ok">{{ message }}</div>
    <div v-if="error" class="ax-toast err">{{ error }}</div>

    <ol class="upgrade-steps">
      <li v-for="n in 3" :key="n" class="upgrade-step" :class="{ active: step === n, done: step > n }">
        <span class="upgrade-step-index">{{ n }}</span>
        <span>{{ ['选择目标版本', '选择加载器', '确认迁移'][n - 1] }}</span>
      </li>
    </ol>

    <section v-if="step === 1" class="ax-card upgrade-panel">
      <div class="upgrade-field">
        <label>目标游戏版本</label>
        <select v-model="targetVersion" class="ax-select" :disabled="loadingManifest">
          <option v-if="loadingManifest" value="">正在加载版本清单</option>
          <option v-for="version in releaseVersions" :key="version.id" :value="version.id">
            {{ version.id }}
          </option>
        </select>
      </div>
      <div v-if="sourceVersion" class="upgrade-source">
        <span>当前版本</span>
        <div class="upgrade-source-row">
          <img :src="loaderIcon(sourceVersion.mod_loader)" alt="" class="upgrade-source-icon" />
          <strong>{{ sourceVersion.version_id || sourceVersion.id }}</strong>
          <span class="ax-chip">{{ sourceVersion.mod_loader || '原版' }}</span>
        </div>
      </div>
      <div class="upgrade-actions">
        <button class="ax-btn primary" @click="next">下一步</button>
      </div>
    </section>

    <section v-else-if="step === 2" class="ax-card upgrade-panel">
      <div class="upgrade-field">
        <label>模组加载器</label>
        <div class="upgrade-loader-pills">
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
      <div v-if="loader !== 'vanilla'" class="upgrade-field">
        <label>加载器版本</label>
        <select v-model="loaderVersion" class="ax-select" :disabled="loadingLoaders">
          <option v-if="loadingLoaders" value="">正在加载</option>
          <option v-for="item in loaderVersions" :key="item.version" :value="item.version">
            {{ item.display_name || item.version }}
          </option>
        </select>
      </div>
      <div class="upgrade-actions">
        <button class="ax-btn ghost" @click="back">上一步</button>
        <button class="ax-btn primary" @click="next">下一步</button>
      </div>
    </section>

    <section v-else class="ax-card upgrade-panel">
      <div class="upgrade-field">
        <label>新实例名称</label>
        <input
          v-model="newName"
          class="ax-input"
          type="text"
          :placeholder="`${sourceVersion?.display_name || sourceVersion?.name || '实例'} (${targetVersion})`"
        />
      </div>

      <dl class="upgrade-summary">
        <div>
          <dt>迁移来源</dt>
          <dd>{{ sourceVersion?.display_name || sourceVersion?.name || '当前实例' }}</dd>
        </div>
        <div>
          <dt>目标版本</dt>
          <dd>{{ targetVersion }}</dd>
        </div>
        <div>
          <dt>加载器</dt>
          <dd>{{ loader === 'vanilla' ? '原版' : `${loader} ${loaderVersion}` }}</dd>
        </div>
      </dl>

      <p class="upgrade-hint">
        将创建一个独立的新实例。旧实例及其存档、模组目录不会被删除, 可随时手动迁移或回退。
      </p>

      <div class="upgrade-actions">
        <button class="ax-btn ghost" @click="back">上一步</button>
        <button class="ax-btn primary" :disabled="!canExecute" @click="execute">
          <i :class="upgrading ? 'pi pi-spin pi-spinner' : 'pi pi-arrow-up'"></i>
          <span>{{ upgrading ? '正在创建' : '开始迁移' }}</span>
        </button>
      </div>
    </section>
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

.upgrade-steps {
  display: flex;
  gap: 8px;
  margin: 0;
  padding: 0;
  list-style: none;
  flex-wrap: wrap;
}

.upgrade-step {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 14px;
  border-radius: 999px;
  border: 1px solid var(--surface-5);
  background: var(--surface-2);
  color: var(--text-muted);
  font-size: 13px;
  font-weight: 600;
}

.upgrade-step-index {
  width: 20px;
  height: 20px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 999px;
  background: var(--surface-4);
  font-size: 11.5px;
}

.upgrade-step.active {
  border-color: var(--primary);
  color: var(--text-primary);
}

.upgrade-step.active .upgrade-step-index {
  background: var(--primary);
  color: #fff;
}

.upgrade-step.done {
  color: var(--success-ink);
}

.upgrade-step.done .upgrade-step-index {
  background: var(--success);
  color: #fff;
}

.upgrade-panel {
  display: flex;
  flex-direction: column;
  gap: 18px;
  max-width: 640px;
}

.upgrade-field {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.upgrade-field label {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.upgrade-loader-pills {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}

.upgrade-loader-pills .ax-tab {
  border: 1px solid var(--surface-5);
}

.upgrade-source {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.upgrade-source > span {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.upgrade-source-row {
  display: flex;
  align-items: center;
  gap: 10px;
}

.upgrade-source-icon {
  width: 32px;
  height: 32px;
  object-fit: contain;
  image-rendering: pixelated;
}

.upgrade-source-row strong {
  font-size: 15px;
  color: var(--text-primary);
}

.upgrade-summary {
  margin: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.upgrade-summary div {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  padding-bottom: 8px;
  border-bottom: 1px dashed var(--surface-5);
  font-size: 13px;
}

.upgrade-summary dt {
  color: var(--text-muted);
}

.upgrade-summary dd {
  margin: 0;
  font-weight: 600;
  color: var(--text-primary);
  text-align: right;
  word-break: break-all;
}

.upgrade-hint {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.6;
  color: var(--text-muted);
}

.upgrade-actions {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
}
</style>