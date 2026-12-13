<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import * as THREE from 'three'
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js'
import { openFileDialog } from '@/api'
import { openBlueprint, readBlockTextures, type BlueprintData } from '@/api/blueprint'
import { useVersionStore } from '@/stores/version'

const versionStore = useVersionStore()

/** 真实方块纹理 (来自版本 JAR): 方块名 -> Texture */
const realTextures = new Map<string, THREE.Texture>()
/** 当前是否已用上真实纹理 */
const usingRealTextures = ref(false)

const canvasHost = ref<HTMLElement | null>(null)
const data = ref<BlueprintData | null>(null)
const loading = ref(false)
const error = ref('')
const yMax = ref(0)
const showGrid = ref(true)
const blockCountVisible = ref(0)

// three.js 运行时对象
let renderer: THREE.WebGLRenderer | null = null
let scene: THREE.Scene | null = null
let camera: THREE.PerspectiveCamera | null = null
let controls: OrbitControls | null = null
let grid: THREE.GridHelper | null = null
let animationId = 0
let resizeObserver: ResizeObserver | null = null
let rebuildTimer: ReturnType<typeof setTimeout> | null = null

let allBlocks: Uint32Array = new Uint32Array(0)
/** 每种方块一个 InstancedMesh, 分批绘制以便各自使用不同贴图 */
let meshes: THREE.InstancedMesh[] = []

const sizeText = computed(() => {
  if (!data.value) return ''
  const [x, y, z] = data.value.size
  return `${x} × ${y} × ${z}`
})

/** 按蓝图格式使用美西螈的文件图标 */
const formatIcon = computed(() => {
  const format = (data.value?.format || '').toLowerCase()
  if (format.includes('litematic')) return '/axolotl-file-icons/litematic.svg'
  if (format.includes('sponge') || format.includes('legacy')) return '/axolotl-file-icons/schem.svg'
  return '/axolotl-icons/blocks.svg'
})

const visibleRatio = computed(() => {
  if (!data.value || data.value.block_count === 0) return 0
  return Math.round((blockCountVisible.value / data.value.block_count) * 100)
})

interface PaletteStat {
  index: number
  name: string
  count: number
  color: string
}

const paletteStats = computed<PaletteStat[]>(() => {
  if (!data.value || allBlocks.length === 0) return []
  const counts = new Map<number, number>()
  for (let i = 0; i < allBlocks.length; i += 4) {
    const index = allBlocks[i + 3]
    counts.set(index, (counts.get(index) ?? 0) + 1)
  }
  return Array.from(counts.entries())
    .sort((a, b) => b[1] - a[1])
    .slice(0, 18)
    .map(([index, count]) => {
      const name = data.value?.palette[index] ?? `#${index}`
      return {
        index,
        name: prettyName(name),
        count,
        color: blockColorHex(name)
      }
    })
})

function prettyName(name: string) {
  const base = name.split('[')[0].replace('minecraft:', '')
  const props = name.includes('[') ? name.slice(name.indexOf('[')) : ''
  return base + props
}

