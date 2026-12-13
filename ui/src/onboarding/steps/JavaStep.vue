<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useConfigStore } from '@/stores/config'
import {
  downloadJava,
  getSupportedDistributions,
  getSupportedJavaVersions,
  openFileDialog,
  scanJavaVersions,
  validateJava,
  type JavaVersion
} from '@/api'

const emit = defineEmits<{
  (e: 'changed'): void
  (e: 'busy', value: boolean): void
  (e: 'ready', value: boolean): void
}>()

const configStore = useConfigStore()
const javas = ref<JavaVersion[]>([])
const scanning = ref(true)
const deepScanning = ref(false)
const choosing = ref<string | null>(null)
const errorText = ref('')
const notice = ref('')
const manualPath = ref('')

// 每个 Java 大版本当前选中的路径
const defaults = reactive(new Map<string, string>())

// 下载 Java
const downloadOpen = ref(false)
const distributions = ref<string[]>([])
const supportedVersions = ref<number[]>([])
const downloadDistribution = ref('')
const downloadVersion = ref<number | null>(null)
const downloading = ref(false)
const downloadStatus = ref('')

const groups = computed(() => {
  const map = new Map<string, JavaVersion[]>()
  for (const java of javas.value) {
    if (!java.valid) continue
    const major = majorOf(java.version)
    map.set(major, [...(map.get(major) ?? []), java])
  }
  return [...map.entries()]
    .sort((a, b) => Number(b[0]) - Number(a[0]))
    .map(([major, entries]) => ({
      major,
      entries: entries.sort((a, b) => a.path.localeCompare(b.path))
    }))
})

function majorOf(version: string): string {
  const trimmed = (version || '').trim()
  const parts = trimmed.split(/[._\-+\s]/)
  if (parts[0] === '1' && parts[1] && /^\d+$/.test(parts[1])) return parts[1]
  const first = parts.find((part) => /^\d+$/.test(part))
  return first || trimmed || '未知'
}

function detailOf(java: JavaVersion) {
  return [java.version, java.arch].filter(Boolean).join(' · ')
}

function loadDefaults() {
  defaults.clear()
  const saved = (configStore.config?.java?.paths ?? {}) as Record<string, string>
  for (const [major, path] of Object.entries(saved)) {
    if (typeof path === 'string' && path) defaults.set(major, path)
  }
}

async function scan(exhaustive = false) {
  if (scanning.value && !exhaustive) return
  scanning.value = true
  deepScanning.value = exhaustive
  errorText.value = ''
  notice.value = ''
  try {
    const result = await scanJavaVersions()
    javas.value = result.found_javas || []
    if (javas.value.length === 0) {
      notice.value = '没有在本机发现 Java，可以手动添加或直接下载一个。'
    }
  } catch (e) {
    errorText.value = (e as Error).message || '扫描 Java 失败'
  } finally {
    scanning.value = false
    deepScanning.value = false
  }
}

onMounted(async () => {
  emit('ready', true)
  loadDefaults()
  await scan()
  try {
    const [dists, versions] = await Promise.all([
      getSupportedDistributions(),
      getSupportedJavaVersions()
    ])
    distributions.value = dists
    supportedVersions.value = versions
    downloadDistribution.value = dists[0] ?? ''
    downloadVersion.value = versions.includes(21) ? 21 : versions[0] ?? null
  } catch {
    // 下载信息不可用时仅隐藏下载入口的选项
  }
})

async function choose(java: JavaVersion) {
  if (choosing.value) return
  choosing.value = java.path
  emit('busy', true)
  errorText.value = ''
  try {
    const major = majorOf(java.version)
    const paths = { ...((configStore.config?.java?.paths ?? {}) as Record<string, string>) }
    paths[major] = java.path
    const currentPath = (configStore.config?.java?.path ?? '') as string
    await configStore.updateJavaConfig({
      path: currentPath || java.path,
      paths
    })
    defaults.set(major, java.path)
    emit('changed')
  } catch (e) {
    errorText.value = (e as Error).message || '保存 Java 路径失败'
  } finally {
    choosing.value = null
    emit('busy', false)
  }
}

async function addManual() {
  const path = manualPath.value.trim()
  if (!path) {
    errorText.value = '请填写 Java 可执行文件路径'
    return
  }
  emit('busy', true)
  errorText.value = ''
  notice.value = ''
  try {
    const java = await validateJava(path)
    if (!java) {
      errorText.value = '该路径无法启动有效的 Java 运行时'
      return
    }
    javas.value = javas.value.some((item) => item.path === java.path)
      ? javas.value
      : [...javas.value, java]
    await choose(java)
    manualPath.value = ''
    notice.value = `已添加 Java ${java.version}，并设为 Java ${majorOf(java.version)} 的默认运行时`
  } catch (e) {
    errorText.value = (e as Error).message || '添加 Java 失败'
  } finally {
    emit('busy', false)
  }
}

