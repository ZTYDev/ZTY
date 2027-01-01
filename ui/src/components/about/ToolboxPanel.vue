<template>
  <div class="toolbox-panel fade-in">
    <!-- 清单视图: 分类目录 / 分类详情 -->
    <div v-if="!activeTool" class="catalog">
      <header v-if="!props.category" class="catalog-head">
        <div class="catalog-head-left">
          <button v-if="activeCategory" class="back-btn category-back" @click="activeCategory = null">
            <i class="pi pi-arrow-left"></i>
            <span>返回分类</span>
          </button>
          <span class="catalog-kicker">{{ activeCategory || '工具目录' }}</span>
        </div>
        <span class="catalog-meta">
          {{ activeCategory ? `${currentEntries.length} 项功能` : `${totalEntries} 项 · 本地优先` }}
        </span>
      </header>

      <div class="catalog-surface" :class="{ 'is-embedded': !!props.category }">
        <template v-if="!activeCategory">
          <!-- 顶部三个小工具: 不属于任何分组 -->
          <div class="quick">
            <button
              class="quick-item"
              :style="{ '--accent': luckAccent }"
              @click="rollLuck"
            >
              <span class="well quick-well"><i class="pi pi-star-fill"></i></span>
              <span class="quick-text">
                <span class="quick-title">今日人品</span>
                <span class="quick-desc">{{ luckText }}</span>
              </span>
            </button>

            <button
              class="quick-item"
              style="--accent: #06b6d4"
              @click="optimizeMemory"
            >
              <span class="well quick-well"><img :src="UI_ICONS.memory" alt="" class="mc-icon" /></span>
              <span class="quick-text">
                <span class="quick-title">内存优化</span>
                <span class="quick-desc">{{ memText }}</span>
              </span>
              <span
                v-if="memOptimizing"
                class="quick-bar quick-bar-indeterminate"
              ></span>
            </button>

            <button
              class="quick-item prank-item"
              style="--accent: #ef4444"
              @click="openPrank"
            >
              <span class="well quick-well"><i class="pi pi-exclamation-triangle"></i></span>
              <span class="quick-text">
                <span class="quick-title">千万别点</span>
                <span class="quick-desc">真的，别点</span>
              </span>
            </button>
          </div>

          <!-- 工具分类: 像文件夹一样点开 -->
          <div class="category-grid">
            <button
              v-for="(group, groupIndex) in toolGroups"
              :key="group.title"
              class="category-card"
              :style="{ '--gi': groupIndex, '--accent': group.accent }"
              @click="openCategory(group.title)"
            >
              <span class="well category-well"><i :class="group.icon"></i></span>
              <span class="category-text">
                <span class="category-title">{{ group.title }}</span>
                <span class="category-desc">{{ group.desc }}</span>
              </span>
              <span class="category-count">{{ group.count }}</span>
              <i class="pi pi-angle-right category-arrow"></i>
            </button>
          </div>
        </template>

        <template v-else-if="currentGroup">
          <p class="category-intro">{{ currentGroup.desc }}</p>
          <div class="dock">
            <button
              v-for="entry in currentEntries"
              :key="entry.kind === 'tool' ? `tool:${entry.id}` : `page:${entry.path}`"
              class="dock-item"
              :style="{ '--accent': entry.accent }"
              @click="entry.kind === 'tool' ? enterTool(entry.id) : goPage(entry.path)"
            >
              <span class="well dock-well">
                <img v-if="entry.iconImg" :src="entry.iconImg" alt="" class="mc-icon" />
                <i v-else :class="entry.icon"></i>
              </span>
              <span class="dock-text">
                <span class="dock-title">{{ entry.title }}</span>
                <span class="dock-desc">{{ entry.desc }}</span>
              </span>
              <i class="pi pi-arrow-right dock-arrow"></i>
            </button>
          </div>
        </template>
      </div>
    </div>

    <!-- 工具详情视图: 撑满面板 -->
    <div v-else class="tool-detail">
      <button class="back-btn" @click="exitTool">
        <i class="pi pi-arrow-left"></i>
        <span>{{ activeCategory ? '返回功能列表' : '返回工具箱' }}</span>
      </button>

      <!-- AI 智能助手 -->
      <section v-if="activeTool === 'ai-assistant'" class="tool-section">
        <h2 class="section-title"><i class="pi pi-android"></i> AI 智能助手</h2>
        <p class="section-desc">AI 智能助手可以帮你完成启动器的全部操作，如下载游戏、安装模组、调整设置等。每一步都会询问你的确认，安全可控。</p>

        <div class="settings-card">
          <div class="setting-item">
            <div class="setting-info">
              <span class="setting-label">AI 服务商</span>
              <span class="setting-desc">选择要使用的 AI 服务，地址和模型会自动填好</span>
            </div>
            <select
              v-model="aiProvider"
              class="setting-input provider-select"
              @change="handleProviderChange"
            >
              <option v-for="provider in aiProviderList" :key="provider.value" :value="provider.value">
                {{ provider.label }}
              </option>
            </select>
          </div>

          <div class="setting-item">
            <div class="setting-info">
              <span class="setting-label">API Key</span>
              <span class="setting-desc">直接粘贴服务商提供的密钥，仅保存在本地</span>
            </div>
            <input
              v-model="aiAssistantConfig.apiKey"
              type="password"
              class="setting-input"
              placeholder="sk-xxxxxx"
              autocomplete="off"
            />
          </div>

          <button class="advanced-toggle" type="button" @click="showAdvancedAi = !showAdvancedAi">
            <i :class="showAdvancedAi ? 'pi pi-chevron-up' : 'pi pi-chevron-down'"></i>
            <span>更多设置</span>
          </button>

          <div v-if="showAdvancedAi" class="advanced-panel">
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">API 地址</span>
                <span class="setting-desc">OpenAI 兼容接口地址，选择服务商后自动填写</span>
              </div>
              <input
                v-model="aiAssistantConfig.apiUrl"
                type="text"
                class="setting-input"
                :placeholder="aiProviderPreset.apiUrl || 'https://api.openai.com/v1'"
              />
            </div>

            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">模型名</span>
                <span class="setting-desc">使用服务商当前可用的模型名称</span>
              </div>
              <input
                v-model="aiAssistantConfig.model"
                type="text"
                class="setting-input"
                :placeholder="aiProviderPreset.model || 'gpt-4o-mini'"
              />
            </div>

            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">完整 URL</span>
                <span class="setting-desc">开启后直接使用上面的地址，不追加 /chat/completions</span>
              </div>
              <label class="toggle-switch">
                <input v-model="aiAssistantConfig.useCompleteUrl" type="checkbox" />
                <span class="toggle-slider"></span>
              </label>
            </div>
          </div>

          <div class="config-tutorial-row">
            <a class="config-tutorial-link" @click.prevent="showAiTutorial = !showAiTutorial">
              {{ showAiTutorial ? '收起配置教程' : '配置教程' }}
            </a>
          </div>

          <div v-if="showAiTutorial" class="config-tutorial">
            <p class="config-tutorial-title">以 DeepSeek 为例</p>
            <ol class="config-tutorial-steps">
              <li>
                打开 DeepSeek 开放平台
                <a class="config-tutorial-url" @click.prevent="openExternal('https://platform.deepseek.com')">
                  https://platform.deepseek.com
                </a>
                注册并登录。
              </li>
              <li>进入「API Keys」页面，点击「创建 API Key」，复制以 <code>sk-</code> 开头的密钥。</li>
              <li>回到此处，AI 服务商选择「DeepSeek」，把密钥粘贴到 API Key 输入框。</li>
              <li>地址与模型已自动填好（https://api.deepseek.com / deepseek-chat），点击「启动 AI 助手」即可。</li>
            </ol>
            <p class="config-tutorial-note">
              其他服务：OpenAI 在 platform.openai.com 创建密钥；智谱 GLM 在 open.bigmodel.cn 创建密钥。
              所有兼容 OpenAI 格式的服务都可以在「自定义」中使用。
            </p>
          </div>

          <div class="action-row">
            <button
              class="btn-primary"
              :disabled="!aiAssistantConfig.apiKey.trim()"
              @click="startAiAssistant"
            >
              <i class="pi pi-play"></i>
              <span>启动 AI 助手</span>
            </button>
          </div>
        </div>
      </section>

      <!-- 崩溃日志分析 (本地规则库, 无需 AI) -->
      <section v-if="activeTool === 'ai-crash'" class="tool-section">
        <h2 class="section-title"><i class="pi pi-wrench"></i> 崩溃日志分析</h2>
        <p class="section-desc">
          把 crash report 或 latest.log 的内容粘贴到下方，使用本地规则库（{{ crashRuleCount }} 条常见崩溃规则）分析原因并给出解决方案。
          完全离线运行，不需要配置 AI，也不会上传日志。
        </p>

        <div class="settings-card">
          <div class="setting-item column">
            <div class="setting-info">
              <span class="setting-label">崩溃日志</span>
              <span class="setting-desc">粘贴 crash report 或最新的游戏日志输出</span>
            </div>
            <textarea
              v-model="crashLog"
              class="setting-textarea"
              rows="10"
              placeholder="粘贴崩溃日志内容"
            ></textarea>
          </div>

          <div class="action-row">
            <button
              class="btn-primary"
              :disabled="!crashLog.trim()"
              @click="analyzeCrashLocal"
            >
              <i class="pi pi-search"></i>
              <span>开始分析</span>
            </button>
            <button
              class="btn-secondary"
              :disabled="loadingLatestCrash"
              @click="loadLatestCrashReport"
            >
              <i :class="loadingLatestCrash ? 'pi pi-spin pi-spinner' : 'pi pi-history'"></i>
              <span>{{ loadingLatestCrash ? '读取中...' : '读取最新崩溃报告' }}</span>
            </button>
            <button class="btn-secondary" @click="chooseCrashFile">
              <i class="pi pi-file"></i>
              <span>选择日志文件</span>
            </button>
            <button class="btn-secondary" @click="clearCrashResult">
              <i class="pi pi-eraser"></i>
              <span>清空</span>
            </button>
          </div>
          <p v-if="crashLoadHint" class="crash-load-hint">
            <i class="pi pi-info-circle"></i>
            {{ crashLoadHint }}
          </p>
        </div>

        <!-- 分析结果 -->
        <div v-if="crashResult" class="result-card" :class="{ error: !crashResult.matched }">
          <div class="result-header">
            <i :class="crashResult.matched ? 'pi pi-check-circle' : 'pi pi-info-circle'"></i>
            <span>
              {{ crashResult.matched ? `匹配到 ${crashResult.hits.length} 个常见问题` : '未匹配到已知崩溃特征' }}
            </span>
          </div>
          <pre class="result-content">{{ crashResult.text }}</pre>
        </div>
      </section>

      <!-- 背景音乐播放器 -->
      <section v-if="activeTool === 'music'" class="tool-section">
        <h2 class="section-title"><i class="pi pi-volume-up"></i> 背景音乐播放器</h2>
        <p class="section-desc">
          播放启动器 ZTY/music 文件夹中的 MP3。播放器开启后会一直运行, 切换页面不会关闭, 只有手动点击「关闭播放器」才会停止。
        </p>

        <div class="music-convert-row">
          <i class="pi pi-external-link"></i>
          <span>播放器仅支持 MP3，需要转换格式？</span>
          <a class="music-convert-link" @click.prevent="openExternal('https://localaudioconvert.com/')">
            打开 localaudioconvert.com
          </a>
        </div>

        <div v-if="!musicEnabled" class="music-enable-area">
          <div class="music-enable-box">
            <button class="btn-primary" @click="music.enable()">
              <i class="pi pi-play"></i>
              <span>开启背景音乐播放器</span>
            </button>
            <span class="music-hint">开启后才会创建 music 文件夹 (默认不创建)</span>
          </div>
          <div v-if="musicError" class="music-error">
            <i class="pi pi-exclamation-circle"></i>
            <span>{{ musicError }}</span>
          </div>
        </div>

        <div v-else class="settings-card">
          <!-- 音乐文件夹 -->
          <div class="setting-item">
            <div class="setting-info">
              <span class="setting-label">音乐文件夹</span>
              <span class="setting-desc music-path">{{ musicDir || 'ZTY/music' }}</span>
            </div>
            <div class="action-row">
              <button class="btn-secondary" @click="music.openFolder()">
                <i class="pi pi-folder-open"></i>
                <span>打开文件夹</span>
              </button>
              <button class="btn-primary" @click="uploadMusic">
                <i class="pi pi-upload"></i>
                <span>上传 MP3</span>
              </button>
              <button class="btn-danger" @click="music.close()">
                <i class="pi pi-power-off"></i>
                <span>关闭播放器</span>
              </button>
            </div>
          </div>

          <!-- 播放模式 -->
          <div class="setting-item">
            <div class="setting-info">
              <span class="setting-label">播放模式</span>
              <span class="setting-desc">随机播放 / 单曲循环 / 按列表顺序播放</span>
            </div>
            <div class="mode-group">
              <button
                v-for="item in musicModes"
                :key="item.id"
                class="mode-btn"
                :class="{ active: musicMode === item.id }"
                @click="music.setMode(item.id)"
              >
                <i :class="item.icon"></i>
                <span>{{ item.label }}</span>
              </button>
            </div>
          </div>

          <!-- 启动时自动播放 -->
          <div class="setting-item">
            <div class="setting-info">
              <span class="setting-label">启动时自动播放</span>
              <span class="setting-desc">开启后启动器启动时自动继续播放, 关闭则需手动点击播放</span>
            </div>
            <label class="toggle-switch">
              <input :checked="musicAutoPlay" type="checkbox" @change="onMusicAutoPlayChange" />
              <span class="toggle-slider"></span>
            </label>
          </div>

          <!-- 音量 -->
          <div class="setting-item">
            <div class="setting-info">
              <span class="setting-label">音量</span>
              <span class="setting-desc">{{ musicVolumePercent }}%</span>
            </div>
            <input
              class="volume-range"
              type="range"
              min="0"
              max="100"
              step="1"
              :value="musicVolumePercent"
              @input="onVolumeInput"
            />
          </div>

          <!-- 正在播放 -->
          <div class="now-playing">
            <div class="now-playing-info">
              <span class="now-playing-label">正在播放</span>
              <span class="now-playing-title">{{ musicCurrentTrack?.name || (musicTracks.length ? '未选择音乐' : '音乐文件夹为空') }}</span>
            </div>
            <div class="now-playing-controls">
              <button class="control-btn" title="上一首" @click="music.playPrev()">
                <i class="pi pi-step-backward"></i>
              </button>
              <button
                class="control-btn primary"
                :title="musicPlaying ? '暂停' : '播放'"
                @click="music.togglePlay()"
              >
                <i :class="musicLoading ? 'pi pi-spin pi-spinner' : musicPlaying ? 'pi pi-pause' : 'pi pi-play'"></i>
              </button>
              <button class="control-btn" title="下一首" @click="music.playNext()">
                <i class="pi pi-step-forward"></i>
              </button>
            </div>
          </div>

          <div v-if="musicError" class="music-error">
            <i class="pi pi-exclamation-circle"></i>
            <span>{{ musicError }}</span>
          </div>

          <!-- 音乐列表 -->
          <div v-if="musicTracks.length" class="track-list">
            <div
              v-for="(track, index) in musicTracks"
              :key="track.path"
              class="track-item"
              :class="{ active: index === musicCurrentIndex }"
              @click="music.playIndex(index)"
            >
              <i
                class="pi track-icon"
                :class="index === musicCurrentIndex && musicPlaying ? 'pi-volume-up' : 'pi-play-circle'"
              ></i>
              <span class="track-name">{{ track.name }}</span>
              <span class="track-size">{{ formatTrackSize(track.size) }}</span>
              <button class="track-delete" title="删除此音乐" @click.stop="music.removeTrack(track.path)">
                <i class="pi pi-trash"></i>
              </button>
            </div>
          </div>
          <p v-else class="music-empty">
            music 文件夹中还没有 MP3, 可以点击「上传 MP3」或手动放入文件后刷新列表。
          </p>

          <div class="action-row">
            <button class="btn-secondary" @click="music.refreshTracks()">
              <i class="pi pi-refresh"></i>
              <span>刷新列表</span>
            </button>
          </div>
        </div>
      </section>

      <!-- 开服务器 -->
      <ServerHostPanel v-if="activeTool === 'server-host'" />

      <!-- 网络映射 -->
      <FrpPanel v-if="activeTool === 'frp'" />

      <!-- MCP 服务器 -->
      <McpPanel v-if="activeTool === 'mcp'" />
    </div>

    <!-- 「千万别点」彩蛋 -->
    <div v-if="prankOpen" class="prank-overlay" @click.self="closePrank">
      <div class="prank-card">
        <i class="pi pi-exclamation-triangle prank-icon"></i>
        <p class="prank-text">{{ prankMessage }}</p>
        <button class="prank-btn" @click="closePrank">我错了，下次不敢了</button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, reactive, ref, watch, onMounted, onUnmounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import ServerHostPanel from '@/components/tools/ServerHostPanel.vue'
