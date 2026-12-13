<template>
  <Transition name="ai-panel-slide">
    <div
      v-if="isAiPanelOpen"
      ref="containerRef"
      class="ai-assistant-container"
      :class="{ minimized: aiPanelMinimized, dragging: isDragging, positioned: !!position }"
      :style="containerStyle"
    >
      <!-- 最小化状态: 小条 -->
      <div v-if="aiPanelMinimized" class="ai-bar" @pointerdown="beginDrag" @click="handleBarClick">
        <div class="ai-bar-left">
          <i class="pi pi-android"></i>
          <span class="ai-bar-title">AI 助手</span>
        </div>
        <div class="ai-bar-right">
          <span class="ai-bar-hint">点击展开</span>
          <button class="ai-bar-close" @click.stop="closeAiPanel" title="关闭">
            <i class="pi pi-times"></i>
          </button>
        </div>
      </div>

      <!-- 展开状态: 完整面板 -->
      <div v-else class="ai-panel">
        <!-- 头部 -->
        <div class="ai-header" @pointerdown="beginDrag">
          <div class="ai-header-left">
            <i class="pi pi-android"></i>
            <span class="ai-header-title">AI 助手</span>
          </div>
          <div class="ai-header-right">
            <button class="ai-header-btn" @click="toggleMinimize" title="最小化">
              <i class="pi pi-minus"></i>
            </button>
            <button class="ai-header-btn close" @click="closeAiPanel" title="关闭">
              <i class="pi pi-times"></i>
            </button>
          </div>
        </div>

        <!-- 消息区域 -->
        <div ref="messageListRef" class="ai-messages">
          <div v-if="messages.length === 0" class="ai-welcome">
            <i class="pi pi-android"></i>
            <p class="ai-welcome-title">你好，我是 ZTY AI 助手</p>
            <p class="ai-welcome-desc">
              我可以帮你完成各种启动器操作，比如下载游戏、安装模组、调整设置等。<br />
              请问有什么需要帮助的吗？
            </p>
          </div>

          <div
            v-for="(msg, index) in displayMessages"
            :key="index"
            class="ai-message-row"
            :class="msg.role"
          >
            <div v-if="msg.role === 'user'" class="ai-msg-bubble user-bubble">
              <span>{{ msg.content }}</span>
            </div>
            <div v-else class="ai-msg-bubble assistant-bubble">
              <!-- 渲染 AI 文本，处理换行 -->
              <span class="ai-msg-text" v-html="renderAiText(msg.content)"></span>
              <!-- 解析动作标签并渲染交互组件 -->
              <div v-if="msg.action" class="ai-action-area">
                <!-- ask 类型: 显示问题和选项按钮 -->
                <template v-if="msg.action.type === 'ask'">
                  <p class="ai-action-question">{{ msg.action.question }}</p>
                  <div class="ai-action-options">
                    <button
                      v-for="opt in msg.action.options"
                      :key="opt"
                      class="ai-option-btn"
                      :disabled="aiLoading"
                      @click="handleAskOption(msg.action!, opt, index)"
                    >
                      {{ opt }}
                    </button>
                  </div>
                </template>

                <!-- confirm 类型: 显示描述和确认/取消按钮 -->
                <template v-if="msg.action.type === 'confirm'">
                  <div class="ai-confirm-card">
                    <i class="pi pi-info-circle"></i>
                    <span class="ai-confirm-desc">{{ msg.action.description }}</span>
                  </div>
                  <div class="ai-confirm-actions">
                    <button
                      class="ai-confirm-btn confirm"
                      :disabled="aiLoading"
                      @click="handleConfirmAction(msg.action!, index)"
                    >
                      <i class="pi pi-check"></i>
                      <span>确认执行</span>
                    </button>
                    <button
                      class="ai-confirm-btn cancel"
                      :disabled="aiLoading"
                      @click="handleCancelAction(msg.action!, index)"
                    >
                      <i class="pi pi-times"></i>
                      <span>取消</span>
                    </button>
                  </div>
                </template>

                <!-- show_result 类型: 显示结果信息 -->
                <template v-if="msg.action.type === 'show_result'">
                  <div class="ai-result-card" :class="{ success: msg.action.success, fail: !msg.action.success }">
                    <i :class="msg.action.success ? 'pi pi-check-circle' : 'pi pi-exclamation-circle'"></i>
                    <span>{{ msg.action.message }}</span>
                  </div>
                </template>
              </div>
            </div>
          </div>

          <!-- 加载指示器 -->
          <div v-if="aiLoading" class="ai-message-row assistant">
            <div class="ai-msg-bubble assistant-bubble ai-loading">
              <i class="pi pi-spin pi-spinner"></i>
            </div>
          </div>
        </div>

        <!-- 输入区域 -->
        <div class="ai-input-area">
          <input
            v-model="userInput"
            type="text"
            class="ai-input"
            placeholder="输入消息"
            :disabled="aiLoading"
            @keydown.enter="sendMessage"
          />
          <button
            class="ai-send-btn"
            :disabled="aiLoading || !userInput.trim()"
            @click="sendMessage"
          >
            <i :class="aiLoading ? 'pi pi-spin pi-spinner' : 'pi pi-send'"></i>
          </button>
        </div>
      </div>
    </div>
  </Transition>