/** 常见方块配色, 未收录的方块按名称哈希生成稳定颜色 */
function blockColorHex(name: string): string {
  const base = name.split('[')[0].replace('minecraft:', '').replace('legacy:', 'legacy_')
  const table: Record<string, string> = {
    stone: '#8f9196',
    cobblestone: '#7d7f83',
    mossy_cobblestone: '#6b7a5c',
    smooth_stone: '#a2a4a8',
    stone_bricks: '#8b8d90',
    granite: '#9c6b57',
    diorite: '#cfcfc9',
    andesite: '#8c8d8f',
    dirt: '#8b5a3c',
    coarse_dirt: '#7f5236',
    grass_block: '#6aa84f',
    podzol: '#6b4b2b',
    sand: '#e6d9a8',
    red_sand: '#c4712f',
    sandstone: '#ded2a0',
    red_sandstone: '#b45a24',
    gravel: '#8f8f92',
    clay: '#a5a9b6',
    water: '#3d7be0',
    lava: '#ef6c1b',
    bedrock: '#54524f',
    oak_log: '#9a7550',
    oak_planks: '#b08d5c',
    oak_leaves: '#4f8f3c',
    spruce_log: '#6c5034',
    birch_log: '#d6cbb4',
    jungle_log: '#8a6b44',
    acacia_log: '#9a6738',
    dark_oak_log: '#4c3826',
    glass: '#cfe8f2',
    glass_pane: '#cfe8f2',
    brick: '#a5503f',
    bricks: '#a5503f',
    obsidian: '#241a3a',
    netherrack: '#6e3539',
    soul_sand: '#5b4435',
    glowstone: '#e5c268',
    end_stone: '#dddca4',
    purpur_block: '#a97aa8',
    quartz_block: '#e8e3da',
    iron_block: '#d8d8d8',
    gold_block: '#f6d33c',
    diamond_block: '#54e0d0',
    emerald_block: '#3ecf6c',
    redstone_block: '#c0392b',
    lapis_block: '#2c5fb3',
    coal_block: '#1f1f1f',
    copper_block: '#c27b4f',
    amethyst_block: '#8f6bd6',
    white_wool: '#eeeeee',
    white_concrete: '#e5e5e5',
    orange_wool: '#e08a2e',
    black_wool: '#222222',
    grass: '#6aa84f',
    snow_block: '#f4f8fb',
    snow: '#f4f8fb',
    ice: '#a8d8f0',
    packed_ice: '#9ecfe8',
    netherite_block: '#3c3335',
    beacon: '#7ad6d0',
    sea_lantern: '#b9d8cf',
    prismarine: '#5f9b8c',
    terracotta: '#a1553b',
    hay_block: '#c9a52c',
    tnt: '#c23b2b',
    crafting_table: '#9c6b47',
    furnace: '#7d7d7d',
    bookshelf: '#a98654',
    torch: '#e0b463',
    fire: '#e07a25',
    spawner: '#2f3944'
  }
  if (table[base]) return table[base]
  if (base.includes('leaves')) return '#4f8f3c'
  if (base.includes('planks')) return '#b08d5c'
  if (base.includes('log')) return '#8d6b47'
  if (base.includes('wool') || base.includes('concrete') || base.includes('terracotta')) {
    return table[base] ?? '#b8b8b8'
  }
  if (base.includes('glass')) return '#cfe8f2'
  if (base.includes('stairs') || base.includes('slab')) return '#9a9c9f'
  if (base.includes('ore')) return '#8f8f92'

  // 名称哈希 -> 稳定柔和色
  let hash = 0
  for (let i = 0; i < base.length; i++) {
    hash = (hash * 31 + base.charCodeAt(i)) >>> 0
  }
  const hue = hash % 360
  const color = new THREE.Color()
  color.setHSL(hue / 360, 0.42, 0.55)
  return `#${color.getHexString()}`
}

// ===== 程序化方块贴图 =====
// 没有内置方块纹理资源, 这里按方块名生成 16x16 像素纹理 (噪点/木纹/砖缝等),
// 让蓝图看起来是"贴图方块"而不是纯色色块.

const textureCache = new Map<string, THREE.CanvasTexture>()

/** 当前选中的游戏版本 ID (加载器版本回退到父版本, 因为 JAR 在父版本目录) */
function resolveTextureVersionId(): string | null {
  const version = versionStore.selectedVersion
  if (!version) return null
  if (version.mod_loader) return version.inherits_from || version.version_id || version.id
  return version.version_id || version.id
}

function blockKey(name: string) {
  return name.split('[')[0].replace('minecraft:', '').replace('legacy:', '')
}

/** 原版草/树叶/水等贴图是灰度图, 需要按客户端规则染色 */
function textureTint(base: string): string | null {
  if (
    base === 'grass_block' ||
    base === 'grass_block_top' ||
    base === 'grass' ||
    base === 'short_grass' ||
    base === 'tall_grass' ||
    base === 'fern' ||
    base === 'large_fern' ||
    base === 'sugar_cane'
  ) {
    return '#79c05a'
  }
  if (base === 'vine' || base === 'lily_pad' || base.includes('leaves')) {
    if (base.startsWith('spruce')) return '#619961'
    if (base.startsWith('birch')) return '#80a755'
    if (base.startsWith('mangrove')) return '#6a9d45'
    return '#59ae30'
  }
  if (base === 'water' || base === 'flowing_water' || base === 'bubble_column') return '#3f76e4'
  return null
}

/** 草类方块: 顶/侧/底使用不同贴图, 与游戏内一致 */
const GRASS_LIKE = new Set(['grass_block', 'grass', 'mycelium', 'podzol', 'dirt_path'])
/** 原木/菌柄: 侧面树皮, 顶底年轮 */
const LOG_LIKE = /(^|_)(log|stem|wood|hyphae)$/

