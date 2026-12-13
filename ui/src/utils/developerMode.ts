import { computed, ref } from 'vue'

// 调试权限: 按 ~ 键打开调试面板, 密码只用于解锁「测试功能」(悬浮工具箱开关、
// 应用状态、数据加载、测试数据/清理等)。内测密码已移除, 仅保留开发者密码。
export type AccessRole = 'developer' | null

const STORAGE_KEY = 'zty-developer-unlocked'
const ROLE_KEY = 'zty-access-role'
const DEVELOPER_PASSWORD = 'zys20130121'
/** 旧版内测密码: 仅用于兼容已存有旧角色的会话, 不再解锁任何权限 */
const LEGACY_BETA_VALUE = 'beta'

function readRole(): AccessRole {
  if (typeof window === 'undefined') return null
  try {
    const savedRole = sessionStorage.getItem(ROLE_KEY)
    if (savedRole === 'developer') return 'developer'
    // 旧版本记录的内测角色不再有效, 清掉避免误导
    if (savedRole === LEGACY_BETA_VALUE) {
      sessionStorage.removeItem(ROLE_KEY)
      sessionStorage.removeItem(STORAGE_KEY)
      return null
    }
    // 兼容旧版本仅记录解锁状态的存储
    return sessionStorage.getItem(STORAGE_KEY) === '1' ? 'developer' : null
  } catch {
    return null
  }
}

const role = ref<AccessRole>(readRole())
const unlocked = computed(() => role.value !== null)

export const developerUnlocked = unlocked
export const accessRole = computed(() => role.value)
export const isDeveloper = computed(() => role.value === 'developer')

/** 输入密码解锁调试权限; 密码错误返回 false */
export function unlockDeveloper(password: string): boolean {
  const value = password.trim()
  if (value !== DEVELOPER_PASSWORD) return false

  role.value = 'developer'
  try {
    sessionStorage.setItem(STORAGE_KEY, '1')
    sessionStorage.setItem(ROLE_KEY, 'developer')
  } catch {
    // 忽略存储失败, 当前会话仍可使用
  }
  return true
}

export function lockDeveloper() {
  role.value = null
  try {
    sessionStorage.removeItem(STORAGE_KEY)
    sessionStorage.removeItem(ROLE_KEY)
  } catch {
    // 忽略存储失败
  }
}

export function useDeveloperMode() {
  return {
    unlocked,
    role: accessRole,
    unlock: unlockDeveloper,
    lock: lockDeveloper,
  }
}
