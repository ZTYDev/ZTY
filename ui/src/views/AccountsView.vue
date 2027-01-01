<template>
  <div class="page-container ax-accounts-page">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">账号管理</h1>
        <p class="ax-page-sub">管理您的 Minecraft 账号，随时切换当前使用的角色</p>
      </div>
      <div class="ax-header-actions">
        <button class="ax-soft-btn" @click="showPurchaseGuide = true">
          <i class="pi pi-shopping-cart"></i>
          <span>购买正版</span>
        </button>
        <button class="ax-soft-btn" @click="showAvatarShapeDialog = true">
          <i class="pi pi-circle"></i>
          <span>头像形状</span>
        </button>
        <button class="ax-primary-btn" @click="showAddModal = true">
          <i class="pi pi-user-plus"></i>
          <span>添加账号</span>
        </button>
      </div>
    </header>

    <!-- 账号少时压成一行摘要, 账号多时才展开成统计卡 -->
    <p v-if="accountStore.accounts.length > 0 && accountStore.accounts.length < 5" class="ax-summary-line">
      共 <strong>{{ accountStore.accounts.length }}</strong> 个账号<template v-if="accountSummaryDetail"> · {{ accountSummaryDetail }}</template>
    </p>
    <div v-else-if="accountStore.accounts.length >= 5" class="ax-stat-grid">
      <div class="ax-stat-tile">
        <span class="ax-stat-label">总账号数</span>
        <strong class="ax-stat-value">{{ accountStore.accounts.length }}</strong>
        <span class="ax-stat-meta"><i class="pi pi-users"></i> 已保存</span>
      </div>
      <div class="ax-stat-tile" v-for="type in accountTypes" :key="type.value">
        <span class="ax-stat-label">{{ type.label }}</span>
        <strong class="ax-stat-value">{{ getAccountCountByType(type.value) }}</strong>
        <span class="ax-stat-meta"><i :class="type.icon"></i> 已添加</span>
      </div>
    </div>

    <div class="ax-section-head">
      <div class="ax-section-title">
        <h2>全部账号</h2>
        <span class="ax-count">{{ accountStore.accounts.length }}</span>
      </div>
    </div>

    <div class="ax-accounts-grid">
      <div
        v-for="account in accountStore.accounts"
        :key="account.uuid"
        class="ax-account-card"
        :class="{ active: accountStore.activeAccount?.uuid === account.uuid, 'needs-relogin': account.needs_relogin }"
      >
        <!-- 右上角账号类型角标 -->
        <span class="account-type-badge" :class="getAccountBadgeClass(account.account_type)">
          {{ getAccountBadgeLabel(account.account_type) }}
        </span>
        <div class="account-avatar" :style="getAvatarStyle(account)">
          <img
            v-if="account.avatarUrl"
            :src="account.avatarUrl"
            :alt="account.username"
            class="avatar-img"
            @error="onAvatarError(account)"
          />
          <span v-else class="avatar-fallback">
            {{ account.username?.charAt(0).toUpperCase() || '?' }}
          </span>
        </div>
        <div class="account-info">
          <h3>{{ account.username || account.name || '未命名' }}</h3>
          <p>{{ getAccountTypeLabel(account.account_type) }}</p>
          <p v-if="account.account_type === 'yggdrasil' && account.server_name" class="server-name">
            <i class="pi pi-server"></i> {{ account.server_name }}
          </p>
          <span v-if="accountStore.activeAccount?.uuid === account.uuid" class="active-badge">当前使用</span>
          <span v-if="account.needs_relogin" class="relogin-badge" title="本地令牌已丢失, 需要重新登录一次">需重新登录</span>
          <span
            v-if="supportsSession(account)"
            class="session-badge"
            :class="{ expired: isSessionExpired(account) }"
            :title="sessionTitle(account)"
          >
            <i :class="isSessionExpired(account) ? 'pi pi-exclamation-circle' : 'pi pi-clock'"></i>
            {{ sessionLabel(account) }}
          </span>
        </div>
        <div class="account-actions">
          <button class="action-btn" title="设为当前" @click="setActive(account)" v-if="accountStore.activeAccount?.uuid !== account.uuid && !account.needs_relogin">
            <i class="pi pi-check"></i>
          </button>
          <button class="action-btn" title="刷新令牌" @click="refreshAccount(account)" v-if="account.account_type === 'microsoft' || account.account_type === 'yggdrasil'">
            <i class="pi pi-refresh"></i>
          </button>
          <button class="action-btn" title="离线皮肤" @click="openOfflineSkinManager(account)" v-if="account.account_type === 'offline' || !account.account_type">
            <i class="pi pi-palette"></i>
          </button>
          <!-- 预览与其它操作同一行, 不再单独漂在右下角 -->
          <button
            class="action-btn"
            title="预览 3D 皮肤"
            :aria-label="`预览 ${account.username} 的 3D 皮肤`"
            @click="openSkinPreview(account)"
          >
            <i class="pi pi-eye"></i>
          </button>
          <button class="action-btn danger" title="删除" @click="confirmDelete(account)">
            <i class="pi pi-trash"></i>
          </button>
        </div>
      </div>

      <div v-if="accountStore.accounts.length === 0" class="ax-empty">
        <span class="ax-empty-icon"><i class="pi pi-user-plus"></i></span>
        <h3>还没有账号</h3>
        <p>添加微软、外置登录或离线账号，开始你的方块世界</p>
        <button class="ax-primary-btn" @click="showAddModal = true">
          <i class="pi pi-plus"></i>
          <span>添加账号</span>
        </button>
      </div>
    </div>

    <!-- 添加账号对话框 -->
    <div v-if="showAddModal" class="modal-overlay" @click="closeModal">
      <div class="modal" @click.stop>
        <div class="modal-header">
          <h3>{{ editingAccount ? '编辑账号' : '添加账号' }}</h3>
          <button class="close-btn" @click="closeModal">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <div class="form-group">
            <label>账号类型</label>
            <div class="account-type-selector">
              <button
                v-for="type in accountTypes"
                :key="type.value"
                class="type-btn"
                :class="{ active: newAccount.type === type.value }"
                @click="selectAccountType(type.value)"
              >
                <i :class="type.icon"></i>
                <span>{{ type.label }}</span>
              </button>
            </div>
          </div>

          <!-- LittleSkin OAuth 独立入口 -->
          <div class="form-group">
            <label>快捷登录</label>
            <button class="littleskin-oauth-btn" @click="startLittleskinOAuth">
              <i class="pi pi-cloud"></i>
              <span>LittleSkin OAuth 登录</span>
              <i class="pi pi-external-link"></i>
            </button>
          </div>

          <div class="form-group">
            <label>用户名 <span class="required">*</span></label>
            <input
              v-model="newAccount.username"
              type="text"
              class="form-input"
              placeholder="输入用户名"
            />
          </div>

          <div class="form-group">
            <label>UUID</label>
            <input
              v-model="newAccount.uuid"
              type="text"
              class="form-input"
              placeholder="留空将自动生成"
            />
          </div>
        </div>
        <div class="modal-footer">
          <button class="btn-secondary" @click="closeModal">取消</button>
          <button class="btn-primary" @click="saveAccount" :disabled="!newAccount.username">
            <i class="pi pi-check"></i>
            <span>保存</span>
          </button>
        </div>
      </div>
    </div>

    <!-- 删除确认对话框 -->
    <div v-if="showDeleteConfirm" class="modal-overlay" @click="showDeleteConfirm = false">
      <div class="modal" @click.stop>
        <div class="modal-header">
          <h3>确认删除</h3>
          <button class="close-btn" @click="showDeleteConfirm = false">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <div class="warning-icon">
            <i class="pi pi-exclamation-triangle"></i>
          </div>
          <p>确定要删除账号 <strong>{{ accountToDelete?.username }}</strong> 吗？</p>
          <p class="warning-text">此操作无法撤销</p>
        </div>
        <div class="modal-footer">
          <button class="btn-secondary" @click="showDeleteConfirm = false">取消</button>
          <button class="btn-danger" @click="deleteAccount">删除</button>
        </div>
      </div>
    </div>

    <!-- 3D 皮肤预览对话框 -->
    <div v-if="showSkinPreview" class="modal-overlay skin-preview-overlay" @click="closeSkinPreview">
      <div class="modal skin-preview-modal" @click.stop>
        <div class="modal-header">
          <h3>3D 皮肤预览</h3>
          <button class="close-btn" @click="closeSkinPreview">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body skin-preview-body">
          <div class="skin-preview-info">
            <h4>{{ previewAccount?.username }}</h4>
            <span class="skin-preview-type">{{ getAccountTypeLabel(previewAccount?.account_type) }}</span>
          </div>
          <div class="skin-preview-stage">
            <div v-if="skinLoading" class="skin-loading">
              <i class="pi pi-spin pi-spinner"></i>
              <span>加载皮肤中</span>
            </div>
            <div v-if="skinError" class="skin-error">
              <i class="pi pi-exclamation-triangle"></i>
              <span>{{ skinError }}</span>
            </div>
            <canvas ref="skinCanvasRef" class="skin-canvas" :class="{ hidden: skinLoading || skinError }"></canvas>
          </div>
          <div class="skin-preview-controls" v-if="!skinLoading && !skinError">
            <div class="control-group">
              <label>动画</label>
              <div class="anim-buttons">
                <button
                  v-for="opt in animationOptions"
                  :key="opt.value"
                  class="anim-btn"
                  :class="{ active: currentAnimation === opt.value }"
                  @click="setAnimation(opt.value)"
                >{{ opt.label }}</button>
              </div>
            </div>
            <div class="control-group">
              <label>披风</label>
              <button
                class="anim-btn"
                :class="{ active: showCape }"
                @click="toggleCape"
              >{{ showCape ? '隐藏' : '显示' }}</button>
            </div>
          </div>
          <div class="skin-actions-bar" v-if="!skinLoading && !skinError">
            <button class="skin-action-btn" @click="triggerImportSkin">
              <i class="pi pi-upload"></i>
              <span>导入皮肤</span>
            </button>
            <button class="skin-action-btn" @click="openSkinEditor">
              <i class="pi pi-pencil"></i>
              <span>编辑皮肤</span>
            </button>
            <button class="skin-action-btn" @click="openAvatarDialog">
              <i class="pi pi-image"></i>
              <span>设置头像</span>
            </button>
            <button class="skin-action-btn" @click="resetToDefaultSkin" v-if="customSkinLoaded">
              <i class="pi pi-replay"></i>
              <span>还原</span>
            </button>
          </div>
          <input
            ref="skinFileInputRef"
            type="file"
            accept=".png,image/png"
            style="display: none;"
            @change="onSkinFileSelected"
          />
          <p class="skin-hint">拖拽旋转 · 滚轮缩放 · 右键平移</p>
        </div>
      </div>
    </div>

    <!-- 账号头像设置对话框 -->
    <div v-if="showAvatarDialog" class="modal-overlay avatar-dialog-overlay" @click.self="closeAvatarDialog">
      <div class="modal avatar-dialog" @click.stop>
        <div class="modal-header">
          <h3>设置账号头像</h3>
          <button class="close-btn" @click="closeAvatarDialog">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body avatar-dialog-body">
          <div class="avatar-dialog-preview">
            <div class="avatar-preview-frame" :style="{ borderRadius: avatarShape.radius(96) }">
              <img v-if="avatarPendingDataUrl" :src="avatarPendingDataUrl" alt="头像预览" />
              <span v-else class="avatar-preview-empty">预览</span>
            </div>
            <p class="avatar-preview-hint">
              保存后仅在本启动器显示，不影响游戏内皮肤
            </p>
          </div>

          <div class="avatar-mode-tabs">
            <button
              class="avatar-mode-btn"
              :class="{ active: avatarMode === 'upload' }"
              @click="switchAvatarMode('upload')"
            >
              <i class="pi pi-upload"></i>
              <span>上传图片</span>
            </button>
            <button
              class="avatar-mode-btn"
              :class="{ active: avatarMode === 'skin' }"
              :disabled="!avatarSkinAvailable"
              @click="switchAvatarMode('skin')"
            >
              <i class="pi pi-images"></i>
              <span>划选皮肤</span>
            </button>
          </div>

          <!-- 上传任意图片 -->
          <div v-if="avatarMode === 'upload'" class="avatar-upload-panel">
            <button class="btn-secondary btn-sm" @click="triggerAvatarUpload">
              <i class="pi pi-folder-open"></i>
              <span>选择图片</span>
            </button>
            <p class="avatar-hint">支持 JPG / PNG / WEBP，会自动居中裁剪为正方形</p>
            <input
              ref="avatarFileInputRef"
              type="file"
              accept="image/*"
              style="display: none;"
              @change="onAvatarImageSelected"
            />
          </div>

          <!-- 在皮肤纹理上划选区域 -->
          <div v-else class="avatar-skin-panel">
            <p class="avatar-hint">在下方皮肤图上按住拖动，框选要作为头像的区域</p>
            <div class="avatar-skin-stage">
              <canvas
                ref="avatarSkinCanvasRef"
                class="avatar-skin-canvas"
                width="256"
                height="256"
                @mousedown="onAvatarSelectionDown"
                @mousemove="onAvatarSelectionMove"
                @mouseup="onAvatarSelectionUp"
                @mouseleave="onAvatarSelectionUp"
              ></canvas>
            </div>
            <div class="avatar-skin-quick">
              <button class="btn-secondary btn-sm" @click="selectAvatarFaceRegion">
                <i class="pi pi-user"></i>
                <span>选取脸部</span>
              </button>
              <button class="btn-secondary btn-sm" @click="useWholeSkinAsAvatar">
                <i class="pi pi-expand"></i>
                <span>使用整张皮肤</span>
              </button>
            </div>
          </div>

          <p v-if="avatarNotice" class="avatar-notice">{{ avatarNotice }}</p>
        </div>
        <div class="modal-footer avatar-dialog-footer">
          <button class="btn-secondary btn-sm" @click="clearAvatar">
            <i class="pi pi-replay"></i>
            <span>恢复默认</span>
          </button>
          <div class="avatar-footer-right">
            <button class="btn-secondary" @click="closeAvatarDialog">取消</button>
            <button class="btn-primary" :disabled="!avatarPendingDataUrl" @click="applyAvatar">
              <i class="pi pi-check"></i>
              <span>保存头像</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- 皮肤编辑器对话框 -->
    <div v-if="showSkinEditor" class="modal-overlay skin-editor-overlay" @click="closeSkinEditor">
      <div class="modal skin-editor-modal" @click.stop>
        <div class="modal-header">
          <h3>皮肤编辑器</h3>
          <button class="close-btn" @click="closeSkinEditor">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body skin-editor-body">
          <div class="skin-editor-layout">
            <!-- 左侧: 编辑画布 -->
            <div class="editor-canvas-area">
              <canvas
                ref="editorCanvasRef"
                class="editor-canvas"
                width="512"
                height="512"
                @mousedown="onEditorMouseDown"
                @mousemove="onEditorMouseMove"
                @mouseup="onEditorMouseUp"
                @mouseleave="onEditorMouseUp"
              ></canvas>
              <p class="editor-canvas-hint">64×64 像素 · 每格 8×8 显示</p>
            </div>

            <!-- 右侧: 工具栏 -->
            <div class="editor-sidebar">
              <div class="editor-tool-section">
                <label>工具</label>
                <div class="tool-buttons">
                  <button
                    class="tool-btn"
                    :class="{ active: editorTool === 'pen' }"
                    @click="editorTool = 'pen'"
                    title="笔刷"
                  ><i class="pi pi-pencil"></i></button>
                  <button
                    class="tool-btn"
                    :class="{ active: editorTool === 'eraser' }"
                    @click="editorTool = 'eraser'"
                    title="橡皮"
                  ><i class="pi pi-eraser"></i></button>
                  <button
                    class="tool-btn"
                    @click="fillAllSkin"
                    title="全部填充"
                  ><i class="pi pi-fill"></i></button>
                  <button
                    class="tool-btn"
                    @click="clearSkin"
                    title="清空"
                  ><i class="pi pi-trash"></i></button>
                </div>
              </div>

              <div class="editor-tool-section">
                <label>笔刷大小</label>
                <div class="brush-size-buttons">
                  <button
                    v-for="size in [1, 2, 4]"
                    :key="size"
                    class="brush-size-btn"
                    :class="{ active: brushSize === size }"
                    @click="brushSize = size"
                  >{{ size }}px</button>
                </div>
              </div>

              <div class="editor-tool-section">
                <label>颜色</label>
                <div class="color-picker-row">
                  <input
                    type="color"
                    v-model="currentColor"
                    class="color-input"
                  />
                  <span class="color-hex">{{ currentColor }}</span>
                </div>
                <div class="palette">
                  <button
                    v-for="c in paletteColors"
                    :key="c"
                    class="palette-swatch"
                    :style="{ background: c }"
                    :class="{ active: currentColor.toLowerCase() === c.toLowerCase() }"
                    @click="currentColor = c"
                  ></button>
                </div>
              </div>

              <div class="editor-tool-section">
                <label>预设皮肤</label>
                <div class="preset-buttons">
                  <button class="preset-btn" @click="loadPresetSkin('steve')">Steve</button>
                  <button class="preset-btn" @click="loadPresetSkin('alex')">Alex</button>
                  <button class="preset-btn" @click="loadPresetSkin('blank')">空白</button>
                </div>
              </div>

              <div class="editor-tool-section">
                <label>操作</label>
                <div class="editor-action-buttons">
                  <button class="editor-action-btn primary" @click="applyEditorToPreview">
                    <i class="pi pi-check"></i>
                    <span>应用到 3D</span>
                  </button>
                  <button class="editor-action-btn" @click="exportEditorSkin">
                    <i class="pi pi-download"></i>
                    <span>导出 PNG</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- 头像形状对话框 -->
    <div v-if="showAvatarShapeDialog" class="modal-overlay" @click.self="showAvatarShapeDialog = false">
      <div class="modal avatar-shape-modal" @click.stop>
        <div class="modal-header">
          <h3>头像形状</h3>
          <button class="close-btn" @click="showAvatarShapeDialog = false">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <p class="avatar-shape-desc">选择账号头像的显示形状，设置会应用到所有账号。</p>
          <div class="avatar-shape-preview">
            <div class="avatar-shape-preview-box" :style="{ borderRadius: avatarPreviewRadius }">A</div>
          </div>
          <div class="avatar-shape-options">
            <button
              v-for="option in avatarShapeOptions"
              :key="option.value"
              class="avatar-shape-option"
              :class="{ active: avatarShape.settings.shape === option.value }"
              @click="avatarShape.set({ shape: option.value })"
            >
              <span
                class="avatar-shape-demo"
                :style="{ borderRadius: shapeRadius(option.value, 34) }"
              ></span>
              <span>{{ option.label }}</span>
            </button>
          </div>
          <div v-if="avatarShape.settings.shape === 'custom'" class="avatar-shape-custom">
            <div class="avatar-shape-custom-head">
              <span>自定义圆角</span>
              <span>{{ avatarShape.settings.radius }}px</span>
            </div>
            <input
              type="range"
              min="0"
              max="32"
              step="1"
              :value="avatarShape.settings.radius"
              class="avatar-shape-slider"
              @input="onAvatarRadiusInput"
            />
          </div>
        </div>
        <div class="modal-footer">
          <button class="btn-primary" @click="showAvatarShapeDialog = false">完成</button>
        </div>
      </div>
    </div>

    <!-- 离线皮肤管理对话框 -->
    <div v-if="showOfflineSkinDialog" class="modal-overlay" @click="showOfflineSkinDialog = false">
      <div class="modal" @click.stop>
        <div class="modal-header">
          <h3>离线皮肤管理</h3>
          <button class="close-btn" @click="showOfflineSkinDialog = false">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <div v-if="ofsLoading" class="ofs-loading">
            <i class="pi pi-spin pi-spinner"></i>
            <span>加载中</span>
          </div>
          <div v-else>
            <div class="ofs-notice">
              <i class="pi pi-info-circle"></i>
              <span>皮肤仅本地预览可见，在多人游戏服务器上不会显示。</span>
            </div>

            <!-- 当前皮肤 -->
            <div class="ofs-current" v-if="ofsCurrentSkin">
              <p class="ofs-section-title">当前皮肤: {{ ofsCurrentSkin.display_name }}</p>
              <p class="ofs-section-desc">来源: {{ ofsCurrentSkin.source === 'import' ? '导入' : ofsCurrentSkin.source === 'mojang_fetch' ? '正版抓取' : ofsCurrentSkin.source }}</p>
            </div>
            <div class="ofs-current" v-else>
              <p class="ofs-section-title">未设置离线皮肤 (将使用默认 Steve)</p>
            </div>

            <p v-if="ofsStatusMessage" class="ofs-status" :class="ofsStatusType">{{ ofsStatusMessage }}</p>
            <div class="ofs-actions">
              <button class="btn-secondary btn-sm" @click="ofsTriggerImport">
                <i class="pi pi-upload"></i>
                <span>导入 PNG</span>
              </button>
              <button class="btn-secondary btn-sm" @click="showFetchDialog = true">
                <i class="pi pi-cloud-download"></i>
                <span>抓取正版</span>
              </button>
              <button class="btn-danger btn-sm" @click="removeSkin" v-if="ofsCurrentSkin">
                <i class="pi pi-trash"></i>
                <span>移除</span>
              </button>
            </div>

            <!-- 抓取正版皮肤对话框 -->
            <div v-if="showFetchDialog" class="ofs-fetch-section">
              <div class="input-group">
                <input v-model="ofsFetchUsername" type="text" class="setting-input" placeholder="输入正版玩家名" @keyup.enter="fetchOfficialSkin" />
                <button class="btn-primary btn-sm" @click="fetchOfficialSkin" :disabled="ofsFetching">
                  {{ ofsFetching ? '抓取中' : '抓取' }}
                </button>
              </div>
            </div>
          </div>
        </div>
        <input ref="ofsFileInputRef" type="file" accept=".png,image/png" style="display: none;" @change="onOfsFileSelected" />
      </div>
    </div>

    <!-- 购买正版引导 -->
    <div v-if="showPurchaseGuide" class="modal-overlay" @click.self="showPurchaseGuide = false">
      <div class="modal purchase-modal" @click.stop>
        <div class="modal-header">
          <h3>购买 Minecraft 正版</h3>
          <button class="close-btn" @click="showPurchaseGuide = false">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <p class="purchase-intro">
            正版账号可以使用微软账号登录、访问正版服务器、自定义皮肤，并支持开发者持续更新游戏。
          </p>
          <ol class="purchase-steps">
            <li>打开 Minecraft 官方商店页面（<strong>minecraft.net</strong>），不要使用来历不明的低价代购。</li>
            <li>选择 <strong>Java 版 &amp; 基岩版</strong> 组合包或仅 Java 版，登录微软账号完成支付。</li>
            <li>支付成功后，在启动器「账号管理」中选择「微软账号」并完成网页登录授权。</li>
            <li>登录成功后会显示正版角标，即可进入正版服务器。</li>
          </ol>
          <div class="purchase-warning">
            <i class="pi pi-exclamation-triangle"></i>
            <span>请只在官网购买。第三方低价账号存在被找回、封禁的风险，且无法保障你的游戏权益。</span>
          </div>
        </div>
        <div class="modal-footer">
          <button class="btn-secondary" @click="showPurchaseGuide = false">关闭</button>
          <button class="btn-primary" @click="openUrlInBrowser(PURCHASE_URL)">
            <i class="pi pi-external-link"></i>
            <span>打开官方商店</span>
          </button>
        </div>
      </div>
    </div>

    <!-- 微软账号双登录对话框 -->
    <div v-if="showMicrosoftAuth" class="modal-overlay" @click.self="cancelMicrosoftAuth">
      <div class="modal ms-auth-modal" @click.stop>
        <div class="modal-header">
          <h3>微软账号登录</h3>
          <button class="close-btn" @click="cancelMicrosoftAuth">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">

          <!-- 初始选择阶段：浏览器登录 vs 设备码登录 -->
          <div v-if="msLoginPhase === 'select'" class="ms-auth-select">
            <div class="ms-auth-select-icon">
              <i class="pi pi-microsoft"></i>
            </div>
            <p class="ms-auth-select-title">选择登录方式</p>
            <p class="ms-auth-note">您需要使用拥有 Minecraft Java 版的微软账号</p>
            <div class="ms-auth-method-buttons">
              <button class="ms-method-btn" @click="startBrowserLogin" :disabled="msLoggingIn">
                <i class="pi pi-globe"></i>
                <div class="ms-method-text">
                  <span class="ms-method-title">浏览器登录</span>
                  <span class="ms-method-desc">弹出微软登录页，一键授权</span>
                </div>
              </button>
              <button class="ms-method-btn" @click="startDeviceCodeLogin" :disabled="msLoggingIn">
                <i class="pi pi-key"></i>
                <div class="ms-method-text">
                  <span class="ms-method-title">验证码登录</span>
                  <span class="ms-method-desc">在其他设备上输入验证码授权</span>
                </div>
              </button>
            </div>
          </div>

          <!-- 浏览器登录：等待中 -->
          <div v-else-if="msLoginPhase === 'browser_waiting'" class="ms-auth-waiting">
            <div class="ms-auth-spinner">
              <i class="pi pi-spin pi-spinner"></i>
            </div>
            <p>正在打开微软登录页</p>
            <p class="ms-auth-hint">请在弹出的浏览器窗口中完成登录</p>
          </div>

          <!-- 浏览器登录：处理中 -->
          <div v-else-if="msLoginPhase === 'browser_processing'" class="ms-auth-waiting">
            <div class="ms-auth-spinner">
              <i class="pi pi-spin pi-spinner"></i>
            </div>
            <p>正在获取游戏令牌</p>
          </div>

          <!-- 设备码登录：显示验证码 -->
          <div v-else-if="msLoginPhase === 'device_waiting'" class="ms-auth-waiting">
            <div class="ms-auth-code">
              <span class="code-label">验证码</span>
              <span class="code-value">{{ msDeviceCode?.user_code }}</span>
            </div>
            <div class="ms-auth-instructions">
              <p>1. 在浏览器中打开以下网址：</p>
              <a :href="msDeviceCode?.verification_uri || ''" target="_blank" class="ms-auth-link">
                {{ msDeviceCode?.verification_uri }}
              </a>
              <p>2. 输入上方验证码</p>
              <p>3. 使用微软账号登录并确认授权</p>
            </div>
            <div v-if="msDeviceExpiresIn > 0" class="ms-auth-timer">
              剩余时间：{{ msDeviceExpiresIn }} 秒
            </div>
            <div class="ms-auth-spinner">
              <i class="pi pi-spin pi-spinner"></i>
              <span>等待授权完成</span>
            </div>
          </div>

          <!-- 设备码授权后正在获取令牌 -->
          <div v-else-if="msLoginPhase === 'device_processing'" class="ms-auth-waiting">
            <div class="ms-auth-spinner">
              <i class="pi pi-spin pi-spinner"></i>
              <span>正在获取游戏令牌</span>
            </div>
            <p class="ms-auth-hint">授权成功，正在交换 Xbox / Minecraft 令牌，请稍候</p>
          </div>

          <!-- 登录成功 -->
          <div v-else-if="msLoginPhase === 'success'" class="ms-auth-success">
            <i class="pi pi-check-circle"></i>
            <p>登录成功</p>
            <p class="ms-auth-user">{{ msLoginAccount?.username }}</p>
          </div>

          <!-- 登录失败 -->
          <div v-else-if="msLoginPhase === 'error'" class="ms-auth-error">
            <i class="pi pi-times-circle"></i>
            <p>登录失败</p>
            <p class="ms-auth-error-msg">{{ msLoginError }}</p>
          </div>
        </div>

        <div class="modal-footer">
          <button v-if="msLoginPhase === 'select'"
            class="btn-secondary"
            @click="cancelMicrosoftAuth">
            取消
          </button>
          <button v-else-if="msLoginPhase === 'browser_waiting' || msLoginPhase === 'browser_processing' || msLoginPhase === 'device_waiting' || msLoginPhase === 'device_processing'"
            class="btn-secondary"
            @click="cancelMicrosoftAuth">
            取消登录
          </button>
          <button v-else-if="msLoginPhase === 'success'"
            class="btn-primary"
            @click="confirmMicrosoftLogin">
            <i class="pi pi-check"></i>
            <span>完成</span>
          </button>
          <button v-else-if="msLoginPhase === 'error'"
            class="btn-primary"
            @click="resetMicrosoftAuth">
            <i class="pi pi-refresh"></i>
            <span>重试</span>
          </button>
        </div>
      </div>
    </div>

    <!-- 皮肤站账号登录对话框 -->
    <div v-if="showYggdrasilAuth" class="modal-overlay" @click.self="cancelYggdrasilAuth">
      <div class="modal ygg-auth-modal" @click.stop>
        <div class="modal-header">
          <h3>皮肤站账号登录</h3>
          <button class="close-btn" @click="cancelYggdrasilAuth">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <!-- 登录表单 -->
          <div v-if="!yggLoginSuccess">
            <p class="ygg-auth-intro">
              使用第三方 Yggdrasil 皮肤站账号登录，支持 Blessing Skin Server / LittleSkin 等。
            </p>

            <!-- 常用皮肤站快捷填充 -->
            <div class="form-group">
              <label>常用皮肤站</label>
              <div class="ygg-preset-servers">
                <button
                  v-for="server in yggPresetServers"
                  :key="server.url"
                  type="button"
                  class="ygg-preset-btn"
                  :class="{ active: yggLoginForm.server_url === server.url }"
                  @click="applyPresetServer(server.url)"
                >
                  {{ server.name }}
                </button>
              </div>
            </div>

            <div class="form-group">
              <label>皮肤站地址 <span class="required">*</span></label>
              <input
                v-model="yggLoginForm.server_url"
                type="text"
                class="form-input"
                placeholder="https://littleskin.cn"
                :disabled="yggLoggingIn"
              />
              <small class="form-hint">以 http:// 或 https:// 开头，无需末尾斜杠</small>
            </div>

            <div class="form-group">
              <label>用户名或邮箱 <span class="required">*</span></label>
              <input
                v-model="yggLoginForm.username"
                type="text"
                class="form-input"
                placeholder="输入用户名或邮箱"
                :disabled="yggLoggingIn"
                @keyup.enter="submitYggdrasilLogin"
              />
            </div>

            <div class="form-group">
              <label>密码 <span class="required">*</span></label>
              <input
                v-model="yggLoginForm.password"
                type="password"
                class="form-input"
                placeholder="输入密码"
                :disabled="yggLoggingIn"
                @keyup.enter="submitYggdrasilLogin"
              />
            </div>

            <div v-if="yggLoginError" class="ygg-auth-error-msg">
              <i class="pi pi-exclamation-triangle"></i>
              <span>{{ yggLoginError }}</span>
            </div>
          </div>

          <!-- 登录成功 -->
          <div v-else class="ygg-auth-success">
            <i class="pi pi-check-circle"></i>
            <p>登录成功</p>
            <p class="ygg-auth-user">{{ yggLoginAccountName }}</p>
            <p class="ygg-auth-hint">账号已自动选中，可直接启动游戏</p>
          </div>
        </div>
        <div class="modal-footer">
          <button v-if="!yggLoginSuccess"
            class="btn-secondary"
            @click="cancelYggdrasilAuth"
            :disabled="yggLoggingIn">
            取消
          </button>
          <button v-if="!yggLoginSuccess"
            class="btn-primary"
            @click="submitYggdrasilLogin"
            :disabled="yggLoggingIn">
            <i class="pi pi-spin pi-spinner" v-if="yggLoggingIn"></i>
            <i class="pi pi-sign-in" v-else></i>
            <span>{{ yggLoggingIn ? '登录中' : '登录' }}</span>
          </button>
          <button v-else
            class="btn-primary"
            @click="confirmYggdrasilLogin">
            <i class="pi pi-check"></i>
            <span>完成</span>
          </button>
        </div>
      </div>
    </div>

    <!-- LittleSkin OAuth 登录对话框 -->
    <div v-if="showLittleSkinAuth" class="modal-overlay" @click.self="cancelLittleSkinAuth">
      <div class="modal ls-auth-modal" @click.stop>
        <div class="modal-header">
          <h3>LittleSkin OAuth 登录</h3>
          <button class="close-btn" @click="cancelLittleSkinAuth">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <!-- 等待模式 (自动/手动选择或授权中) -->
          <div v-if="lsAuthPhase === 'starting' || lsAuthPhase === 'waiting_auto'">
            <div class="ls-auth-waiting">
              <i class="pi pi-spin pi-spinner"></i>
              <p v-if="lsAuthPhase === 'starting'">启动授权服务器</p>
              <p v-else>等待浏览器授权完成</p>
              <p class="ls-auth-hint" v-if="lsAuthPhase === 'waiting_auto'">
                请在浏览器中登录 LittleSkin 并完成授权
              </p>
            </div>
          </div>

          <!-- 自动模式成功 -->
          <div v-else-if="lsAuthPhase === 'success'" class="ls-auth-success">
            <i class="pi pi-check-circle"></i>
            <p>登录成功</p>
            <p class="ls-auth-user" v-if="lsAuthAccount?.username">{{ lsAuthAccount.username }}</p>
            <p class="ls-auth-hint">LittleSkin 账号已自动选中，可直接启动游戏</p>
          </div>

          <!-- 多个游戏角色: 让用户自己选 -->
          <div v-else-if="lsAuthPhase === 'choose_profile'" class="ls-auth-profiles">
            <p class="ls-auth-manual-desc">该账号下有多个游戏角色，请选择要登录的角色：</p>
            <div class="ls-profile-list">
              <label
                v-for="profile in lsProfiles"
                :key="profile.id"
                class="ls-profile-item"
                :class="{ selected: lsSelectedProfile === profile.id }"
              >
                <input v-model="lsSelectedProfile" type="radio" :value="profile.id" />
                <span class="ls-profile-name">{{ profile.name }}</span>
                <span class="ls-profile-id">{{ profile.id }}</span>
              </label>
            </div>
            <p v-if="lsProfileError" class="ls-auth-error-msg">{{ lsProfileError }}</p>
          </div>

          <!-- 自动模式失败 (端口 80 不可用) → 手动模式 -->
          <div v-else-if="lsAuthPhase === 'manual_required'">
            <div class="ls-auth-manual">
              <div class="ls-auth-manual-icon">
                <i class="pi pi-info-circle"></i>
              </div>
              <p class="ls-auth-manual-desc">
                无法自动监听回调 (端口 80 被占用)，请按以下步骤手动操作：
              </p>
              <ol class="ls-auth-manual-steps">
                <li>点击下方按钮在浏览器中打开授权页面</li>
                <li>登录 LittleSkin 并完成授权</li>
                <li>浏览器跳转失败后 (地址栏显示 <code>http://127.0.0.1/callback?code=xxx</code>)</li>
                <li>从浏览器地址栏复制 <code>code=</code> 后面的参数值</li>
                <li>粘贴到下方输入框中</li>
              </ol>
              <div class="form-group" style="margin-top: 12px;">
                <input
                  v-model="lsManualCode"
                  type="text"
                  class="form-input"
                  placeholder="在此粘贴授权码 (code= 后面的值)"
                  @keyup.enter="submitLittleSkinManual"
                />
              </div>
              <button class="btn-primary" style="width: 100%;" @click="submitLittleSkinManual" :disabled="!lsManualCode.trim()">
                <i class="pi pi-check"></i>
                <span>提交授权码</span>
              </button>
            </div>
          </div>

          <!-- 错误 -->
          <div v-else-if="lsAuthPhase === 'error'" class="ls-auth-error">
            <i class="pi pi-times-circle"></i>
            <p>登录失败</p>
            <p class="ls-auth-error-msg">{{ lsAuthError }}</p>
          </div>
        </div>
        <div class="modal-footer">
          <button v-if="lsAuthPhase === 'starting' || lsAuthPhase === 'waiting_auto'"
            class="btn-secondary" @click="cancelLittleSkinAuth">
            取消
          </button>
          <button v-if="lsAuthPhase === 'manual_required'"
            class="btn-secondary" @click="openLittleSkinAuthUrl">
            <i class="pi pi-external-link"></i>
            <span>在浏览器中打开授权</span>
          </button>
          <button v-if="lsAuthPhase === 'manual_required'"
            class="btn-secondary" @click="cancelLittleSkinAuth">
            取消
          </button>
          <button v-if="lsAuthPhase === 'success'"
            class="btn-primary" @click="confirmLittleSkinLogin">
            <i class="pi pi-check"></i>
            <span>完成</span>
          </button>
          <button v-if="lsAuthPhase === 'choose_profile'"
            class="btn-secondary" @click="cancelLittleSkinAuth">
            取消
          </button>
          <button v-if="lsAuthPhase === 'choose_profile'"
            class="btn-primary" @click="confirmLittleSkinProfile" :disabled="!lsSelectedProfile || lsProfileSubmitting">
            <i :class="lsProfileSubmitting ? 'pi pi-spin pi-spinner' : 'pi pi-check'"></i>
            <span>使用该角色</span>
          </button>
          <button v-if="lsAuthPhase === 'error'"
            class="btn-primary" @click="retryLittleSkinAuth">
            <i class="pi pi-refresh"></i>
            <span>重试</span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, reactive, computed, onMounted, onUnmounted, nextTick } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import { useAccountStore } from '@/stores/account'