/** 规整贴图: 动画贴图 (水/岩浆) 是竖条图集, 只取第一帧并染色 */
function bakeTexture(tex: THREE.Texture, base: string): THREE.Texture {
  const image = tex.image as HTMLImageElement
  const width = image?.naturalWidth || image?.width || 0
  const height = image?.naturalHeight || image?.height || 0
  if (!width || !height) return tex

  const size = width
  const canvas = document.createElement('canvas')
  canvas.width = size
  canvas.height = size
  const ctx = canvas.getContext('2d')
  if (!ctx) return tex
  ctx.imageSmoothingEnabled = false
  ctx.drawImage(image, 0, 0, size, size, 0, 0, size, size)

  const tint = textureTint(base)
  if (tint) {
    ctx.globalCompositeOperation = 'multiply'
    ctx.fillStyle = tint
    ctx.fillRect(0, 0, size, size)
    // 用原图 alpha 收回透明区域, 避免染色覆盖镂空部分
    ctx.globalCompositeOperation = 'destination-in'
    ctx.drawImage(image, 0, 0, size, size, 0, 0, size, size)
    ctx.globalCompositeOperation = 'source-over'
  }

  const baked = new THREE.Texture(canvas)
  baked.magFilter = THREE.NearestFilter
  baked.minFilter = THREE.NearestMipmapLinearFilter
  baked.generateMipmaps = true
  baked.anisotropy = 4
  baked.colorSpace = THREE.SRGBColorSpace
  baked.needsUpdate = true
  return baked
}

/** 从版本 JAR 提取真实方块纹理; 失败时保留程序化纹理 */
async function loadRealTextures(palette: string[]) {
  for (const texture of realTextures.values()) texture.dispose()
  realTextures.clear()
  usingRealTextures.value = false

  const versionId = resolveTextureVersionId()
  if (!versionId) return

  const names = Array.from(new Set(palette.map(blockKey)))
  // 草类/原木需要额外的侧面与顶面贴图, 一起向后端请求
  const extra: string[] = []
  for (const base of names) {
    if (GRASS_LIKE.has(base)) {
      extra.push(`${base}_top`, `${base}_side`, 'dirt')
    } else if (LOG_LIKE.test(base)) {
      extra.push(`${base}_top`)
    }
  }
  try {
    const result = await readBlockTextures(versionId, [
      ...names,
      ...Array.from(new Set(extra))
    ])
    const entries = Object.entries(result)
    if (entries.length === 0) return

    const loader = new THREE.TextureLoader()
    await Promise.all(
      entries.map(
        ([name, url]) =>
          new Promise<void>((resolve) => {
            loader.load(
              url,
              (tex) => {
                const key = blockKey(name)
                const baked = bakeTexture(tex, key)
                if (baked !== tex) tex.dispose()
                realTextures.set(key, baked)
                resolve()
              },
              undefined,
              () => resolve()
            )
          })
      )
    )
    usingRealTextures.value = realTextures.size > 0
  } catch (e) {
    console.warn('[Blueprint] 读取真实方块纹理失败, 使用程序化纹理:', e)
  }
}

function hashString(value: string): number {
  let hash = 2166136261
  for (let i = 0; i < value.length; i++) {
    hash ^= value.charCodeAt(i)
    hash = Math.imul(hash, 16777619) >>> 0
  }
  return hash >>> 0
}

/** 方块贴图风格分类 */
function textureStyle(name: string): string {
  const base = name.split('[')[0].replace('minecraft:', '').replace('legacy:', '')
  if (base.includes('grass_block') || base === 'grass' || base === 'mycelium') return 'grass'
  if (base.includes('planks') || base.includes('bamboo')) return 'planks'
  if (base.includes('log') || base.includes('stem') || base.includes('hyphae')) return 'log'
  if (base.includes('leaves')) return 'leaves'
  if (base === 'water' || base.endsWith('_water')) return 'water'
  if (base.includes('brick')) return 'brick'
  if (base.includes('glass') || base.includes('pane')) return 'glass'
  if (
    base.includes('wool') ||
    base.includes('concrete') ||
    base.includes('terracotta') ||
    base.includes('carpet')
  ) {
    return 'wool'
  }
  if (base.includes('cobble') || base.includes('mossy')) return 'cobble'
  if (base.includes('sand') || base.includes('gravel')) return 'sand'
  if (base.includes('dirt') || base.includes('podzol') || base.includes('mud')) return 'dirt'
  if (
    base.includes('iron_block') ||
    base.includes('gold_block') ||
    base.includes('diamond_block') ||
    base.includes('emerald_block') ||
    base.includes('lapis_block') ||
    base.includes('copper_block') ||
    base.includes('netherite_block')
  ) {
    return 'metal'
  }
  if (
    base.includes('stone') ||
    base.includes('deepslate') ||
    base.includes('andesite') ||
    base.includes('diorite') ||
    base.includes('granite') ||
    base.includes('basalt') ||
    base.includes('tuff')
  ) {
    return 'stone'
  }
  return 'noise'
}

