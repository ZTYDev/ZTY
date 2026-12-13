<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import {
  addServer,
  deleteServer,
  listServers,
  netplayGetServerStatus,
  netplayServerStart,
  netplayServerStop,
  openServersFolder,
  type ServerEntry,
  type ServerStatus
} from '@/api'

const servers = ref<ServerEntry[]>([])
const loading = ref(false)
const message = ref('')
const error = ref('')

const newName = ref('')
const newIp = ref('')

const status = ref<ServerStatus | null>(null)
const netplayPort = ref(25565)
const netplayBusy = ref(false)

async function loadServers() {
  loading.value = true
  error.value = ''
  try {
    servers.value = (await listServers()) || []
  } catch (e) {
    error.value = e instanceof Error ? e.message : '读取服务器列表失败'
  } finally {
    loading.value = false
  }
}

async function loadStatus() {
  try {
    status.value = await netplayGetServerStatus()
  } catch {
    status.value = null
  }
}

async function createServer() {
  if (!newName.value.trim() || !newIp.value.trim()) {
    error.value = '请填写服务器名称和地址'
    return
  }
  try {
    await addServer(newName.value.trim(), newIp.value.trim())
    newName.value = ''
    newIp.value = ''
    message.value = '服务器已添加'
    await loadServers()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '添加失败'
  }
}

async function removeServer(server: ServerEntry) {
  if (
    !(await askConfirm({
      title: `删除服务器「${server.name}」`,
      message: '该服务器会从列表中移除，可重新添加。',
      confirmText: '删除',
      danger: true
    }))
  ) return
  try {
    await deleteServer(server.index)
    message.value = '服务器已删除'
    await loadServers()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '删除失败'
  }
}

async function toggleNetplay() {
  netplayBusy.value = true
  error.value = ''
  try {
    if (status.value?.running) {
      await netplayServerStop()
      message.value = '已关闭联机房间'
    } else {
      status.value = await netplayServerStart(netplayPort.value)
      message.value = '联机房间已开启'
    }
    await loadStatus()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '联机操作失败'
  } finally {
    netplayBusy.value = false
  }
}

async function openFolder() {
  try {
    await openServersFolder()
  } catch {
    /* 忽略 */
  }
}

onMounted(() => {
  loadServers()
  loadStatus()
})
</script>

<template>
  <div class="ax-page ax-page-wide">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">联机</h1>
        <p class="ax-page-sub">管理服务器列表，或开启本地联机房间</p>
      </div>
      <div class="ax-header-actions">
        <button class="ax-btn ghost" @click="openFolder">
          <i class="pi pi-folder-open"></i>
          <span>服务器文件夹</span>
        </button>
      </div>
    </header>

    <div v-if="message" class="ax-toast ok">{{ message }}</div>
    <div v-if="error" class="ax-toast err">{{ error }}</div>

    <div class="multiplayer-layout">
      <section class="ax-card">
        <div class="ax-card-head">
          <h3>服务器列表</h3>
          <span class="ax-chip">{{ servers.length }}</span>
        </div>

        <div class="server-add">
          <input v-model="newName" class="ax-input" type="text" placeholder="服务器名称" />
          <input v-model="newIp" class="ax-input" type="text" placeholder="地址 (如 mc.hypixel.net)" />
          <button class="ax-btn primary" @click="createServer">
            <i class="pi pi-plus"></i>
            <span>添加</span>
          </button>
        </div>

        <div v-if="loading" class="ax-empty small">
          <i class="pi pi-spin pi-spinner"></i>
          <span>正在读取</span>
        </div>
        <div v-else-if="servers.length" class="server-list">
          <article v-for="server in servers" :key="server.index" class="server-row">
            <div class="server-icon">
              <img v-if="server.icon" :src="server.icon" alt="" />
              <i v-else class="pi pi-server"></i>
            </div>
            <div class="server-copy">
              <strong>{{ server.name }}</strong>
              <span>{{ server.ip }}</span>
            </div>
            <button class="ax-btn icon-only ghost" title="删除" @click="removeServer(server)">
              <i class="pi pi-trash"></i>
            </button>
          </article>
        </div>
        <div v-else class="ax-empty small">
          <i class="pi pi-server"></i>
          <span>还没有服务器, 添加一个吧</span>
        </div>
      </section>

      <section class="ax-card netplay-card">
        <div class="ax-card-head">
          <h3>本地联机房间</h3>
          <span class="ax-chip" :class="{ accent: status?.running }">
            {{ status?.running ? '运行中' : '未开启' }}
          </span>
        </div>
        <p class="netplay-hint">
          开启后同网络的玩家可以通过你的地址加入世界。可配合端口映射使用。
        </p>
        <div class="netplay-controls">
          <label>端口</label>
          <input v-model.number="netplayPort" class="ax-input" type="number" min="1024" max="65535" />
          <button class="ax-btn primary" :disabled="netplayBusy" @click="toggleNetplay">
            <i :class="netplayBusy ? 'pi pi-spin pi-spinner' : status?.running ? 'pi pi-stop' : 'pi pi-play'"></i>
            <span>{{ status?.running ? '关闭房间' : '开启房间' }}</span>
          </button>
        </div>
        <div v-if="status?.running" class="netplay-status">
          <div><span>监听端口</span><strong>{{ status.port }}</strong></div>
          <div><span>房间数</span><strong>{{ status.rooms }}</strong></div>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.ax-toast {
  padding: 10px 14px;
  border-radius: var(--ctl-radius);
  font-size: 13px;
  font-weight: 600;
}

.ax-toast.ok {
  background: color-mix(in srgb, var(--success) 14%, transparent);
  color: var(--success-ink);
}

.ax-toast.err {
  background: color-mix(in srgb, var(--danger) 12%, transparent);
  color: var(--danger-ink);
}

.multiplayer-layout {
  display: grid;
  grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr);
  gap: 16px;
  align-items: start;
}

.server-add {
  display: flex;
  gap: 8px;
  margin-bottom: 14px;
  flex-wrap: wrap;
}

.server-add .ax-input {
  flex: 1;
  min-width: 140px;
}

.server-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.server-row {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px;
  border: 1px solid var(--surface-5);
  border-radius: var(--ctl-radius);
  background: var(--surface-3);
}

.server-icon {
  width: 44px;
  height: 44px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--ctl-radius);
  background: var(--surface-4);
  overflow: hidden;
}

.server-icon img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  image-rendering: pixelated;
}

.server-icon i {
  color: var(--text-muted);
}

.server-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.server-copy strong {
  font-size: 13.5px;
  color: var(--text-primary);
}

.server-copy span {
  font-size: 12px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.netplay-hint {
  margin: 0 0 14px;
  font-size: 12.5px;
  line-height: 1.5;
  color: var(--text-muted);
}

.netplay-controls {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.netplay-controls label {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.netplay-controls .ax-input {
  width: 110px;
}

.netplay-status {
  display: flex;
  gap: 24px;
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px dashed var(--surface-5);
}

.netplay-status div {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.netplay-status span {
  font-size: 12px;
  color: var(--text-muted);
}

.netplay-status strong {
  font-size: 18px;
  color: var(--text-primary);
}

@media (max-width: 900px) {
  .multiplayer-layout {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>