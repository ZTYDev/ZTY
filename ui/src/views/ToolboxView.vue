<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import ToolboxPanel from '@/components/about/ToolboxPanel.vue'
import { TOOLBOX_CATEGORIES } from '@/utils/toolboxCategories'

const route = useRoute()

// 从竖向导航「更多」下拉进入: /toolbox?cat=smart
const category = computed(() => {
  const id = String(route.query.cat || '')
  return TOOLBOX_CATEGORIES.find((item) => item.id === id) ?? TOOLBOX_CATEGORIES[0]
})
</script>

<template>
  <div class="toolbox-page">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">{{ category.label }}</h1>
        <p class="ax-page-sub">{{ category.desc }}</p>
      </div>
    </header>
    <ToolboxPanel
      :category="category.id"
      :tool="String(route.query.tool || '') || null"
    />
  </div>
</template>

<style scoped>
.toolbox-page {
  width: 100%;
  padding-bottom: 12px;
}

.ax-page-header {
  padding-bottom: 16px;
  margin-bottom: 16px;
  border-bottom: 1px solid var(--border);
}

.ax-page-heading {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}

.ax-page-title {
  margin: 0;
  font-size: 24px;
  font-weight: 600;
  line-height: 1.1;
  color: var(--text-primary);
}

.ax-page-sub {
  margin: 0;
  max-width: 44rem;
  font-size: 14px;
  line-height: 1.5;
  color: var(--text-secondary);
}
</style>
