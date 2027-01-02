<script setup lang="ts">
import { computed, markRaw, onMounted, onUnmounted, reactive, ref, type Component } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  completeOnboarding,
  markOnboardingStepDone,
  onboardingCompletedSteps
} from '@/utils/onboarding'
import OnboardingArt from './parts/OnboardingArt.vue'
import AccountStep from './steps/AccountStep.vue'
import ImportStep from './steps/ImportStep.vue'
import JavaStep from './steps/JavaStep.vue'
import AppearanceStep from './steps/AppearanceStep.vue'
import LayoutStep from './steps/LayoutStep.vue'
import WelcomeStep from './steps/WelcomeStep.vue'

const emit = defineEmits<{
  (e: 'finish'): void
}>()

type StepLayout = 'card' | 'hero'

interface StepDefinition {
  id: string
  label: string
  title: string
  description?: string
  layout: StepLayout
  skippable: boolean
  component: Component
  art?: 'account' | 'import' | 'java' | 'layout' | 'appearance'
}

const steps: StepDefinition[] = [
  {
    id: 'account',
    label: '账号',
    title: '选择一个账号',
    description: '添加正版、皮肤站或离线账号，之后也可以随时在「账号」页管理。',
    layout: 'card',
    skippable: true,
    component: markRaw(AccountStep),
    art: 'account'
  },
  {
    id: 'import',
    label: '导入',
    title: '导入已有游戏数据',
    description: '导入整合包或版本归档，也可以先跳过，稍后再安装版本。',
    layout: 'card',
    skippable: true,
    component: markRaw(ImportStep),
    art: 'import'
  },
  {
    id: 'java',
    label: 'Java',
    title: '准备 Java 运行时',
    description: '选择本机已有 Java，或直接下载一个由启动器管理的运行时。',
    layout: 'card',
    skippable: true,
    component: markRaw(JavaStep),
    art: 'java'
  },
  {
    id: 'layout',
    label: '布局',
    title: '选择界面布局',
    description: '三套布局功能一致，只是导航位置与信息密度不同；随时可以在「设置 → 外观」里换。',
    layout: 'card',
    skippable: false,
    component: markRaw(LayoutStep),
    art: 'layout'
  },
  {
    id: 'appearance',
    label: '外观',
    title: '让启动器更像你',
    description: '选择首页布局和明暗主题，所有选项之后都能在设置中修改。',
    layout: 'card',
    skippable: false,
    component: markRaw(AppearanceStep),
    art: 'appearance'
  },
  {
    id: 'welcome',
    label: '完成',
    title: '准备就绪',
    layout: 'hero',
    skippable: false,
    component: markRaw(WelcomeStep)
  }
]

const cardSteps = steps.filter((step) => step.layout === 'card')

function initialIndex() {
  const done = onboardingCompletedSteps.value
  for (let i = 0; i < steps.length; i += 1) {
    const entry = steps[i]
    if (!done.includes(entry.id)) return i
  }
  return steps.length - 1
}

const index = ref(initialIndex())
const direction = ref<'forward' | 'back'>('forward')

interface StepState {
  busy: boolean
  ready: boolean
  changed: boolean
}

const stepStates = reactive(new Map<string, StepState>())

const step = computed(() => steps[Math.min(index.value, steps.length - 1)])
const isLast = computed(() => index.value >= steps.length - 1)
const isHero = computed(() => step.value.layout === 'hero')
const state = computed<StepState>(
  () => stepStates.get(step.value.id) ?? { busy: false, ready: true, changed: false }
)
const skipping = computed(() => step.value.skippable && !state.value.changed)

const isMaximized = ref(false)
let unlistenResize: (() => void) | null = null

function patchState(id: string, patch: Partial<StepState>) {
  stepStates.set(id, { busy: false, ready: true, changed: false, ...stepStates.get(id), ...patch })
}

function setBusy(id: string, busy: boolean) {
  patchState(id, { busy })
}

function setReady(id: string, ready: boolean) {
  patchState(id, { ready })
}

function markChanged(id: string) {
  patchState(id, { changed: true })
  markOnboardingStepDone(id)
}