async function browse() {
  try {
    const path = await openFileDialog('选择 Java 可执行文件', 'exe')
    if (!path) return
    manualPath.value = path
    await addManual()
  } catch (e) {
    errorText.value = (e as Error).message || '选择文件失败'
  }
}

async function startDownload() {
  if (downloading.value || !downloadDistribution.value || downloadVersion.value === null) return
  downloading.value = true
  downloadStatus.value = '正在下载 Java...'
  errorText.value = ''
  emit('busy', true)
  try {
    const manifest = await downloadJava(downloadDistribution.value, downloadVersion.value)
    downloadStatus.value = `Java ${manifest.version} 下载完成`
    if (manifest.executable) {
      javas.value = javas.value.some((item) => item.path === manifest.executable)
        ? javas.value
        : [
            ...javas.value,
            {
              path: manifest.executable,
              version: manifest.version,
              arch: manifest.architecture,
              valid: true
            }
          ]
      await choose({
        path: manifest.executable,
        version: manifest.version,
        arch: manifest.architecture,
        valid: true
      })
    }
    await scan()
    emit('changed')
  } catch (e) {
    errorText.value = (e as Error).message || '下载 Java 失败'
    downloadStatus.value = ''
  } finally {
    downloading.value = false
    emit('busy', false)
  }
}

function currentPathOf(major: string) {
  return defaults.get(major) || ''
}
</script>

<template>
  <div class="step-stack">
    <section class="step-section">
      <div class="section-head">
        <div class="section-copy">
          <h2 class="step-heading">本机已安装的 Java</h2>
          <p class="step-desc">为每个 Java 大版本选择一个运行时，启动版本时会直接使用。</p>
        </div>
        <button type="button" class="btn" :disabled="scanning" @click="scan(true)">
          <i :class="deepScanning ? 'pi pi-spin pi-spinner' : 'pi pi-search'"></i>
          深度扫描
        </button>
      </div>

      <div v-if="scanning && groups.length === 0" class="skeleton-list" aria-busy="true">
        <div v-for="i in 2" :key="i" class="skeleton-row">
          <span class="skeleton-icon"></span>
          <span class="skeleton-lines">
            <span class="skeleton-line long"></span>
            <span class="skeleton-line short"></span>
          </span>
        </div>
        <p class="status-line"><i class="pi pi-spin pi-spinner"></i> 正在查找 Java 运行时...</p>
      </div>

      <p v-else-if="groups.length === 0" class="empty-note">
        {{ notice || '没有在本机发现 Java 安装。' }}
      </p>

      <template v-else>
        <div v-for="group in groups" :key="group.major" class="java-group">
          <span class="java-group-label">Java {{ group.major }}</span>
          <div class="choice-list" role="radiogroup" :aria-label="`Java ${group.major}`">
            <button
              v-for="java in group.entries"
              :key="java.path"
              type="button"
              role="radio"
              class="choice"
              :class="{ selected: currentPathOf(group.major) === java.path }"
              :aria-checked="currentPathOf(group.major) === java.path"
              :disabled="choosing !== null && choosing !== java.path"
              @click="choose(java)"
            >
              <span class="choice-icon"><i class="pi pi-code"></i></span>
              <span class="choice-main">
                <span class="choice-title">{{ detailOf(java) }}</span>
                <span class="choice-sub" :title="java.path">{{ java.path }}</span>
              </span>
              <i v-if="choosing === java.path" class="pi pi-spin pi-spinner choice-spinner"></i>
              <i
                v-else-if="currentPathOf(group.major) === java.path"
                class="pi pi-check-circle choice-check"
              ></i>
            </button>
          </div>
        </div>
      </template>
    </section>

    <section class="step-section">
      <h2 class="step-heading">手动添加</h2>
      <p class="step-desc">选择已有的 java / javaw 可执行文件，会立即设为对应大版本的默认运行时。</p>
      <div class="manual-row">
        <input
          v-model="manualPath"
          type="text"
          class="text-input"
          placeholder="例如 C:\Program Files\Java\jdk-21\bin\java.exe"
          @keyup.enter="addManual"
        />
        <button type="button" class="btn" @click="browse">
          <i class="pi pi-folder-open"></i>
          浏览
        </button>
        <button type="button" class="btn btn-primary" :disabled="!manualPath.trim()" @click="addManual">
          <i class="pi pi-plus"></i>
          添加
        </button>
      </div>
    </section>

    <section class="step-section">
      <h2 class="step-heading">下载 Java</h2>
      <p class="step-desc">没有合适的 Java 时，可以直接下载一个由启动器管理的运行时。</p>
      <button v-if="!downloadOpen" type="button" class="btn" @click="downloadOpen = true">
        <i class="pi pi-download"></i>
        选择版本下载
      </button>
      <div v-else class="download-box">
        <label class="field">
          <span>发行版</span>
          <select v-model="downloadDistribution" class="text-input" :disabled="downloading">
            <option v-for="dist in distributions" :key="dist" :value="dist">{{ dist }}</option>
          </select>
        </label>
        <label class="field">
          <span>大版本</span>
          <select v-model.number="downloadVersion" class="text-input" :disabled="downloading">
            <option v-for="version in supportedVersions" :key="version" :value="version">
              Java {{ version }}
            </option>
          </select>
        </label>
        <button
          type="button"
          class="btn btn-primary"
          :disabled="downloading || !downloadDistribution || downloadVersion === null"
          @click="startDownload"
        >
          <i :class="downloading ? 'pi pi-spin pi-spinner' : 'pi pi-download'"></i>
          下载
        </button>
      </div>
      <div v-if="downloadStatus" class="status-line" role="status">
        <i :class="downloading ? 'pi pi-spin pi-spinner' : 'pi pi-check-circle status-ok'"></i>
        {{ downloadStatus }}
      </div>
      <p v-if="notice" class="step-notice">{{ notice }}</p>
      <p v-if="errorText" class="step-error">{{ errorText }}</p>
    </section>
  </div>
