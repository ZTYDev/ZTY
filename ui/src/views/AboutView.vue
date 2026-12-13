<template>
  <div class="page-container fade-in">
    <div class="page-header">
      <div class="page-header-title">
        <h1 class="page-title page-title-with-icon"><i class="pi pi-info-circle"></i>关于</h1>
        <p class="page-subtitle">了解 Zest To You 启动器</p>
      </div>
    </div>

    <div class="about-layout">
      <!-- 纵向标签侧边栏 -->
      <aside class="about-sidebar">
        <button
          v-for="tab in tabs"
          :key="tab.id"
          class="sidebar-tab"
          :class="{ active: activeTab === tab.id }"
          @click="selectTab(tab.id)"
        >
          <i :class="tab.icon"></i>
          <span>{{ tab.label }}</span>
        </button>
      </aside>

      <!-- 面板内容 -->
      <div class="about-panel-wrapper">
        <AboutPanel v-if="activeTab === 'about'" />
        <AcknowledgementsPanel v-else-if="activeTab === 'acknowledgements'" />
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref } from 'vue'
import AboutPanel from '@/components/about/AboutPanel.vue'
import AcknowledgementsPanel from '@/components/about/AcknowledgementsPanel.vue'

type TabId = 'about' | 'acknowledgements'

const tabs: { id: TabId; label: string; icon: string }[] = [
  { id: 'about', label: '关于', icon: 'pi pi-info-circle' },
  { id: 'acknowledgements', label: '鸣谢', icon: 'pi pi-heart' },
]

const activeTab = ref<TabId>('about')

function selectTab(id: TabId) {
  activeTab.value = id
}
</script>

<style scoped>
.page-container {
  width: 100%;
}

.page-header {
  margin-bottom: 24px;
}

.page-title {
  font-size: 22px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.page-subtitle {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0;
}

.about-layout {
  display: flex;
  gap: 24px;
  align-items: flex-start;
}

/* 侧边栏: 与设置页一致的纵向标签 */
.about-sidebar {
  width: 180px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 4px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  position: sticky;
  top: 24px;
}

.sidebar-tab {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 36px;
  padding: 0 10px;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  text-align: left;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.sidebar-tab i {
  font-size: 15px;
  color: inherit;
}

.sidebar-tab:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.sidebar-tab.active {
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.about-panel-wrapper {
  flex: 1;
  min-width: 0;
}

@media (max-width: 768px) {
  .about-layout {
    flex-direction: column;
  }

  .about-sidebar {
    width: 100%;
    flex-direction: row;
    position: static;
    overflow-x: auto;
  }

  .sidebar-tab {
    width: auto;
    white-space: nowrap;
  }
}

/* ===== 美西螈布局对齐 ===== */
.page-header {
  padding-bottom: 16px;
  margin-bottom: 20px;
  border-bottom: 1px solid var(--border);
}

.page-title {
  font-size: 24px;
  font-weight: 600;
  line-height: 1.1;
  margin: 0 0 6px;
}

.page-subtitle {
  font-size: 14px;
  line-height: 1.5;
}

.about-sidebar {
  width: 288px;
  padding: 8px;
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.sidebar-tab {
  border-radius: 10px;
  font-size: 14px;
  font-weight: 600;
}
</style>