function createBlockTexture(name: string): THREE.CanvasTexture {
  const cached = textureCache.get(name)
  if (cached) return cached

  const size = 16
  const canvas = document.createElement('canvas')
  canvas.width = size
  canvas.height = size
  const ctx = canvas.getContext('2d')!
  const style = textureStyle(name)
  const baseColor = new THREE.Color(
    style === 'grass' ? '#6aa84f' : blockColorHex(name)
  )
  const hsl = { h: 0, s: 0, l: 0 }
  baseColor.getHSL(hsl)

  let seed = hashString(name)
  const rand = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
    return seed / 4294967296
  }
  const shade = (delta: number) =>
    new THREE.Color().setHSL(hsl.h, hsl.s, Math.min(1, Math.max(0, hsl.l + delta)))

  const fillPixel = (x: number, y: number, delta: number) => {
    ctx.fillStyle = `#${shade(delta).getHexString()}`
    ctx.fillRect(x, y, 1, 1)
  }

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let delta = (rand() - 0.5) * 0.08

      switch (style) {
        case 'planks': {
          // 横向木板 + 每 4 行暗缝 + 交错的竖向接缝
          if (y % 4 === 0) delta -= 0.09
          const seamX = Math.floor(y / 4) % 2 === 0 ? 5 : 11
          if (x === seamX) delta -= 0.06
          break
        }
        case 'log': {
          // 竖向年轮纹理
          if (x % 4 === 0) delta -= 0.07
          if (rand() < 0.08) delta += 0.06
          break
        }
        case 'leaves': {
          // 斑驳的叶片, 随机镂空加深
          if (rand() < 0.18) delta -= 0.18
          else if (rand() < 0.16) delta += 0.1
          break
        }
        case 'brick': {
          // 砖缝: 每 4 行一条, 竖向错位
          if (y % 4 === 0) delta -= 0.16
          const row = Math.floor(y / 4)
          const offset = row % 2 === 0 ? 0 : 4
          if ((x + offset) % 8 === 0) delta -= 0.16
          break
        }
        case 'cobble': {
          // 大小不一的石块
          if (rand() < 0.2) delta -= 0.12
          else if (rand() < 0.2) delta += 0.1
          break
        }
        case 'grass': {
          // 顶部 4 行草皮更亮, 其余偏暗形成土层过渡
          if (y < 4) {
            delta += 0.04
          } else {
            delta -= 0.18
          }
          break
        }
        case 'sand': {
          if (rand() < 0.12) delta -= 0.06
          break
        }
        case 'dirt': {
          if (rand() < 0.16) delta -= 0.1
          break
        }
        case 'metal': {
          // 金属块: 边缘高光
          if (y === 0 || x === 0) delta += 0.08
          if (y === size - 1 || x === size - 1) delta -= 0.06
          break
        }
        case 'wool': {
          delta *= 0.5
          break
        }
        case 'glass': {
          break
        }
        default:
          break
      }

      fillPixel(x, y, delta)
    }
  }

  // 玻璃: 半透明 + 浅色边框
  if (style === 'glass') {
    ctx.globalAlpha = 0.55
    ctx.fillStyle = '#e8f4f9'
    ctx.fillRect(0, 0, size, size)
    ctx.globalAlpha = 1
    ctx.fillStyle = '#ffffff'
    ctx.fillRect(0, 0, size, 1)
    ctx.fillRect(0, size - 1, size, 1)
    ctx.fillRect(0, 0, 1, size)
    ctx.fillRect(size - 1, 0, 1, size)
  }

  const texture = new THREE.CanvasTexture(canvas)
  texture.magFilter = THREE.NearestFilter
  texture.minFilter = THREE.NearestMipmapLinearFilter
  texture.generateMipmaps = true
  texture.anisotropy = 4
  texture.colorSpace = THREE.SRGBColorSpace
  texture.needsUpdate = true
  textureCache.set(name, texture)
  return texture
}

