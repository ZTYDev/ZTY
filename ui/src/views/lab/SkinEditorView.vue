<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'

import * as api from '@/api'
import SkinViewer3D from '@/components/SkinViewer3D.vue'
import { useAccountStore } from '@/stores/account'

/**
 * 与 zty 布局「账号管理 → 皮肤编辑」使用同一套编辑器：
 * 64×64 像素画布、笔刷/橡皮、笔刷大小、调色板、Steve/Alex 预设，
 * 保存后写入 zty_custom_skins（与账号管理共享），并更新账号头像。
 */

const accountStore = useAccountStore()

const currentAccount = computed(
  () =>
    accountStore.selectedAccount ||
    accountStore.activeAccount ||
    accountStore.accounts[0] ||
    null,
)

const accountLabel = computed(() =>
  currentAccount.value
    ? `${currentAccount.value.username || '未命名账号'}${currentAccount.value.account_type === 'offline' ? '（离线）' : ''}`
    : '未选择账号',
)

const SIZE = 64
const DISPLAY = 512
const STORAGE_KEY = 'zty_custom_skins'
const LOCAL_STEVE_SKIN = '/skins/steve.png'
const paletteColors = [
  '#000000', '#ffffff', '#7f7f7f', '#c3c3c3',
  '#8b5a2b', '#a0522d', '#d2691e', '#f4a460',
  '#ff0000', '#dc143c', '#ff6347', '#ffa07a',
  '#ffa500', '#ffd700', '#ffff00', '#adff2f',
  '#00ff00', '#32cd32', '#228b22', '#008000',
  '#00ffff', '#1e90ff', '#4169e1', '#0000ff',
  '#000080', '#4b0082', '#8a2be2', '#9370db',
  '#ff00ff', '#ee82ee', '#c71585', '#ffb6c1',
]

const editorCanvasRef = ref<HTMLCanvasElement | null>(null)
const editorTool = ref<'pen' | 'eraser'>('pen')
const brushSize = ref(1)
const currentColor = ref('#8b5a2b')
const previewUrl = ref('')
const loadingSkin = ref(false)
const statusMessage = ref('')

let editorPixels = new Uint8ClampedArray(SIZE * SIZE * 4)
let editorCtx: CanvasRenderingContext2D | null = null
let isDrawing = false
let previewTimer: ReturnType<typeof setTimeout> | undefined

type CustomSkinEntry = { skin: string; head?: string }

function readCustomSkins(): Record<string, CustomSkinEntry> {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    return raw ? (JSON.parse(raw) as Record<string, CustomSkinEntry>) : {}
  } catch {
    return {}
  }
}

function writeCustomSkins(data: Record<string, CustomSkinEntry>) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(data))
  } catch (error) {
    console.warn('保存自定义皮肤失败:', error)
  }
}

async function extractSkinHead(skinDataUrl: string): Promise<string> {
  const img = new Image()
  await new Promise<void>((resolve, reject) => {
    img.onload = () => resolve()
    img.onerror = () => reject(new Error('图片加载失败'))
    img.src = skinDataUrl
  })
  const nw = img.naturalWidth || SIZE
  const nh = img.naturalHeight || SIZE
  const tmp = document.createElement('canvas')
  tmp.width = nw
  tmp.height = nh
  const tctx = tmp.getContext('2d')
  if (!tctx) throw new Error('无法创建临时 canvas')
  tctx.drawImage(img, 0, 0)

  let isStandard = false
  try {
    const cp = tctx.getImageData(8, 8, 8, 8).data
    for (let i = 0; i < 8; i++) {
      if (cp[i * 4 + 3] > 0) {
        isStandard = true
        break
      }
    }
  } catch {
    isStandard = false
  }

  const hx = isStandard ? 8 : 0
  const hy = isStandard ? 8 : 0
  const htx = isStandard ? 40 : 8
  const hty = isStandard ? 8 : 0

  const canvas = document.createElement('canvas')
  canvas.width = 64
  canvas.height = 64
  const ctx = canvas.getContext('2d')
  if (!ctx) throw new Error('无法创建输出 canvas')
  ctx.imageSmoothingEnabled = false
  ctx.drawImage(img, hx, hy, 8, 8, 0, 0, 64, 64)
  const hatData = tctx.getImageData(htx, hty, 8, 8).data
  for (let y = 0; y < 8; y++) {
    for (let x = 0; x < 8; x++) {
      const i = (y * 8 + x) * 4
      if (hatData[i + 3] > 0) {
        ctx.fillStyle = `rgb(${hatData[i]},${hatData[i + 1]},${hatData[i + 2]})`
        ctx.fillRect(x * 8, y * 8, 8, 8)
      }
    }
  }
  return canvas.toDataURL('image/png')
}

