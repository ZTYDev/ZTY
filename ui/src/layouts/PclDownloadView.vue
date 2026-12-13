<template>
  <div class="pcl-download">
    <!-- 搜索分类: Mod / 整合包 / 数据包 / 资源包 / 光影包 -->
    <div v-if="isSearchType" class="pcl-dl-search">
      <i class="pi pi-search"></i>
      <input v-model="keyword" type="text" :placeholder="`搜索${typeLabel}`" @keyup.enter="loadSearch" />
      <select v-model="platform" class="pcl-platform" @change="loadSearch">
        <option value="modrinth">Modrinth</option>
        <option value="curseforge">CurseForge</option>
      </select>
      <button type="button" class="pcl-mini-btn" @click="loadSearch">
        <i class="pi pi-search"></i>
        搜索
      </button>
    </div>

    <!-- 手动安装包 -->
    <div v-if="type === 'manual'" class="pcl-manual">
      <button type="button" class="pcl-manual-btn" @click="pickManualPackage">
        <i class="pi pi-upload"></i>
        <span>
          <strong>选择安装包</strong>
          <small>支持 .mrpack 整合包</small>
        </span>
      </button>
    </div>

    <div v-if="loading" class="pcl-loading-card">
      <svg class="pcl-loading-hand" viewBox="0 0 32 32" aria-hidden="true">
        <path
          d="M12 15V6.5a1.7 1.7 0 0 1 3.4 0V14h1V4.8a1.7 1.7 0 0 1 3.4 0V14h1V6.3a1.7 1.7 0 0 1 3.4 0V15h1v-3.4a1.7 1.7 0 0 1 3.4 0v9.6c0 4.1-3.3 7.4-7.4 7.4h-3.6c-2.1 0-4.1-.9-5.5-2.4l-5-5.4a1.9 1.9 0 0 1 .1-2.7 1.9 1.9 0 0 1 2.6-.1L12 20v-5z"
          fill="#1370f3"
        />
      </svg>
      <span>{{ loadingText }}</span>
    </div>

    <template v-else>
      <!-- 游戏版本 -->
      <template v-if="type === 'game'">
        <div class="pcl-dl-filters">
          <button
            v-for="filter in filters"
            :key="filter.value"
            type="button"
            class="pcl-dl-filter"
            :class="{ active: activeFilter === filter.value }"
            @click="activeFilter = filter.value"
          >
            <i :class="filter.icon"></i>
            {{ filter.label }}
          </button>
          <div class="pcl-dl-search pcl-dl-search-inline">
            <i class="pi pi-search"></i>
            <input v-model="keyword" type="text" placeholder="搜索版本" />
          </div>
        </div>

        <div v-if="visibleVersions.length" class="pcl-dl-list">
          <button
            v-for="version in visibleVersions"
            :key="version.id"
            type="button"
            class="pcl-dl-row"
            :class="{ installing: installingId === version.id }"
            @click="installVersion(version.id)"
          >
            <span class="pcl-dl-dot" :class="version.type"></span>
            <span class="pcl-dl-name">{{ version.id }}</span>
            <span class="pcl-dl-type">{{ version.type === 'snapshot' ? '快照' : '正式版' }}</span>
            <span class="pcl-dl-action">
              <i :class="installingId === version.id ? 'pi pi-spin pi-spinner' : 'pi pi-download'"></i>
              {{ installingId === version.id ? '正在安装…' : '安装' }}
            </span>
          </button>
        </div>

        <div v-else class="pcl-loading-card">
          <i class="pi pi-inbox pcl-empty-icon"></i>
          <span>没有找到匹配的版本</span>
        </div>
      </template>

      <!-- 搜索分类结果 -->
      <template v-else-if="isSearchType">
        <div v-if="results.length" class="pcl-dl-list">
          <button
            v-for="item in results"
            :key="item.project_id"
            type="button"
            class="pcl-result"
            :class="{ installing: installingId === item.project_id }"
            @click="installProject(item)"
          >
            <span class="pcl-result-logo">
              <img v-if="item.logo_url" :src="item.logo_url" alt="" />
              <i v-else class="pi pi-box"></i>
            </span>
            <span class="pcl-result-text">
              <strong>{{ item.translated_name || item.name }}</strong>
              <small>{{ item.translated_summary || item.summary }}</small>
              <em>{{ item.author }} · {{ formatCount(item.downloads) }} 次下载</em>
            </span>
            <span class="pcl-dl-action">
              <i :class="installingId === item.project_id ? 'pi pi-spin pi-spinner' : 'pi pi-download'"></i>
              {{ installingId === item.project_id ? '正在安装…' : '安装' }}
            </span>
          </button>
        </div>

        <div v-else class="pcl-loading-card">
          <i class="pi pi-inbox pcl-empty-icon"></i>
          <span>{{ emptyText }}</span>
        </div>
      </template>

      <!-- 手动安装包列表 -->
      <div v-else-if="type === 'manual'" class="pcl-loading-card">
        <i class="pi pi-file-import pcl-empty-icon"></i>
        <span>选择一个本地整合包开始安装</span>
      </div>
    </template>

    <Transition name="pcl-toast">
      <div v-if="toast" class="pcl-toast">
        <i class="pi pi-info-circle"></i>
        {{ toast }}
      </div>
    </Transition>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import {
  downloadModFile,
  downloadVersion,
  fetchVersionManifest,
  getInstanceResourceDirs,
  getPlatformModVersions,
  importGamePack,
  importModpack,
  importVersionArchive,
  inspectVersionArchive,
  installMod,
  listDatapackWorlds,
  openFileDialog,
  searchMods,
  type InstanceResourceDirs,
  type ModPlatformSearchResult
} from '@/api'
import { useConfigStore } from '@/stores/config'
import { useVersionStore } from '@/stores/version'
import { useDownloadCenterStore } from '@/stores/downloadCenter'

