import { defineStore } from 'pinia'
import { computed, ref } from 'vue'

/** 下载任务类别 */
export type DownloadKind = 'game' | 'mod' | 'java' | 'launch'

/** 下载任务状态 */
export type DownloadStatus = 'downloading' | 'paused' | 'completed' | 'failed' | 'cancelled'

/** 全局下载中心中的单个任务 */
export interface DownloadTask {
  id: string
  kind: DownloadKind
  name: string
  /** 0~100 */
  progress: number
  status: DownloadStatus
  /** 实时下载速度 (字节/秒) */
  speed?: number
  /** 预计剩余秒数 */
  eta?: number
  /** 任务发起的页面路径, 用于判断是否已经离开下载页面 */
  origin: string
  /** 失败原因等附加信息 */
  detail?: string
  /** 用户显式点击了"后台下载" */
  background: boolean
  /**
   * 是否只有转入后台后才在悬浮窗中展示.
   * 用于"启动游戏"任务: 启动进度由页面内弹窗展示, 只有用户点击最小化到后台
   * (setBackground) 后才显示 Z 悬浮窗, 避免与弹窗重复.
   */
  hiddenUntilBackground?: boolean
  updatedAt: number
}

/** 前台完成任务保留时长; 后台任务保留到用户手动关闭 */
const FOREGROUND_FINISH_TTL = 60_000

const timers = new Map<string, ReturnType<typeof setTimeout>>()

function clearTimer(id: string) {
  const timer = timers.get(id)
  if (timer) {
    clearTimeout(timer)
    timers.delete(id)
  }
}

export const useDownloadCenterStore = defineStore('downloadCenter', () => {
  const tasks = ref<DownloadTask[]>([])
  const activeCount = computed(
    () => tasks.value.filter((task) => task.status === 'downloading').length
  )

  function find(id: string) {
    return tasks.value.find((task) => task.id === id)
  }

  function has(id: string) {
    return !!find(id)
  }

  /** 开始(或重启)一个任务 */
  function startTask(payload: {
    id: string
    kind: DownloadKind
    name: string
    origin: string
    /** true: 仅在用户点击"后台"后才在悬浮窗中展示 */
    hiddenUntilBackground?: boolean
  }) {
    clearTimer(payload.id)
    const existing = find(payload.id)
    if (existing) {
      existing.kind = payload.kind
      existing.name = payload.name
      existing.origin = payload.origin
      existing.progress = 0
      existing.speed = undefined
      existing.eta = undefined
      existing.status = 'downloading'
      existing.detail = undefined
      existing.background = false
      existing.hiddenUntilBackground = payload.hiddenUntilBackground ?? false
      existing.updatedAt = Date.now()
      return
    }
    tasks.value.push({
      ...payload,
      progress: 0,
      status: 'downloading',
      detail: undefined,
      background: false,
      hiddenUntilBackground: payload.hiddenUntilBackground ?? false,
      updatedAt: Date.now()
    })
  }

  /** 更新任务进度/状态; 不存在时忽略 */
  function updateTask(
    id: string,
    patch: Partial<
      Pick<DownloadTask, 'name' | 'progress' | 'status' | 'detail' | 'speed' | 'eta'>
    >
  ) {
    const task = find(id)
    if (!task) return
    if (patch.name !== undefined) task.name = patch.name
    if (patch.progress !== undefined) {
      task.progress = Math.max(0, Math.min(100, patch.progress))
    }
    if (patch.status !== undefined) task.status = patch.status
    if (patch.detail !== undefined) task.detail = patch.detail
    if (patch.speed !== undefined) task.speed = patch.speed
    if (patch.eta !== undefined) task.eta = patch.eta
    task.updatedAt = Date.now()
  }

  /** 结束任务 */
  function finishTask(
    id: string,
    status: Exclude<DownloadStatus, 'downloading' | 'paused'>,
    detail?: string
  ) {
    const task = find(id)
    if (!task) return
    clearTimer(id)
    task.status = status
    task.detail = detail
    task.speed = undefined
    task.eta = undefined
    task.updatedAt = Date.now()
    if (status === 'completed') task.progress = 100
    if (!task.background) {
      timers.set(
        id,
        setTimeout(() => {
          dismiss(id)
        }, FOREGROUND_FINISH_TTL)
      )
    }
  }

  /** 标记为后台任务: 悬浮窗将一直保留, 直到用户手动关闭 */
  function setBackground(id: string) {
    const task = find(id)
    if (!task) return
    task.background = true
    clearTimer(id)
  }

  /** 移除任务 */
  function dismiss(id: string) {
    clearTimer(id)
    tasks.value = tasks.value.filter((task) => task.id !== id)
  }

  function clearFinished() {
    tasks.value = tasks.value.filter((task) => task.status === 'downloading')
  }

  /** 进度到 100% 后延迟标记完成 (用于没有明确回调的下载) */
  function autoCompleteLater(id: string, delay = 2500) {
    if (!find(id)) return
    clearTimer(id)
    timers.set(
      id,
      setTimeout(() => {
        finishTask(id, 'completed')
      }, delay)
    )
  }

  return {
    tasks,
    activeCount,
    startTask,
    has,
    updateTask,
    finishTask,
    setBackground,
    dismiss,
    clearFinished,
    autoCompleteLater
  }
})
