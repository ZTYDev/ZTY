<template>
  <div class="page-container">
    <!-- 页面标题 -->
    <div class="page-header">
      <div class="page-header-title">
        <h1 class="page-title page-title-with-icon"><img :src="UI_ICONS.library" alt="" class="mc-icon" />版本管理</h1>
        <p class="page-subtitle">启动、复制与维护本机版本</p>
      </div>
      <div class="page-header-actions">
        <button class="btn-secondary" @click="openOptifineDialog">
          <i class="pi pi-sun"></i>
          <span>安装 OptiFine</span>
        </button>
        <button class="btn-secondary" :disabled="isImportingVersion" @click="importVersionArchive">
          <i :class="isImportingVersion ? 'pi pi-spin pi-spinner' : 'pi pi-file-import'"></i>
          <span>导入版本</span>
        </button>
        <button class="btn-primary" @click="openDownloadModal">
          <i class="pi pi-download"></i>
          <span>下载版本</span>
        </button>
      </div>
    </div>

    <!-- 搜索和过滤 -->
    <div class="toolbar">
      <div class="search-box">
        <i class="pi pi-search"></i>
        <input
          v-model="searchQuery"
          type="text"
          placeholder="搜索版本"
          class="search-input"
        />
      </div>
      <div v-sliding-pill class="filter-buttons">
        <button
          v-for="type in versionTypes"
          :key="type.value"
          class="filter-btn"
          :class="{ active: selectedType === type.value }"
          @click="selectedType = type.value"
        >
          {{ type.label }}
        </button>
      </div>
      <div v-sliding-pill class="filter-buttons filter-buttons-loader">
        <button
          v-for="loader in loaderFilters"
          :key="loader.value"
          class="filter-btn filter-btn-loader"
          :class="{ active: selectedLoaderFilter === loader.value }"
          @click="selectedLoaderFilter = loader.value"
        >
          <img v-if="loader.iconImg" :src="loader.iconImg" alt="" class="mc-icon filter-btn-icon" />
          {{ loader.label }}
        </button>
      </div>
      <div class="filter-buttons filter-buttons-dep">
        <button
          class="filter-btn filter-btn-loader"
          :class="{ active: versionStore.showDependencyOnly }"
          @click="versionStore.showDependencyOnly = !versionStore.showDependencyOnly"
        >
          <i :class="versionStore.showDependencyOnly ? 'pi pi-eye' : 'pi pi-eye-slash'"></i>
          <span>显示前置原版</span>
        </button>
        <button class="filter-btn filter-btn-loader" :disabled="cleaningDependencyVersions" @click="cleanupDependencyVersions">
          <i :class="cleaningDependencyVersions ? 'pi pi-spin pi-spinner' : 'pi pi-trash'"></i>
          <span>{{ cleaningDependencyVersions ? '清理中…' : '清理无用前置版本' }}</span>
        </button>
      </div>
    </div>

    <!-- 版本列表 -->
    <div class="versions-grid">
      <div
        v-for="version in filteredVersions"
        :key="version.version_id"
        class="version-card"
        :class="{
          selected: selectedVersion?.version_id === version.version_id,
          'menu-open': isMenuOpen(version)
        }"
        @click="selectVersion(version)"
      >
        <div class="version-main">
          <div class="version-icon" :class="getVersionClass(version.version_type)">
            <img :src="loaderIcon(version.mod_loader)" alt="" class="mc-icon version-icon-img" />
          </div>
          <div class="version-content">
            <h3 class="version-name">
              <span class="version-name-text" :title="version.version_id || version.name || version.display_id">
                {{ version.name || version.display_id || version.version_id }}
              </span>
              <span v-if="duplicateVersionNames.has(version.name || version.display_id || version.version_id || '')" class="version-isolation-tag" :title="version.version_id">同名副本</span>
              <span v-if="getLoaderTag(version)" class="version-loader-tag" :class="getLoaderTagClass(version)">{{ getLoaderTag(version) }}</span>
              <span v-if="version.isolated" class="version-isolation-tag"><i class="pi pi-shield"></i>隔离</span>
              <span v-if="isInstalling(version)" class="version-installing-tag">
                <i class="pi pi-spin pi-spinner"></i>{{ installingLabel(version) }}
              </span>
            </h3>
            <p class="version-type-label">
              {{ getVersionTypeLabel(version.version_type) }}
              <span v-if="version.version_id && (version.name !== (version.display_id || version.version_id) || version.mod_loader || version.inherits_from)" class="version-id">{{ version.display_id || version.version_id }}</span>
            </p>
            <p class="version-date">下载于 {{ formatDate(version.downloadTime) || '未知时间' }}</p>
            <div class="version-shortcuts">
              <button
                class="version-chip"
                :title="version.isolated === true ? '管理该版本的模组' : '该版本未隔离，模组与全局目录共用'"
                @click.stop="openVersionMods(version)"
              >
                <i class="pi pi-ax-blocks"></i><span>模组</span>
              </button>
              <button class="version-chip" title="光影包" @click.stop="openVersionPage('/packs')">
                <i class="pi pi-sun"></i><span>光影</span>
              </button>
              <button class="version-chip" title="运行日志" @click.stop="openVersionPage('/logs')">
                <i class="pi pi-file"></i><span>日志</span>
              </button>
              <button class="version-chip" title="截图管理" @click.stop="openVersionPage('/screenshots')">
                <i class="pi pi-image"></i><span>截图</span>
              </button>
            </div>
          </div>
        </div>
        <div class="version-actions">
          <button
            v-if="runningGame && runningGame.versionId === version.version_id"
            class="ax-btn tiny stop-game-btn"
            @click.stop="terminateGame"
          >
            <i class="pi pi-stop-circle"></i>
            <span>终止</span>
          </button>
          <button
            v-else
            class="ax-btn tiny primary launch-btn"
            :disabled="isInstalling(version) || !!runningGame"
            @click.stop="launchVersion(version)"
          >
            <i class="pi pi-play"></i>
            <span>启动</span>
          </button>

          <button
            class="action-btn more-btn"
            :class="{ 'is-open': isMenuOpen(version) }"
            :aria-expanded="isMenuOpen(version)"
            aria-haspopup="menu"
            title="更多操作"
            aria-label="更多操作"
            @click.stop="toggleCardMenu(version)"
          >
            <i class="pi pi-ellipsis-h"></i>
          </button>

          <!-- 次级操作收进菜单: 文字 + 图标, 删除单独分组 -->
          <div
            v-if="isMenuOpen(version)"
            class="version-menu"
            role="menu"
            @click.stop
          >
            <button
              class="version-menu-item"
              role="menuitem"
              @click.stop="toggleFavorite(version); closeCardMenu()"
            >
              <i :class="version.favorite === true ? 'pi pi-star-fill' : 'pi pi-star'"></i>
              <span>{{ version.favorite === true ? '取消收藏' : '收藏版本' }}</span>
            </button>
            <button
              class="version-menu-item"
              role="menuitem"
              :disabled="isInstalling(version) || installingLoader"
              @click.stop="openInstallLoader(version); closeCardMenu()"
            >
              <i class="pi pi-bolt"></i>
              <span>安装模组加载器</span>
            </button>
            <button
              class="version-menu-item"
              role="menuitem"
              :disabled="isInstalling(version)"
              @click.stop="editVersion(version); closeCardMenu()"
            >
              <i class="pi pi-cog"></i>
              <span>版本设置</span>
            </button>
            <button
              class="version-menu-item"
              role="menuitem"
              :disabled="isInstalling(version) || exportingVersionId === version.version_id"
              @click.stop="exportVersionArchive(version); closeCardMenu()"
            >
              <i class="pi pi-file-export"></i>
              <span>导出此版本</span>
            </button>
            <button
              class="version-menu-item"
              role="menuitem"
              :disabled="isInstalling(version)"
              @click.stop="openCopyDialog(version); closeCardMenu()"
            >
              <i class="pi pi-copy"></i>
              <span>复制此版本</span>
            </button>
            <div class="version-menu-sep"></div>
            <button
              class="version-menu-item danger"
              role="menuitem"
              :disabled="isInstalling(version)"
              @click.stop="confirmDelete(version); closeCardMenu()"
            >
              <i class="pi pi-trash"></i>
              <span>删除版本</span>
            </button>
          </div>
        </div>
      </div>

      <!-- 空状态 -->
      <div v-if="filteredVersions.length === 0" class="empty-state">
        <i class="pi pi-inbox"></i>
        <h3>没有匹配的版本</h3>
        <p>调整搜索或筛选条件，也可以下载一个新版本</p>
      </div>
    </div>

    <!-- 删除确认现已统一使用 ConfirmDialog，此处不再保留内嵌 modal -->

    <!-- 复制版本对话框 -->
    <div v-if="showCopyDialog" class="modal-overlay" @click.self="closeCopyDialog">
      <div class="modal" @click.stop>
        <div class="modal-header">
          <h3>复制版本</h3>
          <button class="close-btn" :disabled="isCopying" @click="closeCopyDialog">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <p class="copy-hint">
            从 <strong>{{ copyForm.sourceName }}</strong> 克隆一个独立版本，复制后的版本拥有自己的目录，可单独修改模组与配置。
          </p>
          <div class="form-group">
            <label class="form-label">新版本名称</label>
            <input
              v-model="copyForm.newName"
              type="text"
              class="form-input"
              placeholder="例如 1.20.1-生存服"
              :disabled="isCopying"
              @keyup.enter="doCopyVersion"
            />
            <p class="form-hint">名称会作为版本目录名，不能包含 \ / : * ? " &lt; &gt; | 等字符</p>
          </div>
          <div class="form-group">
            <label class="isolation-toggle">
              <input v-model="copyForm.copyInstanceData" type="checkbox" :disabled="isCopying" />
              <span class="isolation-text">
                <strong>同时复制实例数据</strong>
                <small>复制该版本隔离目录下的存档、模组与配置（仅对已开启版本隔离的版本有效）。</small>
              </span>
            </label>
          </div>
        </div>
        <div class="modal-footer">
          <button class="btn-secondary" :disabled="isCopying" @click="closeCopyDialog">取消</button>
          <button class="btn-primary" :disabled="isCopying" @click="doCopyVersion">
            <i v-if="isCopying" class="pi pi-spin pi-spinner"></i>
            <span>{{ isCopying ? '正在复制' : '开始复制' }}</span>
          </button>
        </div>
      </div>
    </div>

    <!-- OptiFine 安装 -->
    <div v-if="showOptifineDialog" class="modal-overlay" @click.self="closeOptifineDialog">
      <div class="modal optifine-modal" @click.stop>
        <div class="modal-header">
          <h3>安装 OptiFine</h3>
          <button class="close-btn" :disabled="optifineWorking" @click="closeOptifineDialog">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <p class="optifine-intro">
            启动器不会重新分发 OptiFine 安装包。请先在
            <a class="optifine-link" @click="openOptifineSite">optifine.net 下载官方安装器</a>
            （文件名形如 <strong>OptiFine_1.20.1_HD_U_I6.jar</strong>），然后在这里选择它。
          </p>
          <div class="form-group">
            <label class="form-label">官方安装器</label>
            <div class="config-input-with-btn">
              <input
                v-model="optifineForm.installerPath"
                type="text"
                class="form-input"
                readonly
                placeholder="尚未选择安装器"
              />
              <button class="btn-secondary config-btn" :disabled="optifineWorking" title="选择安装器 jar" @click="chooseOptifineInstaller">
                <i class="pi pi-folder-open"></i>
              </button>
            </div>
            <p v-if="optifineForm.mcVersion" class="form-hint">
              识别到 Minecraft 版本：<strong>{{ optifineForm.mcVersion }}</strong>
            </p>
          </div>
          <div class="form-group">
            <label class="form-label">使用的 Java</label>
            <div class="config-input-with-btn">
              <input
                v-model="optifineForm.javaPath"
                type="text"
                class="form-input"
                placeholder="留空则按版本自动选择"
              />
              <button class="btn-secondary config-btn" :disabled="optifineWorking" title="选择 Java 可执行文件" @click="chooseOptifineJava">
                <i class="pi pi-folder-open"></i>
              </button>
            </div>
            <p class="form-hint">安装器是图形界面程序，启动后需要你在窗口中点击 Install 完成安装。</p>
          </div>
          <div v-if="optifineStatus" class="optifine-status" :class="optifineStatusClass">
            <i :class="optifineStatusIcon"></i>
            <span>{{ optifineStatus }}</span>
          </div>
        </div>
        <div class="modal-footer">
          <button class="btn-secondary" :disabled="optifineWorking" @click="closeOptifineDialog">关闭</button>
          <button
            class="btn-primary"
            :disabled="optifineWorking || !optifineForm.installerPath"
            @click="startOptifineInstall"
          >
            <i v-if="optifineWorking" class="pi pi-spin pi-spinner"></i>
            <span>{{ optifineWorking ? '等待安装完成' : '启动安装器' }}</span>
          </button>
        </div>
      </div>
    </div>

    <!-- 编辑版本对话框 -->
    <div v-if="showEditDialog" class="modal-overlay" @click.self="showEditDialog = false">
      <div class="modal edit-modal" @click.stop>
        <div class="modal-header">
          <h3>版本设置</h3>
          <button class="close-btn" @click="showEditDialog = false">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <!-- 版本设置分页 -->
          <div class="edit-tabs">
            <button class="edit-tab" :class="{ active: editTab === 'general' }" @click="setEditTab('general')">通用</button>
            <button class="edit-tab" :class="{ active: editTab === 'launch' }" @click="setEditTab('launch')">启动设置</button>
            <button class="edit-tab" :class="{ active: editTab === 'mods' }" @click="setEditTab('mods')">模组管理</button>
            <button class="edit-tab" :class="{ active: editTab === 'logs' }" @click="setEditTab('logs')">日志查看</button>
          </div>

          <template v-if="editTab === 'general'">
          <div class="form-group">
            <label class="form-label">显示名称</label>
            <input
              v-model="editForm.name"
              type="text"
              class="form-input"
              placeholder="输入版本显示名称"
            />
          </div>
          <div class="form-group">
            <label class="form-label">版本类型</label>
            <select v-model="editForm.version_type" class="form-input">
              <option value="release">正式版 (release)</option>
              <option value="snapshot">快照版 (snapshot)</option>
              <option value="old_beta">远古版 (old_beta)</option>
              <option value="old_alpha">远古版 (old_alpha)</option>
            </select>
          </div>
          <div class="form-group">
            <label class="form-label">游戏设置</label>
            <label class="isolation-toggle">
              <input v-model="editForm.isolated" type="checkbox" />
              <span class="isolation-text">
                <strong>版本隔离</strong>
                <small>开启后，存档、模组和配置保存在 instances/&lt;版本ID&gt; 独立目录，不与其他版本互通。</small>
              </span>
            </label>
          </div>
          <div class="form-group">
            <label class="form-label">备注</label>
            <textarea
              v-model="editForm.notes"
              class="form-input form-textarea"
              placeholder="输入版本备注（可选）"
              rows="3"
            ></textarea>
          </div>
          </template>

          <template v-else-if="editTab === 'launch'">
          <div class="form-group">
            <p class="form-hint config-hint">留空的项会自动跟随「设置 → 启动」中的全局配置。</p>

            <div class="config-row">
              <label class="config-label">Java 路径</label>
              <div class="config-control">
                <div class="config-input-with-btn">
                  <input
                    v-model="editForm.javaPath"
                    type="text"
                    class="form-input"
                    placeholder="跟随全局设置"
                  />
                  <button class="btn-secondary config-btn" title="选择 Java 可执行文件" @click="chooseVersionJava">
                    <i class="pi pi-folder-open"></i>
                  </button>
                  <button
                    v-if="editForm.javaPath"
                    class="btn-secondary config-btn"
                    title="清除"
                    @click="editForm.javaPath = ''"
                  >
                    <i class="pi pi-times"></i>
                  </button>
                </div>
              </div>
            </div>

            <div class="config-row">
              <label class="config-label">内存 (MB)</label>
              <div class="config-control config-control-inline">
                <input
                  v-model.number="editForm.minMemory"
                  type="number"
                  min="512"
                  step="256"
                  class="form-input config-mini-input"
                  placeholder="最小"
                />
                <span class="config-sep">~</span>
                <input
                  v-model.number="editForm.maxMemory"
                  type="number"
                  min="512"
                  step="256"
                  class="form-input config-mini-input"
                  placeholder="最大"
                />
              </div>
            </div>

            <div class="config-row">
              <label class="config-label">JVM 参数</label>
              <div class="config-control">
                <textarea
                  v-model="editForm.jvmArgs"
                  class="form-input form-textarea"
                  rows="2"
                  placeholder="跟随全局设置，例如 -XX:+UseG1GC"
                ></textarea>
              </div>
            </div>

            <div class="config-row">
              <label class="config-label">窗口尺寸</label>
              <div class="config-control config-control-inline">
                <input
                  v-model.number="editForm.windowWidth"
                  type="number"
                  min="320"
                  step="1"
                  class="form-input config-mini-input"
                  placeholder="宽"
                />
                <span class="config-sep">×</span>
                <input
                  v-model.number="editForm.windowHeight"
                  type="number"
                  min="240"
                  step="1"
                  class="form-input config-mini-input"
                  placeholder="高"
                />
                <select v-model="editForm.fullscreen" class="form-input config-select">
                  <option :value="null">跟随全局</option>
                  <option :value="true">全屏</option>
                  <option :value="false">窗口化</option>
                </select>
              </div>
            </div>

            <div class="config-row">
              <label class="config-label">自动进服</label>
              <div class="config-control config-control-inline">
                <input
                  v-model="editForm.autoJoinServer"
                  type="text"
                  class="form-input"
                  placeholder="服务器地址，如 mc.example.com"
                />
                <input
                  v-model.number="editForm.autoJoinPort"
                  type="number"
                  min="1"
                  max="65535"
                  step="1"
                  class="form-input config-mini-input"
                  placeholder="25565"
                />
              </div>
            </div>

            <div class="config-row">
              <label class="config-label">启动前脚本</label>
              <div class="config-control">
                <input
                  v-model="editForm.preLaunchCommand"
                  type="text"
                  class="form-input"
                  placeholder="填写游戏目录或实例目录内的 .bat/.cmd 脚本路径，例如 pre-launch.bat"
                />
              </div>
            </div>
          </div>
          </template>

          <template v-else-if="editTab === 'mods'">
          <div class="form-group">
            <label class="form-label">整合包</label>
            <button
              class="btn-secondary version-import-btn"
              :disabled="isImportingModpack"
              @click="importModpackForVersion"
            >
              <i :class="isImportingModpack ? 'pi pi-spin pi-spinner' : 'pi pi-box'"></i>
              <span>{{ isImportingModpack ? '正在导入' : '导入整合包到该版本' }}</span>
            </button>
            <div v-if="versionImportProgress" class="version-import-progress">
              <div class="progress-bar-container">
                <div
                  class="progress-bar"
                  :style="{ width: (versionImportPercent ?? 0) + '%' }"
                ></div>
              </div>
              <span class="version-import-status">{{ versionImportStatus }}</span>
            </div>
            <p class="form-hint">将 Modrinth 整合包 (.zip / .mrpack) 的模组安装到该版本的 mods 目录</p>
          </div>
          <div class="form-group">
            <label class="form-label">从文件安装模组</label>
            <button
              class="btn-secondary version-import-btn"
              :disabled="isInstallingVersionMods"
              @click="installModsForVersion"
            >
              <i :class="isInstallingVersionMods ? 'pi pi-spin pi-spinner' : 'pi pi-file'"></i>
              <span>{{ isInstallingVersionMods ? '正在安装' : '选择 .jar 文件（可多选）' }}</span>
            </button>
            <p class="form-hint">安装到该版本使用的 mods 目录（未隔离版本为全局 mods）</p>
          </div>
          <div class="form-group">
            <label class="form-label">已安装模组 ({{ versionMods.length }})</label>
            <div v-if="versionModsLoading" class="version-mods-empty">正在读取</div>
            <div v-else-if="versionMods.length === 0" class="version-mods-empty">该版本暂无已安装模组</div>
            <div v-else class="version-mod-list">
              <div
                v-for="mod in versionMods"
                :key="mod.mod_id || mod.file_name"
                class="version-mod-item"
              >
                <span class="version-mod-name" :title="mod.display_name || mod.file_name">
                  {{ mod.display_name || mod.file_name }}
                </span>
                <span v-if="mod.version" class="version-mod-version">{{ mod.version }}</span>
                <span class="version-mod-state" :class="{ on: mod.enabled }">
                  {{ mod.enabled ? '启用' : '禁用' }}
                </span>
              </div>
            </div>
          </div>
          </template>
          <template v-else>
          <div class="version-logs">
            <div class="version-logs-toolbar">
              <button class="btn-secondary btn-sm" @click="loadVersionLogs">
                <i class="pi pi-refresh"></i> 刷新
              </button>
              <button class="btn-secondary btn-sm" @click="openLogsDir">
                <i class="pi pi-folder-open"></i> 打开日志目录
              </button>
              <span class="version-logs-hint">查看 latest.log 时每 2 秒自动刷新</span>
            </div>
            <p v-if="versionLogError" class="version-logs-error">{{ versionLogError }}</p>
            <div class="version-logs-body">
              <div class="version-logs-list">
                <div v-if="versionLogsLoading" class="version-logs-empty">正在读取</div>
                <div v-else-if="!versionLogFiles.length" class="version-logs-empty">暂无日志，启动一次游戏后生成</div>
                <button
                  v-for="file in versionLogFiles"
                  :key="file.name"
                  class="version-log-item"
                  :class="{ active: versionLogSelected === file.name }"
                  @click="selectVersionLog(file.name)"
                >
                  <span class="version-log-name">{{ file.name }}</span>
                  <span class="version-log-meta">{{ formatLogSize(file.size) }} · {{ file.modified }}</span>
                </button>
              </div>
              <pre ref="logContentBox" class="version-log-content">{{ versionLogContent || '选择左侧日志查看内容' }}</pre>
            </div>
          </div>
          </template>
          <p class="form-hint">版本 ID: {{ editingVersion?.display_id || editingVersion?.version_id }}</p>
        </div>
        <div class="modal-footer">
          <button class="btn-secondary" @click="showEditDialog = false">取消</button>
          <button class="btn-primary" @click="saveEdit">保存</button>
        </div>
      </div>
    </div>

    <!-- Java 获取方式选择对话框 -->
    <!-- 重要：没有 @click.self，点击空白区域不会关闭 -->
    <div v-if="showJavaConfirmDialog" class="modal-overlay modal-overlay-safe">
      <div class="modal" @click.stop>
        <div class="modal-header">
          <h3>选择 Java 获取方式</h3>
          <button class="close-btn" @click="cancelAutoDownloadJava">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body modal-body-center">
          <div class="warning-icon">
            <i class="pi pi-server"></i>
          </div>
          <p class="dialog-lead">
            启动 <strong>{{ javaConfirmVersion?.display_id || javaConfirmVersion?.version_id }}</strong> 需要 <strong>Java {{ javaConfirmRecommended }}</strong>
          </p>
          <p class="warning-text">ZTY 目录中没有匹配的 Java，请选择获取方式</p>
        </div>
        <div class="modal-footer modal-footer-stack">
          <button class="btn-primary btn-block" @click="confirmJavaChoice('auto_download')">
            <i class="pi pi-download"></i>
            <span>自动下载 Java {{ javaConfirmRecommended }}</span>
          </button>
          <button class="btn-secondary btn-block" @click="confirmJavaChoice('scan_system')">
            <i class="pi pi-search"></i>
            <span>检查整台电脑，找不到再下载</span>
          </button>
          <button class="btn-ghost btn-block" @click="cancelAutoDownloadJava">取消</button>
        </div>
      </div>
    </div>

    <!-- 游戏启动进度对话框 -->
    <!-- 重要：没有 @click.self，点击空白区域不会关闭，避免误操作丢失进度显示 -->
    <div v-if="showLaunchProgress" class="modal-overlay modal-overlay-safe">
      <div class="modal download-progress-modal" @click.stop>
        <div class="modal-header">
          <h3>启动游戏</h3>
          <!-- Bug F-13 修复(方案B): 关闭按钮调用 closeLaunchProgress, 取消启动并关闭对话框 -->
          <button class="close-btn" @click="closeLaunchProgress">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <div class="download-progress">
            <h4>{{ launchingVersionId }}</h4>
            <p class="status-text">{{ getLaunchPhaseName(launchProgress?.phase || 'checking_java') }}</p>
            <div class="progress-bar-container">
              <div
                class="progress-bar"
                :style="{ width: launchProgressPercent + '%' }"
                :class="{
                  'progress-error': launchProgress?.phase === 'error',
                  'progress-success': launchProgress?.phase === 'completed'
                }"
              ></div>
            </div>
            <div class="progress-info">
              <span>{{ launchProgress?.message || '检查中' }}</span>
              <span>{{ launchProgressPercent.toFixed(1) }}%</span>
            </div>
          </div>
        </div>
        <div class="modal-footer">
          <!-- Bug F-13 修复(方案B): 提供"取消启动"和"最小化到后台"两个按钮 -->
          <button class="btn-secondary" @click="minimizeLaunchProgress">最小化到后台</button>
          <button class="btn-danger" @click="closeLaunchProgress">取消启动</button>
        </div>
      </div>
    </div>

    <!-- 游戏闪退提示窗口: 只展示原因, 不塞日志 -->
    <CrashReportDialog
      :visible="showCrashDialog"
      :title="crashTitle"
      :reason="crashReason"
      @close="showCrashDialog = false"
      @view-logs="goToCrashLogs"
    />

    <!-- 下载版本对话框 -->
    <!-- 重要：没有 @click.self，点击空白区域不会关闭，避免误操作丢失下载选项 -->
    <div v-if="showDownloadDialog" class="modal-overlay modal-overlay-safe">
      <div class="modal download-modal" @click.stop>
        <div class="modal-header">
          <h3>下载 Minecraft 版本</h3>
          <button class="close-btn" @click="closeDownloadModal">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <div class="search-box dialog-search">
            <i class="pi pi-search"></i>
            <input
              v-model="downloadSearchQuery"
              type="text"
              placeholder="搜索版本"
              class="search-input"
            />
          </div>
          <div class="filter-buttons dialog-filters">
            <button
              v-for="type in downloadVersionTypes"
              :key="type.value"
              class="filter-btn"
              :class="{ active: downloadSelectedType === type.value }"
              @click="downloadSelectedType = type.value"
            >
              <img v-if="type.iconImg" :src="type.iconImg" alt="" class="mc-icon filter-btn-icon" />
              {{ type.label }}
            </button>
          </div>
          <div class="version-list">
            <div
              v-for="version in filteredDownloadVersions"
              :key="version.id"
              class="version-list-item"
              @click="selectVersionForLoader(version)"
            >
              <div class="version-list-icon" :class="getVersionClass(version.type)">
                <img :src="downloadVersionIcon(version.type, version.id)" alt="" class="mc-icon" />
              </div>
              <div class="version-list-info">
                <h4>{{ version.id }}</h4>
                <span>{{ isAprilFoolsVersion(version.id) ? '愚人节版' : getVersionTypeLabel(version.type) }}</span>
                <span class="date">{{ formatDate(version.releaseTime) }}</span>
              </div>
              <button class="btn-small" @click.stop="selectVersionForLoader(version)">
                <i class="pi pi-arrow-right"></i>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- 模组加载器选择对话框 (多选模式) -->
    <!-- 在用户选定 MC 版本后展示, 可勾选多个加载器同时安装; 不勾选则仅下载原版 -->
    <div v-if="showLoaderDialog" class="modal-overlay modal-overlay-safe">
      <div class="modal loader-modal" @click.stop>
        <div class="modal-header">
          <h3>{{ loaderDialogMode === 'install' ? '安装模组加载器' : '选择模组加载器' }}</h3>
          <button class="close-btn" @click="closeLoaderDialog">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <div class="loader-target-info">
            <img
              :src="downloadVersionIcon(pendingDownloadVersion?.version_type || pendingDownloadVersion?.type, loaderTargetId)"
              alt=""
              class="mc-icon loader-target-icon"
            />
            <div>
              <div class="loader-target-title">Minecraft {{ loaderTargetId }}</div>
              <div class="loader-target-sub">{{ isAprilFoolsVersion(loaderTargetId) ? '愚人节版' : getVersionTypeLabel(pendingDownloadVersion?.version_type || pendingDownloadVersion?.type) }} · {{ formatDate(pendingDownloadVersion?.releaseTime || pendingDownloadVersion?.release_time) }}</div>
            </div>
          </div>

          <div v-if="loaderDialogMode === 'download'" class="loader-name-field">
            <label class="form-label">实例名称（可选）</label>
            <input
              v-model="downloadDisplayName"
              type="text"
              class="form-input"
              maxlength="40"
              placeholder="例如：我的生存整合包（留空则使用版本 ID）"
            />
          </div>

          <div class="loader-multi-hint">
            <i class="pi pi-info-circle"></i>
            <span v-if="loaderDialogMode === 'install'">
              为所选版本安装加载器，会生成独立的加载器版本（如 1.21.1-neoforge），原有版本保持不变
            </span>
            <span v-else>选择一种模组加载器，不选则只下载原版</span>
          </div>

          <div v-if="loaderDialogMode === 'download'" class="isolation-option">
            <label class="isolation-toggle">
              <input v-model="isolateVersion" type="checkbox" />
              <span class="isolation-text">
                <strong>版本隔离</strong>
                <small>开启后，该版本的存档、模组和配置保存到 instances/&lt;版本ID&gt; 独立目录，不与其他版本互通。默认值可在「设置 → 下载」中修改。</small>
              </span>
            </label>
          </div>

          <!-- 视图一: 加载器列表 -->
          <div v-if="loaderSubview === 'list'" class="loader-options">
            <div
              v-if="loaderDialogMode === 'download'"
              class="loader-option vanilla-option"
              :class="{ active: !selectedLoader }"
              @click="chooseVanillaOnly"
            >
              <img :src="MC_ICONS.grass" alt="" class="mc-icon loader-option-icon" />
              <div class="loader-option-content">
                <div class="loader-option-name">仅原版 (Vanilla)</div>
                <div class="loader-option-desc">不安装任何模组加载器</div>
              </div>
              <i v-if="!selectedLoader" class="pi pi-check loader-check"></i>
            </div>

            <div
              v-for="compat in loaderCompatList"
              :key="compat.loader"
              class="loader-option"
              :class="{
                active: selectedLoader === compat.loader,
                disabled: isLoadingLoaderVersions || !compat.supported || compat.versions.length === 0
              }"
              @click="chooseLoader(compat.loader)"
            >
              <img :src="loaderIcon(compat.loader)" alt="" class="mc-icon loader-option-icon" />
              <div class="loader-option-content">
                <div class="loader-option-name">
                  {{ getLoaderDisplayName(compat.loader) }}
                  <span v-if="isLoadingLoaderVersions" class="loader-tag loader-tag-loading">加载中</span>
                  <span v-else-if="compat.error" class="loader-tag loader-tag-error">获取失败</span>
                  <span v-else-if="!compat.supported" class="loader-tag">{{ compat.reason && compat.reason.includes('暂无可用') ? '无版本' : '不兼容' }}</span>
                  <span v-else-if="compat.versions.length === 0" class="loader-tag">无版本</span>
                  <span v-else class="loader-tag loader-tag-ok">{{ compat.versions.length }} 个版本</span>
                </div>
                <div class="loader-option-desc">
                  <template v-if="isLoadingLoaderVersions || compat.supported">
                    {{ getLoaderDescription(compat.loader) }}
                  </template>
                  <template v-else-if="compat.error">
                    {{ compat.error }}
                  </template>
                  <template v-else>
                    {{ compat.reason || '该 Minecraft 版本不支持此加载器' }}
                  </template>
                </div>
                <div v-if="selectedLoader === compat.loader" class="loader-version-inline">
                  <span class="loader-selected-version">{{ selectedLoaderVersionLabel }}</span>
                  <span class="loader-change-hint">点击可重新选择版本</span>
                </div>
              </div>
              <i v-if="selectedLoader === compat.loader" class="pi pi-check loader-check"></i>
            </div>
          </div>

          <!-- 视图二: 选择加载器版本 -->
          <div v-else class="loader-version-panel">
            <div class="loader-version-head">
              <button class="btn-secondary btn-sm" @click="backToLoaderList">
                <i class="pi pi-arrow-left"></i> 返回
              </button>
              <img
                v-if="versionPickerLoader"
                :src="loaderIcon(versionPickerLoader)"
                alt=""
                class="mc-icon"
              />
              <strong>{{ versionPickerLoader ? getLoaderDisplayName(versionPickerLoader) : '' }} 版本选择</strong>
            </div>
            <div class="loader-version-list">
              <button
                v-for="item in (versionPickerLoader ? (getCompat(versionPickerLoader)?.versions || []) : [])"
                :key="item.version"
                class="loader-version-item"
                :class="{ active: versionPickerSelection === item.version }"
                @click="versionPickerSelection = item.version"
              >
                <span class="loader-version-name">{{ item.display_name || item.version }}</span>
                <span class="loader-version-tag" :class="item.stable ? 'stable' : 'unstable'">
                  {{ item.stable ? '正式版' : '测试版' }}
                </span>
              </button>
            </div>
            <button class="btn-primary loader-version-confirm" :disabled="!versionPickerSelection" @click="confirmLoaderVersion">
              使用该版本
            </button>
          </div>

          <div v-if="isLoadingLoaderVersions" class="loader-loading">
            <i class="pi pi-spin pi-spinner"></i>
            <span>正在获取加载器兼容性与版本列表</span>
          </div>
        </div>
        <div class="modal-footer">
          <button class="btn-secondary" @click="closeLoaderDialog">取消</button>
          <button
            v-if="loaderSubview === 'list'"
            class="btn-primary"
            :disabled="!canStartDownloadWithLoader"
            @click="confirmDownloadWithLoader"
          >
            <i :class="isLoadingLoaderVersions ? 'pi pi-spin pi-spinner' : (loaderDialogMode === 'install' ? 'pi pi-bolt' : 'pi pi-download')"></i>
            <span v-if="isLoadingLoaderVersions">正在加载加载器信息</span>
            <span v-else-if="loaderDialogMode === 'install'">安装{{ selectedLoaderCount > 0 ? ` ${selectedLoaderCount} 个加载器` : '加载器' }}</span>
            <span v-else>下载{{ selectedLoaderCount > 0 ? ` (原版 + ${selectedLoaderCount} 个加载器)` : ' 原版' }}</span>
          </button>
        </div>
      </div>
    </div>

    <!-- 下载进度对话框 -->
    <!-- 注意：点击 overlay 空白区域不会关闭，必须点击 (X) 按钮才能关闭，避免误操作导致下载进度丢失 -->
    <div v-if="downloadProgress && showDownloadProgress" class="modal-overlay modal-overlay-safe">
      <div class="modal download-progress-modal" @click.stop>
        <div class="modal-header">
          <h3>下载中</h3>
          <button class="close-btn" @click="handleCloseDownloadProgress">
            <i class="pi pi-times"></i>
          </button>
        </div>
        <div class="modal-body">
          <div class="download-progress">
            <h4>{{ downloadProgress?.version_id }}</h4>
            <p class="status-text">{{ getStatusText(downloadProgress?.status) }}</p>
            <div class="progress-bar-container">
              <div
                class="progress-bar"
                :style="{ width: progressPercent + '%' }"
              ></div>
            </div>
            <div class="progress-info">
              <span>{{ progressText }}</span>
              <span v-if="downloadProgress?.status === 'downloading'">
                {{ formatSpeed(downloadProgress?.speed) }} | {{ formatEta(downloadProgress?.eta) }}
              </span>
            </div>
            <div class="progress-percentage">
              <span>{{ Math.round(progressPercent) }}%</span>
            </div>
          </div>
        </div>
        <div class="modal-footer" v-if="downloadProgress?.status !== 'completed' && downloadProgress?.status !== 'failed' && downloadProgress?.status !== 'cancelled'">
          <button class="btn-secondary" @click="sendDownloadToBackground">后台下载</button>
          <button class="btn-secondary" @click="cancelCurrentDownload">取消</button>
        </div>
      </div>
    </div>

    <!-- UI-12 修复: 非阻塞 Toast 通知, 替代 alert() -->
    <Transition name="toast">
      <div v-if="toast.show" class="toast-notification" :class="toast.type">
        <i :class="toast.icon"></i>
        <span>{{ toast.message }}</span>
      </div>
    </Transition>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted, watch, reactive, nextTick } from 'vue'
