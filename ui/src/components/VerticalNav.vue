<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { pageTransitionDuration } from '@/utils/pageTransition'

export interface VerticalNavEntry {
  key: string
  label: string
  icon?: string
  iconImg?: string
  kind: 'tool' | 'page'
  path?: string
}

export interface VerticalNavChild {
  id: string
  label: string
  iconImg?: string
  icon?: string
  count?: number
  entries?: VerticalNavEntry[]
}

export interface VerticalNavItem {
  path: string
  label: string
  iconImg?: string
  icon?: string
  children?: VerticalNavChild[]
}

const props = withDefaults(
  defineProps<{
    items: VerticalNavItem[]
    bottomItems?: VerticalNavItem[]
    /** full: 图标 + 名称; compact: 仅图标 */
    mode?: 'full' | 'compact'
    width?: number
  }>(),
  {
    bottomItems: () => [],
    mode: 'full',
    width: 208
  }
)

const emit = defineEmits<{
  (e: 'item-click', item: VerticalNavItem): void
  (e: 'entry-click', category: VerticalNavChild, entry: VerticalNavEntry): void
}>()

const route = useRoute()

const moreOpen = ref(false)
const openCategoryId = ref<string | null>(null)

const moreItem = computed(() => props.items.find((item) => item.children?.length) ?? null)
const moreChildren = computed(() => moreItem.value?.children ?? [])
const totalChildren = computed(() =>
  moreChildren.value.reduce((sum, category) => sum + (category.count ?? category.entries?.length ?? 0), 0)
)

function isActive(path: string) {
  if (path === '/') return route.path === '/'
  return route.path.startsWith(path)
}

// 树高度过渡结束后校准滑块的等待时间 (跟随界面动画速度)
function calibrationDelay() {
  return Math.round(220 * (pageTransitionDuration.value / 240))
}

function toggleMore() {
  moreOpen.value = !moreOpen.value
  if (!moreOpen.value) openCategoryId.value = null
  // 高度过渡结束后再校准一次滑块位置
  window.setTimeout(() => updateSlider(true), calibrationDelay())
}

function toggleCategory(category: VerticalNavChild) {
  openCategoryId.value = openCategoryId.value === category.id ? null : category.id
  window.setTimeout(() => updateSlider(true), calibrationDelay())
}

function isCategoryActive(category: VerticalNavChild) {
  return route.path === '/toolbox' && String(route.query.cat || '') === category.id
}

function isEntryActive(category: VerticalNavChild, entry: VerticalNavEntry) {
  if (entry.kind === 'page') return !!entry.path && route.path === entry.path
  return (
    route.path === '/toolbox' &&
    String(route.query.cat || '') === category.id &&
    String(route.query.tool || '') === entry.key
  )
}

function selectEntry(category: VerticalNavChild, entry: VerticalNavEntry) {
  emit('entry-click', category, entry)
}

// ===== 粘稠滑块: 对齐美西螈 NavRail 的 top/bottom 错峰过渡 =====
const stackEl = ref<HTMLElement | null>(null)
const sliderReady = ref(false)
const slider = ref({ top: 0, height: 0, left: 0, width: 0, visible: false })
const sliderDelays = ref({ top: '0ms', height: '0ms' })

const sliderStyle = computed<Record<string, string | number>>(() => ({
  top: `${slider.value.top}px`,
  height: `${slider.value.height}px`,
  left: `${slider.value.left}px`,
  width: `${slider.value.width}px`,
  opacity: slider.value.visible && sliderReady.value ? 1 : 0,
  '--top-delay': sliderDelays.value.top,
  '--height-delay': sliderDelays.value.height
}))

let resizeObserver: ResizeObserver | null = null
const SLIDER_STAGGER = 'var(--dur-fast)'

/** 只统计当前可见(展开)的行, 折叠子树里的 active 不参与 */
function isVisibleRow(row: HTMLElement): boolean {
  if (!row.offsetParent) return false
  const subtree = row.closest('.rail-subtree')
  return !subtree || subtree.classList.contains('open')
}