import * as api from '@/api'
import { openInternalBrowser } from '@/api/browser'
import { SkinViewer, WalkingAnimation, IdleAnimation, RunningAnimation, FlyingAnimation } from 'skinview3d'
import { useAvatarShape, type AvatarShape } from '@/utils/avatarShape'

// ==================== 登录有效期（会话过期） ====================
// 正版与皮肤站账号的登录状态有硬性有效期（设置里可选 7/14/30/90 天或永不过期），
// 到期后不再静默续期，必须重新登录，避免本机凭据被复制走后无限期冒用。

/** 当前设置的有效期天数（0 = 永不过期） */
const sessionDays = ref(0)
/** 每分钟刷新一次，让「剩余 X 天」与「已过期」标签保持准确 */
const sessionTick = ref(Date.now())
let sessionTimer: number | null = null

const sessionAccountTypes = ['microsoft', 'yggdrasil'] as const

function supportsSession(account: any): boolean {
  return sessionAccountTypes.includes(account?.account_type)
}

function isSessionExpired(account: any): boolean {
  if (!supportsSession(account) || !account?.expires_at) return false
  const expires = new Date(account.expires_at).getTime()
  return Number.isFinite(expires) && sessionTick.value > expires
}

/** 会话标签文案: 「已过期」/「3 天后过期」/「今天过期」 */
function sessionLabel(account: any): string {
  if (!account?.expires_at) return '不过期'
  const expires = new Date(account.expires_at).getTime()
  if (!Number.isFinite(expires)) return '不过期'
  const remainMs = expires - sessionTick.value
  if (remainMs <= 0) return '已过期'
  const days = Math.ceil(remainMs / 86400000)
  if (days <= 1) return '今天过期'
  return `${days} 天后过期`
}