import FrpPanel from '@/components/tools/FrpPanel.vue'
import McpPanel from '@/components/tools/McpPanel.vue'
import { openFileDialog, readTextFile, readLatestCrashReport, optimizeMemory as requestMemoryOptimize } from '@/api'
import { openInternalBrowser } from '@/api/browser'
import { useAiAssistant } from '@/composables/useAiAssistant'
import { useMusicPlayer, type MusicPlayMode } from '@/composables/useMusicPlayer'
import { analyzeCrashLog, CRASH_RULE_COUNT, type CrashAnalysisResult } from '@/utils/crashAnalyzer'
import { MC_ICONS, UI_ICONS } from '@/utils/mcIcons'
import { TOOLBOX_CATEGORIES } from '@/utils/toolboxCategories'

const ASSISTANT_STORAGE_KEY = 'zty-ai-assistant-config'

const { openAiPanel } = useAiAssistant()

const router = useRouter()
const route = useRoute()

const props = defineProps<{
  /** 竖向导航「更多」树里选中的分类 id; 为空时显示分类目录 */
  category?: string | null
  /** 直接打开的工具 id */
  tool?: string | null
}>()

// 工具卡片配置
type ToolId = 'ai-crash' | 'ai-assistant' | 'music' | 'mcp' | 'server-host' | 'frp' | ''
const activeTool = ref<ToolId>((props.tool as ToolId) || '')

