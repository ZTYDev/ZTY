import { reactive } from 'vue'

// 账号管理中的头像显示形状: 方形 / 圆形 / 圆方形 / 自定义圆角.
export type AvatarShape = 'square' | 'circle' | 'rounded' | 'custom'

export interface AvatarShapeSettings {
  shape: AvatarShape
  radius: number
}

const STORAGE_KEY = 'zty-avatar-shape'
const DEFAULT_SETTINGS: AvatarShapeSettings = { shape: 'circle', radius: 18 }

function clampRadius(value: unknown): number {
  const num = Number(value)
  if (!Number.isFinite(num)) return DEFAULT_SETTINGS.radius
  return Math.min(32, Math.max(0, Math.round(num)))
}

function readSettings(): AvatarShapeSettings {
  if (typeof window === 'undefined') return { ...DEFAULT_SETTINGS }
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return { ...DEFAULT_SETTINGS }
    const data = JSON.parse(raw)
    const shape: AvatarShape =
      data.shape === 'square' || data.shape === 'circle' || data.shape === 'rounded' || data.shape === 'custom'
        ? data.shape
        : DEFAULT_SETTINGS.shape
    return { shape, radius: clampRadius(data.radius) }
  } catch {
    return { ...DEFAULT_SETTINGS }
  }
}

const settings = reactive<AvatarShapeSettings>(readSettings())

function persist() {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings))
  } catch {
    // 忽略存储失败
  }
}

export function setAvatarShape(patch: Partial<AvatarShapeSettings>) {
  if (patch.shape) settings.shape = patch.shape
  if (patch.radius !== undefined) settings.radius = clampRadius(patch.radius)
  persist()
}

/** 按头像尺寸计算实际圆角 */
export function avatarBorderRadius(size: number): string {
  switch (settings.shape) {
    case 'square':
      return '0px'
    case 'circle':
      return '50%'
    case 'rounded':
      return `${Math.round(size * 0.28)}px`
    case 'custom':
    default:
      return `${settings.radius}px`
  }
}

export function useAvatarShape() {
  return {
    settings,
    set: setAvatarShape,
    radius: avatarBorderRadius,
  }
}

export const avatarShapeSettings = settings
export const AVATAR_SHAPE_DEFAULT = DEFAULT_SETTINGS
