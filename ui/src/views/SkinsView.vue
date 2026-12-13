<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useAccountStore } from '@/stores/account'
import SkinViewer3D from '@/components/SkinViewer3D.vue'
import {
  offlineSkinAssign,
  offlineSkinGetAll,
  offlineSkinGetForUuid,
  offlineSkinGetThumbnail,
  offlineSkinImportAndAssign,
  offlineSkinImportPng,
  offlineSkinRemove,
  openFileDialog,
  yggdrasilFetchSkin,
  type OfflineSkinInfo
} from '@/api'
import {
  fetchPlayerSkinDataUrl,
  fetchRemoteSkinDataUrl,
  msaUploadSkin,
  yggdrasilUploadSkin
} from '@/api/skinUpload'

const router = useRouter()
const accountStore = useAccountStore()

const skins = ref<OfflineSkinInfo[]>([])
const thumbnails = ref<Record<string, string>>({})
const currentSkin = ref<OfflineSkinInfo | null>(null)
const previewSkin = ref<OfflineSkinInfo | null>(null)
const previewUrl = ref('')
/** 正版 / 皮肤站的当前皮肤 (data URL) */
const accountSkinUrl = ref('')
const accountSkinName = ref('')
const accountSkinSlim = ref(false)
const loading = ref(false)
const skinLoading = ref(false)
/** 3D 渲染失败时回退到 2D 皮肤图 */
const viewerError = ref(false)
const busy = ref(false)
const message = ref('')
const error = ref('')

// 与右侧栏一致: 选中账号优先, 其次当前激活, 最后回退到列表第一个
// (后端未标记 active 时 activeAccount 为空, 会导致所有账号类型都取不到皮肤)
const activeAccount = computed(
  () =>
    accountStore.selectedAccount ||
    accountStore.activeAccount ||
    accountStore.accounts[0] ||
    null
)
const accountType = computed(() => activeAccount.value?.account_type || 'offline')
const isOffline = computed(() => accountType.value === 'offline')
const isMicrosoft = computed(
  () => accountType.value === 'microsoft' || accountType.value === 'mojang'
)
const isYggdrasil = computed(() => accountType.value === 'yggdrasil')

/** 账号类型对应的皮肤来源说明 */
const sourceHint = computed(() => {
  if (isOffline.value) {
    return currentSkin.value
      ? '离线账号: 皮肤保存在本地，仅本机生效'
      : '离线账号: 未绑定本地皮肤，当前显示在线皮肤; 可从皮肤库应用本地皮肤'
  }
  if (isMicrosoft.value) return '正版账号: 应用皮肤会同步到 Mojang 账号'
  if (isYggdrasil.value) return '皮肤站账号: 应用皮肤会同步到皮肤站'
  return ''
})

/** 预览优先展示选中皮肤, 否则展示当前账号皮肤 */
const displayUrl = computed(() => {
  if (previewSkin.value) return previewUrl.value
  if (currentSkin.value) return skinThumb(currentSkin.value)
  return accountSkinUrl.value
})
const displayName = computed(() => {
  if (previewSkin.value) return previewSkin.value.display_name
  if (currentSkin.value) return currentSkin.value.display_name
  return accountSkinName.value
})
const displaySlim = computed(() => {
  if (previewSkin.value) return previewSkin.value.is_slim
  if (currentSkin.value) return currentSkin.value.is_slim
  return accountSkinSlim.value
})
const displayKey = computed(
  () => previewSkin.value?.file_name || currentSkin.value?.file_name || accountSkinName.value || 'account'
)

async function loadThumbnails(list: OfflineSkinInfo[]) {
  const map: Record<string, string> = {}
  await Promise.all(
    list.map(async (skin) => {
      try {
        const url = await offlineSkinGetThumbnail(skin.file_name)
        if (url) map[skin.file_name] = url
      } catch {
        /* 忽略缩略图失败 */
      }
    })
  )
  thumbnails.value = map
}

