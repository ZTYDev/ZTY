/**
 * 页面 / 导航图标 (与美西螈启动器的页面一一对应).
 *
 * 美西螈的导航图标是 Home / Skins / Library / Multiplayer / Discover /
 * Settings 等 SVG, 这里按同样的语义复用到启动器的对应页面.
 */
export const UI_ICONS = {
  home: '/axolotl-icons/home.svg',
  skins: '/axolotl-icons/skins.svg',
  library: '/axolotl-icons/library.svg',
  multiplayer: '/axolotl-icons/users.svg',
  discover: '/axolotl-icons/compass.svg',
  settings: '/axolotl-icons/settings.svg',
  info: '/axolotl-icons/info.svg',
  screenshots: '/axolotl-icons/images.svg',
  worlds: '/axolotl-icons/globe.svg',
  lab: '/axolotl-icons/flask-conical.svg',
  blocks: '/axolotl-icons/blocks.svg',
  sun: '/axolotl-icons/sun.svg',
  server: '/axolotl-icons/server.svg',
  fileText: '/axolotl-icons/file-text.svg',
  book: '/axolotl-icons/book-open.svg',
  help: '/axolotl-icons/help-circle.svg',
  messages: '/axolotl-icons/messages-square.svg',
  bot: '/axolotl-icons/bot.svg',
  wrench: '/axolotl-icons/wrench.svg',
  audio: '/axolotl-icons/audio.svg',
  plug: '/axolotl-icons/plug.svg',
  globe: '/axolotl-icons/globe.svg',
  sparkles: '/axolotl-icons/sparkles.svg',
  memory: '/axolotl-icons/memory-stick.svg',
  version: '/axolotl-icons/version.svg',
  history: '/axolotl-icons/history.svg',
  // 一级导航补充: 模组 / 资源包 / 账号 / 下载 / 收藏
  box: '/axolotl-icons/box.svg',
  pack: '/axolotl-icons/pack.svg',
  account: '/axolotl-icons/circle-user.svg',
  download: '/axolotl-icons/download.svg',
  star: '/axolotl-icons/star.svg',
  more: '/axolotl-icons/ellipsis-vertical.svg',
} as const

/**
 * Minecraft 相关图标 (来自美西螈启动器源码).
 *
 * 仅用于加载器与版本类型, 页面/导航图标请使用 UI_ICONS.
 */
export const MC_ICONS = {
  // 与美西螈 loaders/instance-icons 的贴图一一对应
  grass: '/axolotl-icons/instances/grass-block.webp',
  anvil: '/axolotl-icons/instances/anvil.png',
  cobbleStone: '/axolotl-icons/instances/stone.webp',
  commandBlock: '/axolotl-icons/instances/command-block.png',
  stone: '/axolotl-icons/instances/stone.webp',
  // 美西螈源码没有刷怪蛋贴图, 沿用启动器原有的贴图
  egg: '/icons/Egg.png',
  fabric: '/axolotl-icons/instances/Fabric.png',
  quilt: '/axolotl-icons/instances/Quilt.png',
  neoForge: '/axolotl-icons/instances/NeoForge.png',
  optiFabric: '/axolotl-icons/instances/OptiFine.webp',
  cleanroom: '/axolotl-icons/instances/Cleanroom.webp',
  liteLoader: '/axolotl-icons/instances/LiteLoader.png',
  // 美西螈没有的方块贴图, 沿用启动器原有的等风格素材
  redstoneBlock: '/icons/RedstoneBlock.png',
  redstoneLampOn: '/icons/RedstoneLampOn.png',
  redstoneLampOff: '/icons/RedstoneLampOff.png',
  goldBlock: '/icons/GoldBlock.png',
} as const

export type McIconName = keyof typeof MC_ICONS

/** 模组加载器对应的版本图标 (原版回退到草方块) */
export function loaderIcon(loader?: string | null): string {
  const ml = (loader || '').toLowerCase()
  if (ml.includes('neoforge') || ml.includes('neo-forge')) return MC_ICONS.neoForge
  if (ml.includes('optifine') || ml.includes('optifabric')) return MC_ICONS.optiFabric
  if (ml.includes('cleanroom')) return MC_ICONS.cleanroom
  if (ml.includes('liteloader') || ml.includes('lite_loader')) return MC_ICONS.liteLoader
  if (ml.includes('forge')) return MC_ICONS.anvil
  if (ml.includes('quilt')) return MC_ICONS.quilt
  if (ml.includes('fabric') || ml.includes('babric') || ml.includes('ornithe')) {
    return MC_ICONS.fabric
  }
  // 空加载器即原版; 未知加载器按美西螈源码回退到石头
  return ml ? MC_ICONS.stone : MC_ICONS.grass
}

/** 愚人节版本的 ID 关键字 (Mojang 清单里这些版本通常被标为 snapshot) */
const APRIL_FOOLS_KEYWORDS = [
  '15w14a',
  'rv-pre1',
  'shareware',
  'infinite',
  'oneblockatatime',
  'potato',
  'craftmine',
  '23w13a_or_b',
]

/** 判断是否为愚人节版本 */
export function isAprilFoolsVersion(versionId?: string | null): boolean {
  const id = (versionId || '').toLowerCase()
  return APRIL_FOOLS_KEYWORDS.some(keyword => id.includes(keyword))
}

/**
 * 下载页版本条目的图标:
 * - 正式版 → 草方块
 * - 快照版 → 命令方块
 * - 远古版 (alpha/beta/old) → 原石
 * - 愚人节版 → 刷怪蛋
 */
export function downloadVersionIcon(type?: string | null, versionId?: string | null): string {
  if (isAprilFoolsVersion(versionId)) return MC_ICONS.egg
  switch ((type || '').toLowerCase()) {
    case 'release':
      return MC_ICONS.grass
    case 'snapshot':
      return MC_ICONS.commandBlock
    case 'old_alpha':
    case 'old_beta':
    case 'alpha':
    case 'beta':
    case 'old':
      return MC_ICONS.cobbleStone
    default:
      return MC_ICONS.grass
  }
}