import { useAccountRelogin } from '@/composables/useAccountRelogin'
import { askConfirm } from '@/composables/useConfirm'
import { useRouter } from 'vue-router'
import CrashReportDialog from '@/components/CrashReportDialog.vue'
import { useVersionStore } from '@/stores/version'
import { useAccountStore } from '@/stores/account'
import { useConfigStore } from '@/stores/config'
import { useDownloadCenterStore, type DownloadTask } from '@/stores/downloadCenter'
import { openInternalBrowser } from '@/api/browser'
import {
  fetchVersionManifest,
  downloadVersion as downloadVersionApi,
  downloadVersionWithLoaders as downloadVersionWithLoadersApi,
  setVersionIsolation as apiSetVersionIsolation,
  getVersionLaunchConfig as apiGetVersionLaunchConfig,
  updateVersionLaunchConfig as apiUpdateVersionLaunchConfig,
  setVersionFavorite as apiSetVersionFavorite,
  copyVersion as apiCopyVersion,
  launchOptifineInstaller as apiLaunchOptifineInstaller,
  findOptifineVersions as apiFindOptifineVersions,
  getDownloadProgress,
  getAllDownloadProgress,
  cancelDownload,
  cancelJavaDownload,
  listenToVersionDownloadProgress,
  msaGetAccountToken as apiGetAccountToken,
  generateOfflineUuid as apiGenerateOfflineUuid,
  yggdrasilGetAccountToken as apiGetYggdrasilToken,
  yggdrasilCheckAuthlibInjector as apiCheckAuthlibInjector,
  yggdrasilInstallAuthlibInjector as apiInstallAuthlibInjector,
  fetchModLoaders,
  installModLoader as apiInstallModLoader,
  copyGlobalModsToInstance as apiCopyGlobalModsToInstance,
  openFileDialog,
  openFilesDialog,
  installLocalMod as apiInstallLocalMod,
  saveFileDialog,
  exportVersionArchive as apiExportVersionArchive,
  inspectVersionArchive as apiInspectVersionArchive,
  importVersionArchive as apiImportVersionArchive,
  importModpack,
  getAllMods,
  syncLocalMods,
  stopProcess,
  getRunningProcesses,
  type MinecraftVersion as RemoteMinecraftVersion,
  type ModLoaderType,
  type LoaderCompatibility,
  type ModLoaderSpec,
  type ModpackImportProgress
} from '@/api'
import { listen } from '@tauri-apps/api/event'
import {
  listVersionLogs,
  readVersionLog,
  openVersionLogsDir,
  type VersionLogFile,
} from '@/api/versionLogs'
import { describeModpackProgress } from '@/utils/modpackImport'
import { MC_ICONS, UI_ICONS, loaderIcon, downloadVersionIcon, isAprilFoolsVersion } from '@/utils/mcIcons'
import {
  launchGame,
  launchGameWithChoice,
  getRecommendedJavaForVersion,
  listenToLaunchProgress,
  cancelGameLaunch,
  type LaunchProgress,
  type GameLaunchResult,
  type LaunchOutcome,
  type JavaChoice
} from '@/api/gameLaunch'