function sessionTitle(account: any): string {
  if (!account?.expires_at) {
    return `登录长期有效${sessionDays.value === 0 ? '（当前设置为永不过期）' : ''}`
  }
  const expires = new Date(account.expires_at)
  const text = `有效期至 ${expires.toLocaleString('zh-CN', { hour12: false })}`
  return isSessionExpired(account) ? `${text}，已过期，需重新登录` : text
}


const accountStore = useAccountStore()
const showAddModal = ref(false)
const showDeleteConfirm = ref(false)
const showMicrosoftAuth = ref(false)
const accountToDelete = ref<any>(null)
const editingAccount = ref<any>(null)
const isSaving = ref(false)

// ===== 购买正版引导 =====
const showPurchaseGuide = ref(false)
const PURCHASE_URL = 'https://www.minecraft.net/zh-hans/store/minecraft-java-edition'

// ===== 头像形状 =====
const avatarShape = useAvatarShape()
const showAvatarShapeDialog = ref(false)
const avatarShapeOptions: { value: AvatarShape; label: string }[] = [
  { value: 'square', label: '方形' },
  { value: 'circle', label: '圆形' },
  { value: 'rounded', label: '圆方形' },
  { value: 'custom', label: '自定义' }
]
const avatarPreviewRadius = computed(() => avatarShape.radius(64))

function shapeRadius(shape: AvatarShape, size: number): string {
  if (shape === 'square') return '0px'
  if (shape === 'circle') return '50%'
  if (shape === 'rounded') return `${Math.round(size * 0.28)}px`
  return `${avatarShape.settings.radius}px`
}

function onAvatarRadiusInput(event: Event) {
  avatarShape.set({ radius: Number((event.target as HTMLInputElement).value) })
}

// ===== 离线皮肤管理状态 =====
const showOfflineSkinDialog = ref(false)
const ofsTargetAccount = ref<any>(null)
const ofsLoading = ref(false)
const ofsCurrentSkin = ref<api.OfflineSkinInfo | null>(null)
const ofsFileInputRef = ref<HTMLInputElement | null>(null)
const showFetchDialog = ref(false)
const ofsFetchUsername = ref('')
const ofsFetching = ref(false)
const ofsStatusMessage = ref('')
const ofsStatusType = ref('success')

function ofsShowStatus(msg: string, type: 'success' | 'error' = 'success') {
  ofsStatusMessage.value = msg
  ofsStatusType.value = type
  setTimeout(() => { ofsStatusMessage.value = '' }, 4000)
}

async function openOfflineSkinManager(account: any) {
  ofsTargetAccount.value = account
  showOfflineSkinDialog.value = true
  showFetchDialog.value = false
  ofsFetchUsername.value = ''
  ofsStatusMessage.value = ''
  await loadOfflineSkinData()
}

async function loadOfflineSkinData() {
  ofsLoading.value = true
  try {
    if (ofsTargetAccount.value?.uuid) {
      const skin = await api.offlineSkinGetForUuid(ofsTargetAccount.value.uuid)
      ofsCurrentSkin.value = skin
    }
  } catch (e) {
    console.error('加载离线皮肤数据失败:', e)
  } finally {
    ofsLoading.value = false
  }
}

// 设置离线皮肤后更新账号卡片头像和3D预览
async function updateAccountSkinAvatar(fileName: string) {
  if (!ofsTargetAccount.value?.uuid) return
  try {
    const fullSkin = await api.offlineSkinGetThumbnail(fileName)
    if (!fullSkin) return
    // 尝试裁剪头部; 失败时回退到完整皮肤
    const headUrl = await extractSkinHead(fullSkin).catch(() => fullSkin)
    const target = accountStore.accounts.find(a => a.uuid === ofsTargetAccount.value?.uuid)
    if (target && headUrl) {
      target.avatarUrl = headUrl
      // 持久化到 localStorage, 重启后由 restoreCustomSkins 恢复
      customSkinHeadMap[ofsTargetAccount.value.uuid] = headUrl
      persistCustomSkins()
    }
    // 同步更新3D预览 (如果已打开且是同一个账号)
    if (showSkinPreview.value && previewAccount.value?.uuid === ofsTargetAccount.value?.uuid && skinViewerInstance) {
      await skinViewerInstance.loadSkin(fullSkin).catch(() => {})
    }
  } catch (e) {
    console.warn('更新账号头像失败:', e)
  }
}

function ofsTriggerImport() {
  ofsFileInputRef.value?.click()
}

async function onOfsFileSelected(event: Event) {
  const input = event.target as HTMLInputElement
  if (!input.files?.length) return

  try {
    const { openFileDialog } = await import('@/api')
    const result = await openFileDialog('选择皮肤 PNG 文件', '*.png')
    if (!result || !ofsTargetAccount.value?.uuid) return
    const skinInfo = await api.offlineSkinImportAndAssign(
      ofsTargetAccount.value.uuid,
      result,
      '自定义皮肤'
    )
    ofsCurrentSkin.value = skinInfo
    await updateAccountSkinAvatar(skinInfo.file_name).catch(() => {})
    ofsShowStatus(`已导入并设置为: ${skinInfo.display_name}`, 'success')
  } catch (e) {
    console.error('导入皮肤失败:', e)
    ofsShowStatus('导入皮肤失败', 'error')
  } finally {
    input.value = ''
  }
}

async function fetchOfficialSkin() {
  if (!ofsFetchUsername.value.trim() || !ofsTargetAccount.value?.uuid) return
  ofsFetching.value = true
  ofsStatusMessage.value = ''
  try {
    const [fileName, _uuid, isSlim] = await api.offlineSkinFetchOfficial(ofsFetchUsername.value.trim())
    const result = await api.offlineSkinAssign(
      ofsTargetAccount.value.uuid,
      fileName,
      ofsFetchUsername.value.trim() + ' 的皮肤',
      isSlim,
      'mojang_fetch'
    )
    ofsCurrentSkin.value = result
    // 同步更新账号卡片头像
    await updateAccountSkinAvatar(result.file_name)
    ofsShowStatus(`已成功抓取 ${ofsFetchUsername.value.trim()} 的皮肤`, 'success')
    showFetchDialog.value = false
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e)
    ofsShowStatus(`抓取失败: ${msg}`, 'error')
  } finally {
    ofsFetching.value = false
  }
}

async function removeSkin() {
  if (!ofsTargetAccount.value?.uuid) return
  try {
    await api.offlineSkinRemove(ofsTargetAccount.value.uuid)
    ofsCurrentSkin.value = null
  } catch (e) {
    console.error('移除皮肤失败:', e)
  }
}

// ===== 3D 皮肤预览状态 =====
const showSkinPreview = ref(false)
const previewAccount = ref<any>(null)
const skinCanvasRef = ref<HTMLCanvasElement | null>(null)
const skinLoading = ref(false)
const skinError = ref('')
const currentAnimation = ref<'idle' | 'walking' | 'running' | 'flying' | 'none'>('walking')
const showCape = ref(true)
let skinViewerInstance: SkinViewer | null = null

// 持久化自定义皮肤: key = account.uuid, value = dataURL
const customSkinDataMap: Record<string, string> = {}
// 持久化头像: key = account.uuid, value = head 64x64 dataURL
const customSkinHeadMap: Record<string, string> = {}
const STORAGE_KEY = 'zty_custom_skins'

// 保存自定义皮肤和头像到 localStorage
function persistCustomSkins() {
  try {
    const data: Record<string, { skin: string; head?: string }> = {}
    // 合并两部映射表的所有 key, 确保只有 head 的条目也被持久化
    const allKeys = new Set([...Object.keys(customSkinDataMap), ...Object.keys(customSkinHeadMap)])
    for (const uuid of allKeys) {
      if (customSkinDataMap[uuid] || customSkinHeadMap[uuid]) {
        data[uuid] = {
          skin: customSkinDataMap[uuid] || '',
          head: customSkinHeadMap[uuid]
        }
      }
    }
    localStorage.setItem(STORAGE_KEY, JSON.stringify(data))
  } catch (e) {
    console.warn('保存自定义皮肤到 localStorage 失败:', e)
  }
}

// 从 localStorage 加载自定义皮肤并恢复头像
function restoreCustomSkins() {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return
    const data: Record<string, { skin: string; head?: string }> = JSON.parse(raw)
    for (const uuid of Object.keys(data)) {
      const entry = data[uuid]
      if (entry?.skin) {
        customSkinDataMap[uuid] = entry.skin
      }
      if (entry?.head) {
        customSkinHeadMap[uuid] = entry.head
        // 恢复头像到 account 对象
        const target = accountStore.accounts.find(a => a.uuid === uuid)
        if (target) {
          target.avatarUrl = entry.head
        }
      }
    }
  } catch (e) {
    console.warn('从 localStorage 加载自定义皮肤失败:', e)
  }
}

// 恢复已分配的离线皮肤头像 (从后端 skin_map.json 兜底)
async function restoreOfflineSkinAvatars() {
  for (const acc of accountStore.accounts) {
    if (acc.account_type !== 'offline' && acc.account_type !== undefined) continue
    if (!acc.uuid || acc.avatarUrl) continue
    try {
      const skinInfo = await api.offlineSkinGetForUuid(acc.uuid)
      if (!skinInfo) continue
      const fullSkin = await api.offlineSkinGetThumbnail(skinInfo.file_name)
      if (!fullSkin) continue
      const headUrl = await extractSkinHead(fullSkin)
      if (headUrl) {
        acc.avatarUrl = headUrl
        // 也缓存在 localStorage 供下次快速恢复
        customSkinHeadMap[acc.uuid] = headUrl
      }
    } catch (e) {
      console.warn(`恢复离线头像失败 ${acc.username}:`, e)
    }
  }
  persistCustomSkins()
}

// 当前账号是否已加载自定义皮肤 (从映射表计算)
const customSkinLoaded = computed(() => {
  if (!previewAccount.value?.uuid) return false
  return previewAccount.value.uuid in customSkinDataMap
})

// 皮肤导入相关
const skinFileInputRef = ref<HTMLInputElement | null>(null)

// 皮肤编辑器相关
const showSkinEditor = ref(false)
const editorCanvasRef = ref<HTMLCanvasElement | null>(null)
const editorTool = ref<'pen' | 'eraser'>('pen')
const brushSize = ref(1)
const currentColor = ref('#8b5a2b')
const paletteColors = [
  '#000000', '#ffffff', '#7f7f7f', '#c3c3c3',
  '#8b5a2b', '#a0522d', '#d2691e', '#f4a460',
  '#ff0000', '#dc143c', '#ff6347', '#ffa07a',
  '#ffa500', '#ffd700', '#ffff00', '#adff2f',
  '#00ff00', '#32cd32', '#228b22', '#008000',
  '#00ffff', '#1e90ff', '#4169e1', '#0000ff',
  '#000080', '#4b0082', '#8a2be2', '#9370db',
  '#ff00ff', '#ee82ee', '#c71585', '#ffb6c1'
]
// 64x64 像素数据 (RGBA, 长度 = 64*64*4)
let editorPixels: Uint8ClampedArray = new Uint8ClampedArray(64 * 64 * 4)
let editorCtx: CanvasRenderingContext2D | null = null
let isDrawing = false

const animationOptions = [
  { value: 'walking' as const, label: '行走' },
  { value: 'idle' as const, label: '站立' },
  { value: 'running' as const, label: '奔跑' },
  { value: 'flying' as const, label: '飞行' },
  { value: 'none' as const, label: '静止' }
]

// ===== 微软双登录状态 =====
type MsLoginPhase = 'select' | 'browser_waiting' | 'browser_processing' | 'device_waiting' | 'device_processing' | 'success' | 'error'
const msLoginPhase = ref<MsLoginPhase>('select')
const msLoggingIn = ref(false)
const msLoginAccount = ref<api.MsAccountInfo | null>(null)
const msLoginError = ref('')

// 设备码专属状态
const msDeviceCode = ref<api.DeviceCodeInfo | null>(null)
const msDeviceExpiresIn = ref(0)
let msDevicePollTimer: number | null = null
let msDeviceCountdownTimer: number | null = null
let msDevicePollRetryCount = 0
const MS_DEVICE_POLL_MAX_RETRIES = 5

const newAccount = reactive({
  type: 'offline',
  username: '',
  uuid: ''
})

const accountTypes = [
  { value: 'offline', label: '离线账号', icon: 'pi pi-user', color: 'gray' },
  { value: 'microsoft', label: '微软账号', icon: 'pi pi-microsoft', color: 'blue' },
  { value: 'yggdrasil', label: '皮肤站账号', icon: 'pi pi-cloud', color: 'purple' },
]

const avatarColors = [
  '#3b82f6', '#10b981', '#f59e0b', '#ef4444', '#8b5cf6',
  '#ec4899', '#06b6d4', '#84cc16', '#f97316', '#6366f1'
]

function getAccountCountByType(type: string): number {
  return accountStore.accounts.filter(a => a.account_type === type).length
}

