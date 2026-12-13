<template>
  <div class="page-container">
    <div class="page-header">
      <div class="page-header-title">
        <h1 class="page-title page-title-with-icon"><img :src="UI_ICONS.server" alt="" class="mc-icon" />服务器列表</h1>
        <p class="page-subtitle">直接管理游戏内 servers.dat，进入游戏即可在多人列表中看到这些服务器</p>
      </div>
      <div class="header-actions">
        <button class="btn-secondary" @click="loadServers">
          <i class="pi pi-refresh"></i>
          <span>刷新</span>
        </button>
        <button class="btn-secondary" @click="openFolder">
          <i class="pi pi-folder-open"></i>
          <span>打开游戏目录</span>
        </button>
        <button class="btn-primary" @click="openAddDialog">
          <i class="pi pi-plus"></i>
          <span>添加服务器</span>
        </button>
      </div>
    </div>

    <p class="server-note">
      <i class="pi pi-info-circle"></i>
      <span>修改会直接写入 servers.dat。若游戏正在运行，请先退出游戏再修改，否则游戏退出时可能覆盖这里的改动。</span>
    </p>

    <div v-if="loading" class="server-empty">
      <i class="pi pi-spin pi-spinner"></i>
      <span>正在读取服务器列表</span>
    </div>

    <div v-else-if="servers.length === 0" class="server-empty">
      <i class="pi pi-server"></i>
      <span>还没有服务器，点击「添加服务器」开始</span>
    </div>

    <div v-else class="server-list">
      <div v-for="server in servers" :key="server.index" class="server-card">
        <div class="server-icon">
          <img v-if="server.icon" :src="server.icon" :alt="server.name" />
          <i v-else class="pi pi-server"></i>
        </div>
        <div class="server-info">
          <span class="server-name">{{ server.name }}</span>
          <span class="server-ip">{{ server.ip }}</span>
        </div>
        <div class="server-actions">
          <button class="action-btn" title="编辑" @click="openEditDialog(server)">
            <i class="pi pi-pencil"></i>
          </button>
          <button class="action-btn danger" title="删除" @click="removeServer(server)">
            <i class="pi pi-trash"></i>
          </button>
        </div>
      </div>
    </div>

    <p v-if="errorText" class="server-error">
      <i class="pi pi-exclamation-circle"></i>
      {{ errorText }}
    </p>

    <!-- 添加 / 编辑服务器 -->
    <div v-if="showDialog" class="modal-overlay" @click.self="closeDialog">
      <div class="modal server-modal" @click.stop>
        <div class="modal-header">
          <h3>{{ editing ? '编辑服务器' : '添加服务器' }}</h3>
          <button class="close-btn" :disabled="saving" @click="closeDialog">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <div class="form-group">
            <label class="form-label">服务器名称</label>
            <input
              v-model="form.name"
              type="text"
              class="form-input"
              placeholder="例如 生存服（留空则使用地址）"
              :disabled="saving"
            />
          </div>
          <div class="form-group">
            <label class="form-label">服务器地址</label>
            <input
              v-model="form.ip"
              type="text"
              class="form-input"
              placeholder="例如 mc.example.com 或 1.2.3.4:25565"
              :disabled="saving"
              @keyup.enter="saveServer"
            />
            <p class="form-hint">支持域名、IP，以及 host:port 形式。默认端口为 25565。</p>
          </div>
        </div>
        <div class="modal-footer">
          <button class="btn-secondary" :disabled="saving" @click="closeDialog">取消</button>
          <button class="btn-primary" :disabled="saving" @click="saveServer">
            <i v-if="saving" class="pi pi-spin pi-spinner"></i>
            <span>{{ saving ? '保存中' : '保存' }}</span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import {
  addServer,
  deleteServer,
  listServers,
  openServersFolder,
  updateServer,
  type ServerEntry
} from '@/api'
import { UI_ICONS } from '@/utils/mcIcons'

const servers = ref<ServerEntry[]>([])
const loading = ref(false)
const errorText = ref('')

const showDialog = ref(false)
const saving = ref(false)
const editing = ref<ServerEntry | null>(null)
const form = reactive({ name: '', ip: '' })

async function loadServers() {
  loading.value = true
  errorText.value = ''
  try {
    servers.value = await listServers()
  } catch (e) {
    errorText.value = '读取服务器列表失败: ' + (e as Error).message
    servers.value = []
  } finally {
    loading.value = false
  }
}

async function openFolder() {
  try {
    await openServersFolder()
  } catch (e) {
    errorText.value = '打开游戏目录失败: ' + (e as Error).message
  }
}

function openAddDialog() {
  editing.value = null
  form.name = ''
  form.ip = ''
  showDialog.value = true
}

function openEditDialog(server: ServerEntry) {
  editing.value = server
  form.name = server.name
  form.ip = server.ip
  showDialog.value = true
}

function closeDialog() {
  if (saving.value) return
  showDialog.value = false
  editing.value = null
}

async function saveServer() {
  if (saving.value) return
  if (!form.ip.trim()) {
    errorText.value = '服务器地址不能为空'
    return
  }
  try {
    saving.value = true
    errorText.value = ''
    if (editing.value) {
      await updateServer(editing.value.index, form.name, form.ip)
    } else {
      await addServer(form.name, form.ip)
    }
    showDialog.value = false
    editing.value = null
    await loadServers()
  } catch (e) {
    errorText.value = '保存失败: ' + (e as Error).message
  } finally {
    saving.value = false
  }
}

