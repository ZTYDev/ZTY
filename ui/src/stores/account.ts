import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import * as api from '@/api'

/**
 * 账号登录会话是否已过期（正版 / 皮肤站账号）
 *
 * 离线账号没有可被盗用的凭据，恒为 false。
 * 这里直接用后端返回的 expires_at 计算，前端各页面共享同一套判断。
 */
export function isAccountSessionExpired(account: {
  account_type?: string
  expires_at?: string | null
} | null | undefined): boolean {
  if (!account) return false
  if (account.account_type !== 'microsoft' && account.account_type !== 'yggdrasil') return false
  if (!account.expires_at) return false
  const expires = new Date(account.expires_at).getTime()
  return Number.isFinite(expires) && Date.now() > expires
}

/**
 * 解析账号头像 URL (皮肤头部正面图).
 *
 * 注意: account.skin_url 是完整的 64x64 皮肤纹理图, 不能直接用作头像.
 * 这里通过专门的头像服务获取皮肤头部正面图:
 *
 * - Yggdrasil 皮肤站: 使用皮肤站自带头像接口 (Blessing Skin Server 标准接口)
 *   格式: {origin}/avatar/player/{username}
 *   注意 server_url 可能是 API 根地址 (https://littleskin.cn/api/yggdrasil),
 *   头像接口位于站点根路径下, 因此去掉 /api/yggdrasil 后缀再拼接.
 *   失败时 (非标准皮肤站) 前端通过 @error 回退到首字母色块
 * - Microsoft / Mojang: 使用 minotar.net 按用户名/UUID 查找 (支持 CORS)
 *   格式: https://minotar.net/avatar/{user}/{size}
 * - 离线账号: 使用 minotar.net 按用户名查找 (通常返回 Steve 默认头像)
 */
function resolveStationBaseUrl(serverUrl: string): string | null {
  const trimmed = serverUrl.trim().replace(/\/+$/, '')
  if (!trimmed) return null
  // server_url 可能是 Yggdrasil API 根地址 (…/api/yggdrasil), 头像接口位于站点根路径下
  return trimmed.replace(/\/api\/yggdrasil$/i, '') || null
}

function resolveAvatarUrl(account: {
  account_type?: string
  username?: string
  uuid?: string
  server_url?: string
}): string | undefined {
  const AVATAR_SIZE = 64
  const username = account.username?.trim()
  const uuid = account.uuid?.trim()

  // 1. Yggdrasil 皮肤站: 使用皮肤站自带头像 API (Blessing Skin Server 标准接口)
  if (account.account_type === 'yggdrasil') {
    if (account.server_url && username) {
      const origin = resolveStationBaseUrl(account.server_url)
      if (origin) {
        return `${origin}/avatar/player/${encodeURIComponent(username)}`
      }
    }
    // 缺少 server_url 时回退到 minotar (大概率返回 Steve)
    if (username) {
      return `https://minotar.net/avatar/${encodeURIComponent(username)}/${AVATAR_SIZE}`
    }
    return undefined
  }

  // 2. Microsoft / Mojang: 优先按 UUID 请求 minotar 皮肤头像
  //    用户名可能包含特殊字符或改名, UUID 才是官方账号的稳定标识.
  //    注: crafatar.com 已长期宕机, 不再作为首选源.
  if (account.account_type === 'microsoft' || account.account_type === 'mojang') {
    if (uuid) {
      return `https://minotar.net/avatar/${uuid}/${AVATAR_SIZE}`
    }
    if (username) {
      return `https://minotar.net/avatar/${encodeURIComponent(username)}/${AVATAR_SIZE}`
    }
    return undefined
  }

  // 3. 离线账号: 通过 minotar.net 按用户名查找 (找不到会返回 Steve 默认头像)
  if (account.account_type === 'offline' || !account.account_type) {
    if (username) {
      return `https://minotar.net/avatar/${encodeURIComponent(username)}/${AVATAR_SIZE}`
    }
  }

  return undefined
}

