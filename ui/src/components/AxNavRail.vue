<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useVersionStore } from '@/stores/version'
import { loaderIcon, UI_ICONS } from '@/utils/mcIcons'
import { FOOTER_NAV, MORE_NAV, PRIMARY_NAV, resolveActiveNav, type NavEntry } from '@/config/navigation'

const route = useRoute()
const versionStore = useVersionStore()

// 导航项来自 @/config/navigation, 与 Ctrl+1~7 共用同一份数据
const installedVersions = computed(() =>
  versionStore.versions.filter((v) => v.installed && !v.dependency_only)
)

const activePath = computed(() => resolveActiveNav(route.path))

/** 「更多」菜单项是否对应当前页面 (工具箱项带 cat/tool 查询参数, 需逐项比对) */
function isMoreItemActive(item: NavEntry): boolean {
  const [path, queryStr] = item.path.split('?')
  if (route.path !== path) return false
  if (!queryStr) return true
  const params = new URLSearchParams(queryStr)
  return Array.from(params.entries()).every(
    ([key, value]) => String(route.query[key] ?? '') === value
  )
}

/** 当前页是否落在「更多」分组里 */
const moreActive = computed(() =>
  MORE_NAV.some((group) => group.items.some((item) => isMoreItemActive(item)))
)

// ===== 顶部导航粘稠滑块 =====
const stackEl = ref<HTMLElement | null>(null)
const slider = ref({ top: 0, height: 0, visible: false })
const sliderReady = ref(false)

function updateSlider() {
  requestAnimationFrame(() => {
    const container = stackEl.value
    if (!container) return
    const el = container.querySelector<HTMLElement>('.ax-rail-btn.is-active')
    if (!el) {
      slider.value = { ...slider.value, visible: false }
      return
    }
    slider.value = {
      top: el.offsetTop,
      height: el.offsetHeight,
      visible: true
    }
    if (!sliderReady.value) {
      requestAnimationFrame(() => (sliderReady.value = true))
    }
  })
}

// ===== 「更多」浮层 =====
const moreOpen = ref(false)
const moreBtnEl = ref<HTMLElement | null>(null)
const moreTop = ref(64)

// 面板贴着导航栏右侧展开, 高度不超过窗口下沿
const moreStyle = computed(() => ({
  top: moreTop.value + 'px',
  maxHeight: `calc(100vh - ${moreTop.value + 60}px)`
}))

function openMore() {
  const btn = moreBtnEl.value
  if (btn) {
    // 面板内容约 640px 高: 下方放不下就整体上移, 保证一屏能读完
    const fits = window.innerHeight - 60 - 640
    moreTop.value = Math.max(8, Math.min(btn.offsetTop, fits))
  }
  moreOpen.value = true
}

function toggleMore() {
  if (moreOpen.value) moreOpen.value = false
  else openMore()
}

function closeMore() {
  moreOpen.value = false
}

function onDocumentPointerDown(event: PointerEvent) {
  if (!moreOpen.value) return
  const target = event.target as Node | null
  if (!target) return
  if (moreBtnEl.value?.contains(target)) return
  const panel = document.querySelector('.ax-more-panel')
  if (panel?.contains(target)) return
  closeMore()
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && moreOpen.value) {
    closeMore()
    event.preventDefault()
  }
}

let observer: ResizeObserver | null = null

watch(
  () => route.path,
  () => {
    closeMore()
    updateSlider()
  }
)

onMounted(() => {
  versionStore.loadVersions().catch(() => {})
  updateSlider()
  if (stackEl.value && typeof ResizeObserver !== 'undefined') {
    observer = new ResizeObserver(() => updateSlider())
    observer.observe(stackEl.value)
  }
  document.addEventListener('pointerdown', onDocumentPointerDown)
  document.addEventListener('keydown', onKeydown)
  window.addEventListener('resize', updateSlider)
})

onUnmounted(() => {
  observer?.disconnect()
  observer = null
  document.removeEventListener('pointerdown', onDocumentPointerDown)
  document.removeEventListener('keydown', onKeydown)
  window.removeEventListener('resize', updateSlider)
})

function versionIcon(loader?: string | null) {
  return loaderIcon(loader)
}
</script>