function categoryTitle(id?: string | null) {
  return TOOLBOX_CATEGORIES.find((item) => item.id === id)?.label ?? null
}

// 当前打开的工具分类 (为 null 时显示分类目录)
const activeCategory = ref<string | null>(categoryTitle(props.category))

watch(
  () => [props.category, props.tool],
  ([id, tool]) => {
    activeCategory.value = categoryTitle(id)
    activeTool.value = (tool as ToolId) || ''
  }
)

const tools = [
  {
    id: 'ai-assistant' as const,
    title: 'AI 智能助手',
    desc: '对话式 AI 助手，可操作启动器全部功能',
    icon: '',
    iconImg: UI_ICONS.bot,
    accent: '#3b82f6'
  },
  {
    id: 'ai-crash' as const,
    title: '崩溃日志分析',
    desc: '本地规则库分析常见崩溃，无需 AI 和联网',
    icon: '',
    iconImg: UI_ICONS.wrench,
    accent: '#6366f1'
  },
  {
    id: 'music' as const,
    title: '背景音乐播放器',
    desc: '播放 ZTY/music 中的 MP3, 支持随机 / 循环 / 列表',
    icon: '',
    iconImg: UI_ICONS.audio,
    accent: '#ec4899'
  },
  {
    id: 'mcp' as const,
    title: 'MCP 服务器',
    desc: '让本机或局域网 AI 客户端调用启动器全部功能',
    icon: '',
    iconImg: UI_ICONS.plug,
    accent: '#0ea5e9'
  }
]

// 服务器与联机工具
const serverTools = [
  {
    id: 'server-host' as const,
    title: '开服务器',
    desc: '下载服务端核心，启动 / 停止并查看控制台',
    icon: '',
    iconImg: MC_ICONS.redstoneLampOn,
    accent: '#22c55e'
  },
  {
    id: 'frp' as const,
    title: '网络映射',
    desc: 'FRP 内网穿透，免平台登录即可映射端口',
    icon: '',
    iconImg: UI_ICONS.globe,
    accent: '#0ea5e9'
  }
]