</template>

<script setup lang="ts">
import { ref, computed, nextTick, watch, onMounted } from 'vue'
import { useAiAssistant } from '@/composables/useAiAssistant'
import {
  aiAssistantChat,
  downloadVersion,
  downloadVersionWithLoaders,
  scanLocalVersions,
  fetchVersionManifest,
  fetchModLoaders,
  installModLoader,
  updateConfig,
  getConfig,
  scanJavaVersions,
  getJavaVersions,
  getRecommendedJava,
  getAllMods,
  deleteVersion,
  deleteMod,
  batchToggleMods,
  downloadJava,
  getInstalledJavas,
  reloadConfig,
  resetConfig,
  updateGameConfig,
  searchMods,
  installMod,
  getAllResourcepacks,
  saveAiMemory,
  loadAiMemory,
  type AiChatMessage,
  type AiAssistantRequest,
  type LoaderInstallRequest,
  type ModLoaderSpec
} from '@/api'

const { isAiPanelOpen, aiPanelMinimized, closeAiPanel: _closePanel, toggleMinimize } = useAiAssistant()

// ===== 面板拖动 =====
const POSITION_KEY = 'zty-ai-panel-position'
const containerRef = ref<HTMLElement | null>(null)
const position = ref<{ left: number; top: number } | null>(loadPanelPosition())
const isDragging = ref(false)
let dragMoved = false

function loadPanelPosition(): { left: number; top: number } | null {
  if (typeof window === 'undefined') return null
  try {
    const raw = localStorage.getItem(POSITION_KEY)
    if (!raw) return null
    const data = JSON.parse(raw)
    if (typeof data.left !== 'number' || typeof data.top !== 'number') return null
    return { left: data.left, top: data.top }
  } catch {
    return null
  }
}

function savePanelPosition() {
  try {
    if (position.value) {
      localStorage.setItem(POSITION_KEY, JSON.stringify(position.value))
    } else {
      localStorage.removeItem(POSITION_KEY)
    }
  } catch {
    // 忽略存储失败
  }
}

const containerStyle = computed(() =>
  position.value
    ? {
        left: `${position.value.left}px`,
        top: `${position.value.top}px`,
        bottom: 'auto',
        transform: 'none'
      }
    : undefined
)

function clampToViewport(el: HTMLElement, left: number, top: number) {
  const maxLeft = Math.max(0, window.innerWidth - el.offsetWidth)
  const maxTop = Math.max(0, window.innerHeight - el.offsetHeight)
  return {
    left: Math.min(Math.max(0, left), maxLeft),
    top: Math.min(Math.max(0, top), maxTop)
  }
}

function beginDrag(event: PointerEvent) {
  // 按钮上的点击不触发拖动
  if ((event.target as HTMLElement | null)?.closest('button')) return
  const el = containerRef.value
  if (!el) return

  const rect = el.getBoundingClientRect()
  const startX = event.clientX
  const startY = event.clientY
  const startLeft = rect.left
  const startTop = rect.top
  dragMoved = false
  isDragging.value = true

  const onMove = (ev: PointerEvent) => {
    if (Math.abs(ev.clientX - startX) > 3 || Math.abs(ev.clientY - startY) > 3) {
      dragMoved = true
    }
    const next = clampToViewport(el, startLeft + ev.clientX - startX, startTop + ev.clientY - startY)
    position.value = next
  }

  const onEnd = () => {
    isDragging.value = false
    window.removeEventListener('pointermove', onMove)
    window.removeEventListener('pointerup', onEnd)
    window.removeEventListener('pointercancel', onEnd)
    if (dragMoved) savePanelPosition()
  }

  window.addEventListener('pointermove', onMove)
  window.addEventListener('pointerup', onEnd)
  window.addEventListener('pointercancel', onEnd)
}