const versionStore = useVersionStore()
const accountStore = useAccountStore()
/** 登录有效期到期后的重新登录流程（弹窗由 MainLayout 全局渲染） */
const relogin = useAccountRelogin()
const configStore = useConfigStore()
const downloadCenter = useDownloadCenterStore()
const router = useRouter()

const MODS_INSTANCE_STORAGE_KEY = 'zty_mods_active_instance'

function openVersionMods(version: any) {
  const id = version?.version_id || version?.id
  if (id) versionStore.selectVersion(id)
  const targetInstance = version?.isolated === true && id ? id : 'global'
  try {
    localStorage.setItem(MODS_INSTANCE_STORAGE_KEY, targetInstance)
  } catch {
    void 0
  }
  router.push({ path: '/mods', query: { instance: targetInstance } })
}

function openVersionPage(path: string) {
  router.push(path)
}

const searchQuery = ref('')
const selectedType = ref('all')
const versionToDelete = ref<any>(null)
const isLaunching = ref(false)
// 启动运行序号: 取消后立刻重新启动时, 旧启动的收尾不能覆盖新启动的状态
let launchRunId = 0

// 正在运行的游戏进程: 同一实例只允许运行一个, 并支持一键终止
const runningGame = ref<{ pid: number; versionId: string } | null>(null)
let runningGameTimer: ReturnType<typeof setInterval> | null = null

// 版本卡「更多操作」菜单: 同一时刻只开一个
const cardMenuFor = ref<string | null>(null)

function toggleCardMenu(version: { version_id?: string; id?: string }) {
  const key = version.version_id || version.id || ''
  cardMenuFor.value = cardMenuFor.value === key ? null : key
}

function isMenuOpen(version: { version_id?: string; id?: string }) {
  const key = version.version_id || version.id || ''
  return cardMenuFor.value === key
}

function closeCardMenu() {
  cardMenuFor.value = null
}

function onDocumentClickForMenu(event: MouseEvent) {
  if (!cardMenuFor.value) return
  const el = event.target as HTMLElement | null
  // 点在菜单或「更多」按钮上时保持打开, 其余位置一律关闭
  if (el?.closest('.version-menu') || el?.closest('.more-btn')) return
  closeCardMenu()
}

// UI-12 修复: Toast 通知状态, 替代阻塞 UI 的 alert()
const toast = reactive({
  show: false,
  message: '',
  type: 'error' as 'success' | 'error' | 'info',
  icon: 'pi pi-exclamation-circle'
})
// UI-18 同源修复: 保存 toast 的 setTimeout 返回值, 在组件卸载时清理
let toastTimer: ReturnType<typeof setTimeout> | null = null

function showToast(message: string, type: 'success' | 'error' | 'info' = 'error') {
  toast.message = message
  toast.type = type
  toast.icon = type === 'success' ? 'pi pi-check-circle' : type === 'error' ? 'pi pi-exclamation-circle' : 'pi pi-info-circle'
  toast.show = true
  // UI-18 修复: 清除旧 timer, 保存新 timer id, 避免组件卸载后回调仍执行状态更新
  if (toastTimer) {
    clearTimeout(toastTimer)
  }
  toastTimer = setTimeout(() => {
    toast.show = false
    toastTimer = null
  }, 5000)
}

const cleaningDependencyVersions = ref(false)

async function cleanupDependencyVersions() {
  if (cleaningDependencyVersions.value) return
  cleaningDependencyVersions.value = true
  try {
    const result = await versionStore.cleanupDependencyVersions()
    if (result.removed > 0) {
      showToast(`已清理 ${result.removed} 个无用的前置原版版本`, 'success')
    } else if (result.failed > 0) {
      showToast(`有 ${result.failed} 个前置版本清理失败`)
    } else {
      showToast('没有可清理的无用前置版本', 'info')
    }
  } catch (e) {
    showToast('清理前置版本失败: ' + (e as Error).message)
  } finally {
    cleaningDependencyVersions.value = false
  }
}

/** 刷新运行中的游戏进程 (进程自然退出后自动清除状态) */
async function refreshRunningGame() {
  try {
    const list = await getRunningProcesses()
    if (runningGame.value) {
      const alive = list.find((p: any) => Number(p.pid) === runningGame.value!.pid)
      if (!alive) runningGame.value = null
    } else if (list.length > 0) {
      // 页面刷新后从进程管理器恢复运行状态
      const process = list[0]
      runningGame.value = {
        pid: Number(process.pid),
        versionId: process.version || process.version_id || ''
      }
      startRunningGameWatch()
    }
  } catch {
    // 进程管理器未初始化时忽略
  }
}

function startRunningGameWatch() {
  if (runningGameTimer) return
  runningGameTimer = setInterval(() => void refreshRunningGame(), 5000)
}

/** 终止当前运行中的游戏 */
async function terminateGame() {
  const game = runningGame.value
  if (!game) return
  if (
    !(await askConfirm({
      title: `终止 ${game.versionId} 的游戏进程`,
      message: '游戏会被强制结束，未保存的进度会丢失。',
      confirmText: '终止游戏',
      danger: true
    }))
  ) return
  try {
    await stopProcess(game.pid, 5)
    showToast('已发送终止指令', 'success')
  } catch (e) {
    showToast('终止游戏失败: ' + (e as Error).message)
  } finally {
    runningGame.value = null
  }
}

// 编辑版本对话框
const showEditDialog = ref(false)
const editingVersion = ref<any>(null)
const editForm = ref({
  name: '',
  version_type: 'release',
  notes: '',
  isolated: false,
  // 逐版本启动配置: 空 / null 表示跟随全局设置
  javaPath: '',
  minMemory: null as number | null,
  maxMemory: null as number | null,
  jvmArgs: '',
  windowWidth: null as number | null,
  windowHeight: null as number | null,
  fullscreen: null as boolean | null,
  autoJoinServer: '',
  autoJoinPort: null as number | null,
  preLaunchCommand: ''
})

// 版本设置内单独导入整合包
const isImportingModpack = ref(false)
const versionImportPercent = ref<number | null>(null)
const versionImportStatus = ref('')
const versionImportProgress = computed(() => isImportingModpack.value)

// 版本设置内查看已安装模组
const versionMods = ref<any[]>([])
const versionModsLoading = ref(false)
const isInstallingVersionMods = ref(false)

/** 从本地 .jar 文件给当前编辑的版本安装模组 (支持多选) */
async function installModsForVersion() {
  const version = editingVersion.value
  if (!version) return
  const versionId = version.version_id || version.id || ''
  if (!versionId) return
  const instanceId = version.isolated === true ? versionId : 'global'

  const filePaths = await openFilesDialog('选择模组文件（可多选）', 'jar,jar.disabled')
  if (!filePaths || filePaths.length === 0) return

  isInstallingVersionMods.value = true
  let installed = 0
  const failed: string[] = []
  try {
    for (const filePath of filePaths) {
      try {
        await apiInstallLocalMod(filePath, instanceId)
        installed += 1
      } catch (e) {
        const name = filePath.split(/[\\/]/).pop() || filePath
        failed.push(`${name}: ${(e as Error).message}`)
      }
    }
  } finally {
    isInstallingVersionMods.value = false
  }

  await loadVersionMods(version)
  if (failed.length > 0) {
    showToast(`已安装 ${installed} 个模组，${failed.length} 个失败`, 'error')
  } else {
    showToast(`已安装 ${installed} 个模组`, 'success')
  }
}

/** 加载指定版本实例已安装的模组
 *  未隔离版本的游戏实际读取 <gameDir>/mods, 因此统一按 "global" 查询 */
async function loadVersionMods(version: { version_id?: string; id?: string; isolated?: boolean }) {
  const versionId = version.version_id || version.id || ''
  if (!versionId) {
    versionMods.value = []
    return
  }
  const instanceId = version.isolated === true ? versionId : 'global'
  versionModsLoading.value = true
  try {
    // 先扫描本地 mods 文件夹: 用户可能直接从资源管理器把模组拷进目录,
    // 数据库里还没有对应记录, 不扫描就只会显示启动器安装过的模组.
    await syncLocalMods().catch(() => null)
    const all = await getAllMods()
    versionMods.value = (all || []).filter((m: any) => m.instance_id === instanceId)
  } catch (e) {
    console.error('加载版本模组失败:', e)
    versionMods.value = []
  } finally {
    versionModsLoading.value = false
  }
}

// Java 自动下载确认对话框
const showJavaConfirmDialog = ref(false)
const javaConfirmVersion = ref<any>(null)
const javaConfirmRecommended = ref(17)

// 启动进度相关
const showLaunchProgress = ref(false)
const launchProgress = ref<LaunchProgress | null>(null)
const launchResult = ref<GameLaunchResult | null>(null)
const launchingVersionId = ref('')  // 当前正在启动的版本 ID

// 游戏闪退提示窗口: 只展示原因, 日志通过按钮跳转日志页
const showCrashDialog = ref(false)
const crashTitle = ref('游戏闪退')
const crashReason = ref('')

function goToCrashLogs() {
  showCrashDialog.value = false
  router.push('/logs')
}

// 下载相关
const showDownloadDialog = ref(false)
const showDownloadProgress = ref(false)
const downloadSearchQuery = ref('')
const downloadSelectedType = ref('release')
const remoteVersions = ref<RemoteMinecraftVersion[]>([])
const isLoadingVersions = ref(false)
const downloadProgress = ref<any>(null)
let unlistenDownloadProgress: (() => void) | null = null

// 模组加载器选择相关 (多选模式)
const showLoaderDialog = ref(false)
// 下载对话框中使用远程版本, 补装加载器对话框中使用本地版本记录, 故用宽松类型
const pendingDownloadVersion = ref<any>(null)
const loaderCompatList = ref<LoaderCompatibility[]>([])
const isLoadingLoaderVersions = ref(false)
// 下载时的版本隔离选项 (默认值来自 设置 → 下载)
const isolateVersion = ref(false)
// 下载时自定义实例名称 (可选, 仅写入数据库显示名称)
const downloadDisplayName = ref('')
// 选中的加载器 (单选): null 表示仅下载原版
const selectedLoader = ref<ModLoaderType | null>(null)
const selectedLoaderVersion = ref('')
// 加载器对话框内部视图: list = 加载器列表, versions = 选择加载器版本
const loaderSubview = ref<'list' | 'versions'>('list')
const versionPickerLoader = ref<ModLoaderType | null>(null)
const versionPickerSelection = ref('')
// 对话框用途: download = 下载新版本时选择加载器; install = 给已安装的原版补装加载器
const loaderDialogMode = ref<'download' | 'install'>('download')
// 独立安装加载器进行中 (版本卡片上的按钮显示 loading)
const installingLoader = ref(false)

// 兼容性查询辅助: 找到指定加载器类型的兼容性信息
function getCompat(loader: ModLoaderType): LoaderCompatibility | undefined {
  return loaderCompatList.value.find(c => c.loader === loader)
}

// 是否可以开始下载 (选了加载器则必须选具体版本, 不选加载器则仅下载原版)
const canStartDownloadWithLoader = computed(() => {
  if (!pendingDownloadVersion.value) return false
  // 加载器兼容性信息加载中时禁用下载按钮
  if (isLoadingLoaderVersions.value) return false
  // 安装模式必须选择加载器; 下载模式不选加载器则仅下载原版
  if (loaderDialogMode.value === 'install') {
    return !!selectedLoader.value && !!selectedLoaderVersion.value
  }
  if (!selectedLoader.value) return true
  return !!selectedLoaderVersion.value
})

// 选中的加载器数量 (用于按钮文案)
const selectedLoaderCount = computed(() => (selectedLoader.value ? 1 : 0))

// 加载器显示名映射
function getLoaderDisplayName(loader: ModLoaderType): string {
  const names: Record<ModLoaderType, string> = {
    fabric: 'Fabric',
    forge: 'Forge',
    quilt: 'Quilt',
    neoforge: 'NeoForge'
  }
  return names[loader] || loader
}

// 加载器描述
function getLoaderDescription(loader: ModLoaderType): string {
  const descs: Record<ModLoaderType, string> = {
    fabric: '轻量级，启动快，适合 Mod 开发与 1.14+ 版本',
    forge: '老牌，兼容大量 Mod, 适合 1.13+ 版本',
    quilt: 'Fabric 分支，兼容 Fabric Mod, 提供更多 API',
    neoforge: 'Forge 分支，适合 1.20.1 及 1.20.2+ 版本 (含最新版本), 更活跃'
  }
  return descs[loader] || ''
}

const versionTypes = [
  { label: '全部', value: 'all' },
  { label: '正式版', value: 'release' },
  { label: '快照版', value: 'snapshot' },
  { label: '测试版', value: 'beta' },
]

// 加载器筛选 (第二行过滤按钮)
const loaderFilters: { label: string; value: string; iconImg?: string }[] = [
  { label: '全部加载器', value: 'all' },
  { label: '原版', value: 'vanilla', iconImg: MC_ICONS.grass },
  { label: 'Fabric', value: 'fabric', iconImg: loaderIcon('fabric') },
  { label: 'Forge', value: 'forge', iconImg: loaderIcon('forge') },
  { label: 'Quilt', value: 'quilt', iconImg: loaderIcon('quilt') },
  { label: 'NeoForge', value: 'neoforge', iconImg: loaderIcon('neoforge') },
]
const selectedLoaderFilter = ref('all')

