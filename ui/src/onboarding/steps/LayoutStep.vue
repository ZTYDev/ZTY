<script setup lang="ts">
import { computed } from 'vue'
import LayoutSketch from '@/components/LayoutSketch.vue'
import {
  UI_LAYOUT_OPTIONS,
  currentUiLayout,
  setUiLayout,
  type UiLayoutMode
} from '@/utils/uiLayout'

const emit = defineEmits<{
  (e: 'changed'): void
}>()

const selected = computed(() => currentUiLayout())

function choose(value: UiLayoutMode) {
  if (selected.value === value) return
  setUiLayout(value)
  emit('changed')
}
</script>

<template>
  <div class="step-stack">
    <div class="layout-grid" role="radiogroup" aria-label="界面布局">
      <button
        v-for="option in UI_LAYOUT_OPTIONS"
        :key="option.value"
        type="button"
        role="radio"
        class="layout-tile"
        :class="{ selected: selected === option.value }"
        :aria-checked="selected === option.value"
        @click="choose(option.value)"
      >
        <span class="layout-preview">
          <LayoutSketch :mode="option.value" />
        </span>
        <span class="layout-meta">
          <span class="layout-title">{{ option.label }}</span>
          <span class="layout-detail">{{ option.detail }}</span>
        </span>
        <i v-if="selected === option.value" class="pi pi-check layout-check"></i>
      </button>
    </div>

    <p class="step-note">
      <i class="pi pi-info-circle"></i>
      导航位置与信息密度不同，功能完全一致；切换后立刻生效，之后可在「设置 → 外观」修改。
    </p>
  </div>
</template>

<style scoped>
.step-stack {
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.layout-grid {
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
}

.layout-tile {
  position: relative;
  display: flex;
  align-items: center;
  gap: 0.8rem;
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
  flex-shrink: 0;
  width: 40%;
  max-width: 168px;
  overflow: hidden;
  border-radius: var(--ctl-radius);
  box-shadow: 0 4px 14px -8px rgb(0 0 0 / 0.35);
}

.layout-meta {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
  padding-right: 1.4rem;
}

.layout-title {
  font-size: 0.9rem;
  font-weight: 600;
  color: var(--text-primary);
}

.layout-detail {
  font-size: 0.78rem;
  line-height: 1.5;
  color: var(--text-secondary);
}

.layout-check {
  position: absolute;
  top: 0.7rem;
  right: 0.7rem;
  padding: 3px;
  border-radius: 50%;
  background: var(--primary);
  color: #fff;
  font-size: 0.7rem;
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