/** 账号摘要: 「微软账号 1 · 离线账号 2」, 数据量小时替代统计卡 */
const accountSummaryDetail = computed(() =>
  accountTypes
    .map((type) => ({ label: type.label, count: getAccountCountByType(type.value) }))
    .filter((item) => item.count > 0)
    .map((item) => `${item.label} ${item.count}`)
    .join(' · ')
)

function getAccountTypeLabel(type?: string): string {
  const labels: Record<string, string> = {
    offline: '离线账号',
    mojang: '微软账号',
    microsoft: '微软账号',
    yggdrasil: '皮肤站账号'
  }
  return type ? (labels[type] || type) : '未知类型'
}

// 账号类型角标文本 (右上角徽章): 与统计卡、卡片副标题用同一套术语
function getAccountBadgeLabel(type?: string): string {
  switch (type) {
    case 'microsoft':
    case 'mojang':
      return '微软账号'
    case 'yggdrasil':
      return '皮肤站账号'
    case 'offline':
    default:
      return '离线账号'
  }
}

// 账号类型角标样式类 (颜色区分)
function getAccountBadgeClass(type?: string): string {
  switch (type) {
    case 'microsoft':
    case 'mojang':
      return 'badge-official'
    case 'yggdrasil':
      return 'badge-third-party'
    case 'offline':
    default:
      return 'badge-offline'
  }
}

// 头像图片加载失败时清除 avatarUrl, 触发 v-else 渲染首字母色块回退
function onAvatarError(account: any) {
  const current: string | undefined = account?.avatarUrl
  if (!current) return
  // 自定义头像 (data URL) 加载失败时直接回退到首字母色块
  if (current.startsWith('data:')) {
    account.avatarUrl = undefined
    return
  }

  const uuid = account.uuid?.trim?.()
  const username = account.username?.trim?.()

  if (current.includes('crafatar.com')) {
    account.avatarUrl = uuid
      ? `https://minotar.net/avatar/${uuid}/64`
      : username
        ? `https://mc-heads.net/avatar/${encodeURIComponent(username)}/64`
        : undefined
    return
  }
  if (current.includes('minotar.net')) {
    account.avatarUrl = username
      ? `https://mc-heads.net/avatar/${encodeURIComponent(username)}/64`
      : undefined
    return
  }
  if (current.includes('mc-heads.net')) {
    account.avatarUrl = undefined
    return
  }

  // 皮肤站自带头像等其它来源失败: 尝试官方皮肤头像服务
  if (uuid) {
    account.avatarUrl = `https://crafatar.com/avatars/${uuid}?size=64&overlay`
  } else if (username) {
    account.avatarUrl = `https://minotar.net/avatar/${encodeURIComponent(username)}/64`
  } else {
    account.avatarUrl = undefined
  }
}

function getAvatarStyle(account: any): Record<string, string> {
  const hash = account.username?.charCodeAt(0) || 0
  const color = avatarColors[hash % avatarColors.length]
  return {
    background: `linear-gradient(135deg, ${color}, ${adjustColor(color, -20)})`,
    borderRadius: avatarShape.radius(64)
  }
}

function adjustColor(color: string, amount: number): string {
  const hex = color.replace('#', '')
  const r = Math.max(0, Math.min(255, parseInt(hex.substr(0, 2), 16) + amount))
  const g = Math.max(0, Math.min(255, parseInt(hex.substr(2, 2), 16) + amount))
  const b = Math.max(0, Math.min(255, parseInt(hex.substr(4, 2), 16) + amount))
  return `#${r.toString(16).padStart(2, '0')}${g.toString(16).padStart(2, '0')}${b.toString(16).padStart(2, '0')}`
}

async function setActive(account: any) {
  try {
    await accountStore.setActiveAccount(account.id ?? account.uuid)
  } catch (e) {
    console.error('设置账号失败:', e)
    alert('设置账号失败: ' + (e as Error).message)
  }
}

/** 登录有效期已过: 直接引导重新登录（不再尝试刷新令牌） */
async function promptRelogin(account: any) {
  const isMs = account.account_type === 'microsoft'
  if (
    await askConfirm({
      title: isMs ? '重新登录微软账号' : '重新登录皮肤站账号',
      message: `该账号的登录状态已超过有效期（${sessionDays.value} 天），为保护账号安全需要重新登录一次。`,
      confirmText: '重新登录'
    })
  ) {
    if (isMs) {
      openMicrosoftAuth()
    } else {
      // 皮肤站账号沿用同一站点地址，用户只需再输入一次密码
      openYggdrasilAuth({
        server_url: account.server_url,
        username: account.username
      })
    }
  }
}

async function refreshAccount(account: any) {
  if (supportsSession(account) && isSessionExpired(account)) {
    await promptRelogin(account)
    return
  }
  if (account.account_type === 'microsoft') {
    const ok = await accountStore.refreshMsAccount(account.uuid)
    if (!ok) {
      // 刷新失败通常是授权过期, 引导重新登录而不是让用户删号重建
      if (
        await askConfirm({
          title: '重新登录微软账号',
          message: '刷新令牌失败，授权可能已过期。重新登录后会打开微软授权页面。',
          confirmText: '重新登录'
        })
      ) {
        openMicrosoftAuth()
      }
    }
  } else if (account.account_type === 'yggdrasil') {
    await refreshYggdrasilAccount(account)
  }
}

function confirmDelete(account: any) {
  accountToDelete.value = account
  showDeleteConfirm.value = true
}

async function deleteAccount() {
  if (!accountToDelete.value) return
  try {
    await accountStore.deleteAccount(accountToDelete.value.id ?? accountToDelete.value.uuid)
    showDeleteConfirm.value = false
    accountToDelete.value = null
  } catch (e) {
    console.error('删除账号失败:', e)
    alert('删除失败: ' + (e as Error).message)
  }
}

function closeModal() {
  showAddModal.value = false
  editingAccount.value = null
  newAccount.type = 'offline'
  newAccount.username = ''
  newAccount.uuid = ''
}

function selectAccountType(type: string) {
  if (type === 'microsoft') {
    showAddModal.value = false
    openMicrosoftAuth()
  } else if (type === 'yggdrasil') {
    showAddModal.value = false
    openYggdrasilAuth()
  } else {
    newAccount.type = type
  }
}

async function saveAccount() {
  if (!newAccount.username.trim()) {
    alert('请输入用户名')
    return
  }
  try {
    isSaving.value = true
    // Bug F-06 修复(方案B): 所有离线 UUID 统一通过后端 generate_offline_uuid 命令生成,
    // 严格遵循 Minecraft 规范 UUID v3 = MD5("OfflinePlayer:" + username),
    // 替代原先使用 Math.random 生成随机 UUID v4 的实现,
    // 保证同名账号在不同安装中得到相同 UUID, 与游戏内 UUID 一致.
    let uuid = newAccount.uuid
    if (!uuid) {
      uuid = await api.generateOfflineUuid(newAccount.username.trim())
    }
    const accountData = {
      account_type: newAccount.type,
      username: newAccount.username.trim(),
      uuid,
      is_selected: accountStore.accounts.length === 0,
      created_at: new Date().toISOString()
    }
    await accountStore.saveAccount(accountData)
    closeModal()
  } catch (e) {
    console.error('保存账号失败:', e)
    alert('保存失败: ' + (e as Error).message)
  } finally {
    isSaving.value = false
  }
}

// ===== 微软双登录 =====

function openMicrosoftAuth() {
  showMicrosoftAuth.value = true
  msLoginPhase.value = 'select'
  msLoggingIn.value = false
  msLoginAccount.value = null
  msLoginError.value = ''
  msDeviceCode.value = null
  msDeviceExpiresIn.value = 0
}

async function cancelMicrosoftAuth() {
  stopDevicePoll()
  // 登录已成功时无需取消后端流程, 只需把新账号同步到列表
  if (msLoginPhase.value === 'success') {
    showMicrosoftAuth.value = false
    try {
      await accountStore.loadAccounts()
    } catch (e) {
      console.error('刷新账号列表失败:', e)
    }
    return
  }
  api.msaCancelLogin().catch(() => {})
  showMicrosoftAuth.value = false
  msLoginPhase.value = 'select'
  msLoggingIn.value = false
}

function resetMicrosoftAuth() {
  stopDevicePoll()
  api.msaCancelLogin().catch(() => {})
  msLoginPhase.value = 'select'
  msLoggingIn.value = false
  msLoginAccount.value = null
  msLoginError.value = ''
  msDeviceCode.value = null
  msDeviceExpiresIn.value = 0
  msDevicePollRetryCount = 0
}

async function confirmMicrosoftLogin() {
  // 后端已自动保存账号，关闭弹窗并刷新列表
  showMicrosoftAuth.value = false
  try {
    await accountStore.loadAccounts()
  } catch (e) {
    console.error('刷新账号列表失败:', e)
  }
}

// ===== Yggdrasil 皮肤站登录 =====

const showYggdrasilAuth = ref(false)
const yggLoggingIn = ref(false)
const yggLoginError = ref('')
const yggLoginSuccess = ref(false)
const yggLoginAccountName = ref('')

// 皮肤站登录表单
const yggLoginForm = reactive({
  server_url: '',
  username: '',
  password: ''
})

// 常用皮肤站快捷填充
const yggPresetServers = [
  { name: 'LittleSkin', url: 'https://littleskin.cn' },
  { name: 'Blessing Skin Server', url: 'https://skin.example.com' }
]

function openYggdrasilAuth(prefill?: { server_url?: string; username?: string }) {
  showYggdrasilAuth.value = true
  yggLoggingIn.value = false
  yggLoginError.value = ''
  yggLoginSuccess.value = false
  yggLoginAccountName.value = ''
  yggLoginForm.server_url = prefill?.server_url || ''
  yggLoginForm.username = prefill?.username || ''
  yggLoginForm.password = ''
}

function cancelYggdrasilAuth() {
  showYggdrasilAuth.value = false
  yggLoggingIn.value = false
  yggLoginError.value = ''
  yggLoginSuccess.value = false
}

function applyPresetServer(url: string) {
  yggLoginForm.server_url = url
}

async function submitYggdrasilLogin() {
  // 表单校验
  if (!yggLoginForm.server_url.trim()) {
    yggLoginError.value = '请输入皮肤站地址'
    return
  }
  if (!yggLoginForm.username.trim()) {
    yggLoginError.value = '请输入用户名或邮箱'
    return
  }
  if (!yggLoginForm.password) {
    yggLoginError.value = '请输入密码'
    return
  }

  yggLoggingIn.value = true
  yggLoginError.value = ''
  yggLoginSuccess.value = false

  try {
    const result = await api.yggdrasilLogin(
      yggLoginForm.server_url.trim(),
      yggLoginForm.username.trim(),
      yggLoginForm.password
    )

    if (result.success && result.account) {
      yggLoginSuccess.value = true
      yggLoginAccountName.value = result.account.username
      // 后端已自动保存账号并选中, 刷新前端账号列表
      try {
        await accountStore.loadAccounts()
      } catch (e) {
        console.error('刷新账号列表失败:', e)
      }
    } else {
      yggLoginError.value = result.error || '登录失败，请检查服务器地址、用户名和密码'
    }
  } catch (e) {
    yggLoginError.value = (e as Error).message || '网络请求失败'
  } finally {
    yggLoggingIn.value = false
  }
}

function confirmYggdrasilLogin() {
  showYggdrasilAuth.value = false
  yggLoginSuccess.value = false
  yggLoginAccountName.value = ''
  yggLoginForm.password = ''  // 清空密码, 避免明文残留
}

async function refreshYggdrasilAccount(account: any) {
  if (account.account_type !== 'yggdrasil' || !account.server_url) return
  const ok = await accountStore.refreshYggdrasilAccount(account.server_url, account.uuid)
  if (!ok) {
    if (
      await askConfirm({
        title: '重新登录皮肤站账号',
        message: '刷新令牌失败，授权可能已过期。重新登录需要再填一次皮肤站地址。',
        confirmText: '重新登录'
      })
    ) {
      openYggdrasilAuth({
        server_url: account.server_url,
        username: account.username || account.name
      })
    }
  }
}

// ===== LittleSkin OAuth 登录 =====

const showLittleSkinAuth = ref(false)
const lsAuthPhase = ref<'starting' | 'waiting_auto' | 'manual_required' | 'choose_profile' | 'success' | 'error'>('starting')
const lsAuthUrl = ref('')
const lsIsAutoAvailable = ref(false)
const lsAuthError = ref('')
const lsAuthAccount = ref<api.YggdrasilAccountInfo | null>(null)
const lsManualCode = ref('')
// 多角色选择
const lsProfiles = ref<api.LittleskinProfileOption[]>([])
const lsSelectedProfile = ref('')
const lsProfileSubmitting = ref(false)
const lsProfileError = ref('')
let lsPollTimer: number | null = null
let lsPollTimeout: number | null = null

/** 统一处理登录结果: 需要选择角色时进入选择阶段 */
async function handleLittleSkinResult(result: api.LittleskinPollResponse) {
  if (!result.done) return

  if (result.profiles && result.profiles.length > 0) {
    lsProfiles.value = result.profiles
    lsSelectedProfile.value = result.profiles[0].id
    lsProfileError.value = ''
    lsAuthPhase.value = 'choose_profile'
    return
  }

  if (result.account) {
    lsAuthAccount.value = result.account
    lsAuthPhase.value = 'success'
    try { await accountStore.loadAccounts() } catch (_) {}
  } else {
    lsAuthError.value = result.error || '登录失败'
    lsAuthPhase.value = 'error'
  }
}

/** 提交所选角色完成登录 */
async function confirmLittleSkinProfile() {
  if (!lsSelectedProfile.value || lsProfileSubmitting.value) return
  lsProfileSubmitting.value = true
  lsProfileError.value = ''
  try {
    const result = await api.littleskinSelectProfile(lsSelectedProfile.value)
    if (result.done && result.account) {
      lsAuthAccount.value = result.account
      lsAuthPhase.value = 'success'
      try { await accountStore.loadAccounts() } catch (_) {}
    } else {
      lsProfileError.value = result.error || '登录失败'
    }
  } catch (e) {
    lsProfileError.value = (e as Error).message || '登录失败'
  } finally {
    lsProfileSubmitting.value = false
  }
}

async function startLittleskinOAuth() {
  showLittleSkinAuth.value = true
  resetLittleSkinState()

  try {
    const result = await api.littleskinStartAuth()

    lsAuthUrl.value = result.url
    lsIsAutoAvailable.value = result.auto_available

    if (result.auto_available) {
      // 自动模式
      lsAuthPhase.value = 'waiting_auto'

      // 使用 Tauri shell API 在系统浏览器中打开授权 URL
      openUrlInBrowser(result.url)

      // 开始轮询
      startLittleSkinPoll()
    } else {
      // 手动模式
      lsAuthPhase.value = 'manual_required'
      lsAuthError.value = result.auto_error || '端口 80 被占用'
    }
  } catch (e) {
    lsAuthPhase.value = 'error'
    lsAuthError.value = (e as Error).message || '启动认证失败'
  }
}

function startLittleSkinPoll() {
  stopLittleSkinPoll()
  lsPollTimer = window.setInterval(async () => {
    try {
      const result = await api.littleskinCompleteAuto()

      if (result.done) {
        stopLittleSkinPoll()
        await handleLittleSkinResult(result)
      }
      // result.done === false 时继续等待
    } catch (e) {
      stopLittleSkinPoll()
      lsAuthError.value = (e as Error).message || '轮询失败'
      lsAuthPhase.value = 'error'
    }
  }, 2000)

  // 120 秒超时
  lsPollTimeout = window.setTimeout(() => {
    if (lsPollTimer) {
      stopLittleSkinPoll()
      lsAuthPhase.value = 'error'
      lsAuthError.value = '授权超时 (120s)，请重新尝试'
    }
  }, 120000)
}

function stopLittleSkinPoll() {
  if (lsPollTimer !== null) {
    clearInterval(lsPollTimer)
    lsPollTimer = null
  }
  if (lsPollTimeout !== null) {
    clearTimeout(lsPollTimeout)
    lsPollTimeout = null
  }
}

function openUrlInBrowser(url: string) {
  // 需要浏览器的流程统一走启动器内置浏览器 (独立窗口), 失败时自动回退系统浏览器
  void openInternalBrowser(url).catch(() => {
    const w = window.open(url, '_blank')
    if (!w || w.closed) {
      alert('无法自动打开浏览器，请手动复制以下地址到浏览器中访问:\n\n' + url)
    }
  })
}

function openLittleSkinAuthUrl() {
  if (lsAuthUrl.value) {
    openUrlInBrowser(lsAuthUrl.value)
  }
}

async function submitLittleSkinManual() {
  const code = lsManualCode.value.trim()
  if (!code) return

  lsAuthPhase.value = 'starting'
  lsAuthError.value = ''

  try {
    const result = await api.littleskinManualLogin(code)
    await handleLittleSkinResult(result)
  } catch (e) {
    lsAuthError.value = (e as Error).message || '登录失败'
    lsAuthPhase.value = 'error'
  }
}

function resetLittleSkinState() {
  lsAuthPhase.value = 'starting'
  lsAuthError.value = ''
  lsAuthAccount.value = null
  lsManualCode.value = ''
  lsProfiles.value = []
  lsSelectedProfile.value = ''
  lsProfileSubmitting.value = false
  lsProfileError.value = ''
}