function handleBarClick() {
  // 刚刚拖动过面板时, 不要误触最小化/展开
  if (dragMoved) {
    dragMoved = false
    return
  }
  toggleMinimize()
}

// 展开/收起后重新限制在可视区域内
watch(aiPanelMinimized, async () => {
  await nextTick()
  const el = containerRef.value
  if (!el || !position.value) return
  position.value = clampToViewport(el, position.value.left, position.value.top)
  savePanelPosition()
})

// AI 配置 - 从 localStorage 读取
const STORAGE_KEY = 'zty-ai-assistant-config'
const aiConfig = ref({
  apiUrl: 'https://api.openai.com/v1',
  apiKey: '',
  model: 'gpt-4o-mini',
  useCompleteUrl: false
})

// 加载配置
onMounted(async () => {
  // 加载 AI 配置
  try {
    const saved = localStorage.getItem(STORAGE_KEY)
    if (saved) {
      const data = JSON.parse(saved)
      aiConfig.value.apiUrl = data.apiUrl || aiConfig.value.apiUrl
      aiConfig.value.apiKey = data.apiKey || ''
      aiConfig.value.model = data.model || aiConfig.value.model
      if (typeof data.useCompleteUrl === 'boolean') {
        aiConfig.value.useCompleteUrl = data.useCompleteUrl
      }
    }
  } catch (e) {
    console.warn('恢复 AI 助手配置失败:', e)
  }

  // 加载历史记忆
  try {
    const mem = await loadAiMemory()
    if (mem && mem.trim()) {
      memoryContext.value = mem.trim()
    }
  } catch (e) {
    console.warn('加载 AI 记忆失败:', e)
  }

  // 恢复上次拖动位置并限制在可视区域内
  await nextTick()
  const el = containerRef.value
  if (el && position.value) {
    position.value = clampToViewport(el, position.value.left, position.value.top)
    savePanelPosition()
  }
})

// 消息和状态
interface AiAction {
  type: 'ask' | 'confirm' | 'show_result'
  question?: string
  options?: string[]
  description?: string
  command?: string
  params?: Record<string, any>
  message?: string
  success?: boolean
}

interface ChatMessage {
  role: 'user' | 'assistant'
  content: string
  action?: AiAction | null
}

const messages = ref<ChatMessage[]>([])
const userInput = ref('')
const aiLoading = ref(false)
const currentRequestId = ref<string | null>(null)
const messageListRef = ref<HTMLElement | null>(null)
const memoryContext = ref('')

/** 只展示最近 5 轮对话（1轮 = 1条用户消息 + 1条AI回复） */
const displayMessages = computed(() => {
  const msgs = messages.value
  // 查找最近的用户消息位置，保留最近的5对
  let userCount = 0
  let startIdx = 0
  for (let i = msgs.length - 1; i >= 0; i--) {
    if (msgs[i].role === 'user') {
      userCount++
      if (userCount === 5) {
        startIdx = i
        break
      }
    }
  }
  return msgs.slice(startIdx)
})

// 自动滚动到底部
function scrollToBottom() {
  nextTick(() => {
    if (messageListRef.value) {
      messageListRef.value.scrollTop = messageListRef.value.scrollHeight
    }
  })
}

watch(messages, scrollToBottom, { deep: true })
watch(aiLoading, scrollToBottom)

/**
 * 解析 AI 回复中的 <ai-action> 标签
 */
function parseAiAction(text: string): { cleanText: string; action: AiAction | null } {
  const regex = /<ai-action>([\s\S]*?)<\/ai-action>/g
  const match = regex.exec(text)
  if (!match) {
    return { cleanText: text.trim(), action: null }
  }

  let action: AiAction | null = null
  try {
    const parsed = JSON.parse(match[1].trim())
    action = parsed as AiAction
  } catch (e) {
    console.warn('解析 AI 动作标签失败:', e)
  }

  // 从文本中移除动作标签
  const cleanText = text.replace(/<ai-action>[\s\S]*?<\/ai-action>/g, '').trim()

  return { cleanText, action }
}

/**
 * 渲染 AI 文本（换行转 br）
 */
function renderAiText(text: string): string {
  return text.replace(/\n/g, '<br/>')
}

/**
 * 发送消息
 */
async function sendMessage() {
  const text = userInput.value.trim()
  if (!text || aiLoading.value) return

  userInput.value = ''

  // 添加用户消息
  messages.value.push({ role: 'user', content: text })

  // 发送到 AI
  await getAiResponse()
}