// 页面入口: 从标题栏下沉到工具箱
const pages = [
  { path: '/versions', title: '版本管理', desc: '安装、导入与维护游戏版本', icon: '', iconImg: MC_ICONS.anvil, accent: '#3b82f6' },
  { path: '/accounts', title: '账号管理', desc: '离线账号与微软账号登录切换', icon: '', iconImg: UI_ICONS.skins, accent: '#0ea5e9' },
  { path: '/mods', title: '模组管理', desc: '搜索、安装与整理模组和整合包', icon: '', iconImg: MC_ICONS.redstoneBlock, accent: '#f59e0b' },
  { path: '/packs', title: '光影管理', desc: '管理光影包并一键应用到版本', icon: '', iconImg: MC_ICONS.optiFabric, accent: '#fbbf24' },
  { path: '/blueprint', title: '3D 蓝图预览', desc: '在启动器内查看 litematic / schem 投影', icon: '', iconImg: '/axolotl-file-icons/litematic.svg', accent: '#f97316' },
  { path: '/servers', title: '服务器', desc: '保存常用服务器并快速加入', icon: '', iconImg: MC_ICONS.redstoneLampOff, accent: '#10b981' },
  { path: '/screenshots', title: '截图管理', desc: '浏览与管理游戏内截图', icon: '', iconImg: UI_ICONS.screenshots, accent: '#8b5cf6' },
  { path: '/logs', title: '运行日志', desc: '查看启动器与游戏运行日志', icon: '', iconImg: MC_ICONS.commandBlock, accent: '#64748b' },
  { path: '/wiki', title: 'Wiki 浏览器', desc: '启动器内浏览我的世界 Wiki', icon: '', iconImg: UI_ICONS.book, accent: '#14b8a6' },
  { path: '/help', title: '帮助文档', desc: '常见问题与使用说明', icon: '', iconImg: UI_ICONS.help, accent: '#3b82f6' },
  { path: '/echo', title: '回声洞', desc: '分享与浏览玩家的留言与截图', icon: '', iconImg: UI_ICONS.messages, accent: '#ec4899' }
]

const pageByPath = (path: string) => pages.find((page) => page.path === path)!

// 工具箱分组: 6 个分类 -> 功能 (与竖向导航「更多」下拉一致)
const toolGroups = [
  {
    id: 'smart',
    title: '智能工具',
    desc: '本地与 AI 辅助能力',
    icon: 'pi pi-sparkles',
    accent: '#3b82f6',
    tools,
    pages: [] as typeof pages
  },
  {
    id: 'server',
    title: '服务器与联机',
    desc: '开服、端口映射与联机穿透',
    icon: 'pi pi-server',
    accent: '#22c55e',
    tools: serverTools,
    pages: [pageByPath('/servers')] as typeof pages
  },
  {
    id: 'account',
    title: '账号与版本',
    desc: '账号登录与版本管理',
    icon: 'pi pi-ax-library',
    accent: '#0ea5e9',
    tools: [] as typeof tools,
    pages: [pageByPath('/accounts'), pageByPath('/versions')] as typeof pages
  },
  {
    id: 'content',
    title: '模组与光影',
    desc: '模组、整合包与光影',
    icon: 'pi pi-ax-blocks',
    accent: '#f59e0b',
    tools: [] as typeof tools,
    pages: [pageByPath('/mods'), pageByPath('/packs'), pageByPath('/blueprint')] as typeof pages
  },
  {
    id: 'diagnose',
    title: '记录与诊断',
    desc: '截图、日志与崩溃排查',
    icon: 'pi pi-ax-lab',
    accent: '#8b5cf6',
    tools: [] as typeof tools,
    pages: [pageByPath('/screenshots'), pageByPath('/logs')] as typeof pages
  },
  {
    id: 'community',
    title: '社区与帮助',
    desc: 'Wiki、帮助文档与玩家社区',
    icon: 'pi pi-comments',
    accent: '#ec4899',
    tools: [] as typeof tools,
    pages: [pageByPath('/wiki'), pageByPath('/help'), pageByPath('/echo')] as typeof pages
  }
].map((group) => ({
  ...group,
  count: String(group.tools.length + group.pages.length).padStart(2, '0')
}))

type ToolEntry = (typeof tools)[number] | (typeof serverTools)[number]
type PageEntry = (typeof pages)[number]
type CategoryEntry =
  | (ToolEntry & { kind: 'tool' })
  | (PageEntry & { kind: 'page' })

const totalEntries = tools.length + serverTools.length + pages.length

const currentGroup = computed(
  () => toolGroups.find((group) => group.title === activeCategory.value) ?? null
)

const currentEntries = computed<CategoryEntry[]>(() => {
  const group = currentGroup.value
  if (!group) return []
  return [
    ...group.tools.map((tool) => ({ kind: 'tool' as const, ...tool })),
    ...group.pages.map((page) => ({ kind: 'page' as const, ...page }))
  ]
})

function openCategory(title: string) {
  activeTool.value = ''
  activeCategory.value = title
  syncQuery('')
}

// ===== 顶部小工具: 今日人品 / 内存优化 / 千万别点 =====
const LUCK_STORAGE_KEY = 'zty-toolbox-daily-luck'

/** 今日人品 0~100, 一天只能测一次 */
const luckValue = ref<number | null>(null)
const luckRolling = ref(false)
let luckTimer: ReturnType<typeof setInterval> | null = null

function todayKey() {
  const d = new Date()
  return `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`
}

function luckTier(value: number) {
  if (value < 20) return '大凶'
  if (value < 40) return '凶'
  if (value < 60) return '平'
  if (value < 80) return '吉'
  if (value < 95) return '大吉'
  return '欧皇'
}

const luckAccent = computed(() => {
  const value = luckValue.value
  if (value === null) return '#f59e0b'
  if (value < 20) return '#ef4444'
  if (value < 40) return '#f97316'
  if (value < 60) return '#94a3b8'
  if (value < 80) return '#10b981'
  if (value < 95) return '#f59e0b'
  return '#ec4899'
})

const luckText = computed(() => {
  if (luckRolling.value) return `测算中… ${luckValue.value ?? 0}`
  if (luckValue.value === null) return '点一下，测今日运势'
  return `今日人品 ${luckValue.value} · ${luckTier(luckValue.value)}`
})

function rollLuck() {
  if (luckRolling.value || luckValue.value !== null) return
  luckRolling.value = true
  let elapsed = 0
  luckTimer = setInterval(() => {
    elapsed += 80
    luckValue.value = Math.floor(Math.random() * 101)
    if (elapsed < 800) return
    if (luckTimer) {
      clearInterval(luckTimer)
      luckTimer = null
    }
    const final = Math.floor(Math.random() * 101)
    luckValue.value = final
    luckRolling.value = false
    try {
      localStorage.setItem(LUCK_STORAGE_KEY, JSON.stringify({ date: todayKey(), value: final }))
    } catch (e) {
      console.warn('保存今日人品失败:', e)
    }
  }, 80)
}