function confirmLittleSkinLogin() {
  showLittleSkinAuth.value = false
  resetLittleSkinState()
}

function cancelLittleSkinAuth() {
  stopLittleSkinPoll()
  api.littleskinCancelAuth().catch(() => {})
  showLittleSkinAuth.value = false
  resetLittleSkinState()
}

function retryLittleSkinAuth() {
  resetLittleSkinState()
  startLittleskinOAuth()
}

// --- 方案1：浏览器 WebView 登录 ---
async function startBrowserLogin() {
  try {
    msLoggingIn.value = true
    msLoginPhase.value = 'browser_waiting'

    const result = await api.msaBrowserLogin()

    if (result.success && result.account) {
      msLoginAccount.value = result.account
      msLoginPhase.value = 'success'
      // 后端已保存账号, 立即刷新列表, 避免需要重启启动器才能看到新账号
      try { await accountStore.loadAccounts() } catch (e) { console.error('刷新账号列表失败:', e) }
    } else {
      msLoginError.value = result.error || '登录失败'
      msLoginPhase.value = 'error'
    }
  } catch (e) {
    msLoginError.value = (e as Error).message || '网络请求失败'
    msLoginPhase.value = 'error'
  } finally {
    msLoggingIn.value = false
  }
}

// --- 方案2：设备码验证码登录 ---
async function startDeviceCodeLogin() {
  try {
    msLoggingIn.value = true

    // 阶段一：获取验证码
    const codeInfo = await api.msaDeviceLoginStart()
    msDeviceCode.value = codeInfo
    msDeviceExpiresIn.value = codeInfo.expires_in
    msLoginPhase.value = 'device_waiting'

    // 启动倒计时
    startDeviceCountdown()

    // 启动轮询
    startDevicePoll(codeInfo.interval)
  } catch (e) {
    msLoginError.value = (e as Error).message || '获取验证码失败'
    msLoginPhase.value = 'error'
  } finally {
    msLoggingIn.value = false
  }
}

function startDeviceCountdown() {
  stopDeviceCountdown()
  msDeviceCountdownTimer = window.setInterval(() => {
    if (msDeviceExpiresIn.value > 0) {
      msDeviceExpiresIn.value--
    } else {
      stopDeviceCountdown()
      // 仅停止倒计时显示，不中断正在进行的轮询
      // 后端会自行处理设备码超时，如果令牌交换正在进行中则不会被中断
    }
  }, 1000)
}

function stopDeviceCountdown() {
  if (msDeviceCountdownTimer !== null) {
    clearInterval(msDeviceCountdownTimer)
    msDeviceCountdownTimer = null
  }
}

function startDevicePoll(intervalSec: number) {
  stopDevicePoll()
  msDevicePollRetryCount = 0

  async function pollTick() {
    try {
      const result = await api.msaDeviceLoginPoll()

      if (result.done) {
        stopDevicePoll()
        stopDeviceCountdown()

        if (result.account) {
          msLoginAccount.value = result.account
          msLoginPhase.value = 'success'
          // 登录成功后立即刷新账号列表, 无需重启启动器
          try { await accountStore.loadAccounts() } catch (e) { console.error('刷新账号列表失败:', e) }
        } else {
          msLoginError.value = result.error || '授权失败'
          msLoginPhase.value = 'error'
        }
      } else {
        // 检查是否已进入令牌交换阶段（后端可能已检测到用户授权但仍在交换令牌）
        // 继续轮询，使用后端返回的间隔或默认间隔
        msDevicePollRetryCount = 0 // 正常轮询重置重试计数
        // UI-06 修复: 旧代码两分支均返回 intervalSec, 后端无法调整轮询间隔
        // 改为优先使用后端返回的 result.interval, 无值时回退到 intervalSec
        const nextInterval = (typeof result.interval === 'number' && result.interval > 0)
          ? result.interval
          : intervalSec
        msDevicePollTimer = window.setTimeout(pollTick, nextInterval * 1000) as unknown as number
      }
    } catch (e) {
      // 出错时累计重试次数，超过上限则显示错误
      msDevicePollRetryCount++
      if (msDevicePollRetryCount >= MS_DEVICE_POLL_MAX_RETRIES) {
        stopDevicePoll()
        stopDeviceCountdown()
        msLoginError.value = `轮询失败（已重试 ${MS_DEVICE_POLL_MAX_RETRIES} 次）：${(e as Error).message || '网络请求失败'}`
        msLoginPhase.value = 'error'
      } else {
        msDevicePollTimer = window.setTimeout(pollTick, 5000) as unknown as number
      }
    }
  }

  // 初始延迟后开始轮询
  msDevicePollTimer = window.setTimeout(pollTick, intervalSec * 1000) as unknown as number
}

function stopDevicePoll() {
  if (msDevicePollTimer !== null) {
    clearTimeout(msDevicePollTimer)
    msDevicePollTimer = null
  }
}

// ===== 3D 皮肤预览 =====

// 本地内置 Steve 皮肤 (最终兜底, 保证离线/网络故障时仍可预览)
const LOCAL_STEVE_SKIN = '/skins/steve.png'

// 根据账号解析皮肤候选 URL 列表 (按优先级排序)
// 注意: 必须使用支持 CORS 的服务, 否则浏览器 WebGL 加载跨域纹理会被拒绝
// - textures.minecraft.net: Mojang 官方纹理服务器, 支持 CORS (account.skin_url 即此域名)
// - minotar.net: 老牌 Minecraft 头像服务, 支持 CORS
// - crafatar.com: 已宕机 (521), 暂不使用
// - mc-heads.net: 不支持 CORS, 已弃用
function resolveSkinUrls(account: any): string[] {
  const urls: string[] = []
  // 1. 优先使用账号已有的 skin_url (微软账号登录时已从 Mojang 获取)
  if (account?.skin_url && typeof account.skin_url === 'string') {
    urls.push(account.skin_url)
  }
  // 2. 通过 minotar.net 按用户名查找 (支持 CORS, 找不到会返回默认 Steve 皮肤)
  if (account?.username) {
    urls.push(`https://minotar.net/skin/${encodeURIComponent(account.username)}`)
  }
  // 3. 通过 minotar.net 按 UUID 查找 (作为用户名的备用)
  if (account?.uuid) {
    urls.push(`https://minotar.net/skin/${account.uuid}`)
  }
  return urls
}

// 解析披风 URL
function resolveCapeUrl(account: any): string | null {
  if (account?.cape_url && typeof account.cape_url === 'string') {
    return account.cape_url
  }
  // 通过 minotar.net 按用户名查找披风 (无披风则返回 404, loadCape 会静默失败)
  if (account?.username) {
    return `https://minotar.net/cape/${encodeURIComponent(account.username)}`
  }
  return null
}

async function openSkinPreview(account: any) {
  previewAccount.value = account
  showSkinPreview.value = true
  skinLoading.value = true
  skinError.value = ''
  currentAnimation.value = 'walking'
  showCape.value = true
  // 皮肤站账号可能没有缓存皮肤地址 (旧版本登录的账号), 打开预览时补拉一次
  if (account?.account_type === 'yggdrasil' && account.server_url && !account.skin_url) {
    try {
      const info = await api.yggdrasilFetchSkin(account.server_url, account.uuid)
      account.skin_url = info.skin_url || undefined
      account.cape_url = info.cape_url || undefined
    } catch (e) {
      console.warn('补拉皮肤站皮肤失败:', e)
    }
    // 用户在等待期间关闭了预览或切换了账号
    if (!showSkinPreview.value || previewAccount.value?.uuid !== account.uuid) return
  }
  // 等待 canvas 渲染后初始化 skinview3d
  nextTick(() => initSkinViewer())
}

function closeSkinPreview() {
  disposeSkinViewer()
  showSkinPreview.value = false
  previewAccount.value = null
  skinLoading.value = false
  skinError.value = ''
}

// ===== 皮肤导入 =====
function triggerImportSkin() {
  if (!skinFileInputRef.value) return
  skinFileInputRef.value.value = ''
  skinFileInputRef.value.click()
}

async function onSkinFileSelected(e: Event) {
  const input = e.target as HTMLInputElement
  if (!input.files || input.files.length === 0) return
  const file = input.files[0]

  // 校验类型
  if (!file.type.startsWith('image/') && !file.name.toLowerCase().endsWith('.png')) {
    alert('请选择 PNG 格式的皮肤文件')
    return
  }

  try {
    const dataUrl = await readFileAsDataURL(file)

    // 校验尺寸: 标准 Minecraft 皮肤应为 64x64 (新版) 或 64x32 (旧版)
    const dim = await getImageDimensions(dataUrl)
    if (!((dim.width === 64 && dim.height === 64) || (dim.width === 64 && dim.height === 32))) {
      const ok = await askConfirm({
        title: '使用非标准尺寸皮肤',
        message: `当前图片是 ${dim.width}×${dim.height}，标准尺寸为 64×64 或 64×32。继续导入可能出现显示异常。`,
        confirmText: '仍然导入'
      })
      if (!ok) return
    }

    // 应用导入的皮肤到 3D 预览并持久化存储
    if (skinViewerInstance && previewAccount.value?.uuid) {
      try {
        await skinViewerInstance.loadSkin(dataUrl)
        customSkinDataMap[previewAccount.value.uuid] = dataUrl
        // 更新头像 (内含 persistCustomSkins)
        updateAccountAvatar(previewAccount.value.uuid, dataUrl)
      } catch (err) {
        console.error('应用导入皮肤失败:', err)
        alert('皮肤文件解析失败，请确认是有效的 PNG 皮肤')
      }
    }
  } catch (err) {
    console.error('读取皮肤文件失败:', err)
    alert('读取文件失败: ' + (err as Error).message)
  }
}

function readFileAsDataURL(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(reader.result as string)
    reader.onerror = () => reject(new Error('FileReader 失败'))
    reader.readAsDataURL(file)
  })
}

function getImageDimensions(dataUrl: string): Promise<{ width: number; height: number }> {
  return new Promise((resolve, reject) => {
    const img = new Image()
    img.onload = () => resolve({ width: img.naturalWidth, height: img.naturalHeight })
    img.onerror = () => reject(new Error('图片解析失败'))
    img.src = dataUrl
  })
}

// 从皮肤纹理中提取头部面区域 (8x8 -> 缩放至64x64)
async function extractSkinHead(skinDataUrl: string): Promise<string> {
  const img = new Image()
  await new Promise<void>((resolve, reject) => {
    img.onload = () => resolve()
    img.onerror = () => reject(new Error('图片加载失败'))
    img.src = skinDataUrl
  })

  const nw = img.naturalWidth || 64
  const nh = img.naturalHeight || 64

  const tmp = document.createElement('canvas')
  tmp.width = nw
  tmp.height = nh
  const tctx = tmp.getContext('2d')
  if (!tctx) throw new Error('无法创建临时 canvas')
  tctx.drawImage(img, 0, 0)

  // 检测 (8,8) 是否有非透明像素 → 标准布局
  let isStandard = false
  try {
    const cp = tctx.getImageData(8, 8, 8, 8).data
    // 只检查第1行和第8行, 更快
    for (let i = 0; i < 8; i++) {
      if (cp[i * 4 + 3] > 0) { isStandard = true; break }
    }
  } catch (e) {
    console.warn('[extractSkinHead] getImageData(8,8) 失败, 视为内置布局:', e)
  }

  const hx = isStandard ? 8 : 0
  const hy = isStandard ? 8 : 0
  const htx = isStandard ? 40 : 8
  const hty = isStandard ? 8 : 0

  // 缩放 8×8 → 64×64
  const canvas = document.createElement('canvas')
  canvas.width = 64
  canvas.height = 64
  const ctx = canvas.getContext('2d')
  if (!ctx) throw new Error('无法创建输出 canvas')
  ctx.imageSmoothingEnabled = false

  // 头部 base
  ctx.drawImage(img, hx, hy, 8, 8, 0, 0, 64, 64)

  // 帽子层: 只叠加非透明像素
  const hatData = tctx.getImageData(htx, hty, 8, 8).data
  for (let y = 0; y < 8; y++) {
    for (let x = 0; x < 8; x++) {
      const i = (y * 8 + x) * 4
      if (hatData[i + 3] > 0) {
        ctx.fillStyle = `rgb(${hatData[i]},${hatData[i+1]},${hatData[i+2]})`
        ctx.fillRect(x * 8, y * 8, 8, 8)
      }
    }
  }

  return canvas.toDataURL('image/png')
}

// 更新账号卡片头像: 从皮肤纹理提取头部并设置到 account.avatarUrl
async function updateAccountAvatar(uuid: string, skinDataUrl: string) {
  try {
    const headDataUrl = await extractSkinHead(skinDataUrl)
    const target = accountStore.accounts.find(a => a.uuid === uuid)
    if (target) {
      target.avatarUrl = headDataUrl
    }
    // 保存到持久化头像映射并写入 localStorage
    customSkinHeadMap[uuid] = headDataUrl
    persistCustomSkins()
  } catch (err) {
    console.warn('提取头像失败:', err)
  }
}

async function resetToDefaultSkin() {
  if (!skinViewerInstance || !previewAccount.value) return
  const uuid = previewAccount.value.uuid
  // 从映射表中删除自定义皮肤
  if (uuid) {
    delete customSkinDataMap[uuid]
    delete customSkinHeadMap[uuid]
  }
  // 重置头像: 清除自定义头像, 触发首字母回退
  if (uuid) {
    const target = accountStore.accounts.find(a => a.uuid === uuid)
    if (target) {
      target.avatarUrl = undefined
    }
  }
  // 写入 localStorage
  persistCustomSkins()
  // 重新从原始源加载
  const skinCandidates = resolveSkinUrls(previewAccount.value)
  let loaded = false
  for (const url of skinCandidates) {
    try {
      await skinViewerInstance.loadSkin(url)
      loaded = true
      break
    } catch (err) {
      console.warn(`还原皮肤源失败 ${url}:`, err)
    }
  }
  if (!loaded) {
    try {
      await skinViewerInstance.loadSkin(LOCAL_STEVE_SKIN)
      loaded = true
    } catch (err) {
      console.error('还原本地 Steve 失败:', err)
    }
  }
}

// ===== 账号头像自定义 (上传图片 / 在皮肤上划选) =====
const showAvatarDialog = ref(false)
const avatarMode = ref<'upload' | 'skin'>('upload')
const avatarPendingDataUrl = ref('')
const avatarNotice = ref('')
const avatarFileInputRef = ref<HTMLInputElement | null>(null)
const avatarSkinCanvasRef = ref<HTMLCanvasElement | null>(null)
const avatarSkinAvailable = ref(false)
const AVATAR_OUTPUT_SIZE = 128
const AVATAR_STAGE_SCALE = 4

// 选区坐标以皮肤纹理原始像素为准
const avatarSelection = reactive({ x: 8, y: 8, w: 8, h: 8 })
let avatarSkinSource: HTMLCanvasElement | null = null
let avatarSelecting = false
let avatarSelectStart = { x: 0, y: 0 }
let avatarNoticeTimer: ReturnType<typeof setTimeout> | null = null

function showAvatarNotice(message: string) {
  avatarNotice.value = message
  if (avatarNoticeTimer) clearTimeout(avatarNoticeTimer)
  avatarNoticeTimer = setTimeout(() => {
    avatarNotice.value = ''
    avatarNoticeTimer = null
  }, 2600)
}

function loadImageElement(src: string, crossOrigin = false): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image()
    if (crossOrigin) img.crossOrigin = 'anonymous'
    img.onload = () => resolve(img)
    img.onerror = () => reject(new Error('图片加载失败'))
    img.src = src
  })
}

function toSkinCanvas(source: HTMLCanvasElement | HTMLImageElement): HTMLCanvasElement {
  const width = source instanceof HTMLCanvasElement ? source.width : source.naturalWidth
  const height = source instanceof HTMLCanvasElement ? source.height : source.naturalHeight
  const canvas = document.createElement('canvas')
  canvas.width = width || 64
  canvas.height = height || 64
  const ctx = canvas.getContext('2d')
  if (ctx) {
    ctx.imageSmoothingEnabled = false
    ctx.drawImage(source, 0, 0)
  }
  return canvas
}

/** 取当前 3D 预览的皮肤纹理; 不可用时回退到账号皮肤地址 / 本地 Steve */
async function prepareAvatarSkinTexture() {
  const viewerSkin = (skinViewerInstance as any)?.skinCanvas as HTMLCanvasElement | undefined
  if (viewerSkin && viewerSkin.width > 0 && viewerSkin.height > 0) {
    avatarSkinSource = toSkinCanvas(viewerSkin)
    avatarSkinAvailable.value = true
    return
  }

  const candidates = [
    ...(previewAccount.value ? resolveSkinUrls(previewAccount.value) : []),
    LOCAL_STEVE_SKIN
  ]
  for (const url of candidates) {
    try {
      const img = await loadImageElement(url, true)
      avatarSkinSource = toSkinCanvas(img)
      avatarSkinAvailable.value = true
      return
    } catch {
      // 尝试下一个候选皮肤地址
    }
  }

  avatarSkinSource = null
  avatarSkinAvailable.value = false
}

async function openAvatarDialog() {
  const account = previewAccount.value
  if (!account?.uuid) return

  // 先复制当前 3D 预览的皮肤纹理, 再关闭预览, 避免预览窗口停留在后台遮挡设置
  await prepareAvatarSkinTexture()
  disposeSkinViewer()
  showSkinPreview.value = false

  avatarPendingDataUrl.value = account.avatarUrl || ''
  avatarNotice.value = ''
  avatarMode.value = 'upload'
  showAvatarDialog.value = true
}

