<template>
  <div class="pcl-page">
    <section class="pcl-card">
      <div class="pcl-card-head-row">
        <h2 class="pcl-card-title"><i class="pi pi-th-large"></i>版本管理</h2>
        <button type="button" class="pcl-mini-btn primary" @click="router.push('/versions?type=game')">
          <i class="pi pi-download"></i>
          安装新版本
        </button>
      </div>

      <div v-if="versions.length" class="pcl-list">
        <div v-for="version in versions" :key="version.id" class="pcl-list-row">
          <span class="pcl-list-icon"><i class="pi pi-box"></i></span>
          <span class="pcl-list-text">
            <strong>{{ version.display_name || version.name }}</strong>
            <small>{{ version.mod_loader || '原版' }} · {{ version.display_id || version.version_id }}</small>
          </span>
          <button type="button" class="pcl-mini-btn" @click="selectVersion(version.id)">
            <i :class="version.id === versionStore.selectedVersionId ? 'pi pi-check' : 'pi pi-play'"></i>
            {{ version.id === versionStore.selectedVersionId ? '当前' : '选择' }}
          </button>
          <button type="button" class="pcl-mini-btn" @click="toggleIsolation(version)">
            <i :class="version.isolated ? 'pi pi-lock' : 'pi pi-lock-open'"></i>
            {{ version.isolated ? '已隔离' : '未隔离' }}
          </button>
          <button type="button" class="pcl-mini-btn" @click="openMods(version)">
            <i class="pi pi-folder-open"></i>
            Mod
          </button>
          <button type="button" class="pcl-mini-btn danger" @click="remove(version)">
            <i class="pi pi-trash"></i>
          </button>
        </div>
      </div>
      <p v-else class="pcl-empty">还没有安装版本</p>
    </section>

    <p v-if="toast" class="pcl-toast">{{ toast }}</p>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { deleteVersion, openModsFolder, setVersionIsolation } from '@/api'
import { askConfirm } from '@/composables/useConfirm'
import { useVersionStore, type Version } from '@/stores/version'

const router = useRouter()
const versionStore = useVersionStore()

const toast = ref('')
let toastTimer: number | null = null

function showToast(message: string) {
  toast.value = message
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = window.setTimeout(() => {
    toast.value = ''
    toastTimer = null
  }, 2600)
}

function errorText(e: unknown) {
  if (e instanceof Error) return e.message
  return String(e)
}

const versions = computed(() =>
  versionStore.versions.filter((version) => version.installed && !version.dependency_only)
)

async function selectVersion(id: string) {
  try {
    await versionStore.selectVersion(id)
    showToast('已切换当前版本')
  } catch (e) {
    showToast(`切换失败：${errorText(e)}`)
  }
}

async function toggleIsolation(version: Version) {
  try {
    await setVersionIsolation(version.id, !version.isolated)
    await versionStore.loadVersions()
  } catch (e) {
    showToast(`切换隔离失败：${errorText(e)}`)
  }
}

async function openMods(version: Version) {
  try {
    await openModsFolder(version.id)
  } catch (e) {
    showToast(`打开 Mod 文件夹失败：${errorText(e)}`)
  }
}

async function remove(version: Version) {
  const confirmed = await askConfirm({
    title: `删除版本「${version.display_name || version.name}」`,
    message: '版本文件会从磁盘删除，此操作不可恢复。',
    confirmText: '删除版本',
    danger: true
  })
  if (!confirmed) return
  try {
    await deleteVersion(version.id)
    await versionStore.loadVersions()
    showToast('版本已删除')
  } catch (e) {
    showToast(`删除失败：${errorText(e)}`)
  }
}

onMounted(() => {
  void versionStore.loadVersions().catch(() => {})
})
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

.pcl-list-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 8px;
  border-radius: 3px;
}

.pcl-list-row:hover {
  background: #f3f8ff;
}

.pcl-list-icon {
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

.pcl-list-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  flex: 1;
}

.pcl-list-text strong {
  font-size: 13px;
  color: #343d4a;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pcl-list-text small {
  font-size: 11.5px;
  color: #8c8c8c;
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
  white-space: nowrap;
  cursor: pointer;
}

.pcl-mini-btn:hover {
  background: #f3f8ff;
  border-color: #4890f5;
}

.pcl-mini-btn.primary {
  border-color: #4890f5;
  background: #1370f3;
  color: #fff;
}

.pcl-mini-btn.danger {
  color: #e81123;
  border-color: #f3c2c2;
}

.pcl-empty {
  margin: 10px 0;
  font-size: 12.5px;
  color: #8c8c8c;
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
</style>
