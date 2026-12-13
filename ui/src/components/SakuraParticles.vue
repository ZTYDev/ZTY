<template>
  <div class="sakura-container" ref="container"></div>
</template>

<script setup lang="ts">
import { ref, onMounted, onUnmounted, watch } from 'vue'

interface PetalStyle {
  emojis: string[]
  speed: number
  size: number
}

interface Props {
  enabled?: boolean
  count?: number
  color?: string
  petalStyle?: string
  blurPause?: boolean
}

const props = withDefaults(defineProps<Props>(), {
  enabled: true,
  count: 15,
  color: '#ffb3c6',
  petalStyle: 'sakura',
  blurPause: true
})

const container = ref<HTMLElement>()
let particles: HTMLDivElement[] = []
let animationId: number | null = null
let lastTime = 0
let isPaused = false

// 花瓣样式定义
const petalStyles: Record<string, PetalStyle> = {
  sakura: { emojis: ['🌸', '✿', '❀', '💮'], speed: 1.0, size: 24 },
  leaf: { emojis: ['🍃', '🍂', '🌿', '☘️'], speed: 0.8, size: 20 },
  snow: { emojis: ['❄️', '❅', '❆', '✦'], speed: 0.6, size: 22 },
  star: { emojis: ['⭐', '✨', '💫', '🌟'], speed: 1.2, size: 26 }
}

// 初始化粒子系统
function initParticles() {
  if (!container.value || !props.enabled) return
  
  // 清除现有粒子
  particles.forEach(p => p.remove())
  particles = []
  
  // 创建新粒子
  const style = petalStyles[props.petalStyle] || petalStyles.sakura
  for (let i = 0; i < props.count; i++) {
    const petal = document.createElement('div')
    petal.className = 'sakura-petal'
    petal.textContent = style.emojis[Math.floor(Math.random() * style.emojis.length)]
    petal.style.color = props.color
    petal.style.fontSize = `${style.size}px`
    petal.style.position = 'absolute'
    petal.style.zIndex = '9999'
    petal.style.userSelect = 'none'
    petal.style.pointerEvents = 'none'
    petal.style.opacity = '0.8'
    petal.style.textShadow = '0 2px 4px rgba(0,0,0,0.2)'
    
    // 随机初始位置
    resetPetal(petal)
    
    container.value.appendChild(petal)
    particles.push(petal)
  }
}

// 重置花瓣位置
function resetPetal(petal: HTMLDivElement) {
  const style = petalStyles[props.petalStyle] || petalStyles.sakura
  
  petal.style.left = `${Math.random() * 100}%`
  petal.style.top = `-${Math.random() * 100}px`
  petal.style.opacity = `${0.5 + Math.random() * 0.5}`
  petal.style.transform = `rotate(${Math.random() * 360}deg)`
  
  // 存储花瓣的动画数据
  ;(petal as any).speed = 1 + Math.random() * style.speed
  ;(petal as any).drift = (Math.random() - 0.5) * 2
  ;(petal as any).rotationSpeed = (Math.random() - 0.5) * 2
  ;(petal as any).sizeVariation = 0.8 + Math.random() * 0.4
}

// 动画循环
function animate(time: number) {
  if (isPaused || !container.value) {
    animationId = requestAnimationFrame(animate)
    return
  }
  
  const deltaTime = lastTime ? (time - lastTime) / 16 : 1
  lastTime = time
  
  particles.forEach(petal => {
    if (!container.value) return
    
    // 获取当前位置
    const rect = container.value.getBoundingClientRect()
    const currentTop = parseFloat(petal.style.top) || 0
    const currentLeft = parseFloat(petal.style.left) || 0
    
    // 更新位置
    let newTop = currentTop + (petal as any).speed * deltaTime
    let newLeft = currentLeft + (petal as any).drift * deltaTime
    
    // 边界检查
    if (newTop > rect.height + 50) {
      resetPetal(petal)
      return
    }
    
    if (newLeft < -50) newLeft = rect.width + 50
    if (newLeft > rect.width + 50) newLeft = -50
    
    // 更新样式
    petal.style.top = `${newTop}px`
    petal.style.left = `${newLeft}px`
    
    // 旋转
    const currentRotation = parseFloat(petal.style.transform.replace('rotate(', '').replace('deg)', '')) || 0
    const newRotation = currentRotation + (petal as any).rotationSpeed * deltaTime
    petal.style.transform = `rotate(${newRotation}deg) scale(${(petal as any).sizeVariation})`
    
    // 透明度变化
    const opacity = 0.3 + 0.7 * Math.sin(newTop / rect.height * Math.PI)
    petal.style.opacity = opacity.toString()
  })
  
  animationId = requestAnimationFrame(animate)
}

// 开始动画
function startAnimation() {
  if (animationId) {
    cancelAnimationFrame(animationId)
  }
  lastTime = 0
  initParticles()
  animationId = requestAnimationFrame(animate)
}

// 停止动画
function stopAnimation() {
  if (animationId) {
    cancelAnimationFrame(animationId)
    animationId = null
  }
  particles.forEach(p => p.remove())
  particles = []
}

// 设置暂停状态
function setPaused(paused: boolean) {
  isPaused = paused
}

// 更新花瓣颜色
function updateColor(color: string) {
  particles.forEach(petal => {
    petal.style.color = color
  })
}

// 更新花瓣样式
function updateStyle(style: string) {
  const petalStyle = petalStyles[style] || petalStyles.sakura
  particles.forEach((petal, index) => {
    petal.textContent = petalStyle.emojis[index % petalStyle.emojis.length]
    petal.style.fontSize = `${petalStyle.size}px`
    ;(petal as any).speed = 1 + Math.random() * petalStyle.speed
  })
}

// 响应式更新
watch(() => props.enabled, (enabled) => {
  if (enabled) {
    startAnimation()
  } else {
    stopAnimation()
  }
})

watch(() => props.count, () => {
  if (props.enabled) {
    startAnimation()
  }
})

watch(() => props.color, (color) => {
  if (props.enabled) {
    updateColor(color)
  }
})

watch(() => props.petalStyle, (style) => {
  if (props.enabled) {
    updateStyle(style)
  }
})

// 窗口焦点事件
function handleBlur() {
  if (props.blurPause) {
    setPaused(true)
  }
}

function handleFocus() {
  if (props.blurPause) {
    setPaused(false)
  }
}

onMounted(() => {
  if (props.enabled) {
    startAnimation()
  }
  
  window.addEventListener('blur', handleBlur)
  window.addEventListener('focus', handleFocus)
})

onUnmounted(() => {
  stopAnimation()
  window.removeEventListener('blur', handleBlur)
  window.removeEventListener('focus', handleFocus)
})

// 暴露方法供父组件调用
defineExpose({
  setPaused,
  updateColor,
  updateStyle
})
</script>

<style scoped>
.sakura-container {
  position: fixed;
  top: 0;
  left: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
  z-index: 9998;
  overflow: hidden;
}
</style>