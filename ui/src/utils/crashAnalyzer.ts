// 本地崩溃日志分析: 基于常见崩溃特征的规则库, 完全离线, 不依赖 AI.
// 每条规则包含: 标题 / 严重程度 / 原因说明 / 解决方案 / 匹配特征.

export type CrashSeverity = 'high' | 'medium' | 'low'

interface CrashRule {
  id: string
  title: string
  severity: CrashSeverity
  patterns: RegExp[]
  cause: string
  solutions: string[]
}

const SEVERITY_LABEL: Record<CrashSeverity, string> = {
  high: '高',
  medium: '中',
  low: '低',
}

const RULES: CrashRule[] = [
  {
    id: 'out-of-memory',
    title: '内存不足',
    severity: 'high',
    patterns: [/java\.lang\.OutOfMemoryError/i, /Java heap space/i, /GC overhead limit exceeded/i, /Out of memory/i],
    cause: '游戏分配到的内存被耗尽，常见于模组较多、渲染距离过大或 JVM 内存参数过小。',
    solutions: [
      '在设置 → Java 中把 JVM 内存调大（例如 4096MB 或 6144MB，不要超过物理内存的一半）',
      '关闭后台占用内存的程序，并把游戏内渲染距离调低（8~10 区块）',
      '确认使用的是 64 位 Java，32 位 Java 最多只能使用约 1.5GB 内存',
      '如果只是偶尔出现，可以尝试减少同时加载的模组数量'
    ]
  },
  {
    id: 'java-version',
    title: 'Java 版本不匹配',
    severity: 'high',
    patterns: [
      /UnsupportedClassVersionError/i,
      /class file version/i,
      /has been compiled by a more recent version of the Java Runtime/i,
      /requires Java\s*\d+/i
    ],
    cause: '模组或游戏本体由更高版本的 Java 编译，而当前启动器选择的 Java 版本过低。',
    solutions: [
      '根据日志中的 class 版本选择对应 Java：52=Java 8，55=Java 11，60=Java 16，61=Java 17，65=Java 21',
      '在设置 → Java 中手动指定正确的 Java 路径，或点击自动检测',
      'Minecraft 1.17+ 需要 Java 17，1.20.5+ 建议 Java 21',
      '确认启动器下载的 Java 与游戏版本匹配，不要混用多个 Java 版本'
    ]
  },
  {
    id: 'missing-class',
    title: '缺少类 / 缺少前置模组',
    severity: 'high',
    patterns: [
      /NoClassDefFoundError/i,
      /ClassNotFoundException/i,
      /NoSuchMethodError/i,
      /NoSuchFieldError/i,
      /IllegalAccessError/i,
      /VerifyError/i
    ],
    cause: '游戏中引用了不存在的类或方法，通常是缺少前置模组、模组版本与游戏版本不匹配，或模组之间版本冲突。',
    solutions: [
      '检查崩溃日志中提到的模组名，安装它要求的前置模组（如 Fabric API / Architectury API / Cloth Config 等）',
      '确认所有模组都适配当前 Minecraft 版本和加载器版本',
      '删除最近新加的模组，确认游戏能正常启动后再逐个加回',
      '不要混装 Forge 与 Fabric 模组，二者互不兼容'
    ]
  },
  {
    id: 'mixin',
    title: 'Mixin 注入失败 / 模组冲突',
    severity: 'high',
    patterns: [
      /Mixin apply failed/i,
      /MixinApplyError/i,
      /MixinTransformerError/i,
      /InvalidMixinException/i,
      /MixinException/i,
      /mixin.*(failed|error)/i,
      /Critical injection failure/i
    ],
    cause: '两个或多个模组同时修改了同一段游戏代码，或某个模组与当前加载器版本不兼容。',
    solutions: [
      '根据日志中的 "Mixin apply failed" 后面的模组名，定位冲突模组',
      '移除功能重复的模组（例如同时安装多个优化/界面类模组）',
      '确认模组支持当前 Forge / NeoForge / Fabric 版本',
      '更新加载器和所有模组到同一 Minecraft 版本对应的最新版本'
    ]
  },
  {
    id: 'mod-resolution',
    title: '模组依赖解析失败',
    severity: 'high',
    patterns: [
      /ModResolutionException/i,
      /Incompatible mod set/i,
      /Missing or unsupported mandatory dependencies/i,
      /requires .* which is missing/i,
      /failed to load mods/i,
      /Mod file .* is missing/i
    ],
    cause: '加载器在启动时无法满足模组声明的依赖关系，通常是缺少前置、版本区间不满足或模组文件损坏。',
    solutions: [
      '按日志提示补齐缺失的前置模组，并注意版本要求（如 "requires X >= 1.2"）',
      '检查模组是否与当前 Minecraft 版本、加载器版本匹配',
      '重新下载报错的模组文件，避免下载到损坏或不完整的 jar',
      '如果依赖要求无法满足，先移除该模组再启动'
    ]
  },
  {
    id: 'duplicate-mod',
    title: '重复模组',
    severity: 'medium',
    patterns: [/DuplicateModsFoundException/i, /duplicate mod/i, /already registered/i, /Duplicate registration/i],
    cause: 'mods 文件夹中存在同一模组的多个副本，或两个模组注册了相同的 ID。',
    solutions: [
      '打开 mods 文件夹，删除同名模组的旧版本或重复文件',
      '检查是否有 "模组本体 + 附加包" 重复安装',
      '清理后重新启动游戏'
    ]
  },
  {
    id: 'graphics-driver',
    title: '显卡驱动 / OpenGL 异常',
    severity: 'high',
    patterns: [
      /EXCEPTION_ACCESS_VIOLATION/i,
      /hs_err_pid/i,
      /GLFW error/i,
      /Pixel format not accelerated/i,
      /The driver does not appear to support OpenGL/i,
      /Failed to create window/i,
      /org\.lwjgl\./i,
      /OpenGL error/i
    ],
    cause: '显卡驱动过旧、驱动异常或显卡不支持游戏所需的 OpenGL 版本，也可能是光影/渲染模组导致。',
    solutions: [
      '到显卡官网更新显卡驱动（NVIDIA / AMD / Intel），安装后重启电脑',
      '关闭光影、着色器或渲染优化模组后再试',
      '确认显示器连接在独立显卡上，而不是主板视频接口',
      '如果是笔记本，尝试在显卡控制面板中强制使用高性能显卡运行 Java'
    ]
  },
  {
    id: 'world-corrupt',
    title: '存档 / 区块损坏',
    severity: 'medium',
    patterns: [
      /Failed to load (world|chunk)/i,
      /Chunk file at .* is missing/i,
      /Region file/i,
      /corrupt/i,
      /Level was created with a newer version/i
    ],
    cause: '存档文件损坏、区块数据不完整，或用高版本打开过低版本存档。',
    solutions: [
      '先备份 saves 文件夹，再尝试进入存档',
      '删除报错区块对应的 region 文件（会丢失该区域建筑，请先备份）',
      '不要用低版本客户端打开高版本存档',
      '如果安装了世界生成类模组，确认其版本与存档一致'
    ]
  },
  {
    id: 'registry-remap',
    title: '注册表重映射失败',
    severity: 'high',
    patterns: [/Registry remapping failed/i, /Missing registry entries/i, /Registry Object not present/i, /Remapping failed/i],
    cause: '在已有存档中添加或删除了注册物品/方块/维度的模组，导致存档注册表与当前模组列表不一致。',
    solutions: [
      '把新增/删除的模组恢复成创建存档时的组合',
      '如果必须增删模组，请新建世界测试',
      '不要在中途随意删除大型内容模组（如工业、暮色森林等）'
    ]
  },
  {
    id: 'network',
    title: '网络连接失败',
    severity: 'medium',
    patterns: [
      /UnknownHostException/i,
      /ConnectException/i,
      /SocketTimeoutException/i,
      /Connection refused/i,
      /SSLHandshakeException/i,
      /PKIX/i,
      /Failed to download/i,
      /timed out/i
    ],
    cause: '启动器或游戏无法连接认证/资源服务器，可能是网络波动、DNS 污染、代理或防火墙拦截。',
    solutions: [
      '检查网络连接，尝试切换网络或重启路由器',
      '关闭系统代理/VPN，或确认代理规则允许 Java 访问网络',
      '更换启动器下载源（设置 → 下载 → 下载源）',
      '如果是正版登录失败，确认系统时间准确，并稍后重试'
    ]
  },
  {
    id: 'auth',
    title: '登录验证失败',
    severity: 'medium',
    patterns: [
      /Failed to verify username/i,
      /Invalid session/i,
      /Authentication servers are down/i,
      /authentication.*failed/i,
      /authlib/i
    ],
    cause: '正版账号令牌失效，或 Mojang 认证服务器暂时不可用。',
    solutions: [
      '在账号管理中刷新令牌，或重新登录账号',
      '确认系统时间与网络时间同步（误差过大会导致令牌校验失败）',
      '如果使用外置登录，确认皮肤站地址与账号配置正确',
      'Mojang 认证服务故障时只能等待官方恢复'
    ]
  },
  {
    id: 'stack-overflow',
    title: '栈溢出 / 递归冲突',
    severity: 'high',
    patterns: [/StackOverflowError/i, /infinite recursion/i],
    cause: '模组之间存在循环调用，或某个模组在处理方块/实体更新时发生无限递归。',
    solutions: [
      '移除最近新增的模组，尤其是修改方块、实体、AI 的模组',
      '检查日志中递归出现的类名，定位对应模组',
      '更新模组到最新版本，部分递归问题已在后续版本修复'
    ]
  },
  {
    id: 'json-config',
    title: '配置文件 / JSON 解析失败',
    severity: 'medium',
    patterns: [/JsonParseException/i, /MalformedJsonException/i, /com\.google\.gson/i, /Unexpected token/i],
    cause: '某个模组或启动器的配置文件内容损坏，JSON 格式不合法。',
    solutions: [
      '定位日志中提到的配置文件路径，先备份后删除，让游戏重新生成',
      '常见位置：config 文件夹、options.txt、launcher_profiles.json',
      '避免在游戏运行时强制关闭，防止配置写入一半损坏'
    ]
  },
  {
    id: 'mod-version',
    title: '模组与游戏版本不匹配',
    severity: 'high',
    patterns: [
      /was designed for Minecraft/i,
      /This mod is not compatible with/i,
      /requires Minecraft/i,
      /Mod .* requires .* version/i
    ],
    cause: '模组声明的 Minecraft 版本与当前启动的版本不一致。',
    solutions: [
      '下载与当前 Minecraft 版本对应的模组文件',
      '确认加载器（Forge / NeoForge / Fabric）版本也匹配',
      '不要跨大版本混用模组（如 1.20.1 的模组放到 1.21）'
    ]
  },
  {
    id: 'optifine',
    title: 'OptiFine 兼容问题',
    severity: 'medium',
    patterns: [/OptiFine.*(incompatible|conflict|crash)/i, /optifine.*mixin/i],
    cause: 'OptiFine 与部分模组或加载器版本存在兼容冲突。',
    solutions: [
      '尝试使用与当前 Forge 版本匹配的 OptiFine 版本',
      '改用 Sodium / Embeddium 等替代优化模组',
      '移除与 OptiFine 冲突的模组（常见于光影、界面、渲染类模组）'
    ]
  }
]

