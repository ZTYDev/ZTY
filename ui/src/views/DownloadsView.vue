<script setup lang="ts">
import { computed } from 'vue'
import { useRouter } from 'vue-router'
import { useDownloadCenterStore } from '@/stores/downloadCenter'

const router = useRouter()
const downloadCenter = useDownloadCenterStore()

const tasks = computed(() => downloadCenter.tasks)

const statusLabel: Record<string, string> = {
  downloading: '下载中',
  paused: '已暂停',
  completed: '已完成',
  failed: '失败',
  cancelled: '已取消'
}

function formatSpeed(speed?: number) {
  if (!speed) return ''
  if (speed >= 1024 * 1024) return `${(speed / (1024 * 1024)).toFixed(1)} MB/s`
  if (speed >= 1024) return `${(speed / 1024).toFixed(0)} KB/s`
  return `${speed} B/s`
}

function formatEta(eta?: number) {
  if (!eta || eta <= 0) return ''
  if (eta >= 60) return `剩余 ${Math.floor(eta / 60)} 分 ${Math.floor(eta % 60)} 秒`
  return `剩余 ${Math.floor(eta)} 秒`
}
</script>

<template>
  <div class="ax-page">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">下载</h1>
        <p class="ax-page-sub">查看正在进行的下载任务</p>
      </div>
      <div class="ax-header-actions">
        <button class="ax-btn primary" @click="router.push('/versions')">
          <i class="pi pi-download"></i>
          <span>下载版本</span>
        </button>
      </div>
    </header>

    <div v-if="tasks.length" class="download-list">
      <article v-for="task in tasks" :key="task.id" class="ax-card download-row">
        <div class="download-copy">
          <strong>{{ task.name }}</strong>
          <span>{{ statusLabel[task.status] || task.status }} · {{ task.kind }}</span>
        </div>
        <div class="download-progress">
          <div class="download-track">
            <div class="download-fill" :style="{ width: Math.min(100, task.progress) + '%' }"></div>
          </div>
          <span>{{ Math.round(task.progress) }}% {{ formatSpeed(task.speed) }} {{ formatEta(task.eta) }}</span>
        </div>
        <span v-if="task.detail" class="download-detail">{{ task.detail }}</span>
      </article>
    </div>

    <div v-else class="ax-empty">
      <i class="pi pi-download"></i>
      <span>当前没有下载任务</span>
      <button class="ax-btn primary" @click="router.push('/discover')">去发现内容</button>
    </div>
  </div>
</template>

<style scoped>
.download-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.download-row {
  display: flex;
  align-items: center;
  gap: 16px;
  flex-wrap: wrap;
}

.download-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 160px;
  flex: 1;
}

.download-copy strong {
  font-size: 14px;
  color: var(--text-primary);
}

.download-copy span {
  font-size: 12px;
  color: var(--text-muted);
}

.download-progress {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 220px;
  flex: 1;
}

.download-track {
  height: 6px;
  border-radius: 999px;
  background: var(--surface-4);
  overflow: hidden;
}

.download-fill {
  height: 100%;
  border-radius: 999px;
  background: var(--primary);
  transition: width 0.2s ease;
}

.download-progress span {
  font-size: 12px;
  color: var(--text-muted);
}

.download-detail {
  font-size: 12px;
  color: var(--danger-ink);
}
</style>