/**
 * 调用 AI API 获取回复
 */
async function getAiResponse(extraMessages?: AiChatMessage[]) {
  aiLoading.value = true
  const requestId = `ai-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
  currentRequestId.value = requestId

  try {
    // 构建消息历史
    const chatMessages: AiChatMessage[] = []

    // 添加历史消息（忽略没有实际内容的辅助消息和动作消息）
    for (const msg of messages.value) {
      if (msg.role === 'user' || (msg.role === 'assistant' && msg.content.trim())) {
        chatMessages.push({ role: msg.role, content: msg.content })
      }
    }

    // 添加额外消息（如操作执行结果）
    if (extraMessages) {
      for (const msg of extraMessages) {
        // 避免重复添加
        const exists = chatMessages.some(m => m.role === msg.role && m.content === msg.content)
        if (!exists) {
          chatMessages.push(msg)
        }
      }
    }

    const request: AiAssistantRequest = {
      messages: chatMessages,
      api_key: aiConfig.value.apiKey,
      api_url: aiConfig.value.apiUrl,
      model: aiConfig.value.model,
      use_complete_url: aiConfig.value.useCompleteUrl
    }

    const response = await aiAssistantChat(request, requestId, memoryContext.value || null)

    // 解析 AI 回复
    const { cleanText, action } = parseAiAction(response.content)

    // 添加 AI 消息
    messages.value.push({
      role: 'assistant',
      content: cleanText || (action ? '' : '(AI 未返回有效内容)'),
      action
    })
  } catch (e: any) {
    console.error('AI 助手请求失败:', e)
    messages.value.push({
      role: 'assistant',
      content: `请求失败: ${e?.message || e}`
    })
  } finally {
    aiLoading.value = false
    currentRequestId.value = null
  }
}

/**
 * 处理 ask 类型动作 - 用户选择了某个选项
 */
async function handleAskOption(_action: AiAction, option: string, msgIndex: number) {
  // 添加用户的选择作为对话消息
  messages.value.push({ role: 'user', content: option })
  // 清除原消息的动作（避免重复点击）
  if (messages.value[msgIndex]?.action) {
    messages.value[msgIndex].action = null
  }
  // 发给 AI 处理下一步
  await getAiResponse()
}

/**
 * 处理 confirm 类型动作 - 用户确认执行
 */
async function handleConfirmAction(action: AiAction, msgIndex: number) {
  if (!action.command) {
    messages.value.push({
      role: 'assistant',
      content: '错误：动作缺少 command 字段'
    })
    return
  }

  // 清除原消息的动作
  if (messages.value[msgIndex]?.action) {
    messages.value[msgIndex].action = null
  }

  // 添加系统消息显示正在执行
  messages.value.push({
    role: 'assistant',
    content: `正在执行: ${action.description || action.command}...`
  })

  try {
    // 执行命令
    const result = await executeCommand(action.command, action.params || {})

    // 将执行结果发送给 AI 处理
    const resultStr = typeof result === 'string' ? result : JSON.stringify(result, null, 2)
    await getAiResponse([
      { role: 'user', content: `操作 "${action.description || action.command}" 已执行完毕。结果: ${resultStr}` }
    ])
  } catch (e: any) {
    const errMsg = `操作执行失败: ${e?.message || e}`
    await getAiResponse([
      { role: 'user', content: `操作 "${action.description || action.command}" 执行失败。错误: ${errMsg}` }
    ])
  }
}

/**
 * 处理 confirm 类型动作 - 用户取消执行
 */
async function handleCancelAction(action: AiAction, msgIndex: number) {
  // 清除原消息的动作
  if (messages.value[msgIndex]?.action) {
    messages.value[msgIndex].action = null
  }

  // 告知 AI 用户取消了操作
  await getAiResponse([
    { role: 'user', content: `我取消了操作: "${action.description || action.command}"` }
  ])
}

/**
 * 关闭 AI 面板并保存记忆
 */
async function closeAiPanel() {
  // 如果有对话内容，保存为记忆
  const userMsgs = messages.value.filter(m => m.role === 'user')
  if (userMsgs.length > 0) {
    // 提取关键信息作为记忆
    const summary = userMsgs
      .map(m => m.content)
      .filter(c => c.length < 200) // 只保留简短的用户消息
      .slice(-10) // 最多10条
      .join('；')
    if (summary) {
      try {
        await saveAiMemory(summary)
      } catch (e) {
        console.warn('保存 AI 记忆失败:', e)
      }
    }
  }
  _closePanel()
}

/**
 * 命令执行注册表 - 将 action 中的 command 名称映射到真实的 API 函数
 *
 * 每个条目: [command名称, (params) => 调用真实API]
 */
const commandRegistry: Record<string, (params: Record<string, any>) => Promise<any>> = {
  // ========== 版本管理 ==========
  downloadVersion: async (params) => {
    const versionId = params.versionId || params.version_id
    if (!versionId) throw new Error('缺少参数: versionId')
    return await downloadVersion(versionId)
  },

  downloadVersionWithLoaders: async (params) => {
    const versionId = params.versionId || params.version_id
    if (!versionId) throw new Error('缺少参数: versionId')
    const loaders: ModLoaderSpec[] = params.modLoaders || params.loaders || []
    if (loaders.length === 0) throw new Error('缺少参数: modLoaders')
    return await downloadVersionWithLoaders(versionId, loaders)
  },

  scanLocalVersions: async () => {
    return await scanLocalVersions()
  },

  fetchVersionManifest: async () => {
    return await fetchVersionManifest()
  },

  deleteVersion: async (params) => {
    const versionId = params.versionId || params.version_id
    if (!versionId) throw new Error('缺少参数: versionId')
    await deleteVersion(versionId)
    return `版本 ${versionId} 已删除`
  },

  // ========== 模组加载器 ==========
  fetchModLoaders: async (params) => {
    const mcVersion = params.mcVersion || params.minecraft_version || params.versionId
    if (!mcVersion) throw new Error('缺少参数: mcVersion')
    const result = await fetchModLoaders(mcVersion)
    return result.map((l: any) => {
      const status = l.supported ? `✅ 支持` : `❌ 不支持${l.reason ? ` (${l.reason})` : ''}`
      const versions = l.versions?.slice(0, 5).map((v: any) => v.version).join(', ') || '无'
      return `${l.loader}: ${status}\n   可用版本: ${versions}${l.versions?.length > 5 ? `... 共${l.versions.length}个` : ''}`
    }).join('\n')
  },

  installModLoader: async (params) => {
    const req: LoaderInstallRequest = {
      minecraft_version: params.minecraft_version || params.mcVersion || params.versionId,
      loader: params.loader || params.loader_type,
      loader_version: params.loader_version || params.version,
      custom_version_id: params.custom_version_id || null
    }
    if (!req.minecraft_version) throw new Error('缺少参数: minecraft_version')
    if (!req.loader) throw new Error('缺少参数: loader')
    if (!req.loader_version) throw new Error('缺少参数: loader_version')
    return await installModLoader(req)
  },

  // ========== 模组管理 ==========
  getAllMods: async () => {
    const mods = await getAllMods()
    if (!mods || mods.length === 0) return '暂未安装模组'
    return mods.map((m: any) => `- ${m.display_name || m.name || m.mod_id}`).join('\n')
  },

  deleteMod: async (params) => {
    const modId = params.modId || params.mod_id
    if (!modId) throw new Error('缺少参数: modId')
    await deleteMod(modId)
    return `模组 ${modId} 已删除`
  },

  toggleMods: async (params) => {
    const modIds: string[] = params.modIds || params.mod_ids || []
    const enabled = params.enabled !== false
    if (modIds.length === 0) throw new Error('缺少参数: modIds')
    return await batchToggleMods(modIds, enabled)
  },

  // ========== 资源包管理 ==========
  getAllResourcepacks: async () => {
    const packs = await getAllResourcepacks()
    if (!packs || packs.length === 0) return '暂未安装资源包'
    return packs.map((p: any) => `- ${p.name} [${p.enabled ? '已启用' : '已禁用'}]`).join('\n')
  },

  // ========== 配置管理 ==========
  updateConfig: async (params) => {
    const key = params.key
    const value = params.value
    if (key === undefined || key === null) throw new Error('缺少参数: key')
    await updateConfig(key, value)
    return `配置 ${key} 已更新为: ${JSON.stringify(value)}`
  },

  updateGameConfig: async (params) => {
    await updateGameConfig(params)
    return `游戏配置已更新`
  },

  getConfig: async () => {
    return await getConfig()
  },

  reloadConfig: async () => {
    await reloadConfig()
    return '配置已重新加载'
  },

  resetConfig: async () => {
    await resetConfig()
    return '配置已重置为默认值'
  },

  // ========== Java 管理 ==========
  scanJavaVersions: async () => {
    const result = await scanJavaVersions()
    const javas = result.found_javas?.map((j: any) => `${j.version} (${j.path})`).join('\n') || '未找到'
    return `找到 ${result.found_javas?.length || 0} 个 Java:\n${javas}`
  },

  getJavaVersions: async () => {
    return await getJavaVersions()
  },

  getRecommendedJava: async () => {
    return await getRecommendedJava()
  },

  downloadJava: async (params) => {
    const dist = params.distribution || params.dist || 'microsoft'
    const ver = params.version
    if (!ver) throw new Error('缺少参数: version (Java 主版本号)')
    return await downloadJava(dist, ver)
  },

  getInstalledJavas: async () => {
    return await getInstalledJavas()
  },

  // ========== 模组平台搜索 ==========
  searchMods: async (params) => {
    const query = params.query || params.q
    if (!query) throw new Error('缺少参数: query')
    const options = {
      game_version: params.gameVersion || params.game_version || null,
      loader: params.loader || null,
      limit: params.limit || 5
    }
    const results = await searchMods('Modrinth', query, options)
    if (!results || results.length === 0) return '未找到匹配的模组'
    return results.map((r: any) => `- ${r.name} (作者: ${r.author}) 下载量: ${r.downloads}`).join('\n')
  },

  installModByUrl: async (params) => {
    const url = params.downloadUrl || params.url
    const fileName = params.fileName || params.file_name
    const instanceId = params.instanceId || params.instance_id || 'default'
    if (!url || !fileName) throw new Error('缺少参数: downloadUrl 和 fileName')
    return await installMod(url, fileName, instanceId)
  },

  // ========== 自动化: 多步执行 ==========
  /** 按顺序执行多个子命令，每个子命令的返回值会传给下一个 */
  executeMultiple: async (params) => {
    const steps: Array<{ command: string; params: Record<string, any> }> = params.steps || []
    if (steps.length === 0) throw new Error('缺少参数: steps (需要指定多个执行步骤)')
    const results: string[] = []
    for (let i = 0; i < steps.length; i++) {
      const step = steps[i]
      const handler = commandRegistry[step.command]
      if (!handler) throw new Error(`多步执行第 ${i + 1} 步失败: 不支持的命令 ${step.command}`)
      const result = await handler(step.params || {})
      results.push(`步骤 ${i + 1} (${step.command}): ${typeof result === 'string' ? result : JSON.stringify(result)}`)
    }
    return results.join('\n')
  }
}

/**
 * 执行实际命令 - 通过 commandRegistry 映射到真实 API 调用
 */
async function executeCommand(command: string, params: Record<string, any>): Promise<any> {
  const handler = commandRegistry[command]
  if (!handler) {
    // 尝试将驼峰命令名转为 snake_case 后通过 invoke 执行
    try {
      const { invoke } = await import('@tauri-apps/api/core')
      const snakeName = command.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`)
      return await invoke(snakeName, params)
    } catch (e2) {
      throw new Error(`不支持的命令: ${command}。支持的命令: ${Object.keys(commandRegistry).join(', ')}`)
    }
  }
  return await handler(params)
}
</script>