function activeRow(): HTMLElement | null {
  const container = stackEl.value
  if (!container) return null

  // 主标签优先级最高: 首页/账号/版本/联机/设置/关于
  const mainRow = container.querySelector<HTMLElement>(
    '.rail-row.active:not(.rail-parent):not(.rail-cat):not(.rail-entry)'
  )
  if (mainRow && isVisibleRow(mainRow)) return mainRow

  // 其次取树里最深的可见行 (功能 > 分类 > 更多)
  const candidates = Array.from(
    container.querySelectorAll<HTMLElement>('.rail-row.active')
  ).filter(isVisibleRow)
  return candidates.length ? candidates[candidates.length - 1] : null
}

function updateSlider(animate = true) {
  void nextTick(() => {
    const container = stackEl.value
    const el = activeRow()
    if (!container || !el) {
      slider.value = { ...slider.value, visible: false }
      return
    }
    const nextTop = el.offsetTop
    const nextHeight = el.offsetHeight
    const nextLeft = el.offsetLeft
    const nextWidth = el.offsetWidth

    // 向下移动时先拉长高度、再追上顶部; 向上则相反, 形成粘稠拉伸
    if (animate && sliderReady.value) {
      const movingDown = nextTop > slider.value.top
      sliderDelays.value = {
        top: movingDown ? SLIDER_STAGGER : '0ms',
        height: movingDown ? '0ms' : SLIDER_STAGGER
      }
    }

    slider.value = {
      top: nextTop,
      height: nextHeight,
      left: nextLeft,
      width: nextWidth,
      visible: true
    }

    if (!sliderReady.value) {
      requestAnimationFrame(() => {
        sliderReady.value = true
      })
    }
  })
}

watch(
  () => [route.path, route.query, moreOpen.value, openCategoryId.value, props.mode, props.width],
  () => updateSlider(true)
)

// 顶层导航之外的页面: 自动展开所属分类, 让当前功能保持高亮可见
const MAIN_RAIL_PATHS = ['/', '/accounts', '/versions', '/netplay', '/settings', '/about']

watch(
  () => [route.path, route.query.cat, route.query.tool],
  () => {
    const path = route.path
    if (path === '/toolbox') {
      moreOpen.value = true
      const categoryId = String(route.query.cat || '')
      if (categoryId) openCategoryId.value = categoryId
    } else if (!MAIN_RAIL_PATHS.includes(path)) {
      const category = moreChildren.value.find((item) =>
        item.entries?.some((entry) => entry.kind === 'page' && entry.path === path)
      )
      if (category) {
        moreOpen.value = true
        openCategoryId.value = category.id
      }
    }
    window.setTimeout(() => updateSlider(true), calibrationDelay())
  },
  { immediate: true }
)

onMounted(() => {
  updateSlider(false)
  if (stackEl.value && typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(() => updateSlider(false))
    resizeObserver.observe(stackEl.value)
  }
})

onUnmounted(() => {
  resizeObserver?.disconnect()
  resizeObserver = null
})


</script>