/** 内存优化: 调用后端真实收缩工作集, 展示实测释放量与前后占用 */
const memOptimizing = ref(false)
const memFreed = ref(0)
const memDetail = ref('')
let memResetTimer: ReturnType<typeof setTimeout> | null = null

const memText = computed(() => {
  if (memOptimizing.value) return '正在释放…'
  if (memDetail.value) return memDetail.value
  if (memFreed.value) return `已释放 ${memFreed.value} MB`
  return '点击释放运行内存'
})

async function optimizeMemory() {
  if (memOptimizing.value) return
  if (memResetTimer) {
    clearTimeout(memResetTimer)
    memResetTimer = null
  }
  memOptimizing.value = true
  memFreed.value = 0
  memDetail.value = ''
  try {
    const result = await requestMemoryOptimize()
    console.info('[memory] 优化结果:', result)
    memFreed.value = result.freed_mb
    // 始终展示实测的前后占用, 方便在任务管理器中核对
    memDetail.value = `已释放 ${result.freed_mb} MB · ${result.before_mb} → ${result.after_mb} MB · ${result.optimized_processes} 个进程`
  } catch (e) {
    console.warn('内存优化失败:', e)
    memDetail.value = `优化失败：${(e as Error)?.message || e}`
  } finally {
    memOptimizing.value = false
    memResetTimer = setTimeout(() => {
      memFreed.value = 0
      memDetail.value = ''
      memResetTimer = null
    }, 15000)
  }
}

/** 千万别点: 无害小彩蛋, 只说几句废话 */
const prankOpen = ref(false)
const prankCount = ref(0)
const PRANK_MESSAGES = [
  '按钮上写着「千万别点」，你还是点了。',
  '又点一次…你是真的很好奇。',
  '第三次了。我已经放弃劝你了。',
  '好吧，你赢了。这个按钮其实什么都不会做。'
]

const prankMessage = computed(() => {
  const index = Math.max(0, Math.min(prankCount.value - 1, PRANK_MESSAGES.length - 1))
  return PRANK_MESSAGES[index] ?? ''
})

function openPrank() {
  prankCount.value += 1
  prankOpen.value = true
}

function closePrank() {
  prankOpen.value = false
}

function resetToolbox() {
  activeTool.value = ''
  activeCategory.value = null
  if (route.path !== '/toolbox') return
  if (!route.query.cat && !route.query.tool) return
  const query = { ...route.query } as Record<string, string | string[] | null | undefined>
  query.cat = undefined
  query.tool = undefined
  void router.replace({ path: '/toolbox', query })
}

onMounted(() => {
  // 已在工具箱页时再次点击左侧「工具箱」标签, 回到分类目录
  window.addEventListener('zty-toolbox-reset', resetToolbox)
  try {
    const saved = localStorage.getItem(LUCK_STORAGE_KEY)
    if (!saved) return
    const data = JSON.parse(saved)
    if (data && data.date === todayKey() && typeof data.value === 'number') {
      luckValue.value = data.value
    }
  } catch (e) {
    console.warn('恢复今日人品失败:', e)
  }
})

onUnmounted(() => {
  window.removeEventListener('zty-toolbox-reset', resetToolbox)
  if (luckTimer) clearInterval(luckTimer)
  if (memResetTimer) clearTimeout(memResetTimer)
})

function categoryIdOf(title: string | null): string {
  const found = TOOLBOX_CATEGORIES.find((item) => item.label === title)
  return found?.id ?? (String(props.category || '') || TOOLBOX_CATEGORIES[0].id)
}

/** 页面模式下让地址栏跟上当前分类/工具, 避免「更多」浮层高亮与页面实际内容不一致 */
function syncQuery(tool: ToolId) {
  if (route.path !== '/toolbox') return
  const cat = categoryIdOf(activeCategory.value)
  const sameCat = String(route.query.cat || '') === cat
  const sameTool = String(route.query.tool || '') === (tool || '')
  if (sameCat && sameTool) return
  const query = { ...route.query } as Record<string, string | string[] | null | undefined>
  query.cat = cat
  query.tool = tool || undefined
  void router.replace({ path: '/toolbox', query })
}

function goPage(path: string) {
  void router.push(path)
}

function enterTool(id: ToolId) {
  activeTool.value = id
  syncQuery(id)
  if (id === 'music' && musicEnabled.value) {
    void music.refreshTracks()
  }
}

function exitTool() {
  activeTool.value = ''
  syncQuery('')
}

/**
 * 供父组件调用: 在详情页重复点击「工具箱」标签时, 直接回到分类目录
 */
defineExpose({ exitTool, resetToolbox })

// 背景音乐播放器 (全局单例, 跨页面持续播放)
const music = useMusicPlayer()
const {
  enabled: musicEnabled,
  mode: musicMode,
  volume: musicVolume,
  autoPlay: musicAutoPlay,
  tracks: musicTracks,
  currentIndex: musicCurrentIndex,
  playing: musicPlaying,
  loading: musicLoading,
  errorMessage: musicError,
  musicDir,
  currentTrack: musicCurrentTrack
} = music

const musicModes: { id: MusicPlayMode; label: string; icon: string }[] = [
  { id: 'random', label: '随机播放', icon: 'pi pi-shuffle' },
  { id: 'loop', label: '循环播放', icon: 'pi pi-replay' },
  { id: 'list', label: '列表播放', icon: 'pi pi-list' }
]

const musicVolumePercent = computed(() => Math.round(musicVolume.value * 100))

function onVolumeInput(event: Event) {
  const value = Number((event.target as HTMLInputElement).value)
  music.setVolume(value / 100)
}

function onMusicAutoPlayChange(event: Event) {
  music.setAutoPlay((event.target as HTMLInputElement).checked)
}

async function uploadMusic() {
  const file = await openFileDialog('选择 MP3 音频', 'mp3')
  if (!file) return
  await music.importTrack(file)
}

function formatTrackSize(size: number): string {
  if (size < 1024) return `${size} B`
  if (size < 1024 * 1024) return `${(size / 1024).toFixed(1)} KB`
  return `${(size / (1024 * 1024)).toFixed(1)} MB`
}

// ===== AI 智能助手配置 =====
type AiProvider = 'openai' | 'deepseek' | 'zhipu' | 'custom'

const AI_PROVIDERS: Record<AiProvider, { label: string; apiUrl: string; model: string }> = {
  openai: { label: 'OpenAI 官方', apiUrl: 'https://api.openai.com/v1', model: 'gpt-4o-mini' },
  deepseek: { label: 'DeepSeek', apiUrl: 'https://api.deepseek.com', model: 'deepseek-chat' },
  zhipu: { label: '智谱 GLM', apiUrl: 'https://open.bigmodel.cn/api/paas/v4', model: 'glm-4-flash' },
  custom: { label: '自定义（OpenAI 兼容）', apiUrl: '', model: '' }
}