function closeAvatarDialog() {
  showAvatarDialog.value = false
  avatarSkinSource = null
  if (avatarNoticeTimer) {
    clearTimeout(avatarNoticeTimer)
    avatarNoticeTimer = null
  }
  avatarNotice.value = ''
}

async function switchAvatarMode(mode: 'upload' | 'skin') {
  avatarMode.value = mode
  if (mode !== 'skin') return
  await nextTick()
  if (!avatarSkinSource) await prepareAvatarSkinTexture()
  drawAvatarSkinStage()
}

function drawAvatarStageBackground(ctx: CanvasRenderingContext2D, width: number, height: number) {
  const cell = 16
  for (let y = 0; y < height; y += cell) {
    for (let x = 0; x < width; x += cell) {
      ctx.fillStyle = ((x / cell + y / cell) % 2 === 0) ? '#e5e7eb' : '#f8fafc'
      ctx.fillRect(x, y, cell, cell)
    }
  }
}

function drawAvatarSkinStage() {
  const canvas = avatarSkinCanvasRef.value
  const source = avatarSkinSource
  if (!canvas || !source) return

  const displayWidth = source.width * AVATAR_STAGE_SCALE
  const displayHeight = source.height * AVATAR_STAGE_SCALE
  if (canvas.width !== displayWidth) canvas.width = displayWidth
  if (canvas.height !== displayHeight) canvas.height = displayHeight

  const ctx = canvas.getContext('2d')
  if (!ctx) return

  ctx.clearRect(0, 0, canvas.width, canvas.height)
  drawAvatarStageBackground(ctx, canvas.width, canvas.height)
  ctx.imageSmoothingEnabled = false
  ctx.drawImage(source, 0, 0, canvas.width, canvas.height)

  const sx = avatarSelection.x * AVATAR_STAGE_SCALE
  const sy = avatarSelection.y * AVATAR_STAGE_SCALE
  const sw = avatarSelection.w * AVATAR_STAGE_SCALE
  const sh = avatarSelection.h * AVATAR_STAGE_SCALE

  ctx.fillStyle = 'rgba(59, 130, 246, 0.22)'
  ctx.fillRect(sx, sy, sw, sh)
  ctx.strokeStyle = '#3b82f6'
  ctx.lineWidth = 2
  ctx.strokeRect(sx + 1, sy + 1, Math.max(sw - 2, 1), Math.max(sh - 2, 1))
}

function avatarCanvasPoint(event: MouseEvent): { x: number; y: number } | null {
  const canvas = avatarSkinCanvasRef.value
  const source = avatarSkinSource
  if (!canvas || !source) return null

  const rect = canvas.getBoundingClientRect()
  if (rect.width <= 0 || rect.height <= 0) return null
  const scaleX = source.width / rect.width
  const scaleY = source.height / rect.height
  const x = Math.floor((event.clientX - rect.left) * scaleX)
  const y = Math.floor((event.clientY - rect.top) * scaleY)
  return {
    x: Math.min(Math.max(x, 0), source.width - 1),
    y: Math.min(Math.max(y, 0), source.height - 1)
  }
}

function onAvatarSelectionDown(event: MouseEvent) {
  if (!avatarSkinSource) return
  event.preventDefault()
  const point = avatarCanvasPoint(event)
  if (!point) return
  avatarSelecting = true
  avatarSelectStart = point
  avatarSelection.x = point.x
  avatarSelection.y = point.y
  avatarSelection.w = 1
  avatarSelection.h = 1
  drawAvatarSkinStage()
}

function onAvatarSelectionMove(event: MouseEvent) {
  if (!avatarSelecting || !avatarSkinSource) return
  const point = avatarCanvasPoint(event)
  if (!point) return
  const x = Math.min(point.x, avatarSelectStart.x)
  const y = Math.min(point.y, avatarSelectStart.y)
  avatarSelection.x = x
  avatarSelection.y = y
  avatarSelection.w = Math.abs(point.x - avatarSelectStart.x) + 1
  avatarSelection.h = Math.abs(point.y - avatarSelectStart.y) + 1
  drawAvatarSkinStage()
}

function onAvatarSelectionUp() {
  if (!avatarSelecting) return
  avatarSelecting = false
  updateAvatarFromSelection()
}

/** 把选区居中裁剪成正方形后输出头像 */
function cropSelectionToAvatar(): string | null {
  const source = avatarSkinSource
  if (!source) return null
  const { x, y, w, h } = avatarSelection
  if (w <= 0 || h <= 0) return null

  const side = Math.min(w, h)
  const sx = x + (w - side) / 2
  const sy = y + (h - side) / 2

  const canvas = document.createElement('canvas')
  canvas.width = AVATAR_OUTPUT_SIZE
  canvas.height = AVATAR_OUTPUT_SIZE
  const ctx = canvas.getContext('2d')
  if (!ctx) return null
  ctx.imageSmoothingEnabled = false
  ctx.drawImage(source, sx, sy, side, side, 0, 0, AVATAR_OUTPUT_SIZE, AVATAR_OUTPUT_SIZE)
  return canvas.toDataURL('image/png')
}

function updateAvatarFromSelection() {
  const dataUrl = cropSelectionToAvatar()
  if (dataUrl) avatarPendingDataUrl.value = dataUrl
}

async function selectAvatarFaceRegion() {
  if (!avatarSkinSource) await prepareAvatarSkinTexture()
  if (!avatarSkinSource) return
  try {
    // 复用现有算法: 自动识别新旧皮肤布局并叠加帽子层
    const head = await extractSkinHead(avatarSkinSource.toDataURL())
    avatarPendingDataUrl.value = head
    avatarSelection.x = 8
    avatarSelection.y = 8
    avatarSelection.w = 8
    avatarSelection.h = 8
    drawAvatarSkinStage()
    showAvatarNotice('已选取脸部区域')
  } catch (e) {
    showAvatarNotice('无法提取脸部，请手动框选')
  }
}

function useWholeSkinAsAvatar() {
  if (!avatarSkinSource) return
  avatarSelection.x = 0
  avatarSelection.y = 0
  avatarSelection.w = avatarSkinSource.width
  avatarSelection.h = avatarSkinSource.height
  drawAvatarSkinStage()
  updateAvatarFromSelection()
}

function triggerAvatarUpload() {
  if (!avatarFileInputRef.value) return
  avatarFileInputRef.value.value = ''
  avatarFileInputRef.value.click()
}

async function onAvatarImageSelected(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  if (!file.type.startsWith('image/')) {
    showAvatarNotice('请选择图片文件')
    return
  }

  try {
    const dataUrl = await readFileAsDataURL(file)
    const img = await loadImageElement(dataUrl)
    const side = Math.min(img.naturalWidth || 1, img.naturalHeight || 1)
    const sx = (img.naturalWidth - side) / 2
    const sy = (img.naturalHeight - side) / 2

    const canvas = document.createElement('canvas')
    canvas.width = AVATAR_OUTPUT_SIZE
    canvas.height = AVATAR_OUTPUT_SIZE
    const ctx = canvas.getContext('2d')
    if (!ctx) throw new Error('无法创建画布')
    ctx.imageSmoothingEnabled = true
    ctx.imageSmoothingQuality = 'high'
    ctx.drawImage(img, sx, sy, side, side, 0, 0, AVATAR_OUTPUT_SIZE, AVATAR_OUTPUT_SIZE)

    avatarPendingDataUrl.value = canvas.toDataURL('image/png')
    showAvatarNotice('图片已裁剪为正方形，可继续调整或保存')
  } catch (e) {
    console.error('读取头像图片失败:', e)
    showAvatarNotice('图片读取失败，请换一张试试')
  }
}

function applyAvatar() {
  const uuid = previewAccount.value?.uuid
  if (!uuid || !avatarPendingDataUrl.value) return

  customSkinHeadMap[uuid] = avatarPendingDataUrl.value
  const target = accountStore.accounts.find(a => a.uuid === uuid)
  if (target) {
    target.avatarUrl = avatarPendingDataUrl.value
  }
  persistCustomSkins()
  closeAvatarDialog()
}

async function clearAvatar() {
  const uuid = previewAccount.value?.uuid
  if (!uuid) return

  if (!avatarSkinSource) await prepareAvatarSkinTexture()

  if (avatarSkinSource) {
    try {
      const head = await extractSkinHead(avatarSkinSource.toDataURL())
      customSkinHeadMap[uuid] = head
      const target = accountStore.accounts.find(a => a.uuid === uuid)
      if (target) target.avatarUrl = head
      persistCustomSkins()
      avatarPendingDataUrl.value = head
      showAvatarNotice('已恢复为皮肤头部头像')
      return
    } catch (e) {
      console.warn('恢复皮肤头部头像失败:', e)
    }
  }

  delete customSkinHeadMap[uuid]
  const target = accountStore.accounts.find(a => a.uuid === uuid)
  if (target) {
    target.avatarUrl = undefined
  }
  persistCustomSkins()
  avatarPendingDataUrl.value = ''
  showAvatarNotice('已恢复默认头像')
}

// ===== 皮肤编辑器 =====
function openSkinEditor() {
  showSkinEditor.value = true
  // 初始化编辑器: 从当前 3D 预览的皮肤纹理开始 (若无则用本地 Steve)
  nextTick(() => initSkinEditor())
}

function closeSkinEditor() {
  showSkinEditor.value = false
}

async function initSkinEditor() {
  const canvas = editorCanvasRef.value
  if (!canvas) return
  editorCtx = canvas.getContext('2d')
  if (!editorCtx) return

  // 启用最近邻插值, 像素显示清晰
  editorCtx.imageSmoothingEnabled = false

  // 加载初始皮肤到 editorPixels
  // 优先从当前 3D 预览实例中提取纹理, 否则从候选源加载, 最终回退到本地 Steve
  let loaded = false

  if (skinViewerInstance) {
    try {
      // skinview3d 暴露 skinCanvas (HTMLCanvasElement), 是 64x64 皮肤纹理画布
      const srcCanvas = skinViewerInstance.skinCanvas
      if (srcCanvas && srcCanvas.width > 0 && srcCanvas.height > 0) {
        const tmp = document.createElement('canvas')
        tmp.width = 64
        tmp.height = 64
        const tmpCtx = tmp.getContext('2d')
        if (tmpCtx) {
          tmpCtx.imageSmoothingEnabled = false
          tmpCtx.drawImage(srcCanvas, 0, 0, 64, 64)
          const imgData = tmpCtx.getImageData(0, 0, 64, 64)
          editorPixels = new Uint8ClampedArray(imgData.data)
          loaded = true
        }
      }
    } catch (err) {
      console.warn('从 3D 预览提取纹理失败，改为外部加载:', err)
    }
  }

  if (!loaded) {
    // 尝试从外部源加载
    const candidates = previewAccount.value ? resolveSkinUrls(previewAccount.value) : []
    candidates.push(LOCAL_STEVE_SKIN)
    for (const url of candidates) {
      try {
        await loadEditorPixelsFromUrl(url)
        loaded = true
        break
      } catch (err) {
        console.warn(`编辑器加载皮肤源失败 ${url}:`, err)
      }
    }
  }

  if (!loaded) {
    // 全部失败, 初始化为透明
    editorPixels = new Uint8ClampedArray(64 * 64 * 4)
  }

  renderEditorCanvas()
}

function loadEditorPixelsFromUrl(url: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const img = new Image()
    img.crossOrigin = 'anonymous'
    img.onload = () => {
      const tmp = document.createElement('canvas')
      tmp.width = 64
      tmp.height = 64
      const tmpCtx = tmp.getContext('2d')
      if (!tmpCtx) {
        reject(new Error('无法创建 canvas 上下文'))
        return
      }
      tmpCtx.imageSmoothingEnabled = false
      tmpCtx.drawImage(img, 0, 0, 64, 64)
      try {
        const imgData = tmpCtx.getImageData(0, 0, 64, 64)
        editorPixels = new Uint8ClampedArray(imgData.data)
        resolve()
      } catch (err) {
        reject(err as Error)
      }
    }
    img.onerror = () => reject(new Error('图片加载失败'))
    img.src = url
  })
}

function renderEditorCanvas() {
  if (!editorCtx) return
  // 清空
  editorCtx.clearRect(0, 0, 512, 512)
  // 绘制透明棋盘背景
  drawCheckerboard(editorCtx, 0, 0, 512, 512)
  // 绘制像素 (每像素 8x8)
  // 使用 createImageData 避免 TS 类型问题 (Uint8ClampedArray<ArrayBufferLike> 不兼容 ImageData 构造)
  const imgData = editorCtx.createImageData(64, 64)
  imgData.data.set(editorPixels)
  // 用临时 canvas 放大绘制
  const tmp = document.createElement('canvas')
  tmp.width = 64
  tmp.height = 64
  const tmpCtx = tmp.getContext('2d')
  if (!tmpCtx) return
  tmpCtx.putImageData(imgData, 0, 0)
  editorCtx.imageSmoothingEnabled = false
  editorCtx.drawImage(tmp, 0, 0, 64, 64, 0, 0, 512, 512)
  // 绘制网格线
  editorCtx.strokeStyle = 'rgba(0, 0, 0, 0.15)'
  editorCtx.lineWidth = 1
  for (let i = 0; i <= 64; i += 8) {
    editorCtx.beginPath()
    editorCtx.moveTo(i * 8, 0)
    editorCtx.lineTo(i * 8, 512)
    editorCtx.stroke()
    editorCtx.beginPath()
    editorCtx.moveTo(0, i * 8)
    editorCtx.lineTo(512, i * 8)
    editorCtx.stroke()
  }
}

function drawCheckerboard(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number) {
  const cellSize = 16
  for (let i = 0; i < w; i += cellSize) {
    for (let j = 0; j < h; j += cellSize) {
      const isLight = ((i / cellSize) + (j / cellSize)) % 2 === 0
      ctx.fillStyle = isLight ? '#e5e7eb' : '#9ca3af'
      ctx.fillRect(x + i, y + j, cellSize, cellSize)
    }
  }
}

function getEditorPixelPos(e: MouseEvent): { x: number; y: number } | null {
  const canvas = editorCanvasRef.value
  if (!canvas) return null
  const rect = canvas.getBoundingClientRect()
  const scaleX = canvas.width / rect.width
  const scaleY = canvas.height / rect.height
  const px = Math.floor((e.clientX - rect.left) * scaleX / 8)
  const py = Math.floor((e.clientY - rect.top) * scaleY / 8)
  if (px < 0 || px >= 64 || py < 0 || py >= 64) return null
  return { x: px, y: py }
}

function onEditorMouseDown(e: MouseEvent) {
  isDrawing = true
  drawAt(e)
}

function onEditorMouseMove(e: MouseEvent) {
  if (isDrawing) drawAt(e)
}

function onEditorMouseUp() {
  isDrawing = false
}

function drawAt(e: MouseEvent) {
  const pos = getEditorPixelPos(e)
  if (!pos) return
  const { x, y } = pos
  const size = brushSize.value
  const half = Math.floor(size / 2)

  if (editorTool.value === 'eraser') {
    // 橡皮: 设为透明
    for (let dy = -half; dy <= half; dy++) {
      for (let dx = -half; dx <= half; dx++) {
        const tx = x + dx
        const ty = y + dy
        if (tx >= 0 && tx < 64 && ty >= 0 && ty < 64) {
          const idx = (ty * 64 + tx) * 4
          editorPixels[idx + 3] = 0 // alpha = 0
        }
      }
    }
  } else {
    // 笔刷: 绘制当前颜色
    const rgba = hexToRgba(currentColor.value)
    for (let dy = -half; dy <= half; dy++) {
      for (let dx = -half; dx <= half; dx++) {
        const tx = x + dx
        const ty = y + dy
        if (tx >= 0 && tx < 64 && ty >= 0 && ty < 64) {
          const idx = (ty * 64 + tx) * 4
          editorPixels[idx] = rgba.r
          editorPixels[idx + 1] = rgba.g
          editorPixels[idx + 2] = rgba.b
          editorPixels[idx + 3] = 255
        }
      }
    }
  }
  renderEditorCanvas()
}

function hexToRgba(hex: string): { r: number; g: number; b: number; a: number } {
  const h = hex.replace('#', '')
  return {
    r: parseInt(h.substr(0, 2), 16),
    g: parseInt(h.substr(2, 2), 16),
    b: parseInt(h.substr(4, 2), 16),
    a: 255
  }
}

function fillAllSkin() {
  const rgba = hexToRgba(currentColor.value)
  for (let i = 0; i < 64 * 64; i++) {
    const idx = i * 4
    editorPixels[idx] = rgba.r
    editorPixels[idx + 1] = rgba.g
    editorPixels[idx + 2] = rgba.b
    editorPixels[idx + 3] = 255
  }
  renderEditorCanvas()
}

async function clearSkin() {
  if (
    !(await askConfirm({
      title: '清空当前皮肤',
      message: '皮肤编辑区会恢复为空白，此操作不可撤销。',
      confirmText: '清空皮肤',
      danger: true
    }))
  ) return
  editorPixels = new Uint8ClampedArray(64 * 64 * 4)
  renderEditorCanvas()
}