/** 载入当前账号的皮肤 (离线 / 正版 / 皮肤站) */
async function loadAccountSkin() {
  accountSkinUrl.value = ''
  accountSkinName.value = ''
  accountSkinSlim.value = false
  currentSkin.value = null
  const account = activeAccount.value
  if (!account) return

  skinLoading.value = true
  try {
    if (isOffline.value) {
      currentSkin.value = (await offlineSkinGetForUuid(account.uuid)) || null
      if (!currentSkin.value && account.username && account.username !== 'Player') {
        // 离线账号未绑定本地皮肤时, 按同名玩家在线获取一份皮肤用于展示
        try {
          accountSkinUrl.value = await fetchPlayerSkinDataUrl({
            username: account.username,
            skinUrl: account.skin_url || null
          })
          accountSkinName.value = `${account.username} 的在线皮肤`
        } catch {
          // 在线也取不到时保持空状态并由文案提示
        }
      }
      return
    }
    if (isMicrosoft.value) {
      // 多源获取: session server → 账号皮肤地址 → Minotar, 只要有一路可用就能显示
      accountSkinUrl.value = await fetchPlayerSkinDataUrl({
        uuid: account.uuid,
        username: account.username,
        skinUrl: account.skin_url || null
      })
      accountSkinName.value = `${account.username} 的正版皮肤`
      return
    }
    if (isYggdrasil.value && account.server_url) {
      const info = await yggdrasilFetchSkin(account.server_url, account.uuid)
      if (info.skin_url) {
        accountSkinUrl.value = await fetchRemoteSkinDataUrl(info.skin_url)
        accountSkinName.value = `${account.username} 的皮肤站皮肤`
        return
      }
      // 皮肤站没有返回纹理时, 退回到通用多源获取
      accountSkinUrl.value = await fetchPlayerSkinDataUrl({
        uuid: account.uuid,
        username: account.username,
        skinUrl: info.skin_url
      })
      accountSkinName.value = `${account.username} 的皮肤`
      return
    }
    if (isYggdrasil.value && !account.server_url) {
      error.value = '该皮肤站账号缺少服务器地址，请重新登录'
    }
  } catch (e) {
    error.value = `获取当前皮肤失败: ${e instanceof Error ? e.message : String(e)}`
  } finally {
    skinLoading.value = false
  }
}

async function loadAll() {
  loading.value = true
  error.value = ''
  viewerError.value = false
  try {
    skins.value = (await offlineSkinGetAll()) || []
    await loadThumbnails(skins.value)
    await loadAccountSkin()
    previewSkin.value = null
    previewUrl.value = ''
    // 账号本身没有可用皮肤时, 自动预览皮肤库第一项, 避免整块空白
    if (!currentSkin.value && !accountSkinUrl.value && skins.value.length > 0) {
      await selectPreview(skins.value[0])
    }
  } catch (e) {
    error.value = e instanceof Error ? e.message : '加载皮肤失败'
  } finally {
    loading.value = false
  }
}

function onViewerError(messageText: string) {
  console.warn('[Skins] 3D 预览失败, 回退 2D:', messageText)
  viewerError.value = true
}

/** 选中皮肤库中的一项进行 3D 预览 (不应用) */
async function selectPreview(skin: OfflineSkinInfo) {
  previewSkin.value = skin
  previewUrl.value = ''
  try {
    previewUrl.value = await offlineSkinGetThumbnail(skin.file_name)
  } catch {
    previewUrl.value = ''
  }
}

/** 重新拉取当前账号的皮肤 (正版 / 皮肤站刷新) */
async function refreshAccountSkin() {
  busy.value = true
  error.value = ''
  message.value = ''
  try {
    await loadAccountSkin()
    message.value = '已刷新账号皮肤'
  } catch (e) {
    error.value = e instanceof Error ? e.message : '刷新失败'
  } finally {
    busy.value = false
  }
}

async function importSkin() {
  const account = activeAccount.value
  if (!account?.uuid) {
    error.value = '请先在账号页添加并选择一个账号'
    return
  }
  const path = await openFileDialog('选择皮肤 PNG', 'png').catch(() => null)
  if (!path) return
  busy.value = true
  error.value = ''
  message.value = ''
  try {
    const name = path.split(/[\\/]/).pop()?.replace(/\.png$/i, '') || '我的皮肤'
    if (isOffline.value) {
      await offlineSkinImportAndAssign(account.uuid, path, name)
      message.value = '皮肤已导入并应用'
    } else {
      // 正版 / 皮肤站: 先导入皮肤库, 再由用户选择「应用到账号」
      await offlineSkinImportPng(path)
      message.value = '皮肤已导入皮肤库，点击右侧按钮即可同步到账号'
    }
    await loadAll()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '导入失败'
  } finally {
    busy.value = false
  }
}