const aiProviderList = (Object.keys(AI_PROVIDERS) as AiProvider[]).map((value) => ({
  value,
  label: AI_PROVIDERS[value].label
}))

const aiProvider = ref<AiProvider>('openai')
const aiProviderPreset = computed(() => AI_PROVIDERS[aiProvider.value])
const showAdvancedAi = ref(false)
const showAiTutorial = ref(false)

const aiAssistantConfig = reactive({
  apiUrl: AI_PROVIDERS.openai.apiUrl,
  apiKey: '',
  model: AI_PROVIDERS.openai.model,
  useCompleteUrl: false
})

function inferProvider(apiUrl: string): AiProvider {
  const url = apiUrl.toLowerCase()
  if (url.includes('api.openai.com')) return 'openai'
  if (url.includes('deepseek')) return 'deepseek'
  if (url.includes('bigmodel.cn')) return 'zhipu'
  return 'custom'
}

function handleProviderChange() {
  const preset = AI_PROVIDERS[aiProvider.value]
  if (aiProvider.value !== 'custom') {
    aiAssistantConfig.apiUrl = preset.apiUrl
    aiAssistantConfig.model = preset.model
  }
  saveAiAssistantConfig()
}

function saveAiAssistantConfig() {
  try {
    localStorage.setItem(ASSISTANT_STORAGE_KEY, JSON.stringify({
      provider: aiProvider.value,
      apiUrl: aiAssistantConfig.apiUrl,
      apiKey: aiAssistantConfig.apiKey,
      model: aiAssistantConfig.model,
      useCompleteUrl: aiAssistantConfig.useCompleteUrl
    }))
  } catch (e) {
    console.warn('保存 AI 助手配置失败:', e)
  }
}

function startAiAssistant() {
  saveAiAssistantConfig()
  openAiPanel()
}

async function openExternal(url: string) {
  // 需要浏览器的功能统一走启动器内置浏览器 (独立窗口), 失败时自动回退系统浏览器
  await openInternalBrowser(url)
}

onMounted(() => {
  // 从 localStorage 恢复 AI 助手配置
  try {
    const saved = localStorage.getItem(ASSISTANT_STORAGE_KEY)
    if (saved) {
      const data = JSON.parse(saved)
      aiAssistantConfig.apiUrl = data.apiUrl || aiAssistantConfig.apiUrl
      aiAssistantConfig.apiKey = data.apiKey || ''
      aiAssistantConfig.model = data.model || aiAssistantConfig.model
      if (typeof data.useCompleteUrl === 'boolean') {
        aiAssistantConfig.useCompleteUrl = data.useCompleteUrl
      }
      const provider =
        data.provider === 'openai' || data.provider === 'deepseek' || data.provider === 'zhipu' || data.provider === 'custom'
          ? (data.provider as AiProvider)
          : inferProvider(aiAssistantConfig.apiUrl)
      aiProvider.value = provider
    }
  } catch (e) {
    console.warn('恢复 AI 助手配置失败:', e)
  }
})

// ===== 崩溃日志分析 (本地规则库) =====
const crashRuleCount = CRASH_RULE_COUNT
const crashLog = ref('')
const crashResult = ref<CrashAnalysisResult | null>(null)
const loadingLatestCrash = ref(false)
const crashLoadHint = ref('')

function analyzeCrashLocal() {
  const log = crashLog.value.trim()
  if (!log) return
  crashResult.value = analyzeCrashLog(log)
}

/** 一键读取最近一次崩溃报告 (找不到时回退 latest.log) */
async function loadLatestCrashReport() {
  if (loadingLatestCrash.value) return
  loadingLatestCrash.value = true
  crashLoadHint.value = ''
  try {
    const report = await readLatestCrashReport()
    if (!report.found) {
      crashLoadHint.value = '未找到崩溃报告，也没有 logs/latest.log。可以先运行一次游戏，或手动选择日志文件。'
      return
    }
    crashLog.value = report.content
    crashResult.value = analyzeCrashLog(report.content)
    const sourceLabel = report.source === 'crash-report' ? '崩溃报告' : 'latest.log'
    crashLoadHint.value = `已读取${sourceLabel}: ${report.path || ''}`
  } catch (e) {
    crashLoadHint.value = '读取崩溃报告失败: ' + (e as Error).message
  } finally {
    loadingLatestCrash.value = false
  }
}

/** 手动选择日志文件并读取 */
async function chooseCrashFile() {
  try {
    const path = await openFileDialog('选择崩溃报告或日志文件', 'txt,log,json,crash')
    if (!path) return
    const content = await readTextFile(path)
    crashLog.value = content
    crashResult.value = analyzeCrashLog(content)
    crashLoadHint.value = `已读取: ${path}`
  } catch (e) {
    crashLoadHint.value = '读取文件失败: ' + (e as Error).message
  }
}

function clearCrashResult() {
  crashLog.value = ''
  crashResult.value = null
  crashLoadHint.value = ''
}
</script>

<style scoped>
.toolbox-panel {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

/* ============ 清单视图 (能力目录) ============ */
.catalog {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.catalog-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 16px;
}

.catalog-kicker {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
}

.catalog-meta {
  font-size: 12px;
  color: var(--text-muted);
}

.catalog-head-left {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.category-back {
  flex-shrink: 0;
}

.catalog-surface {
  padding: 20px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}

/* 从「更多」进入单个分类时, 功能直接铺在页面内容区, 不再套目录外框 */
.catalog-surface.is-embedded {
  padding: 0;
  background: transparent;
  border: none;
  border-radius: 0;
}

/* 分类目录: 文件夹式卡片 */
.category-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(250px, 1fr));
  gap: 10px;
  margin-top: 18px;
  padding-top: 18px;
  border-top: 1px solid var(--border);
}

.category-card {
  position: relative;
  display: flex;
  align-items: center;
  gap: 12px;
  min-height: 88px;
  padding: 14px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition:
    transform 0.18s ease,
    border-color 0.18s ease,
    background-color 0.18s ease,
    box-shadow 0.18s ease;
}

.category-card:hover,
.category-card:focus-visible {
  outline: none;
  transform: translateY(-2px);
  border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  background: var(--bg-secondary);
  box-shadow: var(--shadow);
}

.category-card .category-well {
  width: 46px;
  height: 46px;
  border-radius: var(--radius-md);
  color: var(--accent);
  background: color-mix(in srgb, var(--accent) 15%, var(--bg-primary));
}

.category-card .category-well i {
  color: var(--accent);
  font-size: 18px;
}

.category-text {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.category-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
}

.category-desc {
  font-size: 12px;
  line-height: 1.45;
  color: var(--text-muted);
}

.category-count {
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-muted);
}

.category-arrow {
  flex-shrink: 0;
  font-size: 13px;
  color: var(--text-muted);
  transition: transform 0.18s ease, color 0.18s ease;
}