async function loadPresetSkin(preset: 'steve' | 'alex' | 'blank') {
  if (preset === 'blank') {
    editorPixels = new Uint8ClampedArray(64 * 64 * 4)
    renderEditorCanvas()
    return
  }
  // Steve / Alex 通过 minotar 加载
  try {
    const url = preset === 'steve'
      ? 'https://minotar.net/skin/Steve'
      : 'https://minotar.net/skin/Alex'
    await loadEditorPixelsFromUrl(url)
    renderEditorCanvas()
  } catch (err) {
    console.error('加载预设皮肤失败:', err)
    alert('加载预设皮肤失败: ' + (err as Error).message)
  }
}

function editorPixelsToDataUrl(): string {
  const tmp = document.createElement('canvas')
  tmp.width = 64
  tmp.height = 64
  const tmpCtx = tmp.getContext('2d')
  if (!tmpCtx) return ''
  const imgData = tmpCtx.createImageData(64, 64)
  imgData.data.set(editorPixels)
  tmpCtx.putImageData(imgData, 0, 0)
  return tmp.toDataURL('image/png')
}

async function applyEditorToPreview() {
  if (!skinViewerInstance) {
    alert('3D 预览未初始化')
    return
  }
  const dataUrl = editorPixelsToDataUrl()
  if (!dataUrl) {
    alert('编辑器内容为空')
    return
  }
  try {
    await skinViewerInstance.loadSkin(dataUrl)
    if (previewAccount.value?.uuid) {
      customSkinDataMap[previewAccount.value.uuid] = dataUrl
      // 更新头像 (内含 persistCustomSkins)
      updateAccountAvatar(previewAccount.value.uuid, dataUrl)
    }
    closeSkinEditor()
  } catch (err) {
    console.error('应用编辑皮肤到 3D 失败:', err)
    alert('应用到 3D 失败: ' + (err as Error).message)
  }
}

function exportEditorSkin() {
  const dataUrl = editorPixelsToDataUrl()
  if (!dataUrl) {
    alert('编辑器内容为空')
    return
  }
  const link = document.createElement('a')
  const username = previewAccount.value?.username || 'skin'
  link.download = `${username}_skin_${Date.now()}.png`
  link.href = dataUrl
  link.click()
}

function disposeSkinViewer() {
  if (skinViewerInstance) {
    try {
      skinViewerInstance.dispose()
    } catch (e) {
      console.warn('销毁 skinview3d 失败:', e)
    }
    skinViewerInstance = null
  }
}

async function initSkinViewer() {
  const canvas = skinCanvasRef.value
  if (!canvas || !previewAccount.value) return

  // 销毁旧实例
  disposeSkinViewer()

  const account = previewAccount.value
  const storedDataUrl = account.uuid ? customSkinDataMap[account.uuid] : undefined
  const capeUrl = showCape.value ? resolveCapeUrl(account) : null

  // 关键: 构造时不传 skin, 避免 skinview3d 内部异步加载纹理失败后冒泡为 unhandledrejection
  // 改为主动 await loadSkin, 失败时 try/catch 并依次尝试下一个候选源
  try {
    skinViewerInstance = new SkinViewer({
      canvas,
      width: 320,
      height: 400
    })

    // 设置视角与缩放
    skinViewerInstance.zoom = 0.85
    skinViewerInstance.controls.enableRotate = true
    skinViewerInstance.controls.enableZoom = true
    skinViewerInstance.controls.enablePan = true

    let skinLoaded = false

    // 1. 优先使用已保存的自定义皮肤 (从 3D 预览导入的)
    if (storedDataUrl) {
      try {
        await skinViewerInstance.loadSkin(storedDataUrl)
        skinLoaded = true
      } catch (e) {
        console.warn('自定义皮肤加载失败:', e)
      }
    }

    // 2. 离线账号: 检查离线皮肤分配
    if (!skinLoaded && account.account_type === 'offline' && account.uuid) {
      try {
        const skinInfo = await api.offlineSkinGetForUuid(account.uuid)
        if (skinInfo) {
          const skinData = await api.offlineSkinGetThumbnail(skinInfo.file_name)
          if (skinData) {
            await skinViewerInstance.loadSkin(skinData)
            skinLoaded = true
          }
        }
      } catch (e) {
        console.warn('加载离线皮肤失败:', e)
      }
    }

    // 3. 多源轮询加载 (微软/皮肤站账号)
    if (!skinLoaded) {
      const skinCandidates = resolveSkinUrls(account)
      for (const url of skinCandidates) {
        try {
          await skinViewerInstance.loadSkin(url)
          skinLoaded = true
          break
        } catch (err) {
          console.warn(`皮肤源加载失败 ${url}:`, err)
        }
      }
    }

    // 4. 最终回退: 本地 Steve
    if (!skinLoaded) {
      console.warn('所有皮肤源失败，回退到本地 Steve')
      try {
        await skinViewerInstance.loadSkin(LOCAL_STEVE_SKIN)
      } catch (localErr) {
        console.error('本地 Steve 皮肤加载失败:', localErr)
        throw new Error('皮肤纹理加载失败')
      }
    }

    // 加载披风 (404 是正常情况, 静默忽略)
    if (capeUrl) {
      try {
        await skinViewerInstance.loadCape(capeUrl)
      } catch (capeErr) {
        // 披风加载失败不阻塞皮肤预览 (404 = 该玩家无披风)
        console.debug('披风加载失败 (可能该账号无披风):', capeErr)
      }
    }

    // 默认动画
    applyAnimation(currentAnimation.value)

    skinLoading.value = false
  } catch (e) {
    console.error('初始化 skinview3d 失败:', e)
    skinError.value = e instanceof Error ? e.message : '皮肤加载失败'
    skinLoading.value = false
    disposeSkinViewer()
  }
}

function applyAnimation(anim: 'idle' | 'walking' | 'running' | 'flying' | 'none') {
  if (!skinViewerInstance) return
  switch (anim) {
    case 'idle':
      skinViewerInstance.animation = new IdleAnimation()
      break
    case 'walking':
      skinViewerInstance.animation = new WalkingAnimation()
      break
    case 'running':
      skinViewerInstance.animation = new RunningAnimation()
      break
    case 'flying':
      skinViewerInstance.animation = new FlyingAnimation()
      break
    case 'none':
      skinViewerInstance.animation = null
      break
  }
}

function setAnimation(anim: 'idle' | 'walking' | 'running' | 'flying' | 'none') {
  currentAnimation.value = anim
  applyAnimation(anim)
}

async function toggleCape() {
  showCape.value = !showCape.value
  if (!skinViewerInstance) return
  if (showCape.value) {
    const capeUrl = resolveCapeUrl(previewAccount.value)
    if (capeUrl) {
      try {
        await skinViewerInstance.loadCape(capeUrl)
      } catch (e) {
        console.warn('加载披风失败:', e)
      }
    }
  } else {
    skinViewerInstance.resetCape()
  }
}

onMounted(async () => {
  try {
    await accountStore.loadAccounts()
  } catch (e) {
    console.error('加载账号失败:', e)
  }
  // 登录有效期: 天数用于文案, 每分钟更新一次时钟让「剩余天数」保持准确
  try {
    sessionDays.value = await api.getAccountSessionDays()
  } catch (e) {
    console.warn('读取登录有效期失败:', e)
  }
  sessionTimer = window.setInterval(() => {
    sessionTick.value = Date.now()
  }, 60_000)
  // 从 localStorage 恢复自定义皮肤和头像
  restoreCustomSkins()
  // 恢复离线皮肤管理分配的账号头像 (从 skin_map.json 兜底)
  await restoreOfflineSkinAvatars().catch(e => console.warn('恢复离线头像失败:', e))
})