/** 应用皮肤: 离线写本地, 正版上传 Mojang, 皮肤站上传皮肤站 */
async function applySkin(skin: OfflineSkinInfo) {
  const account = activeAccount.value
  if (!account?.uuid) {
    error.value = '请先选择一个账号'
    return
  }
  busy.value = true
  error.value = ''
  message.value = ''
  try {
    if (isOffline.value) {
      await offlineSkinAssign(
        account.uuid,
        skin.file_name,
        skin.display_name,
        skin.is_slim,
        skin.source
      )
      message.value = `已应用皮肤 ${skin.display_name}`
    } else if (isMicrosoft.value) {
      await msaUploadSkin(account.uuid, skin.file_name, skin.is_slim)
      await accountStore.refreshMsAccount(account.uuid).catch(() => {})
      message.value = '皮肤已同步到正版账号'
    } else if (isYggdrasil.value && account.server_url) {
      await yggdrasilUploadSkin(
        account.server_url,
        account.uuid,
        skin.file_name,
        skin.is_slim
      )
      await accountStore.refreshYggdrasilAccount(account.server_url, account.uuid).catch(() => {})
      message.value = '皮肤已同步到皮肤站账号'
    }
    await loadAll()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '应用失败'
  } finally {
    busy.value = false
  }
}

async function removeSkin() {
  if (!activeAccount.value?.uuid || !isOffline.value) return
  busy.value = true
  try {
    await offlineSkinRemove(activeAccount.value.uuid)
    message.value = '已移除当前皮肤'
    await loadAll()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '移除失败'
  } finally {
    busy.value = false
  }
}

function skinThumb(skin: OfflineSkinInfo) {
  return thumbnails.value[skin.file_name] || ''
}

function applyButtonLabel(skin: OfflineSkinInfo) {
  if (currentSkin.value?.file_name === skin.file_name && isOffline.value) return '使用中'
  if (isOffline.value) return '应用'
  if (isMicrosoft.value) return '上传到账号'
  if (isYggdrasil.value) return '同步到皮肤站'
  return '应用'
}

onMounted(async () => {
  await accountStore.loadAccounts?.().catch?.(() => {})
  await loadAll()
})
</script>

