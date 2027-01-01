<template>
  <div class="page-container mods-page">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">模组管理</h1>
        <p class="ax-page-sub">管理已安装的模组、资源包与世界存档</p>
      </div>
      <div class="header-actions">
        <div class="preset-dropdown-wrapper">
          <button class="btn-secondary" title="模组组合预设" @click="showPresetMenu = !showPresetMenu">
            <i class="pi pi-bookmark"></i>
            <span>预设{{ modStore.presets.length ? ` (${modStore.presets.length})` : '' }}</span>
            <i class="pi pi-angle-down"></i>
          </button>
          <div v-if="showPresetMenu" class="preset-backdrop" @click="showPresetMenu = false"></div>
          <div v-if="showPresetMenu" class="preset-menu">
            <div class="preset-menu-header">
              <span>模组预设</span>
              <button class="preset-add-btn" title="把当前启用的模组保存为新预设" @click="openSavePresetDialog">
                <i class="pi pi-plus"></i>
              </button>
            </div>
            <div v-if="modStore.presets.length === 0" class="preset-empty">
              还没有预设，点击右上角 + 保存当前组合
            </div>
            <div
              v-for="preset in modStore.presets"
              :key="preset.name"
              class="preset-item"
            >
              <div class="preset-item-info" @click="applyPreset(preset)">
                <span class="preset-name">{{ preset.name }}</span>
                <span class="preset-count">{{ preset.mod_ids.length }} 个模组</span>
              </div>
              <button class="preset-delete-btn" title="删除预设" @click.stop="removePreset(preset)">
                <i class="pi pi-trash"></i>
              </button>
            </div>
          </div>
        </div>
        <button class="btn-secondary" @click="onOpenModsFolder" title="打开mods文件夹">
          <i class="pi pi-folder-open"></i>
          <span>mods文件夹</span>
        </button>
        <button
          class="btn-secondary"
          :disabled="scanningLocal"
          title="重新扫描 mods 文件夹（手动拷入的模组会自动入库）"
          @click="() => rescanLocalMods(false)"
        >
          <i :class="scanningLocal ? 'pi pi-spin pi-spinner' : 'pi pi-refresh'"></i>
          <span>{{ scanningLocal ? '扫描中' : '扫描本地模组' }}</span>
        </button>
        <button class="btn-primary" @click="showInstallDialog = true">
          <i class="pi pi-plus"></i>
          <span>安装模组</span>
        </button>
      </div>
    </header>

    <div class="instance-bar">
      <label class="instance-label">
        <i class="pi pi-desktop"></i>
        <span>模组实例</span>
      </label>
      <select v-model="activeInstanceId" class="instance-select">
        <option value="global">全局（所有未隔离版本共用）</option>
        <option v-for="v in installedVersions" :key="v.id" :value="v.id">
          {{ v.name }} · {{ getLoaderLabel(v.mod_loader) }}{{ v.isolated ? '（隔离）' : '（未隔离·共用全局）' }}
        </option>
      </select>
      <span v-if="instanceVersion && instanceVersion.isolated" class="instance-hint isolated">
        <i class="pi pi-lock"></i>
        该版本已开启隔离，模组存放在 instances/{{ instanceVersion.id }}/mods
      </span>
      <span v-else-if="instanceVersion" class="instance-warning">
        <i class="pi pi-exclamation-triangle"></i>
        该版本未开启隔离，游戏只会读取全局 mods 文件夹
        <button class="btn-secondary small" @click="enableIsolation">开启隔离</button>
      </span>
      <span v-else class="instance-hint">
        <i class="pi pi-globe"></i>
        全局实例：所有未隔离版本共用此 mods 目录
      </span>
      <button
        v-if="instanceVersion && instanceVersion.isolated"
        class="btn-secondary small"
        :disabled="copyingGlobal"
        title="把公共模组复制到该隔离版本目录（不影响原文件）"
        @click="copyGlobalMods"
      >
        <i :class="copyingGlobal ? 'pi pi-spin pi-spinner' : 'pi pi-copy'"></i>
        <span>{{ copyingGlobal ? '复制中' : '复制公共模组' }}</span>
      </button>
    </div>

    <div v-sliding-pill class="tabs">
      <button
        class="tab-btn"
        :class="{ active: activeTab === 'installed' }"
        @click="activeTab = 'installed'"
      >
        已安装
      </button>
      <button
        class="tab-btn"
        :class="{ active: activeTab === 'browse' }"
        @click="activeTab = 'browse'"
      >
        在线浏览
      </button>
      <button
        class="tab-btn"
        :class="{ active: activeTab === 'resourcepacks' }"
        @click="activeTab = 'resourcepacks'"
      >
        资源包
      </button>
      <button
        class="tab-btn"
        :class="{ active: activeTab === 'worlds' }"
        @click="activeTab = 'worlds'"
      >
        世界存档
      </button>
    </div>

    <div v-if="activeTab === 'installed'">
      <!-- 模组很少时压成一行摘要, 把首屏高度留给列表 -->
      <p v-if="modStore.modStats.total < 5" class="stats-summary">
        共 <strong>{{ modStore.modStats.total }}</strong> 个模组 ·
        <strong>{{ modStore.modStats.enabled }}</strong> 个已启用 ·
        总大小 {{ formatFileSize(modStore.modStats.totalSize) }}
        <template v-if="updateCount > 0">
          · <strong class="has-updates">{{ updateCount }}</strong> 个可更新
        </template>
      </p>
      <div v-else class="stats-row">
        <div class="stat-item">
          <span class="stat-label">总计</span>
          <span class="stat-value">{{ modStore.modStats.total }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-label">已启用</span>
          <span class="stat-value">{{ modStore.modStats.enabled }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-label">已禁用</span>
          <span class="stat-value">{{ modStore.modStats.disabled }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-label">可更新</span>
          <span class="stat-value" :class="{ 'has-updates': updateCount > 0 }">
            {{ updateCount }}
          </span>
        </div>
        <div class="stat-item">
          <span class="stat-label">总大小</span>
          <span class="stat-value">{{ formatFileSize(modStore.modStats.totalSize) }}</span>
        </div>
      </div>

      <div v-if="loaderMismatchMods.length > 0" class="loader-mismatch-banner">
        <div class="mismatch-info">
          <i class="pi pi-exclamation-triangle"></i>
          <span>
            当前实例有 <strong>{{ loaderMismatchMods.length }}</strong> 个模组需要
            <strong>{{ mismatchLoaderNames }}</strong> 加载器，但该版本是
            <strong>{{ instanceLoaderName }}</strong>，这些模组不会被游戏加载。
          </span>
        </div>
        <button class="btn-primary small" @click="goInstallLoader">
          <i class="pi pi-bolt"></i>
          <span>去安装加载器</span>
        </button>
      </div>

      <div class="toolbar">
        <button class="btn-secondary" @click="checkUpdates" :disabled="checkingUpdates">
          <i :class="checkingUpdates ? 'pi pi-spin pi-spinner' : 'pi pi-refresh'"></i>
          <span>{{ checkingUpdates ? '检查中' : '检查更新' }}</span>
        </button>
        <button
          v-if="modStore.hasSelection"
          class="btn-secondary"
          @click="batchEnableSelected"
          title="批量启用所选模组"
        >
          <i class="pi pi-check-circle"></i>
          <span>批量启用 ({{ modStore.selectedModIds.size }})</span>
        </button>
        <button
          v-if="modStore.hasSelection"
          class="btn-secondary"
          @click="batchDisableSelected"
          title="批量禁用所选模组"
        >
          <i class="pi pi-circle"></i>
          <span>批量禁用 ({{ modStore.selectedModIds.size }})</span>
        </button>
        <button
          v-if="modStore.hasSelection"
          class="btn-secondary danger"
          @click="batchDeleteSelected"
          title="批量删除所选模组"
        >
          <i class="pi pi-trash"></i>
          <span>批量删除 ({{ modStore.selectedModIds.size }})</span>
        </button>
        <button
          v-if="modStore.hasSelection"
          class="btn-secondary"
          @click="modStore.clearSelection()"
          title="取消选择"
        >
          <i class="pi pi-times"></i>
          <span>取消选择</span>
        </button>

        <div class="filter-spacer"></div>

        <div class="search-input-wrapper">
          <i class="pi pi-search"></i>
          <input
            v-model="searchInput"
            type="text"
            placeholder="搜索名称、作者、描述"
            class="filter-input"
          />
        </div>
        <select v-model="loaderFilter" class="filter-select">
          <option value="">所有加载器</option>
          <option value="forge">Forge</option>
          <option value="fabric">Fabric</option>
          <option value="quilt">Quilt</option>
          <option value="neoforge">NeoForge</option>
        </select>
        <select v-model="enabledFilter" class="filter-select">
          <option value="">全部状态</option>
          <option value="enabled">已启用</option>
          <option value="disabled">已禁用</option>
        </select>
      </div>

      <div v-if="updateList.filter(u => u.has_update).length > 0" class="updates-banner">
        <div class="updates-header">
          <h3><i class="pi pi-download"></i> 有 {{ updateList.filter(u => u.has_update).length }} 个模组可更新</h3>
          <button class="btn-primary small" @click="updateAllMods" :disabled="updatingMod !== null">
            <i class="pi pi-download"></i>
            <span>全部更新</span>
          </button>
        </div>
        <div class="updates-list">
          <div v-for="update in updateList.filter(u => u.has_update)" :key="update.mod_id" class="update-item">
            <div class="update-info">
              <span class="update-name">{{ update.display_name }}</span>
              <span class="update-version">{{ update.current_version }} → {{ update.latest_version }}</span>
            </div>
            <button class="btn-primary small" @click="updateMod(update)" :disabled="updatingMod === update.mod_id">
              <i v-if="updatingMod === update.mod_id" class="pi pi-spin pi-spinner"></i>
              <i v-else class="pi pi-download"></i>
              <span>{{ updatingMod === update.mod_id ? '更新中' : '更新' }}</span>
            </button>
          </div>
        </div>
      </div>

      <div v-if="conflicts.filter(c => !c.resolved).length > 0" class="conflicts-banner">
        <div class="conflicts-header">
          <h3><i class="pi pi-exclamation-triangle"></i> 检测到 {{ conflicts.filter(c => !c.resolved).length }} 个模组冲突</h3>
          <span class="banner-hint">点击"禁用"可直接在文件系统禁用冲突模组之一</span>
        </div>
        <div class="conflicts-list">
          <div v-for="conflict in conflicts.filter(c => !c.resolved)" :key="conflict.id" class="conflict-item">
            <div class="conflict-info">
              <span class="conflict-type">{{ conflict.conflict_type }}</span>
              <span class="conflict-desc">{{ conflict.description || conflict.mod1_id + ' vs ' + conflict.mod2_id }}</span>
            </div>
            <div class="conflict-actions">
              <button
                class="btn-secondary small"
                @click="disableConflictMod(conflict.mod1_id)"
                :disabled="disablingMod === conflict.mod1_id"
                :title="`禁用 ${conflict.mod1_id}`"
              >
                <i v-if="disablingMod === conflict.mod1_id" class="pi pi-spin pi-spinner"></i>
                <i v-else class="pi pi-ban"></i>
                <span>禁用 {{ shortModName(conflict.mod1_id) }}</span>
              </button>
              <button
                class="btn-secondary small"
                @click="disableConflictMod(conflict.mod2_id)"
                :disabled="disablingMod === conflict.mod2_id"
                :title="`禁用 ${conflict.mod2_id}`"
              >
                <i v-if="disablingMod === conflict.mod2_id" class="pi pi-spin pi-spinner"></i>
                <i v-else class="pi pi-ban"></i>
                <span>禁用 {{ shortModName(conflict.mod2_id) }}</span>
              </button>
              <button class="btn-secondary small" @click="resolveConflict(conflict.id)" title="标记已解决">
                <i class="pi pi-check"></i>
                <span>标记已解决</span>
              </button>
            </div>
          </div>
        </div>
      </div>

      <div v-if="unsatisfiedDeps.length > 0" class="deps-banner">
        <div class="deps-header">
          <h3><i class="pi pi-info-circle"></i> 有 {{ unsatisfiedDeps.length }} 个未满足的依赖</h3>
          <button
            class="btn-primary small"
            @click="installAllDependencies"
            :disabled="installingDeps"
            title="自动安装全部必需依赖"
          >
            <i v-if="installingDeps" class="pi pi-spin pi-spinner"></i>
            <i v-else class="pi pi-download"></i>
            <span>{{ installingDeps ? '安装中' : '一键安装全部依赖' }}</span>
          </button>
        </div>
        <div class="deps-list">
          <div v-for="dep in unsatisfiedDeps" :key="dep.id" class="dep-item">
            <div class="dep-info">
              <span class="dep-name">{{ dep.mod_id }}</span>
              <span class="dep-required">
                需要: {{ dep.required_mod_id }}
                {{ dep.required_version ? '(' + dep.required_version + ')' : '' }}
                <span v-if="dep.is_optional" class="dep-optional-tag">可选</span>
              </span>
            </div>
            <button
              class="btn-secondary small"
              @click="installSingleDependency(dep)"
              :disabled="installingDeps"
              title="安装此依赖"
            >
              <i class="pi pi-download"></i>
              <span>安装</span>
            </button>
          </div>
        </div>
      </div>

      <div v-if="downloadProgress" class="download-progress-banner">
        <div class="download-progress-header">
          <i class="pi pi-download"></i>
          <span class="download-progress-file">{{ downloadProgress.file_name }}</span>
          <span class="download-progress-text">{{ downloadProgress.progress }}%</span>
          <button class="download-bg-btn" @click="sendModDownloadToBackground">后台下载</button>
        </div>
        <div class="download-progress-track">
          <div class="download-progress-fill" :style="{ width: downloadProgress.progress + '%' }"></div>
        </div>
        <div class="download-progress-detail">
          {{ formatFileSize(downloadProgress.downloaded) }} / {{ formatFileSize(downloadProgress.total) }}
        </div>
      </div>

      <div v-if="importProgress" class="download-progress-banner import-banner">
        <div class="download-progress-header">
          <i class="pi pi-box"></i>
          <span class="download-progress-file">导入整合包中</span>
          <span class="download-progress-text">{{ importPercent }}%</span>
        </div>
        <div class="download-progress-track">
          <div
            class="download-progress-fill"
            :style="{ width: importPercent + '%' }"
          ></div>
        </div>
        <div class="download-progress-detail">{{ importStatusText }}</div>
      </div>

      <div v-if="depInstallProgress" class="download-progress-banner dep-banner">
        <div class="download-progress-header">
          <i class="pi pi-link"></i>
          <span class="download-progress-file">安装依赖中</span>
          <span class="download-progress-text">{{ depInstallProgress.current }} / {{ depInstallProgress.total }}</span>
        </div>
        <div class="download-progress-track">
          <div
            class="download-progress-fill"
            :style="{ width: (depInstallProgress.total > 0 ? (depInstallProgress.current / depInstallProgress.total * 100) : 0) + '%' }"
          ></div>
        </div>
        <div class="download-progress-detail">{{ depInstallProgress.current_dep }}</div>
      </div>

      <div class="select-all-row">
        <label class="checkbox-label">
          <input
            type="checkbox"
            :checked="modStore.allFilteredSelected"
            @change="toggleSelectAll"
          />
          <span>全选 ({{ modStore.filteredMods.length }} 个)</span>
        </label>
        <span v-if="modStore.hasSelection" class="selection-info">
          已选 {{ modStore.selectedModIds.size }} 个
        </span>
      </div>

      <div class="mods-grid">
        <div
          v-for="mod in modStore.filteredMods"
          :key="mod.mod_id"
          class="mod-card"
          :class="{ disabled: !mod.enabled, selected: modStore.selectedModIds.has(mod.mod_id) }"
          title="点击查看模组详情"
          @click="openLocalModDetail(mod)"
        >
          <label class="mod-checkbox" @click.stop>
            <input
              type="checkbox"
              :checked="modStore.selectedModIds.has(mod.mod_id)"
              @change="modStore.toggleSelectMod(mod.mod_id)"
            />
          </label>
          <div class="mod-icon" :style="modLogos[mod.mod_id] ? {} : { background: iconGradient(mod) }">
            <img v-if="modLogos[mod.mod_id]" :src="modLogos[mod.mod_id]" :alt="mod.display_name || mod.file_name" class="mod-icon-img" @error="onIconError(mod.mod_id)" />
            <span v-else class="mod-icon-letter">{{ iconLetter(mod) }}</span>
          </div>
          <div class="mod-info">
            <div class="mod-title-row">
              <h3>{{ mod.display_name || mod.file_name }}</h3>
              <span v-if="mod.platform" class="platform-badge" :class="mod.platform.toLowerCase()">
                {{ mod.platform }}
              </span>
            </div>
            <p class="mod-version">v{{ mod.version || '未知版本' }}</p>
            <p v-if="mod.authors" class="mod-authors">
              <i class="pi pi-user"></i>
              <span>{{ mod.authors }}</span>
            </p>
            <p v-if="mod.description" class="mod-description">{{ mod.description }}</p>
            <div class="mod-tags">
              <span class="mod-loader-tag" :class="mod.mod_loader || 'unknown'">
                {{ mod.mod_loader || '未知加载器' }}
              </span>
              <span class="mod-size-tag">
                <i class="pi pi-file"></i>
                {{ formatFileSize(mod.file_size) }}
              </span>
              <span v-if="!mod.enabled" class="mod-disabled-tag">
                <i class="pi pi-circle"></i>
                已禁用
              </span>
            </div>
          </div>
          <div class="mod-side-actions" @click.stop>
            <div class="mod-toggle">
              <button
                class="toggle-btn"
                :class="{ active: mod.enabled }"
                :title="mod.enabled ? '点击禁用' : '点击启用'"
                @click="toggleMod(mod)"
              >
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div class="mod-actions">
              <button class="action-btn" title="删除" @click="deleteMod(mod)">
                <i class="pi pi-trash"></i>
              </button>
            </div>
          </div>
        </div>

        <div v-if="modStore.filteredMods.length === 0 && modStore.modStats.total > 0" class="empty-state">
          <i class="pi pi-search"></i>
          <h3>未匹配到模组</h3>
          <p>调整筛选条件再试</p>
        </div>

        <div v-if="modStore.modStats.total === 0" class="empty-state">
          <i class="pi pi-th-large"></i>
          <h3>还没有模组</h3>
          <p>点击上方按钮安装模组</p>
        </div>
      </div>
    </div>

    <div v-if="activeTab === 'browse'" class="browse-container">
      <div class="search-bar">
        <div class="search-input-wrapper">
          <i class="pi pi-search"></i>
          <input
            v-model="searchQuery"
            type="text"
            :placeholder="selectedPlatform === 'mcmod' ? '搜索模组（留空可按分类浏览）' : '搜索模组'"
            @keyup.enter="searchMods"
          />
        </div>
        <button class="btn-primary" @click="searchMods" :disabled="searchLoading">
          <i :class="searchLoading ? 'pi pi-spin pi-spinner' : 'pi pi-search'"></i>
          <span>搜索</span>
        </button>
        <select v-model="selectedPlatform" class="filter-select" @change="onPlatformChanged">
          <option value="modrinth">Modrinth</option>
          <option value="curseforge">CurseForge</option>
          <option value="mcmod">MC百科</option>
        </select>
        <select
          v-if="selectedPlatform === 'mcmod'"
          v-model="selectedCategory"
          class="filter-select"
          @change="currentPage = 1; searchMods()"
        >
          <option value="">全部分类</option>
          <option v-for="c in mcmodCategories" :key="c.id" :value="c.id">{{ c.name }}</option>
        </select>
        <select v-model="selectedGameVersion" class="filter-select" @change="searchMods">
          <option value="">所有版本</option>
          <option v-for="v in availableGameVersions" :key="v" :value="v">{{ v }}</option>
        </select>
        <select v-model="selectedLoader" class="filter-select" @change="searchMods">
          <option value="">所有加载器</option>
          <option value="forge">Forge</option>
          <option value="fabric">Fabric</option>
          <option value="quilt">Quilt</option>
          <option value="neoforge">NeoForge</option>
        </select>
        <select v-if="selectedPlatform !== 'mcmod'" v-model="sortBy" class="filter-select" @change="searchMods">
          <option value="downloads">下载量</option>
          <option value="updated">最近更新</option>
          <option value="name">名称</option>
          <option value="popularity">热门</option>
        </select>
        <button
          class="auto-translate-toggle"
          :class="{ active: autoTranslate }"
          :title="autoTranslate ? '自动把英文名称与简介翻译为中文' : '关闭自动翻译'"
          @click="toggleAutoTranslate"
        >
          <i class="pi pi-language"></i>
          <span>自动翻译{{ autoTranslate ? '：开' : '：关' }}</span>
        </button>
      </div>

      <div v-if="searchLoading" class="loading-state">
        <div class="spinner"></div>
        <p>正在搜索</p>
      </div>

      <div v-else class="search-results-grid">
        <div
          v-for="mod in searchResults"
          :key="mod.project_id"
          class="search-result-card"
          :class="{ 'is-installed': isModInstalled(mod) }"
          @click="viewModDetail(mod, $event)"
        >
          <div class="mod-thumbnail">
            <img v-if="mod.logo_url" :src="mod.logo_url" :alt="mod.name" />
            <div v-else class="mod-icon-placeholder">
              <i class="pi pi-th-large"></i>
            </div>
            <span class="platform-badge" :class="mod.platform.toLowerCase()">
              {{ platformLabel(mod.platform) }}
            </span>
            <span v-if="isModInstalled(mod)" class="installed-badge" title="已安装">
              <i class="pi pi-check-circle"></i> 已安装
            </span>
          </div>
          <div class="mod-card-body">
            <h3 class="mod-card-title">{{ mod.translated_name || mod.name }}</h3>
            <p v-if="mod.translated_name" class="mod-card-origin-name">{{ mod.name }}</p>
            <p v-if="mod.author" class="mod-card-author">作者: {{ mod.author }}</p>
            <p class="mod-card-summary">{{ mod.translated_summary || mod.summary }}</p>
            <div class="mod-card-footer">
              <span v-if="mod.platform !== 'Mcmod'" class="download-count">
                <i class="pi pi-download"></i>
                {{ formatDownloads(mod.downloads) }}
              </span>
              <span v-else class="download-count">
                <i class="pi pi-book"></i>
                百科资料
              </span>
              <span class="mod-categories">
                <span v-for="cat in mod.categories.slice(0, 2)" :key="cat" class="category-tag">
                  {{ cat }}
                </span>
              </span>
            </div>
          </div>
        </div>

        <div v-if="searchResults.length === 0 && !searchLoading && hasSearched" class="empty-state">
          <i class="pi pi-search"></i>
          <h3>未找到模组</h3>
          <p>尝试使用不同的搜索词</p>
        </div>

        <div v-if="!hasSearched" class="empty-state">
          <i class="pi pi-globe"></i>
          <h3>浏览模组</h3>
          <p>{{ selectedPlatform === 'mcmod' ? '选择分类或输入关键词开始浏览' : '输入关键词开始搜索模组' }}</p>
        </div>
      </div>

      <div v-if="searchResults.length > 0" class="pagination">
        <button
          class="page-btn"
          :disabled="currentPage <= 1"
          @click="prevPage"
        >
          <i class="pi pi-chevron-left"></i>
        </button>
        <span class="page-info">第 {{ currentPage }} 页</span>
        <button
          class="page-btn"
          :disabled="searchResults.length < pageSize"
          @click="nextPage"
        >
          <i class="pi pi-chevron-right"></i>
        </button>
      </div>
    </div>

    <div v-if="activeTab === 'resourcepacks'">
      <div class="stats-row">
        <div class="stat-item">
          <span class="stat-label">总计</span>
          <span class="stat-value">{{ resourcepackStats.total }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-label">已启用</span>
          <span class="stat-value">{{ resourcepackStats.enabled }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-label">已禁用</span>
          <span class="stat-value">{{ resourcepackStats.disabled }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-label">总大小</span>
          <span class="stat-value">{{ formatFileSize(resourcepackStats.totalSize) }}</span>
        </div>
      </div>

      <div class="toolbar">
        <button class="btn-primary" @click="installResourcepack">
          <i class="pi pi-plus"></i>
          <span>安装资源包</span>
        </button>
        <button class="btn-secondary" @click="rpBrowseMode = !rpBrowseMode" :class="{ active: rpBrowseMode }">
          <i class="pi pi-globe"></i>
          <span>{{ rpBrowseMode ? '返回本地' : '在线浏览' }}</span>
        </button>
        <button class="btn-secondary" @click="onOpenResourcepacksFolder" title="打开 resourcepacks 文件夹">
          <i class="pi pi-folder-open"></i>
          <span>resourcepacks文件夹</span>
        </button>
        <template v-if="!rpBrowseMode">
          <button class="btn-secondary" @click="rpSelectAll = !rpSelectAll" :disabled="resourcepacks.length === 0">
            <i class="pi" :class="rpSelectAll ? 'pi-check-square' : 'pi-square'"></i>
            <span>{{ rpSelectAll ? '取消全选' : '全选' }}</span>
          </button>
          <button class="btn-secondary" @click="batchEnableResourcepacks" :disabled="rpSelectedIds.size === 0">
            <i class="pi pi-check"></i>
            <span>批量启用</span>
          </button>
          <button class="btn-secondary" @click="batchDisableResourcepacks" :disabled="rpSelectedIds.size === 0">
            <i class="pi pi-times"></i>
            <span>批量禁用</span>
          </button>
          <button class="btn-secondary" @click="batchDeleteResourcepacks" :disabled="rpSelectedIds.size === 0">
            <i class="pi pi-trash"></i>
            <span>批量删除</span>
          </button>
        </template>
        <div class="filter-spacer"></div>
        <div class="search-input-wrapper">
          <i class="pi pi-search"></i>
          <input
            v-model="rpSearchInput"
            type="text"
            :placeholder="rpBrowseMode ? '在线搜索资源包' : '搜索资源包'"
            class="filter-input"
            @keyup.enter="rpBrowseMode ? searchResourcepacksOnline() : null"
          />
        </div>
        <button v-if="rpBrowseMode" class="btn-primary" @click="searchResourcepacksOnline" :disabled="rpBrowseLoading">
          <i :class="rpBrowseLoading ? 'pi pi-spin pi-spinner' : 'pi pi-search'"></i>
          <span>搜索</span>
        </button>
        <select v-model="rpEnabledFilter" class="filter-select" v-if="!rpBrowseMode">
          <option value="">全部状态</option>
          <option value="enabled">已启用</option>
          <option value="disabled">已禁用</option>
        </select>
      </div>

      <div v-if="loadingResourcepacks && !rpBrowseMode" class="loading-state">
        <div class="spinner"></div>
        <p>正在加载资源包</p>
      </div>

      <div v-else-if="rpBrowseLoading" class="loading-state">
        <div class="spinner"></div>
        <p>正在搜索资源包</p>
      </div>

      <div v-else-if="rpBrowseMode" class="search-results-grid">
        <div
          v-for="pack in rpOnlineResults"
          :key="pack.project_id"
          class="search-result-card"
          @click="viewOnlineResourcepack(pack)"
        >
          <div class="mod-thumbnail">
            <img v-if="pack.logo_url" :src="pack.logo_url" :alt="pack.name" />
            <div v-else class="mod-icon-placeholder">
              <i class="pi pi-th-large"></i>
            </div>
            <span class="platform-badge" :class="pack.platform.toLowerCase()">
              {{ pack.platform }}
            </span>
          </div>
          <div class="mod-card-body">
            <h3 class="mod-card-title">{{ pack.translated_name || pack.name }}</h3>
            <p v-if="pack.translated_name" class="mod-card-origin-name">{{ pack.name }}</p>
            <p class="mod-card-author">作者: {{ pack.author }}</p>
            <p class="mod-card-summary">{{ pack.translated_summary || pack.summary }}</p>
            <div class="mod-card-footer">
              <span class="download-count">
                <i class="pi pi-download"></i>
                {{ formatDownloads(pack.downloads) }}
              </span>
            </div>
          </div>
        </div>

        <div v-if="rpOnlineResults.length === 0 && !rpBrowseLoading" class="empty-state">
          <i class="pi pi-globe"></i>
          <h3>浏览资源包</h3>
          <p>输入关键词开始搜索资源包</p>
        </div>
      </div>

      <div v-else class="mods-grid">
        <div
          v-for="pack in filteredResourcepacks"
          :key="pack.id"
          class="mod-card"
          :class="{ disabled: !pack.enabled, selected: rpSelectedIds.has(pack.id) }"
        >
          <div class="mod-checkbox">
            <input
              type="checkbox"
              :checked="rpSelectedIds.has(pack.id)"
              @change="toggleRpSelect(pack.id)"
            />
          </div>
          <div class="mod-icon" :style="{ background: packIconGradient(pack) }">
            <img v-if="getRpIconUrl(pack)" :src="getRpIconUrl(pack)" :alt="pack.name" class="mod-icon-img" @error="onRpIconError(pack.id)" />
            <span v-else class="mod-icon-letter">{{ packIconLetter(pack) }}</span>
          </div>
          <div class="mod-info">
            <div class="mod-title-row">
              <h3>{{ pack.name }}</h3>
            </div>
            <p class="mod-version">v{{ pack.version || '未知版本' }}</p>
            <p v-if="pack.description" class="mod-description">{{ pack.description }}</p>
            <div class="mod-tags">
              <span class="mod-size-tag">
                <i class="pi pi-file"></i>
                {{ formatFileSize(pack.size) }}
              </span>
              <span v-if="!pack.enabled" class="mod-disabled-tag">
                <i class="pi pi-circle"></i>
                已禁用
              </span>
            </div>
          </div>
          <div class="mod-side-actions">
            <div class="mod-toggle">
              <button
                class="toggle-btn"
                :class="{ active: pack.enabled }"
                :title="pack.enabled ? '点击禁用' : '点击启用'"
                @click="toggleResourcepack(pack)"
              >
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div class="mod-actions">
              <button class="action-btn" title="删除" @click="deleteResourcepack(pack)">
                <i class="pi pi-trash"></i>
              </button>
            </div>
          </div>
        </div>

        <div v-if="filteredResourcepacks.length === 0 && resourcepacks.length > 0" class="empty-state">
          <i class="pi pi-search"></i>
          <h3>未匹配到资源包</h3>
          <p>调整筛选条件再试</p>
        </div>

        <div v-if="resourcepacks.length === 0" class="empty-state">
          <i class="pi pi-palette"></i>
          <h3>还没有资源包</h3>
          <p>点击上方"安装资源包"按钮导入 .zip 文件, 或切换"在线浏览"从 Modrinth 下载</p>
        </div>
      </div>
    </div>

    <div v-if="activeTab === 'worlds'">
      <div class="stats-row">
        <div class="stat-item">
          <span class="stat-label">总计</span>
          <span class="stat-value">{{ worldStats.total }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-label">收藏</span>
          <span class="stat-value">{{ worldStats.favorite }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-label">总大小</span>
          <span class="stat-value">{{ formatFileSize(worldStats.totalSize) }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-label">活跃</span>
          <span class="stat-value">{{ worldStats.hasActive ? '是' : '否' }}</span>
        </div>
      </div>

      <div class="toolbar">
        <button class="btn-primary" @click="importWorldDialog">
          <i class="pi pi-plus"></i>
          <span>导入世界</span>
        </button>
        <button class="btn-secondary" @click="onOpenWorldsFolder" title="打开 saves 文件夹">
          <i class="pi pi-folder-open"></i>
          <span>saves文件夹</span>
        </button>
        <button class="btn-secondary" :disabled="backingUpWorlds" @click="backupAllWorlds" title="备份当前实例的全部世界">
          <i :class="backingUpWorlds ? 'pi pi-spin pi-spinner' : 'pi pi-shield'"></i>
          <span>备份存档</span>
        </button>
        <button class="btn-secondary" @click="openWorldBackupDialog" title="查看、还原或删除存档备份">
          <i class="pi pi-history"></i>
          <span>备份管理</span>
        </button>
        <div class="filter-spacer"></div>
        <div class="search-input-wrapper">
          <i class="pi pi-search"></i>
          <input
            v-model="worldSearchInput"
            type="text"
            placeholder="搜索世界"
            class="filter-input"
          />
        </div>
        <select v-model="worldFilter" class="filter-select">
          <option value="">全部世界</option>
          <option value="favorite">仅收藏</option>
          <option value="active">仅活跃</option>
        </select>
      </div>

      <div v-if="loadingWorlds" class="loading-state">
        <div class="spinner"></div>
        <p>正在加载世界</p>
      </div>

      <div v-else class="mods-grid">
        <div
          v-for="world in filteredWorlds"
          :key="world.id"
          class="mod-card"
          :class="{ disabled: !world.is_active, favorite: world.is_favorite }"
        >
          <div class="mod-icon" :style="{ background: worldIconGradient(world) }">
            <span class="mod-icon-letter">{{ worldIconLetter(world) }}</span>
          </div>
          <div class="mod-info">
            <div class="mod-title-row">
              <h3>{{ world.name }}</h3>
              <button
                class="favorite-btn"
                :class="{ active: world.is_favorite }"
                :title="world.is_favorite ? '取消收藏' : '收藏'"
                @click="toggleWorldFavorite(world)"
              >
                <i class="pi" :class="world.is_favorite ? 'pi-star-fill' : 'pi-star'"></i>
              </button>
            </div>
            <p class="mod-version">
              <span v-if="world.is_active" class="active-tag">
                <i class="pi pi-circle-on"></i> 活跃
              </span>
              <span>游玩次数: {{ world.play_count }}</span>
            </p>
            <p v-if="world.description" class="mod-description">{{ world.description }}</p>
            <p v-if="world.last_played" class="mod-description">
              上次游玩: {{ world.last_played.split('T')[0] }}
            </p>
            <div class="mod-tags">
              <span class="mod-size-tag">
                <i class="pi pi-file"></i>
                {{ formatFileSize(world.size) }}
              </span>
            </div>
          </div>
          <div class="mod-side-actions">
            <div class="mod-actions world-actions">
              <button
                v-if="!world.is_active"
                class="action-btn"
                title="设为活跃"
                @click="setWorldActive(world)"
              >
                <i class="pi pi-play"></i>
              </button>
              <button class="action-btn" title="导出" @click="exportWorldDialog(world)">
                <i class="pi pi-upload"></i>
              </button>
              <button class="action-btn" title="删除" @click="deleteWorld(world)">
                <i class="pi pi-trash"></i>
              </button>
            </div>
          </div>
        </div>

        <div v-if="filteredWorlds.length === 0 && worlds.length > 0" class="empty-state">
          <i class="pi pi-search"></i>
          <h3>未匹配到世界</h3>
          <p>调整筛选条件再试</p>
        </div>

        <div v-if="worlds.length === 0" class="empty-state">
          <i class="pi pi-globe"></i>
          <h3>还没有世界存档</h3>
          <p>点击上方"导入世界"按钮导入世界存档文件夹</p>
        </div>
      </div>
    </div>

    <!-- 保存模组预设 -->
    <div v-if="showPresetSaveDialog" class="modal-overlay" @click.self="showPresetSaveDialog = false">
      <div class="modal-content" @click.stop>
        <button class="modal-close" @click="showPresetSaveDialog = false">
          <i class="pi pi-times"></i>
        </button>
        <h2>保存模组预设</h2>
        <p class="preset-dialog-hint">
          把当前「已启用」的 {{ enabledModCount }} 个模组保存为一个组合；
          之后切换预设会自动启用组合内的模组、禁用组合外的模组。
        </p>
        <div class="preset-form">
          <input
            v-model="presetNameInput"
            class="preset-name-input"
            placeholder="预设名称，例如：性能优化"
            @keyup.enter="confirmSavePreset"
          />
        </div>
        <div class="preset-dialog-actions">
          <button class="btn-secondary" @click="showPresetSaveDialog = false">取消</button>
          <button
            class="btn-primary"
            :disabled="!presetNameInput.trim() || savingPreset"
            @click="confirmSavePreset"
          >
            <i v-if="savingPreset" class="pi pi-spin pi-spinner"></i>
            <span>{{ savingPreset ? '保存中' : '保存' }}</span>
          </button>
        </div>
      </div>
    </div>

    <div v-if="showWorldBackupDialog" class="modal-overlay" @click.self="showWorldBackupDialog = false">
      <div class="modal-content detail-modal" @click.stop>
        <button class="modal-close" @click="showWorldBackupDialog = false">
          <i class="pi pi-times"></i>
        </button>
        <h2 class="modal-title">存档备份</h2>
        <p class="modal-subtitle">
          备份位于 ZTY/world_backups/{{ currentInstanceId }}，同名世界按时间倒序排列，最旧的会被自动清理。
        </p>

        <div v-if="loadingWorldBackups" class="loading-state">
          <div class="spinner"></div>
          <p>正在加载备份</p>
        </div>
        <div v-else-if="worldBackups.length === 0" class="empty-state">
          <i class="pi pi-inbox"></i>
          <h3>还没有存档备份</h3>
          <p>点击工具栏的「备份存档」按钮立即备份当前全部世界</p>
        </div>
        <div v-else class="world-backup-list">
          <div v-for="backup in worldBackups" :key="backup.path" class="world-backup-item">
            <div class="world-backup-info">
              <span class="world-backup-name">{{ backup.world_name }}</span>
              <span class="world-backup-meta">
                {{ formatBackupTime(backup.created_at) }} · {{ formatFileSize(backup.size) }}
              </span>
            </div>
            <div class="world-backup-actions">
              <button class="action-btn" title="还原此备份" @click="restoreBackup(backup)">
                <i class="pi pi-replay"></i>
              </button>
              <button class="action-btn" title="删除此备份" @click="removeBackup(backup)">
                <i class="pi pi-trash"></i>
              </button>
            </div>
          </div>
        </div>

        <div class="world-backup-footer">
          <button class="btn-secondary" :disabled="loadingWorldBackups" @click="loadWorldBackups">
            <i class="pi pi-refresh"></i>
            <span>刷新</span>
          </button>
          <button class="btn-primary" :disabled="backingUpWorlds" @click="backupAllWorlds">
            <i :class="backingUpWorlds ? 'pi pi-spin pi-spinner' : 'pi pi-shield'"></i>
            <span>立即备份</span>
          </button>
        </div>
      </div>
    </div>

    <!-- 已安装模组详情 (本地/平台均可查看) -->
    <div v-if="showLocalDetailModal && selectedLocalMod" class="modal-overlay" @click.self="showLocalDetailModal = false">
      <div class="modal-content detail-modal local-detail-modal">
        <button class="modal-close" @click="showLocalDetailModal = false">
          <i class="pi pi-times"></i>
        </button>

        <div class="detail-content">
          <div class="detail-header">
            <div class="detail-icon">
              <img v-if="modLogos[selectedLocalMod.mod_id]" :src="modLogos[selectedLocalMod.mod_id]" :alt="selectedLocalMod.display_name" />
              <div v-else class="mod-icon-placeholder large">
                <i class="pi pi-th-large"></i>
              </div>
            </div>
            <div class="detail-title">
              <h2>{{ selectedLocalMod.display_name || selectedLocalMod.file_name }}</h2>
              <p class="detail-author">版本: {{ selectedLocalMod.version || '未知' }}</p>
              <div class="detail-stats">
                <span v-if="selectedLocalMod.platform" class="platform-badge" :class="selectedLocalMod.platform.toLowerCase()">
                  {{ selectedLocalMod.platform }}
                </span>
                <span v-else class="platform-badge local">本地导入</span>
                <span class="mod-size-tag">
                  <i class="pi pi-file"></i>
                  {{ formatFileSize(selectedLocalMod.file_size) }}
                </span>
                <span class="mod-loader-tag" :class="selectedLocalMod.mod_loader || 'unknown'">
                  {{ selectedLocalMod.mod_loader || '未知加载器' }}
                </span>
              </div>
            </div>
          </div>

          <div class="detail-section">
            <h3 class="detail-section-title">模组信息</h3>
            <div class="local-detail-rows">
              <div class="local-detail-row">
                <span class="local-detail-label">文件名</span>
                <span class="local-detail-value">{{ selectedLocalMod.file_name }}</span>
              </div>
              <div class="local-detail-row">
                <span class="local-detail-label">模组 ID</span>
                <span class="local-detail-value">{{ selectedLocalMod.internal_mod_id || selectedLocalMod.mod_id }}</span>
              </div>
              <div class="local-detail-row">
                <span class="local-detail-label">作者</span>
                <span class="local-detail-value">{{ selectedLocalMod.authors || '未知' }}</span>
              </div>
              <div class="local-detail-row">
                <span class="local-detail-label">状态</span>
                <span class="local-detail-value">{{ selectedLocalMod.enabled ? '已启用' : '已禁用' }}</span>
              </div>
            </div>
          </div>

          <div v-if="selectedLocalMod.description" class="detail-section">
            <h3 class="detail-section-title">描述</h3>
            <p class="local-detail-desc">{{ selectedLocalMod.description }}</p>
          </div>

          <p v-if="!selectedLocalMod.platform" class="local-detail-hint">
            <i class="pi pi-wifi"></i>
            未能在 Modrinth 找到该模组的在线项目（可能仅发布在 CurseForge 或名称不匹配），当前显示的是本地 jar 内信息。
          </p>
        </div>
      </div>
    </div>

    <div v-if="showDetailModal" class="modal-overlay" @click.self="closeModDetail">
      <div ref="detailPanelRef" class="modal-content detail-modal">
        <button class="modal-close" @click="closeModDetail">
          <i class="pi pi-times"></i>
        </button>

        <div v-if="detailLoading && !selectedMod" class="loading-state">
          <div class="spinner"></div>
          <p>加载中</p>
        </div>

        <div v-else-if="selectedMod" class="detail-content">
          <div class="detail-header">
            <div class="detail-icon">
              <img v-if="selectedMod.logo_url" :src="selectedMod.logo_url" :alt="selectedMod.name" />
              <div v-else class="mod-icon-placeholder large">
                <i class="pi pi-th-large"></i>
              </div>
            </div>
            <div class="detail-title">
              <h2>{{ selectedMod.name }}</h2>
              <p v-if="selectedMod.author" class="detail-author">作者: {{ selectedMod.author }}</p>
              <div class="detail-stats">
                <span><i class="pi pi-download"></i> {{ formatDownloads(selectedMod.downloads) }}</span>
                <span v-if="selectedMod.followers"><i class="pi pi-users"></i> {{ formatDownloads(selectedMod.followers) }}</span>
                <span class="platform-badge" :class="selectedMod.platform.toLowerCase()">
                  {{ platformLabel(selectedMod.platform) }}
                </span>
              </div>
            </div>
          </div>

          <div class="detail-categories">
            <span v-for="cat in selectedMod.categories" :key="cat" class="category-tag">
              {{ cat }}
            </span>
          </div>

          <div class="detail-summary">
            <p>{{ selectedMod.summary }}</p>
          </div>

          <div v-if="selectedMod.platform === 'Mcmod'" class="detail-section mcmod-source-section">
            <h3>MC百科</h3>
            <p class="mcmod-source-hint">
              MC百科提供模组资料与分类；模组文件托管在 Modrinth / CurseForge，下载时会自动读取对应平台的版本列表。
            </p>
            <div class="mcmod-source-actions">
              <button
                v-if="selectedMod.modrinth_slug"
                class="btn-primary small"
                @click="openPlatformDetail('modrinth', selectedMod.modrinth_slug)"
              >
                <i class="pi pi-download"></i>
                <span>在 Modrinth 下载</span>
              </button>
              <button
                v-if="selectedMod.curseforge_slug"
                class="btn-primary small"
                @click="openPlatformDetail('curseforge', selectedMod.curseforge_slug)"
              >
                <i class="pi pi-download"></i>
                <span>在 CurseForge 下载</span>
              </button>
              <button
                v-if="selectedMod.website_url"
                class="btn-secondary small"
                @click="openExternalUrl(selectedMod.website_url)"
              >
                <i class="pi pi-external-link"></i>
                <span>打开百科页面</span>
              </button>
              <button
                class="btn-secondary small"
                @click="openMcmodDownloadPage(selectedMod.project_id)"
              >
                <i class="pi pi-download"></i>
                <span>打开百科下载页</span>
              </button>
              <button
                v-if="selectedMod.source_url"
                class="btn-secondary small"
                @click="openExternalUrl(selectedMod.source_url)"
              >
                <i class="pi pi-github"></i>
                <span>源码 / 项目主页</span>
              </button>
            </div>
            <p
              v-if="!selectedMod.modrinth_slug && !selectedMod.curseforge_slug"
              class="mcmod-source-hint warning"
            >
              未在该模组的百科页面找到 Modrinth / CurseForge 下载链接，可点击「打开百科页面」查看作者提供的下载方式。
            </p>
          </div>

          <div v-if="selectedMod.platform === 'Mcmod' && selectedMod.description" class="detail-section">
            <h3>模组介绍</h3>
            <p class="detail-description">{{ selectedMod.description }}</p>
          </div>

          <div class="detail-section">
            <h3>版本列表</h3>
            <div v-if="versionsLoading" class="loading-state small">
              <div class="spinner small"></div>
            </div>
            <div v-else-if="modVersions.length === 0" class="empty-state small">
              <i class="pi pi-inbox"></i>
              <h3>暂无可下载版本</h3>
              <p v-if="selectedMod.platform === 'Mcmod'">该模组在 MC百科没有关联到可用的 Modrinth / CurseForge 项目</p>
              <p v-else>该平台没有返回适合当前筛选条件的版本</p>
            </div>
            <div v-else class="versions-list">
              <div
                v-for="version in modVersions"
                :key="version.version_id"
                class="version-item"
                :class="{ installed: isVersionInstalled(version) }"
              >
                <div class="version-info">
                  <h4>
                    {{ version.name }}
                    <span v-if="isVersionInstalled(version)" class="version-installed-tag">
                      <i class="pi pi-check-circle"></i> 已安装
                    </span>
                  </h4>
                  <p class="version-meta">
                    <span class="release-type" :class="version.release_type">
                      {{ version.release_type }}
                    </span>
                    <span>{{ version.date_published.split('T')[0] }}</span>
                    <span><i class="pi pi-download"></i> {{ formatDownloads(version.downloads) }}</span>
                  </p>
                  <div class="version-tags">
                    <span v-for="gv in version.game_versions.slice(0, 3)" :key="gv" class="version-tag">
                      {{ gv }}
                    </span>
                    <span v-for="ld in version.loaders" :key="ld" class="loader-tag">
                      <img :src="loaderIcon(ld)" alt="" class="mc-icon version-loader-icon" />
                      {{ ld }}
                    </span>
                  </div>
                </div>
                <div class="version-actions">
                  <button
                    v-if="!isVersionInstalled(version)"
                    class="btn-primary small"
                    :disabled="downloadingVersion === version.version_id"
                    @click="downloadMod(version)"
                  >
                    <i v-if="downloadingVersion === version.version_id" class="pi pi-spin pi-spinner"></i>
                    <i v-else class="pi pi-download"></i>
                    <span>
                      {{
                        downloadingVersion === version.version_id
                          ? downloadProgress
                            ? `下载中 ${Math.round(downloadProgress.progress)}%`
                            : '下载中'
                          : '下载'
                      }}
                    </span>
                  </button>
                  <span v-else class="version-installed-label">
                    <i class="pi pi-check"></i> 当前版本
                  </span>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div v-if="showInstallDialog" class="modal-overlay" @click.self="showInstallDialog = false">
      <div class="modal-content">
        <button class="modal-close" @click="showInstallDialog = false">
          <i class="pi pi-times"></i>
        </button>
        <h2>安装模组</h2>
        <div class="install-options three-col">
          <button class="install-option" @click="installFromFile">
            <i class="pi pi-file"></i>
            <h3>从文件安装</h3>
            <p>可一次选择多个本地 .jar 文件</p>
          </button>
          <button class="install-option" @click="goToBrowse">
            <i class="pi pi-globe"></i>
            <h3>在线浏览</h3>
            <p>从 Modrinth / CurseForge / MC百科 搜索</p>
          </button>
          <button class="install-option" @click="importModpack">
            <i class="pi pi-box"></i>
            <h3>导入整合包</h3>
            <p>支持 Modrinth .zip</p>
          </button>
        </div>
        <div class="install-divider"></div>
        <button class="btn-secondary full-width" @click="showInstallDialog = false; openExportDialog()">
          <i class="pi pi-upload"></i>
          <span>导出当前实例为整合包</span>
        </button>
      </div>
    </div>

    <div v-if="showExportDialog" class="modal-overlay" @click.self="showExportDialog = false">
      <div class="modal-content">
        <button class="modal-close" @click="showExportDialog = false">
          <i class="pi pi-times"></i>
        </button>
        <h2>导出整合包</h2>
        <p class="preset-dialog-hint">
          将当前实例已启用的 {{ modStore.enabledMods.length }} 个模组导出为 Modrinth 整合包 .zip 文件。带平台信息的模组会写入 modrinth.index.json, 无平台信息的模组会直接打包到 overrides/mods。
        </p>
        <div class="export-instance-info">
          <i class="pi pi-info-circle"></i>
          <span>当前实例: Minecraft <strong>{{ currentGameVersion || '未选择' }}</strong> + 加载器 <strong>{{ currentModLoader || '未知' }}</strong></span>
        </div>
        <div class="export-form">
          <div class="form-row">
            <label>格式</label>
            <div class="format-selector">
              <button
                class="format-btn"
                :class="{ active: true }"
                disabled
              >
                <i class="pi pi-box"></i>
                <span>Modrinth</span>
              </button>
            </div>
          </div>
          <div class="form-row">
            <label for="export-name">名称</label>
            <input id="export-name" v-model="exportName" type="text" placeholder="ZTY Export" class="filter-input" />
          </div>
          <div class="form-row">
            <label for="export-version">版本</label>
            <input id="export-version" v-model="exportVersion" type="text" placeholder="1.0.0" class="filter-input" />
          </div>
          <div class="form-row">
            <label for="export-author">作者</label>
            <input id="export-author" v-model="exportAuthor" type="text" placeholder="ZTY User" class="filter-input" />
          </div>
        </div>

        <div v-if="exportProgress" class="download-progress-banner">
          <div class="download-progress-header">
            <i class="pi pi-upload"></i>
            <span class="download-progress-file">导出中</span>
            <span class="download-progress-text">{{ exportProgress.current }} / {{ exportProgress.total }}</span>
          </div>
          <div class="download-progress-track">
            <div
              class="download-progress-fill"
              :style="{ width: (exportProgress.total > 0 ? (exportProgress.current / exportProgress.total * 100) : 0) + '%' }"
            ></div>
          </div>
          <div class="download-progress-detail">{{ exportProgress.current_file }}</div>
        </div>

        <div class="preset-dialog-actions">
          <button class="btn-secondary" @click="showExportDialog = false" :disabled="exporting">取消</button>
          <button class="btn-primary" @click="doExportModpack" :disabled="exporting">
            <i v-if="exporting" class="pi pi-spin pi-spinner"></i>
            <i v-else class="pi pi-upload"></i>
            <span>{{ exporting ? '导出中' : '选择位置并导出' }}</span>
          </button>
        </div>
      </div>
    </div>

    <div v-if="showDepResultDialog" class="modal-overlay" @click.self="showDepResultDialog = false">
      <div class="modal-content">
        <button class="modal-close" @click="showDepResultDialog = false">
          <i class="pi pi-times"></i>
        </button>
        <h2>依赖安装结果</h2>
        <p class="preset-dialog-hint">
          成功 {{ depResultSummary.success }} 个, 跳过 {{ depResultSummary.skipped }} 个, 失败 {{ depResultSummary.failed }} 个
        </p>
        <div class="dep-result-list">
          <div
            v-for="(item, idx) in depResultDetails"
            :key="idx"
            class="dep-result-item"
            :class="item.status"
          >
            <i class="pi" :class="item.status === 'success' ? 'pi-check-circle' : item.status === 'skipped' ? 'pi-minus-circle' : 'pi-times-circle'"></i>
            <div class="dep-result-info">
              <h4>{{ item.name || item.project_id }}</h4>
              <p v-if="item.status === 'success'">安装成功</p>
              <p v-else-if="item.status === 'skipped'">{{ item.reason || '已跳过' }}</p>
              <p v-else class="dep-result-error">{{ item.reason || '安装失败' }}</p>
            </div>
          </div>
          <div v-if="depResultDetails.length === 0" class="empty-state">
            <i class="pi pi-info-circle"></i>
            <h3>无详情</h3>
          </div>
        </div>
        <div class="preset-dialog-actions">
          <button class="btn-primary" @click="showDepResultDialog = false">关闭</button>
        </div>
      </div>
    </div>

    <div v-if="showDepVersionDialog" class="modal-overlay" @click.self="showDepVersionDialog = false">
      <div class="modal-content">
        <button class="modal-close" @click="showDepVersionDialog = false">
          <i class="pi pi-times"></i>
        </button>
        <h2>选择依赖版本</h2>
        <p class="preset-dialog-hint">
          以下依赖需选择安装版本。点击"使用最新"快速安装, 或从下拉列表选择特定版本。
        </p>
        <div class="dep-version-list">
          <div v-for="(dep, idx) in depVersionChoices" :key="idx" class="dep-version-item">
            <div class="dep-version-info">
              <h4>{{ dep.name || dep.project_id }}</h4>
              <p v-if="dep.required_version">要求版本: {{ dep.required_version }} ({{ dep.version_match_mode }})</p>
              <p v-if="dep.is_optional" class="dep-optional-tag">可选依赖</p>
            </div>
            <select v-model="depVersions[dep.project_id]" class="filter-select">
              <option v-for="v in dep.available_versions" :key="v.version_id" :value="v.version_id">
                {{ v.name }} ({{ v.game_versions.join(', ') }})
              </option>
            </select>
          </div>
          <div v-if="depVersionChoices.length === 0" class="empty-state">
            <i class="pi pi-check-circle"></i>
            <h3>无需选择版本</h3>
            <p>所有依赖均可自动匹配兼容版本</p>
          </div>
        </div>
        <div class="preset-dialog-actions">
          <button class="btn-secondary" @click="showDepVersionDialog = false">取消</button>
          <button class="btn-primary" @click="confirmInstallDependenciesWithVersions" :disabled="depVersionChoices.length === 0">
            <i class="pi pi-download"></i>
            <span>安装选中版本</span>
          </button>
        </div>
      </div>
    </div>

    <div v-if="showOptionalFilesDialog" class="modal-overlay" @click.self="showOptionalFilesDialog = false">
      <div class="modal-content">
        <button class="modal-close" @click="showOptionalFilesDialog = false">
          <i class="pi pi-times"></i>
        </button>
        <h2>选择可选模组</h2>
        <p class="preset-dialog-hint">
          此整合包包含 {{ optionalFiles.length }} 个可选模组。勾选需要安装的模组, 然后点击"继续导入"。
        </p>
        <div class="optional-files-list">
          <label v-for="(file, idx) in optionalFiles" :key="idx" class="optional-file-item">
            <input type="checkbox" v-model="optionalFilesSelected[idx]" />
            <div class="optional-file-info">
              <h4>{{ file.name || file.file_name }}</h4>
              <p>{{ file.file_name }} ({{ formatFileSize(file.size || 0) }})</p>
            </div>
          </label>
        </div>
        <div class="preset-dialog-actions">
          <button class="btn-secondary" @click="showOptionalFilesDialog = false">取消</button>
          <button class="btn-primary" @click="confirmImportWithOptional">
            <i class="pi pi-download"></i>
            <span>继续导入</span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted, watch, reactive } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import { MOD_EXPAND_NAME, startSharedTransition } from '@/utils/expandMotion'
import { useRoute, useRouter } from 'vue-router'
import { listen } from '@tauri-apps/api/event'
import { useModStore } from '@/stores/mod'
import type { Mod } from '@/stores/mod'
import { useVersionStore, gameVersionOf } from '@/stores/version'
import { useDownloadCenterStore } from '@/stores/downloadCenter'
import * as api from '@/api'
import { openInternalBrowser } from '@/api/browser'
import { loaderIcon } from '@/utils/mcIcons'
import type {
  ModPlatformSearchResult,
  ModPlatformDetail,
  ModPlatformVersion,
  ModUpdateInfo,
  ModConflict,
  ModDependency,
  ModDownloadProgress,
  ModpackImportProgress,
  DependencyInstallProgress,
  ResourcePack,
  WorldInfo,
  ModpackExportProgress,
} from '@/api'
import { describeModpackProgress } from '@/utils/modpackImport'

const router = useRouter()
const route = useRoute()
const modStore = useModStore()
const versionStore = useVersionStore()
const downloadCenter = useDownloadCenterStore()

/** 用户是否把当前模组下载转到了后台 */
const modDownloadBackgrounded = ref(false)

const activeTab = ref<'installed' | 'browse' | 'resourcepacks' | 'worlds'>('installed')
const showInstallDialog = ref(false)
const showDetailModal = ref(false)
const showLocalDetailModal = ref(false)
const selectedLocalMod = ref<any>(null)
/** 当前详情对应的共享元素名称（搜索结果卡片 → 详情弹窗） */
const detailSharedKey = ref('')
/** 详情弹窗面板（共享元素终点） */
const detailPanelRef = ref<HTMLElement | null>(null)
/** 打开详情时点击的那张卡片（关闭时收拢回这里） */
let detailSharedCard: HTMLElement | null = null



/** 点击已安装模组卡片: 有平台信息直接打开在线详情, 本地模组先尝试匹配 Modrinth */
async function openLocalModDetail(mod: any) {
  // 已关联平台项目 → 直接展示在线详情 (简介/图片/版本列表)
  if (mod.platform && mod.project_id) {
    selectedLocalMod.value = null
    await viewModDetail({ platform: mod.platform, project_id: mod.project_id } as any)
    return
  }

  // 本地导入的模组: 按模组 ID / 名称在 Modrinth / CurseForge / MC百科 反查, 成功后写回数据库并展示在线详情
  try {
    const matched = await api.resolveLocalModPlatform(currentInstanceId.value, mod.mod_id)
    if (matched && matched.platform && matched.project_id) {
      await modStore.loadMods()
      await loadModLogos()
      selectedLocalMod.value = null
      await viewModDetail({ platform: matched.platform, project_id: matched.project_id } as any)
      return
    }
  } catch (e) {
    console.warn('匹配模组在线资料失败:', e)
  }

  // 未匹配到在线项目 → 显示本地 jar 信息
  selectedLocalMod.value = mod
  showLocalDetailModal.value = true
}

const detailLoading = ref(false)
const versionsLoading = ref(false)
const downloadingVersion = ref<string | null>(null)
const checkingUpdates = ref(false)
const updatingMod = ref<string | null>(null)
const updateList = ref<ModUpdateInfo[]>([])
// 可更新数量在多处展示, 统一算一次
const updateCount = computed(() => updateList.value.filter((u) => u.has_update).length)
const conflicts = ref<ModConflict[]>([])
const unsatisfiedDeps = ref<ModDependency[]>([])
const loadingConflicts = ref(false)
const loadingDeps = ref(false)

// 下载/导入/依赖安装进度
const downloadProgress = ref<ModDownloadProgress | null>(null)
const importProgress = ref<ModpackImportProgress | null>(null)
/** 导入进度条百分比与阶段文案 (下载/入库/解压分开显示) */
const importPercent = ref(0)
const importStatusText = ref('')
const depInstallProgress = ref<DependencyInstallProgress | null>(null)

/** 统一处理后端整合包导入进度事件 */
function handleModpackProgress(payload: ModpackImportProgress | null | undefined) {
  if (!payload) return
  importProgress.value = payload
  const view = describeModpackProgress(payload)
  if (view.percent !== null) importPercent.value = view.percent
  if (view.text) importStatusText.value = view.text
}

// 冲突禁用
const disablingMod = ref<string | null>(null)

// 依赖安装
const installingDeps = ref(false)

// 模组真实图标 URL 映射 (mod_id -> logo_url)
const modLogos = ref<Record<string, string>>({})

// 整合包导出对话框
const showExportDialog = ref(false)
const exportFormat = ref<'modrinth'>('modrinth')
const exportName = ref('')
const exportVersion = ref('1.0.0')
const exportAuthor = ref('')
const exporting = ref(false)
const exportProgress = ref<ModpackExportProgress | null>(null)

// 资源包管理
const resourcepacks = ref<ResourcePack[]>([])
const loadingResourcepacks = ref(false)
const rpSearchInput = ref('')
const rpEnabledFilter = ref('')
const rpSelectedIds = ref<Set<number>>(new Set())
const rpSelectAll = ref(false)
const rpBrowseMode = ref(false)
const rpBrowseLoading = ref(false)
const rpOnlineResults = ref<ModPlatformSearchResult[]>([])
const rpOnlinePlatform = ref('modrinth')
const rpIconUrls = ref<Record<number, string>>({})

// 资源包图标 URL (从 pack.png 提取后存到缓存目录)
let _convertFileSrc: ((path: string) => string) | null = null
try {
  // 动态导入避免在浏览器模式下崩溃
  import('@tauri-apps/api/core').then(m => {
    _convertFileSrc = m.convertFileSrc
  }).catch(() => {})
} catch {}

function getRpIconUrl(pack: ResourcePack): string | undefined {
  if (rpIconUrls.value[pack.id]) return rpIconUrls.value[pack.id]
  if (!_convertFileSrc) return undefined
  try {
    const baseDir = (window as any).__APP_BASE_DIR__ || ''
    let rpId = pack.file_name || ''
    if (rpId.endsWith('.zip')) rpId = rpId.slice(0, -4)
    if (rpId.endsWith('.resourcepack')) rpId = rpId.slice(0, -12)
    if (rpId && baseDir) {
      const iconPath = `${baseDir}/cache/resourcepack_icons/${rpId}.png`
      return _convertFileSrc(iconPath)
    }
  } catch {}
  return undefined
}

function onRpIconError(packId: number) {
  // 图标加载失败时不做处理, 保持字母占位符
  const next = { ...rpIconUrls.value }
  delete next[packId]
  rpIconUrls.value = next
}

const filteredResourcepacks = computed(() => {
  let result = resourcepacks.value
  if (rpEnabledFilter.value === 'enabled') result = result.filter(p => p.enabled)
  else if (rpEnabledFilter.value === 'disabled') result = result.filter(p => !p.enabled)
  if (rpSearchInput.value.trim()) {
    const s = rpSearchInput.value.trim().toLowerCase()
    result = result.filter(p =>
      (p.name || '').toLowerCase().includes(s) ||
      (p.file_name || '').toLowerCase().includes(s) ||
      (p.description || '').toLowerCase().includes(s)
    )
  }
  return result
})

const resourcepackStats = computed(() => ({
  total: resourcepacks.value.length,
  enabled: resourcepacks.value.filter(p => p.enabled).length,
  disabled: resourcepacks.value.filter(p => !p.enabled).length,
  totalSize: resourcepacks.value.reduce((acc, p) => acc + p.size, 0),
}))

// 世界存档管理
const worlds = ref<WorldInfo[]>([])
const loadingWorlds = ref(false)
const worldSearchInput = ref('')
const worldFilter = ref('')

// 存档备份
const showWorldBackupDialog = ref(false)
const worldBackups = ref<api.WorldBackupEntry[]>([])
const loadingWorldBackups = ref(false)
const backingUpWorlds = ref(false)

// 模组组合预设
const showPresetMenu = ref(false)
const showPresetSaveDialog = ref(false)
const presetNameInput = ref('')
const savingPreset = ref(false)
const enabledModCount = computed(() => modStore.modStats.enabled)

const filteredWorlds = computed(() => {
  let result = worlds.value
  if (worldFilter.value === 'favorite') result = result.filter(w => w.is_favorite)
  else if (worldFilter.value === 'active') result = result.filter(w => w.is_active)
  if (worldSearchInput.value.trim()) {
    const s = worldSearchInput.value.trim().toLowerCase()
    result = result.filter(w =>
      (w.name || '').toLowerCase().includes(s) ||
      (w.file_name || '').toLowerCase().includes(s) ||
      (w.description || '').toLowerCase().includes(s)
    )
  }
  return result
})

const worldStats = computed(() => ({
  total: worlds.value.length,
  favorite: worlds.value.filter(w => w.is_favorite).length,
  totalSize: worlds.value.reduce((acc, w) => acc + w.size, 0),
  hasActive: worlds.value.some(w => w.is_active),
}))

// 已安装列表筛选
const searchInput = ref('')
const loaderFilter = ref('')
const enabledFilter = ref('')

// P2-26: 在线浏览筛选持久化到 localStorage
const lsKey = 'modsview_browse_filters'
function loadBrowseFiltersFromStorage(): Partial<{ platform: string; loader: string; gameVersion: string; sortBy: string }> {
  try {
    const raw = localStorage.getItem(lsKey)
    if (raw) return JSON.parse(raw)
  } catch {}
  return {}
}
function saveBrowseFiltersToStorage() {
  try {
    localStorage.setItem(lsKey, JSON.stringify({
      platform: selectedPlatform.value,
      loader: selectedLoader.value,
      gameVersion: selectedGameVersion.value,
      sortBy: sortBy.value,
    }))
  } catch {}
}

const savedFilters = loadBrowseFiltersFromStorage()
const selectedPlatform = ref(savedFilters.platform || 'modrinth')
const searchQuery = ref('')
const selectedLoader = ref(savedFilters.loader || '')
const selectedGameVersion = ref(savedFilters.gameVersion || '')
const sortBy = ref(savedFilters.sortBy || 'downloads')
/** MC百科主分类 (与后端 CATEGORIES 保持一致) */
const mcmodCategories = [
  { id: '1', name: '科技' },
  { id: '2', name: '魔法' },
  { id: '23', name: '实用' },
  { id: '3', name: '冒险' },
  { id: '4', name: '农业' },
  { id: '5', name: '装饰' },
  { id: '24', name: '辅助' },
  { id: '21', name: '魔改' },
]
const selectedCategory = ref('')
const searchLoading = ref(false)
const hasSearched = ref(false)
const searchResults = ref<ModPlatformSearchResult[]>([])
const currentPage = ref(1)
const AUTO_TRANSLATE_KEY = 'zty_auto_translate'
const autoTranslate = ref(localStorage.getItem(AUTO_TRANSLATE_KEY) !== '0')
// MC百科每页约 30 条, 其余平台保持 20 条
const pageSize = computed(() => (selectedPlatform.value === 'mcmod' ? 30 : 20))

/** 平台显示名 (后端枚举值为 Modrinth / CurseForge / Mcmod) */
function platformLabel(platform?: string | null): string {
  if (!platform) return ''
  const key = platform.toLowerCase()
  if (key === 'mcmod') return 'MC百科'
  if (key === 'curseforge') return 'CurseForge'
  if (key === 'modrinth') return 'Modrinth'
  return platform
}

/** 切换平台: 清空 MC百科分类并重新搜索 */
function onPlatformChanged() {
  selectedCategory.value = ''
  currentPage.value = 1
  void searchMods()
}

// 筛选变化时保存到 localStorage
watch([selectedPlatform, selectedLoader, selectedGameVersion, sortBy], () => {
  saveBrowseFiltersToStorage()
})

const selectedMod = ref<ModPlatformDetail | null>(null)
const modVersions = ref<ModPlatformVersion[]>([])

const availableGameVersions = computed(() => {
  const versions = new Set<string>()
  versionStore.versions.forEach(v => {
    const baseVersion = gameVersionOf(v)
    if (baseVersion) {
      versions.add(baseVersion)
    }
  })
  return Array.from(versions).sort().reverse()
})

// 可选择的实例: 全局 + 所有已安装版本
const installedVersions = computed(() => versionStore.versions.filter(v => v.installed))

// 当前选择的实例 id: "global" 或版本 id
const activeInstanceId = ref('global')
// 实例选择持久化: 刷新/重新进入页面后仍停留在之前选择的实例
const INSTANCE_STORAGE_KEY = 'zty_mods_active_instance'
function loadStoredInstance(): string | null {
  try {
    return localStorage.getItem(INSTANCE_STORAGE_KEY)
  } catch {
    return null
  }
}
// 版本列表首次加载完成后, 按上次选择或当前选中版本决定实例; 之后由用户显式选择
let instanceInitialized = false
const copyingGlobal = ref(false)

/** 默认实例: 当前游戏版本已隔离则用该版本, 否则用全局 */
function defaultInstanceId(): string {
  const version = versionStore.selectedVersion
  return version && version.isolated === true ? (version.id || 'global') : 'global'
}

/** 路由携带的实例: 从版本卡片「模组」进来时锁定目标实例, 不跟历史选择走 */
const requestedInstanceId = computed(() => {
  const raw = route.query.instance
  return typeof raw === 'string' && raw.length > 0 ? raw : null
})

// 版本列表变化: 初始化默认实例 / 所选版本被删除时回退到全局
watch(
  () => versionStore.versions,
  () => {
    // 等版本列表真正加载出来后再决定默认实例 (初始空列表不能作为初始化依据)
    if (!instanceInitialized && versionStore.versions.length > 0) {
      const stored = loadStoredInstance()
      const storedValid = !!stored &&
        (stored === 'global' || versionStore.versions.some(v => v.id === stored))
      const requested = requestedInstanceId.value
      const requestedValid = !!requested &&
        (requested === 'global' || versionStore.versions.some(v => v.id === requested))
      // 优先跟随当前选中/启动的版本: 隔离版本直接进入它自己的实例,
      // 避免从版本页启动 NeoForge 后模组页仍停留在全局目录.
      const selected = versionStore.selectedVersion
      if (requestedValid) {
        activeInstanceId.value = requested as string
        try {
          localStorage.setItem(INSTANCE_STORAGE_KEY, requested as string)
        } catch {
          void 0
        }
      } else if (selected && selected.isolated && selected.id) {
        activeInstanceId.value = selected.id
      } else {
        activeInstanceId.value = storedValid ? (stored as string) : defaultInstanceId()
      }
      instanceInitialized = true
      return
    }
    if (activeInstanceId.value !== 'global' &&
        !versionStore.versions.some(v => v.id === activeInstanceId.value)) {
      activeInstanceId.value = 'global'
    }
  },
  { immediate: true }
)

// 当前实例对应的版本 (全局实例沿用当前选中的游戏版本, 仅用于显示加载器/游戏版本信息)
const instanceVersion = computed(() => {
  if (activeInstanceId.value === 'global') return versionStore.selectedVersion
  return versionStore.versions.find(v => v.id === activeInstanceId.value) || null
})

// 当前实例: 未隔离版本的游戏只会读取全局 mods 目录,
// 因此选中这类版本时统一按 "global" 处理, 保证手动拷入全局 mods 的模组也能看到.
const currentInstanceId = computed(() => {
  if (activeInstanceId.value === 'global') return 'global'
  const version = instanceVersion.value
  if (version && version.isolated !== true) return 'global'
  return activeInstanceId.value
})

const LOADER_DISPLAY_NAMES: Record<string, string> = {
  fabric: 'Fabric',
  forge: 'Forge',
  quilt: 'Quilt',
  neoforge: 'NeoForge',
}

/** 加载器显示名 (空/null 显示为原版) */
function getLoaderLabel(loader?: string | null): string {
  const ml = (loader || '').toLowerCase()
  return LOADER_DISPLAY_NAMES[ml] || '原版'
}

/** 当前版本实际安装的加载器 (空字符串表示原版) */
const instanceLoaderId = computed(() => (instanceVersion.value?.mod_loader || '').toLowerCase())
const instanceLoaderName = computed(() => LOADER_DISPLAY_NAMES[instanceLoaderId.value] || '原版')

/** 当前实例中与版本加载器不匹配的模组 (例如原版版本里放了 NeoForge 模组) */
const loaderMismatchMods = computed(() => {
  if (!instanceVersion.value) return []
  const expected = instanceLoaderId.value
  return modStore.mods.filter(m => {
    if (m.instance_id !== currentInstanceId.value) return false
    const ml = (m.mod_loader || '').toLowerCase()
    // 未识别加载器的本地模组不参与判定, 避免误报
    if (!ml || ml === 'unknown' || ml === 'vanilla') return false
    return ml !== expected
  })
})

/** 不匹配模组需要的加载器名称 (去重) */
const mismatchLoaderNames = computed(() => {
  const names = new Set<string>()
  loaderMismatchMods.value.forEach(m => {
    const ml = (m.mod_loader || '').toLowerCase()
    names.add(LOADER_DISPLAY_NAMES[ml] || m.mod_loader || '未知')
  })
  return Array.from(names).join('、')
})

/** 去版本页安装加载器 */
function goInstallLoader() {
  router.push('/versions')
}

// P1-14: 当前实例的游戏版本和加载器 (用于导出对话框显示和传递参数)
const currentGameVersion = computed(() => {
  const v = instanceVersion.value
  if (!v) return ''
  return gameVersionOf(v)
})

const currentModLoader = computed(() => {
  const v = instanceVersion.value
  if (!v) return ''
  // 从版本信息推断加载器类型
  const id = (v.id || '').toLowerCase()
  if (v.inherits_from) {
    // 是模组加载器版本
    if (id.includes('forge')) return 'forge'
    if (id.includes('fabric')) return 'fabric'
    if (id.includes('quilt')) return 'quilt'
    if (id.includes('neoforge')) return 'neoforge'
  }
  // 从已安装模组的 mod_loader 字段推断
  const loaders = new Set<string>()
  modStore.mods.forEach(m => {
    const ml = (m.mod_loader || '').toLowerCase()
    if (ml.includes('forge') && !ml.includes('neo')) loaders.add('forge')
    else if (ml.includes('neoforge') || ml.includes('neo')) loaders.add('neoforge')
    else if (ml.includes('fabric')) loaders.add('fabric')
    else if (ml.includes('quilt')) loaders.add('quilt')
  })
  if (loaders.size === 1) return Array.from(loaders)[0]
  return ''
})

// P1-14: 导出时传给后端的 modloader_id (如 "forge-40.2.0", "fabric-0.15.0")
const exportModloaderId = computed(() => {
  const loader = currentModLoader.value
  if (!loader) return ''
  const v = instanceVersion.value
  // 尝试从版本 id 提取加载器版本
  if (v) {
    const id = v.id || ''
    // 例: "1.20.1-forge-47.2.0" -> "forge-47.2.0"
    const match = id.match(new RegExp(`${loader}[-_]([\\d.]+)`))
    if (match) return `${loader}-${match[1]}`
  }
  return loader
})

// 依赖安装结果详情对话框 (P2-19)
const showDepResultDialog = ref(false)
const depResultDetails = ref<Array<{ name?: string; project_id: string; status: 'success' | 'skipped' | 'failed'; reason?: string }>>([])
const depResultSummary = computed(() => ({
  success: depResultDetails.value.filter(d => d.status === 'success').length,
  skipped: depResultDetails.value.filter(d => d.status === 'skipped').length,
  failed: depResultDetails.value.filter(d => d.status === 'failed').length,
}))

// 后端 details 项使用 status: "installed" | "skipped" | "failed"，
// 早期字段 success/skipped 为布尔值，这里统一归一化，避免全部误判为失败。
function normalizeDepStatus(d: any): 'success' | 'skipped' | 'failed' {
  const s = String(d?.status || '').toLowerCase()
  if (s === 'installed' || s === 'success' || s === 'ok') return 'success'
  if (s === 'skipped') return 'skipped'
  if (s === 'failed' || s === 'error') return 'failed'
  if (d?.success === true) return 'success'
  if (d?.skipped === true) return 'skipped'
  return s ? 'failed' : 'success'
}

// 依赖版本选择对话框 (P2-15)
const showDepVersionDialog = ref(false)
const depVersionChoices = ref<Array<{
  project_id: string
  name?: string
  required_version?: string
  version_match_mode?: string
  is_optional?: boolean
  available_versions: ModPlatformVersion[]
}>>([])
const depVersions = reactive<Record<string, string>>({})
let pendingDepInstall: { modId: string; instanceId: string; platform?: string; projectId?: string } | null = null

// 可选文件选择对话框 (P2-32)
const showOptionalFilesDialog = ref(false)
const optionalFiles = ref<Array<{ project_id: string; file_id: string; name?: string; file_name: string; size?: number }>>([])
const optionalFilesSelected = ref<boolean[]>([])
let pendingImportModpack: { filePath: string; instanceId: string } | null = null

// 同步本地筛选到 store (包含当前实例过滤)
watch([searchInput, loaderFilter, enabledFilter, currentInstanceId], () => {
  const next: { search?: string; mod_loader?: string; enabled?: boolean; instance_id?: string } = {}
  next.instance_id = currentInstanceId.value
  if (searchInput.value.trim()) next.search = searchInput.value.trim()
  if (loaderFilter.value) next.mod_loader = loaderFilter.value
  if (enabledFilter.value === 'enabled') next.enabled = true
  else if (enabledFilter.value === 'disabled') next.enabled = false
  modStore.setFilter(next)
}, { immediate: true })

// 切换实例: 把选择同步到版本列表, 并刷新该实例的模组图标/冲突/依赖
watch(activeInstanceId, (id, prev) => {
  // 立即持久化, 保证刷新页面后仍停留在同一实例
  try {
    localStorage.setItem(INSTANCE_STORAGE_KEY, id)
  } catch {}
  if (!instanceInitialized || id === prev) return
  if (id !== 'global') versionStore.selectVersion(id)
  modStore.clearSelection()
  void modStore.loadPresets(currentInstanceId.value)
  void loadModLogos()
  void loadConflicts()
  void loadUnsatisfiedDeps()
})

// 在其他页面选中/启动了隔离版本时, 模组页自动切到该版本实例,
// 保证"打开 mods 文件夹"打开的是游戏实际读取的隔离目录.
watch(
  () => versionStore.selectedVersionId,
  (id) => {
    if (!instanceInitialized || !id) return
    const version = versionStore.versions.find(v => v.id === id)
    if (version && version.isolated && activeInstanceId.value !== version.id) {
      activeInstanceId.value = version.id
    }
  }
)

/** 为当前选中的未隔离版本开启版本隔离 */
async function enableIsolation() {
  const version = instanceVersion.value
  if (!version || version.isolated) return
  let copied = 0
  try {
    try {
      copied = await api.setVersionIsolation(version.id, true)
    } catch {
      // 本地扫描发现、数据库中没有记录的版本: 写入完整记录以保存隔离设置
      await api.saveVersion({
        ...version,
        version_id: version.id,
        version_type: version.version_type || version.type || 'release',
        isolated: true,
      })
    }
    await versionStore.loadVersions()
    const syncSummary = await api.syncLocalMods().catch((e) => {
      console.warn('扫描本地模组失败:', e)
      return null
    })
    // 回退保存完整记录时后端不会返回复制数量, 用本次扫描新入库的模组数近似
    if (copied === 0 && syncSummary) copied = syncSummary.imported
    await modStore.loadMods()
    await loadModLogos()
    await Promise.all([loadConflicts(), loadUnsatisfiedDeps()])
    activeInstanceId.value = version.id
    const copyHint = copied > 0
      ? `\n已将全局 mods 中的 ${copied} 个模组复制到隔离目录。`
      : '\n全局 mods 中没有可复制的模组。'
    alert(`已为 ${version.name} 开启版本隔离。\n该版本的模组存放在 instances/${version.id}/mods。${copyHint}`)
  } catch (e) {
    console.error('开启版本隔离失败:', e)
    alert('开启版本隔离失败: ' + (e as Error).message)
  }
}

/** 把全局 mods 中的模组复制到当前隔离版本 (复制粘贴语义, 不影响全局) */
async function copyGlobalMods() {
  const version = instanceVersion.value
  if (!version || !version.isolated) return
  copyingGlobal.value = true
  try {
    const copied = await api.copyGlobalModsToInstance(version.id)
    await refreshAll()
    if (copied > 0) {
      alert(`已复制 ${copied} 个公共模组到 ${version.name} 的隔离目录。`)
    } else {
      alert('没有可复制的新模组 (公共 mods 为空，或同名文件已存在)。')
    }
  } catch (e) {
    console.error('复制全局模组失败:', e)
    alert('复制全局模组失败: ' + (e as Error).message)
  } finally {
    copyingGlobal.value = false
  }
}

/**
 * 安装前确认实例可用:
 * 选中未隔离版本时先提示开启隔离, 否则装进 instances/<id>/mods 也不会被游戏读取.
 */
async function ensureInstanceReady(): Promise<boolean> {
  const version = instanceVersion.value
  if (!version || version.isolated) return true
  if (
    !(await askConfirm({
      title: `为 ${version.name} 开启版本隔离`,
      message: '未开启隔离时，装进该实例的模组不会被游戏加载。开启后模组与配置写入 instances 目录。',
      confirmText: '开启隔离'
    }))
  ) {
    return false
  }
  await enableIsolation()
  return true
}

/** 拖拽 / 版本设置导入整合包后刷新模组列表 */
function handleModpackImported() {
  void refreshAll()
}

onMounted(async () => {
  // 启动 / 刷新时先扫描本地 mods 文件夹, 再加载版本与模组列表
  await api.syncLocalMods().catch((e) => console.warn('扫描本地模组失败:', e))
  // 先加载版本, 才能按"当前版本是否隔离"决定默认实例
  await versionStore.loadVersions()
  await modStore.loadMods()
  void modStore.loadPresets(currentInstanceId.value)
  await loadModLogos()
  loadConflicts()
  loadUnsatisfiedDeps()
  loadResourcepacks()
  loadWorlds()
  window.addEventListener('zty-modpack-imported', handleModpackImported)
  // 用户从资源管理器拷完模组回到启动器时, 自动重新扫描
  window.addEventListener('focus', handleWindowFocus)
})

onUnmounted(() => {
  window.removeEventListener('zty-modpack-imported', handleModpackImported)
  window.removeEventListener('focus', handleWindowFocus)
  if (focusRescanTimer !== null) {
    window.clearTimeout(focusRescanTimer)
    focusRescanTimer = null
  }
})

// 加载已安装模组的真实图标
async function loadModLogos() {
  try {
    const logos = await api.getInstalledModLogos(currentInstanceId.value)
    // 非平台安装的模组返回 local:<路径>, 需要转换成 Tauri 可访问的 asset URL
    const resolved: Record<string, string> = {}
    for (const [modId, url] of Object.entries(logos || {})) {
      if (typeof url !== 'string') continue
      if (url.startsWith('local:')) {
        const localPath = url.slice('local:'.length)
        if (_convertFileSrc) resolved[modId] = _convertFileSrc(localPath)
      } else {
        resolved[modId] = url
      }
    }
    modLogos.value = resolved
  } catch (e) {
    console.warn('加载模组图标失败:', e)
    modLogos.value = {}
  }
}

// 加载资源包列表
async function loadResourcepacks() {
  loadingResourcepacks.value = true
  try {
    resourcepacks.value = await api.getAllResourcepacks()
  } catch (e) {
    console.error('加载资源包失败:', e)
    resourcepacks.value = []
  } finally {
    loadingResourcepacks.value = false
  }
}

async function installFromFile() {
  try {
    if (!(await ensureInstanceReady())) return
    const filePaths = await api.openFilesDialog('选择模组文件（可多选）', 'jar,jar.disabled')
    if (!filePaths || filePaths.length === 0) return

    const instanceId = currentInstanceId.value
    let installed = 0
    const failed: string[] = []

    for (const filePath of filePaths) {
      try {
        await api.installLocalMod(filePath, instanceId)
        installed += 1
      } catch (e) {
        const name = filePath.split(/[\\/]/).pop() || filePath
        failed.push(`${name}: ${(e as Error).message}`)
      }
    }

    if (failed.length > 0) {
      alert(`已安装 ${installed} 个模组，${failed.length} 个失败：\n${failed.join('\n')}`)
    } else {
      alert(`已安装 ${installed} 个模组`)
    }

    await refreshAll()
    showInstallDialog.value = false
  } catch (e) {
    console.error('安装模组失败:', e)
    alert('安装模组失败: ' + (e as Error).message)
  }
}

function goToBrowse() {
  showInstallDialog.value = false
  activeTab.value = 'browse'
}

async function importModpack() {
  try {
    if (!(await ensureInstanceReady())) return
    const filePath = await api.openFileDialog('选择整合包文件', 'zip,mrpack')
    if (!filePath) return

    // P2-32: 询问是否包含可选模组
    const includeOptional = await askConfirm({
      title: '是否安装可选模组',
      message: '整合包里可能带有「可选」标记的模组，只装必需项会更稳。',
      confirmText: '包含可选模组',
      cancelText: '仅装必需模组'
    })

    showInstallDialog.value = false
    importProgress.value = { current: 0, total: 0, current_file: '正在解析整合包...' }
    importPercent.value = 0
    importStatusText.value = '正在解析整合包...'

    const unlisten = await listen<ModpackImportProgress>('modpack_import_progress', (e) => {
      handleModpackProgress(e.payload)
    })

    try {
      const result = await api.importModpack(filePath, currentInstanceId.value, includeOptional)
      const installed = result?.installed_count ?? result?.mods?.length ?? 0
      const skipped = result?.skipped_count ?? 0
      const failed = result?.failed_count ?? 0
      let msg = `整合包导入成功！共安装 ${installed} 个模组`
      if (skipped > 0) msg += `\n跳过 ${skipped} 个`
      if (failed > 0) msg += `\n失败 ${failed} 个`
      // P2-30: 显示 manifest 元数据信息 (字段名与后端 import_modpack 返回对齐)
      if (result?.manifest_meta) {
        const meta = result.manifest_meta
        msg += `\n\n整合包信息:`
        if (meta.minecraft_version) msg += `\nMinecraft ${meta.minecraft_version}`
        if (meta.mod_loaders && Array.isArray(meta.mod_loaders) && meta.mod_loaders.length > 0) {
          msg += `\n加载器 ${meta.mod_loaders.join(', ')}`
        }
      }
      alert(msg)
      await refreshAll()
    } finally {
      unlisten()
      setTimeout(() => { importProgress.value = null }, 1500)
    }
  } catch (e) {
    console.error('导入整合包失败:', e)
    alert('导入整合包失败: ' + (e as Error).message)
    importProgress.value = null
  }
}

// P2-32: 确认导入 (带可选文件选择)
async function confirmImportWithOptional() {
  if (!pendingImportModpack) return
  const { filePath, instanceId } = pendingImportModpack

  showOptionalFilesDialog.value = false
  importProgress.value = { current: 0, total: 0, current_file: '正在导入整合包...' }
  importPercent.value = 0
  importStatusText.value = '正在导入整合包...'

  const unlisten = await listen<ModpackImportProgress>('modpack_import_progress', (e) => {
    handleModpackProgress(e.payload)
  })

  try {
    const result = await api.importModpack(filePath, instanceId, true)
    const installed = result?.installed_count ?? result?.mods?.length ?? 0
    alert(`整合包导入成功！共安装 ${installed} 个模组`)
    await refreshAll()
  } catch (e) {
    console.error('导入整合包失败:', e)
    alert('导入整合包失败: ' + (e as Error).message)
  } finally {
    unlisten()
    setTimeout(() => { importProgress.value = null }, 1500)
    pendingImportModpack = null
    optionalFiles.value = []
    optionalFilesSelected.value = []
  }
}

async function toggleMod(mod: Mod) {
  await modStore.toggleMod(mod.mod_id, currentInstanceId.value)
  // 启停可能影响冲突状态，刷新冲突
  await loadConflicts()
}

async function deleteMod(mod: Mod) {
  const displayName = mod.display_name || mod.file_name
  if (
    !(await askConfirm({
      title: `删除模组「${displayName}」`,
      message: '模组文件会从实例目录删除，此操作不可撤销。',
      confirmText: '删除模组',
      danger: true
    }))
  ) {
    return
  }
  try {
    await modStore.deleteMod(mod.mod_id, currentInstanceId.value)
    console.log(`模组 "${displayName}" 删除成功`)
    await loadConflicts()
    await loadUnsatisfiedDeps()
  } catch (e) {
    console.error('删除模组失败:', e)
    alert('删除模组失败: ' + (e as Error).message)
  }
}

async function searchMods() {
  // 允许空查询搜索 (浏览模式: 按加载器/版本/排序返回热门模组)
  searchLoading.value = true
  hasSearched.value = true
  try {
    const platform = selectedPlatform.value
    const results = await api.searchMods(platform, searchQuery.value.trim(), {
      game_version: selectedGameVersion.value || undefined,
      loader: selectedLoader.value || undefined,
      category: platform === 'mcmod' && selectedCategory.value ? selectedCategory.value : undefined,
      sort_by: platform === 'mcmod' ? undefined : sortBy.value,
      limit: pageSize.value,
      offset: (currentPage.value - 1) * pageSize.value,
      auto_translate: autoTranslate.value,
    })
    searchResults.value = results
  } catch (e) {
    console.error('搜索模组失败:', e)
    const msg = (e as Error).message || ''
    if (msg.includes('频率') || msg.includes('429')) {
      alert('API 调用频率过高，请稍后再试')
    } else {
      alert('搜索模组失败: ' + msg)
    }
    searchResults.value = []
  } finally {
    searchLoading.value = false
  }
}

function toggleAutoTranslate() {
  autoTranslate.value = !autoTranslate.value
  localStorage.setItem(AUTO_TRANSLATE_KEY, autoTranslate.value ? '1' : '0')
  if (hasSearched.value) void searchMods()
}

// P2-27: 检查搜索结果中的模组是否已安装
function isModInstalled(mod: ModPlatformSearchResult): boolean {
  return modStore.mods.some(m =>
    m.platform === mod.platform && m.project_id === mod.project_id
  )
}

// P2-28: 检查版本是否为当前已安装的版本
function isVersionInstalled(version: ModPlatformVersion): boolean {
  return modStore.mods.some(m =>
    m.platform === version.platform &&
    m.project_id === version.project_id &&
    m.version_id === version.version_id
  )
}

/** 从 MC百科详情跳转到可下载平台 (Modrinth / CurseForge) 的项目详情 */
async function openPlatformDetail(platform: 'modrinth' | 'curseforge', projectId?: string | null) {
  if (!projectId) return
  const platformName = platform === 'modrinth' ? 'Modrinth' : 'CurseForge'
  selectedPlatform.value = platform
  await viewModDetail({ platform: platformName, project_id: projectId } as any)
}

/** 打开系统浏览器中的外部链接 */
async function openExternalUrl(url?: string | null) {
  if (!url) return
  // 需要浏览器的页面统一走启动器内置浏览器 (独立窗口)
  await openInternalBrowser(url)
}

/** 用搜索结果拼一个详情预览，让弹窗先打开、内容后补全 */
function buildModPreview(mod: ModPlatformSearchResult): ModPlatformDetail {
  return {
    platform: mod.platform,
    project_id: mod.project_id,
    slug: mod.slug,
    name: mod.translated_name || mod.name,
    summary: mod.translated_summary || mod.summary,
    description: '',
    author: mod.author,
    downloads: mod.downloads,
    followers: null,
    logo_url: mod.logo_url,
    website_url: null,
    source_url: null,
    issues_url: null,
    categories: mod.categories,
    created_at: '',
    updated_at: mod.updated_at,
    license: null,
  }
}

/** 打开 MC百科的模组下载页 (需要用户在网页中完成人机验证) */
function openMcmodDownloadPage(projectId?: string | null) {
  if (!projectId) return
  void openExternalUrl(`https://www.mcmod.cn/download/${projectId}.html`)
}

async function viewModDetail(mod: ModPlatformSearchResult, event?: MouseEvent) {
  const card = event?.currentTarget
  detailSharedKey.value = MOD_EXPAND_NAME

  // 已有一个详情弹窗时直接切换内容；从列表首次打开时用卡片 → 弹窗的共享元素过渡
  if (showDetailModal.value) {
    // 弹窗已打开，仅替换内容
  } else if (card instanceof HTMLElement) {
    detailSharedCard = card
    startSharedTransition({
      source: card,
      name: detailSharedKey.value,
      apply: () => {
        showDetailModal.value = true
      },
      resolveTarget: () => detailPanelRef.value,
    })
  } else {
    detailSharedCard = null
    showDetailModal.value = true
  }

  detailLoading.value = true
  versionsLoading.value = true
  // 先用搜索结果填出标题/图标/简介，弹窗立刻有内容，完整详情在后台继续加载
  selectedMod.value = buildModPreview(mod)
  modVersions.value = []

  try {
    const detail = await api.getModDetail(mod.platform, mod.project_id)
    selectedMod.value = detail

    try {
      const versions = await api.getPlatformModVersions(mod.platform, mod.project_id, {
        game_version: selectedGameVersion.value || undefined,
        loader: selectedLoader.value || undefined,
      })
      modVersions.value = versions
    } catch (e) {
      console.warn('获取模组版本列表失败:', e)
      modVersions.value = []
    }
  } catch (e) {
    console.error('获取模组详情失败:', e)
    const msg = (e as Error).message || String(e)
    if (mod.platform === 'Mcmod' && (msg.includes('频繁') || msg.includes('人机验证'))) {
      alert('MC百科请求过于频繁或需要验证，请稍后再试')
    } else {
      alert('获取模组详情失败: ' + msg)
    }
    showDetailModal.value = false
  } finally {
    detailLoading.value = false
    versionsLoading.value = false
  }
}

/** 关闭详情：弹窗收拢回搜索结果卡片 */
function closeModDetail() {
  if (!showDetailModal.value) return
  const panel = detailPanelRef.value
  const card = detailSharedCard

  // 卡片还挂在页面上时才做反向收缩，否则直接关闭
  if (panel && card && card.isConnected && detailSharedKey.value) {
    startSharedTransition({
      source: panel,
      name: detailSharedKey.value,
      apply: () => {
        showDetailModal.value = false
      },
      resolveTarget: () => card,
      onDone: () => {
        detailSharedKey.value = ''
        detailSharedCard = null
      },
    })
  } else {
    showDetailModal.value = false
    detailSharedKey.value = ''
    detailSharedCard = null
  }
}

async function downloadMod(version: ModPlatformVersion) {
  const primaryFile = version.files.find(f => f.is_primary) || version.files[0]
  if (!primaryFile) {
    alert('未找到可下载的文件')
    return
  }

  if (!(await ensureInstanceReady())) return

  const instanceId = currentInstanceId.value

  const taskId = `mod:${primaryFile.file_name}`
  modDownloadBackgrounded.value = false
  downloadingVersion.value = version.version_id
  downloadProgress.value = { file_name: primaryFile.file_name, progress: 0, downloaded: 0, total: 0 }
  downloadCenter.startTask({
    id: taskId,
    kind: 'mod',
    name: primaryFile.file_name,
    origin: '/mods'
  })

  const unlisten = await listen<ModDownloadProgress>('mod_download_progress', (e) => {
    if (!modDownloadBackgrounded.value) downloadProgress.value = e.payload
  })

  try {
    // P1-7: 传入 logoUrl 用于持久化到数据库
    // 平台以版本自身为准: MC百科的版本实际来自 Modrinth / CurseForge
    const sourcePlatform = version.platform || selectedMod.value?.platform
    const result = await api.installMod(
      primaryFile.download_url,
      primaryFile.file_name,
      instanceId,
      sourcePlatform,
      version.project_id,
      version.version_id,
      primaryFile.sha1 || undefined,
      primaryFile.sha512 || undefined,
      selectedMod.value?.logo_url || undefined,
    )

    downloadCenter.finishTask(taskId, 'completed')
    alert(`模组安装成功: ${result.display_name || result.file_name}`)

    await refreshAll()
    showDetailModal.value = false
  } catch (e) {
    console.error('安装模组失败:', e)
    downloadCenter.finishTask(taskId, 'failed', (e as Error).message)
    alert('安装模组失败: ' + (e as Error).message)
  } finally {
    unlisten()
    modDownloadBackgrounded.value = false
    downloadingVersion.value = null
    setTimeout(() => { downloadProgress.value = null }, 1500)
  }
}

async function checkUpdates() {
  checkingUpdates.value = true
  try {
    const selectedVersion = instanceVersion.value
    const gameVersion = selectedVersion ? gameVersionOf(selectedVersion) || undefined : undefined
    // P2-17: 传入当前实例的加载器信息
    const loader = currentModLoader.value || undefined
    updateList.value = await api.checkModUpdates(gameVersion, loader, currentInstanceId.value)
  } catch (e) {
    console.error('检查更新失败:', e)
    alert('检查更新失败: ' + (e as Error).message)
  } finally {
    checkingUpdates.value = false
  }
}

async function updateMod(update: ModUpdateInfo) {
  if (!update.download_url || !update.file_name) {
    alert('无法获取更新文件信息')
    return
  }

  if (!(await ensureInstanceReady())) return

  const instanceId = currentInstanceId.value

  const taskId = `mod:${update.file_name}`
  modDownloadBackgrounded.value = false
  updatingMod.value = update.mod_id
  downloadProgress.value = { file_name: update.file_name, progress: 0, downloaded: 0, total: 0 }
  downloadCenter.startTask({
    id: taskId,
    kind: 'mod',
    name: update.file_name,
    origin: '/mods'
  })

  const unlisten = await listen<ModDownloadProgress>('mod_download_progress', (e) => {
    if (!modDownloadBackgrounded.value) downloadProgress.value = e.payload
  })

  try {
    const result = await api.installMod(
      update.download_url,
      update.file_name,
      instanceId,
      update.platform,
      update.project_id,
      undefined,
      undefined,
      undefined,
      undefined,
      update.current_file_name,
      update.mod_id
    )

    downloadCenter.finishTask(taskId, 'completed')
    alert(`模组更新成功: ${result.display_name || result.file_name}`)

    await refreshAll()
    await checkUpdates()
  } catch (e) {
    console.error('更新模组失败:', e)
    downloadCenter.finishTask(taskId, 'failed', (e as Error).message)
    alert('更新模组失败: ' + (e as Error).message)
  } finally {
    unlisten()
    modDownloadBackgrounded.value = false
    updatingMod.value = null
    setTimeout(() => { downloadProgress.value = null }, 1500)
  }
}

/** 后台下载: 隐藏模组下载条, 由右下角 Z 悬浮窗继续展示进度 */
function sendModDownloadToBackground() {
  if (!downloadProgress.value) return
  downloadCenter.setBackground(`mod:${downloadProgress.value.file_name}`)
  modDownloadBackgrounded.value = true
  downloadProgress.value = null
}

async function updateAllMods() {
  const updates = updateList.value.filter(u => u.has_update && u.download_url && u.file_name)
  if (updates.length === 0) return

  if (
    !(await askConfirm({
      title: `更新全部 ${updates.length} 个模组`,
      message: '会按下载源逐个替换为最新版本，更新过程中请勿关闭启动器。',
      confirmText: '开始更新'
    }))
  ) return

  for (const update of updates) {
    await updateMod(update)
  }
}

async function installAllDependencies() {
  const uniqueModIds = Array.from(new Set(unsatisfiedDeps.value.map(d => d.mod_id)))
  if (uniqueModIds.length === 0) return
  if (!(await ensureInstanceReady())) return

  // P1-13: 询问是否包含可选依赖
  const includeOptional = await askConfirm({
    title: '是否安装可选依赖',
    message: '可选依赖不装也能启动，但部分功能可能缺失。',
    confirmText: '包含可选依赖',
    cancelText: '仅装必需依赖'
  })

  installingDeps.value = true
  depInstallProgress.value = { current: 0, total: uniqueModIds.length, current_dep: '' }

  const unlisten = await listen<DependencyInstallProgress>('dependency_install_progress', (e) => {
    depInstallProgress.value = e.payload
  })

  // P0-4: 从当前实例推断 game_version 和 loader
  const gameVersion = currentGameVersion.value || undefined
  const loader = currentModLoader.value || undefined

  try {
    // P2-19: 收集所有依赖的安装结果详情
    const allDetails: Array<{ name?: string; project_id: string; status: 'success' | 'skipped' | 'failed'; reason?: string }> = []
    for (const modId of uniqueModIds) {
      try {
        const result = await api.installModDependencies(modId, currentInstanceId.value, undefined, undefined, {
          game_version: gameVersion,
          loader: loader,
          include_optional: includeOptional,
        })
        // 解析后端返回的 details 数组
        if (result && result.details && Array.isArray(result.details)) {
          for (const d of result.details) {
            allDetails.push({
              name: d.name || d.dep_name || d.current_dep,
              project_id: d.project_id || d.dep_id || d.current_dep || '',
              status: normalizeDepStatus(d),
              reason: d.reason || d.error,
            })
          }
        } else {
          // 没有详情时, 按整体成功处理
          allDetails.push({
            name: modId,
            project_id: modId,
            status: 'success',
          })
        }
      } catch (e) {
        console.error(`安装 ${modId} 的依赖失败:`, e)
        allDetails.push({
          name: modId,
          project_id: modId,
          status: 'failed',
          reason: (e as Error).message,
        })
      }
    }
    // P2-19: 显示详细结果对话框
    depResultDetails.value = allDetails
    showDepResultDialog.value = true
    await refreshAll()
  } finally {
    unlisten()
    installingDeps.value = false
    setTimeout(() => { depInstallProgress.value = null }, 1500)
  }
}

async function installSingleDependency(dep: ModDependency) {
  if (!(await ensureInstanceReady())) return
  installingDeps.value = true
  depInstallProgress.value = { current: 0, total: 1, current_dep: dep.required_mod_id }

  const unlisten = await listen<DependencyInstallProgress>('dependency_install_progress', (e) => {
    depInstallProgress.value = e.payload
  })

  // P0-4: 传入 game_version 和 loader
  const gameVersion = currentGameVersion.value || undefined
  const loader = currentModLoader.value || undefined

  try {
    const result = await api.installModDependencies(dep.mod_id, currentInstanceId.value, undefined, undefined, {
      game_version: gameVersion,
      loader: loader,
      include_optional: false,
    })
    // P2-19: 显示结果详情
    const details: Array<{ name?: string; project_id: string; status: 'success' | 'skipped' | 'failed'; reason?: string }> = []
    if (result && result.details && Array.isArray(result.details)) {
      for (const d of result.details) {
        details.push({
          name: d.name || d.dep_name || d.current_dep,
          project_id: d.project_id || d.dep_id || d.current_dep || '',
          status: normalizeDepStatus(d),
          reason: d.reason || d.error,
        })
      }
    } else {
      details.push({
        name: dep.required_mod_id,
        project_id: dep.required_mod_id,
        status: 'success',
      })
    }
    depResultDetails.value = details
    showDepResultDialog.value = true
    await refreshAll()
  } catch (e) {
    console.error('安装依赖失败:', e)
    alert('安装依赖失败: ' + (e as Error).message)
  } finally {
    unlisten()
    installingDeps.value = false
    setTimeout(() => { depInstallProgress.value = null }, 1500)
  }
}

// P2-15: 确认安装依赖 (带版本选择)
async function confirmInstallDependenciesWithVersions() {
  if (!pendingDepInstall) return
  const { modId, instanceId, platform, projectId } = pendingDepInstall

  showDepVersionDialog.value = false
  installingDeps.value = true
  depInstallProgress.value = { current: 0, total: depVersionChoices.value.length, current_dep: '' }

  const unlisten = await listen<DependencyInstallProgress>('dependency_install_progress', (e) => {
    depInstallProgress.value = e.payload
  })

  try {
    const result = await api.installModDependencies(modId, instanceId, platform, projectId, {
      game_version: currentGameVersion.value || undefined,
      loader: currentModLoader.value || undefined,
      include_optional: true,
      selected_versions: { ...depVersions },
    })
    // 显示结果详情
    const details: Array<{ name?: string; project_id: string; status: 'success' | 'skipped' | 'failed'; reason?: string }> = []
    if (result && result.details && Array.isArray(result.details)) {
      for (const d of result.details) {
        details.push({
          name: d.name || d.dep_name || d.current_dep,
          project_id: d.project_id || d.dep_id || d.current_dep || '',
          status: normalizeDepStatus(d),
          reason: d.reason || d.error,
        })
      }
    }
    depResultDetails.value = details
    showDepResultDialog.value = true
    await refreshAll()
  } catch (e) {
    console.error('安装依赖失败:', e)
    alert('安装依赖失败: ' + (e as Error).message)
  } finally {
    unlisten()
    installingDeps.value = false
    setTimeout(() => { depInstallProgress.value = null }, 1500)
    pendingDepInstall = null
    depVersionChoices.value = []
  }
}

async function disableConflictMod(modId: string) {
  disablingMod.value = modId
  try {
    await modStore.batchToggleMods([modId], false, currentInstanceId.value)
    await loadConflicts()
    await loadUnsatisfiedDeps()
  } catch (e) {
    console.error('禁用模组失败:', e)
    alert('禁用模组失败: ' + (e as Error).message)
  } finally {
    disablingMod.value = null
  }
}

async function batchEnableSelected() {
  const ids = Array.from(modStore.selectedModIds as Set<string>)
  if (ids.length === 0) return
  try {
    await modStore.batchToggleMods(ids, true, currentInstanceId.value)
    await loadConflicts()
  } catch (e) {
    console.error('批量启用失败:', e)
    alert('批量启用失败: ' + (e as Error).message)
  }
}

async function batchDisableSelected() {
  const ids = Array.from(modStore.selectedModIds as Set<string>)
  if (ids.length === 0) return
  try {
    await modStore.batchToggleMods(ids, false, currentInstanceId.value)
    await loadConflicts()
  } catch (e) {
    console.error('批量禁用失败:', e)
    alert('批量禁用失败: ' + (e as Error).message)
  }
}

async function batchDeleteSelected() {
  const ids = Array.from(modStore.selectedModIds as Set<string>)
  if (ids.length === 0) return
  if (
    !(await askConfirm({
      title: `删除选中的 ${ids.length} 个模组`,
      message: '这些模组文件会被一并删除，此操作不可撤销。',
      confirmText: `删除 ${ids.length} 个模组`,
      danger: true
    }))
  ) return
  try {
    await modStore.batchDeleteMods(ids, currentInstanceId.value)
    await loadConflicts()
    await loadUnsatisfiedDeps()
  } catch (e) {
    console.error('批量删除失败:', e)
    alert('批量删除失败: ' + (e as Error).message)
  }
}

function toggleSelectAll() {
  if (modStore.allFilteredSelected) {
    modStore.clearSelection()
  } else {
    modStore.selectAllFiltered()
  }
}

async function onOpenModsFolder() {
  try {
    await api.openModsFolder(currentInstanceId.value)
  } catch (e) {
    console.error('打开mods文件夹失败:', e)
    alert('打开mods文件夹失败: ' + (e as Error).message)
  }
}

function shortModName(modId: string): string {
  // 截取 mod_id 最后一段作为短名
  const parts = modId.split(':')
  const last = parts[parts.length - 1]
  if (last.length <= 16) return last
  return last.substring(0, 13) + '...'
}

function formatDownloads(count: number): string {
  if (count >= 1000000) {
    return (count / 1000000).toFixed(1) + 'M'
  } else if (count >= 1000) {
    return (count / 1000).toFixed(1) + 'K'
  }
  return count.toString()
}

function formatFileSize(bytes: number): string {
  if (bytes <= 0) return '0 B'
  if (bytes < 1024) return bytes + ' B'
  if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + ' KB'
  if (bytes < 1024 * 1024 * 1024) return (bytes / (1024 * 1024)).toFixed(1) + ' MB'
  return (bytes / (1024 * 1024 * 1024)).toFixed(2) + ' GB'
}

function iconLetter(mod: Mod): string {
  const name = mod.display_name || mod.file_name || mod.mod_id || '?'
  return name.charAt(0).toUpperCase()
}

function onIconError(modId: string) {
  // 图标加载失败时移除该 mod_id 的 logo URL, 回退到字母占位符
  const next = { ...modLogos.value }
  delete next[modId]
  modLogos.value = next
}

function iconGradient(mod: Mod): string {
  // 基于 mod_id 生成稳定的颜色
  const id = mod.mod_id || mod.file_name || ''
  let hash = 0
  for (let i = 0; i < id.length; i++) {
    hash = ((hash << 5) - hash) + id.charCodeAt(i)
    hash |= 0
  }
  const hue1 = Math.abs(hash) % 360
  const hue2 = (hue1 + 40) % 360
  return `linear-gradient(135deg, hsl(${hue1}, 65%, 55%), hsl(${hue2}, 65%, 45%))`
}

function prevPage() {
  if (currentPage.value > 1) {
    currentPage.value--
    searchMods()
  }
}

function nextPage() {
  currentPage.value++
  searchMods()
}

async function loadConflicts() {
  loadingConflicts.value = true
  try {
    conflicts.value = await api.getModConflicts()
  } catch (e) {
    console.error('加载冲突失败:', e)
  } finally {
    loadingConflicts.value = false
  }
}

async function loadUnsatisfiedDeps() {
  loadingDeps.value = true
  try {
    // 只统计当前实例的依赖, 并按依赖 ID 去重, 避免跨实例/多条引用重复计算
    unsatisfiedDeps.value = await api.getUnsatisfiedDependencies(currentInstanceId.value)
  } catch (e) {
    console.error('加载依赖失败:', e)
  } finally {
    loadingDeps.value = false
  }
}

async function resolveConflict(conflictId: number) {
  try {
    await api.resolveConflict(conflictId)
    await loadConflicts()
  } catch (e) {
    console.error('解决冲突失败:', e)
    alert('解决冲突失败: ' + (e as Error).message)
  }
}

// 安装/更新/启停/删除后刷新全部状态
async function refreshAll() {
  // 重新扫描磁盘, 保证列表与实际 mods 文件夹一致
  await api.syncLocalMods().catch((e) => console.warn('扫描本地模组失败:', e))
  await modStore.loadMods()
  await Promise.all([
    loadConflicts(),
    loadUnsatisfiedDeps(),
    loadModLogos(),
    loadResourcepacks(),
    loadWorlds(),
  ])
}

// ===== 本地模组扫描 =====
const scanningLocal = ref(false)
let focusRescanTimer: number | null = null

/** 重新扫描 mods 文件夹: 手动拷入的模组无需通过启动器安装即可出现在列表里 */
async function rescanLocalMods(silent = true) {
  if (scanningLocal.value) return
  scanningLocal.value = true
  try {
    const summary = await api.syncLocalMods().catch((e) => {
      console.warn('扫描本地模组失败:', e)
      return null
    })
    await modStore.loadMods()
    void Promise.all([loadConflicts(), loadUnsatisfiedDeps(), loadModLogos()])
    if (!silent && summary) {
      alert(summary.imported > 0
        ? `扫描完成: 新发现 ${summary.imported} 个模组`
        : '扫描完成: 没有发现新的模组文件')
    }
  } finally {
    scanningLocal.value = false
  }
}

/** 从资源管理器回到启动器时自动重扫 (用户可能刚把模组拷进 mods 文件夹) */
function handleWindowFocus() {
  if (focusRescanTimer !== null) window.clearTimeout(focusRescanTimer)
  focusRescanTimer = window.setTimeout(() => {
    focusRescanTimer = null
    if (!showInstallDialog.value) void rescanLocalMods(true)
  }, 800)
}

// ===== 世界存档管理 =====

async function loadWorlds() {
  loadingWorlds.value = true
  try {
    worlds.value = await api.getAllWorlds()
  } catch (e) {
    console.error('加载世界存档失败:', e)
    worlds.value = []
  } finally {
    loadingWorlds.value = false
  }
}

async function importWorldDialog() {
  try {
    if (!(await ensureInstanceReady())) return
    const filePath = await api.openFileDialog('选择世界存档文件夹', '*')
    if (!filePath) return
    await api.importWorld(filePath, currentInstanceId.value)
    alert('世界导入成功')
    await loadWorlds()
  } catch (e) {
    console.error('导入世界失败:', e)
    alert('导入世界失败: ' + (e as Error).message)
  }
}

async function exportWorldDialog(world: WorldInfo) {
  try {
    const defaultName = `${world.name || 'world'}.zip`
    const exportPath = await api.saveFileDialog('选择导出位置', defaultName, 'zip')
    if (!exportPath) return
    await api.exportWorld(world.id, exportPath)
    alert(`世界导出成功！\n保存位置: ${exportPath}`)
    await loadWorlds()
  } catch (e) {
    console.error('导出世界失败:', e)
    alert('导出世界失败: ' + (e as Error).message)
  }
}

async function deleteWorld(world: WorldInfo) {
  if (
    !(await askConfirm({
      title: `删除世界「${world.name}」`,
      message: '世界存档会从磁盘删除，此操作不可撤销。',
      confirmText: '删除世界',
      danger: true
    }))
  ) return
  try {
    await api.deleteWorld(world.id)
    await loadWorlds()
  } catch (e) {
    console.error('删除世界失败:', e)
    alert('删除世界失败: ' + (e as Error).message)
  }
}

/** 打开"保存预设"对话框 */
function openSavePresetDialog() {
  showPresetMenu.value = false
  presetNameInput.value = ''
  showPresetSaveDialog.value = true
}

/** 把当前已启用的模组保存为预设 */
async function confirmSavePreset() {
  const name = presetNameInput.value.trim()
  if (!name || savingPreset.value) return
  try {
    savingPreset.value = true
    const modIds = modStore.mods
      .filter((mod: any) => mod.enabled)
      .map((mod: any) => mod.mod_id)
    await modStore.savePreset(
      name,
      currentInstanceId.value,
      modIds,
      instanceVersion.value?.mod_loader || undefined
    )
    showPresetSaveDialog.value = false
    presetNameInput.value = ''
  } catch (e) {
    console.error('保存模组预设失败:', e)
    alert('保存预设失败: ' + (e as Error).message)
  } finally {
    savingPreset.value = false
  }
}

/** 应用预设: 启用预设内的模组, 禁用其余模组 */
async function applyPreset(preset: api.ModPreset) {
  showPresetMenu.value = false
  if (
    !(await askConfirm({
      title: `应用预设「${preset.name}」`,
      message: `将启用其中的 ${preset.mod_ids.length} 个模组，并禁用其它模组。`,
      confirmText: '应用预设'
    }))
  ) {
    return
  }
  try {
    await modStore.applyPreset(preset.name, currentInstanceId.value)
    await modStore.loadMods()
    await loadModLogos()
  } catch (e) {
    console.error('应用模组预设失败:', e)
    alert('应用预设失败: ' + (e as Error).message)
  }
}

async function removePreset(preset: api.ModPreset) {
  if (
    !(await askConfirm({
      title: `删除预设「${preset.name}」`,
      message: '只删除这条预设，模组本身不受影响。',
      confirmText: '删除预设',
      danger: true
    }))
  ) return
  try {
    await modStore.deletePreset(preset.name, currentInstanceId.value)
  } catch (e) {
    console.error('删除模组预设失败:', e)
    alert('删除预设失败: ' + (e as Error).message)
  }
}

function formatBackupTime(value: string): string {
  if (!value) return ''
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`
}

/** 立即备份当前实例的全部世界存档 */
async function backupAllWorlds() {
  if (backingUpWorlds.value) return
  backingUpWorlds.value = true
  try {
    const entries = await api.backupWorlds(currentInstanceId.value)
    if (entries.length === 0) {
      alert('当前实例没有可备份的世界存档')
    } else {
      alert(`已备份 ${entries.length} 个世界存档`)
    }
    if (showWorldBackupDialog.value) await loadWorldBackups()
  } catch (e) {
    console.error('备份存档失败:', e)
    alert('备份存档失败: ' + (e as Error).message)
  } finally {
    backingUpWorlds.value = false
  }
}

async function openWorldBackupDialog() {
  showWorldBackupDialog.value = true
  await loadWorldBackups()
}

async function loadWorldBackups() {
  loadingWorldBackups.value = true
  try {
    worldBackups.value = await api.listWorldBackups(currentInstanceId.value)
  } catch (e) {
    console.error('加载存档备份失败:', e)
    worldBackups.value = []
  } finally {
    loadingWorldBackups.value = false
  }
}

/**
 * 还原备份。
 * 确认框点「确定」→ 覆盖同名存档；点「取消」→ 仅在存档不存在时还原，避免误删进度。
 */
async function restoreBackup(backup: api.WorldBackupEntry) {
  const overwrite = await askConfirm({
    title: `还原备份「${backup.world_name}」`,
    message:
      `备份时间：${formatBackupTime(backup.created_at)}\n\n` +
      '「覆盖当前存档」= 用备份替换同名存档\n' +
      '「仅还原缺失存档」= 同名存档存在时跳过',
    confirmText: '覆盖当前存档',
    cancelText: '仅还原缺失存档'
  })
  try {
    const worldName = await api.restoreWorldBackup(currentInstanceId.value, backup.path, overwrite)
    alert(`已还原存档: ${worldName}`)
    await Promise.all([loadWorlds(), loadWorldBackups()])
  } catch (e) {
    console.error('还原备份失败:', e)
    alert('还原备份失败: ' + (e as Error).message)
  }
}

async function removeBackup(backup: api.WorldBackupEntry) {
  if (
    !(await askConfirm({
      title: `删除备份「${backup.name}」`,
      message: '备份文件会从磁盘删除，此操作不可撤销。',
      confirmText: '删除备份',
      danger: true
    }))
  ) return
  try {
    await api.deleteWorldBackup(currentInstanceId.value, backup.path)
    await loadWorldBackups()
  } catch (e) {
    console.error('删除备份失败:', e)
    alert('删除备份失败: ' + (e as Error).message)
  }
}

async function setWorldActive(world: WorldInfo) {
  try {
    await api.setActiveWorld(world.id)
    await loadWorlds()
  } catch (e) {
    console.error('设置活跃世界失败:', e)
    alert('设置活跃世界失败: ' + (e as Error).message)
  }
}

async function toggleWorldFavorite(world: WorldInfo) {
  try {
    // 通过 saveWorld 更新收藏状态
    await api.saveWorld(
      world.name,
      world.file_name,
      world.path,
      world.size,
      world.last_played || undefined,
      world.play_count,
      !world.is_favorite,
      world.tags || undefined,
      world.description || undefined,
      world.is_active,
      world.last_imported_at || undefined,
      world.backup_path || undefined,
      world.backup_size,
    )
    await loadWorlds()
  } catch (e) {
    console.error('切换收藏失败:', e)
    alert('切换收藏失败: ' + (e as Error).message)
  }
}

async function onOpenWorldsFolder() {
  try {
    // 复用 openModsFolder 的逻辑, 但打开 saves 目录
    // 后端没有专门的 API, 暂用 openModsFolder 作为近似
    await api.openModsFolder(currentInstanceId.value)
  } catch (e) {
    console.error('打开 saves 文件夹失败:', e)
    alert('打开 saves 文件夹失败: ' + (e as Error).message)
  }
}

function worldIconLetter(world: WorldInfo): string {
  const name = world.name || world.file_name || '?'
  return name.charAt(0).toUpperCase()
}

function worldIconGradient(world: WorldInfo): string {
  const id = world.name || world.file_name || ''
  let hash = 0
  for (let i = 0; i < id.length; i++) {
    hash = ((hash << 5) - hash) + id.charCodeAt(i)
    hash |= 0
  }
  const hue1 = Math.abs(hash) % 360
  const hue2 = (hue1 + 40) % 360
  return `linear-gradient(135deg, hsl(${hue1}, 65%, 55%), hsl(${hue2}, 65%, 45%))`
}

// ===== 整合包导出 =====

function openExportDialog() {
  exportFormat.value = 'modrinth'
  exportName.value = ''
  exportVersion.value = '1.0.0'
  exportAuthor.value = ''
  exportProgress.value = null
  showExportDialog.value = true
}

async function doExportModpack() {
  // 选择保存路径
  const defaultName = `${exportName.value || 'ZTY-Export'}.zip`
  const outputPath = await api.saveFileDialog('选择整合包保存位置', defaultName, 'zip')
  if (!outputPath) return

  exporting.value = true
  exportProgress.value = { current: 0, total: 0, current_file: '准备中...' }

  const unlisten = await listen<ModpackExportProgress>('modpack_export_progress', (e) => {
    exportProgress.value = e.payload
  })

  try {
    // P0-1: 传入当前实例的真实游戏版本和加载器信息
    await api.exportModpack(
      currentInstanceId.value,
      outputPath,
      exportFormat.value,
      exportName.value.trim() || undefined,
      exportVersion.value.trim() || undefined,
      exportAuthor.value.trim() || undefined,
      currentGameVersion.value || undefined,
      exportModloaderId.value || undefined,
    )
    alert(`整合包导出成功！\n保存位置: ${outputPath}`)
    showExportDialog.value = false
  } catch (e) {
    console.error('导出整合包失败:', e)
    alert('导出整合包失败: ' + (e as Error).message)
  } finally {
    unlisten()
    exporting.value = false
    setTimeout(() => { exportProgress.value = null }, 1500)
  }
}

// ===== 资源包操作 =====

async function installResourcepack() {
  try {
    if (!(await ensureInstanceReady())) return
    const filePath = await api.openFileDialog('选择资源包文件', '*.zip')
    if (!filePath) return

    await api.installLocalResourcepack(filePath, currentInstanceId.value)
    alert('资源包安装成功')
    await loadResourcepacks()
  } catch (e) {
    console.error('安装资源包失败:', e)
    alert('安装资源包失败: ' + (e as Error).message)
  }
}

async function toggleResourcepack(pack: ResourcePack) {
  try {
    await api.batchToggleResourcepacks([pack.id], !pack.enabled)
    await loadResourcepacks()
  } catch (e) {
    console.error('切换资源包状态失败:', e)
    alert('切换资源包状态失败: ' + (e as Error).message)
  }
}

async function deleteResourcepack(pack: ResourcePack) {
  if (
    !(await askConfirm({
      title: `删除资源包「${pack.name}」`,
      message: '资源包文件会从实例目录删除，此操作不可撤销。',
      confirmText: '删除资源包',
      danger: true
    }))
  ) return
  try {
    await api.deleteResourcepack(pack.file_name)
    await loadResourcepacks()
  } catch (e) {
    console.error('删除资源包失败:', e)
    alert('删除资源包失败: ' + (e as Error).message)
  }
}

async function onOpenResourcepacksFolder() {
  try {
    await api.openResourcepacksFolder(currentInstanceId.value)
  } catch (e) {
    console.error('打开 resourcepacks 文件夹失败:', e)
    alert('打开 resourcepacks 文件夹失败: ' + (e as Error).message)
  }
}

// P1-9: 资源包批量操作
function toggleRpSelect(packId: number) {
  const next = new Set(rpSelectedIds.value)
  if (next.has(packId)) {
    next.delete(packId)
  } else {
    next.add(packId)
  }
  rpSelectedIds.value = next
}

// 全选/取消全选 (通过 watch 实现)
watch(rpSelectAll, (newVal) => {
  if (newVal) {
    rpSelectedIds.value = new Set(filteredResourcepacks.value.map(p => p.id))
  } else {
    rpSelectedIds.value = new Set()
  }
})

async function batchEnableResourcepacks() {
  const ids = Array.from(rpSelectedIds.value)
  if (ids.length === 0) return
  try {
    await api.batchToggleResourcepacks(ids, true)
    await loadResourcepacks()
    rpSelectedIds.value = new Set()
    rpSelectAll.value = false
  } catch (e) {
    console.error('批量启用资源包失败:', e)
    alert('批量启用资源包失败: ' + (e as Error).message)
  }
}

async function batchDisableResourcepacks() {
  const ids = Array.from(rpSelectedIds.value)
  if (ids.length === 0) return
  try {
    await api.batchToggleResourcepacks(ids, false)
    await loadResourcepacks()
    rpSelectedIds.value = new Set()
    rpSelectAll.value = false
  } catch (e) {
    console.error('批量禁用资源包失败:', e)
    alert('批量禁用资源包失败: ' + (e as Error).message)
  }
}

async function batchDeleteResourcepacks() {
  const ids = Array.from(rpSelectedIds.value)
  if (ids.length === 0) return
  if (
    !(await askConfirm({
      title: `删除选中的 ${ids.length} 个资源包`,
      message: '这些资源包文件会被一并删除，此操作不可撤销。',
      confirmText: `删除 ${ids.length} 个资源包`,
      danger: true
    }))
  ) return
  try {
    // 逐个删除 (后端 API 接受 file_name 而非 id)
    const packsToDelete = resourcepacks.value.filter(p => ids.includes(p.id))
    for (const pack of packsToDelete) {
      try {
        await api.deleteResourcepack(pack.file_name)
      } catch (e) {
        console.error(`删除资源包 ${pack.file_name} 失败:`, e)
      }
    }
    await loadResourcepacks()
    rpSelectedIds.value = new Set()
    rpSelectAll.value = false
  } catch (e) {
    console.error('批量删除资源包失败:', e)
    alert('批量删除资源包失败: ' + (e as Error).message)
  }
}

// P1-10: 资源包在线浏览
async function searchResourcepacksOnline() {
  rpBrowseLoading.value = true
  try {
    const results = await api.searchMods(rpOnlinePlatform.value, rpSearchInput.value, {
      sort_by: 'downloads',
      limit: 20,
      offset: 0,
      project_type: 'resourcepack',
    })
    rpOnlineResults.value = results
  } catch (e) {
    console.error('在线搜索资源包失败:', e)
    const msg = (e as Error).message || ''
    if (msg.includes('频率') || msg.includes('429')) {
      alert('API 调用频率过高，请稍后再试')
    } else {
      alert('在线搜索资源包失败: ' + msg)
    }
    rpOnlineResults.value = []
  } finally {
    rpBrowseLoading.value = false
  }
}

async function viewOnlineResourcepack(pack: ModPlatformSearchResult) {
  // 显示资源包详情, 复用模组详情对话框
  // 简化实现: 直接获取版本列表并提供下载
  try {
    const detail = await api.getModDetail(pack.platform, pack.project_id)
    const versions = await api.getPlatformModVersions(pack.platform, pack.project_id, {})
    selectedMod.value = detail
    modVersions.value = versions
    showDetailModal.value = true
  } catch (e) {
    console.error('获取资源包详情失败:', e)
    alert('获取资源包详情失败: ' + (e as Error).message)
  }
}

function packIconLetter(pack: ResourcePack): string {
  const name = pack.name || pack.file_name || '?'
  return name.charAt(0).toUpperCase()
}

function packIconGradient(pack: ResourcePack): string {
  const id = pack.file_name || pack.name || ''
  let hash = 0
  for (let i = 0; i < id.length; i++) {
    hash = ((hash << 5) - hash) + id.charCodeAt(i)
    hash |= 0
  }
  const hue1 = Math.abs(hash) % 360
  const hue2 = (hue1 + 50) % 360
  return `linear-gradient(135deg, hsl(${hue1}, 70%, 50%), hsl(${hue2}, 70%, 40%))`
}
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
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

/* 按钮: 36 高, 13/500, 悬停只换底色, 不做位移和发光 */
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
  white-space: nowrap;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.btn-primary i,
.btn-secondary i {
  font-size: 14px;
  color: inherit;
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

.btn-secondary.danger {
  color: var(--danger-ink);
}

.btn-secondary.danger:hover:not(:disabled) {
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  border-color: color-mix(in srgb, var(--danger) 30%, transparent);
  color: var(--danger);
}

.btn-primary.small,
.btn-secondary.small {
  height: 30px;
  padding: 0 10px;
  font-size: 12px;
}

.btn-primary:disabled,
.btn-secondary:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-secondary.full-width {
  width: 100%;
}

.instance-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px 12px;
  padding: 12px 16px;
  margin-bottom: 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}

.instance-label {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-secondary);
  flex-shrink: 0;
}

.instance-label i {
  font-size: 14px;
  color: var(--text-muted);
}

.instance-select {
  height: 36px;
  min-width: 260px;
  padding: 0 10px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.instance-select:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.instance-hint,
.instance-warning {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--text-muted);
  line-height: 1.5;
}

.instance-hint i,
.instance-warning i {
  font-size: 13px;
}

/* 隔离是「说明」不是「成功」: 用中性色, 语义色只留给真正的状态 */
.instance-hint.isolated {
  color: var(--text-secondary);
}

.instance-warning {
  color: var(--warning-ink);
}

.preset-dropdown-wrapper {
  position: relative;
}

.preset-backdrop {
  position: fixed;
  inset: 0;
  z-index: 1000;
  background: transparent;
}

.preset-menu {
  position: absolute;
  top: calc(100% + 4px);
  right: 0;
  min-width: 260px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  box-shadow: var(--shadow-lg);
  z-index: 1001;
  overflow: hidden;
}

.preset-menu-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 8px 12px;
  background: var(--bg-secondary);
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
}

.preset-add-btn {
  width: 24px;
  height: 24px;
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

.preset-add-btn i {
  font-size: 13px;
}

.preset-add-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.preset-empty {
  padding: 16px 12px;
  text-align: center;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-muted);
}

.preset-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 12px;
  transition: background-color 0.15s ease;
}

.preset-item + .preset-item {
  border-top: 1px solid var(--border);
}

.preset-item:hover {
  background: var(--bg-secondary);
}

.preset-item-info {
  flex: 1;
  min-width: 0;
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.preset-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.preset-count {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.preset-delete-btn {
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

.preset-delete-btn i {
  font-size: 14px;
}

.preset-delete-btn:hover {
  background: color-mix(in srgb, var(--danger) 10%, transparent);
  color: var(--danger);
}

.tabs {
  display: flex;
  gap: 4px;
  margin-bottom: 20px;
  border-bottom: 1px solid var(--border);
}

.tab-btn {
  height: 36px;
  padding: 0 12px;
  margin-bottom: -1px;
  background: none;
  border: none;
  border-bottom: 2px solid transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: color 0.15s ease, border-color 0.15s ease;
}

.tab-btn:hover {
  color: var(--text-primary);
}

.tab-btn.active {
  color: var(--primary);
  border-bottom-color: var(--primary);
}

.stats-row {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
  gap: 12px;
  margin-bottom: 20px;
}

/* 数据量小时的一行摘要: 替代 5 张统计卡 */
.stats-summary {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px;
  margin: 0 0 16px;
  padding: 10px 14px;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  font-size: 12.5px;
  line-height: 1.5;
  color: var(--text-secondary);
}

.stats-summary strong {
  margin: 0 2px;
  font-family: var(--font-mono);
  font-weight: 600;
  color: var(--text-primary);
}

.stats-summary .has-updates {
  color: var(--warning-ink);
}

.stat-item {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  padding: 12px 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}

.stat-label {
  font-size: 12px;
  color: var(--text-secondary);
}

.stat-value {
  font-family: var(--font-mono);
  font-size: 17px;
  font-weight: 600;
  color: var(--text-primary);
}

.stat-value.has-updates {
  color: var(--warning-ink);
}

.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-bottom: 16px;
}

.filter-spacer {
  flex: 1 1 auto;
}

.search-input-wrapper {
  position: relative;
  min-width: 220px;
}

.search-input-wrapper i {
  position: absolute;
  left: 12px;
  top: 50%;
  transform: translateY(-50%);
  font-size: 13px;
  color: var(--text-muted);
  pointer-events: none;
}

.filter-input {
  width: 100%;
  height: 36px;
  padding: 0 12px 0 34px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.filter-input::placeholder {
  color: var(--text-muted);
}

.filter-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.filter-select {
  height: 36px;
  padding: 0 10px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.auto-translate-toggle {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 36px;
  padding: 0 12px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: border-color 0.15s ease, color 0.15s ease, background-color 0.15s ease;
}

.auto-translate-toggle:hover {
  border-color: var(--accent-line);
  color: var(--text-primary);
}

.auto-translate-toggle.active {
  border-color: var(--accent-line);
  color: var(--accent);
  background: color-mix(in srgb, var(--accent) 12%, transparent);
}

.filter-select:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.select-all-row {
  display: flex;
  align-items: center;
  gap: 16px;
  margin-bottom: 8px;
  padding: 4px 2px;
}

.checkbox-label {
  display: flex;
  align-items: center;
  gap: 8px;
  cursor: pointer;
  user-select: none;
  font-size: 13px;
  color: var(--text-secondary);
}

.checkbox-label input {
  width: 15px;
  height: 15px;
  cursor: pointer;
  accent-color: var(--primary);
}

.selection-info {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-secondary);
}

.mods-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(256px, 1fr));
  gap: 12px;
}

.mod-card {
  position: relative;
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.mod-card:hover {
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

.mod-card.disabled {
  opacity: 0.6;
}

.mod-card.selected {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--primary) 4%, var(--bg-primary));
}

.mod-checkbox {
  display: flex;
  flex-shrink: 0;
  padding-top: 12px;
  cursor: pointer;
}

.mod-checkbox input {
  width: 15px;
  height: 15px;
  cursor: pointer;
  accent-color: var(--primary);
}

/* 图标块: 统一中性底, 彩色渐变占位已移除 */
.mod-icon {
  width: 40px;
  height: 40px;
  border-radius: var(--ctl-radius);
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  overflow: hidden;
  background: var(--bg-tertiary) !important;
  color: var(--text-secondary);
}

.mod-icon-letter {
  font-size: 16px;
  font-weight: 600;
  color: inherit;
}

.mod-icon-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.mod-info {
  flex: 1;
  min-width: 0;
}

.mod-title-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 2px;
}

.mod-info h3 {
  flex: 1;
  min-width: 0;
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.mod-version {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  margin: 0 0 4px;
}

.mod-authors {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 4px;
}

.mod-authors i {
  font-size: 12px;
  color: var(--text-muted);
}

.mod-description {
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 8px;
  line-height: 1.5;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.mod-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.mod-loader-tag,
.mod-size-tag,
.mod-disabled-tag,
.category-tag,
.version-tag,
.loader-tag,
.dep-optional-tag {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 400;
  line-height: 1.5;
}

.mod-size-tag,
.version-tag,
.loader-tag {
  font-family: var(--font-mono);
}

.version-loader-icon {
  width: 14px;
  height: 14px;
  margin-right: 4px;
}

.mod-loader-tag.forge {
  color: color-mix(in srgb, #b45309 65%, var(--text-primary));
}

.mod-loader-tag.fabric {
  color: var(--text-secondary);
}

.mod-loader-tag.quilt {
  color: color-mix(in srgb, #7e22ce 65%, var(--text-primary));
}

.mod-loader-tag.neoforge {
  color: color-mix(in srgb, #b91c1c 65%, var(--text-primary));
}

.mod-loader-tag.unknown {
  color: var(--text-muted);
}

.mod-size-tag i {
  font-size: 11px;
  color: inherit;
}

.mod-disabled-tag {
  background: var(--bg-tertiary);
  color: var(--text-muted);
}

.mod-disabled-tag i {
  font-size: 9px;
}

.mod-side-actions {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.mod-toggle {
  display: flex;
  margin: 0;
}

.toggle-btn {
  position: relative;
  width: 36px;
  height: 20px;
  padding: 0;
  background: var(--bg-tertiary);
  border: 1px solid var(--border);
  border-radius: 10px;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.toggle-btn.active {
  background: var(--success);
  border-color: var(--success);
}

.toggle-slider {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: #fff;
  box-shadow: var(--shadow);
  transition: left 0.15s ease;
}

.toggle-btn.active .toggle-slider {
  left: 18px;
}

.mod-actions {
  display: flex;
  gap: 4px;
}

.action-btn {
  width: 28px;
  height: 28px;
  padding: 0;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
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

.action-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.empty-state {
  grid-column: 1 / -1;
  padding: 56px 24px;
  text-align: center;
  border: 1px dashed var(--border);
  border-radius: var(--card-radius);
}

.empty-state i {
  display: block;
  font-size: 28px;
  color: var(--text-muted);
  margin-bottom: 12px;
}

.empty-state h3 {
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.empty-state p {
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-secondary);
  margin: 0;
}

.browse-container {
  min-width: 0;
}

.search-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-bottom: 16px;
}

.search-bar .search-input-wrapper {
  flex: 1 1 240px;
  max-width: 380px;
}

.search-bar .search-input-wrapper input {
  width: 100%;
  height: 36px;
  padding: 0 12px 0 34px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.search-bar .search-input-wrapper input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.search-results-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 12px;
}

.search-result-card {
  display: flex;
  flex-direction: column;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  overflow: hidden;
  cursor: pointer;
  transition: border-color 0.15s ease;
}

.search-result-card:hover {
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

.search-result-card.is-installed {
  border-color: var(--accent-line);
}

.mod-thumbnail {
  position: relative;
  width: 100%;
  height: 132px;
  background: var(--bg-tertiary);
  overflow: hidden;
}

.mod-thumbnail img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.mod-icon-placeholder {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-tertiary);
  color: var(--text-muted);
}

.mod-icon-placeholder i {
  font-size: 18px;
  color: inherit;
}

.mod-icon-placeholder.large i {
  font-size: 18px;
}

.platform-badge {
  display: inline-flex;
  align-items: center;
  padding: 1px 6px;
  border: 1px solid var(--border);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: var(--font-mono);
  font-size: 10px;
  font-weight: 400;
  line-height: 1.5;
  white-space: nowrap;
  flex-shrink: 0;
}

.platform-badge.local {
  color: var(--text-muted);
}

.search-result-card .platform-badge {
  position: absolute;
  top: 8px;
  right: 8px;
}

.mod-card-body {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
  padding: 12px 14px;
}

.mod-card-title {
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0 0 2px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.mod-card-origin-name {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  margin: 0 0 4px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.mod-card-author {
  font-size: 12px;
  color: var(--text-muted);
  margin: 0 0 6px;
}

.mod-card-summary {
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 12px;
  line-height: 1.5;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.mod-card-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: auto;
}

.download-count {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.download-count i {
  font-size: 12px;
  color: inherit;
}

.mod-categories {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.category-tag {
  font-family: var(--font-mono);
}

.pagination {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
  margin-top: 20px;
}

.page-btn {
  width: 30px;
  height: 30px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-secondary);
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.page-btn i {
  font-size: 14px;
}

.page-btn:hover:not(:disabled) {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.page-btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.page-info {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-secondary);
}

.loading-state {
  grid-column: 1 / -1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 12px;
  padding: 48px 20px;
}

.loading-state.small {
  padding: 16px;
}
/* 只保留 spinner 一种循环动效 */
.spinner {
  width: 24px;
  height: 24px;
  border: 2px solid var(--border);
  border-top-color: var(--primary);
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}

.spinner.small {
  width: 16px;
  height: 16px;
}

@keyframes spin {
  to { transform: rotate(360deg); }
}

.loading-state p {
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0;
}

.modal-overlay {
  position: fixed;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
  background: rgba(17, 24, 39, 0.55);
  z-index: 1000;
}

.modal-content {
  position: relative;
  width: 100%;
  max-width: 500px;
  max-height: 90vh;
  overflow-y: auto;
  padding: 20px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  box-shadow: var(--shadow-lg);
}

.modal-content.detail-modal {
  max-width: 800px;
}

.modal-content.local-detail-modal {
  max-width: 620px;
}

.modal-content h2,
.modal-title {
  font-size: 16px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 12px;
}

/* 存档备份对话框 */
.modal-subtitle {
  margin: 0 0 16px;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-muted);
}

.world-backup-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin-bottom: 16px;
  max-height: 50vh;
  overflow-y: auto;
}

.world-backup-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 10px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
}

.world-backup-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.world-backup-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.world-backup-meta {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.world-backup-actions {
  display: flex;
  gap: 4px;
  flex-shrink: 0;
}

.world-backup-footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

.modal-close {
  position: absolute;
  top: 12px;
  right: 12px;
  width: 28px;
  height: 28px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: transparent;
  border: none;
  border-radius: 6px;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.modal-close i {
  font-size: 14px;
}

.modal-close:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.install-options {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
  margin-top: 16px;
}

.install-options.three-col {
  grid-template-columns: repeat(3, 1fr);
}

.install-option {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 20px 12px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  color: var(--text-primary);
  cursor: pointer;
  text-align: center;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.install-option:hover {
  background: var(--bg-secondary);
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

.install-option i {
  font-size: 18px;
  color: var(--text-secondary);
  margin-bottom: 8px;
}

.install-option h3 {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.install-option p {
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
  margin: 0;
}

.preset-dialog-hint {
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-secondary);
  margin: 0 0 16px;
}

.preset-form {
  margin-bottom: 16px;
}

.preset-name-input {
  width: 100%;
  height: 36px;
  padding: 0 12px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.preset-name-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.preset-dialog-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

.install-divider {
  height: 1px;
  background: var(--border);
  margin: 16px 0;
}

.export-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-bottom: 16px;
}

.form-row {
  display: flex;
  align-items: center;
  gap: 12px;
}

.form-row label {
  width: 48px;
  flex-shrink: 0;
  font-size: 12px;
  color: var(--text-secondary);
}

.form-row .filter-input {
  padding-left: 10px;
  flex: 1;
}

.format-selector {
  display: flex;
  gap: 8px;
  flex: 1;
}

.format-btn {
  flex: 1;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 36px;
  padding: 0 12px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.format-btn i {
  font-size: 14px;
}

.format-btn:hover {
  color: var(--text-primary);
}

.format-btn.active {
  border-color: var(--primary);
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.detail-content {
  min-width: 0;
}

.detail-header {
  display: flex;
  gap: 16px;
  margin-bottom: 16px;
}

.detail-icon {
  width: 64px;
  height: 64px;
  border-radius: var(--ctl-radius);
  overflow: hidden;
  flex-shrink: 0;
  background: var(--bg-tertiary);
}

.detail-icon img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.detail-title {
  flex: 1;
  min-width: 0;
}

.detail-title h2 {
  font-size: 18px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 4px;
  overflow-wrap: anywhere;
}

.detail-author {
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 8px;
}

.detail-stats {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.detail-stats > span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.detail-stats i {
  font-size: 12px;
  color: inherit;
}

.detail-stats .platform-badge {
  font-family: var(--font-mono);
}

.detail-categories {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin-bottom: 12px;
}

.detail-summary {
  padding: 12px 14px;
  margin-bottom: 16px;
  background: var(--bg-secondary);
  border-radius: var(--ctl-radius);
}

.detail-summary p {
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-secondary);
  margin: 0;
}

/* MC百科详情: 下载来源说明与跳转按钮 */
.mcmod-source-section {
  padding: 12px 14px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
}

.mcmod-source-hint {
  font-size: 12px;
  line-height: 1.7;
  color: var(--text-secondary);
  margin: 0 0 10px;
}

.mcmod-source-hint.warning {
  margin: 10px 0 0;
  color: var(--warning-ink);
}

.mcmod-source-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.detail-description {
  max-height: 260px;
  overflow-y: auto;
  margin: 0;
  padding: 10px 12px;
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 13px;
  line-height: 1.8;
  white-space: pre-wrap;
  word-break: break-word;
}

.detail-section {
  margin-bottom: 16px;
}

.detail-section h3,
.detail-section-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 8px;
}

/* 已安装模组本地详情 */
.local-detail-rows {
  display: flex;
  flex-direction: column;
}

.local-detail-row {
  display: flex;
  gap: 12px;
  padding: 6px 0;
  font-size: 12px;
  border-top: 1px solid var(--border);
}

.local-detail-row:first-child {
  border-top: none;
}

.local-detail-label {
  width: 64px;
  flex-shrink: 0;
  color: var(--text-muted);
}

.local-detail-value {
  color: var(--text-primary);
  word-break: break-all;
}

.local-detail-desc {
  margin: 0;
  padding: 12px 14px;
  background: var(--bg-secondary);
  border-radius: var(--ctl-radius);
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-secondary);
}

.local-detail-hint {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin: 12px 0 0;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-muted);
}

.local-detail-hint i {
  font-size: 13px;
  margin-top: 2px;
}

.versions-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.version-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
}

.version-item.installed {
  background: var(--bg-secondary);
  border-color: var(--accent-line);
}

.version-info {
  flex: 1;
  min-width: 0;
}

.version-info h4 {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.version-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin: 0 0 6px;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.version-meta i {
  font-size: 11px;
  color: inherit;
}

.release-type {
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
  font-size: 10px;
  font-weight: 400;
}

.release-type.release {
  color: var(--success-ink);
}

.release-type.beta {
  color: var(--warning-ink);
}

.release-type.alpha {
  color: var(--danger-ink);
}

.version-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.version-installed-tag {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: 10px;
  font-weight: 400;
  color: var(--success-ink);
}

.version-installed-tag i {
  font-size: 10px;
}

.version-installed-label {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  color: var(--success-ink);
}

.loader-mismatch-banner {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 16px;
  margin-bottom: 12px;
  background: var(--bg-primary);
  border: 1px solid color-mix(in srgb, var(--danger) 26%, var(--border));
  border-radius: var(--card-radius);
}

.loader-mismatch-banner .mismatch-info {
  flex: 1;
  min-width: 240px;
  display: flex;
  align-items: flex-start;
  gap: 8px;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.loader-mismatch-banner .mismatch-info i {
  font-size: 14px;
  margin-top: 1px;
  color: var(--danger-ink);
}

.loader-mismatch-banner strong {
  font-weight: 500;
  color: var(--text-primary);
}

/* 提示条: 中性底, 语义只由图标与文字表达 */
.updates-banner,
.conflicts-banner,
.deps-banner,
.download-progress-banner {
  padding: 14px 16px;
  margin-bottom: 16px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}

.updates-header,
.conflicts-header,
.deps-header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 12px;
  margin-bottom: 12px;
}

.updates-header h3,
.conflicts-header h3,
.deps-header h3 {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.updates-header h3 i,
.conflicts-header h3 i,
.deps-header h3 i {
  font-size: 14px;
}

.updates-header h3 i {
  color: var(--warning-ink);
}

.conflicts-header h3 i {
  color: var(--danger-ink);
}

.deps-header h3 i {
  color: var(--text-muted);
}

.banner-hint {
  font-size: 12px;
  color: var(--text-muted);
}

.updates-list,
.conflicts-list,
.deps-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.update-item,
.conflict-item,
.dep-item {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 12px;
  padding: 8px 10px;
  background: var(--bg-secondary);
  border-radius: var(--ctl-radius);
}

.update-info,
.conflict-info,
.dep-info {
  flex: 1;
  min-width: 180px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.update-name,
.dep-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  overflow-wrap: anywhere;
}

.update-version {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-secondary);
}

.conflict-type {
  font-size: 12px;
  font-weight: 500;
  color: var(--danger-ink);
}

.conflict-desc,
.dep-required {
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
}

.conflict-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.dep-optional-tag {
  margin-left: 6px;
  background: var(--bg-tertiary);
  color: var(--text-muted);
}

.download-progress-header {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
}

.download-progress-header > i {
  font-size: 14px;
  color: var(--text-muted);
}

.download-progress-file {
  flex: 1;
  min-width: 0;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.download-progress-text {
  font-family: var(--font-mono);
  font-size: 12px;
  font-weight: 600;
  color: var(--text-secondary);
}

.download-progress-track {
  width: 100%;
  height: 6px;
  margin-bottom: 6px;
  background: var(--bg-tertiary);
  border-radius: 3px;
  overflow: hidden;
}

.download-progress-fill {
  height: 100%;
  background: var(--primary);
  transition: width 0.15s ease;
}

.download-progress-detail {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.download-bg-btn {
  flex-shrink: 0;
  height: 24px;
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 11px;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.download-bg-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

/* 导出对话框实例信息 */
.export-instance-info {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  margin-bottom: 12px;
  background: var(--bg-secondary);
  border-radius: var(--ctl-radius);
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.export-instance-info i {
  font-size: 14px;
  color: var(--text-muted);
}

.export-instance-info strong {
  font-weight: 500;
  color: var(--text-primary);
}

/* 搜索结果已安装标记 */
.installed-badge {
  position: absolute;
  top: 8px;
  left: 8px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 6px;
  border: 1px solid var(--border);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--success-ink);
  font-size: 10px;
  font-weight: 400;
}

.installed-badge i {
  font-size: 10px;
}

/* 依赖安装结果 / 版本选择 / 可选文件 */
.dep-result-list,
.dep-version-list,
.optional-files-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  max-height: 400px;
  overflow-y: auto;
  margin: 12px 0;
}

.dep-result-item {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px 12px;
  background: var(--bg-secondary);
  border-radius: var(--ctl-radius);
}

.dep-result-item > i {
  font-size: 14px;
  margin-top: 1px;
}

.dep-result-item.success > i {
  color: var(--success-ink);
}

.dep-result-item.skipped > i {
  color: var(--warning-ink);
}

.dep-result-item.failed > i {
  color: var(--danger-ink);
}

.dep-result-info {
  min-width: 0;
}

.dep-result-info h4,
.dep-version-info h4,
.optional-file-info h4 {
  margin: 0 0 2px;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.dep-result-info p,
.dep-version-info p,
.optional-file-info p {
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
}

.dep-result-error {
  color: var(--danger-ink);
}

.dep-version-item,
.optional-file-item {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
  background: var(--bg-secondary);
  border-radius: var(--ctl-radius);
}

.dep-version-info {
  flex: 1;
  min-width: 0;
}

.dep-version-item .filter-select {
  max-width: 220px;
}

.optional-file-item {
  cursor: pointer;
}

.optional-file-item input[type="checkbox"] {
  width: 15px;
  height: 15px;
  cursor: pointer;
  accent-color: var(--primary);
}

.optional-file-info {
  min-width: 0;
}

/* 世界存档收藏 */
.favorite-btn {
  display: inline-flex;
  align-items: center;
  margin-left: 4px;
  padding: 0;
  border: none;
  background: none;
  color: var(--text-muted);
  font-size: 14px;
  line-height: 1;
  cursor: pointer;
  transition: color 0.15s ease;
}

.favorite-btn.active,
.favorite-btn:hover {
  color: color-mix(in srgb, var(--warning) 70%, var(--text-primary));
}

.active-tag {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-right: 8px;
  font-size: 11px;
  font-weight: 500;
  color: var(--success-ink);
}

.active-tag i {
  font-size: 10px;
}

.world-actions {
  display: flex;
  flex-direction: row;
  gap: 4px;
}

/* ===== Axolotl 风格重构 ===== */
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

.mods-page .instance-bar {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.mods-page .instance-select {
  background: var(--surface-4);
  border-radius: var(--radius-md);
}

.mods-page .tabs {
  display: inline-flex;
  width: fit-content;
  gap: 2px;
  padding: 4px;
  margin-bottom: 20px;
  border: none;
  border-radius: 999px;
  background: var(--surface-3);
  overflow-x: auto;
}

.mods-page .tab-btn {
  height: 32px;
  padding: 0 16px;
  margin-bottom: 0;
  border: none;
  border-radius: 999px;
  font-size: 14px;
  font-weight: 700;
  white-space: nowrap;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.mods-page .tab-btn.active {
  background: var(--primary);
  color: #fff;
  border-bottom-color: transparent;
}

.mods-page .stat-item {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.mods-page .mod-card {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  transition: border-color 0.15s ease, filter 0.15s ease, transform 0.05s ease;
}

.mods-page .mod-card:hover {
  border-color: var(--surface-5);
  filter: brightness(var(--hover-brightness, 0.96));
}

.mods-page .mod-card.selected {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--primary) 8%, var(--surface-2));
}

.mods-page .mod-icon {
  background: var(--surface-3) !important;
}

.mods-page .btn-primary,
.mods-page .btn-secondary {
  height: 36px;
  border-radius: var(--radius-md);
  font-size: 14px;
  font-weight: 600;
}

.mods-page .btn-primary {
  background: var(--primary-dark);
}

.mods-page .btn-secondary {
  background: var(--surface-4);
  box-shadow: inset 0 0 0 1px var(--surface-5);
}

.mods-page .btn-secondary:hover:not(:disabled) {
  background: var(--surface-4);
  filter: brightness(var(--hover-brightness, 0.96));
}

.mods-page .preset-menu {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
  box-shadow: 0 12px 32px -8px rgb(0 0 0 / 0.35);
}

.mods-page .browse-container {
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}
</style>
