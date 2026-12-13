<template>
  <div class="pcl-page">
    <section class="pcl-card">
      <div class="pcl-card-head-row">
        <h2 class="pcl-card-title"><i class="pi pi-user"></i>皮肤</h2>
        <button type="button" class="pcl-mini-btn primary" :disabled="busy" @click="importSkin">
          <i :class="busy ? 'pi pi-spin pi-spinner' : 'pi pi-upload'"></i>
          导入皮肤
        </button>
      </div>
      <p class="pcl-hint">当前账号：{{ accountName }}（{{ accountTypeText }}）</p>
      <p v-if="message" class="pcl-hint">{{ message }}</p>

      <div v-if="skins.length" class="pcl-skin-grid">
        <div v-for="skin in skins" :key="skin.file_name" class="pcl-skin">
          <div class="pcl-skin-preview">
            <img v-if="thumbs[skin.file_name]" :src="thumbs[skin.file_name]" alt="" />
            <i v-else class="pi pi-user"></i>
          </div>
          <strong>{{ skin.display_name }}</strong>
          <small>{{ skin.is_slim ? '纤细' : '经典' }} · {{ skin.source_description || skin.source }}</small>
          <button type="button" class="pcl-mini-btn" @click="applySkin(skin)">
            <i class="pi pi-check"></i>
            应用到账号
          </button>
        </div>
      </div>
      <p v-else class="pcl-empty">皮肤库里还没有皮肤</p>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  offlineSkinAssign,
  offlineSkinGetAll,
  offlineSkinGetThumbnail,
  offlineSkinImportPng,
  openFileDialog,
  type OfflineSkinInfo
} from '@/api'
import { msaUploadSkin, yggdrasilUploadSkin } from '@/api/skinUpload'
import { useAccountStore } from '@/stores/account'

const accountStore = useAccountStore()

const skins = ref<OfflineSkinInfo[]>([])
const thumbs = ref<Record<string, string>>({})
const busy = ref(false)
const message = ref('')

const account = computed(
  () => accountStore.selectedAccount || accountStore.activeAccount || accountStore.accounts[0] || null
)
const accountName = computed(() => account.value?.username || '未登录')
const accountTypeText = computed(() => {
  if (account.value?.account_type === 'microsoft') return '正版'
  if (account.value?.account_type === 'yggdrasil') return '皮肤站'
  return '离线'
})

async function loadAll() {
  skins.value = await offlineSkinGetAll().catch(() => [])
  const next: Record<string, string> = {}
  for (const skin of skins.value) {
    try {
      const thumb = await offlineSkinGetThumbnail(skin.file_name)
      if (thumb) next[skin.file_name] = thumb
    } catch {
      // 忽略单张缩略图失败
    }
  }
  thumbs.value = next
}

async function importSkin() {
  if (busy.value) return
  const path = await openFileDialog('选择皮肤 PNG', 'png')
  if (!path) return
  busy.value = true
  try {
    await offlineSkinImportPng(path)
    await loadAll()
    message.value = '皮肤已导入皮肤库'
  } catch (e) {
    message.value = '导入失败'
  } finally {
    busy.value = false
  }
}

async function applySkin(skin: OfflineSkinInfo) {
  const acc = account.value
  if (!acc) {
    message.value = '请先登录账号'
    return
  }
  try {
    if (acc.account_type === 'offline') {
      await offlineSkinAssign(acc.uuid, skin.file_name, skin.display_name, skin.is_slim, skin.source)
      message.value = `已应用皮肤 ${skin.display_name}`
    } else if (acc.account_type === 'microsoft') {
      await msaUploadSkin(acc.uuid, skin.file_name, skin.is_slim)
      await accountStore.refreshMsAccount(acc.uuid).catch(() => {})
      message.value = '皮肤已同步到正版账号'
    } else if (acc.account_type === 'yggdrasil' && acc.server_url) {
      await yggdrasilUploadSkin(acc.server_url, acc.uuid, skin.file_name, skin.is_slim)
      await accountStore.refreshYggdrasilAccount(acc.server_url, acc.uuid).catch(() => {})
      message.value = '皮肤已同步到皮肤站账号'
    } else {
      message.value = '当前账号类型不支持应用皮肤'
    }
  } catch (e) {
    message.value = '应用皮肤失败'
  }
}

onMounted(() => {
  void loadAll()
  if (!accountStore.accounts.length && !accountStore.loading) {
    void accountStore.loadAccounts().catch(() => {})
  }
})
</script>

<style scoped>
.pcl-page {
  max-width: 900px;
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
  margin-bottom: 8px;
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

.pcl-hint {
  margin: 0 0 12px;
  font-size: 12.5px;
  color: #8c8c8c;
}

.pcl-skin-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
  gap: 10px;
}

.pcl-skin {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px;
  border: 1px solid #eef4fc;
  border-radius: 4px;
  background: #fff;
}

.pcl-skin-preview {
  height: 120px;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  border-radius: 3px;
  background: #eaf2fe;
  color: #96c0f9;
  font-size: 40px;
}

.pcl-skin-preview img {
  width: 100%;
  height: 100%;
  object-fit: contain;
  image-rendering: pixelated;
}

.pcl-skin strong {
  font-size: 13px;
  color: #343d4a;
}

.pcl-skin small {
  font-size: 11px;
  color: #8c8c8c;
}

.pcl-mini-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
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

.pcl-mini-btn.primary {
  border-color: #4890f5;
  background: #1370f3;
  color: #fff;
}

.pcl-mini-btn:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.pcl-empty {
  margin: 10px 0;
  font-size: 12.5px;
  color: #8c8c8c;
}
</style>
