<template>
  <div class="page-container">
    <div class="page-header">
      <div class="page-header-title">
        <h1 class="page-title page-title-with-icon"><i class="pi pi-question-circle"></i>帮助中心</h1>
        <p class="page-subtitle">离线知识库：启动、Java、模组、存档、联机等常见问题都能在这里找到答案</p>
      </div>
    </div>

    <div class="help-toolbar">
      <div class="help-search">
        <i class="pi pi-search"></i>
        <input
          v-model="keyword"
          type="text"
          class="help-search-input"
          placeholder="搜索问题，例如：Java 版本、内存不足、模组崩溃"
        />
        <button v-if="keyword" class="help-search-clear" title="清空" @click="keyword = ''">
          <i class="pi pi-times"></i>
        </button>
      </div>
      <div v-sliding-pill class="help-tabs">
        <button
          v-for="category in categories"
          :key="category"
          class="help-tab"
          :class="{ active: activeCategory === category }"
          @click="activeCategory = category"
        >
          {{ category }}
        </button>
      </div>
    </div>

    <div v-if="filteredArticles.length === 0" class="help-empty">
      <i class="pi pi-inbox"></i>
      <span>没有找到匹配的问题，换个关键词试试</span>
    </div>

    <div v-else class="help-list">
      <div
        v-for="article in filteredArticles"
        :key="article.id"
        class="help-card"
        :class="{ open: openId === article.id }"
      >
        <button class="help-question" @click="toggle(article.id)">
          <span class="help-category-tag">{{ article.category }}</span>
          <span class="help-question-text">{{ article.title }}</span>
          <i :class="openId === article.id ? 'pi pi-chevron-up' : 'pi pi-chevron-down'"></i>
        </button>
        <div v-if="openId === article.id" class="help-answer">
          <template v-for="(block, index) in article.blocks" :key="index">
            <p v-if="block.type === 'text'">{{ block.text }}</p>
            <ul v-else-if="block.type === 'list'">
              <li v-for="(item, itemIndex) in block.items" :key="itemIndex">{{ item }}</li>
            </ul>
            <div v-else-if="block.type === 'tip'" class="help-tip">
              <i class="pi pi-lightbulb"></i>
              <span>{{ block.text }}</span>
            </div>
            <div v-else-if="block.type === 'warn'" class="help-warn">
              <i class="pi pi-exclamation-triangle"></i>
              <span>{{ block.text }}</span>
            </div>
          </template>
        </div>
      </div>
    </div>

    <div class="help-footer">
      <p>没有找到答案？在「关于 → 反馈与建议」中描述你的问题，并附上日志文件，会更容易定位。</p>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue'

type HelpBlock =
  | { type: 'text'; text: string }
  | { type: 'list'; items: string[] }
  | { type: 'tip'; text: string }
  | { type: 'warn'; text: string }

interface HelpArticle {
  id: string
  category: string
  title: string
  blocks: HelpBlock[]
}

const categories = ['全部', '启动与 Java', '模组', '存档与备份', '账号', '联机', '其他']

