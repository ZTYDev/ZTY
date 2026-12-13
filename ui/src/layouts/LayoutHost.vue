<script setup lang="ts">
import { computed } from 'vue'
import MainLayout from '@/components/MainLayout.vue'
import ZtyLayout from '@/layouts/ZtyLayout.vue'
import PclLayout from '@/layouts/PclLayout.vue'
import { uiLayout } from '@/utils/uiLayout'

/**
 * 外壳选择器: 根据 uiLayout 响应式切换整套布局。
 * 放在根路由上, 切换时组件类型变化会让 Vue 重新挂载外壳。
 */
const currentLayout = computed(() => {
  if (uiLayout.value === 'zty') return ZtyLayout
  if (uiLayout.value === 'pcl') return PclLayout
  return MainLayout
})
</script>

<template>
  <component :is="currentLayout" />
</template>
