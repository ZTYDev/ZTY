<template>
  <div class="pcl-servers">
    <section class="pcl-card">
      <h2 class="pcl-card-title"><i class="pi pi-server"></i>服务器列表</h2>

      <div v-if="servers.length" class="pcl-server-list">
        <div v-for="server in servers" :key="server.index" class="pcl-server-row">
          <span class="pcl-server-icon">
            <img v-if="server.icon" :src="server.icon" alt="" />
            <i v-else class="pi pi-server"></i>
          </span>
          <span class="pcl-server-text">
            <strong>{{ server.name || '未命名服务器' }}</strong>
            <small>{{ server.ip }}</small>
          </span>
          <button type="button" class="pcl-mini-btn" @click="editServer(server)">
            <i class="pi pi-pencil"></i>
            编辑
          </button>
          <button type="button" class="pcl-mini-btn danger" @click="removeServer(server)">
            <i class="pi pi-trash"></i>
            删除
          </button>
        </div>
      </div>
      <p v-else class="pcl-empty">还没有添加服务器</p>
    </section>

    <section class="pcl-card">
      <h2 class="pcl-card-title"><i :class="editingIndex === null ? 'pi pi-plus' : 'pi pi-pencil'"></i>
        {{ editingIndex === null ? '添加服务器' : '编辑服务器' }}
      </h2>
      <div class="pcl-row">
        <span class="pcl-label">服务器名称</span>
        <input v-model="form.name" class="pcl-input" placeholder="例如：朋友的服务器" />
      </div>
      <div class="pcl-row">
        <span class="pcl-label">服务器地址</span>
        <input v-model="form.ip" class="pcl-input" placeholder="例如：play.example.com 或 127.0.0.1:25565" />
      </div>
      <div class="pcl-actions">
        <button type="button" class="pcl-mini-btn primary" :disabled="saving" @click="saveServer">
          <i :class="saving ? 'pi pi-spin pi-spinner' : 'pi pi-check'"></i>
          {{ editingIndex === null ? '添加' : '保存' }}
        </button>
        <button v-if="editingIndex !== null" type="button" class="pcl-mini-btn" @click="resetForm">
          <i class="pi pi-times"></i>
          取消
        </button>
        <button type="button" class="pcl-mini-btn" @click="openFolder">
          <i class="pi pi-folder-open"></i>
          打开服务器文件夹
        </button>
      </div>
    </section>

    <Transition name="pcl-toast">
      <div v-if="toast" class="pcl-toast">
        <i class="pi pi-info-circle"></i>
        {{ toast }}
      </div>
    </Transition>
  </div>
</template>

<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import {
  addServer,
  deleteServer,
  listServers,
  openServersFolder,
  updateServer,
  type ServerEntry
} from '@/api'
import { askConfirm } from '@/composables/useConfirm'

const servers = ref<ServerEntry[]>([])
const editingIndex = ref<number | null>(null)
const saving = ref(false)
const toast = ref('')
let toastTimer: number | null = null

const form = reactive({ name: '', ip: '' })

function showToast(message: string) {
  toast.value = message
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = window.setTimeout(() => {
    toast.value = ''
    toastTimer = null
  }, 2000)
}

async function load() {
  try {
    servers.value = await listServers()
  } catch (e) {
    console.warn('读取服务器列表失败:', e)
  }
}

function editServer(server: ServerEntry) {
  editingIndex.value = server.index
  form.name = server.name
  form.ip = server.ip
}

function resetForm() {
  editingIndex.value = null
  form.name = ''
  form.ip = ''
}

async function saveServer() {
  if (!form.ip.trim()) {
    showToast('请填写服务器地址')
    return
  }
  saving.value = true
  try {
    if (editingIndex.value === null) {
      await addServer(form.name.trim() || form.ip.trim(), form.ip.trim())
    } else {
      await updateServer(editingIndex.value, form.name.trim() || form.ip.trim(), form.ip.trim())
    }
    resetForm()
    await load()
    showToast('服务器已保存')
  } catch (e) {
    showToast('保存失败，请稍后再试')
  } finally {
    saving.value = false
  }
}

async function removeServer(server: ServerEntry) {
  const confirmed = await askConfirm({
    title: `删除服务器「${server.name || server.ip}」`,
    message: '该条目会从 servers.dat 中移除，游戏内将不再显示这个服务器。',
    confirmText: '删除',
    danger: true
  })
  if (!confirmed) return
  try {
    await deleteServer(server.index)
    await load()
    showToast('服务器已删除')
  } catch {
    showToast('删除失败')
  }
}

async function openFolder() {
  try {
    await openServersFolder()
  } catch {
    showToast('无法打开文件夹')
  }
}

onMounted(() => {
  void load()
})
</script>

<style scoped>
.pcl-servers {
  display: flex;
  flex-direction: column;
  gap: 10px;
  max-width: 720px;
}

.pcl-card {
  padding: 16px 18px;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.pcl-card-title {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0 0 12px;
  font-size: 14px;
  font-weight: 600;
  color: #343d4a;
}

.pcl-card-title i {
  color: #1370f3;
}

.pcl-server-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.pcl-server-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px;
  border-radius: 3px;
}

.pcl-server-row:hover {
  background: #f3f8ff;
}

.pcl-server-icon {
  width: 30px;
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  border-radius: 3px;
  background: #eaf2fe;
  color: #1370f3;
}

.pcl-server-icon img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.pcl-server-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  flex: 1;
}

.pcl-server-text strong {
  font-size: 13px;
  color: #343d4a;
}

.pcl-server-text small {
  font-size: 11.5px;
  color: #8c8c8c;
}

.pcl-row {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-bottom: 8px;
}

.pcl-label {
  width: 96px;
  flex-shrink: 0;
  font-size: 13px;
  color: #404040;
}

.pcl-input {
  flex: 1;
  min-width: 0;
  height: 32px;
  padding: 0 10px;
  border: 1px solid #cfe1f5;
  border-radius: 3px;
  background: #fff;
  color: #343d4a;
  font-family: inherit;
  font-size: 12.5px;
  outline: none;
}

.pcl-input:focus {
  border-color: #4890f5;
}

.pcl-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 12px;
}

.pcl-mini-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 30px;
  padding: 0 10px;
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

.pcl-mini-btn.primary {
  border-color: #4890f5;
  background: #1370f3;
  color: #fff;
}

.pcl-mini-btn.primary:hover:not(:disabled) {
  background: #0b5bcb;
}

.pcl-mini-btn.danger {
  color: #e81123;
  border-color: #f3c2c2;
}

.pcl-mini-btn:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.pcl-empty {
  margin: 12px 0;
  font-size: 12.5px;
  color: #8c8c8c;
}

.pcl-toast {
  position: fixed;
  right: 22px;
  bottom: 22px;
  z-index: 90;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 8px 14px;
  border: 1px solid #cfe1f5;
  border-radius: 4px;
  background: #fff;
  color: #1370f3;
  font-size: 12.5px;
  box-shadow: 0 8px 24px -14px rgba(19, 112, 243, 0.5);
}

.pcl-toast-enter-active,
.pcl-toast-leave-active {
  transition: opacity 0.15s ease, transform 0.15s ease;
}

.pcl-toast-enter-from,
.pcl-toast-leave-to {
  opacity: 0;
  transform: translateY(6px);
}
</style>