function railState(entry: StepDefinition) {
  const position = steps.indexOf(entry)
  if (position === index.value) return 'current'
  return position < index.value ? 'done' : 'upcoming'
}

function advance() {
  if (state.value.busy) return
  markOnboardingStepDone(step.value.id)
  if (isLast.value) {
    finish()
    return
  }
  direction.value = 'forward'
  index.value += 1
}

function goBack() {
  if (state.value.busy || index.value === 0) return
  direction.value = 'back'
  index.value -= 1
}

function finish() {
  completeOnboarding()
  emit('finish')
}

async function minimizeWindow() {
  try {
    await getCurrentWindow().minimize()
  } catch {
    // 浏览器环境
  }
}

async function toggleMaximize() {
  try {
    const win = getCurrentWindow()
    const maximized = await win.isMaximized()
    if (maximized) await win.unmaximize()
    else await win.maximize()
    isMaximized.value = !maximized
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

onMounted(async () => {
  try {
    const win = getCurrentWindow()
    isMaximized.value = await win.isMaximized()
    unlistenResize = await win.onResized(async () => {
      try {
        isMaximized.value = await win.isMaximized()
      } catch {
        // 忽略
      }
    })
  } catch {
    // 浏览器环境
  }
})

onUnmounted(() => {
  unlistenResize?.()
  unlistenResize = null
})
</script>

<template>
  <div class="onboarding-root" role="dialog" aria-modal="true" aria-label="Zest To You 初始设置">
    <div class="onboarding-backdrop" aria-hidden="true">
      <span class="glow glow-a"></span>
      <span class="glow glow-b"></span>
    </div>

    <header class="onboarding-titlebar" data-tauri-drag-region>
      <div class="titlebar-left" data-tauri-drag-region>
        <img src="/icon.ico" alt="" class="titlebar-logo" />
        <span class="titlebar-name">Zest To You</span>
      </div>
      <ol v-if="!isHero" class="step-rail" aria-label="设置进度">
        <li
          v-for="entry in cardSteps"
          :key="entry.id"
          class="rail-item"
          :data-state="railState(entry)"
          :aria-current="railState(entry) === 'current' ? 'step' : undefined"
        >
          <i v-if="railState(entry) === 'done'" class="pi pi-check rail-icon"></i>
          <span v-else class="rail-dot"></span>
          {{ entry.label }}
        </li>
      </ol>
      <span v-else class="rail-spacer"></span>
      <div class="titlebar-right" data-tauri-drag-region-exclude>
        <button class="window-btn" title="最小化" @click="minimizeWindow">
          <i class="pi pi-minus"></i>
        </button>
        <button class="window-btn" :title="isMaximized ? '还原' : '最大化'" @click="toggleMaximize">
          <i :class="isMaximized ? 'pi pi-window-restore' : 'pi pi-window-maximize'"></i>
        </button>
        <button class="window-btn close" title="关闭" @click="closeWindow">
          <i class="pi pi-times"></i>
        </button>
      </div>
    </header>

    <main class="onboarding-main">
      <Transition name="stage" mode="out-in">
        <section v-if="!isHero" key="card" class="onboarding-card">
          <div class="art-panel" aria-hidden="true">
            <Transition name="art" mode="out-in">
              <OnboardingArt v-if="step.art" :key="step.id" :variant="step.art" />
            </Transition>
          </div>
          <div class="step-panel">
            <Transition :name="`slide-${direction}`" mode="out-in">
              <div :key="step.id" class="step-inner">
                <div class="step-heading">
                  <h1 class="step-title">{{ step.title }}</h1>
                  <p v-if="step.description" class="step-subtitle">{{ step.description }}</p>
                </div>
                <div class="step-scroll">
                  <component
                    :is="step.component"
                    @changed="markChanged(step.id)"
                    @busy="setBusy(step.id, $event)"
                    @ready="setReady(step.id, $event)"
                  />
                </div>
              </div>
            </Transition>
            <footer class="step-footer">
              <button
                v-if="index > 0"
                type="button"
                class="btn btn-quiet"
                :disabled="state.busy"
                @click="goBack"
              >
                <i class="pi pi-arrow-left"></i>
                返回
              </button>
              <span class="footer-spacer"></span>
              <button
                v-if="step.skippable || state.ready"
                type="button"
                class="btn"
                :class="skipping ? 'btn-quiet' : 'btn-primary'"
                :disabled="state.busy"
                @click="advance"
              >
                <i v-if="state.busy" class="pi pi-spin pi-spinner"></i>
                {{ skipping ? '跳过' : isLast ? '完成' : '下一步' }}
                <i v-if="!state.busy" class="pi pi-arrow-right"></i>
              </button>
              <button v-else type="button" class="btn" disabled>
                {{ isLast ? '完成' : '下一步' }}
                <i class="pi pi-arrow-right"></i>
              </button>
            </footer>
          </div>
        </section>
        <section v-else key="hero" class="onboarding-hero">
          <component :is="step.component" @finish="finish" />
        </section>
      </Transition>
    </main>
  </div>
</template>

<style scoped>
.onboarding-root {
  position: fixed;
  inset: 0;
  z-index: 95;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--bg-primary);
  color: var(--text-primary);
}

/* 深色主题: 引导页用上深下浅的底色, 卡片抬一档, 避免整屏一片黑 */
html.dark .onboarding-root {
  background: var(--app-bg);
}

html.dark .onboarding-card {
  background: var(--surface-2);
  border-color: var(--surface-5);
}

.onboarding-backdrop {
  position: absolute;
  inset: 0;
  overflow: hidden;
  pointer-events: none;
}

.glow {
  position: absolute;
  width: 60vmax;
  height: 60vmax;
  border-radius: 50%;
  filter: blur(90px);
  opacity: 0.5;
  animation: glow-drift 24s ease-in-out infinite alternate;
}

.glow-a {
  top: -30vmax;
  left: -18vmax;
  background: radial-gradient(circle, var(--accent-soft), transparent 65%);
}

.glow-b {
  right: -22vmax;
  bottom: -34vmax;
  background: radial-gradient(
    circle,
    color-mix(in srgb, var(--primary) 22%, transparent),
    transparent 65%
  );
  animation-delay: -12s;
}

@keyframes glow-drift {
  from {
    transform: translate3d(0, 0, 0) scale(1);
  }
  to {
    transform: translate3d(6vmax, 4vmax, 0) scale(1.08);
  }
}

/* ===== 顶部标题栏 ===== */
.onboarding-titlebar {
  position: relative;
  z-index: 1;
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  align-items: center;
  height: 48px;
  flex-shrink: 0;
  padding-left: 16px;
  -webkit-app-region: drag;
}

.titlebar-left {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.titlebar-logo {
  width: 22px;
  height: 22px;
  object-fit: contain;
}

.titlebar-name {
  font-size: 0.84rem;
  font-weight: 600;
  color: var(--text-secondary);
}

.titlebar-right {
  display: flex;
  align-items: center;
  gap: 4px;
  justify-content: flex-end;
  padding-right: 8px;
  -webkit-app-region: no-drag;
}

.window-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 30px;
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

.step-rail {
  display: flex;
  align-items: center;
  gap: 4px;
  margin: 0;
  padding: 0;
  list-style: none;
  -webkit-app-region: drag;
}

.rail-item {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 12px;
  border-radius: 999px;
  font-size: 0.8rem;
  font-weight: 500;
  color: var(--text-muted);
  transition: color 0.2s ease, background-color 0.2s ease;
}

.rail-item[data-state='current'] {
  background: var(--accent-soft);
  color: var(--text-primary);
}

.rail-item[data-state='done'] {
  color: var(--primary);
}

.rail-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: currentColor;
  opacity: 0.6;
}

.rail-icon {
  font-size: 0.7rem;
}

/* ===== 主体 ===== */
.onboarding-main {
  position: relative;
  z-index: 1;
  display: flex;
  flex: 1;
  min-height: 0;
  align-items: center;
  justify-content: center;
  padding: 0 2rem 2.5rem;
}

.onboarding-card {
  display: grid;
  grid-template-columns: minmax(0, 0.85fr) minmax(0, 1.15fr);
  width: min(68rem, 100%);
  height: min(44rem, calc(100dvh - 6rem));
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  background: var(--bg-secondary);
  box-shadow: 0 24px 60px -32px rgb(0 0 0 / 0.45);
}

.art-panel {
  position: relative;
  overflow: hidden;
  background:
    radial-gradient(
      120% 90% at 30% 20%,
      color-mix(in srgb, var(--primary) 16%, transparent),
      transparent 70%
    ),
    var(--bg-primary);
}

.step-panel {
  display: flex;
  flex-direction: column;
  min-height: 0;
  padding: 2.5rem 2.5rem 2rem;
}

.step-inner {
  display: flex;
  flex: 1;
  min-height: 0;
  flex-direction: column;
  gap: 1.4rem;
}

.step-heading {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.step-title {
  margin: 0;
  font-size: 1.75rem;
  font-weight: 600;
  line-height: 1.15;
  color: var(--text-primary);
}

.step-subtitle {
  margin: 0;
  font-size: 0.95rem;
  color: var(--text-secondary);
}

.step-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  margin: 0 -0.5rem;
  padding: 0 0.5rem;
  scrollbar-width: thin;
}

.step-footer {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding-top: 1.2rem;
}

.footer-spacer {
  flex: 1;
}

.btn {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  padding: 0.55rem 1.1rem;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  background: var(--bg-tertiary);
  color: var(--text-primary);
  font-size: 0.88rem;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, transform 0.15s ease;
}

.btn:hover:not(:disabled) {
  background: var(--bg-primary);
  border-color: var(--border);
}

.btn:active:not(:disabled) {
  transform: scale(0.98);
}

.btn-primary {
  background: var(--primary-dark);
  color: #fff;
}

.btn-primary:hover:not(:disabled) {
  background: var(--primary-dark);
  border-color: transparent;
}

.btn-quiet {
  background: transparent;
  color: var(--text-secondary);
}

.btn-quiet:hover:not(:disabled) {
  background: var(--bg-tertiary);
  border-color: transparent;
  color: var(--text-primary);
}

.btn:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.onboarding-hero {
  display: flex;
  width: 100%;
  height: 100%;
}

/* ===== 过渡动画 ===== */
.stage-enter-active,
.stage-leave-active {
  transition: opacity 0.32s ease, transform 0.42s cubic-bezier(0.22, 1, 0.36, 1);
}

.stage-enter-from {
  opacity: 0;
  transform: translateY(16px) scale(0.98);
}

.stage-leave-to {
  opacity: 0;
  transform: scale(0.98);
}

.art-enter-active,
.art-leave-active {
  transition: opacity 0.26s ease, transform 0.42s cubic-bezier(0.22, 1, 0.36, 1);
}

.art-enter-from {
  opacity: 0;
  transform: scale(0.94);
}

.art-leave-to {
  opacity: 0;
  transform: scale(1.04);
}

.slide-forward-enter-active,
.slide-forward-leave-active,
.slide-back-enter-active,
.slide-back-leave-active {
  transition: opacity 0.2s ease, transform 0.3s cubic-bezier(0.22, 1, 0.36, 1);
}

.slide-forward-enter-from,
.slide-back-leave-to {
  opacity: 0;
  transform: translateX(24px);
}

.slide-forward-leave-to,
.slide-back-enter-from {
  opacity: 0;
  transform: translateX(-24px);
}

@media (prefers-reduced-motion: reduce) {
  .glow,
  .stage-enter-active,
  .stage-leave-active,
  .art-enter-active,
  .art-leave-active,
  .slide-forward-enter-active,
  .slide-forward-leave-active,
  .slide-back-enter-active,
  .slide-back-leave-active {
    animation: none;
    transition: none;
  }
}

/* 窄窗口: 隐藏插画面板, 保证表单可用 (启动器最小宽度 800px 时仍保留插画) */
@media (max-width: 720px) {
  .onboarding-card {
    grid-template-columns: minmax(0, 1fr);
  }

  .art-panel {
    display: none;
  }
}
</style>