<template>
  <aside class="ax-nav-rail">
    <nav ref="stackEl" class="ax-rail-stack" aria-label="主导航">
      <span
        class="ax-rail-slider"
        :class="{ ready: sliderReady }"
        :style="{ top: slider.top + 'px', height: slider.height + 'px', opacity: slider.visible ? 1 : 0 }"
        aria-hidden="true"
      ></span>

      <router-link
        v-for="item in PRIMARY_NAV"
        :key="item.path"
        :to="item.path"
        class="ax-rail-btn"
        :class="{ 'is-active': activePath === item.path }"
        :title="`${item.label} (Ctrl+${PRIMARY_NAV.indexOf(item) + 1})`"
        :aria-label="item.label"
      >
        <img :src="item.icon" alt="" class="ax-rail-icon" />
        <span class="ax-rail-label">{{ item.label }}</span>
      </router-link>

      <button
        ref="moreBtnEl"
        type="button"
        class="ax-rail-btn ax-rail-more"
        :class="{ 'is-active': moreActive, 'is-open': moreOpen }"
        title="更多页面"
        aria-haspopup="menu"
        :aria-expanded="moreOpen"
        @click="toggleMore"
      >
        <img :src="UI_ICONS.more" alt="" class="ax-rail-icon" />
        <span class="ax-rail-label">更多</span>
      </button>

      <div class="ax-rail-divider"></div>

      <!-- 快捷实例切换 -->
      <div class="ax-quick-instances">
        <router-link
          v-for="version in installedVersions"
          :key="version.id"
          :to="{ path: '/instance/' + version.id }"
          class="ax-rail-btn ax-quick-btn"
          :title="version.display_name || version.name || version.display_id || version.version_id"
          :aria-label="version.display_name || version.name || version.display_id || version.version_id"
        >
          <img :src="versionIcon(version.mod_loader)" alt="" class="ax-quick-icon" />
        </router-link>
      </div>

      <!-- 固定底部入口: 独立分区, 不参与快捷实例滚动区 -->
      <div class="ax-rail-footer">
        <router-link
          v-for="item in FOOTER_NAV"
          :key="item.path"
          :to="item.path"
          class="ax-rail-btn ax-rail-bottom"
          :class="{ 'is-active': activePath === item.path }"
          :title="item.label"
          :aria-label="item.label"
        >
          <img :src="item.icon" alt="" class="ax-rail-icon" />
          <span class="ax-rail-label">{{ item.label }}</span>
        </router-link>
      </div>
    </nav>

    <!-- 更多页面浮层 -->
    <transition name="ax-more-fade">
      <div
        v-if="moreOpen"
        class="ax-more-panel"
        :style="moreStyle"
        role="menu"
        aria-label="更多页面"
      >
        <div v-for="group in MORE_NAV" :key="group.label" class="ax-more-group">
          <span class="ax-more-group-label">{{ group.label }}</span>
          <router-link
            v-for="item in group.items"
            :key="item.path"
            :to="item.path"
            class="ax-more-item"
            :class="{ active: isMoreItemActive(item) }"
            role="menuitem"
            @click="closeMore"
          >
            <img :src="item.icon" alt="" class="ax-more-icon" />
            <span class="ax-more-text">
              <strong>{{ item.label }}</strong>
              <small v-if="item.hint">{{ item.hint }}</small>
            </span>
          </router-link>
        </div>
      </div>
    </transition>
  </aside>
</template>

<style scoped>
.ax-nav-rail {
  position: relative;
  width: 72px;
  flex-shrink: 0;
  height: 100%;
  padding: 8px 0;
  display: flex;
  justify-content: center;
  background: var(--surface-2);
  border-right: 1px solid var(--surface-5);
  overflow: visible;
  z-index: 20;
}

.ax-rail-stack {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  width: 100%;
  height: 100%;
  overflow: hidden;
}

.ax-rail-slider {
  position: absolute;
  left: 4px;
  width: 64px;
  border-radius: var(--radius-md);
  /* 白字/白图标承载色用 --primary-dark, 保证 11px 标签对比度 */
  background: var(--primary-dark);
  opacity: 0;
  z-index: 0;
  pointer-events: none;
}

.ax-rail-slider.ready {
  /* 弹性缓动: 起步快、到位轻微回弹, 避免"另一个方块慢慢挪过去"的迟滞感 */
  transition:
    top var(--dur-control) cubic-bezier(0.34, 1.45, 0.64, 1),
    height var(--dur-control) cubic-bezier(0.34, 1.45, 0.64, 1),
    opacity 90ms ease;
}

.ax-rail-btn {
  position: relative;
  z-index: 1;
  width: 64px;
  height: 56px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 3px;
  border: none;
  border-radius: var(--radius-md);
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  text-decoration: none;
  cursor: pointer;
  transition: background-color var(--dur-control) var(--ease-fluid),
    transform var(--dur-fast) var(--ease-fluid);
}

.ax-rail-btn:hover {
  background: var(--surface-4);
}

.ax-rail-btn:active {
  transform: scale(0.96);
}

.ax-rail-btn.is-open {
  background: var(--surface-4);
}

.ax-rail-icon {
  width: 22px;
  height: 22px;
  object-fit: contain;
  /* 线稿图标跟随主题色 */
  filter: var(--ax-icon-filter, none);
  transition: filter var(--dur-fast) ease;
}

.ax-rail-label {
  font-size: 11px;
  line-height: 1.2;
  font-weight: 600;
  letter-spacing: 0;
  color: var(--text-muted);
  white-space: nowrap;
  transition: color var(--dur-fast) ease;
}