/** 按账号管理相同的优先级解析当前皮肤来源。 */
async function resolveInitialSkinUrl(): Promise<string> {
  const account = currentAccount.value
  if (!account) return LOCAL_STEVE_SKIN
  const stored = account.uuid ? readCustomSkins()[account.uuid]?.skin : ''
  if (stored) return stored

  if (account.account_type === 'offline' || !account.account_type) {
    try {
      const info = await api.offlineSkinGetForUuid(account.uuid)
      if (info) {
        const skin = await api.offlineSkinGetThumbnail(info.file_name)
        if (skin) return skin
      }
    } catch (error) {
      console.warn('读取离线皮肤失败:', error)
    }
  }
  if (account.skin_url) return account.skin_url
  if (account.username) return `https://minotar.net/skin/${encodeURIComponent(account.username)}`
  return LOCAL_STEVE_SKIN
}

function loadEditorPixelsFromUrl(url: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const img = new Image()
    img.crossOrigin = 'anonymous'
    img.onload = () => {
      const tmp = document.createElement('canvas')
      tmp.width = SIZE
      tmp.height = SIZE
      const tmpCtx = tmp.getContext('2d')
      if (!tmpCtx) {
        reject(new Error('无法创建 canvas 上下文'))
        return
      }
      tmpCtx.imageSmoothingEnabled = false
      tmpCtx.drawImage(img, 0, 0, SIZE, SIZE)
      try {
        const imgData = tmpCtx.getImageData(0, 0, SIZE, SIZE)
        editorPixels = new Uint8ClampedArray(imgData.data)
        resolve()
      } catch (error) {
        reject(error as Error)
      }
    }
    img.onerror = () => reject(new Error('图片加载失败'))
    img.src = url
  })
}

async function initEditor() {
  const canvas = editorCanvasRef.value
  if (!canvas) return
  editorCtx = canvas.getContext('2d')
  if (!editorCtx) return
  editorCtx.imageSmoothingEnabled = false

  loadingSkin.value = true
  let loaded = false
  const candidates: string[] = []
  try {
    candidates.push(await resolveInitialSkinUrl())
  } catch (error) {
    console.warn('解析皮肤来源失败:', error)
  }
  candidates.push(LOCAL_STEVE_SKIN)

  for (const url of candidates) {
    try {
      await loadEditorPixelsFromUrl(url)
      loaded = true
      break
    } catch (error) {
      console.warn(`编辑器加载皮肤失败 ${url}:`, error)
    }
  }
  if (!loaded) editorPixels = new Uint8ClampedArray(SIZE * SIZE * 4)
  renderEditorCanvas()
  updatePreview()
  loadingSkin.value = false
}

function drawCheckerboard(ctx: CanvasRenderingContext2D, w: number, h: number) {
  const cell = 16
  for (let i = 0; i < w; i += cell) {
    for (let j = 0; j < h; j += cell) {
      const light = ((i / cell) + (j / cell)) % 2 === 0
      ctx.fillStyle = light ? '#e5e7eb' : '#9ca3af'
      ctx.fillRect(i, j, cell, cell)
    }
  }
}

