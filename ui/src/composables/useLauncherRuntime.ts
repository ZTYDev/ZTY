import { ref, onMounted, onUnmounted } from 'vue'
import type { Router } from 'vue-router'
import { listen } from '@tauri-apps/api/event'
import { invoke } from '@tauri-apps/api/core'
import { useDownloadCenterStore } from '@/stores/downloadCenter'
import { useVersionStore } from '@/stores/version'
import { describeModpackProgress } from '@/utils/modpackImport'
import {
  listenToModpackDrop,
  listenToModpackDragEnter,
  listenToModpackDragLeave,
  importModpack,
  listenToVersionDownloadProgress,
  type VersionDownloadProgress,
  type ModDownloadProgress,
  type ModpackImportProgress
} from '@/api'
import { listenToJavaDownloadProgress, listenToLaunchProgress, type LaunchProgress } from '@/api/gameLaunch'
import { autoStartMcpServer } from '@/api/mcp'

/**
 * 启动器运行期能力: 全局下载进度、整合包拖拽导入、MCP 命令桥接。
 *
 * 三套布局外壳（美西螈 / ZTY / PCL）各自调用一次, 逻辑只在这里维护一份。
 */
export function useLauncherRuntime(router: Router) {
  const downloadCenter = useDownloadCenterStore()
  const versionStore = useVersionStore()

  const modpackDragging = ref(false)
  const modpackImporting = ref(false)
  const modpackImportStatus = ref('')
  const modpackImportPercent = ref<number | null>(null)

  // 拖拽蒙层超时句柄: 防止 DragLeave 事件未触发导致蒙层卡住
  let dragLeaveTimer: ReturnType<typeof setTimeout> | null = null

  let unlistenVersionProgress: (() => void) | null = null
  let unlistenJavaProgress: (() => void) | null = null
  let unlistenLaunchProgress: (() => void) | null = null
  let unlistenModProgress: (() => void) | null = null
  let unlistenModpackDrop: (() => void) | null = null
  let unlistenModpackDragEnter: (() => void) | null = null
  let unlistenModpackDragLeave: (() => void) | null = null
  let unlistenModpackProgress: (() => void) | null = null
  let unlistenMcpBridge: (() => void) | null = null
  let unlistenMcpNavigate: (() => void) | null = null

  function origin() {
    return router.currentRoute.value.path
  }

  /** Java 下载事件的实际载荷 (后端 JavaDownloadProgress) */
  interface JavaDownloadProgressPayload {
    version?: string
    distribution?: string
    percentage?: number
    downloaded?: number
    total?: number
    speed?: number
    eta?: number
  }

  function javaTaskName(payload: JavaDownloadProgressPayload) {
    const version = payload.version ? `Java ${payload.version}` : 'Java 运行时'
    return payload.distribution ? `${version} (${payload.distribution})` : version
  }

  function handleVersionProgress(progress: VersionDownloadProgress) {
    const id = `game:${progress.version_id}`

    if (progress.status === 'completed') {
      downloadCenter.finishTask(id, 'completed')
      return
    }
    if (progress.status === 'failed') {
      downloadCenter.finishTask(id, 'failed', progress.error || '下载失败')
      return
    }
    if (progress.status === 'cancelled') {
      downloadCenter.finishTask(id, 'cancelled')
      return
    }

    if (!downloadCenter.has(id)) {
      downloadCenter.startTask({ id, kind: 'game', name: progress.version_id, origin: origin() })
    }

    let percent: number | undefined
    if (
      typeof progress.progress === 'number' &&
      typeof progress.total === 'number' &&
      progress.total > 0
    ) {
      percent = (progress.progress / progress.total) * 100
    }

    const patch: {
      name: string
      status: 'downloading' | 'paused'
      detail?: string
      progress?: number
      speed?: number
      eta?: number
    } = {
      name: progress.version_id,
      status: progress.status === 'paused' ? 'paused' : 'downloading',
      detail: progress.error
    }
    // 校验/解压阶段没有字节进度时保留上一档百分比, 避免进度条回跳到 0
    if (percent !== undefined) patch.progress = percent
    if (typeof progress.speed === 'number') patch.speed = progress.speed
    if (typeof progress.eta === 'number') patch.eta = progress.eta

    downloadCenter.updateTask(id, patch)
  }

  function handleJavaProgress(raw: LaunchProgress) {
    // 后端 java-download-progress 载荷与 LaunchProgress 不同, 这里按实际字段读取
    const payload = raw as unknown as JavaDownloadProgressPayload
    if (typeof payload.percentage !== 'number') return

    const id = 'java:runtime'
    if (!downloadCenter.has(id)) {
      downloadCenter.startTask({ id, kind: 'java', name: javaTaskName(payload), origin: origin() })
    }
    downloadCenter.updateTask(id, {
      name: javaTaskName(payload),
      progress: payload.percentage,
      status: 'downloading',
      speed: typeof payload.speed === 'number' ? payload.speed : undefined,
      eta: typeof payload.eta === 'number' ? payload.eta : undefined
    })
  }

  function isJavaTaskDownloading() {
    const task = downloadCenter.tasks.find((item) => item.id === 'java:runtime')
    return !!task && task.status === 'downloading'
  }

  function handleLaunchProgress(progress: LaunchProgress) {
    const id = 'java:runtime'
    const phase = progress.phase

    if (phase === 'downloading_java' || phase === 'extracting_java') {
      if (!downloadCenter.has(id)) {
        downloadCenter.startTask({ id, kind: 'java', name: 'Java 运行时', origin: origin() })
      }
      downloadCenter.updateTask(id, {
        progress: Math.max(0, Math.min(100, progress.total_progress)),
        status: 'downloading'
      })
      return
    }

    // Java 安装通过后启动流程会继续进入后续阶段
    const phasesAfterJava = [
      'preparing_launch',
      'downloading_libraries',
      'launching',
      'waiting_for_window',
      'completed'
    ]
    if (phasesAfterJava.includes(phase)) {
      if (isJavaTaskDownloading()) downloadCenter.finishTask(id, 'completed')
      return
    }

    if (phase === 'error' && isJavaTaskDownloading()) {
      downloadCenter.finishTask(id, 'failed', progress.message || 'Java 下载失败')
      return
    }
    if (phase === 'cancelled' && isJavaTaskDownloading()) {
      downloadCenter.finishTask(id, 'cancelled')
    }
  }

  function handleModProgress(event: { payload: ModDownloadProgress }) {
    const payload = event.payload
    if (!payload?.file_name) return

    const id = `mod:${payload.file_name}`
    if (!downloadCenter.has(id)) {
      downloadCenter.startTask({ id, kind: 'mod', name: payload.file_name, origin: origin() })
    }
    downloadCenter.updateTask(id, {
      name: payload.file_name,
      progress: payload.progress,
      status: 'downloading'
    })
    // 下载字节完成后稍作延迟标记完成; 若随后安装失败会被显式改为 failed
    if (payload.progress >= 100) downloadCenter.autoCompleteLater(id)
  }

  /** 拖入的整合包应导入到当前选中的版本实例; 未选中任何版本时回退到全局实例 */
  function resolveModpackInstanceId(): string {
    return versionStore.selectedVersionId || 'global'
  }

  /// 后端在下载每个文件时都会推送进度, 用于拖拽导入蒙层的实时进度展示
  function handleModpackImportProgress(payload: ModpackImportProgress) {
    if (!payload) return
    const view = describeModpackProgress(payload)
    if (view.percent !== null) modpackImportPercent.value = view.percent
    if (view.text) modpackImportStatus.value = view.text
  }

  async function handleModpackDrop(payload: { path: string }) {
    modpackDragging.value = false
    if (dragLeaveTimer) {
      clearTimeout(dragLeaveTimer)
      dragLeaveTimer = null
    }
    if (modpackImporting.value) {
      console.warn('已有整合包导入任务正在进行，忽略新的拖入')
      return
    }
    const filePath = payload?.path
    if (!filePath) return

    modpackImporting.value = true
    modpackImportStatus.value = '正在解析整合包...'
    modpackImportPercent.value = null
    try {
      const instanceId = resolveModpackInstanceId()
      // importModpack 已包含解压、依赖下载、入库存档等完整流程
      const result = await importModpack(filePath, instanceId, true)
      const installed = result?.mods_installed ?? 0
      const errors = Array.isArray(result?.errors) ? result.errors : []
      modpackImportPercent.value = 100
      modpackImportStatus.value =
        errors.length > 0
          ? `导入完成: 安装 ${installed} 个模组, ${errors.length} 个文件失败`
          : `导入完成: 安装 ${installed} 个模组`
      // 导入完成后通知各页面刷新数据 (模组页等)
      window.dispatchEvent(new CustomEvent('zty-modpack-imported', { detail: { instanceId } }))
      setTimeout(() => {
        modpackImporting.value = false
        modpackImportStatus.value = ''
        modpackImportPercent.value = null
      }, 2000)
    } catch (e: any) {
      console.error('整合包导入失败:', e)
      modpackImportPercent.value = null
      modpackImportStatus.value = `导入失败: ${e?.message || e}`
      // 失败时停留 3 秒后隐藏蒙层
      setTimeout(() => {
        modpackImporting.value = false
        modpackImportStatus.value = ''
      }, 3000)
    }
  }

  onMounted(async () => {
    // 整合包拖拽导入: 监听后端 emit 的 modpack-drag-enter / modpack-drag-leave / modpack-drop 事件
    unlistenModpackDragEnter = listenToModpackDragEnter(() => {
      modpackDragging.value = true
      // 兜底: 若 800ms 内未收到 drop 或 leave, 自动隐藏蒙层, 避免 DragLeave 丢失导致卡住
      if (dragLeaveTimer) clearTimeout(dragLeaveTimer)
      dragLeaveTimer = setTimeout(() => {
        modpackDragging.value = false
      }, 800)
    })
    unlistenModpackDragLeave = listenToModpackDragLeave(() => {
      modpackDragging.value = false
      if (dragLeaveTimer) {
        clearTimeout(dragLeaveTimer)
        dragLeaveTimer = null
      }
    })
    unlistenModpackDrop = listenToModpackDrop(handleModpackDrop)

    try {
      unlistenModpackProgress = await listen<ModpackImportProgress>('modpack_import_progress', (e) =>
        handleModpackImportProgress(e.payload)
      )
    } catch (e) {
      console.debug('注册整合包导入进度监听失败:', e)
    }

    // 全局下载事件: 离开下载页面后仍持续记录进度, 供右下角悬浮窗展示
    unlistenVersionProgress = listenToVersionDownloadProgress(handleVersionProgress)
    unlistenJavaProgress = listenToJavaDownloadProgress(handleJavaProgress)
    unlistenLaunchProgress = listenToLaunchProgress(handleLaunchProgress)
    try {
      unlistenModProgress = await listen<ModDownloadProgress>('mod_download_progress', handleModProgress)
    } catch (e) {
      // 浏览器调试模式没有 Tauri 事件系统, 忽略即可
      console.debug('注册模组下载进度监听失败:', e)
    }

    // MCP 服务器命令桥接: 后端收到 tools/call 后转发到前端执行, 再回传结果
    try {
      unlistenMcpBridge = await listen<{ id: string; command: string; args: Record<string, unknown> }>(
        'mcp_invoke_request',
        async (event) => {
          const { id, command, args } = event.payload
          try {
            const result = await invoke(command, args ?? {})
            await invoke('mcp_invoke_response', { id, ok: true, data: result ?? null, error: null })
          } catch (err) {
            await invoke('mcp_invoke_response', {
              id,
              ok: false,
              data: null,
              error: String(err)
            }).catch(() => {})
          }
        }
      )
      unlistenMcpNavigate = await listen<{ path: string }>('mcp_navigate', (event) => {
        const path = event.payload?.path
        if (path) void router.push(path)
      })
    } catch (e) {
      console.debug('注册 MCP 桥接监听失败:', e)
    }

    // 按保存的配置自动启动 MCP 服务器 (默认关闭)
    void autoStartMcpServer()
  })

  onUnmounted(() => {
    if (dragLeaveTimer) {
      clearTimeout(dragLeaveTimer)
      dragLeaveTimer = null
    }
    if (unlistenModpackDrop) { unlistenModpackDrop(); unlistenModpackDrop = null }
    if (unlistenModpackDragEnter) { unlistenModpackDragEnter(); unlistenModpackDragEnter = null }
    if (unlistenModpackDragLeave) { unlistenModpackDragLeave(); unlistenModpackDragLeave = null }
    if (unlistenModpackProgress) { unlistenModpackProgress(); unlistenModpackProgress = null }
    if (unlistenVersionProgress) { unlistenVersionProgress(); unlistenVersionProgress = null }
    if (unlistenJavaProgress) { unlistenJavaProgress(); unlistenJavaProgress = null }
    if (unlistenLaunchProgress) { unlistenLaunchProgress(); unlistenLaunchProgress = null }
    if (unlistenModProgress) { unlistenModProgress(); unlistenModProgress = null }
    if (unlistenMcpBridge) { unlistenMcpBridge(); unlistenMcpBridge = null }
    if (unlistenMcpNavigate) { unlistenMcpNavigate(); unlistenMcpNavigate = null }
  })

  return {
    modpackDragging,
    modpackImporting,
    modpackImportStatus,
    modpackImportPercent
  }
}