const downloadVersionTypes: { label: string; value: string; iconImg?: string }[] = [
  { label: '正式版', value: 'release', iconImg: MC_ICONS.grass },
  { label: '快照版', value: 'snapshot', iconImg: MC_ICONS.commandBlock },
  { label: '远古版', value: 'old', iconImg: MC_ICONS.cobbleStone },
  { label: '愚人节版', value: 'april_fools', iconImg: MC_ICONS.egg },
  { label: '全部', value: 'all' },
]

const selectedVersion = computed(() => versionStore.selectedVersion)

const duplicateVersionNames = computed(() => {
  const counts = new Map<string, number>()
  for (const v of versionStore.versions) {
    const key = v.name || v.display_id || v.version_id || ''
    counts.set(key, (counts.get(key) || 0) + 1)
  }
  return new Set(
    Array.from(counts.entries())
      .filter(([, count]) => count > 1)
      .map(([key]) => key)
  )
})

const filteredVersions = computed(() => {
  let versions = versionStore.versions

  if (searchQuery.value) {
    const query = searchQuery.value.toLowerCase()
    versions = versions.filter(v =>
      (v.name || v.version_id || '').toLowerCase().includes(query)
    )
  }

  if (selectedType.value !== 'all') {
    versions = versions.filter(v => v.version_type === selectedType.value)
  }

  // 加载器筛选
  if (selectedLoaderFilter.value !== 'all') {
    if (selectedLoaderFilter.value === 'vanilla') {
      // 原版: mod_loader 为空/null/undefined
      versions = versions.filter(v => !v.mod_loader)
    } else {
      // 指定加载器: mod_loader 大小写不敏感匹配
      versions = versions.filter(v => (v.mod_loader || '').toLowerCase() === selectedLoaderFilter.value)
    }
  }

  // 收藏版本置顶, 其余保持原有顺序 (sort 稳定, 不会打乱同组顺序)
  return [...versions].sort(
    (a, b) => Number(b.favorite === true) - Number(a.favorite === true)
  )
})

/** 收藏 / 取消收藏: 写入数据库, 并就地更新本地列表让星标立刻生效 */
async function toggleFavorite(version: any) {
  const versionId = version.version_id || version.id
  if (!versionId) return
  const next = version.favorite !== true
  try {
    const ok = await apiSetVersionFavorite(versionId, next)
    if (!ok) {
      showToast('该版本还没有数据库记录，请先在版本设置里保存一次')
      return
    }
    version.favorite = next
  } catch (e) {
    showToast('收藏失败: ' + (e as Error).message)
  }
}

// 获取版本对应的加载器标签文案 (原版也显示"原版", 加载器版本附带版本号)
function getLoaderTag(version: any): string {
  const ml = (version.mod_loader || '').toLowerCase()
  let name = ''
  if (ml === 'fabric') name = 'Fabric'
  else if (ml === 'forge') name = 'Forge'
  else if (ml === 'quilt') name = 'Quilt'
  else if (ml === 'neoforge') name = 'NeoForge'
  // 通过 inherits_from 识别加载器派生版本 (但未明确识别出类型的)
  else if (version.inherits_from) name = '派生'
  else name = '原版'
  // 带加载器版本号 (如 NeoForge 21.1.80), 让用户一眼看出装了什么
  const loaderVersion = version.mod_loader_version
  return name && loaderVersion && name !== '原版' ? `${name} ${loaderVersion}` : name
}

// 加载器标签的 CSS 类 (各加载器一种颜色)
function getLoaderTagClass(version: any): string {
  const ml = (version.mod_loader || '').toLowerCase()
  if (ml === 'fabric') return 'loader-tag-fabric'
  if (ml === 'forge') return 'loader-tag-forge'
  if (ml === 'quilt') return 'loader-tag-quilt'
  if (ml === 'neoforge') return 'loader-tag-neoforge'
  if (version.inherits_from) return 'loader-tag-derived'
  return 'loader-tag-vanilla'
}

/** 该版本正在下载/安装的任务 (用于卡片展示"正在安装") */
function installingTask(version: any): DownloadTask | undefined {
  const id = `game:${version.version_id}`
  return downloadCenter.tasks.find(
    (task) =>
      task.id === id && (task.status === 'downloading' || task.status === 'paused')
  )
}

function isInstalling(version: any): boolean {
  return !!installingTask(version)
}

function installingLabel(version: any): string {
  const task = installingTask(version)
  if (!task) return ''
  return task.status === 'paused' ? '已暂停' : `正在安装 ${Math.round(task.progress)}%`
}

/**
 * 刷新页面后从后端同步仍在进行中的下载任务.
 * 后端在下载/校验/解压阶段会持续保留任务状态, 这里据此恢复"正在安装"标记.
 */
async function syncActiveDownloads() {
  try {
    const progresses = await getAllDownloadProgress()
    const activeStatuses = ['fetching', 'downloading', 'verifying', 'extracting', 'paused']
    for (const progress of progresses) {
      if (!progress?.version_id || !activeStatuses.includes(progress.status)) continue
      const id = `game:${progress.version_id}`
      if (!downloadCenter.has(id)) {
        downloadCenter.startTask({
          id,
          kind: 'game',
          name: progress.version_id,
          origin: '/versions'
        })
      }
      downloadCenter.updateTask(id, {
        status: progress.status === 'paused' ? 'paused' : 'downloading'
      })
    }
  } catch (e) {
    console.warn('同步下载任务状态失败:', e)
  }
}

// 下载/安装结束后刷新版本列表, 使"正在安装"标记消失并显示最终状态
let activeGameTaskIds: string[] = []
watch(
  () =>
    downloadCenter.tasks
      .filter((task) => task.kind === 'game')
      .map((task) => `${task.id}:${task.status}`)
      .join('|'),
  () => {
    const nowActive = downloadCenter.tasks
      .filter(
        (task) =>
          task.kind === 'game' &&
          (task.status === 'downloading' || task.status === 'paused')
      )
      .map((task) => task.id)
    const ended = activeGameTaskIds.some((id) => !nowActive.includes(id))
    activeGameTaskIds = nowActive
    if (ended) {
      void versionStore.loadVersions()
    }
  },
  { flush: 'post' }
)


const filteredDownloadVersions = computed(() => {
  let versions = remoteVersions.value

  if (downloadSearchQuery.value) {
    const query = downloadSearchQuery.value.toLowerCase()
    versions = versions.filter(v => v.id.toLowerCase().includes(query))
  }

  if (downloadSelectedType.value !== 'all') {
    if (downloadSelectedType.value === 'april_fools') {
      // 愚人节版单独分类 (Mojang 清单里通常标为 snapshot, 按版本 ID 识别)
      return versions.filter(v => isAprilFoolsVersion(v.id))
    }
    // 其他分类不再混入愚人节版
    versions = versions.filter(v => !isAprilFoolsVersion(v.id))
    if (downloadSelectedType.value === 'old') {
      // 远古版包括 old_alpha 和 old_beta
      versions = versions.filter(v => 
        v.type === 'old_alpha' || 
        v.type === 'old_beta' ||
        v.type === 'alpha' || 
        v.type === 'beta'
      )
    } else {
      versions = versions.filter(v => v.type === downloadSelectedType.value)
    }
  }

  return versions
})

const progressPercent = computed(() => {
  if (!downloadProgress.value) {
    return 0
  }
  if (downloadProgress.value.status === 'completed') {
    return 100
  }
  const progress = downloadProgress.value.progress
  const total = downloadProgress.value.total
  if (progress === undefined || total === undefined || total === 0) {
    return 0
  }
  return Math.min(100, Math.max(0, (progress / total) * 100))
})

// 启动进度百分比
const launchProgressPercent = computed(() => {
  return launchProgress.value?.total_progress ?? 0
})

// 启动阶段显示名称
function getLaunchPhaseName(phase: string): string {
  const names: Record<string, string> = {
    'checking_java': '检查 Java',
    'downloading_java': '下载 Java',
    'extracting_java': '解压 Java',
    'preparing_launch': '准备启动',
    'downloading_libraries': '下载库文件',
    'launching': '启动游戏',
    'waiting_for_window': '等待游戏窗口',
    'awaiting_java_choice': '等待选择 Java 获取方式',
    'completed': '完成',
    'error': '错误',
    'cancelled': '已取消'
  }
  return names[phase] || phase
}

const progressText = computed(() => {
  if (!downloadProgress.value) {
    return ''
  }
  if (downloadProgress.value.status === 'completed') {
    return '下载完成'
  }
  if (downloadProgress.value.status === 'idle') {
    return '准备中...'
  }
  if (downloadProgress.value.status === 'fetching') {
    return '获取版本信息...'
  }
  if (downloadProgress.value.status === 'verifying') {
    return '验证中...'
  }
  if (downloadProgress.value.status === 'extracting') {
    return '解压中...'
  }
  if (downloadProgress.value.status === 'installing_loader') {
    return '正在安装模组加载器...'
  }
  if (downloadProgress.value.progress !== undefined && downloadProgress.value.total !== undefined) {
    return `${formatSize(downloadProgress.value.progress)} / ${formatSize(downloadProgress.value.total)}`
  }
  return ''
})

function getVersionClass(type?: string): string {
  const classes: Record<string, string> = {
    release: 'green',
    snapshot: 'blue',
    beta: 'orange',
    old_beta: 'orange',
    alpha: 'gray',
    old_alpha: 'gray',
    old: 'gray',
  }
  return type ? (classes[type] || 'blue') : 'blue'
}

function getVersionTypeLabel(type?: string): string {
  const labels: Record<string, string> = {
    release: '正式版',
    snapshot: '快照版',
    beta: '远古版',
    old_beta: '远古版',
    old: '远古版',
    alpha: '远古版',
    old_alpha: '远古版',
  }
  return type ? (labels[type] || type) : '未知类型'
}

function getStatusText(status: string): string {
  const texts: Record<string, string> = {
    idle: '准备中...',
    fetching: '获取版本信息...',
    downloading: '下载中...',
    verifying: '验证中...',
    extracting: '解压中...',
    installing_loader: '安装模组加载器...',
    completed: '下载完成!',
    failed: '下载失败',
    cancelled: '已取消',
  }
  return texts[status] || status
}

