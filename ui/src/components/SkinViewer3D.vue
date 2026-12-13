<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'
import * as THREE from 'three'
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js'

const props = withDefaults(
  defineProps<{
    /** 皮肤 PNG 的 data URL 或普通 URL */
    skinUrl?: string
    /** 纤细皮肤 (Alex) */
    slim?: boolean
  }>(),
  { skinUrl: '', slim: false }
)

const emit = defineEmits<{
  /** 3D 渲染或纹理加载失败时触发, 调用方可回退到 2D 展示 */
  (e: 'error', message: string): void
}>()

const container = ref<HTMLDivElement | null>(null)

let renderer: THREE.WebGLRenderer | null = null
let scene: THREE.Scene | null = null
let camera: THREE.PerspectiveCamera | null = null
let controls: OrbitControls | null = null
let model: THREE.Group | null = null
let texture: THREE.Texture | null = null
let frame = 0
let disposed = false

/** 皮肤 UV 布局 (64x64), 单位像素 */
const HEAD: Record<string, [number, number, number, number]> = {
  right: [0, 8, 8, 8],
  left: [16, 8, 8, 8],
  top: [8, 0, 8, 8],
  bottom: [16, 0, 8, 8],
  front: [8, 8, 8, 8],
  back: [24, 8, 8, 8]
}
const BODY: Record<string, [number, number, number, number]> = {
  right: [16, 20, 4, 12],
  left: [28, 20, 4, 12],
  top: [20, 16, 8, 4],
  bottom: [28, 16, 8, 4],
  front: [20, 20, 8, 12],
  back: [32, 20, 8, 12]
}
const RIGHT_ARM: Record<string, [number, number, number, number]> = {
  right: [40, 20, 4, 12],
  left: [48, 20, 4, 12],
  top: [44, 16, 4, 4],
  bottom: [48, 16, 4, 4],
  front: [44, 20, 4, 12],
  back: [52, 20, 4, 12]
}
const LEFT_ARM: Record<string, [number, number, number, number]> = {
  right: [32, 52, 4, 12],
  left: [40, 52, 4, 12],
  top: [36, 48, 4, 4],
  bottom: [40, 48, 4, 4],
  front: [36, 52, 4, 12],
  back: [44, 52, 4, 12]
}
const RIGHT_LEG: Record<string, [number, number, number, number]> = {
  right: [0, 20, 4, 12],
  left: [8, 20, 4, 12],
  top: [4, 16, 4, 4],
  bottom: [8, 16, 4, 4],
  front: [4, 20, 4, 12],
  back: [12, 20, 4, 12]
}
const LEFT_LEG: Record<string, [number, number, number, number]> = {
  right: [16, 52, 4, 12],
  left: [24, 52, 4, 12],
  top: [20, 48, 4, 4],
  bottom: [24, 48, 4, 4],
  front: [20, 52, 4, 12],
  back: [28, 52, 4, 12]
}

type FaceRects = Record<string, [number, number, number, number]>

/** 把 6 个面的矩形 UV 写入 BoxGeometry (顺序: +X, -X, +Y, -Y, +Z, -Z) */
function applyBoxUV(geometry: THREE.BoxGeometry, rects: FaceRects) {
  const uv = geometry.attributes.uv as THREE.BufferAttribute
  const order: (keyof FaceRects)[] = ['right', 'left', 'top', 'bottom', 'front', 'back']
  const faceSize = 4
  order.forEach((face, index) => {
    const [x, y, w, h] = rects[face]
    const u0 = x / 64
    const u1 = (x + w) / 64
    // 纹理坐标 y 轴向下, three.js UV 原点在左下, 需要翻转
    const v0 = 1 - (y + h) / 64
    const v1 = 1 - y / 64
    const base = index * faceSize
    uv.setXY(base + 0, u0, v1)
    uv.setXY(base + 1, u1, v1)
    uv.setXY(base + 2, u0, v0)
    uv.setXY(base + 3, u1, v0)
  })
  uv.needsUpdate = true
}

