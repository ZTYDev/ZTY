import type { ModpackImportProgress } from '@/api'

export interface ModpackProgressView {
  /** 进度条百分比 (0-100); null 表示当前阶段没有可量化的进度 */
  percent: number | null
  /** 展示文案 */
  text: string
}

/**
 * 把后端整合包导入进度事件转换成界面文案与百分比。
 * 后端按阶段推送: downloading (下载) / registering (入库) / extracting (解压覆盖) / completed (完成)，
 * 下载阶段的 current 表示「已完成文件数」，避免并发窗口内进度提前跳到总数。
 */
export function describeModpackProgress(payload: ModpackImportProgress): ModpackProgressView {
  const stage = payload.stage || payload.status || 'downloading'
  const total = payload.total || 0
  const current = payload.current || 0

  if (stage === 'completed') {
    return { percent: 100, text: '' }
  }
  if (stage === 'registering') {
    return {
      percent: 100,
      text: total > 0 ? `正在解析模组信息 ${current}/${total}` : '正在解析模组信息',
    }
  }
  if (stage === 'extracting') {
    return {
      percent: 100,
      text: total > 0 ? `正在解压覆盖文件 ${current}/${total}` : '正在解压覆盖文件',
    }
  }
  if (total > 0) {
    const file = payload.current_file ? ` - ${payload.current_file}` : ''
    return {
      percent: Math.min(100, Math.round((current / total) * 100)),
      text: `正在下载 ${current}/${total}${file}`,
    }
  }
  return { percent: null, text: payload.current_file || '' }
}
