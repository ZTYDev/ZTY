import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import * as api from '@/api'

export interface Version {
  id: string
  name: string
  type: string
  size: string
  date: string
  installed: boolean
  version_id?: string
  version_type?: string
  releaseTime?: string
  /** 下载/安装时间 (数据库 created_at 或本地文件创建时间) */
  downloadTime?: string
  java_version?: number
  last_played?: string | null
  play_time?: number
  /** 是否为加载器自动下载的前置原版版本 (版本列表中隐藏) */
  dependency_only?: boolean
  // 版本隔离: 存档、模组、配置使用该版本自己的目录
  isolated?: boolean
  // 模组加载器类型 (fabric/forge/quilt/neoforge); undefined/null 表示原版
  mod_loader?: string | null
  // 该版本继承自哪个原版版本 (加载器派生版本通过 inheritsFrom 引用原版)
  inherits_from?: string | null
  // 加载器版本号 (如 Fabric 0.19.2)
  mod_loader_version?: string | null
  /** 用户自定义的实例显示名称 */
  display_name?: string | null
  /** 去掉时间戳后缀的版本 ID (用于界面展示, 不参与任何路径与接口调用) */
  display_id?: string
  /** 是否收藏 (常用版本置顶) */
  favorite?: boolean
}

/** 去掉版本 ID 末尾的时间戳后缀: `26.3-fabric-20261230153012345` → `26.3-fabric` */
export function stripVersionTimestamp(versionId?: string | null): string {
  const id = versionId || ''
  const matched = id.match(/^(.*)-(\d{17})(-\d+)?$/)
  return matched ? matched[1] : id
}

/** 取实例对应的 Minecraft 基础版本号 (去掉加载器与时间戳后缀) */
export function gameVersionOf(version?: { inherits_from?: string | null; id?: string | null } | null): string {
  if (!version) return ''
  return stripVersionTimestamp(version.inherits_from || version.id || '')
}

/** 从版本 ID 推断加载器类型 (数据库字段缺失时的兜底, 保证版本卡片始终显示加载器) */
function inferLoaderFromId(versionId?: string | null): string | null {
  const id = (versionId || '').toLowerCase()
  if (id.includes('neoforge') || id.includes('neo-forge')) return 'neoforge'
  if (id.includes('fabric')) return 'fabric'
  if (id.includes('quilt')) return 'quilt'
  if (id.includes('forge')) return 'forge'
  return null
}

/** 从已安装版本中挑一个默认项: 最近游玩的优先, 否则最新安装的版本 */
function pickDefaultVersion(list: Version[]): Version | null {
  const installed = list.filter((version) => version.installed)
  if (installed.length === 0) return null

  const recent = installed
    .filter((version) => version.last_played)
    .sort((a, b) => Date.parse(b.last_played || '') - Date.parse(a.last_played || ''))[0]

  return recent || installed[0]
}

export const useVersionStore = defineStore('version', () => {
  const allVersions = ref<Version[]>([])
  const showDependencyOnly = ref(false)
  const versions = computed(() =>
    showDependencyOnly.value ? allVersions.value : allVersions.value.filter(v => !v.dependency_only)
  )
  const selectedVersionId = ref<string | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)

  const selectedVersion = computed(() =>
    versions.value.find(v => v.id === selectedVersionId.value) || null
  )

  async function loadVersions() {
    loading.value = true
    error.value = null

    try {
      // 优先使用 scanLocalVersions: 合并数据库记录与文件系统扫描结果
      let data: any[]
      try {
        data = await api.scanLocalVersions()
      } catch {
        // 回退到纯数据库查询
        data = await api.getAllVersions()
      }
      // Map database fields to frontend Version type
      // Database returns: version_id, version_type, release_time, time, last_played, play_time, etc.
      // Frontend expects: id, name, type, date, last_played, play_time, etc.
      allVersions.value = (data as any[]).map(v => {
        const rawId = v.version_id || v.id
        const displayId = v.display_id || stripVersionTimestamp(rawId)
        return {
          id: rawId,
          // 优先展示用户自定义的实例名称, 否则展示去掉时间戳后缀的版本 ID
          name: v.display_name || displayId || v.name,
          type: v.version_type || v.type,
          size: v.size || '',
          date: v.release_time || v.date || '',
          installed: v.installed !== false,
          version_id: rawId,
          display_id: displayId,
          version_type: v.version_type,
          releaseTime: v.release_time,
          downloadTime: v.download_time || v.created_at || '',
          java_version: v.java_version ? parseInt(v.java_version) : undefined,
          last_played: v.last_played,
          play_time: v.play_time,
          dependency_only: v.dependency_only === true,
          isolated: v.isolated === true,
          mod_loader: v.mod_loader ?? inferLoaderFromId(rawId),
          inherits_from: v.inherits_from ?? null,
          mod_loader_version: v.mod_loader_version ?? null,
          display_name: v.display_name ?? null,
          favorite: v.favorite === true,
        }
      })
      // 加载器自动下载的前置原版版本默认隐藏, 可通过“显示前置原版”开关查看

      // 主界面需要检测已安装版本: 未选择或原选择已失效时, 自动选一个
      const current = versions.value.find((version) => version.id === selectedVersionId.value)
      if (!current || !current.installed) {
        const fallbackId = pickDefaultVersion(allVersions.value.filter(v => !v.dependency_only))?.id ?? null
        if (fallbackId !== selectedVersionId.value) {
          selectedVersionId.value = fallbackId
          // 自动兜底出来的版本也要落库, 否则自动内存推导会一直拿不到版本号
          if (fallbackId) {
            void api.updateGameConfig({ selectedVersion: fallbackId }).catch(() => {})
          }
        }
      }
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      loading.value = false
    }
  }

  async function saveVersion(version: Version) {
    await api.saveVersion(version)
    await loadVersions()
  }

  async function deleteVersion(versionId: string) {
    await api.deleteVersion(versionId)
    if (selectedVersionId.value === versionId) {
      selectedVersionId.value = null
    }
    await loadVersions()
  }

  /**
   * 切换选中版本。
   *
   * 除了改本地状态, 还必须写回后端 `game.selected_version` —— 否则:
   * 1. 重启启动器后选择丢失（后端才是事实来源）;
   * 2. PCL「自动配置内存」拿不到版本号, 无法按版本推导堆大小。
   *
   * 这里保持同步签名, 落库在后台进行, 不阻塞调用方（大量现有调用点都当同步用）。
   */
  function selectVersion(versionId: string) {
    selectedVersionId.value = versionId
    void api.updateGameConfig({ selectedVersion: versionId }).catch((e) => {
      console.warn('[version] 保存选中版本到后端失败:', e)
    })
  }

  async function cleanupDependencyVersions() {
    const referenced = new Set(
      allVersions.value
        .map(v => v.inherits_from || '')
        .filter(id => id.length > 0)
    )
    const removable = allVersions.value.filter(v => v.dependency_only && !referenced.has(v.id))
    const failed: string[] = []
    for (const version of removable) {
      try {
        await api.deleteVersion(version.id)
      } catch {
        failed.push(version.id)
      }
    }
    await loadVersions()
    return { removed: removable.length - failed.length, failed: failed.length }
  }

  function clearError() {
    error.value = null
  }

  return {
    allVersions,
    versions,
    showDependencyOnly,
    selectedVersionId,
    loading,
    error,
    selectedVersion,
    loadVersions,
    saveVersion,
    deleteVersion,
    selectVersion,
    cleanupDependencyVersions,
    clearError
  }
})
