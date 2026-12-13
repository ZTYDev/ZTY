// 工具箱分类与功能: 竖向导航的「更多」树与工具箱页面共用同一份定义
export interface ToolboxNavEntry {
  key: string
  label: string
  icon?: string
  iconImg?: string
  kind: 'tool' | 'page'
  /** kind === 'page' 时的路由地址 */
  path?: string
}

export interface ToolboxCategory {
  id: string
  label: string
  icon: string
  desc: string
  accent: string
  entries: ToolboxNavEntry[]
}

export const TOOLBOX_CATEGORIES: ToolboxCategory[] = [
  {
    id: 'smart',
    label: '智能工具',
    icon: 'pi pi-sparkles',
    desc: '本地与 AI 辅助能力',
    accent: '#3b82f6',
    entries: [
      { key: 'ai-assistant', label: 'AI 智能助手', icon: 'pi pi-android', kind: 'tool' },
      { key: 'ai-crash', label: '崩溃日志分析', icon: 'pi pi-wrench', kind: 'tool' },
      { key: 'music', label: '背景音乐播放器', icon: 'pi pi-volume-up', kind: 'tool' },
      { key: 'mcp', label: 'MCP 服务器', icon: 'pi pi-ax-plug', kind: 'tool' }
    ]
  },
  {
    id: 'server',
    label: '服务器与联机',
    icon: 'pi pi-server',
    desc: '开服、端口映射与联机穿透',
    accent: '#22c55e',
    entries: [
      { key: 'server-host', label: '开服务器', icon: 'pi pi-server', kind: 'tool' },
      { key: 'frp', label: '网络映射', icon: 'pi pi-ax-worlds', kind: 'tool' },
      { key: '/servers', label: '服务器列表', icon: 'pi pi-list', kind: 'page', path: '/servers' }
    ]
  },
  {
    id: 'account',
    label: '账号与版本',
    icon: 'pi pi-ax-library',
    desc: '账号登录与版本管理',
    accent: '#0ea5e9',
    entries: [
      { key: '/accounts', label: '账号管理', icon: 'pi pi-ax-skins', kind: 'page', path: '/accounts' },
      { key: '/versions', label: '版本管理', icon: 'pi pi-ax-library', kind: 'page', path: '/versions' }
    ]
  },
  {
    id: 'content',
    label: '模组与光影',
    icon: 'pi pi-ax-blocks',
    desc: '模组、整合包与光影',
    accent: '#f59e0b',
    entries: [
      { key: '/mods', label: '模组管理', icon: 'pi pi-ax-blocks', kind: 'page', path: '/mods' },
      { key: '/packs', label: '光影管理', icon: 'pi pi-sun', kind: 'page', path: '/packs' },
      { key: '/blueprint', label: '3D 蓝图预览', icon: 'pi pi-ax-blocks', kind: 'page', path: '/blueprint' }
    ]
  },
  {
    id: 'diagnose',
    label: '记录与诊断',
    icon: 'pi pi-ax-lab',
    desc: '截图、日志与崩溃排查',
    accent: '#8b5cf6',
    entries: [
      { key: '/screenshots', label: '截图管理', icon: 'pi pi-ax-screenshots', kind: 'page', path: '/screenshots' },
      { key: '/logs', label: '运行日志', icon: 'pi pi-file', kind: 'page', path: '/logs' }
    ]
  },
  {
    id: 'community',
    label: '社区与帮助',
    icon: 'pi pi-comments',
    desc: 'Wiki、帮助文档与玩家社区',
    accent: '#ec4899',
    entries: [
      { key: '/wiki', label: 'Wiki 浏览器', icon: 'pi pi-book', kind: 'page', path: '/wiki' },
      { key: '/help', label: '帮助文档', icon: 'pi pi-question-circle', kind: 'page', path: '/help' },
      { key: '/echo', label: '回声洞', icon: 'pi pi-comments', kind: 'page', path: '/echo' }
    ]
  }
]

export function findToolboxCategory(id?: string | null): ToolboxCategory | null {
  if (!id) return null
  return TOOLBOX_CATEGORIES.find((category) => category.id === id) ?? null
}

export function toolboxTotalEntries(): number {
  return TOOLBOX_CATEGORIES.reduce((sum, category) => sum + category.entries.length, 0)
}