export interface Account {
  id?: string
  name?: string
  uuid: string
  type?: string
  active?: boolean
  username?: string
  account_type?: string
  access_token?: string
  refresh_token?: string
  xbox_user_hash?: string
  skin_url?: string | null
  cape_url?: string | null
  is_selected?: boolean
  created_at?: string
  /** Yggdrasil 皮肤站账号专用: 服务器 URL */
  server_url?: string
  /** Yggdrasil 皮肤站账号专用: 服务器名称 */
  server_name?: string
  last_login_at?: string | null
  /** 登录有效期截止时间 (RFC3339), undefined/null 表示永不过期。
   *  正版与皮肤站账号到期后必须重新登录, 离线账号不受限。 */
  expires_at?: string | null
  /** 账号头像 URL (皮肤头部正面图), 失败时由前端回退到首字母色块 */
  avatarUrl?: string
  /** 仅存在于旧 SQLite 账号表、ms_accounts.json 中已无对应凭据的微软账号, 必须重新登录才能使用 */
  needs_relogin?: boolean
}

export const useAccountStore = defineStore('account', () => {
  const accounts = ref<Account[]>([])
  const selectedAccountId = ref<string | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)

  // 选中键优先按 id(皮肤站账号带 server_url 复合键)匹配, 再退回裸 uuid,
  // 避免微软账号与皮肤站账号 UUID 相同时把另一个账号当成当前账号
  const resolveTarget = (key: string | null): Account | null => {
    if (!key) return null
    return (
      accounts.value.find(a => a.id === key) ||
      accounts.value.find(a => a.uuid === key) ||
      null
    )
  }

  const selectedAccount = computed(() => resolveTarget(selectedAccountId.value))

  const activeAccount = computed(() => {
    const bySelection = resolveTarget(selectedAccountId.value)
    if (bySelection && !bySelection.needs_relogin) return bySelection
    return accounts.value.find(a => a.active && !a.needs_relogin) || null
  })

  async function loadAccounts() {
    loading.value = true
    error.value = null

    try {
      // 并行加载三个来源：新MSA账号（ms_accounts.json）+ 旧数据库离线账号（SQLite）+ 皮肤站账号 (yggdrasil_accounts.json)
      const [msResult, oldAccounts, yggResult] = await Promise.all([
        api.msaGetSavedAccounts().catch(() => ({ accounts: [] as api.MsAccountInfo[], selected_uuid: null as string | null })),
        api.getAllAccounts().catch(() => [] as any[]),
        api.yggdrasilGetAccounts().catch(() => ({ accounts: [] as api.YggdrasilAccountInfo[], selected: null as [string, string] | null }))
      ])

      const uuidSet = new Set<string>()
      const merged: Account[] = []

      // 新MSA微软账号
      for (const acc of msResult.accounts) {
        const uuid = acc.uuid
        if (!uuidSet.has(uuid)) {
          uuidSet.add(uuid)
          const partial = {
            account_type: 'microsoft' as const,
            username: acc.username,
            uuid: acc.uuid,
          }
          merged.push({
            id: acc.uuid,
            name: acc.username,
            username: acc.username,
            uuid: acc.uuid,
            type: 'microsoft',
            account_type: 'microsoft',
            active: acc.is_selected,
            xbox_user_hash: acc.xbox_user_hash,
            skin_url: acc.skin_url,
            cape_url: acc.cape_url,
            is_selected: acc.is_selected,
            created_at: acc.created_at,
            last_login_at: acc.last_login_at,
            expires_at: (acc as any).expires_at ?? null,
            avatarUrl: resolveAvatarUrl(partial),
          } as Account)
        }
      }

      // 旧数据库离线账号
      for (const acc of oldAccounts) {
        const uuid = acc.uuid
        if (!uuidSet.has(uuid)) {
          uuidSet.add(uuid)
          const accountType = acc.account_type || acc.type || 'offline'
          const username = acc.username || acc.name
          // 走到这里的微软/摩江账号, 说明 ms_accounts.json 里已经没有它的凭据,
          // 拿不到 access_token 就无法启动游戏, 只能标记为需要重新登录, 且永不参与选中.
          const orphanOfficial = accountType === 'microsoft' || accountType === 'mojang'
          const partial = {
            account_type: accountType,
            username,
            uuid,
          }
          merged.push({
            ...acc,
            id: acc.uuid || acc.id,
            name: username,
            username,
            type: accountType,
            account_type: accountType,
            active: orphanOfficial ? false : (acc.is_selected || acc.active || false),
            is_selected: orphanOfficial ? false : (acc.is_selected || acc.active || false),
            needs_relogin: orphanOfficial || undefined,
            avatarUrl: resolveAvatarUrl(partial),
          } as Account)
        }
      }

      // Yggdrasil 皮肤站账号 (按 uuid 去重, 但同一 UUID 在不同存储视为不同账号)
      // 这里使用 server_url + uuid 作为复合键
      for (const acc of yggResult.accounts) {
        const compositeKey = `ygg:${acc.server_url}:${acc.uuid}`
        if (!uuidSet.has(compositeKey)) {
          uuidSet.add(compositeKey)
          const partial = {
            account_type: 'yggdrasil' as const,
            username: acc.username,
            uuid: acc.uuid,
            server_url: acc.server_url,
          }
          merged.push({
            id: compositeKey,
            name: acc.username,
            uuid: acc.uuid,
            type: 'yggdrasil',
            account_type: 'yggdrasil',
            active: acc.is_selected,
            username: acc.username,
            server_url: acc.server_url,
            server_name: acc.server_name,
            skin_url: acc.skin_url,
            cape_url: acc.cape_url,
            is_selected: acc.is_selected,
            created_at: acc.created_at,
            last_login_at: acc.last_login_at,
            expires_at: acc.expires_at ?? null,
            avatarUrl: resolveAvatarUrl(partial),
          } as Account)
        }
      }

      accounts.value = merged

      const resolveSelected = (): Account | null => {
        const official = merged.find(
          a =>
            !!msResult.selected_uuid &&
            a.uuid === msResult.selected_uuid &&
            !a.needs_relogin &&
            (a.account_type === 'microsoft' || a.account_type === 'mojang')
        )
        if (official) return official

        if (yggResult.selected) {
          const [stationUrl, stationUuid] = yggResult.selected
          const station = merged.find(
            a =>
              a.account_type === 'yggdrasil' &&
              a.server_url === stationUrl &&
              a.uuid === stationUuid
          )
          if (station) return station
        }

        const offline = merged.find(
          a =>
            !a.needs_relogin &&
            a.account_type !== 'microsoft' &&
            a.account_type !== 'mojang' &&
            a.account_type !== 'yggdrasil' &&
            (a.is_selected || a.active)
        )
        return offline || null
      }

      const current = resolveSelected()
      for (const acc of merged) {
        const on = current !== null && acc === current
        acc.active = on
        acc.is_selected = on
      }
      selectedAccountId.value = current?.id ?? null
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      loading.value = false
    }
  }

  async function saveAccount(account: Account) {
    const accountType = account.account_type || account.type || 'offline'

    if (accountType === 'microsoft') {
      // 微软账号已由后端自动保存到 ms_accounts.json，无需前端手动保存
      // 后端在登录成功时已调用 token_store::save_account
      console.log('微软账号已由后端自动持久化，无需前端保存')
    } else if (accountType === 'yggdrasil') {
      // Yggdrasil 账号已由后端登录流程自动保存, 前端无需手动保存
      console.log('皮肤站账号已由后端自动持久化，无需前端保存')
    } else {
      // 离线账号使用旧数据库 API
      await api.saveAccount(account)
    }
    await loadAccounts()
  }

  async function deleteAccount(key: string) {
    const target = resolveTarget(key)
    const uuid = target?.uuid || key
    const accountType = target?.account_type || target?.type || 'offline'

    if (accountType === 'microsoft') {
      // 使用新 MSA 注销命令
      const result = await api.msaLogout(uuid)
      if (!result.success) {
        throw new Error(result.message || '删除微软账号失败')
      }
      // 旧版本可能同时把微软账号写入过 SQLite 账户表, 一并清理,
      // 否则删掉 ms_accounts.json 中的记录后旧记录会重新出现在列表里.
      await api.deleteAccount(uuid).catch((e) => {
        console.warn('清理数据库中的旧微软账号记录失败:', e)
      })
    } else if (accountType === 'yggdrasil' && target?.server_url) {
      // 皮肤站账号: 调用 yggdrasil 注销命令
      const result = await api.yggdrasilDeleteAccount(target.server_url, uuid)
      if (!result.success) {
        throw new Error(result.message || '删除皮肤站账号失败')
      }
      // 同样清理旧版本可能残留在 SQLite 中的同名记录
      await api.deleteAccount(uuid).catch((e) => {
        console.warn('清理数据库中的旧皮肤站账号记录失败:', e)
      })
    } else {
      // 离线账号: 只调用一次
      // UI-16 修复: 移除冗余的兜底 api.deleteAccount 调用 (旧代码在 if/else 后无条件再次调用,
      // 对离线账号是重复删除必然失败, 对微软账号是删除不存在的记录产生无意义错误日志)
      await api.deleteAccount(uuid)
    }

    if (selectedAccountId.value === key || selectedAccountId.value === target?.id) {
      selectedAccountId.value = null
    }
    await loadAccounts()
  }

  async function setActiveAccount(key: string) {
    const target = resolveTarget(key)
    if (target?.needs_relogin) {
      throw new Error('该微软账号的本地凭据已丢失，请重新登录后再选择')
    }
    const accountType = target?.account_type || target?.type || 'offline'
    const uuid = target?.uuid || key
    const targetId = target?.id || key

    if (accountType === 'microsoft') {
      // 使用新 MSA 选中命令
      await api.msaSelectAccount(uuid)
      // UI-17 修复: 使用 Promise.all 并行更新其他账号的选中状态, 而非循环内串行 await
      // (N 个账号需 N 次串行请求, 改为并行可显著减少等待时间)
      const updates = accounts.value
        .filter(acc => acc.account_type !== 'microsoft' && (acc.is_selected || acc.active))
        .map(acc => {
          // Yggdrasil 账号调用专用清空命令
          if (acc.account_type === 'yggdrasil') {
            return api.yggdrasilClearSelection().catch(() => {})
          }
          // 离线账号
          return api.saveAccount({ ...acc, is_selected: false, active: false }).catch(() => {})
        })
      await Promise.all(updates)
    } else if (accountType === 'yggdrasil' && target?.server_url) {
      // 选中皮肤站账号, 同时清空 MSA 和离线账号选中
      await api.yggdrasilSelectAccount(target.server_url, uuid)

      const updates: Promise<unknown>[] = []

      // 清空 MSA 选中
      const hasMicrosoftAccount = accounts.value.some(a => a.account_type === 'microsoft')
      if (hasMicrosoftAccount) {
        updates.push(api.msaClearSelection().catch(() => {}))
      }

      // 清空离线账号选中
      for (const acc of accounts.value) {
        if (acc.account_type !== 'microsoft' && acc.account_type !== 'yggdrasil' && (acc.is_selected || acc.active)) {
          updates.push(api.saveAccount({ ...acc, is_selected: false, active: false }).catch(() => {}))
        }
      }

      await Promise.all(updates)
    } else {
      // UI-17 修复: 离线账号也使用 Promise.all 并行更新
      const updates = accounts.value
        .filter(acc => acc.account_type !== 'microsoft')
        .filter(acc => acc.account_type !== 'yggdrasil')
        .filter(acc => acc.id === targetId || acc.is_selected || acc.active)
        .map(acc => api.saveAccount({
          ...acc,
          is_selected: acc.id === targetId,
          active: acc.id === targetId
        }).catch(() => {}))
      await Promise.all(updates)

      // UI-07 修复: 仅当存在微软账号时才清除 MSA 选中状态
      // 旧代码使用魔法值 '__none__', 现改用专用 api.msaClearSelection 函数封装
      try { await api.msaClearSelection() } catch (_) { /* 忽略 */ }

      try { await api.yggdrasilClearSelection() } catch (_) { /* 忽略 */ }
    }

    await loadAccounts()
  }

  async function refreshMsAccount(uuid: string): Promise<boolean> {
    try {
      const result = await api.msaRefreshAccount(uuid)
      if (result.success) {
        await loadAccounts()
        return true
      }
      return false
    } catch {
      return false
    }
  }

  /** 刷新 Yggdrasil 皮肤站账号令牌 */
  async function refreshYggdrasilAccount(serverUrl: string, uuid: string): Promise<boolean> {
    try {
      const result = await api.yggdrasilRefreshAccount(serverUrl, uuid)
      if (result.success) {
        await loadAccounts()
        return true
      }
      return false
    } catch {
      return false
    }
  }

  function selectAccount(uuid: string) {
    selectedAccountId.value = uuid
  }

  function clearError() {
    error.value = null
  }

  return {
    accounts,
    selectedAccountId,
    loading,
    error,
    selectedAccount,
    activeAccount,
    loadAccounts,
    saveAccount,
    deleteAccount,
    setActiveAccount,
    refreshMsAccount,
    refreshYggdrasilAccount,
    selectAccount,
    clearError
  }
})