function decodeBlocks(base64: string): Uint32Array {
  if (!base64) return new Uint32Array(0)
  const binary = atob(base64)
  const buffer = new ArrayBuffer(binary.length)
  const bytes = new Uint8Array(buffer)
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i)
  }
  return new Uint32Array(buffer)
}

function initThree() {
  const host = canvasHost.value
  if (!host || renderer) return

  const width = host.clientWidth || 800
  const height = host.clientHeight || 520

  renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true })
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2))
  renderer.setSize(width, height)
  renderer.outputColorSpace = THREE.SRGBColorSpace
  renderer.setClearColor(0x000000, 0)
  host.appendChild(renderer.domElement)

  scene = new THREE.Scene()
  camera = new THREE.PerspectiveCamera(45, width / height, 0.1, 5000)
  camera.position.set(30, 24, 40)

  controls = new OrbitControls(camera, renderer.domElement)
  controls.enableDamping = true
  controls.dampingFactor = 0.08
  controls.maxPolarAngle = Math.PI * 0.98
  controls.minDistance = 1

  // 参考美西螈: 深色画布 + 低环境光, 让方块各面有明显明暗层次, 颜色更饱和
  const hemi = new THREE.HemisphereLight(0xffffff, 0x1a1c22, 0.42)
  scene.add(hemi)
  const dir = new THREE.DirectionalLight(0xffffff, 0.72)
  dir.position.set(0.8, 2, 1.2)
  scene.add(dir)
  const fill = new THREE.DirectionalLight(0xffffff, 0.16)
  fill.position.set(-1.5, 0.8, -1)
  scene.add(fill)

  const animate = () => {
    animationId = requestAnimationFrame(animate)
    controls?.update()
    if (renderer && scene && camera) {
      renderer.render(scene, camera)
    }
  }
  animate()

  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(() => resize())
    resizeObserver.observe(host)
  }
  window.addEventListener('resize', resize)
}

function resize() {
  const host = canvasHost.value
  if (!host || !renderer || !camera) return
  const width = host.clientWidth || 800
  const height = host.clientHeight || 520
  renderer.setSize(width, height)
  camera.aspect = width / height
  camera.updateProjectionMatrix()
}

function disposeMesh() {
  // 只释放几何与材质; 贴图保留在 textureCache 中供下次复用
  for (const instanced of meshes) {
    scene?.remove(instanced)
    instanced.geometry.dispose()
    const material = instanced.material as THREE.Material | THREE.Material[]
    if (Array.isArray(material)) {
      material.forEach((item) => item.dispose())
    } else {
      material.dispose()
    }
  }
  meshes = []
  if (grid) {
    scene?.remove(grid)
    grid.geometry.dispose()
    const material = grid.material as THREE.Material | THREE.Material[]
    if (Array.isArray(material)) {
      material.forEach((item) => item.dispose())
    } else {
      material.dispose()
    }
    grid = null
  }
}

function blockTexture(name: string): THREE.Texture {
  return realTextures.get(blockKey(name)) ?? createBlockTexture(name)
}

/** 按方块类型生成材质; 草方块与原木使用分面贴图 */
function createBlockMaterial(name: string, style: string): THREE.Material | THREE.Material[] {
  const base = blockKey(name)
  const lambert = (map: THREE.Texture) => new THREE.MeshLambertMaterial({ map })

  // 草类: 顶面草皮 / 侧面草土 / 底面泥土, 与游戏内一致
  if (GRASS_LIKE.has(base)) {
    const top =
      realTextures.get(`${base}_top`) ?? realTextures.get(base) ?? createBlockTexture(base)
    const side = realTextures.get(`${base}_side`) ?? createBlockTexture(base)
    const bottom = realTextures.get('dirt') ?? createBlockTexture('dirt')
    // BoxGeometry 面顺序: +X, -X, +Y, -Y, +Z, -Z
    return [
      lambert(side),
      lambert(side),
      lambert(top),
      lambert(bottom),
      lambert(side),
      lambert(side)
    ]
  }

  // 原木: 侧面树皮 / 顶底年轮
  if (LOG_LIKE.test(base)) {
    const side = blockTexture(name)
    const top = realTextures.get(`${base}_top`) ?? side
    return [
      lambert(side),
      lambert(side),
      lambert(top),
      lambert(top),
      lambert(side),
      lambert(side)
    ]
  }

  const material = lambert(blockTexture(name))
  if (style === 'glass') {
    material.transparent = true
    material.opacity = 0.62
    material.color = new THREE.Color(0xd9eff8)
  } else if (style === 'water') {
    material.transparent = true
    material.opacity = 0.72
  }
  return material
}