.ax-rail-btn:hover .ax-rail-icon {
  filter: var(--ax-icon-filter-hover, var(--ax-icon-filter, none));
}

.ax-rail-btn:hover .ax-rail-label {
  color: var(--text-primary);
}

/* 激活项: 主题色底 + 白色线稿与标签 */
.ax-rail-btn.is-active .ax-rail-icon {
  filter: brightness(0) invert(1);
  animation: ax-icon-pop 260ms cubic-bezier(0.34, 1.56, 0.64, 1);
}

.ax-rail-btn.is-active .ax-rail-label {
  color: #fff;
}

@keyframes ax-icon-pop {
  0% {
    transform: scale(0.82);
  }
  55% {
    transform: scale(1.08);
  }
  100% {
    transform: scale(1);
  }
}

:global(.dark) .ax-rail-icon {
  --ax-icon-filter: invert(1);
  --ax-icon-filter-hover: invert(1);
}

.ax-rail-divider {
  width: 32px;
  height: 1px;
  flex-shrink: 0;
  margin: 6px 0;
  background: var(--surface-5);
}

/* 三段式导航: 主菜单 / 可滚动快捷实例区 / 固定底部入口
   快捷区独占剩余高度并滚动, 底部入口始终完整可见, 不再与快捷图标重叠 */
.ax-quick-instances {
  flex: 1 1 0;
  min-height: 0;
  width: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  overflow-x: hidden;
  overflow-y: auto;
  /* 细滚动条作为"还有更多实例"的可见提示 */
  scrollbar-width: thin;
  scrollbar-color: var(--surface-5) transparent;
  overscroll-behavior: contain;
}

.ax-quick-instances::-webkit-scrollbar {
  width: 4px;
}

.ax-quick-instances::-webkit-scrollbar-thumb {
  background: var(--surface-5);
  border-radius: 999px;
}

.ax-quick-instances::-webkit-scrollbar-track {
  background: transparent;
}

.ax-rail-footer {
  flex-shrink: 0;
  width: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  padding-top: 2px;
}

.ax-quick-btn {
  height: 48px;
  padding: 0;
}

.ax-quick-icon {
  width: 32px;
  height: 32px;
  object-fit: contain;
  image-rendering: pixelated;
}

.ax-rail-bottom {
  margin-top: 2px;
}

/* ===== 更多页面浮层 ===== */
.ax-more-panel {
  position: absolute;
  left: calc(100% - 6px);
  width: 272px;
  padding: 6px;
  overflow-y: auto;
  overscroll-behavior: contain;
  background: var(--surface-4);
  border: 1px solid var(--surface-5);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-lg);
  z-index: 100;
}

.ax-more-group + .ax-more-group {
  margin-top: 4px;
  padding-top: 6px;
  border-top: 1px solid var(--surface-5);
}

.ax-more-group-label {
  display: block;
  padding: 4px 10px 2px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-muted);
}

.ax-more-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 10px;
  border-radius: var(--ctl-radius);
  color: var(--text-primary);
  text-decoration: none;
  transition: background-color var(--dur-fast) ease;
}

.ax-more-item:hover {
  background: var(--surface-3);
}

.ax-more-item.active {
  background: var(--accent-soft);
}

.ax-more-item.active strong {
  color: var(--primary);
}

.ax-more-icon {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  object-fit: contain;
  filter: var(--ax-icon-filter, none);
  opacity: 0.85;
}

:global(.dark) .ax-more-icon {
  --ax-icon-filter: invert(1);
}

.ax-more-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.35;
}

.ax-more-text strong {
  font-size: 13px;
  font-weight: 600;
}

.ax-more-text small {
  font-size: 11px;
  color: var(--text-muted);
}

.ax-more-fade-enter-active,
.ax-more-fade-leave-active {
  transition: opacity var(--dur-fast) ease, transform var(--dur-fast) var(--ease-fluid);
}

/* 矮窗口 (最小 600px 高) 下压缩行高, 保证 8 个导航项 + 底部入口全部可见 */
@media (max-height: 720px) {
  .ax-rail-btn {
    height: 46px;
    gap: 1px;
  }

  .ax-rail-icon {
    width: 20px;
    height: 20px;
  }

  .ax-rail-label {
    font-size: 10.5px;
  }

  .ax-quick-btn {
    height: 40px;
  }

  .ax-quick-icon {
    width: 28px;
    height: 28px;
  }
}

.ax-more-fade-enter-from,
.ax-more-fade-leave-to {
  opacity: 0;
  transform: translateX(-4px);
}

@media (prefers-reduced-motion: reduce) {
  .ax-rail-slider.ready,
  .ax-more-fade-enter-active,
  .ax-more-fade-leave-active {
    transition: none;
  }
}
</style>