<style scoped>
/* ============ 容器 ============ */
.ai-assistant-container {
  position: fixed;
  bottom: 0;
  left: 50%;
  transform: translateX(-50%);
  z-index: 9997;
  font-family: inherit;
  display: flex;
  flex-direction: column;
  align-items: center;
}

/* 可拖动: 头部与小条为拖拽区域 */
.ai-header,
.ai-bar {
  cursor: grab;
  user-select: none;
  touch-action: none;
}

.ai-assistant-container.dragging .ai-header,
.ai-assistant-container.dragging .ai-bar {
  cursor: grabbing;
}

/* 已拖动定位时, 进出场动画不再使用居中位移 */
.ai-assistant-container.positioned.ai-panel-slide-enter-from,
.ai-assistant-container.positioned.ai-panel-slide-leave-to {
  transform: translateY(8px);
}

/* 拖动后脱离窗口底部, 补齐四边描边与圆角, 避免看起来像被截断 */
.ai-assistant-container.positioned .ai-panel {
  border: 1px solid var(--border, #e5e7eb);
  border-radius: var(--panel-radius, 14px);
  box-shadow: var(--shadow-lg, 0 12px 32px -12px rgb(0 0 0 / 0.28));
}

.ai-assistant-container.positioned .ai-bar {
  border: 1px solid var(--border, #e5e7eb);
  border-radius: var(--panel-radius, 14px);
  box-shadow: var(--shadow-lg, 0 12px 32px -12px rgb(0 0 0 / 0.28));
}

/* ============ 最小化状态 ============ */
.ai-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  min-width: 280px;
  padding: 8px 16px;
  padding-bottom: max(8px, env(safe-area-inset-bottom, 8px));
  background: var(--bg-primary, #ffffff);
  border: 1px solid var(--border, #e5e7eb);
  border-bottom: none;
  border-top-left-radius: var(--panel-radius, 14px);
  border-top-right-radius: var(--panel-radius, 14px);
  box-shadow: var(--shadow-lg, 0 12px 32px -12px rgb(0 0 0 / 0.28));
  cursor: pointer;
  user-select: none;
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.ai-bar:hover {
  border-color: color-mix(in srgb, var(--text-muted, #9ca3af) 45%, transparent);
}

.ai-bar-left {
  display: flex;
  align-items: center;
  gap: 8px;
}

.ai-bar-left i {
  font-size: 16px;
  color: var(--text-secondary, #6b7280);
}

.ai-bar-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary, #111827);
}

.ai-bar-right {
  display: flex;
  align-items: center;
  gap: 8px;
}

.ai-bar-hint {
  font-size: 11px;
  color: var(--text-muted, #9ca3af);
}

.ai-bar-close {
  width: 26px;
  height: 26px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted, #9ca3af);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 11px;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.ai-bar-close:hover {
  background: var(--bg-tertiary, #f3f4f6);
  color: var(--text-primary, #111827);
}

/* ============ 展开面板 ============ */
.ai-panel {
  width: 420px;
  max-height: 560px;
  background: var(--bg-primary, #ffffff);
  border: 1px solid var(--border, #e5e7eb);
  border-bottom: none;
  border-top-left-radius: var(--panel-radius, 14px);
  border-top-right-radius: var(--panel-radius, 14px);
  box-shadow: var(--shadow-lg, 0 12px 32px -12px rgb(0 0 0 / 0.28));
  display: flex;
  flex-direction: column;
  overflow: hidden;
  padding-bottom: env(safe-area-inset-bottom, 0);
}

/* ============ 头部 ============ */
.ai-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 12px 16px;
  background: var(--bg-secondary, #f9fafb);
  border-bottom: 1px solid var(--border, #e5e7eb);
}

.ai-header-left {
  display: flex;
  align-items: center;
  gap: 8px;
}

.ai-header-left i {
  font-size: 16px;
  color: var(--text-secondary, #6b7280);
}

.ai-header-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary, #111827);
}

.ai-header-right {
  display: flex;
  gap: 4px;
}

.ai-header-btn {
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted, #9ca3af);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.ai-header-btn:hover {
  background: var(--bg-tertiary, #f3f4f6);
  color: var(--text-primary, #111827);
}

.ai-header-btn.close:hover {
  background: var(--bg-tertiary, #f3f4f6);
  color: var(--text-primary, #111827);
}

/* ============ 消息区域 ============ */
.ai-messages {
  flex: 1;
  overflow-y: auto;
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-height: 200px;
  max-height: 400px;
}

/* 欢迎信息 */
.ai-welcome {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 32px 20px;
  text-align: center;
}

.ai-welcome i {
  font-size: 28px;
  color: var(--text-muted, #9ca3af);
}

.ai-welcome-title {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary, #111827);
}

.ai-welcome-desc {
  margin: 0;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary, #6b7280);
}

/* 消息行 */
.ai-message-row {
  display: flex;
  flex-direction: column;
  max-width: 100%;
}

.ai-message-row.user {
  align-items: flex-end;
}

.ai-message-row.assistant {
  align-items: flex-start;
}

.ai-msg-bubble {
  max-width: 85%;
  padding: 8px 12px;
  border-radius: 10px;
  font-size: 13px;
  line-height: 1.6;
  word-break: break-word;
  white-space: pre-wrap;
}

.user-bubble {
  background: color-mix(in srgb, var(--text-primary, #111827) 7%, transparent);
  color: var(--text-primary, #111827);
  border-bottom-right-radius: 4px;
}

.assistant-bubble {
  background: var(--bg-secondary, #f9fafb);
  color: var(--text-primary, #111827);
  border: 1px solid var(--border, #e5e7eb);
  border-bottom-left-radius: 4px;
}

.ai-msg-text {
  display: block;
}

/* ============ 动作交互区域 ============ */
.ai-action-area {
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--border, #e5e7eb);
}

/* ask 类型: 选项按钮 */
.ai-action-question {
  margin: 0 0 8px;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-secondary, #6b7280);
}

.ai-action-options {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.ai-option-btn {
  height: 30px;
  padding: 0 12px;
  border: 1px solid var(--border, #e5e7eb);
  border-radius: var(--ctl-radius, 8px);
  background: var(--bg-primary, #ffffff);
  color: var(--text-primary, #111827);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.ai-option-btn:hover:not(:disabled) {
  background: var(--bg-tertiary, #f3f4f6);
  border-color: color-mix(in srgb, var(--text-muted, #9ca3af) 45%, transparent);
}

.ai-option-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

/* confirm 类型: 确认卡片 */
.ai-confirm-card {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px 12px;
  margin-bottom: 8px;
  background: var(--accent-soft, color-mix(in srgb, #3b82f6 10%, transparent));
  border-radius: var(--ctl-radius, 8px);
}

.ai-confirm-card i {
  font-size: 14px;
  margin-top: 2px;
  flex-shrink: 0;
  color: var(--primary, #3b82f6);
}

.ai-confirm-desc {
  font-size: 13px;
  line-height: 1.5;
  color: var(--text-primary, #111827);
}

.ai-confirm-actions {
  display: flex;
  gap: 6px;
}

.ai-confirm-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 30px;
  padding: 0 12px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius, 8px);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.ai-confirm-btn i {
  font-size: 12px;
}

.ai-confirm-btn.confirm {
  background: var(--primary-dark, #2563eb);
  color: #fff;
}

.ai-confirm-btn.confirm:hover:not(:disabled) {
  background: #1d4ed8;
}

.ai-confirm-btn.cancel {
  background: transparent;
  border-color: var(--border, #e5e7eb);
  color: var(--text-secondary, #6b7280);
}

.ai-confirm-btn.cancel:hover:not(:disabled) {
  background: var(--bg-tertiary, #f3f4f6);
  color: var(--text-primary, #111827);
}

.ai-confirm-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

/* show_result 类型 */
.ai-result-card {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border-radius: var(--ctl-radius, 8px);
  font-size: 12px;
  line-height: 1.5;
}

.ai-result-card i {
  font-size: 14px;
  flex-shrink: 0;
}

.ai-result-card.success {
  background: color-mix(in srgb, var(--success, #10b981) 10%, transparent);
  color: var(--success-ink, #047857);
}

.ai-result-card.fail {
  background: color-mix(in srgb, var(--danger, #ef4444) 10%, transparent);
  color: var(--danger-ink, #b91c1c);
}

/* 加载指示器 */
.ai-loading {
  padding: 8px 12px;
  color: var(--text-muted, #9ca3af);
}

.ai-loading i {
  font-size: 14px;
  display: block;
}

/* ============ 输入区域 ============ */
.ai-input-area {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 16px;
  background: var(--bg-primary, #ffffff);
  border-top: 1px solid var(--border, #e5e7eb);
}

.ai-input {
  flex: 1;
  height: 34px;
  padding: 0 12px;
  border: 1px solid var(--border, #e5e7eb);
  border-radius: var(--ctl-radius, 8px);
  background: var(--bg-secondary, #f9fafb);
  color: var(--text-primary, #111827);
  font-family: inherit;
  font-size: 13px;
  outline: none;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.ai-input:focus {
  border-color: var(--primary, #3b82f6);
  box-shadow: 0 0 0 3px var(--accent-soft, color-mix(in srgb, #3b82f6 10%, transparent));
}

.ai-input:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.ai-send-btn {
  flex-shrink: 0;
  width: 34px;
  height: 34px;
  border: none;
  border-radius: var(--ctl-radius, 8px);
  background: var(--primary-dark, #2563eb);
  color: #fff;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.ai-send-btn:hover:not(:disabled) {
  background: #1d4ed8;
}

.ai-send-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.ai-send-btn i {
  font-size: 14px;
}

/* ============ 动画 ============ */
.ai-panel-slide-enter-active,
.ai-panel-slide-leave-active {
  transition: opacity 0.15s ease, transform 0.15s ease;
}

.ai-panel-slide-enter-from,
.ai-panel-slide-leave-to {
  opacity: 0;
  transform: translateX(-50%) translateY(8px);
}

/* 滚动条美化 */
.ai-messages::-webkit-scrollbar {
  width: 6px;
}

.ai-messages::-webkit-scrollbar-track {
  background: transparent;
}

.ai-messages::-webkit-scrollbar-thumb {
  background: color-mix(in srgb, var(--text-muted, #9ca3af) 55%, transparent);
  border-radius: 3px;
}
</style>