function renderEditorCanvas() {
  if (!editorCtx) return
  editorCtx.clearRect(0, 0, DISPLAY, DISPLAY)
  drawCheckerboard(editorCtx, DISPLAY, DISPLAY)
  const imgData = editorCtx.createImageData(SIZE, SIZE)
  imgData.data.set(editorPixels)
  const tmp = document.createElement('canvas')
  tmp.width = SIZE
  tmp.height = SIZE
  const tmpCtx = tmp.getContext('2d')
  if (!tmpCtx) return
  tmpCtx.putImageData(imgData, 0, 0)
  editorCtx.imageSmoothingEnabled = false
  editorCtx.drawImage(tmp, 0, 0, SIZE, SIZE, 0, 0, DISPLAY, DISPLAY)
  editorCtx.strokeStyle = 'rgba(0, 0, 0, 0.15)'
  editorCtx.lineWidth = 1
  for (let i = 0; i <= SIZE; i += 8) {
    editorCtx.beginPath()
    editorCtx.moveTo(i * 8, 0)
    editorCtx.lineTo(i * 8, DISPLAY)
    editorCtx.stroke()
    editorCtx.beginPath()
    editorCtx.moveTo(0, i * 8)
    editorCtx.lineTo(DISPLAY, i * 8)
    editorCtx.stroke()
  }
}

function updatePreview() {
  if (previewTimer) clearTimeout(previewTimer)
  previewTimer = setTimeout(() => {
    previewTimer = undefined
    previewUrl.value = editorPixelsToDataUrl()
  }, 120)
}

function hexToRgba(hex: string) {
  const value = hex.replace('#', '')
  return {
    r: parseInt(value.slice(0, 2), 16),
    g: parseInt(value.slice(2, 4), 16),
    b: parseInt(value.slice(4, 6), 16),
  }
}

function getPixelPos(event: PointerEvent): { x: number; y: number } | null {
  const canvas = editorCanvasRef.value
  if (!canvas) return null
  const rect = canvas.getBoundingClientRect()
  const scaleX = canvas.width / rect.width
  const scaleY = canvas.height / rect.height
  const x = Math.floor(((event.clientX - rect.left) * scaleX) / 8)
  const y = Math.floor(((event.clientY - rect.top) * scaleY) / 8)
  if (x < 0 || y < 0 || x >= SIZE || y >= SIZE) return null
  return { x, y }
}

function drawAt(event: PointerEvent) {
  const pos = getPixelPos(event)
  if (!pos) return
  const half = Math.floor(brushSize.value / 2)
  if (editorTool.value === 'eraser') {
    for (let dy = -half; dy <= half; dy++) {
      for (let dx = -half; dx <= half; dx++) {
        const x = pos.x + dx
        const y = pos.y + dy
        if (x >= 0 && x < SIZE && y >= 0 && y < SIZE) {
          editorPixels[(y * SIZE + x) * 4 + 3] = 0
        }
      }
    }
  } else {
    const rgba = hexToRgba(currentColor.value)
    for (let dy = -half; dy <= half; dy++) {
      for (let dx = -half; dx <= half; dx++) {
        const x = pos.x + dx
        const y = pos.y + dy
        if (x >= 0 && x < SIZE && y >= 0 && y < SIZE) {
          const index = (y * SIZE + x) * 4
          editorPixels[index] = rgba.r
          editorPixels[index + 1] = rgba.g
          editorPixels[index + 2] = rgba.b
          editorPixels[index + 3] = 255
        }
      }
    }
  }
  renderEditorCanvas()
  updatePreview()
}

function onPointerDown(event: PointerEvent) {
  event.preventDefault()
  isDrawing = true
  ;(event.target as HTMLElement).setPointerCapture?.(event.pointerId)
  drawAt(event)
}

