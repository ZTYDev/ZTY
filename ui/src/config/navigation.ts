/**
 * 导航唯一事实源。
 *
 * 左侧导航栏、Ctrl+1~N 快捷键、快捷键帮助面板全部读取这里，
 * 避免出现「按 Ctrl+2 跳到账号，但侧栏第二个图标是截图」这类错位。
 *
 * 顺序即优先级：PRIMARY_NAV 的索引直接对应 Ctrl+1 ~ Ctrl+7。
 */
import { UI_ICONS } from '@/utils/mcIcons'

export interface NavEntry {
  path: string
  label: string
  icon: string
  /** 「更多」浮层里的补充说明 */
  hint?: string
}

export interface NavGroup {
  label: string
  items: NavEntry[]
}

/**
 * 一级导航：ZTY 启动器自己的高频页面。
 * 依据实测使用路径排序 —— 打开启动器后 90% 的操作落在 启动 / 装版本 / 管模组 / 进服。
 */
export const PRIMARY_NAV: NavEntry[] = [
  { path: '/', label: '首页', icon: UI_ICONS.home },
  { path: '/versions', label: '版本', icon: UI_ICONS.version },
  { path: '/library', label: '实例库', icon: UI_ICONS.library },
  { path: '/mods', label: '模组', icon: UI_ICONS.box },
  { path: '/accounts', label: '账号管理', icon: UI_ICONS.account },
  { path: '/discover', label: '发现', icon: UI_ICONS.discover },
  { path: '/screenshots', label: '截图', icon: UI_ICONS.screenshots },
  // 实验室与 Axolotl 一致作为一级入口, 不再藏在「更多」里
  { path: '/lab', label: '实验室', icon: UI_ICONS.lab }
]

/** 「更多」浮层：低频但必须可达的页面，按语义分组 */
export const MORE_NAV: NavGroup[] = [
  {
    label: '游戏内容',
    items: [
      { path: '/worlds', label: '世界', icon: UI_ICONS.worlds, hint: '存档与备份' },
      { path: '/skins', label: '皮肤', icon: UI_ICONS.skins, hint: '角色外观' },
      { path: '/packs', label: '资源包', icon: UI_ICONS.pack, hint: '材质与整合包' },
      { path: '/blueprint', label: '3D 蓝图', icon: UI_ICONS.blocks, hint: 'litematic / schem' },
      { path: '/servers', label: '服务器', icon: UI_ICONS.server, hint: 'servers.dat' }
    ]
  },
  {
    // 与 ZTY 布局的工具箱同一套功能: 直接带到对应分类下的工具页
    label: '工具箱',
    items: [
      { path: '/toolbox?cat=smart&tool=ai-assistant', label: 'AI 智能助手', icon: UI_ICONS.bot, hint: '对话式 AI' },
      { path: '/toolbox?cat=smart&tool=ai-crash', label: '崩溃日志分析', icon: UI_ICONS.wrench, hint: '本地规则分析' },
      { path: '/toolbox?cat=smart&tool=music', label: '背景音乐播放器', icon: UI_ICONS.audio, hint: '随机 / 循环播放' },
      { path: '/toolbox?cat=smart&tool=mcp', label: 'MCP 服务器', icon: UI_ICONS.plug, hint: '供外部 AI 调用' },
      { path: '/toolbox?cat=server&tool=server-host', label: '开服务器', icon: UI_ICONS.server, hint: '本地服务端' },
      { path: '/toolbox?cat=server&tool=frp', label: '网络映射', icon: UI_ICONS.globe, hint: 'FRP 内网穿透' }
    ]
  },
  {
    label: '账号与记录',
    items: [
      { path: '/downloads', label: '下载', icon: UI_ICONS.download, hint: '任务与队列' },
      { path: '/logs', label: '运行日志', icon: UI_ICONS.fileText, hint: '排查启动失败' },
      { path: '/favorites', label: '收藏', icon: UI_ICONS.star, hint: '常用内容' }
    ]
  },
  {
    label: '工具与帮助',
    items: [
      { path: '/netplay', label: '联机房间', icon: UI_ICONS.plug, hint: 'ZTY-Link / FRP' },
      { path: '/wiki', label: 'Wiki 浏览器', icon: UI_ICONS.book, hint: '我的世界 Wiki' },
      { path: '/help', label: '帮助中心', icon: UI_ICONS.help, hint: '上手与答疑' },
      { path: '/echo', label: '回声洞', icon: UI_ICONS.messages, hint: '玩家社区' },
      { path: '/about', label: '关于', icon: UI_ICONS.info, hint: '版本与致谢' }
    ]
  }
]

/** 底部固定入口 */
export const FOOTER_NAV: NavEntry[] = [
  { path: '/create', label: '创建实例', icon: UI_ICONS.blocks },
  { path: '/settings', label: '设置', icon: UI_ICONS.settings }
]

/** 全部页面入口（用于「已在当前页」判定与快捷键说明） */
export const ALL_NAV: NavEntry[] = [
  ...PRIMARY_NAV,
  ...MORE_NAV.flatMap((group) => group.items),
  ...FOOTER_NAV
]

/** Ctrl+1 ~ Ctrl+N 覆盖的范围 */
export const SHORTCUT_NAV: NavEntry[] = PRIMARY_NAV

/** 某个路径是否属于某个导航项（含子页面） */
export function navMatches(entry: NavEntry, path: string): boolean {
  if (entry.path === '/') return path === '/'
  return path === entry.path || path.startsWith(entry.path + '/')
}

/** 子页面高亮父级入口：实例详情 / 项目详情 都归到实例库 */
export function resolveActiveNav(path: string): string | null {
  if (path.startsWith('/instance/') || path.startsWith('/project/')) return '/library'
  const hit = ALL_NAV.find((entry) => navMatches(entry, path))
  return hit ? hit.path : null
}