interface RuleHit {
  rule: CrashRule
  evidence: string
}

function findEvidence(lines: string[], patterns: RegExp[]): string {
  for (const line of lines) {
    for (const pattern of patterns) {
      if (pattern.test(line)) {
        const text = line.trim().replace(/\s+/g, ' ')
        return text.length > 180 ? `${text.slice(0, 180)}...` : text
      }
    }
  }
  return ''
}

/** 提取日志中的 Caused by / 关键异常行, 供用户参考 */
function extractCauseLines(lines: string[]): string[] {
  const result: string[] = []
  for (const line of lines) {
    const trimmed = line.trim()
    if (!trimmed) continue
    if (/^(Caused by:|Exception in thread|java\.|net\.|org\.)/.test(trimmed) && !result.includes(trimmed)) {
      result.push(trimmed.length > 180 ? `${trimmed.slice(0, 180)}...` : trimmed)
      if (result.length >= 3) break
    }
  }
  return result
}

function detectJavaVersion(lines: string[]): string | null {
  for (const line of lines) {
    const match = line.match(/(?:Using|Java is|Java version)[^\d]{0,20}(\d+)(?:\.(\d+))?/i)
    if (match) return match[2] ? `Java ${match[1]}.${match[2]}` : `Java ${match[1]}`
    const versionMatch = line.match(/Java HotSpot\(TM\) (\d+)\.(\d+)/i)
    if (versionMatch) return `Java ${versionMatch[1]}.${versionMatch[2]}`
  }
  return null
}