function formatDate(date?: string): string {
  if (!date) return ''
  return new Date(date).toLocaleDateString('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  })
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return bytes + ' B'
  if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + ' KB'
  return (bytes / (1024 * 1024)).toFixed(1) + ' MB'
}

function formatSpeed(bytesPerSec: number): string {
  return formatSize(bytesPerSec) + '/s'
}

function formatEta(seconds: number): string {
    if (seconds < 60) return `${seconds}s`;
    if (seconds < 3600) return `${Math.floor(seconds / 60)}m`;
    return `${Math.floor(seconds / 3600)}h`;
}

function selectVersion(version: any) {
  versionStore.selectVersion(version.version_id)
}

// Bug-063 修复: 生成离线账号的 UUID（基于用户名）
// 使用后端 md-5 crate 计算标准 UUID v3 (MD5 名称哈希),
// 替代原先的简单 hash 实现 (不符合 Minecraft 离线账号规范).
async function generateOfflineUUID(username: string): Promise<string> {
  return await apiGenerateOfflineUuid(username)
}

async function launchVersion(version: any) {
  if (isLaunching.value) return

  // 同一实例只允许运行一个游戏进程
  if (runningGame.value) {
    if (runningGame.value.versionId === version.version_id) {
      showToast(`版本 ${version.version_id} 已在运行，请先终止游戏`)
    } else {
      showToast(`已有游戏在运行（${runningGame.value.versionId}），请先终止后再启动`)
    }
    return
  }

  try {
    isLaunching.value = true
    // 同步选中版本: 模组页据此决定默认实例 (隔离版本会打开自己的 mods 目录),
    // 否则点卡片上的启动按钮不会改变选中项, 模组页会停留在上一个版本/全局.
    versionStore.selectVersion(version.version_id)

    console.log('正在启动版本:', version)

    // 获取选中的账号
    // Bug F-12 修复(方案B): 统一使用 accountStore.activeAccount, 替代 is_selected 字段
    const selectedAccount = accountStore.activeAccount

    // 登录有效期校验: 正版/皮肤站账号到期后必须先重新登录一次
    // (放在 isLaunching 置 true 之前做, 这样用户取消时不会停留在"启动中"状态)
    const canContinue = await relogin.ensureSession(selectedAccount)
    if (!canContinue) {
      isLaunching.value = false
      showToast('账号未重新登录，已取消启动')
      return
    }

    const username = selectedAccount?.username || 'Player'

    // 获取账号的 UUID, access_token, 以及 authlib-injector 参数
    const { uuid, accessToken, authlibInjectorArgs } = await getAccountAuth(selectedAccount)

    // 获取游戏目录（从配置获取）
    const gameDir = configStore.config?.game?.gameDirectory || configStore.config?.game?.game_directory || '.minecraft'

    // 获取推荐 Java 版本
    const recommendedJava = await getRecommendedJavaForVersion(version.version_id)
    javaConfirmRecommended.value = recommendedJava
    javaConfirmVersion.value = version

    // 1. 预检：检查 ZTY 目录是否有匹配 Java
    // 注意：后端 launch_game 严格只检查 ZTY 目录，所以这里先尝试启动
    // 如果后端返回 needs_java_choice=true，再弹窗让用户选择获取方式
    await doLaunchGame(version.version_id, username, gameDir, undefined, uuid, accessToken, authlibInjectorArgs)

  } catch (e) {
    console.error('启动失败:', e)
    showToast('启动失败: ' + (e as Error).message)
    isLaunching.value = false
    showLaunchProgress.value = false
  }
}

/**
 * 获取账号认证信息 (UUID + access_token + authlib-injector 参数)
 * 支持离线 / 微软 / Yggdrasil 皮肤站三种账号类型
 */
async function getAccountAuth(acc: any): Promise<{
  uuid: string | null
  accessToken: string | null
  authlibInjectorArgs: string[] | null
}> {
  if (!acc) {
    return { uuid: null, accessToken: null, authlibInjectorArgs: null }
  }

  const accountType = acc.account_type || 'offline'

  // 获取皮肤站互通配置
  const skinCfg = configStore.config?.skin || {}
  const skinEnabled = skinCfg.authlib_injector_enabled !== false

  if (accountType === 'offline') {
    // 离线账号：生成离线 UUID，使用占位符 access_token
    const uuid = await generateOfflineUUID(acc.username || 'Player')
    let authlibInjectorArgs: string[] | null = null
    // 皮肤开关开启时, 离线账号自动注入 authlib-injector 代理
    if (skinEnabled) {
      const offlineSkinServerUrl = skinCfg.offline_skin_server_url || 'https://littleskin.cn'
      const jarInstalled = await apiCheckAuthlibInjector()
      if (jarInstalled) {
        const token = await apiGetYggdrasilToken(offlineSkinServerUrl, uuid).catch(() => null)
        if (token?.authlib_injector_jar) {
          authlibInjectorArgs = buildAuthlibInjectorArgs(
            token.authlib_injector_jar,
            token.server_url,
            token.prefetched_metadata
          )
        }
      }
    }
    return { uuid, accessToken: 'offline_token', authlibInjectorArgs }
  }

  if (accountType === 'microsoft') {
    // 微软正版账号：从后端安全获取令牌（自动刷新过期的令牌）
    const tokenInfo = await apiGetAccountToken(acc.uuid)
    if (tokenInfo) {
      return { uuid: tokenInfo.uuid, accessToken: tokenInfo.access_token, authlibInjectorArgs: null }
    }
    throw new Error('获取微软账号令牌失败，请重新登录')
  }

  if (accountType === 'yggdrasil' && acc.server_url) {
    if (!skinEnabled) {
      // 皮肤开关关闭, 仅获取令牌不注入代理
      const token = await apiGetYggdrasilToken(acc.server_url, acc.uuid)
      return {
        uuid: token?.uuid || null,
        accessToken: token?.access_token || null,
        authlibInjectorArgs: null
      }
    }
    // 皮肤站账号: 获取令牌 + authlib-injector 参数
    let token = await apiGetYggdrasilToken(acc.server_url, acc.uuid)
    if (!token) {
      throw new Error('获取皮肤站账号令牌失败，请重新登录')
    }
    if (!token.authlib_injector_jar) {
      // 后端已尝试过一次自动安装, 失败时再显式安装一次并把失败原因反馈给用户
      const install = await apiInstallAuthlibInjector().catch(() => null)
      if (install?.success) {
        token = await apiGetYggdrasilToken(acc.server_url, acc.uuid)
      }
      if (!token?.authlib_injector_jar) {
        throw new Error(
          'authlib-injector 自动下载失败：' +
            (install?.message || '请检查网络后重试，或在账号页手动安装')
        )
      }
    }
    const args = buildAuthlibInjectorArgs(
      token.authlib_injector_jar,
      token.server_url,
      token.prefetched_metadata
    )
    return {
      uuid: token.uuid,
      accessToken: token.access_token,
      authlibInjectorArgs: args
    }
  }

  // 其他正版账号：使用账号存储的信息
  return {
    uuid: acc.uuid || null,
    accessToken: (acc as any)?.access_token || null,
    authlibInjectorArgs: null
  }
}

/**
 * 构建 authlib-injector JVM 参数
 * - -javaagent:<jar>=<server_url>  注入 authlib-injector 并指定目标皮肤站
 * - -Dauthlibinjector.yggdrasil.prefetched=<metadata>  预取的服务器元数据 (Base64)
 *   避免每次启动都向皮肤站请求元数据
 */
function buildAuthlibInjectorArgs(
  jarPath: string,
  serverUrl: string,
  prefetchedMetadata: string | null
): string[] {
  const args: string[] = [`-javaagent:${jarPath}=${serverUrl}`]
  if (prefetchedMetadata) {
    args.push(`-Dauthlibinjector.yggdrasil.prefetched=${prefetchedMetadata}`)
  }
  return args
}

// 执行游戏启动（实际启动逻辑）
// 如果返回 needs_java_choice=true，调用方应展示 Java 选择弹窗
async function doLaunchGame(
  versionId: string,
  username: string,
  gameDir: string,
  javaChoice?: JavaChoice,
  uuid?: string | null,
  accessToken?: string | null,
  authlibInjectorArgs?: string[] | null
): Promise<LaunchOutcome | null> {
  showLaunchProgress.value = true
  launchProgress.value = null
  launchResult.value = null
  launchingVersionId.value = versionId  // 保存当前启动的版本 ID
  const myRunId = ++launchRunId

  // 注册到全局下载中心: 用户点击"最小化到后台"后由 Z 悬浮窗继续展示启动进度.
  // hiddenUntilBackground=true 保证弹窗可见时不重复出现悬浮窗.
  const launchTaskId = `launch:${versionId}`
  downloadCenter.startTask({
    id: launchTaskId,
    kind: 'launch',
    name: versionId,
    origin: '/versions',
    hiddenUntilBackground: true
  })

  // Bug F-03 修复(方案B): 不在此处释放 isLaunching, 保持 true 直到启动完成
  // Java 弹窗按钮交互不受 isLaunching 影响 (confirmJavaChoice 直接调用 doLaunchGame)
  // 这样可防止用户在启动过程中点击其他版本的启动按钮导致并发启动

  // 设置进度监听
  const unlisten = listenToLaunchProgress((progress: LaunchProgress) => {
    launchProgress.value = progress
    console.log('启动进度:', progress.phase, progress.total_progress.toFixed(1) + '%', progress.message)

    const task = downloadCenter.tasks.find((t) => t.id === launchTaskId)
    if (!task) return
    if (progress.phase === 'cancelled') {
      downloadCenter.finishTask(launchTaskId, 'cancelled')
    } else if (progress.phase === 'error') {
      downloadCenter.finishTask(launchTaskId, 'failed', progress.message)
    } else if (task.status === 'downloading') {
      downloadCenter.updateTask(launchTaskId, {
        progress: progress.total_progress,
        detail: progress.message
      })
    }
  })

  try {
    const outcome: LaunchOutcome = javaChoice
      ? await launchGameWithChoice(
          versionId,
          username,
          gameDir,
          javaChoice,
          undefined, // onProgress
          undefined, // autoDownloadJava
          undefined, // preferredDistribution
          uuid ?? null,
          accessToken ?? null,
          authlibInjectorArgs ?? null
        )
      : await launchGame(
          versionId,
          username,
          gameDir,
          undefined, // onProgress
          undefined, // autoDownloadJava
          undefined, // preferredDistribution
          uuid ?? null,
          accessToken ?? null,
          authlibInjectorArgs ?? null
        )

    // 处理 needs_java_choice
    if (outcome.needs_java_choice) {
      console.log('[Launch] 后端要求选择 Java 获取方式, required_java=', outcome.required_java)
      if (outcome.required_java) {
        javaConfirmRecommended.value = outcome.required_java
      }
      // 启动流程暂停, 移除启动任务; 用户确认 Java 方式后会重新注册
      downloadCenter.dismiss(launchTaskId)
      // 关闭进度条窗口，只展示 Java 选择窗口（避免遮挡）
      showLaunchProgress.value = false
      showJavaConfirmDialog.value = true
      return outcome
    }

    // 启动成功
    if (outcome.result) {
      launchResult.value = outcome.result
      if (outcome.result.success) {
        console.log('游戏启动成功, PID:', outcome.result.pid)
        // 记录运行中的进程, 用于阻止同实例重复启动并提供终止入口
        if (outcome.result.pid) {
          runningGame.value = { pid: outcome.result.pid, versionId }
          startRunningGameWatch()
        }
        downloadCenter.finishTask(launchTaskId, 'completed')
      } else {
        showToast('启动失败: ' + (outcome.result.error_message || outcome.error || '未知错误'))
        downloadCenter.finishTask(
          launchTaskId,
          'failed',
          outcome.result.error_message || outcome.error || '启动失败'
        )
      }
      // 关闭进度框
      setTimeout(() => {
        showLaunchProgress.value = false
        launchingVersionId.value = ''
      }, 2000)
    } else if (outcome.error) {
      // 用户主动取消启动: 不展示失败提示, 直接结束本次启动流程
      if (outcome.error === '启动已取消') {
        downloadCenter.finishTask(launchTaskId, 'cancelled')
        showLaunchProgress.value = false
        launchingVersionId.value = ''
        return outcome
      }
      // 启动失败: 同步更新悬浮窗中的任务状态
      downloadCenter.finishTask(launchTaskId, 'failed', outcome.error)
      // 启动失败，展示错误
      const errMsg = outcome.error
      console.error('[Launch] 启动失败:', errMsg)

      // 游戏闪退 / 进程异常退出: 后端只返回原因, 用窗口展示, 日志交给「查看日志」按钮
      const crashMatch = /^(游戏闪退|游戏启动失败)[：:]\s*([\s\S]+)$/.exec(errMsg)
      if (crashMatch) {
        crashTitle.value = crashMatch[1]
        crashReason.value = crashMatch[2].trim()
        showLaunchProgress.value = false
        launchingVersionId.value = ''
        showCrashDialog.value = true
        launchResult.value = {
          success: false,
          pid: null,
          java_path: '',
          java_version: 0,
          error_message: crashReason.value,
          log_file: ''
        }
        return outcome
      }

      // 根据错误类型给出友好的中文提示
      let displayMsg = '启动失败'
      if (errMsg.includes('下载失败') || errMsg.includes('无法访问')) {
        displayMsg = 'Java 下载失败：' + errMsg
      } else if (errMsg.includes('解压') || errMsg.includes('extract')) {
        displayMsg = 'Java 解压失败：' + errMsg
      } else if (errMsg.includes('验证') || errMsg.includes('validate')) {
        displayMsg = 'Java 验证失败：' + errMsg
      } else if (errMsg.includes('网络') || errMsg.includes('network')) {
        displayMsg = '网络错误：' + errMsg
      } else {
        displayMsg = '启动失败：' + errMsg
      }
      showToast(displayMsg)
      launchResult.value = {
        success: false,
        pid: null,
        java_path: '',
        java_version: 0,
        error_message: errMsg,
        log_file: ''
      }
      setTimeout(() => {
        showLaunchProgress.value = false
        launchingVersionId.value = ''
      }, 100)
    }
    return outcome
  } catch (e) {
    console.error('启动异常:', e)
    downloadCenter.finishTask(launchTaskId, 'failed', (e as Error).message)
    showToast('启动异常: ' + (e as Error).message)
    showLaunchProgress.value = false
    launchingVersionId.value = ''
    return null
  } finally {
    unlisten()
    if (launchRunId === myRunId) {
      isLaunching.value = false
    }
  }
}

// 用户选择 Java 获取方式
async function confirmJavaChoice(choice: JavaChoice) {
  if (!javaConfirmVersion.value) return

  showJavaConfirmDialog.value = false
  const version = javaConfirmVersion.value
  // Bug F-12 修复(方案B): 统一使用 accountStore.activeAccount
  const selectedAccount = accountStore.activeAccount
  const username = selectedAccount?.username || 'Player'
  const gameDir = configStore.config?.game?.gameDirectory || configStore.config?.game?.game_directory || '.minecraft'

  // 获取账号的 UUID, access_token, 以及 authlib-injector 参数
  let uuid: string | null = null
  let accessToken: string | null = null
  let authlibInjectorArgs: string[] | null = null

  try {
    const auth = await getAccountAuth(selectedAccount)
    uuid = auth.uuid
    accessToken = auth.accessToken
    authlibInjectorArgs = auth.authlibInjectorArgs
  } catch (e) {
    showToast((e as Error).message || '获取账号令牌失败')
    return
  }

  // 清空确认状态
  javaConfirmVersion.value = null

  // 使用用户的选择继续启动
  const outcome = await doLaunchGame(version.version_id, username, gameDir, choice, uuid, accessToken, authlibInjectorArgs)

  // 如果用户选了"扫描系统"但系统也没有，doLaunchGame 内部会自动下载（后端逻辑），
  // 所以这里一般不会再 needs_java_choice=true。
  // 但为了健壮性，重复出现时再展示一次弹窗。
  if (outcome?.needs_java_choice) {
    showJavaConfirmDialog.value = true
    javaConfirmVersion.value = version
  }
}

// 用户取消 Java 获取方式选择
async function cancelAutoDownloadJava() {
  // 如果有 Java 下载正在进行，取消它
  try {
    await cancelJavaDownload()
  } catch (e) {
    console.warn('取消 Java 下载失败:', e)
  }
  showJavaConfirmDialog.value = false
  javaConfirmVersion.value = null
  launchRunId++
  isLaunching.value = false
  showLaunchProgress.value = false
  launchingVersionId.value = ''
}

// Bug F-13 修复(方案B): 明确的取消/最小化选项
// 关闭进度对话框并取消后端启动流程
async function closeLaunchProgress() {
  // 先让旧启动的收尾失效, 允许用户马上重新启动
  launchRunId++
  try {
    await cancelGameLaunch()
    console.log('[Launch] 已调用 cancelGameLaunch 取消后端启动')
  } catch (e) {
    console.warn('[Launch] 取消后端启动失败:', e)
  }
  // 启动任务与 Java 下载任务同步结束
  if (launchingVersionId.value) {
    downloadCenter.finishTask(`launch:${launchingVersionId.value}`, 'cancelled')
  }
  showLaunchProgress.value = false
  isLaunching.value = false
  launchingVersionId.value = ''
  launchProgress.value = null
  const javaTask = downloadCenter.tasks.find(
    (task) => task.id === 'java:runtime' && task.status === 'downloading'
  )
  if (javaTask) downloadCenter.finishTask('java:runtime', 'cancelled')
}

// 最小化到后台: 隐藏对话框但继续启动
function minimizeLaunchProgress() {
  showLaunchProgress.value = false
  // 启动任务与 Java 下载任务转入后台, 由右下角 Z 悬浮窗继续显示进度
  if (launchingVersionId.value) {
    downloadCenter.setBackground(`launch:${launchingVersionId.value}`)
  }
  const javaTask = downloadCenter.tasks.find(
    (task) => task.id === 'java:runtime' && task.status === 'downloading'
  )
  if (javaTask) downloadCenter.setBackground(javaTask.id)
  showToast('已转入后台，可在右下角 Z 悬浮窗查看启动进度', 'info')
  console.log('[Launch] 进度对话框已最小化到后台, 后端继续启动')
}

// ===== OptiFine 安装 =====
const showOptifineDialog = ref(false)
const optifineWorking = ref(false)
const optifineStatus = ref('')
const optifineStatusType = ref<'info' | 'success' | 'error'>('info')
const optifineForm = reactive({ installerPath: '', mcVersion: '', javaPath: '' })
let optifinePollTimer: ReturnType<typeof setInterval> | null = null

const optifineStatusClass = computed(() => `status-${optifineStatusType.value}`)
const optifineStatusIcon = computed(() => {
  if (optifineStatusType.value === 'success') return 'pi pi-check-circle'
  if (optifineStatusType.value === 'error') return 'pi pi-exclamation-circle'
  return 'pi pi-info-circle'
})

function parseOptifineMcVersion(fileName: string): string {
  const match = /^OptiFine_([0-9][0-9._]*)_/i.exec(fileName)
  return match ? match[1] : ''
}

function openOptifineDialog() {
  showOptifineDialog.value = true
  optifineStatus.value = ''
  optifineStatusType.value = 'info'
}

function closeOptifineDialog() {
  if (optifineWorking.value) return
  stopOptifinePoll()
  showOptifineDialog.value = false
}

function stopOptifinePoll() {
  if (optifinePollTimer) {
    clearInterval(optifinePollTimer)
    optifinePollTimer = null
  }
}

async function chooseOptifineInstaller() {
  try {
    const path = await openFileDialog('选择 OptiFine 官方安装器', 'jar')
    if (!path) return
    optifineForm.installerPath = path
    const fileName = path.split(/[\\/]/).pop() || ''
    optifineForm.mcVersion = parseOptifineMcVersion(fileName)
    optifineStatus.value = optifineForm.mcVersion
      ? `已选择安装器，识别到 Minecraft ${optifineForm.mcVersion}`
      : ''
    optifineStatusType.value = 'info'
  } catch (e) {
    showToast('选择安装器失败: ' + (e as Error).message)
  }
}

async function chooseOptifineJava() {
  try {
    const path = await openFileDialog('选择 Java 可执行文件', 'exe')
    if (path) optifineForm.javaPath = path
  } catch (e) {
    showToast('选择 Java 失败: ' + (e as Error).message)
  }
}

function openOptifineSite() {
  void openInternalBrowser('https://optifine.net/downloads', 'OptiFine 下载')
}

async function startOptifineInstall() {
  if (optifineWorking.value) return
  if (!optifineForm.installerPath) {
    optifineStatus.value = '请先选择 OptiFine 官方安装器'
    optifineStatusType.value = 'error'
    return
  }

  try {
    optifineWorking.value = true
    optifineStatusType.value = 'info'
    optifineStatus.value = '正在启动安装器...'
    const before = new Set(await apiFindOptifineVersions())
    const result = await apiLaunchOptifineInstaller(
      optifineForm.installerPath,
      optifineForm.javaPath.trim() || null
    )
    optifineForm.mcVersion = result.mc_version
    optifineForm.javaPath = result.java_path
    optifineStatus.value = '安装器已启动。请在弹出的窗口中点击 Install，安装完成后会自动识别新版本。'

    const startedAt = Date.now()
    stopOptifinePoll()
    optifinePollTimer = setInterval(async () => {
      try {
        const current = await apiFindOptifineVersions()
        const fresh = current.filter((name) => !before.has(name))
        if (fresh.length > 0) {
          stopOptifinePoll()
          await versionStore.loadVersions()
          optifineStatusType.value = 'success'
          optifineStatus.value = `安装完成：${fresh.join('、')}`
          optifineWorking.value = false
          showToast('OptiFine 安装完成', 'success')
        } else if (Date.now() - startedAt > 5 * 60 * 1000) {
          stopOptifinePoll()
          optifineWorking.value = false
          optifineStatusType.value = 'info'
          optifineStatus.value = '等待超时。如果安装器仍在运行，完成安装后关闭本窗口并点击「刷新」即可看到新版本。'
        }
      } catch (e) {
        stopOptifinePoll()
        optifineWorking.value = false
        optifineStatusType.value = 'error'
        optifineStatus.value = '检测安装结果失败: ' + (e as Error).message
      }
    }, 2000)
  } catch (e) {
    optifineWorking.value = false
    optifineStatusType.value = 'error'
    optifineStatus.value = '启动安装器失败: ' + (e as Error).message
  }
}

// 复制版本
const showCopyDialog = ref(false)
const isCopying = ref(false)
const copySourceVersion = ref<any>(null)
const copyForm = reactive({
  sourceName: '',
  newName: '',
  copyInstanceData: false
})

function openCopyDialog(version: any) {
  copySourceVersion.value = version
  copyForm.sourceName = version.name || version.display_id || version.version_id || ''
  copyForm.newName = `${version.display_id || version.version_id || version.id}-副本`
  copyForm.copyInstanceData = version.isolated === true
  showCopyDialog.value = true
}

function closeCopyDialog() {
  if (isCopying.value) return
  showCopyDialog.value = false
  copySourceVersion.value = null
}

async function doCopyVersion() {
  if (isCopying.value) return
  const source = copySourceVersion.value
  const versionId = source?.version_id || source?.id
  if (!versionId) return
  const newName = copyForm.newName.trim()
  if (!newName) {
    showToast('请填写新版本名称')
    return
  }
  if (newName === versionId) {
    showToast('新版本名称不能与原版本相同')
    return
  }
  try {
    isCopying.value = true
    await apiCopyVersion(versionId, newName, copyForm.copyInstanceData)
    await versionStore.loadVersions()
    showToast(`已复制为 ${newName}`, 'success')
    showCopyDialog.value = false
    copySourceVersion.value = null
  } catch (e) {
    showToast('复制失败: ' + (e as Error).message)
  } finally {
    isCopying.value = false
  }
}

// 版本设置分页: general = 通用, launch = 启动设置, mods = 模组管理, logs = 日志查看
const editTab = ref<'general' | 'launch' | 'mods' | 'logs'>('general')

// ===== 版本日志查看 =====
const versionLogFiles = ref<VersionLogFile[]>([])
const versionLogSelected = ref('')
const versionLogContent = ref('')
const versionLogsLoading = ref(false)
const versionLogError = ref('')
const logContentBox = ref<HTMLElement | null>(null)
let versionLogTimer: ReturnType<typeof setInterval> | null = null

function currentEditVersionId(): string {
  return editingVersion.value?.version_id || editingVersion.value?.id || ''
}

function scrollVersionLog() {
  void nextTick(() => {
    if (logContentBox.value) logContentBox.value.scrollTop = logContentBox.value.scrollHeight
  })
}

async function loadVersionLogs() {
  const id = currentEditVersionId()
  if (!id) return
  versionLogsLoading.value = true
  versionLogError.value = ''
  try {
    versionLogFiles.value = await listVersionLogs(id)
    if (!versionLogFiles.value.length) {
      versionLogSelected.value = ''
      versionLogContent.value = ''
      return
    }
    const keep = versionLogFiles.value.find((f) => f.name === versionLogSelected.value)
    const target = keep || versionLogFiles.value.find((f) => f.is_latest) || versionLogFiles.value[0]
    await selectVersionLog(target.name)
  } catch (e) {
    versionLogError.value = (e as Error).message
  } finally {
    versionLogsLoading.value = false
  }
}

async function selectVersionLog(name: string) {
  const id = currentEditVersionId()
  if (!id) return
  versionLogSelected.value = name
  versionLogError.value = ''
  try {
    versionLogContent.value = await readVersionLog(id, name)
    scrollVersionLog()
  } catch (e) {
    versionLogContent.value = ''
    versionLogError.value = (e as Error).message
  }
}

function startVersionLogAutoRefresh() {
  stopVersionLogAutoRefresh()
  versionLogTimer = setInterval(async () => {
    if (editTab.value !== 'logs') return
    if (!versionLogSelected.value.toLowerCase().includes('latest')) return
    const id = currentEditVersionId()
    if (!id) return
    try {
      versionLogContent.value = await readVersionLog(id, versionLogSelected.value)
      scrollVersionLog()
    } catch {
      // 日志文件尚未生成时忽略
    }
  }, 2000)
}

function stopVersionLogAutoRefresh() {
  if (versionLogTimer) {
    clearInterval(versionLogTimer)
    versionLogTimer = null
  }
}

function setEditTab(tab: 'general' | 'launch' | 'mods' | 'logs') {
  editTab.value = tab
  if (tab === 'logs') {
    void loadVersionLogs()
    startVersionLogAutoRefresh()
  } else {
    stopVersionLogAutoRefresh()
  }
}

async function openLogsDir() {
  const id = currentEditVersionId()
  if (!id) return
  try {
    await openVersionLogsDir(id)
  } catch (e) {
    showToast('打开日志目录失败: ' + (e as Error).message)
  }
}

function formatLogSize(size: number): string {
  if (size < 1024) return `${size} B`
  if (size < 1024 * 1024) return `${(size / 1024).toFixed(0)} KB`
  return `${(size / 1024 / 1024).toFixed(1)} MB`
}

function editVersion(version: any) {
  editingVersion.value = version
  editTab.value = 'general'
  // 重置日志查看状态
  stopVersionLogAutoRefresh()
  versionLogFiles.value = []
  versionLogSelected.value = ''
  versionLogContent.value = ''
  versionLogError.value = ''
  editForm.value = {
    name: version.name || version.version_id || '',
    version_type: version.version_type || version.type || 'release',
    notes: (version as any).notes || '',
    isolated: version.isolated === true,
    javaPath: '',
    minMemory: null,
    maxMemory: null,
    jvmArgs: '',
    windowWidth: null,
    windowHeight: null,
    fullscreen: null,
    autoJoinServer: '',
    autoJoinPort: null,
    preLaunchCommand: ''
  }
  isImportingModpack.value = false
  versionImportPercent.value = null
  versionImportStatus.value = ''
  versionMods.value = []
  void loadVersionMods(version)
  void loadVersionLaunchConfig(version)
  showEditDialog.value = true
}

/** 读取该版本的独立启动配置, 填充到版本设置表单 */
async function loadVersionLaunchConfig(version: any) {
  const versionId = version.version_id || version.id
  if (!versionId) return
  try {
    const config = await apiGetVersionLaunchConfig(versionId)
    // 用户可能在读取返回前就关闭了对话框, 这里用当前编辑版本做一次校验
    const stillSame = (editingVersion.value?.version_id || editingVersion.value?.id) === versionId
    if (!stillSame) return
    editForm.value.javaPath = config.java_path || ''
    editForm.value.minMemory = config.min_memory
    editForm.value.maxMemory = config.max_memory
    editForm.value.jvmArgs = config.jvm_args || ''
    editForm.value.windowWidth = config.window_width
    editForm.value.windowHeight = config.window_height
    editForm.value.fullscreen = config.fullscreen
    editForm.value.autoJoinServer = config.auto_join_server || ''
    editForm.value.autoJoinPort = config.auto_join_port
    editForm.value.preLaunchCommand = config.pre_launch_command || ''
  } catch (e) {
    console.warn('读取版本启动配置失败:', e)
  }
}

/** 版本设置: 选择自定义 Java 可执行文件 */
async function chooseVersionJava() {
  try {
    const path = await openFileDialog('选择 Java 可执行文件', 'exe')
    if (path) editForm.value.javaPath = path
  } catch (e) {
    showToast('选择 Java 文件失败: ' + (e as Error).message)
  }
}

// 整版本导出 / 导入
const isImportingVersion = ref(false)
const exportingVersionId = ref('')

/** 导出一个完整版本 (版本文件 + 模组 + 配置) */
async function exportVersionArchive(version: any) {
  const versionId = version.version_id || version.id
  if (!versionId || exportingVersionId.value) return

  const safeName = String(version.name || versionId).replace(/[\\/:*?"<>|]/g, '_')
  try {
    const exportPath = await saveFileDialog('导出整版本', `${safeName}.ztyversion.zip`, 'zip')
    if (!exportPath) return

    exportingVersionId.value = versionId
    const saved = await apiExportVersionArchive(
      versionId,
      exportPath,
      version.isolated === true,
      version.name || versionId
    )
    showToast(`版本已导出到 ${saved}`, 'success')
  } catch (e) {
    console.error('导出整版本失败:', e)
    showToast('导出失败: ' + (e as Error).message)
  } finally {
    exportingVersionId.value = ''
  }
}

/** 从归档导入一个完整版本 (不覆盖已有版本) */
async function importVersionArchive() {
  if (isImportingVersion.value) return

  try {
    const filePath = await openFileDialog('选择版本归档', 'zip')
    if (!filePath) return

    // 先读取元信息, 目标版本已存在时直接提示, 避免解压一半才发现冲突
    const info = await apiInspectVersionArchive(filePath)
    if (info.exists) {
      showToast(`版本 ${info.version_id} 已存在，请先在版本管理中删除它再导入`)
      return
    }

    const ok = await askConfirm({
      title: `导入版本「${info.name || info.version_id}」`,
      message:
        `版本 ID: ${info.version_id}\n` +
        `隔离状态: ${info.isolated ? `已隔离（模组/配置写入 instances/${info.version_id}）` : '未隔离（模组/配置写入全局目录，同名文件会跳过）'}\n\n` +
        '导入不会覆盖已有版本，也不会覆盖已存在的模组文件。',
      confirmText: '导入版本'
    })
    if (!ok) return

    isImportingVersion.value = true
    const result = await apiImportVersionArchive(filePath)
    await versionStore.loadVersions()
    showToast(
      `版本 ${result.version_id} 导入完成，共恢复 ${result.files_restored} 个版本文件`,
      'success'
    )
  } catch (e) {
    console.error('导入版本失败:', e)
    showToast('导入失败: ' + (e as Error).message)
  } finally {
    isImportingVersion.value = false
  }
}

/** 版本设置: 把整合包导入到当前正在编辑的版本实例 */
async function importModpackForVersion() {
  if (!editingVersion.value || isImportingModpack.value) return
  const versionId = editingVersion.value.version_id || editingVersion.value.id
  if (!versionId) {
    showToast('无法获取版本 ID, 导入已取消')
    return
  }

  try {
    const filePath = await openFileDialog('选择整合包文件', 'zip,mrpack')
    if (!filePath) return

    const includeOptional = await askConfirm({
      title: '是否安装可选模组',
      message: '整合包里可能带有「可选」标记的模组，只装必需项会更稳。',
      confirmText: '包含可选模组',
      cancelText: '仅装必需模组'
    })

    isImportingModpack.value = true
    versionImportPercent.value = null
    versionImportStatus.value = '正在解析整合包...'

    const unlisten = await listen<ModpackImportProgress>('modpack_import_progress', (e) => {
      const payload = e.payload
      if (!payload) return
      const view = describeModpackProgress(payload)
      if (view.percent !== null) versionImportPercent.value = view.percent
      if (view.text) versionImportStatus.value = view.text
    })

    try {
      const result = await importModpack(filePath, versionId, includeOptional)
      const installed = result?.mods_installed ?? 0
      const errors = Array.isArray(result?.errors) ? result.errors : []
      versionImportPercent.value = 100
      versionImportStatus.value = errors.length > 0
        ? `导入完成: 安装 ${installed} 个模组, ${errors.length} 个文件失败`
        : `导入完成: 安装 ${installed} 个模组`
      showToast(versionImportStatus.value, 'success')
      void loadVersionMods(editingVersion.value || { version_id: versionId })
      window.dispatchEvent(new CustomEvent('zty-modpack-imported', { detail: { instanceId: versionId } }))
    } finally {
      unlisten()
      setTimeout(() => {
        isImportingModpack.value = false
        versionImportPercent.value = null
        versionImportStatus.value = ''
      }, 2000)
    }
  } catch (e) {
    console.error('导入整合包失败:', e)
    versionImportPercent.value = null
    versionImportStatus.value = `导入失败: ${(e as Error).message}`
    isImportingModpack.value = false
    showToast(versionImportStatus.value)
  }
}

async function saveEdit() {
  if (!editingVersion.value) return

  try {
    const original = editingVersion.value
    const versionId = original.version_id || original.id
    const isolationChanged = editForm.value.isolated !== (original.isolated === true)
    const metadataChanged =
      editForm.value.name !== (original.name || original.version_id || '') ||
      editForm.value.version_type !== (original.version_type || original.type || 'release') ||
      editForm.value.notes !== ((original as any).notes || '')

    const updated = {
      ...original,
      version_id: versionId,
      version_type: editForm.value.version_type,
      type: editForm.value.version_type,
      // 保留已有发布/安装信息, 避免保存设置时被空值覆盖
      release_time: original.release_time || original.releaseTime || original.date || '',
      isolated: editForm.value.isolated,
      notes: editForm.value.notes,
      // 显示名称写入数据库 display_name 字段 (空字符串表示清除)
      display_name: editForm.value.name.trim()
    }

    let isolationSaved = false
    if (isolationChanged) {
      try {
        await apiSetVersionIsolation(versionId, editForm.value.isolated)
        isolationSaved = true
      } catch (e) {
        // 手动放入 versions 目录的版本可能没有数据库记录, 回退到完整保存
        console.warn('单独更新隔离设置失败，回退到完整版本保存:', e)
      }
    }

    // 逐版本启动配置: 先本地校验, 再写入数据库
    const normalizeNumber = (value: number | string | null): number | null => {
      const n = typeof value === 'number' ? value : parseInt(String(value ?? ''), 10)
      return Number.isFinite(n) && n > 0 ? n : null
    }
    const normalizePort = (value: number | string | null): number | null => {
      const n = typeof value === 'number' ? value : parseInt(String(value ?? ''), 10)
      return Number.isFinite(n) && n > 0 && n <= 65535 ? n : null
    }
    if (editForm.value.autoJoinPort != null && normalizePort(editForm.value.autoJoinPort) == null) {
      showToast('自动进服端口必须是 1~65535 之间的数字')
      return
    }
    const minMemory = normalizeNumber(editForm.value.minMemory)
    const maxMemory = normalizeNumber(editForm.value.maxMemory)
    if (minMemory != null && maxMemory != null && minMemory > maxMemory) {
      showToast('最小内存不能大于最大内存')
      return
    }
    const launchConfig = {
      java_path: editForm.value.javaPath.trim() || null,
      min_memory: minMemory,
      max_memory: maxMemory,
      jvm_args: editForm.value.jvmArgs.trim() || null,
      window_width: normalizeNumber(editForm.value.windowWidth),
      window_height: normalizeNumber(editForm.value.windowHeight),
      fullscreen: editForm.value.fullscreen,
      auto_join_server: editForm.value.autoJoinServer.trim() || null,
      auto_join_port: normalizePort(editForm.value.autoJoinPort),
      pre_launch_command: editForm.value.preLaunchCommand.trim() || null
    }

    let launchSaved = false
    try {
      launchSaved = await apiUpdateVersionLaunchConfig(versionId, launchConfig)
    } catch (e) {
      console.warn('保存版本启动配置失败:', e)
    }

    if (metadataChanged || (isolationChanged && !isolationSaved) || !launchSaved) {
      await versionStore.saveVersion(updated)
      // 手动放入 versions 目录的版本没有数据库记录:
      // 先补建记录, 再写入启动配置
      if (!launchSaved) {
        try {
          await apiUpdateVersionLaunchConfig(versionId, launchConfig)
        } catch (e) {
          console.warn('补写版本启动配置失败:', e)
        }
      }
    } else {
      await versionStore.loadVersions()
    }

    showEditDialog.value = false
    editingVersion.value = null
    showToast('版本设置已更新', 'success')
  } catch (e) {
    console.error('更新版本失败:', e)
    showToast('更新失败: ' + (e as Error).message)
  }
}

async function confirmDelete(version: any) {
  const ok = await askConfirm({
    title: '删除版本',
    message: `确定要删除版本 ${version.name || version.version_id} 吗？此操作无法撤销。`,
    confirmText: '删除',
    danger: true
  })
  if (!ok) return

  try {
    await versionStore.deleteVersion(version.version_id)
    versionToDelete.value = null
  } catch (e) {
    console.error('删除失败:', e)
    showToast('删除失败: ' + (e as Error).message)
  }
}

// 关闭版本设置对话框时停止日志自动刷新
watch(showEditDialog, (open) => {
  if (!open) stopVersionLogAutoRefresh()
})

async function openDownloadModal() {
  showDownloadDialog.value = true
  isLoadingVersions.value = true
  try {
    const manifest = await fetchVersionManifest()
    remoteVersions.value = manifest.versions
  } catch (e) {
    console.error('获取版本列表失败:', e)
    showToast('获取版本列表失败: ' + (e as Error).message)
  } finally {
    isLoadingVersions.value = false
  }
}

function closeDownloadModal() {
  showDownloadDialog.value = false
}

// 关闭下载进度（带取消确认）
async function handleCloseDownloadProgress() {
  const status = downloadProgress.value?.status
  if (status === 'downloading' || status === 'fetching') {
    if (
      !(await askConfirm({
        title: '取消这次下载',
        message: '下载仍在进行中，关闭后会中断并丢弃已下载的部分。',
        confirmText: '取消下载',
        danger: true
      }))
    ) {
      return
    }
    // 用户确认，关闭并取消下载
    if (downloadProgress.value) {
      try {
        await cancelDownload(downloadProgress.value.version_id)
        downloadCenter.finishTask(`game:${downloadProgress.value.version_id}`, 'cancelled')
      } catch (e) {
        console.warn('取消下载失败:', e)
      }
    }
  }
  stopDownloadProgressListener()
  showDownloadProgress.value = false
}

// 用户点击版本列表中的某个版本, 关闭版本列表对话框, 打开加载器选择对话框
async function selectVersionForLoader(version: RemoteMinecraftVersion) {
  loaderDialogMode.value = 'download'
  pendingDownloadVersion.value = version
  // 重置加载器选择: null 表示仅原版
  selectedLoader.value = null
  selectedLoaderVersion.value = ''
  loaderSubview.value = 'list'
  versionPickerLoader.value = null
  downloadDisplayName.value = ''
  // 版本隔离默认值跟随 设置 → 下载
  isolateVersion.value = configStore.config?.download?.defaultIsolateVersion === true
  // 立即用 4 个加载器占位 (supported=false, reason 显示加载中), 让用户始终能看到选项
  loaderCompatList.value = (['fabric', 'forge', 'quilt', 'neoforge'] as ModLoaderType[]).map(loader => ({
    loader,
    supported: false,
    reason: '正在检查兼容性...',
    versions: [],
    error: null
  }))
  isLoadingLoaderVersions.value = true

  // 关闭版本列表对话框, 打开加载器选择对话框
  showDownloadDialog.value = false
  showLoaderDialog.value = true

  try {
    const compatList = await fetchModLoaders(version.id)
    // 用真实数据替换占位
    loaderCompatList.value = compatList
    // 不自动选中, 让用户显式勾选; 默认仅原版
  } catch (e) {
    console.error('获取加载器兼容性信息失败:', e)
    // 失败时也保留 4 个加载器占位, 显示失败原因让用户知晓
    loaderCompatList.value = (['fabric', 'forge', 'quilt', 'neoforge'] as ModLoaderType[]).map(loader => ({
      loader,
      supported: false,
      reason: null,
      versions: [],
      error: '获取加载器信息失败: ' + (e as Error).message
    }))
    showToast('获取加载器信息失败: ' + (e as Error).message + ' (可仅下载原版)')
  } finally {
    isLoadingLoaderVersions.value = false
  }
}

// 为已安装的原版版本补装加载器 (不重新下载原版)
// 目标基版本: 加载器版本回退到其 inheritsFrom 指向的原版
const loaderTargetId = computed(() => {
  const v: any = pendingDownloadVersion.value
  if (!v) return ''
  return v.inherits_from || v.version_id || v.id || ''
})

async function openInstallLoader(version: any) {
  const baseId = version.inherits_from || version.version_id || version.id
  if (!baseId) return
  loaderDialogMode.value = 'install'
  pendingDownloadVersion.value = version
  // 补装加载器时继承原版本的隔离设置
  isolateVersion.value = version.isolated === true
  // 重置单加载器选择
  selectedLoader.value = null
  selectedLoaderVersion.value = ''
  loaderSubview.value = 'list'
  versionPickerLoader.value = null
  loaderCompatList.value = (['fabric', 'forge', 'quilt', 'neoforge'] as ModLoaderType[]).map(loader => ({
    loader,
    supported: false,
    reason: '正在检查兼容性...',
    versions: [],
    error: null
  }))
  isLoadingLoaderVersions.value = true
  showLoaderDialog.value = true

  try {
    loaderCompatList.value = await fetchModLoaders(baseId)
  } catch (e) {
    console.error('获取加载器兼容性信息失败:', e)
    loaderCompatList.value = (['fabric', 'forge', 'quilt', 'neoforge'] as ModLoaderType[]).map(loader => ({
      loader,
      supported: false,
      reason: null,
      versions: [],
      error: '获取加载器信息失败: ' + (e as Error).message
    }))
    showToast('获取加载器信息失败: ' + (e as Error).message)
  } finally {
    isLoadingLoaderVersions.value = false
  }
}

// 关闭加载器选择对话框
function closeLoaderDialog() {
  showLoaderDialog.value = false
  pendingDownloadVersion.value = null
  selectedLoader.value = null
  selectedLoaderVersion.value = ''
  loaderSubview.value = 'list'
  versionPickerLoader.value = null
  downloadDisplayName.value = ''
  loaderCompatList.value = []
  loaderDialogMode.value = 'download'
}

// 切换加载器: 点击后进入该加载器的版本选择界面
function chooseLoader(loader: ModLoaderType) {
  const compat = getCompat(loader)
  // 不支持或加载中不允许选择
  if (isLoadingLoaderVersions.value) return
  if (!compat || !compat.supported || compat.versions.length === 0) return

  versionPickerLoader.value = loader
  const current =
    selectedLoader.value === loader ? selectedLoaderVersion.value : ''
  const preferred =
    compat.versions.find(v => v.version === current)
    || compat.versions.find(v => v.stable)
    || compat.versions[0]
  versionPickerSelection.value = preferred?.version || ''
  loaderSubview.value = 'versions'
}

// 返回加载器列表
function backToLoaderList() {
  loaderSubview.value = 'list'
  versionPickerLoader.value = null
}

// 确认该加载器的版本, 回到加载器列表
function confirmLoaderVersion() {
  if (!versionPickerLoader.value || !versionPickerSelection.value) return
  selectedLoader.value = versionPickerLoader.value
  selectedLoaderVersion.value = versionPickerSelection.value
  loaderSubview.value = 'list'
  versionPickerLoader.value = null
}

// 仅下载原版 (清除已选加载器)
function chooseVanillaOnly() {
  selectedLoader.value = null
  selectedLoaderVersion.value = ''
  loaderSubview.value = 'list'
  versionPickerLoader.value = null
}

// 当前选中加载器的版本显示文案
const selectedLoaderVersionLabel = computed(() => {
  if (!selectedLoader.value || !selectedLoaderVersion.value) return ''
  const compat = getCompat(selectedLoader.value)
  const item = compat?.versions.find(v => v.version === selectedLoaderVersion.value)
  return item?.display_name || selectedLoaderVersion.value
})

// 确认下载: 根据加载器多选状态调用相应 API
async function confirmDownloadWithLoader() {
  const version = pendingDownloadVersion.value
  if (!version) return

  // 构造加载器规格数组 (空数组 → 仅原版)
  const loaderSpecs: ModLoaderSpec[] =
    selectedLoader.value && selectedLoaderVersion.value
      ? [{ loader: selectedLoader.value, loader_version: selectedLoaderVersion.value }]
      : []

  // 安装模式: 给已下载的原版补装加载器, 不重新下载原版
  if (loaderDialogMode.value === 'install') {
    if (loaderSpecs.length === 0) {
      showToast('请至少选择一个加载器')
      return
    }
    const baseId = version.inherits_from || version.version_id || version.id
    const baseIsolated = version.isolated === true
    closeLoaderDialog()
    installingLoader.value = true
    showToast('正在安装加载器，请稍候…')
    const installedIds: string[] = []
    let copiedMods = 0
    try {
      for (const spec of loaderSpecs) {
        const result = await apiInstallModLoader({
          minecraft_version: baseId,
          loader: spec.loader,
          loader_version: spec.loader_version,
        })
        installedIds.push(result.version_id)
        // 新加载器版本继承原版隔离设置; 若为隔离模式, 自动把公共模组复制过去
        if (baseIsolated) {
          copiedMods += await apiCopyGlobalModsToInstance(result.version_id).catch(() => 0)
        }
      }
      await syncLocalMods().catch(() => null)
      await versionStore.loadVersions()
      const copyHint = copiedMods > 0 ? `, 已复制 ${copiedMods} 个公共模组` : ''
      showToast(`加载器安装完成: ${installedIds.join(', ')}${copyHint}`, 'success')
    } catch (e) {
      console.error('安装加载器失败:', e)
      showToast('安装加载器失败: ' + (e as Error).message)
    } finally {
      installingLoader.value = false
    }
    return
  }

  const isolated = isolateVersion.value
  const displayName = downloadDisplayName.value.trim()
  closeLoaderDialog()
  showDownloadProgress.value = true
  // 注册到全局下载中心: 离开本页后由 Z 悬浮窗继续展示进度
  downloadCenter.startTask({
    id: `game:${version.id}`,
    kind: 'game',
    name: version.id,
    origin: '/versions'
  })
  downloadProgress.value = {
    version_id: version.id,
    status: 'fetching',
    progress: undefined,
    total: undefined,
    speed: 0,
    eta: 0
  }

  // 先设置事件监听器，再启动下载，确保不丢失初始事件
  unlistenDownloadProgress = listenToVersionDownloadProgress((progress) => {
    if (progress.version_id !== version.id) return
    downloadProgress.value = progress

    if (progress.status === 'completed') {
      stopDownloadProgressListener()
      setTimeout(async () => {
        showDownloadProgress.value = false
        await versionStore.loadVersions()
      }, 800)
    } else if (progress.status === 'failed') {
      stopDownloadProgressListener()
      if (progress.error) {
        showToast('下载失败: ' + progress.error)
      }
      setTimeout(async () => {
        showDownloadProgress.value = false
        // Bug 修复: 即使部分加载器安装失败, 原版版本和已成功安装的加载器版本
        // 也已写入数据库, 刷新版本列表让用户看到实际安装结果.
        await versionStore.loadVersions()
      }, 1500)
    } else if (progress.status === 'cancelled') {
      stopDownloadProgressListener()
      // 弹窗已在 cancelCurrentDownload 中立即关闭, 只需刷新列表
      setTimeout(async () => {
        await versionStore.loadVersions()
      }, 500)
    }
  })

  try {
    if (loaderSpecs.length > 0) {
      await downloadVersionWithLoadersApi(
        version.id,
        loaderSpecs,
        isolated,
        displayName || undefined
      )
    } else {
      await downloadVersionApi(
        version.id,
        isolated,
        displayName || undefined
      )
    }

    // 为了防止事件推送未开始时前端处于无反馈状态，先主动拉一次进度
    try {
      const initial = await getDownloadProgress(version.id)
      if (initial && downloadProgress.value?.status === 'fetching') {
        downloadProgress.value = initial
      }
    } catch (e) {
      // 忽略首次拉取失败，事件会继续推送
    }
  } catch (e) {
    console.error('启动下载失败:', e)
    showToast('启动下载失败: ' + (e as Error).message)
    downloadCenter.finishTask(`game:${version.id}`, 'failed', (e as Error).message)
    showDownloadProgress.value = false
    stopDownloadProgressListener()
  }
}

function stopDownloadProgressListener() {
  if (unlistenDownloadProgress) {
    unlistenDownloadProgress()
    unlistenDownloadProgress = null
  }
}

async function cancelCurrentDownload() {
  if (downloadProgress.value) {
    try {
      await cancelDownload(downloadProgress.value.version_id)
      // Bug 修复: 立即关闭对话框, 不等后端 "cancelled" 事件。
      // 后端 cancel_download 仅设置标志位, 实际清理在后台异步完成,
      // 不需要等待清理完成才关闭对话框。
      showDownloadProgress.value = false
      stopDownloadProgressListener()
      downloadCenter.finishTask(`game:${downloadProgress.value.version_id}`, 'cancelled')
      showToast('下载已取消', 'info')
      // 延迟刷新版本列表: 等后端 remove_dir_all 完成后 (1s 通常足够),
      // 避免取消后扫描到残留 JSON 文件导致显示"已取消版本卡片"。
      setTimeout(async () => {
        await versionStore.loadVersions()
      }, 1000)
    } catch (e) {
      console.error('取消下载失败:', e)
      showToast('取消下载失败: ' + (e as Error).message)
      downloadCenter.finishTask(`game:${downloadProgress.value.version_id}`, 'cancelled')
      showDownloadProgress.value = false
      stopDownloadProgressListener()
    }
  }
}

/** 后台下载: 关闭进度弹窗, 由右下角 Z 悬浮窗继续展示 */
function sendDownloadToBackground() {
  if (!downloadProgress.value) return
  downloadCenter.setBackground(`game:${downloadProgress.value.version_id}`)
  showDownloadProgress.value = false
  showToast('已转入后台下载，可在右下角 Z 悬浮窗查看进度', 'info')
}

onUnmounted(() => {
  stopDownloadProgressListener()
  stopOptifinePoll()
  stopVersionLogAutoRefresh()
  // 清理运行状态轮询
  if (runningGameTimer !== null) {
    clearInterval(runningGameTimer)
    runningGameTimer = null
  }
  // Bug F-10 修复(方案B): 清理防抖定时器, 避免组件卸载后仍触发 loadVersions
  if (gameDirWatchTimer !== null) {
    clearTimeout(gameDirWatchTimer)
    gameDirWatchTimer = null
  }
  // UI-18 修复: 清理 toast 定时器, 避免组件卸载后回调仍执行状态更新
  if (toastTimer) {
    clearTimeout(toastTimer)
    toastTimer = null
  }
  document.removeEventListener('click', onDocumentClickForMenu)
})

onMounted(async () => {
  document.addEventListener('click', onDocumentClickForMenu)
  try {
    // Bug F-10 修复(方案B): 先等待配置加载完成, 再加载版本列表,
    // 避免 onMounted 的 loadVersions 与 watch 的 loadVersions 重复执行造成竞态.
    await configStore.loadConfig()
    // 启动 / 刷新时扫描本地模组文件, 让列表与磁盘保持一致
    try {
      await syncLocalMods()
    } catch (e) {
      console.warn('扫描本地模组失败:', e)
    }
    await versionStore.loadVersions()
    await accountStore.loadAccounts()
    // 恢复上次仍在运行的游戏进程状态
    void refreshRunningGame()
    // 刷新页面后恢复仍在进行中的下载任务, 版本卡片据此显示"正在安装"
    await syncActiveDownloads()
    activeGameTaskIds = downloadCenter.tasks
      .filter(
        (task) =>
          task.kind === 'game' &&
          (task.status === 'downloading' || task.status === 'paused')
      )
      .map((task) => task.id)
  } catch (e) {
    console.error('加载数据失败:', e)
  }
})

// Bug F-10 修复(方案B): 去重和取消机制
// 1. 使用 debounce (300ms) 延迟 watch 回调, 防止快速连续变化触发多次
// 2. watch 使用 { immediate: false } 避免 mount 时额外触发
// 3. 如果新的 loadVersions 被触发, 旧的会被忽略 (versionStore 内部 loading 标志防重入)
let gameDirWatchTimer: number | null = null
let lastGameDirValue: string | undefined = undefined

watch(
  () => configStore.config?.game?.gameDirectory || configStore.config?.game?.game_directory,
  (newVal) => {
    // 防御: 如果值未实际变化则不触发 (避免对象引用变化导致的误触发)
    if (newVal === lastGameDirValue) return
    lastGameDirValue = newVal

    // 清除上一个防抖定时器, 只保留最后一次变化
    if (gameDirWatchTimer !== null) {
      clearTimeout(gameDirWatchTimer)
    }
    gameDirWatchTimer = window.setTimeout(async () => {
      gameDirWatchTimer = null
      try {
        await versionStore.loadVersions()
      } catch (e) {
        console.error('游戏目录变化后重新加载版本失败:', e)
      }
    }, 300)
  },
  { immediate: false }
)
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
.btn-danger,
.btn-ghost {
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

.btn-ghost {
  background: transparent;
  color: var(--text-secondary);
}

.btn-ghost:hover:not(:disabled) {
  color: var(--text-primary);
}

.btn-block {
  width: 100%;
}

.btn-primary:disabled,
.btn-secondary:disabled,
.btn-danger:disabled,
.btn-ghost:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-bottom: 20px;
}

.search-box {
  position: relative;
  flex: 1 1 260px;
  max-width: 360px;
}

.search-box i {
  position: absolute;
  left: 12px;
  top: 50%;
  transform: translateY(-50%);
  font-size: 13px;
  color: var(--text-muted);
  pointer-events: none;
}

.search-input {
  width: 100%;
  height: 36px;
  padding: 0 12px 0 34px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.search-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.filter-buttons {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

/* 加载器筛选与类型筛选同排, 空间不够时自然换行 (不再强制占满一行) */
.filter-buttons-loader {
  flex-basis: auto;
}

.filter-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 36px;
  padding: 0 12px;
  background: transparent;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.filter-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.filter-btn.active {
  background: var(--accent-soft);
  border-color: var(--accent-line);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.filter-btn-loader {
  height: 30px;
  padding: 0 10px;
  font-size: 12px;
}

.filter-btn-icon {
  width: 16px;
  height: 16px;
}

.filter-buttons-loader .filter-btn-icon {
  width: 14px;
  height: 14px;
}

.filter-buttons-dep {
  flex-wrap: nowrap;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
}

.filter-buttons-dep .filter-btn {
  height: 26px;
  padding: 0 10px;
  font-size: 12px;
  white-space: nowrap;
}

.filter-buttons-dep .filter-btn i {
  font-size: 12px;
}

.filter-buttons-dep .filter-btn:disabled {
  opacity: 0.55;
  cursor: default;
}

.dialog-search {
  max-width: none;
  margin-bottom: 12px;
}

.dialog-filters {
  margin-bottom: 12px;
}

.versions-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(256px, 1fr));
  gap: 12px;
}

.version-card {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  cursor: pointer;
  box-shadow: var(--shadow-button);
  transition:
    transform 0.18s ease,
    border-color 0.18s ease,
    background-color 0.18s ease,
    box-shadow 0.18s ease;
}

/* 菜单展开时抬到同排其它卡片之上 */
.version-card.menu-open {
  z-index: 30;
}

.version-main {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.version-card:hover {
  transform: translateY(-2px);
  border-color: var(--surface-5);
  box-shadow: var(--shadow-lg);
}

.version-card.selected {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--primary) 4%, var(--bg-primary));
}

/* 版本类型只决定图标, 卡片本身不再铺彩色 */
.version-icon {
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

.version-icon i {
  font-size: 17px;
  color: inherit;
}

.version-icon-img {
  width: 26px;
  height: 26px;
}

.version-icon.green,
.version-icon.blue,
.version-icon.orange,
.version-icon.gray {
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.version-content {
  flex: 1;
  min-width: 0;
}

.version-name {
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0 0 2px;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}

.version-name-text {
  min-width: 0;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 加载器标签: 只借用加载器自身的识别色做文字, 不铺底色 */
.version-loader-tag {
  display: inline-block;
  font-family: var(--font-mono);
  font-size: 10px;
  font-weight: 400;
  flex-shrink: 0;
}

.loader-tag-fabric {
  color: color-mix(in srgb, #b45309 65%, var(--text-primary));
}

.loader-tag-forge {
  color: color-mix(in srgb, #c2410c 65%, var(--text-primary));
}

.loader-tag-quilt {
  color: color-mix(in srgb, #7e22ce 65%, var(--text-primary));
}

.loader-tag-neoforge {
  color: color-mix(in srgb, #b91c1c 65%, var(--text-primary));
}

.loader-tag-derived,
.loader-tag-vanilla {
  color: var(--text-muted);
}

/* 版本卡片上的状态标签: 文字加小图标, 无底色 */
.version-isolation-tag,
.version-installing-tag {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: 10px;
  font-weight: 500;
  flex-shrink: 0;
}

.version-isolation-tag {
  color: color-mix(in srgb, var(--success) 70%, var(--text-primary));
}

.version-installing-tag {
  color: color-mix(in srgb, var(--warning, #f59e0b) 70%, var(--text-primary));
}

.version-isolation-tag i,
.version-installing-tag i {
  font-size: 9px;
}

.version-type-label {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 2px;
}

/* 签名细节: 版本 ID 用等宽字, 像抽屉上的标签 */
.version-id {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.version-date {
  font-size: 11px;
  color: var(--text-muted);
  margin: 0;
  line-height: 1.5;
  font-variant-numeric: tabular-nums;
}

.version-shortcuts {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 6px;
}

.version-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 9px;
  font-size: 11px;
  line-height: 1.6;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: var(--bg-secondary);
  color: var(--text-secondary);
  cursor: pointer;
  transition: border-color 0.16s ease, color 0.16s ease, background 0.16s ease;
}

.version-chip i {
  font-size: 11px;
}

.version-chip:hover {
  border-color: var(--accent, #3b82f6);
  color: var(--text-primary);
  background: var(--bg-hover, var(--bg-secondary));
}

.version-actions {
  position: relative;
  display: flex;
  align-items: center;
  gap: 6px;
  padding-top: 10px;
  border-top: 1px solid var(--border);
}

/* 主操作: 启动; 次级操作全部收进右侧「⋯」菜单 */
.launch-btn {
  height: 28px;
  padding: 0 12px;
}

.more-btn {
  margin-left: auto;
}

.more-btn.is-open {
  background: var(--surface-3);
  color: var(--text-primary);
}

.version-menu {
  position: absolute;
  right: 0;
  bottom: calc(100% + 6px);
  z-index: 100;
  min-width: 190px;
  padding: 4px;
  background: var(--surface-4);
  border: 1px solid var(--surface-5);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-lg);
}

.version-menu-item {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  height: 32px;
  padding: 0 10px;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  text-align: left;
  cursor: pointer;
  transition: background-color var(--dur-fast) ease;
}

.version-menu-item i {
  font-size: 14px;
  color: var(--text-muted);
}

.version-menu-item:hover:not(:disabled) {
  background: var(--surface-3);
}

.version-menu-item:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.version-menu-item.danger {
  color: var(--danger-ink);
}

.version-menu-item.danger i {
  color: var(--danger-ink);
}

.version-menu-item.danger:hover:not(:disabled) {
  background: color-mix(in srgb, var(--danger) 10%, transparent);
}

.version-menu-sep {
  height: 1px;
  margin: 4px 8px;
  background: var(--surface-5);
}

.action-btn {
  width: 28px;
  height: 28px;
  border: none;
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color var(--dur-fast) ease, color var(--dur-fast) ease;
}

.action-btn:hover:not(:disabled) {
  background: var(--surface-3);
  color: var(--text-primary);
}

.action-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

/* 终止游戏按钮: 只在悬停时露出危险色 */
.stop-game-btn {
  color: var(--danger-ink);
}

.stop-game-btn:hover:not(:disabled) {
  background: color-mix(in srgb, var(--danger) 12%, transparent);
  color: var(--danger);
}

.action-btn i {
  font-size: 15px;
}

.copy-hint {
  margin: 0 0 16px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary);
}

/* OptiFine 安装对话框 */
.optifine-modal {
  width: 560px;
  max-width: 92vw;
}

.optifine-intro {
  margin: 0 0 16px;
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-secondary);
}

.optifine-link {
  color: color-mix(in srgb, var(--primary) 75%, var(--text-primary));
  cursor: pointer;
  text-decoration: underline;
  text-underline-offset: 2px;
}

.optifine-status {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin-top: 12px;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  font-size: 12px;
  line-height: 1.6;
}

.optifine-status.status-info {
  background: var(--bg-secondary);
  color: var(--text-secondary);
}

.optifine-status.status-success {
  background: color-mix(in srgb, var(--success) 10%, transparent);
  border-color: color-mix(in srgb, var(--success) 30%, transparent);
  color: color-mix(in srgb, var(--success) 72%, var(--text-primary));
}

.optifine-status.status-error {
  background: color-mix(in srgb, var(--danger) 10%, transparent);
  border-color: color-mix(in srgb, var(--danger) 30%, transparent);
  color: color-mix(in srgb, var(--danger) 80%, var(--text-primary));
}

.optifine-status i {
  margin-top: 2px;
}

.empty-state {
  grid-column: 1 / -1;
  text-align: center;
  padding: 64px 24px;
  border: 1px dashed var(--border);
  border-radius: var(--card-radius);
}

.empty-state i {
  font-size: 32px;
  color: var(--text-muted);
  margin-bottom: 12px;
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
  margin: 0;
}

/* Modal */
.modal-overlay {
  position: fixed;
  inset: 0;
  background: rgba(17, 24, 39, 0.55);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

/* 更醒目的 overlay — 防止用户把"点击空白"误以为安全操作 */
.modal-overlay-safe {
  background: rgba(17, 24, 39, 0.68);
}

.modal {
  width: 90%;
  max-width: 420px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  overflow: hidden;
  box-shadow: var(--shadow-lg);
}

.download-modal {
  max-width: 560px;
  max-height: 80vh;
}

.download-progress-modal {
  max-width: 440px;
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

.close-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.modal-body {
  padding: 20px;
}

.modal-body-center {
  text-align: center;
}

.dialog-lead {
  font-size: 14px;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.version-list {
  max-height: 380px;
  overflow-y: auto;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
}

.version-list-item {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.version-list-item + .version-list-item {
  border-top: 1px solid var(--border);
}

.version-list-item:hover {
  background: var(--bg-secondary);
}

.version-list-icon {
  width: 32px;
  height: 32px;
  border-radius: 8px;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.version-list-icon i {
  font-size: 15px;
  color: inherit;
}

.version-list-icon .mc-icon {
  width: 24px;
  height: 24px;
}

.version-list-icon.green,
.version-list-icon.blue,
.version-list-icon.orange {
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.version-list-info {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.version-list-info h4 {
  font-family: var(--font-mono);
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0;
}

.version-list-info span {
  font-size: 12px;
  color: var(--text-secondary);
}

.version-list-info .date {
  font-size: 11px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.btn-small {
  width: 28px;
  height: 28px;
  padding: 0;
  background: transparent;
  color: var(--text-muted);
  border: none;
  border-radius: 6px;
  font-size: 12px;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.btn-small:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.download-progress {
  text-align: left;
}

.download-progress h4 {
  font-family: var(--font-mono);
  font-size: 15px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.status-text {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0 0 12px;
}

.progress-bar-container {
  height: 6px;
  background: var(--bg-tertiary);
  border-radius: 3px;
  overflow: hidden;
  margin-bottom: 8px;
}

.progress-bar {
  height: 100%;
  background: var(--primary);
  border-radius: 3px;
}

.progress-bar.progress-error {
  background: var(--danger);
}

.progress-bar.progress-success {
  background: var(--success);
}

.progress-info {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  color: var(--text-muted);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.progress-percentage {
  margin-top: 4px;
  font-size: 20px;
  font-weight: 600;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}

.warning-icon {
  width: 40px;
  height: 40px;
  margin: 0 auto 12px;
  border-radius: 10px;
  background: color-mix(in srgb, var(--warning) 14%, transparent);
  color: color-mix(in srgb, var(--warning) 75%, var(--text-primary));
  display: flex;
  align-items: center;
  justify-content: center;
}

.warning-icon i {
  font-size: 20px;
}

.warning-text {
  font-size: 13px;
  color: var(--text-secondary);
}

.modal-footer {
  display: flex;
  gap: 8px;
  padding: 16px 20px;
  border-top: 1px solid var(--border);
  justify-content: flex-end;
}

.modal-footer-stack {
  flex-direction: column;
  gap: 8px;
}

.btn-sm {
  height: 30px;
  padding: 0 10px;
  font-size: 12px;
}

/* 编辑版本对话框 */
.edit-modal {
  max-width: 560px;
  /* 版本设置项较多, 限制高度并让内容区独立滚动, 避免窗口超出屏幕且无法滑动 */
  max-height: 88vh;
  display: flex;
  flex-direction: column;
}

.edit-modal .modal-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 16px 20px;
}

.edit-modal .modal-footer {
  flex-shrink: 0;
}

/* 模组加载器选择对话框 */
.loader-modal {
  max-width: 520px;
  max-height: 85vh;
  display: flex;
  flex-direction: column;
}

.loader-modal .modal-body {
  overflow-y: auto;
  flex: 1;
}

.loader-target-info {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  margin-bottom: 16px;
}

.loader-target-info > i {
  font-size: 18px;
  color: var(--text-muted);
}

.loader-target-icon {
  width: 24px;
  height: 24px;
}

.loader-target-title {
  font-family: var(--font-mono);
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.loader-target-sub {
  font-size: 11px;
  color: var(--text-muted);
  margin-top: 2px;
}

.loader-options {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-bottom: 16px;
}

.loader-option {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: 10px;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
  background: var(--bg-primary);
}

.loader-option:hover:not(.disabled) {
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
  background: var(--bg-secondary);
}

.loader-option.active {
  border-color: var(--primary);
  background: var(--accent-soft);
}

.loader-option.disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.loader-option input[type="radio"],
.loader-option input[type="checkbox"] {
  margin-top: 2px;
  width: 15px;
  height: 15px;
  cursor: inherit;
  accent-color: var(--primary);
  flex-shrink: 0;
}

.loader-option-content {
  flex: 1;
  min-width: 0;
}

.loader-option-icon {
  width: 22px;
  height: 22px;
  margin-top: 1px;
}

.loader-option-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.loader-option-desc {
  font-size: 12px;
  color: var(--text-secondary);
  margin-top: 2px;
  line-height: 1.5;
}

.loader-tag {
  display: inline-block;
  height: 18px;
  padding: 0 6px;
  font-size: 11px;
  font-weight: 400;
  line-height: 18px;
  border-radius: 4px;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.loader-tag-loading {
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.loader-tag-error {
  background: color-mix(in srgb, var(--warning) 14%, transparent);
  color: color-mix(in srgb, var(--warning) 75%, var(--text-primary));
}

.loader-tag-ok {
  background: color-mix(in srgb, var(--success) 12%, transparent);
  color: color-mix(in srgb, var(--success) 72%, var(--text-primary));
}

.loader-version-section {
  margin-top: 8px;
  padding-top: 16px;
  border-top: 1px solid var(--border);
}

/* 多选模式: 内联版本下拉 (在加载器选项卡片内部展开) */
.loader-version-inline {
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px dashed var(--border);
}

.loader-version-select {
  width: 100%;
  padding: 6px 10px;
  font-size: 13px;
}

/* 多选模式: 顶部提示条 */
.loader-multi-hint {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin: 12px 0 4px;
  padding: 8px 10px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  font-size: 12px;
  color: var(--text-secondary);
  line-height: 1.5;
}

.loader-multi-hint i {
  color: var(--text-muted);
  margin-top: 2px;
  flex-shrink: 0;
}

.loader-loading {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  color: var(--text-secondary);
  font-size: 12px;
}

/* 单选加载器: 选中标记与版本选择子界面 */
.loader-check {
  color: var(--primary);
  font-size: 16px;
  margin-left: auto;
  flex-shrink: 0;
}
.loader-name-field {
  margin: 12px 0 4px;
}
.vanilla-option { align-items: center; }
.loader-selected-version {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-primary);
}
.loader-change-hint {
  font-size: 11px;
  color: var(--text-muted);
  margin-left: 8px;
}
.loader-version-panel {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 12px;
}
.loader-version-head {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 13px;
  color: var(--text-primary);
}
.loader-version-list {
  max-height: 320px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.loader-version-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  height: 34px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
  text-align: left;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}
.loader-version-item:hover { background: var(--bg-tertiary); }
.loader-version-item.active {
  border-color: var(--primary);
  background: var(--accent-soft);
}
.loader-version-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.loader-version-tag {
  font-size: 11px;
  flex-shrink: 0;
  color: var(--text-muted);
}
.loader-version-tag.stable {
  color: color-mix(in srgb, var(--success) 72%, var(--text-primary));
}
.loader-version-tag.unstable {
  color: color-mix(in srgb, var(--warning) 75%, var(--text-primary));
}
.loader-version-confirm {
  width: 100%;
  justify-content: center;
}

.loader-loading i {
  font-size: 14px;
  color: var(--text-muted);
}

.loader-warning {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin-top: 10px;
  padding: 8px 10px;
  background: color-mix(in srgb, var(--warning) 10%, transparent);
  border: 1px solid color-mix(in srgb, var(--warning) 30%, transparent);
  border-radius: var(--ctl-radius);
  font-size: 12px;
  color: var(--text-secondary);
}

.loader-warning i {
  color: color-mix(in srgb, var(--warning) 75%, var(--text-primary));
  flex-shrink: 0;
  margin-top: 2px;
}

.form-group {
  margin-bottom: 16px;
}

.form-label {
  display: block;
  margin-bottom: 6px;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

/* 版本隔离选项 (下载对话框 / 版本设置) */
.isolation-option {
  margin: 12px 0 4px;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
}

.isolation-toggle {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  cursor: pointer;
}

.isolation-toggle input[type="checkbox"] {
  width: 15px;
  height: 15px;
  margin-top: 2px;
  accent-color: var(--primary);
  cursor: pointer;
  flex-shrink: 0;
}

.isolation-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.isolation-text strong {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.isolation-text small {
  font-size: 12px;
  color: var(--text-secondary);
  line-height: 1.5;
}

/* 版本设置内整合包导入 */
.version-import-btn {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border);
  background: var(--bg-primary);
  color: var(--text-primary);
  border-radius: var(--ctl-radius);
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, opacity 0.15s ease;
}

.version-import-btn:hover:not(:disabled) {
  background: var(--bg-tertiary);
}

.version-import-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.version-import-progress {
  margin-top: 8px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.version-import-status {
  font-size: 12px;
  color: var(--text-secondary);
  word-break: break-all;
}

/* 版本设置内已安装模组列表 */
.version-mods-empty {
  padding: 8px 0;
  font-size: 12px;
  color: var(--text-muted);
}

.version-mod-list {
  max-height: 170px;
  overflow-y: auto;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
}

.version-mod-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  font-size: 12px;
}

.version-mod-item + .version-mod-item {
  border-top: 1px solid var(--border);
}

.version-mod-name {
  flex: 1;
  min-width: 0;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.version-mod-version {
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: 10px;
  color: var(--text-muted);
}

/* 启用状态改成一个小圆点加文字, 不再用彩色药丸 */
.version-mod-state {
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  color: var(--text-muted);
}

.version-mod-state::before {
  content: '';
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: currentColor;
}

.version-mod-state.on {
  color: color-mix(in srgb, var(--success) 72%, var(--text-primary));
}

.form-input {
  width: 100%;
  height: 36px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 13px;
  font-family: inherit;
  box-sizing: border-box;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.form-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.form-textarea {
  height: auto;
  padding: 8px 10px;
  resize: vertical;
  min-height: 64px;
  line-height: 1.5;
}

.form-hint {
  margin: 6px 0 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-muted);
}

/* 逐版本启动配置表单 */
.config-hint {
  margin: 0 0 10px;
}

/* 版本设置分页标签: 下划线式, 不再用胶囊按钮 */
.edit-tabs {
  display: flex;
  gap: 4px;
  margin-bottom: 16px;
  border-bottom: 1px solid var(--border);
}
.edit-tab {
  padding: 8px 10px;
  margin-bottom: -1px;
  border: none;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: color 0.15s ease, border-color 0.15s ease;
}
.edit-tab:hover { color: var(--text-primary); }
.edit-tab.active {
  color: var(--text-primary);
  border-bottom-color: var(--primary);
}

/* 版本日志查看 */
.version-logs {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.version-logs-toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.version-logs-hint {
  font-size: 11px;
  color: var(--text-muted);
}
.version-logs-error {
  margin: 0;
  font-size: 12px;
  color: color-mix(in srgb, var(--danger) 80%, var(--text-primary));
}
.version-logs-body {
  display: grid;
  grid-template-columns: 200px 1fr;
  gap: 8px;
  min-height: 280px;
}
.version-logs-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-height: 400px;
  overflow-y: auto;
}
.version-logs-empty {
  font-size: 12px;
  color: var(--text-muted);
  padding: 8px 4px;
}
.version-log-item {
  display: flex;
  flex-direction: column;
  gap: 1px;
  padding: 6px 8px;
  border: 1px solid transparent;
  border-radius: 6px;
  background: transparent;
  color: var(--text-primary);
  font-family: inherit;
  font-size: 12px;
  text-align: left;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}
.version-log-item:hover { background: var(--bg-tertiary); }
.version-log-item.active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}
.version-log-name {
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.version-log-meta {
  font-size: 10px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}
.version-log-content {
  margin: 0;
  padding: 10px 12px;
  height: 400px;
  overflow: auto;
  background: #0f1216;
  border-radius: var(--ctl-radius);
  color: #c9d1d9;
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.6;
  white-space: pre-wrap;
  word-break: break-all;
}

@media (max-width: 760px) {
  .version-logs-body { grid-template-columns: 1fr; }
}

.config-row {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-bottom: 10px;
}

.config-row:last-child {
  margin-bottom: 0;
}

.config-label {
  flex: 0 0 84px;
  font-size: 13px;
  color: var(--text-secondary);
}

.config-control {
  flex: 1;
  min-width: 0;
}

.config-control-inline {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.config-input-with-btn {
  display: flex;
  gap: 8px;
}

.config-input-with-btn .form-input {
  flex: 1;
  min-width: 0;
}

.config-btn {
  flex: 0 0 auto;
  padding: 0 10px;
}

.config-mini-input {
  width: 88px;
  flex: 0 0 auto;
}

.config-sep {
  color: var(--text-muted);
  font-size: 13px;
}

.config-select {
  width: 110px;
  flex: 0 0 auto;
}

/* UI-12 修复: Toast 通知样式, 替代阻塞 UI 的 alert() */
.toast-notification {
  position: fixed;
  bottom: 24px;
  right: 24px;
  padding: 10px 14px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: 10px;
  box-shadow: var(--shadow-lg);
  display: flex;
  align-items: center;
  gap: 8px;
  z-index: 2000;
  max-width: 420px;
}

.toast-notification.success i {
  color: color-mix(in srgb, var(--success) 72%, var(--text-primary));
}

.toast-notification.error i {
  color: var(--danger);
}

.toast-notification.info i {
  color: var(--primary);
}

.toast-notification span {
  font-size: 13px;
  color: var(--text-primary);
}

.toast-enter-active, .toast-leave-active {
  transition: opacity 0.18s ease, transform 0.18s ease;
}
.toast-enter-from, .toast-leave-to {
  opacity: 0;
  transform: translateY(8px);
}

/* ===== 美西螈风格对齐 ===== */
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
.btn-secondary,
.btn-danger,
.btn-ghost {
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

.search-input {
  height: 36px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  background: var(--surface-4);
  font-size: 14px;
}

.search-input:focus {
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--primary) 22%, transparent);
}

.filter-buttons {
  gap: 2px;
  padding: 4px;
  border-radius: 999px;
  background: var(--surface-3);
}

.filter-btn {
  height: 32px;
  padding: 0 16px;
  border-radius: 999px;
  font-size: 14px;
  font-weight: 700;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.filter-btn:hover {
  background: var(--surface-4);
  color: var(--text-primary);
}

.filter-btn.active {
  background: var(--primary);
  border-color: transparent;
  color: #fff;
}

.filter-btn-loader {
  height: 28px;
  padding: 0 12px;
  font-size: 13px;
}

.version-card {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  box-shadow: none;
  transition: border-color 0.15s ease, filter 0.15s ease, transform 0.05s ease;
}

.version-card:hover {
  transform: none;
  border-color: var(--surface-5);
  filter: brightness(var(--hover-brightness, 0.96));
}

.version-card.selected {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--primary) 8%, var(--surface-2));
}

.version-icon {
  width: 48px;
  height: 48px;
  border-radius: var(--radius-md);
  background: var(--surface-3);
}
</style>