function onPointerMove(event: PointerEvent) {
  if (isDrawing) drawAt(event)
}

function onPointerUp() {
  isDrawing = false
}

function fillAll() {
  const rgba = hexToRgba(currentColor.value)
  for (let i = 0; i < SIZE * SIZE; i++) {
    const index = i * 4
    editorPixels[index] = rgba.r
    editorPixels[index + 1] = rgba.g
    editorPixels[index + 2] = rgba.b
    editorPixels[index + 3] = 255
  }
  renderEditorCanvas()
  updatePreview()
}

function clearAll() {
  if (!confirm('确定清空整个皮肤？此操作不可撤销')) return
  editorPixels = new Uint8ClampedArray(SIZE * SIZE * 4)
  renderEditorCanvas()
  updatePreview()
}

async function loadPreset(preset: 'steve' | 'alex' | 'blank') {
  if (preset === 'blank') {
    editorPixels = new Uint8ClampedArray(SIZE * SIZE * 4)
    renderEditorCanvas()
    updatePreview()
    return
  }
  const url = preset === 'steve' ? 'https://minotar.net/skin/Steve' : 'https://minotar.net/skin/Alex'
  try {
    await loadEditorPixelsFromUrl(url)
    renderEditorCanvas()
    updatePreview()
  } catch (error) {
    statusMessage.value = `加载预设皮肤失败：${(error as Error).message}`
  }
}

function editorPixelsToDataUrl(): string {
  const tmp = document.createElement('canvas')
  tmp.width = SIZE
  tmp.height = SIZE
  const ctx = tmp.getContext('2d')
  if (!ctx) return ''
  const image = ctx.createImageData(SIZE, SIZE)
  image.data.set(editorPixels)
  ctx.putImageData(image, 0, 0)
  return tmp.toDataURL('image/png')
}

async function saveToAccount() {
  const account = currentAccount.value
  if (!account?.uuid) {
    statusMessage.value = '当前没有可保存的账号'
    return
  }
  const dataUrl = editorPixelsToDataUrl()
  if (!dataUrl) {
    statusMessage.value = '编辑器内容为空'
    return
  }
  const all = readCustomSkins()
  let head: string | undefined
  try {
    head = await extractSkinHead(dataUrl)
    account.avatarUrl = head
  } catch (error) {
    console.warn('提取头像失败:', error)
  }
  all[account.uuid] = { skin: dataUrl, head }
  writeCustomSkins(all)
  previewUrl.value = dataUrl
  statusMessage.value = `已保存到 ${account.username || '当前账号'} 的皮肤`
}

async function resetToOriginal() {
  const account = currentAccount.value
  if (!account?.uuid) return
  if (!confirm('确定恢复为账号原始皮肤？已保存的编辑将被移除')) return
  const all = readCustomSkins()
  delete all[account.uuid]
  writeCustomSkins(all)
  account.avatarUrl = undefined
  statusMessage.value = '已恢复账号原始皮肤'
  await initEditor()
}

function exportPng() {
  const dataUrl = editorPixelsToDataUrl()
  if (!dataUrl) return
  const link = document.createElement('a')
  link.download = `${currentAccount.value?.username || 'skin'}_skin_${Date.now()}.png`
  link.href = dataUrl
  link.click()
}

watch(
  () => currentAccount.value?.uuid,
  async () => {
    await nextTick()
    await initEditor()
  },
)

onMounted(async () => {
  if (!accountStore.accounts.length) {
    await accountStore.loadAccounts().catch(() => {})
  }
  await nextTick()
  await initEditor()
})

onBeforeUnmount(() => {
  if (previewTimer) clearTimeout(previewTimer)
})
</script>