export interface CrashAnalysisResult {
  matched: boolean
  hits: RuleHit[]
  causeLines: string[]
  javaVersion: string | null
  text: string
}

/**
 * 分析崩溃日志, 返回可直接展示的文本结果.
 * 完全本地执行, 不发送任何网络请求.
 */
export function analyzeCrashLog(raw: string): CrashAnalysisResult {
  const text = raw.replace(/\r\n/g, '\n')
  const lines = text.split('\n')

  const hits: RuleHit[] = []
  for (const rule of RULES) {
    const evidence = findEvidence(lines, rule.patterns)
    if (evidence) hits.push({ rule, evidence })
  }

  // 高严重度优先展示
  const severityOrder: Record<CrashSeverity, number> = { high: 0, medium: 1, low: 2 }
  hits.sort((a, b) => severityOrder[a.rule.severity] - severityOrder[b.rule.severity])

  const causeLines = extractCauseLines(lines)
  const javaVersion = detectJavaVersion(lines)

  const output: string[] = []
  output.push('崩溃分析结果（本地规则库，无需联网）')
  output.push('====================================')

  if (hits.length === 0) {
    output.push('未匹配到常见崩溃特征。')
    output.push('')
    output.push('建议按以下顺序排查:')
    output.push('1. 确认 Java 版本与 Minecraft 版本匹配（1.17+ 用 Java 17，1.20.5+ 建议 Java 21）')
    output.push('2. 移除最近新增的模组，确认能启动后再逐个加回')
    output.push('3. 检查 mods 文件夹是否有重复或版本不匹配的模组')
    output.push('4. 在设置 → Java 中适当调大内存')
    output.push('5. 更新显卡驱动后重试')
  } else {
    hits.forEach(({ rule, evidence }, index) => {
      output.push('')
      output.push(`【${index + 1}】${rule.title}（严重程度: ${SEVERITY_LABEL[rule.severity]}）`)
      output.push(`原因: ${rule.cause}`)
      if (evidence) output.push(`依据: ${evidence}`)
      output.push('解决方案:')
      rule.solutions.forEach((solution, i) => output.push(`  ${i + 1}. ${solution}`))
    })

    if (hits.length > 1) {
      output.push('')
      output.push('提示: 日志中同时出现多个问题特征，建议优先处理排在前面的高严重度问题。')
    }
  }

  if (javaVersion) {
    output.push('')
    output.push(`检测到的 Java: ${javaVersion}`)
  }

  if (causeLines.length > 0) {
    output.push('')
    output.push('日志中的关键异常:')
    causeLines.forEach((line) => output.push(`  ${line}`))
  }

  return {
    matched: hits.length > 0,
    hits,
    causeLines,
    javaVersion,
    text: output.join('\n')
  }
}

/** 供 UI 展示的规则数量说明 */
export const CRASH_RULE_COUNT = RULES.length