function buildMesh() {
  if (!scene || !data.value) return
  disposeMesh()

  const [sx, sy, sz] = data.value.size
  const limitY = yMax.value
  const total = allBlocks.length / 4

  let count = 0
  for (let i = 0; i < total; i++) {
    if (allBlocks[i * 4 + 1] <= limitY) count++
  }
  blockCountVisible.value = count

  if (count === 0) return

  const dummy = new THREE.Object3D()

  // 按方块类型分组: 每种方块一个 InstancedMesh, 使用各自的程序化贴图
  const groups = new Map<number, number[]>()
  for (let i = 0; i < total; i++) {
    const base = i * 4
    if (allBlocks[base + 1] > limitY) continue
    const paletteIndex = allBlocks[base + 3]
    const list = groups.get(paletteIndex)
    if (list) list.push(i)
    else groups.set(paletteIndex, [i])
  }

  const palette = data.value.palette

  for (const [paletteIndex, indices] of groups) {
    const name = palette[paletteIndex] ?? 'stone'
    const style = textureStyle(name)
    const geometry = new THREE.BoxGeometry(1, 1, 1)
    // 优先使用版本 JAR 中的真实方块纹理, 缺失时回退程序化纹理
    const material = createBlockMaterial(name, style)

    const instanced = new THREE.InstancedMesh(geometry, material, indices.length)
    instanced.instanceMatrix.setUsage(THREE.DynamicDrawUsage)

    let cursor = 0
    for (const i of indices) {
      const base = i * 4
      const x = allBlocks[base]
      const y = allBlocks[base + 1]
      const z = allBlocks[base + 2]
      dummy.position.set(
        x + 0.5 - sx / 2,
        y + 0.5 - sy / 2,
        z + 0.5 - sz / 2
      )
      dummy.updateMatrix()
      instanced.setMatrixAt(cursor, dummy.matrix)
      cursor++
    }

    instanced.instanceMatrix.needsUpdate = true
    instanced.computeBoundingSphere()
    meshes.push(instanced)
    scene.add(instanced)
  }

  const span = Math.max(sx, sy, sz)
  grid = new THREE.GridHelper(
    Math.max(10, Math.ceil(span * 1.6)),
    Math.max(10, Math.min(160, Math.ceil(span * 1.6))),
    0x525b68,
    0x272c35
  )
  ;(grid.material as THREE.Material).transparent = true
  ;(grid.material as THREE.Material).opacity = 0.85
  grid.position.y = -sy / 2
  grid.visible = showGrid.value
  scene.add(grid)
}

function resetView() {
  if (!camera || !controls || !data.value) return
  const [sx, sy, sz] = data.value.size
  const span = Math.max(sx, sy, sz, 8)
  const distance = span * 1.7
  camera.position.set(distance * 0.75, distance * 0.65, distance)
  controls.target.set(0, 0, 0)
  controls.update()
}

function scheduleRebuild() {
  if (rebuildTimer) clearTimeout(rebuildTimer)
  rebuildTimer = setTimeout(() => {
    rebuildTimer = null
    buildMesh()
  }, 90)
}

async function chooseFile() {
  const path = await openFileDialog('选择蓝图文件', 'litematic,schem,schematic,nbt')
  if (!path) return
  await loadFile(path)
}

async function loadFile(path: string) {
  loading.value = true
  error.value = ''
  try {
    const result = await openBlueprint(path)
    data.value = result
    allBlocks = decodeBlocks(result.blocks_base64)
    yMax.value = Math.max(0, result.size[1] - 1)
    // 先载入真实方块纹理, 再构建网格
    await loadRealTextures(result.palette)
    buildMesh()
    resetView()
  } catch (e) {
    error.value = (e as Error)?.message || String(e)
    data.value = null
    allBlocks = new Uint32Array(0)
    disposeMesh()
  } finally {
    loading.value = false
  }
}

watch(yMax, scheduleRebuild)
watch(showGrid, (visible) => {
  if (!grid) return
  grid.visible = visible
})

onMounted(() => {
  initThree()
  versionStore.loadVersions().catch(() => {})
})