</template>

<style scoped>
.step-stack {
  display: flex;
  flex-direction: column;
  gap: 1.5rem;
}

.step-section {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.section-head {
  display: flex;
  align-items: flex-start;
  gap: 0.75rem;
}

.section-copy {
  flex: 1;
  min-width: 0;
}

.step-heading {
  margin: 0;
  font-size: 1rem;
  font-weight: 600;
  color: var(--text-primary);
}

.step-desc {
  margin: 0;
  font-size: 0.86rem;
  color: var(--text-secondary);
}

.java-group {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
  margin-top: 0.35rem;
}

.java-group-label {
  font-size: 0.76rem;
  font-weight: 600;
  color: var(--text-secondary);
  letter-spacing: 0.02em;
}

.choice-list {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}

.choice {
  display: flex;
  align-items: center;
  gap: 0.7rem;
  width: 100%;
  padding: 0.6rem 0.8rem;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.choice:hover:not(:disabled) {
  border-color: color-mix(in srgb, var(--primary) 45%, var(--border));
  background: var(--bg-secondary);
}

.choice.selected {
  border-color: var(--primary);
  background: var(--accent-soft);
}

.choice:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.choice-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  flex-shrink: 0;
  border-radius: 8px;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.choice-main {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1;
  gap: 2px;
}

.choice-title {
  font-size: 0.84rem;
  font-weight: 600;
}

.choice-sub {
  font-size: 0.74rem;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.choice-check {
  color: var(--primary);
}

.choice-spinner {
  color: var(--text-secondary);
}

.empty-note {
  margin: 0.2rem 0 0;
  padding: 0.7rem 0.9rem;
  border-radius: var(--card-radius);
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 0.82rem;
}

.manual-row {
  display: flex;
  gap: 0.5rem;
  align-items: center;
}

.text-input {
  flex: 1;
  min-width: 0;
  padding: 0.45rem 0.6rem;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 0.84rem;
  font-family: inherit;
}

.text-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.download-box {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
  align-items: flex-end;
  padding: 0.75rem;
  border-radius: var(--card-radius);
  background: var(--bg-secondary);
  border: 1px solid var(--border);
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  font-size: 0.78rem;
  font-weight: 500;
  color: var(--text-primary);
  min-width: 140px;
}

.btn {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  padding: 0.45rem 0.8rem;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 0.82rem;
  cursor: pointer;
  flex-shrink: 0;
}

.btn:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.btn:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.btn-primary {
  border-color: transparent;
  background: var(--primary-dark);
  color: #fff;
}

.btn-primary:hover:not(:disabled) {
  background: var(--primary-dark);
}

.status-line {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  margin: 0.1rem 0 0;
  font-size: 0.8rem;
  color: var(--text-secondary);
}

.status-ok {
  color: var(--primary);
}

.step-notice {
  margin: 0.1rem 0 0;
  font-size: 0.78rem;
  color: var(--text-secondary);
}

.step-error {
  margin: 0.2rem 0 0;
  font-size: 0.8rem;
  color: var(--danger);
}

.skeleton-list {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.skeleton-row {
  display: flex;
  align-items: center;
  gap: 0.7rem;
  padding: 0.6rem 0.8rem;
  border-radius: var(--card-radius);
  background: var(--bg-secondary);
}

.skeleton-icon {
  width: 34px;
  height: 34px;
  border-radius: 8px;
  background: var(--bg-tertiary);
}

.skeleton-lines {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
  flex: 1;
}

.skeleton-line {
  height: 8px;
  border-radius: 4px;
  background: var(--bg-tertiary);
}

.skeleton-line.long {
  width: 40%;
}

.skeleton-line.short {
  width: 65%;
  height: 6px;
}
</style>