<template>
  <div class="ax-page ax-page-wide">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">皮肤</h1>
        <p class="ax-page-sub">为当前账号预览、导入与应用皮肤</p>
      </div>
      <div class="ax-header-actions">
        <button class="ax-btn ghost" @click="router.push('/accounts')">
          <i class="pi pi-users"></i>
          <span>管理账号</span>
        </button>
        <button v-if="!isOffline" class="ax-btn ghost" :disabled="busy" @click="refreshAccountSkin">
          <i :class="busy ? 'pi pi-spin pi-spinner' : 'pi pi-refresh'"></i>
          <span>刷新账号皮肤</span>
        </button>
        <button class="ax-btn primary" :disabled="busy" @click="importSkin">
          <i :class="busy ? 'pi pi-spin pi-spinner' : 'pi pi-upload'"></i>
          <span>导入皮肤</span>
        </button>
      </div>
    </header>

    <div v-if="message" class="ax-toast ok">{{ message }}</div>
    <div v-if="error" class="ax-toast err">{{ error }}</div>

    <div class="skins-layout">
      <section class="ax-card skin-preview-card">
        <div class="ax-card-head">
          <h3>{{ previewSkin ? '皮肤预览' : '当前皮肤' }}</h3>
          <button
            v-if="isOffline && currentSkin && !previewSkin"
            class="ax-link"
            :disabled="busy"
            @click="removeSkin"
          >
            移除
          </button>
          <button v-else-if="previewSkin" class="ax-link" @click="previewSkin = null">
            返回当前
          </button>
        </div>
        <div class="skin-stage">
          <div v-if="skinLoading" class="skin-figure empty">
            <i class="pi pi-spin pi-spinner"></i>
          </div>
          <img
            v-else-if="displayUrl && viewerError"
            :src="displayUrl"
            alt="皮肤"
            class="skin-fallback-img"
          />
          <SkinViewer3D
            v-else-if="displayUrl"
            :key="displayKey"
            :skin-url="displayUrl"
            :slim="displaySlim"
            @error="onViewerError"
          />
          <div v-else class="skin-figure empty">
            <i class="pi pi-user"></i>
          </div>
        </div>
        <div class="skin-preview-info">
          <strong>{{ activeAccount?.username || '未选择账号' }}</strong>
          <span>{{ displayName || '尚未获取到皮肤' }}</span>
          <span class="ax-chip">{{ sourceHint }}</span>
        </div>
      </section>

      <section class="ax-card skin-library">
        <div class="ax-card-head">
          <h3>皮肤库</h3>
          <span class="ax-chip">{{ skins.length }} 个</span>
        </div>
        <div v-if="loading" class="ax-empty small">
          <i class="pi pi-spin pi-spinner"></i>
          <span>正在加载</span>
        </div>
        <div v-else-if="skins.length" class="skin-grid">
          <article
            v-for="skin in skins"
            :key="skin.file_name"
            class="skin-item"
            :class="{
              active: currentSkin?.file_name === skin.file_name,
              previewing: previewSkin?.file_name === skin.file_name
            }"
            @click="selectPreview(skin)"
          >
            <div class="skin-thumb">
              <img v-if="skinThumb(skin)" :src="skinThumb(skin)" alt="" />
              <i v-else class="pi pi-user"></i>
            </div>
            <div class="skin-item-copy">
              <strong>{{ skin.display_name }}</strong>
              <span>{{ skin.is_slim ? '纤细' : '经典' }} · {{ skin.source_description || skin.source }}</span>
            </div>
            <button
              class="ax-btn tiny"
              :class="currentSkin?.file_name === skin.file_name && isOffline ? 'ghost' : 'primary'"
              :disabled="busy"
              @click.stop="applySkin(skin)"
            >
              {{ applyButtonLabel(skin) }}
            </button>
          </article>
        </div>
        <div v-else class="ax-empty">
          <i class="pi pi-image"></i>
          <span>皮肤库还是空的</span>
          <button class="ax-btn primary" @click="importSkin">导入皮肤</button>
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

.skins-layout {
  display: grid;
  grid-template-columns: 320px minmax(0, 1fr);
  gap: 16px;
  align-items: start;
}

.skin-preview-card {
  position: sticky;
  top: 0;
}

.skin-stage {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 240px;
  border-radius: var(--card-radius);
  background: linear-gradient(180deg, var(--surface-4), var(--surface-3));
  margin-bottom: 14px;
}

.skin-figure {
  width: 150px;
  height: 210px;
  display: flex;
  align-items: center;
  justify-content: center;
}

.skin-figure img {
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
  image-rendering: pixelated;
}

.skin-fallback-img {
  width: 100%;
  height: 100%;
  object-fit: contain;
  image-rendering: pixelated;
  padding: 16px;
}

.skin-figure.empty i {
  font-size: 56px;
  color: var(--text-muted);
  opacity: 0.5;
}

.skin-preview-info {
  display: flex;
  flex-direction: column;
  gap: 3px;
  align-items: center;
  text-align: center;
}

.skin-preview-info strong {
  font-size: 15px;
  color: var(--text-primary);
}

.skin-preview-info span {
  font-size: 12.5px;
  color: var(--text-muted);
}

.skin-preview-info .ax-chip {
  height: auto;
  padding: 4px 10px;
  white-space: normal;
  text-align: center;
  line-height: 1.4;
}

.skin-grid {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.skin-item {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px;
  border: 1px solid var(--surface-5);
  border-radius: var(--ctl-radius);
  background: var(--surface-3);
  cursor: pointer;
}

.skin-item.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}

.skin-item.previewing {
  border-color: var(--primary);
  box-shadow: 0 0 0 2px var(--accent-soft);
  cursor: pointer;
}

.skin-thumb {
  width: 48px;
  height: 48px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--ctl-radius);
  background: var(--surface-4);
  overflow: hidden;
}

.skin-thumb img {
  width: 100%;
  height: 100%;
  object-fit: contain;
  image-rendering: pixelated;
}

.skin-thumb i {
  color: var(--text-muted);
}

.skin-item-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.skin-item-copy strong {
  font-size: 13.5px;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.skin-item-copy span {
  font-size: 12px;
  color: var(--text-muted);
}

@media (max-width: 900px) {
  .skins-layout {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>