<template>
  <main class="skin-editor-page">
    <header class="skin-editor-header">
      <div>
        <h1>皮肤编辑器</h1>
        <p>
          正在编辑
          <strong>{{ accountLabel }}</strong>
          的皮肤 · 与账号管理使用同一套编辑器
        </p>
      </div>
      <div class="skin-editor-header-actions">
        <button class="editor-action-btn" @click="resetToOriginal">
          <i class="pi pi-history"></i>
          <span>恢复原始皮肤</span>
        </button>
        <button class="editor-action-btn" @click="exportPng">
          <i class="pi pi-download"></i>
          <span>导出 PNG</span>
        </button>
        <button class="editor-action-btn primary" @click="saveToAccount">
          <i class="pi pi-check"></i>
          <span>保存到当前账号</span>
        </button>
      </div>
    </header>

    <p v-if="statusMessage" class="skin-editor-status">{{ statusMessage }}</p>
    <p v-if="!currentAccount" class="skin-editor-status warn">
      还没有账号，请先在「账号管理」登录或添加离线账号后再编辑皮肤。
    </p>

    <div class="skin-editor-workbench">
      <section class="editor-panel">
        <div class="editor-layout">
          <div class="editor-canvas-area">
            <canvas
              ref="editorCanvasRef"
              class="editor-canvas"
              width="512"
              height="512"
              @pointerdown="onPointerDown"
              @pointermove="onPointerMove"
              @pointerup="onPointerUp"
              @pointercancel="onPointerUp"
              @pointerleave="onPointerUp"
            ></canvas>
            <p class="editor-canvas-hint">64×64 像素 · 每格 8×8 显示</p>
          </div>

          <aside class="editor-sidebar">
            <div class="editor-tool-section">
              <label>工具</label>
              <div class="tool-buttons">
                <button
                  class="tool-btn"
                  :class="{ active: editorTool === 'pen' }"
                  title="笔刷"
                  @click="editorTool = 'pen'"
                >
                  <i class="pi pi-pencil"></i>
                </button>
                <button
                  class="tool-btn"
                  :class="{ active: editorTool === 'eraser' }"
                  title="橡皮"
                  @click="editorTool = 'eraser'"
                >
                  <i class="pi pi-eraser"></i>
                </button>
                <button class="tool-btn" title="全部填充" @click="fillAll">
                  <i class="pi pi-fill"></i>
                </button>
                <button class="tool-btn" title="清空" @click="clearAll">
                  <i class="pi pi-trash"></i>
                </button>
              </div>
            </div>

            <div class="editor-tool-section">
              <label>笔刷大小</label>
              <div class="brush-size-buttons">
                <button
                  v-for="size in [1, 2, 4]"
                  :key="size"
                  class="brush-size-btn"
                  :class="{ active: brushSize === size }"
                  @click="brushSize = size"
                >{{ size }}px</button>
              </div>
            </div>

            <div class="editor-tool-section">
              <label>颜色</label>
              <div class="color-picker-row">
                <input v-model="currentColor" type="color" class="color-input" />
                <span class="color-hex">{{ currentColor }}</span>
              </div>
              <div class="palette">
                <button
                  v-for="color in paletteColors"
                  :key="color"
                  class="palette-swatch"
                  :style="{ background: color }"
                  :class="{ active: currentColor.toLowerCase() === color.toLowerCase() }"
                  @click="currentColor = color"
                ></button>
              </div>
            </div>

            <div class="editor-tool-section">
              <label>预设皮肤</label>
              <div class="preset-buttons">
                <button class="preset-btn" @click="loadPreset('steve')">Steve</button>
                <button class="preset-btn" @click="loadPreset('alex')">Alex</button>
                <button class="preset-btn" @click="loadPreset('blank')">空白</button>
              </div>
            </div>
          </aside>
        </div>
      </section>

      <section class="preview-panel">
        <div class="preview-header">
          <h2>3D 预览</h2>
          <span>{{ loadingSkin ? '加载皮肤中…' : '拖动旋转 · 滚轮缩放' }}</span>
        </div>
        <div class="skin-preview-stage">
          <SkinViewer3D :skin-url="previewUrl" />
        </div>
      </section>
    </div>
  </main>