<template>
  <aside class="nav-rail" :class="`mode-${props.mode}`" :style="{ width: `${props.width}px` }">
    <nav ref="stackEl" class="rail-stack">
      <span
        class="rail-slider"
        :class="{ ready: sliderReady, compact: props.mode === 'compact' }"
        :style="sliderStyle"
        aria-hidden="true"
      ></span>
      <div class="rail-group">
        <template v-for="item in props.items" :key="item.path">
          <button
            v-if="item.children?.length"
            type="button"
            class="rail-row rail-parent"
            :class="{ active: isActive(item.path) }"
            :title="item.label"
            :aria-expanded="moreOpen"
            @click="toggleMore"
          >
            <span class="rail-row-icon"><i :class="item.icon"></i></span>
            <span v-if="props.mode === 'full'" class="rail-row-label">{{ item.label }}</span>
            <span v-if="props.mode === 'full'" class="rail-row-tail">
              <span class="rail-badge">{{ totalChildren }}</span>
              <i class="pi pi-chevron-down rail-chevron" :class="{ open: moreOpen }"></i>
            </span>
            <span v-else class="rail-badge rail-badge-float">{{ totalChildren }}</span>
          </button>
          <router-link
            v-else
            :to="item.path"
            class="rail-row"
            :class="{ active: isActive(item.path) }"
            :title="item.label"
            :aria-label="item.label"
            :aria-current="isActive(item.path) ? 'page' : undefined"
            @click="emit('item-click', item)"
          >
            <span class="rail-row-icon">
              <img v-if="item.iconImg" :src="item.iconImg" alt="" />
              <i v-else :class="item.icon"></i>
            </span>
            <span v-if="props.mode === 'full'" class="rail-row-label">{{ item.label }}</span>
          </router-link>
        </template>
      </div>

      <!-- 展开的分类与功能树: 高度过渡, 像液体一样拉伸 -->
      <div class="rail-subtree" :class="{ open: moreOpen }">
        <div class="rail-subtree-inner rail-tree">
        <template v-for="category in moreChildren" :key="category.id">
          <button
            type="button"
            class="rail-row rail-cat"
            :class="{ active: isCategoryActive(category) }"
            :title="category.label"
            :aria-expanded="openCategoryId === category.id"
            @click="toggleCategory(category)"
          >
            <span class="rail-row-icon"><i :class="category.icon"></i></span>
            <span v-if="props.mode === 'full'" class="rail-row-label">{{ category.label }}</span>
            <span v-if="props.mode === 'full'" class="rail-row-tail">
              <span class="rail-badge">{{ category.count ?? category.entries?.length ?? 0 }}</span>
              <i
                class="pi pi-chevron-down rail-chevron"
                :class="{ open: openCategoryId === category.id }"
              ></i>
            </span>
            <span v-else class="rail-badge rail-badge-float">
              {{ category.count ?? category.entries?.length ?? 0 }}
            </span>
          </button>

          <div class="rail-subtree rail-subtree-l2" :class="{ open: openCategoryId === category.id }">
            <div class="rail-subtree-inner">
              <button
                v-for="entry in category.entries"
                :key="entry.key"
                type="button"
                class="rail-row rail-entry"
                :class="{ active: isEntryActive(category, entry) }"
                :title="entry.label"
                @click="selectEntry(category, entry)"
              >
                <span class="rail-row-icon">
                  <img v-if="entry.iconImg" :src="entry.iconImg" alt="" />
                  <i v-else :class="entry.icon"></i>
                </span>
                <span v-if="props.mode === 'full'" class="rail-row-label">{{ entry.label }}</span>
              </button>
            </div>
          </div>
        </template>
        </div>
      </div>

      <span class="rail-spacer"></span>

      <div class="rail-group rail-bottom">
        <router-link
          v-for="item in props.bottomItems"
          :key="item.path"
          :to="item.path"
          class="rail-row"
          :class="{ active: isActive(item.path) }"
          :title="item.label"
          :aria-label="item.label"
          :aria-current="isActive(item.path) ? 'page' : undefined"
          @click="emit('item-click', item)"
        >
          <span class="rail-row-icon">
            <img v-if="item.iconImg" :src="item.iconImg" alt="" />
            <i v-else :class="item.icon"></i>
          </span>
          <span v-if="props.mode === 'full'" class="rail-row-label">{{ item.label }}</span>
        </router-link>
      </div>
    </nav>
  </aside>
</template>

<style scoped>
.nav-rail {
  position: relative;
  z-index: 30;
  display: flex;
  flex-shrink: 0;
  height: 100%;
  padding: 8px;
  background: var(--surface-2);
  border-right: 1px solid var(--surface-4);
  overflow: visible;
}

.rail-stack {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 6px;
  width: 100%;
  height: 100%;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-width: none;
}

/* 粘稠滑块: top/bottom 分开过渡 + 错峰, 产生拉丝伸缩感 */
.rail-slider {
  position: absolute;
  z-index: 0;
  border-radius: var(--radius-md);
  background: var(--primary);
  opacity: 0;
  pointer-events: none;
}

