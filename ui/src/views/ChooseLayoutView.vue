<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { getCurrentWindow } from '@tauri-apps/api/window'
import LayoutSketch from '@/components/LayoutSketch.vue'
import { UI_LAYOUT_OPTIONS, setUiLayout, type UiLayoutMode } from '@/utils/uiLayout'

/**
 * 首次打开启动器时先选界面布局, 选完立即进入对应外壳。
 *
 * 引导流程（账号 / Java / 外观）在选完布局之后才开始, 所以这里不读引导状态。
 */
const router = useRouter()

const entering = ref<UiLayoutMode | null>(null)

// 默认高亮美西螈: 它是当前已经打磨过的默认界面
const preview = ref<UiLayoutMode>('axolotl')

function previewOf(value: UiLayoutMode) {
  preview.value = value
}

function confirm(value: UiLayoutMode) {
  if (entering.value) return
  entering.value = value
  setUiLayout(value)
  // 布局切换会重建外壳, 下一帧再跳转, 让按钮的按下反馈先完成
  window.setTimeout(() => {
    router.replace('/')
  }, 120)
}

async function minimizeWindow() {
  try {
    await getCurrentWindow().minimize()
  } catch {
    // 浏览器环境
  }
}

async function closeWindow() {
  try {
    await getCurrentWindow().close()
  } catch {
    // 浏览器环境
  }
}
</script>

<template>
  <div class="choose-layout-root">
    <div class="choose-backdrop" aria-hidden="true">
      <span class="glow glow-a"></span>
      <span class="glow glow-b"></span>
    </div>

    <header class="choose-titlebar" data-tauri-drag-region>
      <div class="title-left" data-tauri-drag-region>
        <img src="/logo-small.png" alt="" class="title-logo" />
        <span class="title-name">Zest To You</span>
      </div>
      <div class="title-right" data-tauri-drag-region-exclude>
        <button class="window-btn" title="最小化" @click="minimizeWindow">
          <i class="pi pi-minus"></i>
        </button>
        <button class="window-btn close" title="关闭" @click="closeWindow">
          <i class="pi pi-times"></i>
        </button>
      </div>
    </header>

    <main class="choose-main">
      <div class="choose-head">
        <span class="choose-kicker">第一次启动</span>
        <h1 class="choose-title">选择你喜欢的界面布局</h1>
        <p class="choose-subtitle">
          三套布局功能完全一致，只是导航位置与信息密度不同。选完就会立刻切换，之后也能在「设置 → 外观」里随时改动。
        </p>
      </div>

      <div class="layout-gallery" role="radiogroup" aria-label="界面布局">
        <button
          v-for="option in UI_LAYOUT_OPTIONS"
          :key="option.value"
          type="button"
          role="radio"
          class="layout-card"
          :class="{ active: preview === option.value, entering: entering === option.value }"
          :aria-checked="preview === option.value"
          @mouseenter="previewOf(option.value)"
          @focus="previewOf(option.value)"
          @click="confirm(option.value)"
        >
          <span class="layout-shot">
            <LayoutSketch :mode="option.value" />
          </span>
          <span class="layout-info">
            <span class="layout-name">{{ option.label }}</span>
            <span class="layout-detail">{{ option.detail }}</span>
          </span>
          <span v-if="preview === option.value" class="layout-badge">
            <i v-if="entering === option.value" class="pi pi-spin pi-spinner"></i>
            <i v-else class="pi pi-check"></i>
            {{ entering === option.value ? '正在切换' : '点击使用这套' }}
          </span>
        </button>
      </div>

      <p class="choose-note">
        <i class="pi pi-info-circle"></i>
        ZTY 与 PCL 两套布局仍在打磨中，遇到问题可以随时切回美西螈。
      </p>
    </main>
  </div>
</template>

<style scoped>
.choose-layout-root {
  position: fixed;
  inset: 0;
  z-index: 96;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--bg-primary);
  color: var(--text-primary);
}

.choose-backdrop {
  position: absolute;
  inset: 0;
  overflow: hidden;
  pointer-events: none;
}

.glow {
  position: absolute;
  width: 56vmax;
  height: 56vmax;
  border-radius: 50%;
  filter: blur(90px);
  opacity: 0.45;
  animation: choose-drift 26s ease-in-out infinite alternate;
}