.category-card:hover .category-arrow {
  transform: translateX(3px);
  color: var(--primary);
}

.category-intro {
  margin: 0 0 4px;
  font-size: 12px;
  color: var(--text-muted);
}

/* 顶部小工具栏 */
.quick {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
}

.quick + .group {
  margin-top: 20px;
  padding-top: 20px;
  border-top: 1px solid var(--border);
}

.quick-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 64px;
  padding: 10px 12px;
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.quick-item:hover {
  background: var(--bg-secondary);
  border-color: color-mix(in srgb, var(--text-muted) 40%, transparent);
}

.quick-item:focus-visible {
  outline: none;
  border-color: var(--primary);
}

.quick-well {
  width: 32px;
  height: 32px;
}

.quick-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.quick-title {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.quick-desc {
  overflow: hidden;
  font-size: 11px;
  color: var(--text-muted);
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 内存优化进度条: 不确定进度动画, 不伪造百分比 */
.quick-bar {
  position: absolute;
  left: 0;
  bottom: 0;
  height: 2px;
  background: var(--primary);
  transition: width 0.15s ease;
}

.quick-bar-indeterminate {
  width: 35%;
  animation: quick-bar-slide 0.9s ease-in-out infinite;
}

@keyframes quick-bar-slide {
  0% {
    transform: translateX(-100%);
  }
  100% {
    transform: translateX(320%);
  }
}

/* 「千万别点」弹层 */
.prank-overlay {
  position: fixed;
  inset: 0;
  z-index: 9999;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background: rgba(15, 23, 42, 0.5);
}

.prank-card {
  width: min(340px, 100%);
  padding: 24px 20px 20px;
  text-align: center;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  box-shadow: var(--shadow-lg);
}

.prank-icon {
  font-size: 24px;
  color: var(--warning-ink);
}

.prank-text {
  margin: 12px 0 16px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-primary);
}

.prank-btn {
  width: 100%;
  height: 36px;
  padding: 0 16px;
  border: none;
  border-radius: var(--ctl-radius);
  background: var(--primary-dark);
  color: #fff;
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.prank-btn:hover {
  background: #1d4ed8;
}

.group {
  display: flex;
  flex-direction: column;
}

.group + .group {
  margin-top: 20px;
  padding-top: 20px;
  border-top: 1px solid var(--border);
}

.group-head {
  display: flex;
  align-items: center;
  gap: 8px;
}

.group-title {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
}

.group-rule {
  flex: 1;
  height: 1px;
  background: var(--border);
}

.group-count {
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.group-desc {
  margin: 4px 0 0;
  font-size: 12px;
  color: var(--text-muted);
}

/* 图标块: 扁平单色, 颜色随文字角色 */
.well {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  border-radius: var(--ctl-radius);
  background: var(--bg-tertiary);
  color: var(--text-muted);
}

.well i {
  font-size: 16px;
  color: inherit;
}

/* 工具箱中的 Minecraft 像素图标 */
.well .mc-icon {
  width: 20px;
  height: 20px;
}

.section-title .mc-icon {
  width: 18px;
  height: 18px;
}

.dock-well,
.grid-well {
  width: 32px;
  height: 32px;
}

/* 功能卡片: 同一尺寸的网格 */
.dock,
.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(232px, 1fr));
  gap: 8px;
  margin-top: 12px;
}

.dock-item,
.grid-item {
  display: flex;
  align-items: center;
  gap: 12px;
  min-height: 72px;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.dock-item:hover,
.dock-item:focus-visible,
.grid-item:hover,
.grid-item:focus-visible {
  outline: none;
  background: var(--bg-secondary);
  border-color: color-mix(in srgb, var(--text-muted) 40%, transparent);
}

.dock-item:hover .well,
.grid-item:hover .well {
  color: var(--text-primary);
}

.dock-text,
.grid-text {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.dock-title,
.grid-title {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.dock-desc,
.grid-desc {
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  font-size: 11px;
  line-height: 1.45;
  color: var(--text-muted);
}

.dock-arrow {
  flex-shrink: 0;
  font-size: 12px;
  color: var(--text-muted);
  opacity: 0.5;
  transition: color 0.15s ease, opacity 0.15s ease;
}

.dock-item:hover .dock-arrow,
.dock-item:focus-visible .dock-arrow {
  opacity: 1;
  color: var(--text-secondary);
}

@media (max-width: 900px) {
  .quick {
    grid-template-columns: minmax(0, 1fr);
  }
}

@media (max-width: 620px) {
  .catalog-surface {
    padding: 16px;
  }
}

/* ============ 详情视图 ============ */
.tool-detail {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.back-btn {
  align-self: flex-start;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.back-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.tool-section {
  padding: 20px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}

.section-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0 0 4px;
  font-size: 16px;
  font-weight: 600;
  color: var(--text-primary);
}

.section-title i {
  font-size: 16px;
  color: inherit;
}

.section-desc {
  margin: 0 0 16px;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-muted);
}

.settings-card {
  display: flex;
  flex-direction: column;
  padding: 4px 16px 8px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
}

.setting-item {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 24px;
  padding: 12px 0;
  border-bottom: 1px solid var(--border);
}

.setting-item:last-child {
  border-bottom: none;
}

.setting-item.column {
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
}

.setting-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.setting-label {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.setting-desc {
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-muted);
}

.setting-input {
  width: 280px;
  height: 36px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.setting-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.setting-item.column .setting-input {
  width: 100%;
}

.setting-textarea {
  width: 100%;
  min-height: 160px;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.6;
  resize: vertical;
}

.setting-textarea:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.provider-select {
  width: 200px;
  flex: 0 0 auto;
}

.advanced-toggle {
  align-self: flex-start;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 8px;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.advanced-toggle:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.advanced-panel {
  display: flex;
  flex-direction: column;
  margin-bottom: 8px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
}

.config-tutorial-row {
  display: flex;
  align-items: center;
  padding: 4px 0;
}

.config-tutorial-link {
  color: var(--primary);
  font-size: 12px;
  font-weight: 500;
  text-decoration: underline;
  cursor: pointer;
}

.config-tutorial {
  margin: 8px 0;
  padding: 12px;
  border: 1px solid var(--accent-line);
  border-radius: var(--ctl-radius);
  background: var(--accent-soft);
  font-size: 12px;
  line-height: 1.7;
  color: var(--text-secondary);
}

.config-tutorial-title {
  margin: 0 0 6px;
  font-size: 12px;
  font-weight: 600;
  color: var(--text-primary);
}

.config-tutorial-steps {
  margin: 0 0 8px;
  padding-left: 20px;
}

.config-tutorial-steps li {
  margin-bottom: 4px;
}

.config-tutorial-steps code {
  padding: 1px 4px;
  border-radius: 4px;
  background: var(--bg-tertiary);
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-primary);
}

.config-tutorial-url {
  color: var(--primary);
  text-decoration: underline;
  cursor: pointer;
  word-break: break-all;
}

.config-tutorial-note {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.action-row {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  padding: 4px 0;
}

.crash-load-hint {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 8px 0 0;
  font-size: 12px;
  color: var(--text-muted);
  word-break: break-all;
}

/* 按钮: 一个主色, 无渐变, 无发光, 悬停不位移 */
.btn-primary,
.btn-secondary,
.btn-danger {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 36px;
  padding: 0 16px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  line-height: 1;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.btn-primary {
  background: var(--primary-dark);
  color: #fff;
}

.btn-primary:hover:not(:disabled) {
  background: #1d4ed8;
}

.btn-secondary {
  background: var(--bg-primary);
  border-color: var(--border);
  color: var(--text-primary);
}

.btn-secondary:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.btn-danger {
  background: #dc2626;
  color: #fff;
}

.btn-danger:hover:not(:disabled) {
  background: #b91c1c;
}

.btn-primary:disabled,
.btn-secondary:disabled,
.btn-danger:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.result-card {
  margin-top: 12px;
  padding: 12px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-secondary);
}

.result-card.error {
  border-color: color-mix(in srgb, var(--danger) 34%, transparent);
  background: color-mix(in srgb, var(--danger) 6%, transparent);
}

.result-header {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 8px;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.result-header i {
  font-size: 14px;
}

.result-card.error .result-header {
  color: var(--danger-ink);
}

.result-content {
  margin: 0;
  white-space: pre-wrap;
  word-break: break-word;
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-primary);
}

/* ============ Toggle Switch (保留胶囊形) ============ */
.toggle-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
  cursor: pointer;
}

.toggle-switch input {
  position: absolute;
  opacity: 0;
  width: 0;
  height: 0;
}

.toggle-slider {
  position: relative;
  width: 44px;
  height: 24px;
  background: var(--bg-tertiary);
  border-radius: var(--radius-md);
  transition: background-color 0.15s ease;
}

.toggle-slider::after {
  content: '';
  position: absolute;
  top: 3px;
  left: 3px;
  width: 18px;
  height: 18px;
  background: #fff;
  border-radius: 50%;
  transition: left 0.15s ease;
}

.toggle-switch input:checked + .toggle-slider {
  background: var(--primary);
}

.toggle-switch input:checked + .toggle-slider::after {
  left: 23px;
}

/* ============ 背景音乐播放器 ============ */
.music-convert-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-bottom: 16px;
  padding: 8px 12px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  font-size: 12px;
  color: var(--text-secondary);
}

.music-convert-row i {
  font-size: 14px;
  color: var(--text-muted);
}

.music-convert-link {
  color: var(--primary);
  font-weight: 500;
  text-decoration: underline;
  cursor: pointer;
}

.music-enable-area {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.music-enable-box {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}

.music-hint {
  font-size: 12px;
  color: var(--text-muted);
}

.music-path {
  word-break: break-all;
  font-family: var(--font-mono);
  font-size: 11px;
}

.mode-group {
  display: inline-flex;
  gap: 2px;
  padding: 2px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  flex-shrink: 0;
}

.mode-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 10px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.mode-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.mode-btn.active {
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.volume-range {
  width: 240px;
  max-width: 100%;
  accent-color: var(--primary);
  cursor: pointer;
}

.now-playing {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  margin: 8px 0;
  padding: 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
}

.now-playing-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.now-playing-label {
  font-size: 11px;
  color: var(--text-muted);
}

.now-playing-title {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.now-playing-controls {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.control-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-secondary);
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.control-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.control-btn i {
  font-size: 14px;
}

.control-btn.primary {
  width: 36px;
  height: 36px;
  border-color: transparent;
  background: var(--primary-dark);
  color: #fff;
}

.control-btn.primary:hover {
  background: #1d4ed8;
  color: #fff;
}

.music-error {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 8px 0;
  padding: 8px 12px;
  border: 1px solid color-mix(in srgb, var(--danger) 34%, transparent);
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  color: var(--danger-ink);
  font-size: 12px;
}

.track-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-height: 280px;
  overflow-y: auto;
  margin: 8px 0;
  padding: 4px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-secondary);
}

.track-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px;
  border-radius: 6px;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.track-item:hover {
  background: var(--bg-tertiary);
}

.track-item.active {
  background: var(--accent-soft);
}

.track-icon {
  flex-shrink: 0;
  font-size: 13px;
  color: var(--text-muted);
}

.track-item.active .track-icon {
  color: var(--primary);
}

.track-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  font-size: 12px;
  color: var(--text-primary);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.track-item.active .track-name {
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
  font-weight: 500;
}

.track-size {
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.track-delete {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  flex-shrink: 0;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.track-delete:hover {
  background: color-mix(in srgb, var(--danger) 10%, transparent);
  color: var(--danger-ink);
}

.music-empty {
  margin: 8px 0;
  font-size: 12px;
  color: var(--text-muted);
}

@media (max-width: 640px) {
  .setting-item {
    grid-template-columns: minmax(0, 1fr);
    gap: 8px;
  }
  .setting-input {
    width: 100%;
  }
  .mode-group {
    flex-wrap: wrap;
  }
  .volume-range {
    width: 100%;
  }
}

/* ===== 美西螈风格对齐 ===== */
.catalog-surface,
.tool-section,
.prank-card {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.category-card,
.quick-item,
.dock-item,
.grid-item {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  transition: border-color 0.15s ease, filter 0.15s ease, transform 0.05s ease;
}

.category-card:hover,
.category-card:focus-visible,
.quick-item:hover,
.quick-item:focus-visible,
.dock-item:hover,
.dock-item:focus-visible,
.grid-item:hover,
.grid-item:focus-visible {
  transform: none;
  background: var(--surface-2);
  border-color: var(--surface-5);
  filter: brightness(var(--hover-brightness, 0.96));
  box-shadow: none;
}

.category-card .category-well,
.quick-well,
.dock-well,
.grid-well,
.well {
  background: var(--surface-3);
  border-radius: var(--radius-md);
}

.category-title {
  font-size: 15px;
  font-weight: 700;
}

.category-desc {
  font-size: 12px;
}

.quick-title,
.dock-title,
.grid-title {
  font-size: 14px;
  font-weight: 600;
}

.quick-desc,
.dock-desc,
.grid-desc {
  font-size: 12px;
}

.back-btn {
  height: 32px;
  padding: 0 12px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  background: var(--surface-4);
  box-shadow: inset 0 0 0 1px var(--surface-5);
  font-size: 13px;
  font-weight: 600;
}

.back-btn:hover {
  background: var(--surface-4);
  filter: brightness(var(--hover-brightness, 0.96));
}

.prank-btn {
  background: var(--primary);
  border-radius: var(--radius-md);
  font-size: 14px;
  font-weight: 600;
}

.prank-btn:hover {
  filter: brightness(var(--hover-brightness, 0.96));
}

.result-card {
  background: var(--surface-3);
  border-color: var(--surface-4);
}
</style>
