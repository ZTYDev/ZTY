<script setup lang="ts">
import { computed } from 'vue'
import { convertFileSrc } from '@/helpers/invoke'

const props = defineProps<{
  iconPath?: string
  instanceId?: string
  loader?: string
}>()

const src = computed(() => {
  if (!props.iconPath) return ''
  const path = String(props.iconPath)
  if (/^(https?:|data:|blob:)/i.test(path)) return path
  try {
    return convertFileSrc(path)
  } catch {
    return path
  }
})

const fallbackText = computed(() => {
  const loader = String(props.loader ?? '').trim()
  if (!loader || loader === 'vanilla') return 'MC'
  return loader.slice(0, 3).toUpperCase()
})
</script>

<template>
  <img v-if="src" class="instance-icon" :src="src" alt="" />
  <span v-else class="instance-icon instance-icon-fallback">{{ fallbackText }}</span>
</template>

<style scoped>
.instance-icon {
  width: 2.25rem;
  height: 2.25rem;
  flex-shrink: 0;
  border-radius: var(--ctl-radius);
  object-fit: cover;
  image-rendering: pixelated;
}

.instance-icon-fallback {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--surface-4);
  color: var(--text-muted);
  font-size: 10px;
  font-weight: 700;
}
</style>