const route = useRoute()
const configStore = useConfigStore()
const versionStore = useVersionStore()
const downloadCenter = useDownloadCenterStore()

const keyword = ref('')
const platform = ref<'modrinth' | 'curseforge'>('modrinth')
const loading = ref(true)
const installingId = ref<string | null>(null)
const versions = ref<{ id: string; type: string; releaseTime?: string }[]>([])
const results = ref<ModPlatformSearchResult[]>([])
const activeFilter = ref<'release' | 'snapshot' | 'all'>('release')
const toast = ref('')
let toastTimer: number | null = null

const filters = [
  { value: 'release', label: '正式版', icon: 'pi pi-check-circle' },
  { value: 'snapshot', label: '快照', icon: 'pi pi-flask' },
  { value: 'all', label: '全部', icon: 'pi pi-list' }
] as const

const type = computed(() => String(route.query.type || 'game'))
const isSearchType = computed(() =>
  ['mod', 'modpack', 'datapack', 'resourcepack', 'shader'].includes(type.value)
)

const typeLabelMap: Record<string, string> = {
  game: '游戏版本',
  manual: '安装包',
  mod: 'Mod',
  modpack: '整合包',
  datapack: '数据包',
  resourcepack: '资源包',
  shader: '光影包'
}
const typeLabel = computed(() => typeLabelMap[type.value] || '内容')

const projectTypeMap: Record<string, string> = {
  mod: 'mod',
  modpack: 'modpack',
  datapack: 'datapack',
  resourcepack: 'resourcepack',
  shader: 'shader'
}

const loadingText = computed(() =>
  type.value === 'game' ? '正在获取版本列表' : `正在获取${typeLabel.value}列表`
)
const emptyText = computed(() => {
  if (keyword.value.trim()) return `没有找到匹配的${typeLabel.value}`
  return `暂时没有可用的${typeLabel.value}`
})

const visibleVersions = computed(() => {
  const key = keyword.value.trim().toLowerCase()
  return versions.value
    .filter((version) => {
      if (activeFilter.value !== 'all' && version.type !== activeFilter.value) return false
      if (!key) return true
      return version.id.toLowerCase().includes(key)
    })
    .slice(0, 120)
})

function showToast(message: string) {
  toast.value = message
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = window.setTimeout(() => {
    toast.value = ''
    toastTimer = null
  }, 2400)
}

function formatCount(value: number) {
  if (value >= 1000000) return `${(value / 1000000).toFixed(1)}M`
  if (value >= 1000) return `${(value / 1000).toFixed(1)}K`
  return String(value)
}

async function loadVersions() {
  loading.value = true
  keyword.value = ''
  versions.value = []
  try {
    const manifest = await fetchVersionManifest()
    versions.value = (manifest.versions || []).map((version) => ({
      id: version.id,
      type: version.type,
      releaseTime: version.releaseTime
    }))
  } catch (e) {
    console.warn('获取版本列表失败:', e)
  } finally {
    window.setTimeout(() => {
      loading.value = false
    }, 220)
  }
}