async function removeServer(server: ServerEntry) {
  if (
    !(await askConfirm({
      title: `删除服务器 ${server.name || server.ip}`,
      message: '会从 servers.dat 中移除该服务器，游戏内多人列表同步消失。',
      confirmText: '删除',
      danger: true
    }))
  ) return
  try {
    await deleteServer(server.index)
    await loadServers()
  } catch (e) {
    errorText.value = '删除失败: ' + (e as Error).message
  }
}

onMounted(() => {
  void loadServers()
})
</script>

<style scoped>
.page-container {
  width: 100%;
}

.page-header {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: flex-start;
  gap: 12px 16px;
  margin-bottom: 24px;
}

.page-header-title {
  min-width: 200px;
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

.header-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  flex-shrink: 0;
  margin-left: auto;
}

/* 按钮: 一个主色, 无渐变, 无发光, 悬停不位移 */
.btn-primary,
.btn-secondary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 36px;
  padding: 0 16px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  line-height: 1;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.btn-primary {
  background: var(--primary-dark);
  color: #fff;
}

.btn-primary:hover:not(:disabled) {
  background: #1d4ed8;
}

.btn-secondary {
  background: var(--bg-primary);
  border-color: var(--border);
  color: var(--text-primary);
}

.btn-secondary:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.btn-primary:disabled,
.btn-secondary:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-primary i,
.btn-secondary i {
  font-size: 14px;
  color: inherit;
}

/* 说明条: 中性底, 不抢主色 */
.server-note {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin: 0 0 16px;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 1.7;
}

.server-note i {
  margin-top: 2px;
  font-size: 14px;
  color: inherit;
}

.server-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.server-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px 16px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
  transition: border-color 0.15s ease;
}

.server-card:hover {
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

/* 图标块: 扁平, 中性色 */
.server-icon {
  width: 40px;
  height: 40px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--ctl-radius);
  background: var(--bg-tertiary);
  color: var(--text-secondary);
  overflow: hidden;
}

.server-icon i {
  font-size: 16px;
  color: inherit;
}

.server-icon img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.server-info {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.server-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.server-ip {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.server-actions {
  display: flex;
  gap: 4px;
}

.action-btn {
  width: 30px;
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.action-btn i {
  font-size: 14px;
  color: inherit;
}

.action-btn:hover:not(:disabled) {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.action-btn.danger:hover:not(:disabled) {
  background: color-mix(in srgb, var(--danger) 10%, transparent);
  color: var(--danger-ink);
}

.server-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  padding: 64px 24px;
  color: var(--text-secondary);
  font-size: 13px;
}

.server-empty i {
  font-size: 24px;
  color: var(--text-muted);
}

.server-error {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 12px 0 0;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, var(--danger) 28%, transparent);
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  color: var(--danger-ink);
  font-size: 12px;
}

.server-error i {
  font-size: 14px;
  color: inherit;
}

/* 弹窗 */
.modal-overlay {
  position: fixed;
  inset: 0;
  z-index: 1000;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(17, 24, 39, 0.55);
}

.server-modal {
  width: min(520px, 92vw);
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  overflow: hidden;
  box-shadow: var(--shadow-lg);
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 16px 20px;
  border-bottom: 1px solid var(--border);
}

.modal-header h3 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
}

.close-btn {
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.close-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.close-btn i {
  font-size: 14px;
  color: inherit;
}

.modal-body {
  padding: 20px;
}

.form-group {
  margin-bottom: 16px;
}

.form-group:last-child {
  margin-bottom: 0;
}

.form-label {
  display: block;
  margin-bottom: 8px;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.form-input {
  width: 100%;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.form-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.form-hint {
  margin: 8px 0 0;
  font-size: 12px;
  color: var(--text-muted);
  line-height: 1.6;
}

.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 16px 20px;
  border-top: 1px solid var(--border);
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

.btn-primary,
.btn-secondary {
  height: 36px;
  padding: 0 14px;
  border-radius: var(--radius-md);
  font-size: 14px;
  font-weight: 600;
  gap: 6px;
  transition: filter 0.15s ease, transform 0.05s ease;
}

.btn-primary {
  background: var(--primary-dark);
  box-shadow:
    0 0 0 1px color-mix(in srgb, var(--primary) 30%, transparent),
    0 2px 4px rgb(0 0 0 / 0.04),
    0 5px 8px rgb(0 0 0 / 0.04);
}

.btn-primary:hover:not(:disabled),
.btn-secondary:hover:not(:disabled) {
  filter: brightness(var(--hover-brightness, 0.96));
}

.btn-secondary {
  background: var(--surface-4);
  border-color: transparent;
  box-shadow: inset 0 0 0 1px var(--surface-5);
}

.server-card {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  transition: border-color 0.15s ease, filter 0.15s ease;
}

.server-card:hover {
  border-color: var(--surface-5);
  filter: brightness(var(--hover-brightness, 0.96));
}

.server-icon {
  width: 44px;
  height: 44px;
  border-radius: var(--radius-md);
  background: var(--surface-3);
}
</style>