const articles: HelpArticle[] = [
  {
    id: 'java-version',
    category: '启动与 Java',
    title: '启动时提示「未找到所需 Java」怎么办？',
    blocks: [
      { type: 'text', text: '启动器会按版本自动匹配 Java 版本（例如 1.17+ 需要 Java 17，1.20.5+ 需要 Java 21）。提示找不到 Java 时有两种处理方式：' },
      { type: 'list', items: [
        '让启动器自动下载：在弹窗中选择「自动下载」，会下载适配的 Temurin / Liberica 等发行版。',
        '使用系统已有 Java：选择「扫描系统 Java」，启动器会搜索常见安装目录并验证版本。',
        '也可以手动指定：在「版本 → 版本设置 → 启动设置」里填写该版本专用的 Java 路径。'
      ] },
      { type: 'tip', text: '多个版本使用不同 Java 是正常的。为每个版本单独配置 Java 比反复改全局设置更稳妥。' }
    ]
  },
  {
    id: 'java-install',
    category: '启动与 Java',
    title: '手动安装 Java 后启动器仍然找不到？',
    blocks: [
      { type: 'list', items: [
        '确认安装的是 64 位 JDK，而不是只有 JRE 或 32 位版本。',
        '确认安装目录中包含 bin/java.exe（Windows）或 bin/java（macOS/Linux）。',
        '如果装在非标准目录，请在版本设置里手动选择 java 可执行文件。',
        '系统环境变量 JAVA_HOME 不一定是启动器使用的 Java，以版本设置中的路径为准。'
      ] },
      { type: 'warn', text: '不要使用来源不明的「Java 精简版」，缺少模块会导致游戏启动后立刻崩溃。' }
    ]
  },
  {
    id: 'memory',
    category: '启动与 Java',
    title: '内存设置多少合适？',
    blocks: [
      { type: 'text', text: '内存过低会卡顿甚至崩溃，过高会让系统频繁换页。建议按版本和模组数量设置：' },
      { type: 'list', items: [
        '原版 1.20：2~4 GB 足够。',
        '轻度模组（几十个）：4~6 GB。',
        '大型整合包（200+ 模组）：6~10 GB。',
        '不要超过物理内存的一半，同时给系统和其他程序留出空间。'
      ] },
      { type: 'tip', text: '「设置 → 启动」提供自动内存配置，会根据物理内存给出建议值；版本设置里的内存会覆盖全局设置。' }
    ]
  },
  {
    id: 'launch-fail',
    category: '启动与 Java',
    title: '游戏启动失败 / 闪退，如何快速定位？',
    blocks: [
      { type: 'list', items: [
        '先看「日志」页的最新错误信息，常见原因是 Java 版本不匹配、模组冲突、依赖库下载失败。',
        '在「关于 → 工具箱」中点击「读取最新崩溃报告」，会列出 crash-reports 中最新的一份。',
        '模组崩溃优先尝试「模组 → 预设」禁用一半模组，二分排查。',
        '下载中断导致的文件缺失，可在版本设置中关闭/开启「启动前校验游戏完整性」后重试。'
      ] },
      { type: 'warn', text: '崩溃后直接删除日志会让问题难以复现。反馈前请先用「日志 → 导出」保留现场。' }
    ]
  },
  {
    id: 'download-slow',
    category: '其他',
    title: '下载游戏 / 模组很慢怎么办？',
    blocks: [
      { type: 'text', text: '启动器默认使用官方源与国内镜像组合。若速度仍然很慢：' },
      { type: 'list', items: [
        '在「设置 → 下载」中切换下载源，BMCLAPI 通常对国内网络更友好。',
        '模组下载会自动在 Modrinth 官方源与 MCIM 镜像之间回退。',
        '下载任务可以在右下角悬浮窗中查看；失败任务可以点击「前往重试」。',
        '同时下载大量文件会互相抢带宽，建议一次更新一个整合包。'
      ] }
    ]
  },
  {
    id: 'mods-install',
    category: '模组',
    title: '如何安装模组？加载器怎么选？',
    blocks: [
      { type: 'list', items: [
        '先给版本安装模组加载器：Fabric、Forge、NeoForge 或 Quilt。版本卡片上的闪电按钮可以直接安装。',
        '在「模组 → 浏览」中搜索并安装模组，启动器会自动匹配当前版本的加载器与游戏版本。',
        '手动下载的 jar 也可以放入 mods 文件夹，回到「模组」页刷新即可识别。',
        '模组、光影、资源包的要求不同，安装前务必查看模组页面的版本要求。'
      ] },
      { type: 'tip', text: '不同加载器的模组不能混用；Forge 与 NeoForge 的模组也通常不通用。' }
    ]
  },
  {
    id: 'mods-conflict',
    category: '模组',
    title: '模组冲突 / 游戏崩溃怎么排查？',
    blocks: [
      { type: 'list', items: [
        '保留最近一次崩溃的日志，搜索 "Caused by" 或 "Incompatible" 关键字。',
        '一次只新增一个模组，能快速定位问题模组。',
        '使用「模组 → 预设」保存当前可用组合，再逐个启用其余模组。',
        '检查前置模组是否齐全，例如 Fabric API、Architectury API、Kotlin 库等。',
        '检查模组是否与当前游戏版本和加载器版本匹配。'
      ] }
    ]
  },
  {
    id: 'mods-preset',
    category: '模组',
    title: '模组预设有什么用？',
    blocks: [
      { type: 'text', text: '预设会记录当前启用的模组组合（按模组 ID 记录），之后可以一键切换。' },
      { type: 'list', items: [
        '在「模组」页右上角点击「预设」，选择 + 保存当前组合。',
        '点击某个预设即可应用，未在预设中的模组会被禁用。',
        '适合区分「生存」「建筑」「测试」等不同玩法。'
      ] }
    ]
  },
  {
    id: 'isolation',
    category: '存档与备份',
    title: '版本隔离是什么？要不要开启？',
    blocks: [
      { type: 'text', text: '开启版本隔离后，该版本的存档、模组、配置会保存在独立目录，多个版本互不影响。' },
      { type: 'list', items: [
        '不同游戏版本共用模组时容易崩溃，建议为每个版本开启隔离。',
        '开启隔离后，新版本默认看不到全局 mods 中的模组，需要重新安装或复制。',
        '关闭隔离会把模组复制回全局目录，不会删除已有文件。'
      ] },
      { type: 'tip', text: '整合包建议始终开启隔离，避免不同整合包的配置互相覆盖。' }
    ]
  },
  {
    id: 'world-backup',
    category: '存档与备份',
    title: '存档自动备份怎么用？',
    blocks: [
      { type: 'list', items: [
        '「设置 → 启动」中可以开启「启动前自动备份存档」，同一实例每天最多备份一次。',
        '「模组 → 备份存档」可以随时手动备份当前世界。',
        '「备份管理」中可以把存档还原到原位置，或删除过期备份。',
        '备份文件保存在启动器数据目录下，不会上传到网络。'
      ] },
      { type: 'warn', text: '还原会覆盖当前存档。还原前建议先手动备份一次当前进度。' }
    ]
  },
  {
    id: 'version-export',
    category: '存档与备份',
    title: '如何把整个版本迁移到另一台电脑？',
    blocks: [
      { type: 'list', items: [
        '在版本卡片上点击导出按钮，会打包版本文件、模组与配置为 .ztyversion.zip。',
        '在另一台电脑的「版本」页点击「导入版本」，选择该压缩包。',
        '同名版本已存在时导入会被拒绝，请先重命名或删除旧版本。',
        '整合包仍可使用「导入整合包」将 .zip / .mrpack 安装到指定版本。'
      ] }
    ]
  },
  {
    id: 'account-ms',
    category: '账号',
    title: '微软账号登录失败怎么办？',
    blocks: [
      { type: 'list', items: [
        '确认该微软账号已拥有 Minecraft Java 版。',
        '登录页需要浏览器完成授权，若被防火墙拦截，请允许启动器访问网络。',
        '授权后若长时间无响应，关闭登录窗口后重试一次。',
        '多人共用电脑时，注意选择正确的微软账号。'
      ] },
      { type: 'tip', text: '没有正版账号也可以在「账号管理 → 购买正版」中查看官方购买步骤。' }
    ]
  },
  {
    id: 'account-offline',
    category: '账号',
    title: '离线账号和正版账号有什么区别？',
    blocks: [
      { type: 'list', items: [
        '离线账号不需要购买游戏，适合单机与局域网联机。',
        '离线账号不能进入正版服务器，皮肤需要手动设置。',
        '正版账号支持正版服务器、官方皮肤与账号安全体系。',
        '离线账号的用户名会决定离线 UUID，改名后存档可能无法识别。'
      ] }
    ]
  },
  {
    id: 'skin',
    category: '账号',
    title: '离线账号怎么换皮肤？',
    blocks: [
      { type: 'list', items: [
        '在账号卡片上点击「离线皮肤」，导入 64×64 的 PNG 皮肤文件。',
        '也可以输入正版玩家名，抓取对方的公开皮肤。',
        '启动器会为离线账号生成本地皮肤缓存，进入游戏后即可显示。'
      ] }
    ]
  },
  {
    id: 'netplay',
    category: '联机',
    title: '如何和朋友联机？',
    blocks: [
      { type: 'text', text: '联机页提供房间创建与加入功能。若对方不在同一局域网，需要端口映射或内网穿透。' },
      { type: 'list', items: [
        '先确认双方游戏版本完全一致，最好使用相同的模组组合。',
        '房主创建房间后把地址发给朋友；加入方填写地址与端口。',
        '公网联机时需要在路由器上把端口映射到房主电脑。',
        '无法直连时可以使用联机页提供的中继 / 穿透能力。'
      ] }
    ]
  },
  {
    id: 'screenshot',
    category: '其他',
    title: '截图保存在哪里？',
    blocks: [
      { type: 'list', items: [
        '游戏内按 F2 截图保存在 .minecraft/screenshots。',
        '悬浮工具箱截图保存在启动器数据目录的 screenshots 文件夹。',
        '「截图」页会同时展示这两个来源，支持预览、打开文件与删除。'
      ] }
    ]
  },
  {
    id: 'logs',
    category: '其他',
    title: '日志在哪里？怎么反馈问题？',
    blocks: [
      { type: 'list', items: [
        '「日志」页可以查看启动器日志与最新游戏日志。',
        '点击「导出」可以打包日志为 zip，便于发给他人分析。',
        '反馈时请附上问题描述、复现步骤、日志文件与截图。',
        '反馈入口在「关于 → 反馈与建议」。'
      ] }
    ]
  },
  {
    id: 'shortcuts',
    category: '其他',
    title: '有哪些键盘快捷键？',
    blocks: [
      { type: 'list', items: [
        'Ctrl + 1~9：按顺序切换导航页。',
        'Ctrl + L：打开运行日志。',
        'Ctrl + Shift + S：打开截图管理。',
        'Ctrl + Shift + T：切换明暗主题。',
        'Ctrl + /：显示快捷键帮助；Esc 关闭。'
      ] }
    ]
  }
]