async function loadSearch() {
  loading.value = true
  results.value = []
  try {
    const projectType = projectTypeMap[type.value] || 'mod'
    results.value = await searchMods(platform.value, keyword.value.trim(), {
      project_type: projectType,
      game_version: versionStore.selectedVersion?.version_id || undefined,
      loader: versionStore.selectedVersion?.mod_loader || undefined,
      limit: 24,
      sort_by: 'relevance'
    })
  } catch (e) {
    console.warn('搜索失败:', e)
    showToast('搜索失败，请稍后再试')
  } finally {
    window.setTimeout(() => {
      loading.value = false
    }, 200)
  }
}

function gameDir() {
  return configStore.config?.game?.gameDirectory || ''
}

function joinPath(base: string, child: string) {
  if (!base) return child
  return `${base.replace(/[\\/]+$/, '')}/${child}`
}

/**
 * 当前选中版本对应的实例 id。
 * 隔离版本要把资源装进 `ZTY/instances/<id>/…`，未隔离才用全局 gameDir。
 */
const activeInstanceId = computed(() => versionStore.selectedVersionId || 'global')

/**
 * 资源目录缓存。
 * 隔离与否决定装到哪，所以用实例 id 作 key，切换版本后自动失效。
 */
const resourceDirs = ref<InstanceResourceDirs | null>(null)
const resourceDirsFor = ref<string | null>(null)

async function ensureResourceDirs(instanceId: string): Promise<InstanceResourceDirs | null> {
  if (resourceDirsFor.value === instanceId && resourceDirs.value) return resourceDirs.value
  const dirs = await getInstanceResourceDirs(instanceId)
  if (dirs) {
    resourceDirs.value = dirs
    resourceDirsFor.value = instanceId
  }
  return dirs
}

watch(activeInstanceId, () => {
  resourceDirs.value = null
  resourceDirsFor.value = null
})

/**
 * 取某类资源的安装目录。
 * 优先用后端给的实例目录；拿不到时退化为 gameDir 拼接（例如后端不支持该命令）。
 */
async function targetDirFor(projectType: string): Promise<string> {
  const instanceId = activeInstanceId.value
  const dirs = await ensureResourceDirs(instanceId)
  const fallback = (() => {
    const game = configStore.config?.game
    if (projectType === 'mod') return game?.mods_dir || joinPath(gameDir(), 'mods')
    if (projectType === 'resourcepack') {
      return game?.resourcepacks_dir || joinPath(gameDir(), 'resourcepacks')
    }
    if (projectType === 'shader') return joinPath(gameDir(), 'shaderpacks')
    return gameDir()
  })()
  if (!dirs) return fallback
  if (projectType === 'mod') return dirs.mods || fallback
  if (projectType === 'resourcepack') return dirs.resourcepacks || fallback
  if (projectType === 'shader') return dirs.shaderpacks || fallback
  if (projectType === 'datapack') return dirs.datapacks || fallback
  return dirs.game || fallback
}

async function installVersion(versionId: string) {
  if (installingId.value) return
  installingId.value = versionId
  const isolated = Boolean(configStore.config?.download?.defaultIsolateVersion)
  try {
    // downloadVersion 会阻塞到整个版本下载 + 校验 + 解压全部完成。
    // 如果 await 它, 界面会在几分钟内毫无反馈, 用户以为按钮坏了。
    // 所以这里只负责"发起", 进度和结果由 downloadCenter 与
    // useLauncherRuntime 的 version-download-progress 监听负责展示。
    void downloadVersion(versionId, isolated).catch((e) => {
      console.error('下载版本失败:', e)
      // showToast 只能在本页可见; 用户切走后失败原因在下载任务页能看到
      downloadCenter.finishTask(`game:${versionId}`, 'failed', String(e))
    })
    showToast(`已开始安装 ${versionId}，可在「下载任务」查看进度`)
  } finally {
    installingId.value = null
  }
}