.rail-slider.ready {
  transition:
    top var(--dur-control) cubic-bezier(0.4, 0, 0.2, 1) var(--top-delay, 0ms),
    height var(--dur-control) cubic-bezier(0.4, 0, 0.2, 1) var(--height-delay, 0ms),
    left var(--dur-control) cubic-bezier(0.4, 0, 0.2, 1),
    width var(--dur-control) cubic-bezier(0.4, 0, 0.2, 1),
    border-radius var(--dur-control) cubic-bezier(0.4, 0, 0.2, 1),
    opacity var(--dur-enter) cubic-bezier(0.5, 0, 0.2, 1) 50ms;
}

.rail-slider.compact {
  border-radius: 999px;
}

/* 分类与功能树的展开/收起: 高度像液体一样拉伸 */
.rail-subtree {
  display: grid;
  grid-template-rows: 0fr;
  transition: grid-template-rows var(--dur-tree) cubic-bezier(0.4, 0, 0.2, 1);
}

.rail-subtree.open {
  grid-template-rows: 1fr;
}

.rail-subtree-inner {
  min-height: 0;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  gap: 2px;
  opacity: 0;
  transition: opacity var(--dur-control) ease;
}

.rail-subtree.open > .rail-subtree-inner {
  opacity: 1;
}

.rail-stack::-webkit-scrollbar {
  display: none;
}

.rail-group,
.rail-tree {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.rail-row {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  height: 38px;
  padding: 0 10px;
  border: none;
  border-radius: var(--radius-md);
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13.5px;
  font-weight: 600;
  text-align: left;
  text-decoration: none;
  cursor: pointer;
  transition: background-color var(--dur-control) ease, color var(--dur-control) ease;
}

.rail-row:hover:not(.active) {
  background: var(--surface-3);
  color: var(--text-primary);
}

.rail-row.active {
  background: transparent;
  color: #fff;
}

.rail-row-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  flex-shrink: 0;
}

.rail-row-icon i {
  font-size: 16px;
}

.rail-row-icon img {
  width: 20px;
  height: 20px;
  object-fit: contain;
  image-rendering: pixelated;
}

.rail-row-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.rail-row-tail {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

.rail-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 18px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--surface-4);
  color: var(--text-secondary);
  font-size: 10px;
  font-weight: 700;
  line-height: 1;
}

.rail-row.active .rail-badge,
.rail-row.active .rail-chevron {
  background: rgb(255 255 255 / 0.22);
  color: #fff;
}

.rail-chevron {
  font-size: 10px;
  color: var(--text-muted);
  transition: transform var(--dur-control) ease;
}

.rail-chevron.open {
  transform: rotate(180deg);
}

/* 分类与功能: 尾部不缩进, 只靠字号/颜色区分层级 */
.rail-cat {
  color: var(--text-primary);
}

.rail-entry {
  height: 34px;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-secondary);
}

.rail-entry.active {
  background: transparent;
  color: #fff;
}

.rail-entry .rail-row-icon i {
  font-size: 14px;
}

/* 极简模式: 仅图标 */
.mode-compact .rail-row {
  width: 44px;
  height: 44px;
  margin: 0 auto;
  padding: 0;
  justify-content: center;
  border-radius: 999px;
}

.mode-compact .rail-row.active .rail-row-icon {
  filter: drop-shadow(0 0 6px rgb(0 0 0 / 0.45));
}

.rail-badge-float {
  position: absolute;
  top: 3px;
  right: 3px;
  min-width: 15px;
  height: 15px;
  padding: 0 4px;
  font-size: 9px;
}

.mode-compact .rail-row.active .rail-badge-float {
  background: #fff;
  color: var(--primary);
}

.rail-spacer {
  flex: 1;
  min-height: 8px;
}

.rail-bottom {
  padding-top: 6px;
  border-top: 1px solid var(--surface-4);
}

@media (prefers-reduced-motion: reduce) {
  .rail-row,
  .rail-chevron {
    transition: none;
  }
}
</style>
