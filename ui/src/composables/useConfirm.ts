/**
 * 自绘确认框。
 *
 * 用法:
 *   if (!(await askConfirm({ title: '删除模组', message: `将删除「${name}」…`, danger: true }))) return
 *
 * 设计约束（见《设计规范》7.4 危险操作分级）：
 * - 标题写「动词 + 对象」，正文写具体后果与是否可逆，按钮写具体动作。
 * - 破坏性操作默认焦点在「取消」，且不响应点击遮罩关闭。
 */
import { reactive } from 'vue'

export interface ConfirmOptions {
  /** 标题：动词 + 对象，例如「删除版本 1.20.1」 */
  title: string
  /** 正文：后果与可逆性，支持 \n 换行 */
  message: string
  /** 确认按钮文案，写具体动作，默认「确定」 */
  confirmText?: string
  /** 取消按钮文案，默认「取消」 */
  cancelText?: string
  /** 破坏性操作：确认按钮用危险色，默认焦点给取消 */
  danger?: boolean
}

interface ConfirmState {
  open: boolean
  title: string
  message: string
  confirmText: string
  cancelText: string
  danger: boolean
}

interface PendingRequest {
  options: ConfirmOptions
  resolve: (value: boolean) => void
}

const state = reactive<ConfirmState>({
  open: false,
  title: '',
  message: '',
  confirmText: '确定',
  cancelText: '取消',
  danger: false
})

const queue: PendingRequest[] = []
let current: PendingRequest | null = null

function present(request: PendingRequest) {
  current = request
  state.title = request.options.title
  state.message = request.options.message
  state.confirmText = request.options.confirmText || '确定'
  state.cancelText = request.options.cancelText || '取消'
  state.danger = request.options.danger === true
  state.open = true
}

/**
 * 打开确认框，返回用户是否确认。
 * 字符串入参等价于「确定要执行此操作吗」的最小形态。
 */
export function askConfirm(options: ConfirmOptions | string): Promise<boolean> {
  const normalized: ConfirmOptions =
    typeof options === 'string'
      ? { title: '请确认', message: options }
      : options

  return new Promise<boolean>((resolve) => {
    const request: PendingRequest = { options: normalized, resolve }
    if (state.open) {
      // 已有确认框时排队，避免后一个覆盖前一个导致 Promise 永不结算
      queue.push(request)
      return
    }
    present(request)
  })
}

/** 由 ConfirmDialog 调用：结算当前确认框 */
export function settleConfirm(value: boolean) {
  const request = current
  current = null
  state.open = false
  request?.resolve(value)

  const next = queue.shift()
  if (next) {
    // 等一帧再开下一个，让上一个的退出动画走完
    window.setTimeout(() => present(next), 120)
  }
}

/** 供组件读取的只读状态 */
export function useConfirmState(): ConfirmState {
  return state
}