async function installProject(item: ModPlatformSearchResult) {
  if (installingId.value) return
  installingId.value = item.project_id
  try {
    const projectType = projectTypeMap[type.value] || 'mod'
    const versions_ = await getPlatformModVersions(item.platform as 'modrinth', item.project_id, {
      game_version: versionStore.selectedVersion?.version_id || undefined,
      loader: versionStore.selectedVersion?.mod_loader || undefined
    })
    const version = versions_.find((entry) => entry.files?.length) || versions_[0]
    const file = version?.files?.find((entry) => entry.is_primary) || version?.files?.[0]
    if (!file) {
      showToast('该项目没有可下载的文件')
      return
    }

    if (projectType === 'modpack') {
      const downloadDir = configStore.config?.download?.downloadDir || joinPath(gameDir(), 'downloads')
      const savedPath = await downloadModFile(file.download_url, file.file_name, downloadDir)
      const instanceId = versionStore.selectedVersionId || 'global'
      await importModpack(savedPath, instanceId)
      showToast(`整合包 ${item.name} 已导入`)
      return
    }

    if (projectType === 'datapack') {
      const worlds = await listDatapackWorlds()
      const world = worlds[0]?.name
      if (!world) {
        showToast('没有可安装数据包的世界')
        return
      }
      const downloadDir = configStore.config?.download?.downloadDir || joinPath(gameDir(), 'downloads')
      const savedPath = await downloadModFile(file.download_url, file.file_name, downloadDir)
      await importGamePack('datapacks', world, savedPath)
      showToast(`数据包 ${item.name} 已安装到 ${world}`)
      return
    }

    if (projectType === 'shader') {
      const downloadDir = configStore.config?.download?.downloadDir || joinPath(gameDir(), 'downloads')
      const savedPath = await downloadModFile(file.download_url, file.file_name, downloadDir)
      await importGamePack('shaderpacks', null, savedPath)
      showToast(`光影 ${item.name} 已安装`)
      return
    }

    if (projectType === 'resourcepack') {
      // 资源包没有 import_game_pack 后端支持 (它只认 shaderpacks / datapacks),
      // 所以直接按实例目录落盘。targetDirFor 会优先采用后端给的隔离目录。
      const targetDir = await targetDirFor('resourcepack')
      await downloadModFile(file.download_url, file.file_name, targetDir)
      showToast(`资源包 ${item.name} 已安装到 ${targetDir}`)
      return
    }

    // Mod 不能裸写文件: 必须走 install_mod, 它负责写 mods 目录 + 落数据库记录,
    // 之后 Mod 管理页才看得到、才可启用/禁用。裸 downloadModFile 会下载到
    // mods 目录但不入库, 表现为"下载成功但列表里没有这个 Mod"。
    const instanceId = versionStore.selectedVersionId || 'global'
    await installMod(
      file.download_url,
      file.file_name,
      instanceId,
      item.platform,
      item.project_id,
      version?.version_id,
      file.sha1 ?? undefined,
      file.sha512 ?? undefined,
      item.logo_url ?? undefined
    )
    showToast(`${typeLabel.value} ${item.name} 已安装`)
  } catch (e) {
    console.error('安装项目失败:', e)
    showToast('安装失败，请查看运行日志')
  } finally {
    window.setTimeout(() => {
      installingId.value = null
    }, 800)
  }
}

async function pickManualPackage() {
  // 同时支持两种来源:
  //  - .mrpack  Modrinth 整合包 -> importModpack
  //  - .zip     完整版本包 (含 version.json) -> importVersionArchive
  // 之前 filter 只写了 mrpack, 用户手里的 .zip 版本包根本选不进来。
  const file = await openFileDialog('选择整合包或版本包', 'mrpack,zip')
  if (!file) return
  const instanceId = versionStore.selectedVersionId || 'global'
  const isZip = file.toLowerCase().endsWith('.zip')
  try {
    if (isZip) {
      const info = await inspectVersionArchive(file)
      await importVersionArchive(file)
      showToast(`版本 ${info.version_id || ''} 导入完成`.trim())
    } else {
      await importModpack(file, instanceId)
      showToast('整合包导入完成')
    }
  } catch (e) {
    console.error('导入失败:', e)
    showToast(
      isZip
        ? '导入失败，该 zip 可能不是版本包（缺少 version.json）'
        : '导入失败，请确认文件格式'
    )
  }
}

onMounted(async () => {
  await configStore.loadConfig().catch(() => {})
  await loadForType()
})

/**
 * 按当前 type 加载对应数据。
 * 抽出来是因为 type 变化时必须重新走一遍: 左侧分类栏切换的是
 * /versions?type=xxx 的 query, 组件会被 Vue 复用, onMounted 不会再触发。
 * 旧实现只在 onMounted 里加载, 于是从「游戏下载」切到「Mod」时,
 * 左侧高亮变了、页面内容却还是上一个分类的数据, 看起来就像跳错了页。
 */
async function loadForType() {
  if (type.value === 'game') {
    await loadVersions()
  } else if (isSearchType.value) {
    await loadSearch()
  } else {
    // manual 等纯本地分类: 不需要请求, 直接结束 loading
    loading.value = false
  }
}

watch(type, async () => {
  // 切换分类时清掉上一个分类的残留, 避免旧列表 / 旧关键词串到新页面
  results.value = []
  keyword.value = ''
  activeFilter.value = 'release'
  installingId.value = null
  await loadForType()
})
</script>

<style scoped>
.pcl-download {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 100%;
}