onUnmounted(() => {
  if (animationId) cancelAnimationFrame(animationId)
  if (rebuildTimer) clearTimeout(rebuildTimer)
  resizeObserver?.disconnect()
  resizeObserver = null
  window.removeEventListener('resize', resize)
  disposeMesh()
  for (const texture of realTextures.values()) texture.dispose()
  realTextures.clear()
  controls?.dispose()
  renderer?.dispose()
  if (renderer?.domElement?.parentElement) {
    renderer.domElement.parentElement.removeChild(renderer.domElement)
  }
  renderer = null
  scene = null
  camera = null
  controls = null
})
</script>

<template>
  <div class="page-container bp-page">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">3D 蓝图预览</h1>
        <p class="ax-page-sub">
          直接打开 litematic / schem / schematic / nbt 投影文件，在启动器内旋转查看方块结构
        </p>
      </div>
      <div class="header-actions">
        <span v-if="data" class="ax-chip" :class="{ accent: usingRealTextures }">
          <i :class="usingRealTextures ? 'pi pi-check' : 'pi pi-info-circle'"></i>
          {{ usingRealTextures ? '真实方块纹理' : '简化纹理' }}
        </span>
        <button class="btn-secondary" @click="chooseFile">
          <i class="pi pi-folder-open"></i>
          <span>打开蓝图</span>
        </button>
        <button v-if="data" class="btn-secondary" @click="resetView">
          <i class="pi pi-replay"></i>
          <span>重置视角</span>
        </button>
      </div>
    </header>

    <p v-if="error" class="bp-error">
      <i class="pi pi-exclamation-circle"></i>
      <span>{{ error }}</span>
    </p>

    <div v-if="data?.truncated" class="bp-warn">
      <i class="pi pi-info-circle"></i>
      <span>方块数量超过上限，已截断显示前 250 万个方块</span>
    </div>

    <div class="bp-body" :class="{ 'bp-body-empty': !data }">
      <aside v-if="data" class="bp-side">
        <div class="bp-meta">
          <span class="bp-file" :title="data.name">{{ data.name }}</span>
          <span class="bp-format-row">
            <img :src="formatIcon" alt="" class="bp-format-icon mc-icon" />
            <span class="bp-format">{{ data.format }}</span>
          </span>
        </div>

        <div class="bp-stats">
          <div class="bp-stat">
            <span class="bp-stat-label">尺寸</span>
            <span class="bp-stat-value">{{ sizeText }}</span>
          </div>
          <div class="bp-stat">
            <span class="bp-stat-label">非空气方块</span>
            <span class="bp-stat-value">{{ data.block_count.toLocaleString() }}</span>
          </div>
          <div class="bp-stat">
            <span class="bp-stat-label">方块种类</span>
            <span class="bp-stat-value">{{ data.palette.length }}</span>
          </div>
          <div class="bp-stat">
            <span class="bp-stat-label">当前显示</span>
            <span class="bp-stat-value">{{ blockCountVisible.toLocaleString() }} · {{ visibleRatio }}%</span>
          </div>
        </div>

        <div class="bp-control">
          <div class="bp-control-head">
            <span>Y 层高度</span>
            <span class="bp-control-value">{{ yMax + 1 }} / {{ data.size[1] }}</span>
          </div>
          <input
            v-model.number="yMax"
            class="bp-range"
            type="range"
            min="0"
            :max="Math.max(0, data.size[1] - 1)"
            step="1"
          />
        </div>

        <label class="bp-toggle">
          <span>显示地面网格</span>
          <span class="toggle-switch">
            <input v-model="showGrid" type="checkbox" />
            <span class="toggle-slider"></span>
          </span>
        </label>

        <div v-if="paletteStats.length" class="bp-palette">
          <span class="bp-palette-title">方块统计</span>
          <div
            v-for="item in paletteStats"
            :key="item.index"
            class="bp-palette-row"
            :title="item.name"
          >
            <span class="bp-swatch" :style="{ background: item.color }"></span>
            <span class="bp-palette-name">{{ item.name }}</span>
            <span class="bp-palette-count">{{ item.count.toLocaleString() }}</span>
          </div>
        </div>
      </aside>

      <div class="bp-stage">
        <div ref="canvasHost" class="bp-canvas">
          <div v-if="loading" class="bp-overlay">
            <i class="pi pi-spin pi-spinner"></i>
            <span>正在解析蓝图…</span>
          </div>
          <div v-else-if="!data" class="bp-overlay bp-empty">
            <i class="pi pi-box"></i>
            <span class="bp-empty-title">还没有打开蓝图</span>
            <span class="bp-empty-hint">支持 .litematic / .schem / .schematic / .nbt</span>
            <button class="btn-primary" @click="chooseFile">
              <i class="pi pi-folder-open"></i>
              <span>选择蓝图文件</span>
            </button>
          </div>
        </div>
        <p v-if="data" class="bp-hint">
          左键拖动旋转 · 滚轮缩放 · 右键或按住 Shift 拖动平移
        </p>
      </div>
    </div>
  </div>