onUnmounted(() => {
  if (sessionTimer !== null) {
    clearInterval(sessionTimer)
    sessionTimer = null
  }
  stopDevicePoll()
  stopDeviceCountdown()
  disposeSkinViewer()
  stopLittleSkinPoll()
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

.page-header-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
  margin-left: auto;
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

/* 按钮: 一个主色, 无渐变, 无发光阴影, 悬停不位移 */
.btn-primary,
.btn-secondary,
.btn-danger {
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

.btn-danger {
  background: #dc2626;
  color: #fff;
}

.btn-danger:hover:not(:disabled) {
  background: #b91c1c;
}

.btn-primary:disabled,
.btn-secondary:disabled,
.btn-danger:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-sm {
  height: 30px;
  padding: 0 10px;
  gap: 6px;
  font-size: 12px;
}

/* ===== 统计 ===== */
.stats-row {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
  margin-bottom: 24px;
}

.stat-card {
  flex: 1 1 180px;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}

/* 统计图标只做识别, 不铺彩色 */
.stat-icon {
  width: 40px;
  height: 40px;
  border-radius: 8px;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.stat-icon i {
  font-size: 17px;
  color: inherit;
}

.stat-icon.blue,
.stat-icon.gray,
.stat-icon.purple {
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.stat-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.stat-value {
  font-family: var(--font-mono);
  font-size: 20px;
  font-weight: 600;
  line-height: 1.2;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}

.stat-label {
  font-size: 12px;
  color: var(--text-secondary);
}

/* ===== 账号卡片 ===== */
.accounts-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
  gap: 12px;
}

.account-card {
  position: relative;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 16px 56px 16px 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.account-card:hover {
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

.account-card.active {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--primary) 4%, var(--bg-primary));
}

/* 账号类型: 角标只做文字说明, 不铺彩色 */
.account-type-badge {
  position: absolute;
  top: 12px;
  right: 12px;
  padding: 2px 6px;
  border: 1px solid var(--border);
  border-radius: 4px;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 400;
  line-height: 1.4;
  pointer-events: none;
  z-index: 1;
}

.account-type-badge.badge-official,
.account-type-badge.badge-offline,
.account-type-badge.badge-third-party {
  background: var(--bg-tertiary);
  border-color: var(--border);
  color: var(--text-secondary);
}

/* 头像 / 皮肤预览是真实内容, 不加光圈和描边 */
.account-avatar {
  width: 56px;
  height: 56px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-tertiary);
  color: #fff;
  font-size: 20px;
  font-weight: 600;
  overflow: hidden;
  flex-shrink: 0;
}

.account-avatar .avatar-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  image-rendering: pixelated;
  image-rendering: -moz-crisp-edges;
  display: block;
}

.account-avatar .avatar-fallback {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 100%;
}

.account-info {
  flex: 1;
  min-width: 0;
}

.account-info h3 {
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0 0 2px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.account-info p {
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 4px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.account-info p.server-name {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  color: var(--text-muted);
  margin: 0 0 4px;
}

.account-info p.server-name i {
  font-size: 12px;
  color: inherit;
}

.active-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 6px;
  border: 1px solid var(--accent-line);
  border-radius: 4px;
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
  font-size: 11px;
  font-weight: 500;
}
.relogin-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 6px;
  border: 1px solid color-mix(in srgb, #f59e0b 45%, transparent);
  border-radius: 4px;
  background: color-mix(in srgb, #f59e0b 12%, transparent);
  color: color-mix(in srgb, #b45309 75%, var(--text-primary));
  font-size: 11px;
  font-weight: 500;
}

.account-card.needs-relogin {
  opacity: 0.72;
}

.session-badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 6px;
  border: 1px solid var(--border-subtle, rgba(0, 0, 0, 0.08));
  border-radius: 4px;
  background: var(--surface-2, rgba(0, 0, 0, 0.03));
  color: var(--text-secondary, #5b6270);
  font-size: 11px;
  font-weight: 500;
  line-height: 1.4;
  white-space: nowrap;
}

.session-badge .pi {
  font-size: 10px;
}

/* 已过期: 淡底 + 深色文字（禁止白字压在警示色上） */
.session-badge.expired {
  border-color: color-mix(in srgb, var(--danger, #dc2626) 30%, transparent);
  background: color-mix(in srgb, var(--danger, #dc2626) 10%, transparent);
  color: color-mix(in srgb, var(--danger, #dc2626) 85%, #000);
}

.account-actions {
  display: flex;
  gap: 4px;
  flex-shrink: 0;
}

.action-btn {
  width: 30px;
  height: 30px;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.action-btn i {
  font-size: 14px;
}

.action-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.action-btn.danger:hover {
  background: color-mix(in srgb, var(--danger) 12%, transparent);
  color: var(--danger);
}

.empty-state {
  grid-column: 1 / -1;
  text-align: center;
  padding: 64px 24px;
  border: 1px dashed var(--border);
  border-radius: var(--card-radius);
}

.empty-icon {
  width: 40px;
  height: 40px;
  margin: 0 auto 12px;
  border-radius: var(--ctl-radius);
  background: var(--bg-tertiary);
  display: flex;
  align-items: center;
  justify-content: center;
}

.empty-icon i {
  font-size: 18px;
  color: var(--text-muted);
}

.empty-state h3 {
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.empty-state p {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0 0 16px;
}

/* ===== 弹窗通用 ===== */
.modal-overlay {
  position: fixed;
  inset: 0;
  background: rgba(17, 24, 39, 0.55);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.modal {
  width: 90%;
  max-width: 480px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  overflow: hidden;
  box-shadow: var(--shadow-lg);
}

.modal-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 16px 20px;
  border-bottom: 1px solid var(--border);
}

.modal-header h3 {
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0;
}

.close-btn {
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.close-btn i {
  font-size: 14px;
}

.close-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.modal-body {
  padding: 20px;
}

.modal-footer {
  display: flex;
  gap: 8px;
  padding: 16px 20px;
  border-top: 1px solid var(--border);
  justify-content: flex-end;
}

/* ===== 表单 ===== */
.form-group {
  margin-bottom: 16px;
}

.form-group:last-child {
  margin-bottom: 0;
}

.form-group label {
  display: block;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  margin-bottom: 6px;
}

.required {
  color: var(--danger-ink);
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
  display: block;
  font-size: 11px;
  color: var(--text-muted);
  margin-top: 4px;
}

.account-type-selector {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
}

.type-btn {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 12px 8px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.type-btn:hover {
  background: var(--bg-secondary);
}

.type-btn.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}

.type-btn i {
  font-size: 16px;
  color: var(--text-secondary);
}

.type-btn span {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
}

.type-btn.active i,
.type-btn.active span {
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

/* LittleSkin 快捷登录 */
.littleskin-oauth-btn {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.littleskin-oauth-btn i {
  font-size: 14px;
  color: var(--text-secondary);
}

.littleskin-oauth-btn:hover {
  background: var(--bg-secondary);
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

/* ===== 警示 / 提示块 ===== */
.warning-icon {
  width: 40px;
  height: 40px;
  margin: 0 auto 12px;
  border-radius: 10px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: color-mix(in srgb, var(--warning) 14%, transparent);
  color: var(--warning-ink);
}

.warning-icon i {
  font-size: 18px;
}

.warning-text {
  font-size: 13px;
  color: var(--text-secondary);
}

.purchase-modal {
  max-width: 560px;
}

.purchase-intro {
  margin: 0 0 16px;
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-secondary);
}

.purchase-steps {
  margin: 0 0 16px;
  padding-left: 20px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-primary);
}

.purchase-warning {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, var(--warning) 30%, transparent);
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--warning) 10%, transparent);
  color: var(--warning-ink);
  font-size: 12px;
  line-height: 1.6;
}

.purchase-warning i {
  font-size: 14px;
  margin-top: 2px;
  color: inherit;
}

/* ===== 微软登录 ===== */
.ms-auth-modal {
  max-width: 520px;
}

.ms-auth-select {
  text-align: center;
  padding: 8px 0 4px;
}

.ms-auth-select-icon {
  margin-bottom: 12px;
}

.ms-auth-select-icon i {
  font-size: 28px;
  color: var(--text-muted);
}

.ms-auth-select-title {
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.ms-auth-note {
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 16px;
}

.ms-auth-method-buttons {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.ms-method-btn {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px 14px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.ms-method-btn:hover:not(:disabled) {
  background: var(--bg-secondary);
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

.ms-method-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.ms-method-btn i {
  font-size: 18px;
  color: var(--text-secondary);
  flex-shrink: 0;
}

.ms-method-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.ms-method-title {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.ms-method-desc {
  font-size: 12px;
  color: var(--text-secondary);
}

.ms-auth-waiting {
  text-align: center;
  padding: 8px 0;
}

.ms-auth-waiting p {
  font-size: 13px;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.ms-auth-hint {
  font-size: 12px;
  color: var(--text-muted);
  margin-top: 4px;
}

.ms-auth-code {
  display: flex;
  flex-direction: column;
  align-items: center;
  margin-bottom: 16px;
}

.code-label {
  font-size: 12px;
  color: var(--text-secondary);
  margin-bottom: 6px;
}

.code-value {
  font-family: var(--font-mono);
  font-size: 26px;
  font-weight: 600;
  line-height: 1.2;
  color: var(--text-primary);
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  padding: 10px 20px;
  border-radius: var(--ctl-radius);
  font-variant-numeric: tabular-nums;
}

.ms-auth-instructions {
  text-align: left;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  padding: 12px 14px;
  border-radius: var(--ctl-radius);
  margin-bottom: 12px;
}

.ms-auth-instructions p {
  margin: 0 0 8px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.ms-auth-instructions p:last-child {
  margin-bottom: 0;
}

.ms-auth-link {
  display: block;
  margin-bottom: 8px;
  font-size: 12px;
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
  word-break: break-all;
  text-decoration: underline;
  text-underline-offset: 2px;
}

.ms-auth-timer {
  font-size: 12px;
  color: var(--warning-ink);
  margin-bottom: 12px;
  font-variant-numeric: tabular-nums;
}

.ms-auth-spinner {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: var(--text-secondary);
  font-size: 13px;
}

.ms-auth-spinner i {
  font-size: 16px;
  color: inherit;
}

.ms-auth-success,
.ms-auth-error {
  text-align: center;
  padding: 24px 0;
}

.ms-auth-success i {
  font-size: 28px;
  color: var(--success);
  margin-bottom: 12px;
}

.ms-auth-error i {
  font-size: 28px;
  color: var(--danger);
  margin-bottom: 12px;
}

.ms-auth-success p,
.ms-auth-error p {
  margin: 0 0 4px;
  font-size: 13px;
}

.ms-auth-user {
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
}

.ms-auth-error-msg {
  font-size: 12px;
  color: var(--text-secondary);
}

/* ===== 皮肤站登录 ===== */
.ygg-auth-modal {
  max-width: 520px;
}

.ygg-auth-intro {
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 16px;
  line-height: 1.6;
  padding: 10px 12px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
}

.ygg-preset-servers {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.ygg-preset-btn {
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.ygg-preset-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.ygg-preset-btn.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.ygg-auth-error-msg {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, var(--danger) 30%, transparent);
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--danger) 10%, transparent);
  color: var(--danger-ink);
  font-size: 12px;
  margin-top: 12px;
}

.ygg-auth-error-msg i {
  font-size: 14px;
  flex-shrink: 0;
  color: inherit;
}

.ygg-auth-success {
  text-align: center;
  padding: 24px 0;
}

.ygg-auth-success i {
  font-size: 28px;
  color: var(--success);
  margin-bottom: 12px;
}

.ygg-auth-success p {
  font-size: 13px;
  margin: 0 0 4px;
}

.ygg-auth-user {
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
}

.ygg-auth-hint {
  font-size: 12px;
  color: var(--text-secondary);
  margin-top: 4px;
}

/* ===== 3D 皮肤预览 ===== */
.skin-preview-overlay {
  z-index: 1100;
}

.skin-preview-modal {
  max-width: 480px;
}

.skin-preview-body {
  padding: 16px 20px;
}

.skin-preview-info {
  display: flex;
  align-items: baseline;
  gap: 8px;
  margin-bottom: 12px;
}

.skin-preview-info h4 {
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0;
}

.skin-preview-type {
  font-size: 11px;
  color: var(--text-secondary);
  padding: 2px 6px;
  border: 1px solid var(--border);
  border-radius: 4px;
  background: var(--bg-tertiary);
}

.skin-preview-stage {
  position: relative;
  width: 100%;
  height: 400px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  overflow: hidden;
}

.skin-canvas {
  display: block;
  outline: none;
}

.skin-canvas.hidden {
  visibility: hidden;
}

.skin-loading,
.skin-error {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: var(--text-secondary);
  font-size: 13px;
}

.skin-loading i {
  font-size: 20px;
  color: var(--text-muted);
}

.skin-error i {
  font-size: 20px;
  color: var(--danger);
}

.skin-error span {
  max-width: 80%;
  text-align: center;
}

.skin-preview-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  gap: 16px;
  margin-top: 12px;
}

.control-group {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.control-group label {
  font-size: 11px;
  font-weight: 500;
  color: var(--text-secondary);
}

.anim-buttons {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.anim-btn {
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.anim-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.anim-btn.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.skin-hint {
  margin: 8px 0 0;
  text-align: center;
  font-size: 11px;
  color: var(--text-muted);
}

/* 皮肤操作栏 (导入/编辑/还原) */
.skin-actions-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 12px;
}

.skin-action-btn {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 32px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.skin-action-btn i {
  font-size: 14px;
  color: var(--text-secondary);
}

.skin-action-btn:hover {
  background: var(--bg-tertiary);
}

/* ===== 皮肤编辑器 ===== */
.skin-editor-overlay {
  z-index: 1200;
}

.skin-editor-modal {
  width: 95%;
  max-width: 880px;
}

.skin-editor-body {
  padding: 16px;
}

.skin-editor-layout {
  display: flex;
  align-items: flex-start;
  gap: 16px;
}

.editor-canvas-area {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.editor-canvas {
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  cursor: crosshair;
  background: #9ca3af;
  image-rendering: pixelated;
  image-rendering: -moz-crisp-edges;
  max-width: 100%;
  height: auto;
  touch-action: none;
}

.editor-canvas-hint {
  margin: 0;
  font-size: 11px;
  color: var(--text-muted);
}

.editor-sidebar {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 220px;
}

.editor-tool-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.editor-tool-section label {
  font-size: 11px;
  font-weight: 500;
  color: var(--text-secondary);
}

.tool-buttons {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 4px;
}

.tool-btn {
  height: 32px;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.tool-btn i {
  font-size: 14px;
}

.tool-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.tool-btn.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.brush-size-buttons {
  display: flex;
  gap: 4px;
}

.brush-size-btn {
  flex: 1;
  height: 30px;
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.brush-size-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.brush-size-btn.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.color-picker-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.color-input {
  width: 40px;
  height: 30px;
  padding: 2px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: transparent;
  cursor: pointer;
}

.color-hex {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-secondary);
}

.palette {
  display: grid;
  grid-template-columns: repeat(8, 1fr);
  gap: 4px;
}

.palette-swatch {
  width: 100%;
  aspect-ratio: 1;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 4px;
  cursor: pointer;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.palette-swatch:hover {
  border-color: var(--border);
}

.palette-swatch.active {
  border-color: var(--primary);
  box-shadow: 0 0 0 2px var(--bg-primary), 0 0 0 3px var(--primary);
}

.preset-buttons {
  display: flex;
  gap: 4px;
}

.preset-btn {
  flex: 1;
  height: 30px;
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.preset-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.editor-action-buttons {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.editor-action-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.editor-action-btn i {
  font-size: 14px;
  color: var(--text-secondary);
}

.editor-action-btn:hover {
  background: var(--bg-tertiary);
}

.editor-action-btn.primary {
  background: var(--primary-dark);
  border-color: transparent;
  color: #fff;
}

.editor-action-btn.primary i {
  color: inherit;
}

.editor-action-btn.primary:hover {
  background: #1d4ed8;
}

/* 响应式: 小屏幕下编辑器布局改为纵向 */
@media (max-width: 720px) {
  .skin-editor-layout {
    flex-direction: column;
    align-items: stretch;
  }

  .editor-canvas-area {
    align-self: center;
  }
}

/* ===== 离线皮肤管理 ===== */
.ofs-loading {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 32px 0;
  font-size: 13px;
  color: var(--text-muted);
}

.ofs-notice {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  margin-bottom: 16px;
  border: 1px solid color-mix(in srgb, var(--warning) 30%, transparent);
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--warning) 10%, transparent);
  color: var(--warning-ink);
  font-size: 12px;
  line-height: 1.6;
}

.ofs-notice i {
  font-size: 14px;
  flex-shrink: 0;
  color: inherit;
}

.ofs-current,
.ofs-fetch-section {
  padding: 10px 12px;
  background: var(--bg-secondary);
  border-radius: var(--ctl-radius);
}

.ofs-current {
  margin-bottom: 12px;
}

.ofs-fetch-section {
  margin-top: 12px;
}

.ofs-section-title {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0 0 2px;
}

.ofs-section-desc {
  font-size: 11px;
  color: var(--text-muted);
  margin: 0;
}

.ofs-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin: 12px 0;
}

.ofs-fetch-section .input-group {
  display: flex;
  gap: 8px;
}

.ofs-status {
  font-size: 12px;
  margin: 8px 0;
  padding: 6px 10px;
  border-radius: 6px;
}

.ofs-status.success {
  background: color-mix(in srgb, var(--success) 10%, transparent);
  color: var(--success-ink);
}

.ofs-status.error {
  background: color-mix(in srgb, var(--danger) 10%, transparent);
  color: var(--danger-ink);
}

/* ===== LittleSkin OAuth ===== */
.ls-auth-modal {
  max-width: 500px;
}

.ls-auth-waiting {
  text-align: center;
  padding: 24px 0;
}

.ls-auth-waiting i {
  font-size: 24px;
  color: var(--text-muted);
  margin-bottom: 12px;
}

.ls-auth-waiting p {
  font-size: 13px;
  margin: 0 0 4px;
}

.ls-auth-hint {
  font-size: 12px;
  color: var(--text-muted);
}

.ls-auth-manual {
  padding: 4px 0;
}

.ls-auth-manual-icon {
  text-align: center;
  margin-bottom: 12px;
}

.ls-auth-manual-icon i {
  font-size: 24px;
  color: var(--warning-ink);
}

.ls-auth-manual-desc {
  font-size: 13px;
  color: var(--text-primary);
  margin: 0 0 12px;
}

.ls-auth-manual-steps {
  margin: 0 0 16px;
  padding-left: 20px;
  font-size: 12px;
  color: var(--text-secondary);
  line-height: 1.9;
}

.ls-auth-manual-steps code {
  font-family: var(--font-mono);
  background: var(--bg-tertiary);
  padding: 1px 6px;
  border-radius: 4px;
  font-size: 11px;
  color: var(--text-primary);
}

.ls-auth-success,
.ls-auth-error {
  text-align: center;
  padding: 24px 0;
}

.ls-auth-success i {
  font-size: 28px;
  color: var(--success);
  margin-bottom: 12px;
}

.ls-auth-error i {
  font-size: 28px;
  color: var(--danger);
  margin-bottom: 12px;
}

.ls-auth-success p,
.ls-auth-error p {
  font-size: 13px;
  margin: 0 0 4px;
}

.ls-auth-user {
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
}

.ls-auth-error-msg {
  font-size: 12px;
  color: var(--text-secondary);
}

/* 多角色选择列表 */
.ls-auth-profiles {
  padding: 4px 0;
}

.ls-profile-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  max-height: 300px;
  overflow-y: auto;
  margin-bottom: 8px;
}

.ls-profile-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.ls-profile-item:hover {
  background: var(--bg-secondary);
}

.ls-profile-item.selected {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}

.ls-profile-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.ls-profile-id {
  margin-left: auto;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  word-break: break-all;
}

/* ===== 头像形状 ===== */
.avatar-shape-modal {
  max-width: 460px;
}

.avatar-shape-desc {
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 16px;
  line-height: 1.6;
}

.avatar-shape-preview {
  display: flex;
  justify-content: center;
  margin-bottom: 16px;
}

.avatar-shape-preview-box {
  width: 64px;
  height: 64px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-tertiary);
  border: 1px solid var(--border);
  color: var(--text-secondary);
  font-size: 22px;
  font-weight: 500;
  transition: border-radius 0.15s ease;
}

.avatar-shape-options {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 8px;
}

.avatar-shape-option {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 10px 4px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.avatar-shape-option:hover {
  background: var(--bg-secondary);
}

.avatar-shape-option.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.avatar-shape-demo {
  width: 32px;
  height: 32px;
  display: block;
  background: color-mix(in srgb, var(--text-primary) 22%, transparent);
  transition: border-radius 0.15s ease;
}

.avatar-shape-custom {
  margin-top: 16px;
}

.avatar-shape-custom-head {
  display: flex;
  justify-content: space-between;
  font-size: 12px;
  color: var(--text-secondary);
  margin-bottom: 6px;
  font-variant-numeric: tabular-nums;
}

.avatar-shape-slider {
  width: 100%;
  accent-color: var(--primary);
  cursor: pointer;
}

/* ===== 账号头像设置 ===== */
/* 高于 3D 预览 (1100) 与皮肤编辑器 (1200) */
.avatar-dialog-overlay {
  z-index: 1300;
}

.avatar-dialog {
  max-width: 520px;
  width: 90%;
}

.avatar-dialog-body {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.avatar-dialog-preview {
  display: flex;
  align-items: center;
  gap: 16px;
}

.avatar-preview-frame {
  width: 96px;
  height: 96px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
}

.avatar-preview-frame img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.avatar-preview-empty {
  font-size: 12px;
  color: var(--text-muted);
}

.avatar-preview-hint {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
  line-height: 1.7;
}

.avatar-mode-tabs {
  display: flex;
  gap: 4px;
  padding: 3px;
  background: var(--bg-secondary);
  border-radius: var(--ctl-radius);
}

.avatar-mode-btn {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 30px;
  padding: 0 10px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.avatar-mode-btn i {
  font-size: 14px;
  color: inherit;
}

.avatar-mode-btn.active {
  background: var(--bg-primary);
  color: var(--text-primary);
}

.avatar-mode-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.avatar-upload-panel {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 8px;
}

.avatar-hint {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.avatar-skin-panel {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.avatar-skin-stage {
  align-self: center;
  max-width: 100%;
  padding: 8px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
}

.avatar-skin-canvas {
  display: block;
  max-width: 100%;
  image-rendering: pixelated;
  cursor: crosshair;
}

.avatar-skin-quick {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.avatar-notice {
  margin: 0;
  font-size: 12px;
  color: var(--text-secondary);
}

.avatar-dialog-footer {
  justify-content: space-between;
  align-items: center;
}

.avatar-footer-right {
  display: flex;
  gap: 8px;
}

/* ===== Axolotl 风格页面骨架 ===== */
.ax-accounts-page {
  width: 100%;
}

.ax-page-header {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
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

.ax-header-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.ax-soft-btn,
.ax-primary-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 36px;
  padding: 0 14px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  background: var(--surface-4);
  color: var(--text-primary);
  font: inherit;
  font-size: 14px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
  cursor: pointer;
  transition: background-color 0.15s ease, filter 0.15s ease, transform 0.05s ease;
}

.ax-soft-btn {
  box-shadow:
    inset 0 0 0 1px var(--surface-5),
    0 1px 1px rgb(0 0 0 / 0.12);
}

.ax-soft-btn:hover {
  filter: brightness(var(--hover-brightness, 0.96));
}

.ax-primary-btn {
  background: var(--primary-dark);
  color: #fff;
  box-shadow:
    0 0 0 1px color-mix(in srgb, var(--primary) 30%, transparent),
    0 2px 4px rgb(0 0 0 / 0.04),
    0 5px 8px rgb(0 0 0 / 0.04);
}

.ax-primary-btn:hover:not(:disabled) {
  filter: brightness(var(--hover-brightness, 0.96));
}

.ax-primary-btn:active,
.ax-soft-btn:active {
  transform: scale(0.97);
}

.ax-primary-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.ax-stat-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
  gap: 12px;
  margin-bottom: 24px;
}

/* 账号少于 5 个时的一行摘要 */
.ax-summary-line {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px;
  margin: 0 0 20px;
  padding: 10px 14px;
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--ctl-radius);
  font-size: 12.5px;
  line-height: 1.5;
  color: var(--text-secondary);
}

.ax-summary-line strong {
  margin: 0 2px;
  font-family: var(--font-mono);
  font-weight: 600;
  color: var(--text-primary);
}

.ax-stat-tile {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 16px;
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  background: var(--surface-2);
}

.ax-stat-label {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.05em;
  text-transform: uppercase;
  color: var(--text-muted);
}

.ax-stat-value {
  font-size: 1.6rem;
  font-weight: 800;
  line-height: 1.1;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}

.ax-stat-meta {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11px;
  color: var(--text-muted);
}

.ax-section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 12px;
}

.ax-section-title {
  display: flex;
  align-items: center;
  gap: 8px;
}

.ax-section-title h2 {
  margin: 0;
  font-size: 14px;
  font-weight: 700;
  color: var(--text-primary);
}

.ax-count {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 20px;
  height: 20px;
  padding: 0 6px;
  border-radius: 999px;
  background: var(--surface-3);
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 700;
}

.ax-section-hint {
  font-size: 12px;
  color: var(--text-muted);
}

.ax-accounts-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 340px), 1fr));
  gap: 12px;
}

.ax-account-card {
  position: relative;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 16px;
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  transition: border-color 0.15s ease, filter 0.15s ease, transform 0.05s ease;
}

.ax-account-card:hover {
  border-color: var(--surface-5);
  filter: brightness(var(--hover-brightness, 0.96));
}

.ax-account-card.active {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--primary) 8%, var(--surface-2));
}

.ax-empty {
  grid-column: 1 / -1;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  text-align: center;
  padding: 56px 24px;
  border: 1px dashed var(--surface-5);
  border-radius: var(--radius-lg);
  background: var(--surface-2);
}

.ax-empty-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 46px;
  height: 46px;
  margin-bottom: 6px;
  border-radius: 14px;
  background: var(--surface-3);
  color: var(--text-secondary);
  font-size: 20px;
}

.ax-empty h3 {
  margin: 0;
  font-size: 15px;
  font-weight: 700;
  color: var(--text-primary);
}

.ax-empty p {
  margin: 0 0 10px;
  font-size: 13px;
  color: var(--text-secondary);
}

/* 弹窗内沿用同一套按钮规范 */
.ax-accounts-page .btn-primary,
.ax-accounts-page .btn-secondary,
.ax-accounts-page .btn-danger {
  height: 36px;
  border-radius: var(--radius-md);
  font-size: 14px;
  font-weight: 600;
}

.ax-accounts-page .btn-primary {
  background: var(--primary-dark);
}

.ax-accounts-page .btn-secondary {
  background: var(--surface-4);
  border-color: transparent;
  box-shadow: inset 0 0 0 1px var(--surface-5);
}

.ax-accounts-page .btn-secondary:hover:not(:disabled) {
  background: var(--surface-4);
  filter: brightness(var(--hover-brightness, 0.96));
}
</style>