.pcl-dl-search {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 38px;
  padding: 0 10px;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-dl-search i {
  font-size: 14px;
  color: #1370f3;
}

.pcl-dl-search input {
  flex: 1;
  min-width: 0;
  border: none;
  outline: none;
  background: transparent;
  color: #343d4a;
  font-family: inherit;
  font-size: 13px;
}

.pcl-dl-search input::placeholder {
  color: #a6a6a6;
}

.pcl-platform {
  height: 28px;
  padding: 0 6px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #404040;
  font-family: inherit;
  font-size: 12px;
  outline: none;
}

.pcl-mini-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 10px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #1370f3;
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
}

.pcl-mini-btn:hover {
  background: #f3f8ff;
  border-color: #4890f5;
}

.pcl-manual {
  display: flex;
}

.pcl-manual-btn {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  padding: 16px;
  border: 1px dashed #96c0f9;
  border-radius: 4px;
  background: #fff;
  color: #1370f3;
  font-family: inherit;
  text-align: left;
  cursor: pointer;
}

.pcl-manual-btn:hover {
  background: #f3f8ff;
}

.pcl-manual-btn i {
  font-size: 24px;
}

.pcl-manual-btn span {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.pcl-manual-btn strong {
  font-size: 13.5px;
  color: #343d4a;
}

.pcl-manual-btn small {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-loading-card {
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 12px;
  min-height: 100%;
  color: #1370f3;
  font-size: 13px;
}

.pcl-loading-hand {
  width: 46px;
  height: 46px;
}

.pcl-empty-icon {
  font-size: 34px;
  color: #96c0f9;
}

.pcl-dl-filters {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-dl-filter {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 30px;
  padding: 0 12px;
  border: none;
  border-radius: 3px;
  background: transparent;
  color: #404040;
  font-family: inherit;
  font-size: 12.5px;
  cursor: pointer;
}

.pcl-dl-filter i {
  font-size: 12px;
}

.pcl-dl-filter:hover {
  background: #f3f8ff;
}

.pcl-dl-filter.active {
  background: #1370f3;
  color: #fff;
}

.pcl-dl-search-inline {
  margin-left: auto;
  height: 30px;
  border-color: #e0eafd;
}

.pcl-dl-list {
  overflow: hidden;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-dl-row {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  height: 40px;
  padding: 0 14px;
  border: none;
  border-bottom: 1px solid #eef4fc;
  background: #fff;
  color: #343d4a;
  font-family: inherit;
  font-size: 13px;
  text-align: left;
  cursor: pointer;
}

.pcl-dl-row:last-child {
  border-bottom: none;
}

.pcl-dl-row:hover {
  background: #f3f8ff;
}

.pcl-dl-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #4890f5;
}

.pcl-dl-dot.snapshot {
  background: #a6a6a6;
}

.pcl-dl-name {
  font-weight: 600;
}

.pcl-dl-type {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-dl-action {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  margin-left: auto;
  color: #1370f3;
  font-size: 12.5px;
  white-space: nowrap;
}

.pcl-dl-row.installing .pcl-dl-action,
.pcl-result.installing .pcl-dl-action {
  color: #8c8c8c;
}

.pcl-result {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  padding: 10px 14px;
  border: none;
  border-bottom: 1px solid #eef4fc;
  background: #fff;
  font-family: inherit;
  text-align: left;
  cursor: pointer;
}

.pcl-result:last-child {
  border-bottom: none;
}

.pcl-result:hover {
  background: #f3f8ff;
}

.pcl-result-logo {
  width: 38px;
  height: 38px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  border-radius: 4px;
  background: #eaf2fe;
  color: #4890f5;
}

.pcl-result-logo img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.pcl-result-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.pcl-result-text strong {
  font-size: 13px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-result-text small {
  font-size: 11.5px;
  color: #8c8c8c;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pcl-result-text em {
  font-style: normal;
  font-size: 11px;
  color: #a6a6a6;
}

.pcl-toast {
  position: fixed;
  right: 22px;
  bottom: 22px;
  z-index: 50;
  display: flex;
  align-items: center;
  gap: 7px;
  max-width: 420px;
  padding: 8px 14px;
  border: 1px solid #cfe1f5;
  border-radius: 4px;
  background: #fff;
  color: #1370f3;
  font-size: 12.5px;
  box-shadow: 0 8px 24px -14px rgba(19, 112, 243, 0.5);
}

.pcl-toast-enter-active,
.pcl-toast-leave-active {
  transition: opacity 0.15s ease, transform 0.15s ease;
}

.pcl-toast-enter-from,
.pcl-toast-leave-to {
  opacity: 0;
  transform: translateY(6px);
}
</style>
