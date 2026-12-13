<template>
  <div class="pcl-page">
    <section class="pcl-card">
      <div class="pcl-card-head-row">
        <h2 class="pcl-card-title"><i class="pi pi-cloud-download"></i>下载任务</h2>
        <button type="button" class="pcl-mini-btn" @click="clearFinishedTasks">
          <i class="pi pi-trash"></i>
          清除已完成
        </button>
      </div>

      <div v-if="downloadCenter.tasks.length" class="pcl-list">
        <div v-for="task in downloadCenter.tasks" :key="task.id" class="pcl-task">
          <span class="pcl-task-icon">
            <i :class="kindIcon(task.kind)"></i>
          </span>
          <span class="pcl-task-text">
            <strong>{{ task.name }}</strong>
            <small>{{ kindLabel(task.kind) }} · {{ statusLabel(task.status) }}</small>
            <span class="pcl-task-bar">
              <span class="pcl-task-fill" :style="{ width: (task.progress || 0) + '%' }"></span>
            </span>
          </span>
          <span class="pcl-task-progress">{{ Math.round(task.progress || 0) }}%</span>
          <span class="pcl-task-actions">
            <button
              v-if="task.kind === 'game' && task.status === 'downloading'"
              type="button"
              class="pcl-mini-btn"
              title="暂停下载"
              :disabled="busyId === task.id"
              @click="pauseTask(task)"
            >
              <i class="pi pi-pause"></i>
            </button>
            <button
              v-else-if="task.kind === 'game' && task.status === 'paused'"
              type="button"
              class="pcl-mini-btn"
              title="继续下载"
              :disabled="busyId === task.id"
              @click="resumeTask(task)"
            >
              <i class="pi pi-play"></i>
            </button>
            <button
              type="button"
              class="pcl-mini-btn"
              :title="task.status === 'downloading' || task.status === 'paused' ? '取消下载' : '移除记录'"
              :disabled="busyId === task.id"
              @click="removeTask(task)"
            >
              <i class="pi pi-times"></i>
            </button>
          </span>
        </div>
      </div>
      <p v-else class="pcl-empty">当前没有下载任务</p>
    </section>

    <p v-if="toast" class="pcl-toast">{{ toast }}</p>
  </div>
</template>

<script setup lang="ts">
import { ref } from 'vue'
import { useDownloadCenterStore, type DownloadKind, type DownloadStatus, type DownloadTask } from '@/stores/downloadCenter'
import { cancelDownload, cancelJavaDownload, pauseDownload, resumeDownload } from '@/api'

const downloadCenter = useDownloadCenterStore()

const toast = ref('')
const busyId = ref('')
let toastTimer: number | null = null

function showToast(message: string) {
  toast.value = message
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = window.setTimeout(() => {
    toast.value = ''
    toastTimer = null
  }, 2400)
}

/**
 * 从下载中心任务 id 反解出后端需要的 version_id。
 * 约定见 useLauncherRuntime: 版本下载任务 id 为 `game:<version_id>`,
 * Java 下载任务 id 为 `java:runtime`。其余 kind (mod/launch) 没有
 * 对应的取消命令, 只能在 UI 里移除记录。
 */
function versionIdOf(task: DownloadTask): string | null {
  if (task.kind === 'game' && task.id.startsWith('game:')) {
    return task.id.slice('game:'.length)
  }
  return null
}

function isActive(task: DownloadTask) {
  return task.status === 'downloading' || task.status === 'paused'
}

/** 暂停: 后端保留已下载分片, 继续后断点续传 */
async function pauseTask(task: DownloadTask) {
  const versionId = versionIdOf(task)
  if (!versionId) {
    showToast('该任务不支持暂停')
    return
  }
  busyId.value = task.id
  try {
    await pauseDownload(versionId)
    downloadCenter.updateTask(task.id, { status: 'paused' })
    showToast(`已暂停 ${task.name}`)
  } catch (e) {
    showToast(`暂停失败: ${e}`)
  } finally {
    busyId.value = ''
  }
}

/** 继续: 恢复被暂停的后端下载 */
async function resumeTask(task: DownloadTask) {
  const versionId = versionIdOf(task)
  if (!versionId) {
    showToast('该任务不支持继续')
    return
  }
  busyId.value = task.id
  try {
    await resumeDownload(versionId)
    downloadCenter.updateTask(task.id, { status: 'downloading' })
    showToast(`已继续 ${task.name}`)
  } catch (e) {
    showToast(`继续失败: ${e}`)
  } finally {
    busyId.value = ''
  }
}