function buildModel(material: THREE.MeshBasicMaterial, skinHeight: number) {
  const group = new THREE.Group()
  // 1 像素 = 1/16 格; 整体缩放让模型高度约 2 格
  const P = 1 / 16
  // 64x64 皮肤有独立的左臂/左腿纹理; 64x32 旧皮肤复用右侧纹理
  const hasLeftParts = skinHeight >= 64
  const armWidth = props.slim ? 3 : 4
  const armOffset = props.slim ? 5.5 : 6

  const head = new THREE.BoxGeometry(8 * P, 8 * P, 8 * P)
  applyBoxUV(head, HEAD)
  const headMesh = new THREE.Mesh(head, material)
  headMesh.position.set(0, 26 * P, 0)

  const body = new THREE.BoxGeometry(8 * P, 12 * P, 4 * P)
  applyBoxUV(body, BODY)
  const bodyMesh = new THREE.Mesh(body, material)
  bodyMesh.position.set(0, 16 * P, 0)

  const rightArm = new THREE.BoxGeometry(armWidth * P, 12 * P, 4 * P)
  applyBoxUV(rightArm, RIGHT_ARM)
  const rightArmMesh = new THREE.Mesh(rightArm, material)
  rightArmMesh.position.set(-armOffset * P, 16 * P, 0)

  const leftArm = new THREE.BoxGeometry(armWidth * P, 12 * P, 4 * P)
  applyBoxUV(leftArm, hasLeftParts ? LEFT_ARM : RIGHT_ARM)
  const leftArmMesh = new THREE.Mesh(leftArm, material)
  leftArmMesh.position.set(armOffset * P, 16 * P, 0)

  const rightLeg = new THREE.BoxGeometry(4 * P, 12 * P, 4 * P)
  applyBoxUV(rightLeg, RIGHT_LEG)
  const rightLegMesh = new THREE.Mesh(rightLeg, material)
  rightLegMesh.position.set(-2 * P, 4 * P, 0)

  const leftLeg = new THREE.BoxGeometry(4 * P, 12 * P, 4 * P)
  applyBoxUV(leftLeg, hasLeftParts ? LEFT_LEG : RIGHT_LEG)
  const leftLegMesh = new THREE.Mesh(leftLeg, material)
  leftLegMesh.position.set(2 * P, 4 * P, 0)

  group.add(headMesh, bodyMesh, rightArmMesh, leftArmMesh, rightLegMesh, leftLegMesh)
  group.position.y = -1
  return group
}

function disposeModel() {
  if (!model) return
  scene?.remove(model)
  model.traverse((child) => {
    if (child instanceof THREE.Mesh) {
      child.geometry.dispose()
    }
  })
  model = null
}

function buildScene() {
  const el = container.value
  if (!el) return

  const width = el.clientWidth || 260
  const height = el.clientHeight || 320

  try {
    renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true })
  } catch (e) {
    emit('error', `WebGL 初始化失败: ${e instanceof Error ? e.message : String(e)}`)
    return
  }
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2))
  renderer.setSize(width, height)
  el.appendChild(renderer.domElement)

  scene = new THREE.Scene()
  camera = new THREE.PerspectiveCamera(35, width / height, 0.1, 100)
  camera.position.set(0, 0.2, 5.2)

  controls = new OrbitControls(camera, renderer.domElement)
  controls.enableDamping = true
  controls.enablePan = false
  controls.minDistance = 3
  controls.maxDistance = 9
  controls.target.set(0, 0, 0)

  const light = new THREE.AmbientLight(0xffffff, 1)
  scene.add(light)

  animate()
}

function loadTexture() {
  const url = props.skinUrl
  if (!url || !scene) return

  texture?.dispose()
  const loader = new THREE.TextureLoader()
  loader.load(
    url,
    (tex) => {
      if (disposed || !scene) return
      tex.magFilter = THREE.NearestFilter
      tex.minFilter = THREE.NearestFilter
      tex.colorSpace = THREE.SRGBColorSpace
      texture = tex
      disposeModel()
      // 根据皮肤图高度区分 64x64 (独立左右肢体) 与 64x32 (旧格式复用右侧)
      const image = tex.image as { height?: number } | undefined
      const skinHeight = image?.height ?? 64
      const material = new THREE.MeshBasicMaterial({ map: tex })
      model = buildModel(material, skinHeight)
      scene.add(model)
    },
    undefined,
    (err) => {
      emit('error', `皮肤纹理加载失败: ${err instanceof Error ? err.message : String(err)}`)
    }
  )
}

function animate() {
  if (disposed) return
  frame = requestAnimationFrame(animate)
  if (model) model.rotation.y += 0.006
  controls?.update()
  if (renderer && scene && camera) renderer.render(scene, camera)
}

function onResize() {
  const el = container.value
  if (!el || !renderer || !camera) return
  const width = el.clientWidth || 260
  const height = el.clientHeight || 320
  renderer.setSize(width, height)
  camera.aspect = width / height
  camera.updateProjectionMatrix()
}

onMounted(() => {
  buildScene()
  loadTexture()
  window.addEventListener('resize', onResize)
})

onUnmounted(() => {
  disposed = true
  cancelAnimationFrame(frame)
  window.removeEventListener('resize', onResize)
  controls?.dispose()
  disposeModel()
  texture?.dispose()
  renderer?.dispose()
  if (renderer?.domElement.parentElement) {
    renderer.domElement.parentElement.removeChild(renderer.domElement)
  }
  renderer = null
  scene = null
  camera = null
})

watch(
  () => props.skinUrl,
  () => loadTexture()
)
</script>

<template>
  <div ref="container" class="skin-viewer"></div>
</template>

<style scoped>
.skin-viewer {
  width: 100%;
  height: 100%;
  min-height: 240px;
  cursor: grab;
}

.skin-viewer:active {
  cursor: grabbing;
}
</style>