</template>

<style scoped>
.bp-page {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.header-actions {
  display: flex;
  gap: 8px;
  flex-shrink: 0;
}

.bp-error,
.bp-warn {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  padding: 10px 12px;
  border-radius: var(--radius-md);
  font-size: 12px;
  line-height: 1.5;
}

.bp-error {
  border: 1px solid color-mix(in srgb, var(--danger, #dc2626) 34%, transparent);
  background: color-mix(in srgb, var(--danger, #dc2626) 8%, transparent);
  color: var(--danger-ink, #b91c1c);
}

.bp-warn {
  border: 1px solid var(--surface-4);
  background: var(--surface-3);
  color: var(--text-secondary);
}

.bp-body {
  display: grid;
  grid-template-columns: 264px minmax(0, 1fr);
  gap: 12px;
  align-items: stretch;
}

/* 未打开蓝图时没有左侧栏, 画布占满整行 */
.bp-body-empty {
  grid-template-columns: minmax(0, 1fr);
}

.bp-side {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 14px;
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  background: var(--surface-2);
  max-height: calc(100vh - 230px);
  overflow-y: auto;
}

.bp-meta {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.bp-file {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.bp-format {
  align-self: flex-start;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--surface-4);
  color: var(--text-secondary);
  font-size: 11px;
}

.bp-format-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.bp-format-icon {
  width: 16px;
  height: 16px;
  object-fit: contain;
}

.bp-stats {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}

.bp-stat {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 8px;
  border-radius: var(--radius-md);
  background: var(--surface-3);
}

.bp-stat-label {
  font-size: 11px;
  color: var(--text-muted);
}

.bp-stat-value {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-primary);
  word-break: break-word;
}

.bp-control {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.bp-control-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  color: var(--text-secondary);
}

.bp-control-value {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.bp-range {
  width: 100%;
  accent-color: var(--primary);
  cursor: pointer;
}

.bp-toggle {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
  color: var(--text-secondary);
  cursor: pointer;
}

.bp-palette {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-top: 10px;
  border-top: 1px solid var(--surface-4);
}

.bp-palette-title {
  font-size: 11px;
  color: var(--text-muted);
}

.bp-palette-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 11px;
  color: var(--text-secondary);
}

.bp-swatch {
  width: 12px;
  height: 12px;
  flex-shrink: 0;
  border-radius: 3px;
  border: 1px solid rgb(0 0 0 / 0.15);
}

.bp-palette-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.bp-palette-count {
  flex-shrink: 0;
  font-family: var(--font-mono);
  color: var(--text-muted);
}

.bp-stage {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.bp-canvas {
  position: relative;
  width: 100%;
  height: calc(100vh - 250px);
  min-height: 420px;
  overflow: hidden;
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  background:
    radial-gradient(circle at 50% 38%, rgb(255 255 255 / 0.05), transparent 62%),
    #0b0c0f;
}

.bp-canvas :deep(canvas) {
  display: block;
  width: 100%;
  height: 100%;
}

.bp-overlay {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  font-size: 13px;
  color: #9aa1ad;
  pointer-events: none;
}

.bp-empty {
  flex-direction: column;
  gap: 8px;
  pointer-events: auto;
}

.bp-empty i {
  font-size: 30px;
  color: #6b7280;
}

.bp-empty-title {
  font-size: 15px;
  font-weight: 600;
  color: #f2f4f7;
}

.bp-empty-hint {
  font-size: 12px;
  color: #8b929e;
}

.bp-empty .btn-primary {
  margin-top: 6px;
}

.bp-hint {
  margin: 8px 2px 0;
  font-size: 11px;
  color: var(--text-muted);
}

@media (max-width: 960px) {
  .bp-body {
    grid-template-columns: minmax(0, 1fr);
  }
  .bp-side {
    max-height: none;
    order: 2;
  }
  .bp-canvas {
    height: 420px;
  }
}
</style>