/**
 * 关闭任务。
 * 关键: 正在下载/已暂停的任务必须先通知后端取消, 否则后端线程还在跑,
 * 用户以为已经取消了。取消成功后再从列表移除。
 */
async function removeTask(task: DownloadTask) {
  if (!isActive(task)) {
    downloadCenter.dismiss(task.id)
    return
  }

  busyId.value = task.id
  try {
    if (task.kind === 'game') {
      const versionId = versionIdOf(task)
      if (versionId) await cancelDownload(versionId)
    } else if (task.kind === 'java') {
      await cancelJavaDownload()
    }
    downloadCenter.finishTask(task.id, 'cancelled')
    downloadCenter.dismiss(task.id)
    showToast(`已取消 ${task.name}`)
  } catch (e) {
    showToast(`取消失败: ${e}`)
  } finally {
    busyId.value = ''
  }
}

/** 清除已完成: 只清真正的终态, 保留下载中与已暂停的任务 */
function clearFinishedTasks() {
  const keep = downloadCenter.tasks.filter(
    (t) => t.status === 'downloading' || t.status === 'paused'
  )
  const removed = downloadCenter.tasks.length - keep.length
  downloadCenter.$patch({ tasks: keep })
  showToast(removed ? `已清除 ${removed} 条记录` : '没有可清除的记录')
}

function kindIcon(kind: DownloadKind) {
  if (kind === 'game') return 'pi pi-box'
  if (kind === 'mod') return 'pi pi-puzzle'
  if (kind === 'java') return 'pi pi-code'
  return 'pi pi-play'
}

function kindLabel(kind: DownloadKind) {
  if (kind === 'game') return '游戏版本'
  if (kind === 'mod') return 'Mod'
  if (kind === 'java') return 'Java'
  return '启动'
}

function statusLabel(status: DownloadStatus) {
  if (status === 'downloading') return '下载中'
  if (status === 'paused') return '已暂停'
  if (status === 'completed') return '已完成'
  if (status === 'failed') return '失败'
  return '已取消'
}
</script>

<style scoped>
.pcl-page {
  max-width: 820px;
}

.pcl-card {
  padding: 16px 18px;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-card-head-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 12px;
}

.pcl-card-title {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-card-title i {
  color: #1370f3;
}

.pcl-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.pcl-task {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px;
  border-radius: 3px;
}

.pcl-task:hover {
  background: #f3f8ff;
}

.pcl-task-icon {
  width: 30px;
  height: 30px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 3px;
  background: #eaf2fe;
  color: #1370f3;
}

.pcl-task-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.pcl-task-text strong {
  font-size: 13px;
  color: #343d4a;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pcl-task-text small {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-task-bar {
  display: block;
  height: 4px;
  margin-top: 2px;
  overflow: hidden;
  border-radius: 2px;
  background: #eef4fc;
}

.pcl-task-fill {
  display: block;
  height: 100%;
  background: #4890f5;
  transition: width 0.2s ease;
}

.pcl-task-progress {
  width: 44px;
  text-align: right;
  font-size: 12px;
  color: #1370f3;
}

.pcl-mini-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 9px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #1370f3;
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
}

.pcl-mini-btn:hover:not(:disabled) {
  background: #f3f8ff;
  border-color: #4890f5;
}

.pcl-mini-btn:disabled {
  opacity: 0.5;
  cursor: default;
}

/* 行内操作按钮: 固定宽度, 避免出现/消失时百分比列跳动 */
.pcl-task-actions {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.pcl-task-actions .pcl-mini-btn {
  width: 28px;
  padding: 0;
  justify-content: center;
}

.pcl-toast {
  position: fixed;
  right: 20px;
  bottom: 20px;
  z-index: 60;
  margin: 0;
  padding: 8px 14px;
  border: 1px solid #cfe1f5;
  border-radius: 4px;
  background: #fff;
  box-shadow: 0 4px 12px rgba(19, 112, 243, 0.12);
  font-size: 12.5px;
  color: #343d4a;
}

.pcl-empty {
  margin: 10px 0;
  font-size: 12.5px;
  color: #8c8c8c;
}
</style>