</template>

<style scoped>
.skin-editor-page {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px;
  width: 100%;
}

.skin-editor-header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.skin-editor-header h1 {
  margin: 0;
  font-size: 22px;
  font-weight: 700;
  color: var(--text-primary);
}

.skin-editor-header p {
  margin: 4px 0 0;
  font-size: 13px;
  color: var(--text-muted);
}

.skin-editor-header strong {
  color: var(--primary);
}

.skin-editor-header-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.skin-editor-status {
  margin: 0;
  font-size: 12.5px;
  color: var(--success-ink);
}

.skin-editor-status.warn {
  color: var(--danger-ink);
}

.skin-editor-workbench {
  display: grid;
  grid-template-columns: minmax(0, 1.25fr) minmax(18rem, 0.75fr);
  gap: 14px;
  align-items: start;
}

@media (max-width: 980px) {
  .skin-editor-workbench {
    grid-template-columns: minmax(0, 1fr);
  }
}

.editor-panel,
.preview-panel {
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-secondary);
  overflow: hidden;
}

.editor-layout {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 220px;
  gap: 14px;
  padding: 14px;
}

@media (max-width: 760px) {
  .editor-layout {
    grid-template-columns: minmax(0, 1fr);
  }
}

.editor-canvas-area {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}

.editor-canvas {
  width: 100%;
  max-width: 560px;
  aspect-ratio: 1;
  border-radius: 8px;
  background: #1b1f24;
  image-rendering: pixelated;
  cursor: crosshair;
  touch-action: none;
}

.editor-canvas-hint {
  margin: 0;
  font-size: 11.5px;
  color: var(--text-muted);
  text-align: center;
}

.editor-sidebar {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.editor-tool-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.editor-tool-section > label {
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-muted);
}

.tool-buttons,
.brush-size-buttons,
.preset-buttons {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}

.tool-btn {
  width: 34px;
  height: 34px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  cursor: pointer;
}

.tool-btn:hover,
.tool-btn.active {
  border-color: var(--accent-line);
  color: var(--primary);
  background: color-mix(in srgb, var(--primary) 10%, transparent);
}

.brush-size-btn,
.preset-btn {
  height: 28px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: 7px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-size: 12px;
  font-family: inherit;
  cursor: pointer;
}

.brush-size-btn.active,
.brush-size-btn:hover,
.preset-btn:hover {
  border-color: var(--accent-line);
  color: var(--primary);
}

.color-picker-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.color-input {
  width: 34px;
  height: 30px;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: 7px;
  background: transparent;
  cursor: pointer;
}

.color-hex {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-muted);
}

.palette {
  display: grid;
  grid-template-columns: repeat(8, 1fr);
  gap: 4px;
}

.palette-swatch {
  width: 100%;
  aspect-ratio: 1;
  border: 1px solid var(--border);
  border-radius: 4px;
  cursor: pointer;
}

.palette-swatch.active {
  outline: 2px solid var(--primary);
  outline-offset: 1px;
}

.editor-action-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 34px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
}

.editor-action-btn:hover {
  border-color: var(--accent-line);
  color: var(--text-primary);
}

.editor-action-btn.primary {
  border-color: var(--accent-line);
  background: var(--primary);
  color: var(--on-primary, #fff);
}

.preview-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 12px 14px;
  border-bottom: 1px solid var(--border);
}

.preview-header h2 {
  margin: 0;
  font-size: 15px;
  font-weight: 700;
  color: var(--text-primary);
}

.preview-header span {
  font-size: 11.5px;
  color: var(--text-muted);
}

.skin-preview-stage {
  height: 460px;
  background: radial-gradient(circle at 50% 30%, var(--bg-tertiary), var(--bg-secondary));
}
</style>