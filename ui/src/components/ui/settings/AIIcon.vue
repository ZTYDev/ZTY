<script setup lang="ts">
import { computed } from 'vue'

const props = withDefaults(
  defineProps<{
    /** 图标边长，单位 px。父组件通过 :size 传入。 */
    size?: number | string
    kind?: string
    value?: string
  }>(),
  { size: 24, kind: '', value: '' },
)

const dimension = computed(() => `${props.size}px`)
</script>

<template>
  <svg
    :width="dimension"
    :height="dimension"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="2"
    aria-hidden="true"
    class="ai-icon"
  >
    <path d="M12 3v4M12 17v4M3 12h4M17 12h4" stroke-linecap="round" />
    <circle cx="12" cy="12" r="5" />
    <path d="M9.5 11h1M13.5 11h1" stroke-linecap="round" />
  </svg>
</template>

<style scoped>
.ai-icon {
  flex-shrink: 0;
  display: inline-block;
  vertical-align: middle;
}
</style>