.glow-a {
  top: -28vmax;
  left: -16vmax;
  background: radial-gradient(circle, var(--accent-soft), transparent 65%);
}

.glow-b {
  right: -20vmax;
  bottom: -30vmax;
  background: radial-gradient(
    circle,
    color-mix(in srgb, var(--primary) 20%, transparent),
    transparent 65%
  );
  animation-delay: -13s;
}

@keyframes choose-drift {
  from { transform: translate3d(0, 0, 0) scale(1); }
  to { transform: translate3d(5vmax, 3vmax, 0) scale(1.06); }
}

.choose-titlebar {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 48px;
  flex-shrink: 0;
  padding-left: 16px;
  -webkit-app-region: drag;
}

.title-left {
  display: flex;
  align-items: center;
  gap: 8px;
}

.title-logo {
  width: 22px;
  height: 22px;
  object-fit: contain;
}

.title-name {
  font-size: 0.84rem;
  font-weight: 600;
  color: var(--text-secondary);
}

.title-right {
  display: flex;
  align-items: center;
  gap: 4px;
  padding-right: 8px;
  -webkit-app-region: no-drag;
}

.window-btn {
  width: 32px;
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.window-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.window-btn.close:hover {
  background: var(--danger);
  color: #fff;
}

.window-btn i {
  font-size: 12px;
}

.choose-main {
  position: relative;
  z-index: 1;
  display: flex;
  flex: 1;
  min-height: 0;
  flex-direction: column;
  gap: 1.6rem;
  align-items: center;
  justify-content: center;
  padding: 0 2rem 3rem;
  overflow-y: auto;
}

.choose-head {
  max-width: 46rem;
  text-align: center;
}

.choose-kicker {
  display: inline-block;
  margin-bottom: 0.6rem;
  padding: 3px 10px;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--primary);
  font-size: 0.72rem;
  font-weight: 700;
  letter-spacing: 0.06em;
}

.choose-title {
  margin: 0;
  font-size: 1.85rem;
  font-weight: 650;
  line-height: 1.2;
  color: var(--text-primary);
}

.choose-subtitle {
  margin: 0.7rem 0 0;
  font-size: 0.92rem;
  line-height: 1.65;
  color: var(--text-secondary);
}

.layout-gallery {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 1rem;
  width: min(66rem, 100%);
}

.layout-card {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
  padding: 0.75rem;
  border: 2px solid var(--border);
  border-radius: var(--panel-radius);
  background: var(--bg-secondary);
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition: border-color 0.18s ease, background-color 0.18s ease, transform 0.18s ease,
    box-shadow 0.18s ease;
}

.layout-card:hover {
  border-color: color-mix(in srgb, var(--primary) 45%, var(--border));
  transform: translateY(-2px);
}

.layout-card.active {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--primary) 6%, var(--bg-secondary));
  box-shadow: 0 18px 40px -28px color-mix(in srgb, var(--primary) 70%, transparent);
}

.layout-card.entering {
  transform: scale(0.995);
}

.layout-shot {
  display: block;
  overflow: hidden;
  border-radius: var(--card-radius);
  box-shadow: 0 6px 18px -12px rgb(0 0 0 / 0.45);
}

.layout-info {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 0 0.25rem;
}

.layout-name {
  font-size: 1rem;
  font-weight: 700;
  color: var(--text-primary);
}

.layout-detail {
  font-size: 0.8rem;
  line-height: 1.5;
  color: var(--text-secondary);
}

.layout-badge {
  position: absolute;
  top: 0.9rem;
  right: 0.9rem;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 9px;
  border-radius: 999px;
  background: var(--primary-dark);
  color: #fff;
  font-size: 0.7rem;
  font-weight: 600;
  white-space: nowrap;
}

.layout-badge i {
  font-size: 0.66rem;
}

.choose-note {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  margin: 0;
  font-size: 0.78rem;
  color: var(--text-muted);
}

@media (max-width: 900px) {
  .layout-gallery {
    grid-template-columns: minmax(0, 1fr);
  }

  .choose-main {
    justify-content: flex-start;
    padding-top: 1rem;
  }
}

@media (prefers-reduced-motion: reduce) {
  .glow,
  .layout-card {
    animation: none;
    transition: none;
  }
}
</style>
