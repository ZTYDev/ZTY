<script setup lang="ts">
import { computed } from 'vue'
import { useTheme, type Theme } from '@/composables/useTheme'
import { setHomeLayout, useHomeLayout, type HomeLayoutMode } from '@/utils/homeLayout'
import LauncherSketch from '../parts/LauncherSketch.vue'

const emit = defineEmits<{
  (e: 'changed'): void
  (e: 'busy', value: boolean): void
}>()

const { theme, setTheme } = useTheme()
const { homeLayout } = useHomeLayout()

const themeOptions: { value: Theme; label: string }[] = [
  { value: 'light', label: '浅色' },
  { value: 'dark', label: '深色' },
  { value: 'system', label: '跟随系统' }
]

const layoutOptions: { value: HomeLayoutMode; label: string; detail: string }[] = [
  { value: 'standard', label: '标准', detail: '问候语与信息卡片，一眼看到版本、账号和系统状态。' },
  { value: 'minimal', label: '极简', detail: '只保留问候语和一个启动按钮，专注进入游戏。' }
]

const selectedTheme = computed(() => theme.value)
const selectedLayout = computed(() => homeLayout.value)

async function chooseTheme(value: Theme) {
  if (theme.value === value) return
  try {
    localStorage.setItem('zty-theme', value)
  } catch {
    // 忽略存储失败
  }
  window.dispatchEvent(new CustomEvent('zty-theme-changed', { detail: value }))
  await setTheme(value)
  emit('changed')
}

function chooseLayout(value: HomeLayoutMode) {
  if (homeLayout.value === value) return
  setHomeLayout(value)
  emit('changed')
}
</script>

<template>
  <div class="step-stack">
    <section class="step-section">
      <h2 class="step-heading">首页布局</h2>
      <p class="step-desc">之后可以在「设置 → 个性化」中随时切换。</p>
      <div class="layout-grid" role="radiogroup" aria-label="首页布局">
        <button
          v-for="option in layoutOptions"
          :key="option.value"
          type="button"
          role="radio"
          class="layout-tile"
          :class="{ selected: selectedLayout === option.value }"
          :aria-checked="selectedLayout === option.value"
          @click="chooseLayout(option.value)"
        >
          <span class="layout-preview">
            <LauncherSketch :layout="option.value" />
          </span>
          <span class="layout-meta">
            <span class="layout-title">{{ option.label }}</span>
            <span class="layout-detail">{{ option.detail }}</span>
          </span>
          <i
            v-if="selectedLayout === option.value"
            class="pi pi-check layout-check"
          ></i>
        </button>
      </div>
    </section>

    <section class="step-section">
      <h2 class="step-heading">颜色主题</h2>
      <p class="step-desc">启动器的主题色保持不变，这里只调整明暗模式。</p>
      <div class="theme-grid" role="radiogroup" aria-label="颜色主题">
        <button
          v-for="option in themeOptions"
          :key="option.value"
          type="button"
          role="radio"
          class="theme-tile"
          :class="{ selected: selectedTheme === option.value }"
          :aria-checked="selectedTheme === option.value"
          @click="chooseTheme(option.value)"
        >
          <span class="theme-swatch" :class="`swatch-${option.value}`" aria-hidden="true">
            <span class="swatch-bar"></span>
            <span class="swatch-panel"></span>
          </span>
          <span class="theme-label">{{ option.label }}</span>
          <i
            v-if="selectedTheme === option.value"
            class="pi pi-check theme-check"
          ></i>
        </button>
      </div>
    </section>

    <p class="step-note">
      <i class="pi pi-info-circle"></i>
      颜色主题与首页布局都会立即生效，也可以之后在设置中修改。
    </p>
  </div>
</template>

<style scoped>
.step-stack {
  display: flex;
  flex-direction: column;
  gap: 1.4rem;
}

.step-section {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.step-heading {
  margin: 0;
  font-size: 1rem;
  font-weight: 600;
  color: var(--text-primary);
}

.step-desc {
  margin: 0;
  font-size: 0.86rem;
  color: var(--text-secondary);
}

.layout-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.6rem;
  margin-top: 0.25rem;
}

.layout-tile {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  padding: 0.6rem;
  border: 2px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  text-align: left;
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.layout-tile:hover {
  border-color: color-mix(in srgb, var(--primary) 40%, var(--border));
}

.layout-tile.selected {
  border-color: var(--primary);
  background: var(--accent-soft);
}

.layout-preview {
  display: block;
  overflow: hidden;
  border-radius: var(--ctl-radius);
  box-shadow: 0 4px 14px -8px rgb(0 0 0 / 0.35);
}

.layout-meta {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 0 0.15rem 0.1rem;
}

.layout-title {
  font-size: 0.88rem;
  font-weight: 600;
  color: var(--text-primary);
}

.layout-detail {
  font-size: 0.76rem;
  line-height: 1.45;
  color: var(--text-secondary);
}

.layout-check {
  position: absolute;
  top: 0.9rem;
  right: 0.9rem;
  padding: 3px;
  border-radius: 50%;
  background: var(--primary);
  color: #fff;
  font-size: 0.7rem;
}

.theme-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0.6rem;
  margin-top: 0.25rem;
}

.theme-tile {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  padding: 0.55rem;
  border: 2px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.theme-tile:hover {
  border-color: color-mix(in srgb, var(--primary) 40%, var(--border));
}

.theme-tile.selected {
  border-color: var(--primary);
  background: var(--accent-soft);
}

.theme-swatch {
  display: flex;
  gap: 4px;
  height: 42px;
  padding: 5px;
  border-radius: var(--ctl-radius);
  overflow: hidden;
}

.swatch-light {
  background: #f5f7fb;
}

.swatch-dark {
  background: #101827;
}

.swatch-system {
  background: linear-gradient(90deg, #f5f7fb 50%, #101827 50%);
}

.swatch-bar {
  width: 8px;
  border-radius: 4px;
  background: var(--primary);
  opacity: 0.8;
}

.swatch-panel {
  flex: 1;
  border-radius: 5px;
  background: color-mix(in srgb, var(--primary) 14%, transparent);
  border: 1px solid color-mix(in srgb, var(--primary) 28%, transparent);
}

.theme-label {
  font-size: 0.8rem;
  font-weight: 600;
  color: var(--text-primary);
  text-align: left;
}

.theme-check {
  position: absolute;
  top: 0.7rem;
  right: 0.7rem;
  font-size: 0.78rem;
  color: var(--primary);
}

.step-note {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  margin: 0;
  font-size: 0.78rem;
  color: var(--text-secondary);
}
</style>