const keyword = ref('')
const activeCategory = ref('全部')
const openId = ref<string | null>(articles[0]?.id ?? null)

const filteredArticles = computed(() => {
  const query = keyword.value.trim().toLowerCase()
  return articles.filter((article) => {
    const categoryMatch = activeCategory.value === '全部' || article.category === activeCategory.value
    if (!categoryMatch) return false
    if (!query) return true
    const haystack = [
      article.title,
      article.category,
      ...article.blocks.map((block) => {
        if ('items' in block) return block.items.join(' ')
        return block.text
      })
    ]
      .join(' ')
      .toLowerCase()
    return haystack.includes(query)
  })
})

function toggle(id: string) {
  openId.value = openId.value === id ? null : id
}
</script>

<style scoped>
.page-container {
  width: 100%;
}

.page-header {
  margin-bottom: 24px;
}

.page-title {
  font-size: 22px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.page-subtitle {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0;
}

/* 工具条: 搜索 + 下划线页签 */
.help-toolbar {
  display: flex;
  flex-direction: column;
  gap: 12px;
  margin-bottom: 16px;
}

.help-search {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.help-search:focus-within {
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.help-search i {
  color: var(--text-muted);
  font-size: 14px;
}

.help-search-input {
  flex: 1;
  min-width: 0;
  height: 100%;
  border: none;
  outline: none;
  background: transparent;
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
}

.help-search-input::placeholder {
  color: var(--text-muted);
}

.help-search-clear {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.help-search-clear:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.help-search-clear i {
  font-size: 12px;
  color: inherit;
}

.help-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 20px;
  border-bottom: 1px solid var(--border);
}

.help-tab {
  height: 36px;
  padding: 0 2px;
  border: none;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: color 0.15s ease, border-color 0.15s ease;
}

.help-tab:hover {
  color: var(--text-primary);
}

.help-tab.active {
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
  border-bottom-color: var(--primary);
}

/* 问答列表 */
.help-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.help-card {
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  overflow: hidden;
}

.help-question {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 14px 16px;
  border: none;
  background: transparent;
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.help-question:hover {
  background: var(--bg-secondary);
}

/* 分类标签: 只做次要文字, 不铺彩色底 */
.help-category-tag {
  flex-shrink: 0;
  font-size: 11px;
  color: var(--text-muted);
}

.help-question-text {
  flex: 1;
  min-width: 0;
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
}

.help-question i {
  font-size: 12px;
  color: var(--text-muted);
}

.help-answer {
  padding: 0 16px 16px;
  color: var(--text-secondary);
  font-size: 13px;
  line-height: 1.7;
}

.help-answer p {
  margin: 0 0 12px;
}

.help-answer p:last-child,
.help-answer ul:last-child {
  margin-bottom: 0;
}

.help-answer ul {
  margin: 0 0 12px;
  padding-left: 20px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.help-tip,
.help-warn {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px 12px;
  margin-top: 12px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  font-size: 12px;
  line-height: 1.7;
}

.help-tip i,
.help-warn i {
  font-size: 14px;
  margin-top: 2px;
  color: inherit;
}

.help-tip {
  background: color-mix(in srgb, var(--success) 8%, transparent);
  border-color: color-mix(in srgb, var(--success) 26%, transparent);
  color: var(--success-ink);
}

.help-warn {
  background: color-mix(in srgb, var(--warning) 8%, transparent);
  border-color: color-mix(in srgb, var(--warning) 30%, transparent);
  color: var(--warning-ink);
}

.help-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  padding: 64px 24px;
  color: var(--text-secondary);
  font-size: 13px;
}

.help-empty i {
  font-size: 24px;
  color: var(--text-muted);
}

.help-footer {
  margin-top: 16px;
  padding: 12px 16px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 1.7;
}

.help-footer p {
  margin: 0;
}

/* ===== 美西螈布局对齐 ===== */
.page-header {
  padding-bottom: 16px;
  margin-bottom: 20px;
  border-bottom: 1px solid var(--border);
}

.page-title {
  font-size: 24px;
  font-weight: 600;
  line-height: 1.1;
  margin: 0 0 6px;
}

.page-subtitle {
  font-size: 14px;
  line-height: 1.5;
}

.help-search {
  height: 40px;
  padding: 0 14px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  background: var(--surface-4);
}

.help-search:focus-within {
  border-color: transparent;
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--primary) 22%, transparent);
}

.help-search-input {
  font-size: 14px;
}

.help-tabs {
  display: inline-flex;
  width: fit-content;
  max-width: 100%;
  flex-wrap: nowrap;
  gap: 2px;
  padding: 4px;
  border: none;
  border-radius: 999px;
  background: var(--surface-3);
  overflow-x: auto;
}

.help-tab {
  height: 32px;
  padding: 0 16px;
  border: none;
  border-radius: 999px;
  font-size: 14px;
  font-weight: 700;
  white-space: nowrap;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.help-tab.active {
  background: var(--primary);
  color: #fff;
  border-bottom-color: transparent;
}

.help-card {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.help-question {
  padding: 16px 18px;
}

.help-question:hover {
  background: var(--surface-3);
}

.help-category-tag {
  font-size: 12px;
}
</style>
