<template>
  <div class="page-container settings-page" :class="{ 'pcl-embedded': uiLayout === 'pcl' }">
    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">设置</h1>
        <p class="ax-page-sub">配置启动器和游戏选项</p>
      </div>
    </header>

    <div class="settings-layout">
      <!-- 左侧标签页导航: PCL 布局用外层分类栏替代 -->
      <aside v-if="uiLayout !== 'pcl'" class="settings-sidebar">
        <nav v-sliding-pill class="tab-nav vertical">
          <button
            v-for="tab in tabs"
            :key="tab.value"
            class="tab-item"
            :class="{ active: activeTab === tab.value }"
            @click="activeTab = tab.value"
          >
            <i :class="tab.icon"></i>
            <span>{{ tab.label }}</span>
          </button>
        </nav>
      </aside>

      <!-- 右侧内容区 -->
      <main class="settings-content">
        <!-- 通用设置 -->
        <section v-if="activeTab === 'general'" class="tab-panel">
          <h2 class="panel-title"><i class="pi pi-sliders-h"></i> 通用设置</h2>
          <p class="panel-desc">启动器基本行为与窗口选项</p>
          <div class="settings-card">
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">启动时 / 启动游戏时最小化窗口</span>
                <span class="setting-desc">启动器启动后自动最小化到任务栏；启动游戏时也会自动最小化启动器</span>
              </div>
              <button class="toggle-btn" :class="{ active: settings.startMinimized }" @click="settings.startMinimized = !settings.startMinimized">
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">显示调试信息</span>
                <span class="setting-desc">在游戏窗口显示调试信息</span>
              </div>
              <button class="toggle-btn" :class="{ active: settings.showDebugInfo }" @click="settings.showDebugInfo = !settings.showDebugInfo">
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">启动前校验游戏完整性</span>
                <span class="setting-desc">启动前校验客户端 JAR、依赖库与资源文件，发现缺失或损坏时自动补全</span>
              </div>
              <button class="toggle-btn" :class="{ active: settings.verifyIntegrity }" @click="settings.verifyIntegrity = !settings.verifyIntegrity">
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">启动前自动备份存档</span>
                <span class="setting-desc">每次启动游戏前把该版本的世界存档打包备份（同一版本每天最多一次），可在「模组 → 世界 → 备份管理」中还原</span>
              </div>
              <button class="toggle-btn" :class="{ active: settings.autoBackupWorlds }" @click="settings.autoBackupWorlds = !settings.autoBackupWorlds">
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div v-if="settings.autoBackupWorlds" class="setting-item">
              <div class="setting-info">
                <span class="setting-label">每个世界保留备份数</span>
                <span class="setting-desc">超过该数量后自动删除最旧的备份，避免备份目录无限增长</span>
              </div>
              <input v-model.number="settings.worldBackupLimit" type="number" class="setting-input small" min="1" max="50" />
            </div>
          </div>

          <!-- 账号安全 -->
          <h2 class="panel-title panel-title-mt"><i class="pi pi-shield"></i> 账号安全</h2>
          <p class="panel-desc">控制正版与皮肤站账号在本机的登录状态能保留多久</p>
          <div class="settings-card">
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">登录有效期</span>
                <span class="setting-desc">
                  超过该时间后需要重新登录一次，防止本机的登录凭据被盗用。离线账号不受影响。
                </span>
              </div>
              <select v-model.number="settings.accountSessionDays" class="setting-input">
                <option v-for="opt in accountSessionOptions" :key="opt.value" :value="opt.value">
                  {{ opt.label }}
                </option>
              </select>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">立即重新登录所有账号</span>
                <span class="setting-desc">
                  让所有已登录的正版与皮肤站账号立刻失效，下次启动游戏时需重新登录（适合怀疑账号被盗用的情况）
                </span>
              </div>
              <button class="btn-secondary btn-sm" :disabled="forcingRelogin" @click="forceReloginAll">
                <i class="pi pi-sign-out"></i>
                <span>全部退出登录</span>
              </button>
            </div>
          </div>

          <!-- 悬浮工具箱 -->
          <h2 class="panel-title panel-title-mt"><i class="pi pi-external-link"></i> 悬浮工具箱</h2>
          <p class="panel-desc">游戏运行时置顶显示的半透明悬浮窗</p>
          <div class="settings-card">
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">启用悬浮工具箱</span>
                <span class="setting-desc">开启后使用 Ctrl+Shift+Z 可在游戏上方显示或隐藏</span>
              </div>
              <button
                class="toggle-btn"
                :class="{ active: overlayEnabled }"
                @click="toggleOverlay"
              >
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div v-if="overlayEnabled" class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">全局快捷键</span>
                <span class="setting-desc">在游戏内无需 Alt+Tab 即可使用</span>
              </div>
              <div class="overlay-hotkey-grid">
                <span><kbd>Ctrl+Shift+Z</kbd> 显示 / 隐藏悬浮窗</span>
                <span><kbd>Ctrl+Shift+←</kbd> 上一首</span>
                <span><kbd>Ctrl+Shift+→</kbd> 下一首</span>
                <span><kbd>Ctrl+Shift+Space</kbd> 播放 / 暂停</span>
                <span><kbd>Ctrl+Shift+S</kbd> 一键截图</span>
              </div>
              <button class="btn-secondary btn-sm" @click="showOverlayNow">
                <i class="pi pi-external-link"></i>
                <span>立即显示悬浮窗</span>
              </button>
            </div>
          </div>

          <!-- 数据管理 -->
          <h2 class="panel-title panel-title-mt"><i class="pi pi-database"></i> 数据管理</h2>
          <p class="panel-desc">导出、导入或恢复默认设置</p>
          <div class="settings-card">
            <div class="data-actions">
              <button class="btn-secondary" @click="exportSettings">
                <i class="pi pi-upload"></i>
                <span>导出设置</span>
              </button>
              <button class="btn-secondary" @click="importSettings">
                <i class="pi pi-download"></i>
                <span>导入设置</span>
              </button>
              <button class="btn-danger" @click="resetAllSettings">
                <i class="pi pi-refresh"></i>
                <span>恢复默认</span>
              </button>
            </div>
          </div>
        </section>

        <!-- 外观设置 -->
        <section v-else-if="activeTab === 'appearance'" class="tab-panel">
          <h2 class="panel-title"><i class="pi pi-palette"></i> 外观设置</h2>
          <p class="panel-desc">自定义启动器视觉主题</p>
          <div class="settings-card">
            <div class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">应用主题</span>
                <span class="setting-desc">选择应用的外观主题</span>
              </div>
              <div class="theme-selector">
                <button
                  v-for="theme in themes"
                  :key="theme.value"
                  class="theme-btn"
                  :class="{ active: currentTheme === theme.value }"
                  @click="setTheme(theme.value)"
                >
                  <i :class="theme.icon"></i>
                  <span>{{ theme.label }}</span>
                </button>
              </div>
            </div>
          </div>

          <!-- 界面布局 / 首页布局: 首次启动选择后仍可在此修改 -->
          <div class="settings-card">
            <div class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">界面布局</span>
                <span class="setting-desc">导航位置与信息密度不同，功能完全一致；切换后立即生效</span>
              </div>
              <div class="ui-layout-grid">
                <button
                  v-for="option in UI_LAYOUT_OPTIONS"
                  :key="option.value"
                  class="layout-choice"
                  :class="{ active: currentLayout === option.value }"
                  :aria-pressed="currentLayout === option.value"
                  @click="chooseUiLayout(option.value)"
                >
                  <span class="layout-choice-preview">
                    <LayoutSketch :mode="option.value" />
                  </span>
                  <span class="layout-choice-meta">
                    <span class="layout-choice-title">{{ option.label }}</span>
                    <span class="layout-choice-desc">{{ option.detail }}</span>
                  </span>
                  <i v-if="currentLayout === option.value" class="pi pi-check layout-choice-check"></i>
                </button>
              </div>
            </div>
          </div>

          <div class="settings-card">
            <div class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">首页布局</span>
                <span class="setting-desc">第一次打开启动器时选择的形态，可在这里随时切换</span>
              </div>
              <div class="layout-choice-grid">
                <button
                  v-for="option in homeLayoutChoices"
                  :key="option.value"
                  class="layout-choice"
                  :class="{ active: homeLayout === option.value }"
                  :aria-pressed="homeLayout === option.value"
                  @click="chooseHomeLayout(option.value)"
                >
                  <span class="layout-choice-preview">
                    <LauncherSketch :layout="option.value" />
                  </span>
                  <span class="layout-choice-meta">
                    <span class="layout-choice-title">{{ option.label }}</span>
                    <span class="layout-choice-desc">{{ option.detail }}</span>
                  </span>
                  <i v-if="homeLayout === option.value" class="pi pi-check layout-choice-check"></i>
                </button>
              </div>
            </div>
          </div>

        </section>

        <!-- 皮肤互通设置 -->
        <section v-else-if="activeTab === 'skin'" class="tab-panel">
          <h2 class="panel-title"><i class="pi pi-shield"></i> 皮肤互通</h2>
          <p class="panel-desc">配置皮肤站与离线本地皮肤</p>
          <div class="settings-card">
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">启用皮肤站互通皮肤</span>
                <span class="setting-desc">关闭后登录任何类型账号均不加载 authlib-injector 代理</span>
              </div>
              <button class="toggle-btn" :class="{ active: skinSettings.enabled }" @click="skinSettings.enabled = !skinSettings.enabled">
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div class="setting-item" v-if="skinSettings.enabled">
              <div class="setting-info">
                <span class="setting-label">离线账号皮肤站地址</span>
                <span class="setting-desc">离线账号启动时自动注入该皮肤站的 authlib-injector 代理</span>
              </div>
              <input v-model="skinSettings.serverUrl" type="text" class="setting-input" placeholder="https://littleskin.cn" />
            </div>
          </div>

          <!-- LittleSkin OAuth 应用配置 -->
          <div class="settings-card">
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">LittleSkin OAuth Client ID</span>
                <span class="setting-desc">使用自己注册的 OAuth 应用时填写，留空使用启动器内置应用</span>
              </div>
              <input v-model="skinSettings.littleskinClientId" type="text" class="setting-input" placeholder="留空使用内置应用" />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">LittleSkin OAuth Client Secret</span>
                <span class="setting-desc">与 Client ID 对应的密钥</span>
              </div>
              <input v-model="skinSettings.littleskinClientSecret" type="password" class="setting-input" placeholder="留空使用内置应用" />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">OAuth 回调地址</span>
                <span class="setting-desc">必须与 LittleSkin 应用后台登记的回调地址完全一致</span>
              </div>
              <input v-model="skinSettings.littleskinRedirectUri" type="text" class="setting-input" placeholder="http://127.0.0.1/callback" />
            </div>
          </div>
          <div class="settings-card">
            <h3 class="panel-title"><i class="pi pi-info-circle"></i> OAuth 应用提示</h3>
            <div class="setting-note">
              <p>• 默认回调地址为 http://127.0.0.1/callback，注册 OAuth 应用时填这个地址即可</p>
              <p>• 申请权限需包含：User.Read、Yggdrasil.PlayerProfiles.Read、Yggdrasil.MinecraftToken.Create</p>
              <p>• 改过回调地址后，请同步修改 LittleSkin 应用后台，否则会提示 redirect_uri 不匹配</p>
            </div>
          </div>
          <div class="settings-card" v-if="skinSettings.enabled">
            <h3 class="panel-title"><i class="pi pi-info-circle"></i> 提示</h3>
            <div class="setting-note">
              <p>• 启用后，离线账号启动时将自动注入 authlib-injector 代理，实现跨服务器皮肤互通</p>
              <p>• 离线账号需在皮肤站创建同名角色，联机才能显示自定义皮肤</p>
              <p>• 正版账号不受影响，将保留 Mojang 官方皮肤</p>
              <p>• 外置登录(皮肤站)账号已自动配置相关参数</p>
              <p>• 关闭开关后所有账号启动游戏均为纯原版无代理状态</p>
            </div>
          </div>
        </section>

        <!-- 游戏设置 -->
        <section v-else-if="activeTab === 'game'" class="tab-panel">
          <h2 class="panel-title"><i class="pi pi-cog"></i> 游戏设置</h2>
          <p class="panel-desc">游戏目录、窗口标题与启动行为</p>
          <div class="settings-card">
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">游戏目录</span>
                <span class="setting-desc">Minecraft 游戏文件存放位置</span>
              </div>
              <div class="input-group">
                <input v-model="settings.gamePath" type="text" class="setting-input" placeholder=".minecraft" />
                <button class="btn-icon" title="浏览" @click="browseGamePath"><i class="pi pi-folder-open"></i></button>
              </div>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">游戏窗口标题</span>
                <span class="setting-desc">游戏窗口显示的名称</span>
              </div>
              <input v-model="settings.windowTitle" type="text" class="setting-input" placeholder="Minecraft" />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">启动前检查更新</span>
                <span class="setting-desc">启动游戏前检查版本更新</span>
              </div>
              <button class="toggle-btn" :class="{ active: settings.checkUpdates }" @click="settings.checkUpdates = !settings.checkUpdates">
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">自动启动游戏</span>
                <span class="setting-desc">选择版本后自动开始游戏</span>
              </div>
              <button class="toggle-btn" :class="{ active: settings.autoLaunch }" @click="settings.autoLaunch = !settings.autoLaunch">
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">游戏崩溃后自动重启</span>
                <span class="setting-desc">游戏崩溃时自动重新启动</span>
              </div>
              <button class="toggle-btn" :class="{ active: settings.autoRestart }" @click="settings.autoRestart = !settings.autoRestart">
                <span class="toggle-slider"></span>
              </button>
            </div>
          </div>
        </section>

        <!-- Java 设置 -->
        <section v-else-if="activeTab === 'java'" class="tab-panel">
          <h2 class="panel-title"><i class="pi pi-code"></i> Java 设置</h2>
          <p class="panel-desc">Java 运行时与 JVM 启动参数</p>
          <div class="settings-card">
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">Java 版本</span>
                <span class="setting-desc">选择用于运行游戏的 Java 版本</span>
              </div>
              <select v-model="settings.javaVersion" class="setting-select">
                <option value="auto">自动检测</option>
                <option value="8">Java 8</option>
                <option value="11">Java 11</option>
                <option value="16">Java 16</option>
                <option value="17">Java 17</option>
                <option value="21">Java 21</option>
                <option value="25">Java 25</option>
              </select>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">Java 路径</span>
                <span class="setting-desc">自定义 Java 可执行文件路径</span>
              </div>
              <div class="input-group">
                <input v-model="settings.javaPath" type="text" class="setting-input" placeholder="自动检测" />
                <button class="btn-icon" title="浏览" @click="browseJavaPath"><i class="pi pi-folder-open"></i></button>
                <button class="btn-icon" title="自动检测" :disabled="javaScanning" @click="detectJava">
                  <i class="pi" :class="javaScanning ? 'pi-spin pi-spinner' : 'pi-search'"></i>
                </button>
              </div>
            </div>
            <div
              v-for="jv in javaPathRows"
              :key="jv"
              class="setting-item"
            >
              <div class="setting-info">
                <span class="setting-label">Java {{ jv }} 路径</span>
                <span class="setting-desc">预先指定后，启动需要 Java {{ jv }} 的版本时直接使用</span>
              </div>
              <div class="input-group">
                <input
                  v-model="settings.javaPaths[jv]"
                  type="text"
                  class="setting-input"
                  placeholder="留空则自动检测"
                />
                <button class="btn-icon" title="浏览" @click="browseJavaVersionPath(jv)">
                  <i class="pi pi-folder-open"></i>
                </button>
                <button class="btn-icon" title="清除" @click="settings.javaPaths[jv] = ''">
                  <i class="pi pi-times"></i>
                </button>
              </div>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">JVM 内存</span>
                <span class="setting-desc">分配给游戏的内存大小</span>
              </div>
              <div class="input-group">
                <input v-model.number="settings.jvmMemory" type="number" class="setting-input small" min="512" max="16384" />
                <span class="input-suffix">MB</span>
              </div>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">JVM 参数</span>
                <span class="setting-desc">额外的 JVM 启动参数</span>
              </div>
              <input v-model="settings.jvmArgs" type="text" class="setting-input" placeholder="-XX:+UseG1GC" />
            </div>
          </div>
        </section>

        <!-- 下载设置 -->
        <section v-else-if="activeTab === 'download'" class="tab-panel">
          <h2 class="panel-title"><i class="pi pi-download"></i> 下载设置</h2>
          <p class="panel-desc">下载源、线程数与限速配置</p>
          <div class="settings-card">
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">下载源</span>
                <span class="setting-desc">选择游戏文件的下载来源</span>
              </div>
              <select v-model="settings.downloadSource" class="setting-select">
                <option value="mojang">Mojang 官方</option>
                <option value="bmclapi">BMCLAPI</option>
                <option value="mcbbs">MCBBS</option>
              </select>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">下载线程数</span>
                <span class="setting-desc">同时下载的文件数量</span>
              </div>
              <input v-model.number="settings.downloadThreads" type="number" class="setting-input small" min="1" max="16" />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">下载限速</span>
                <span class="setting-desc">限制下载速度 (0 = 不限制)</span>
              </div>
              <div class="input-group">
                <input v-model.number="settings.downloadSpeedLimit" type="number" class="setting-input small" min="0" />
                <span class="input-suffix">KB/s</span>
              </div>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">默认开启版本隔离</span>
                <span class="setting-desc">下载新版本时默认勾选版本隔离（仍可在下载界面单独修改）</span>
              </div>
              <button
                class="toggle-btn"
                :class="{ active: settings.defaultIsolateVersion }"
                @click="settings.defaultIsolateVersion = !settings.defaultIsolateVersion"
              >
                <span class="toggle-slider"></span>
              </button>
            </div>
          </div>

          <div class="settings-card">
            <h3 class="personalize-section-title">CurseForge</h3>
            <div class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">CurseForge API Key</span>
                <span class="setting-desc">
                  用于搜索与下载 CurseForge 模组。留空时使用启动器内置 Key（开箱可用），填写则优先使用你的 Key；Key 只保存在本机配置中。
                </span>
              </div>
              <input
                v-model="settings.curseforgeApiKey"
                type="password"
                class="setting-input"
                placeholder="粘贴 CurseForge API Key"
                autocomplete="off"
              />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">保存位置</span>
                <span class="setting-desc">设置保存在启动器配置文件中，不会上传</span>
              </div>
              <button class="btn-secondary btn-sm" @click="saveSettings">
                <i class="pi pi-check"></i>
                <span>保存</span>
              </button>
            </div>
          </div>
        </section>

        <!-- 启动器更新 -->
        <section v-else-if="activeTab === 'update'" class="tab-panel">
          <h2 class="panel-title"><i class="pi pi-refresh"></i> 启动器更新</h2>
          <p class="panel-desc">从 GitHub Releases 检查新版本，下载安装包后手动覆盖安装</p>

          <div class="settings-card">
            <div class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">更新源仓库</span>
                <span class="setting-desc">
                  填写 GitHub 仓库的 owner/repo（当前为 ZTY 仓库）。该仓库同时用于「回声洞」共享留言。
                </span>
              </div>
              <input
                v-model="settings.updateRepo"
                type="text"
                class="setting-input"
                placeholder="owner/repo"
                autocomplete="off"
              />
            </div>
            <div class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">GitHub Token（回声洞发布用）</span>
                <span class="setting-desc">
                  用于把回声洞留言发布到仓库 Issues。留空时留言只保存在本机；读取共享留言不需要 Token。
                </span>
              </div>
              <input
                v-model="settings.githubToken"
                type="password"
                class="setting-input"
                placeholder="ghp_... (只需 repo 权限)"
                autocomplete="off"
              />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">检查更新</span>
                <span class="setting-desc">保存仓库后点击检查；只提示，不会自动替换程序</span>
              </div>
              <div class="input-group">
                <button class="btn-secondary btn-sm" :disabled="isSaving" @click="saveSettings">
                  <i class="pi pi-check"></i>
                  <span>保存</span>
                </button>
                <button class="btn-primary btn-sm" :disabled="checkingUpdate" @click="checkUpdate">
                  <i :class="checkingUpdate ? 'pi pi-spin pi-spinner' : 'pi pi-search'"></i>
                  <span>{{ checkingUpdate ? '检查中' : '检查更新' }}</span>
                </button>
              </div>
            </div>
          </div>

          <div v-if="updateError" class="update-result error">
            <i class="pi pi-exclamation-circle"></i>
            <span>{{ updateError }}</span>
          </div>

          <div v-else-if="updateInfo" class="settings-card update-result-card">
            <div v-if="!updateInfo.configured" class="update-result info">
              <i class="pi pi-info-circle"></i>
              <span>尚未配置更新源，请填写 owner/repo 后保存。</span>
            </div>
            <template v-else>
              <div class="update-version-row">
                <div>
                  <span class="update-current">当前版本 {{ updateInfo.current_version }}</span>
                  <span class="update-latest">
                    {{ updateInfo.has_update ? `最新版本 ${updateInfo.latest_version}` : '已是最新版本' }}
                  </span>
                </div>
                <span class="update-badge" :class="{ new: updateInfo.has_update }">
                  {{ updateInfo.has_update ? '有更新' : '最新' }}
                </span>
              </div>
              <p v-if="updateInfo.notes" class="update-notes">{{ updateInfo.notes }}</p>
              <div v-if="updateInfo.assets.length" class="update-actions">
                <button
                  v-for="asset in updateInfo.assets"
                  :key="asset.name"
                  class="btn-secondary btn-sm"
                  :disabled="downloadingUpdate === asset.name"
                  @click="downloadUpdate(asset)"
                >
                  <i :class="downloadingUpdate === asset.name ? 'pi pi-spin pi-spinner' : 'pi pi-download'"></i>
                  <span>{{ asset.name }}（{{ formatAssetSize(asset.size) }}）</span>
                </button>
              </div>
              <div v-if="updateDownloadedPath" class="update-downloaded">
                <i class="pi pi-check-circle"></i>
                <span>安装包已保存到：{{ updateDownloadedPath }}，关闭启动器后运行安装包即可更新。</span>
              </div>
            </template>
          </div>
        </section>

        <!-- 个性化: 已并入外观页, 与外观设置同屏显示 -->
        <section v-if="activeTab === 'appearance'" class="tab-panel personalize-panel">
          <h2 class="panel-title"><i class="pi pi-star-fill"></i> 个性化与特效</h2>
          <p class="panel-desc">背景、透明度、圆角与切换动画</p>

          <!-- 背景图片 -->
          <div class="settings-card">
            <h3 class="personalize-section-title">背景图片 / 视频</h3>
            <div class="personalize-bg-grid">
              <div v-for="bg in backgroundOptions" :key="bg.value" class="personalize-bg-item" 
                   :class="{ active: personalization.bgImage === bg.value }"
                   @click="selectBackground(bg.value)">
                <div class="personalize-bg-preview" 
                     :style="bg.preview ? { backgroundImage: `url(${bg.preview})` } : { background: 'var(--bg-secondary, #f5f5f7)' }">
                  <i v-if="!bg.preview" class="pi pi-image" style="color: var(--text-muted); font-size: 20px; opacity: 0.4;"></i>
                </div>
                <div class="personalize-bg-label">{{ bg.label }}</div>
              </div>
              <div class="personalize-bg-item personalize-bg-custom" @click="chooseCustomBackground">
                <div class="personalize-bg-preview" :style="{ backgroundImage: customBgPreview ? `url(${customBgPreview})` : 'none' }">
                  <i class="pi pi-plus" v-if="!customBgPreview"></i>
                </div>
                <div class="personalize-bg-label">自定义</div>
                <input ref="customBgInput" type="file" accept="image/*" @change="handleCustomBgChange" style="display: none;" />
              </div>
              <div
                class="personalize-bg-item personalize-bg-custom"
                :class="{ active: personalization.bgImage === 'custom-video' }"
                @click="chooseCustomVideo"
              >
                <div class="personalize-bg-preview personalize-video-preview">
                  <video v-if="customVideoUrl" :src="customVideoUrl" muted loop autoplay playsinline></video>
                  <i v-else class="pi pi-video"></i>
                </div>
                <div class="personalize-bg-label">视频背景</div>
                <input
                  ref="customVideoInput"
                  type="file"
                  accept="video/mp4,video/*"
                  @change="handleCustomVideoChange"
                  style="display: none;"
                />
              </div>
            </div>

            <div class="personalize-video-bar">
              <span class="personalize-video-info">{{ customVideoText }}</span>
              <button v-if="customVideoUrl" class="btn-secondary btn-sm" @click="removeCustomVideo">
                <i class="pi pi-trash"></i>
                <span>移除视频</span>
              </button>
            </div>
          </div>

          <!-- 界面切换动画 -->
          <div class="settings-card">
            <h3 class="personalize-section-title">界面切换动画</h3>
            <div class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">标签页切换速度</span>
                <span class="setting-desc">同时作用于左侧导航高亮与页面过渡动画</span>
              </div>
              <div class="theme-selector">
                <button
                  v-for="option in transitionOptions"
                  :key="option.value"
                  class="theme-btn"
                  :class="{ active: transitionSpeed === option.value }"
                  @click="setTransitionSpeed(option.value)"
                >
                  <i :class="option.icon"></i>
                  <span>{{ option.label }}</span>
                </button>
              </div>
            </div>
          </div>

          <!-- 自定义主页文案 -->
          <div class="settings-card">
            <h3 class="personalize-section-title">自定义主页文案</h3>
            <div class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">主页标题</span>
                <span class="setting-desc">留空时显示按时段变化的默认问候语</span>
              </div>
              <input
                v-model="personalization.homeTitle"
                type="text"
                class="setting-input"
                maxlength="40"
                placeholder="例如：欢迎回来，冒险家"
              />
            </div>
            <div class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">主页副标题</span>
                <span class="setting-desc">留空时显示版本状态提示</span>
              </div>
              <input
                v-model="personalization.homeSubtitle"
                type="text"
                class="setting-input"
                maxlength="80"
                placeholder="例如：今天想去哪个世界？"
              />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">应用文案</span>
                <span class="setting-desc">保存后回到主页即可看到效果</span>
              </div>
              <button class="btn-secondary btn-sm" @click="saveHomeCopy">
                <i class="pi pi-check"></i>
                <span>保存</span>
              </button>
            </div>
          </div>

          <!-- 樱花特效 -->
          <div class="settings-card">
            <h3 class="personalize-section-title">樱花特效</h3>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">飘落花瓣</span>
                <span class="setting-desc">开启/关闭樱花飘落效果</span>
              </div>
              <button class="toggle-btn" :class="{ active: personalization.sakuraEnabled }" @click="personalization.sakuraEnabled = !personalization.sakuraEnabled">
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">失焦暂停</span>
                <span class="setting-desc">窗口不在前台时暂停花瓣动画，节省性能</span>
              </div>
              <button class="toggle-btn" :class="{ active: personalization.blurPause }" @click="personalization.blurPause = !personalization.blurPause">
                <span class="toggle-slider"></span>
              </button>
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">花瓣数量</span>
                <span class="setting-desc">{{ personalization.sakuraCount }} 片</span>
              </div>
              <input type="range" v-model.number="personalization.sakuraCount" min="5" max="35" class="personalize-slider" />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">花瓣颜色</span>
                <span class="setting-desc">{{ personalization.petalColor }}</span>
              </div>
              <input type="color" v-model="personalization.petalColor" class="personalize-color-input" />
            </div>
            <div class="setting-item setting-item-column">
              <div class="setting-info">
                <span class="setting-label">花瓣样式</span>
                <span class="setting-desc">切换飘落粒子的样式</span>
              </div>
              <div class="personalize-style-grid">
                <button v-for="style in petalStyles" :key="style.value" 
                        class="personalize-style-btn" 
                        :class="{ active: personalization.petalStyle === style.value }"
                        @click="personalization.petalStyle = style.value">
                  {{ style.label }}
                </button>
              </div>
            </div>
          </div>

          <!-- 主题色 -->
          <div class="settings-card">
            <h3 class="personalize-section-title">主题色</h3>
            <div class="personalize-theme-grid">
              <button v-for="theme in themeColors" :key="theme.value" 
                      class="personalize-theme-btn" 
                      :class="{ active: personalization.themeColor === theme.value }"
                      :style="{ '--theme-color': theme.color }"
                      @click="personalization.themeColor = theme.value">
                <span class="personalize-theme-dot"></span>
                {{ theme.label }}
              </button>
            </div>
          </div>

          <!-- 界面调整 -->
          <div class="settings-card">
            <h3 class="personalize-section-title">界面调整</h3>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">背景模糊</span>
                <span class="setting-desc">{{ personalization.blurRadius }}px（降低可减少GPU占用）</span>
              </div>
              <input type="range" v-model.number="personalization.blurRadius" min="0" max="30" class="personalize-slider" />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">窗口透明度</span>
                <span class="setting-desc">{{ personalization.windowOpacity }}%</span>
              </div>
              <input type="range" v-model.number="personalization.windowOpacity" min="0" max="100" class="personalize-slider" />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">背景透明度</span>
                <span class="setting-desc">{{ personalization.contentSurfaceOpacity }}%（最低 55%，保证文字可读）</span>
              </div>
              <input type="range" v-model.number="personalization.contentSurfaceOpacity" min="55" max="100" class="personalize-slider" />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">内容透明度</span>
                <span class="setting-desc">{{ personalization.cardOpacity }}%（仅背景，最低 85%）</span>
              </div>
              <input type="range" v-model.number="personalization.cardOpacity" min="85" max="100" class="personalize-slider" />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">弹窗背景</span>
                <span class="setting-desc">{{ personalization.modalSurfaceOpacity }}%（最低 90%）</span>
              </div>
              <input type="range" v-model.number="personalization.modalSurfaceOpacity" min="90" max="100" class="personalize-slider" />
            </div>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">窗口圆角</span>
                <span class="setting-desc">{{ personalization.windowRadius }}px</span>
              </div>
              <input type="range" v-model.number="personalization.windowRadius" min="0" max="30" class="personalize-slider" />
            </div>
          </div>

          <!-- 窗口大小 -->
          <div class="settings-card">
            <h3 class="personalize-section-title">窗口大小</h3>
            <div class="setting-item">
              <div class="setting-info">
                <span class="setting-label">当前窗口大小</span>
                <span class="setting-desc" id="windowSizeDisplay">{{ windowSize.width }} × {{ windowSize.height }}</span>
              </div>
              <button class="btn-secondary btn-sm" @click="resetWindowSize">恢复默认 (1200×800)</button>
            </div>
          </div>

          <!-- 重置 -->
          <div class="settings-card">
            <button class="personalize-reset-btn" @click="resetPersonalization">
              <i class="pi pi-refresh"></i>
              恢复默认设置
            </button>
          </div>
        </section>
      </main>
    </div>

    <!-- 操作按钮 -->
    <div class="actions-bar">
      <button class="btn-primary" :disabled="isSaving" @click="saveSettings">
        <i class="pi pi-save"></i>
        <span>保存设置</span>
      </button>
    </div>

    <!-- Toast 通知 -->
    <Transition name="toast">
      <div v-if="toast.show" class="toast" :class="toast.type">
        <i :class="toast.icon"></i>
        <span>{{ toast.message }}</span>
      </div>
    </Transition>
  </div>
</template>

<script setup lang="ts">
import { ref, reactive, computed, onMounted, onUnmounted, watch } from 'vue'
import { askConfirm } from '@/composables/useConfirm'
import { useConfigStore } from '@/stores/config'
import {
  openDirectoryDialog,
  openFileDialog,
  saveFileDialog,
  scanJavaVersions,
  exportSettingsFile,
  checkLauncherUpdate,
  downloadLauncherUpdate,
  setAccountSessionDays,
  type LauncherUpdateInfo,
  type LauncherUpdateAsset
} from '@/api'
import * as api from '@/api'
import { useRoute } from 'vue-router'
import { getCurrentWindow, LogicalSize } from '@tauri-apps/api/window'
import { useDiyEffects } from '@/composables/useDiyEffects'
import { usePageTransition, type PageTransitionSpeed } from '@/utils/pageTransition'
import { useHomeLayout, type HomeLayoutMode } from '@/utils/homeLayout'
import LauncherSketch from '@/onboarding/parts/LauncherSketch.vue'
import LayoutSketch from '@/components/LayoutSketch.vue'
import {
  UI_LAYOUT_OPTIONS,
  currentUiLayout,
  setUiLayout,
  uiLayout,
  type UiLayoutMode
} from '@/utils/uiLayout'
import { overlayEnabled, setOverlayEnabled, showOverlayNow } from '@/utils/overlay'
import {
  saveBackgroundVideo,
  clearBackgroundVideo,
  getBackgroundVideoBlob,
  getBackgroundVideoUrl
} from '@/utils/backgroundVideo'

const configStore = useConfigStore()
const isSaving = ref(false)

// 页面切换动画速度 (顶部导航切换页面时生效)
const { speed: transitionSpeed, setSpeed: applyTransitionSpeed } = usePageTransition()
const transitionOptions: { value: PageTransitionSpeed; label: string; icon: string }[] = [
  { value: 'off', label: '关闭', icon: 'pi pi-ban' },
  { value: 'fast', label: '快速', icon: 'pi pi-bolt' },
  { value: 'normal', label: '标准', icon: 'pi pi-circle-fill' },
  { value: 'slow', label: '慢速', icon: 'pi pi-clock' },
]

function setTransitionSpeed(value: PageTransitionSpeed) {
  applyTransitionSpeed(value)
  showToast(value === 'off' ? '已关闭界面切换动画' : '界面切换动画速度已更新', 'success')
}

// 首页布局形态 (标准 / 极简)
const { homeLayout, setHomeLayout } = useHomeLayout()
const homeLayoutChoices: { value: HomeLayoutMode; label: string; detail: string }[] = [
  { value: 'standard', label: '标准', detail: '问候语与信息卡片，一眼看到版本、账号和系统状态。' },
  { value: 'minimal', label: '极简', detail: '只保留问候语和一个启动按钮，专注进入游戏。' },
]

function chooseHomeLayout(value: HomeLayoutMode) {
  setHomeLayout(value)
  showToast(value === 'minimal' ? '首页已切换为极简布局' : '首页已切换为标准布局', 'success')
}

// 界面布局 (美西螈 / ZTY / PCL): 切换会重建整个外壳, 因此这里只负责写入配置
const currentLayout = ref<UiLayoutMode>(currentUiLayout())

function chooseUiLayout(value: UiLayoutMode) {
  if (value === currentLayout.value) return
  setUiLayout(value)
  currentLayout.value = value
  const label = UI_LAYOUT_OPTIONS.find((item) => item.value === value)?.label || value
  showToast(`界面已切换为「${label}」布局`, 'success')
}


// 悬浮工具箱开关
async function toggleOverlay() {
  const next = !overlayEnabled.value
  await setOverlayEnabled(next)
  showToast(next ? '悬浮工具箱已开启' : '悬浮工具箱已关闭', next ? 'success' : 'info')
}

// 单例DIY效果管理器
const diyEffects = useDiyEffects()

// 左侧标签页配置: 按功能分类
const tabs = [
  { value: 'general', label: '通用', icon: 'pi pi-sliders-h' },
  { value: 'appearance', label: '外观', icon: 'pi pi-palette' },
  { value: 'skin', label: '皮肤', icon: 'pi pi-shield' },
  { value: 'game', label: '游戏', icon: 'pi pi-cog' },
  { value: 'java', label: 'Java', icon: 'pi pi-code' },
  { value: 'download', label: '下载', icon: 'pi pi-download' },
  { value: 'update', label: '更新', icon: 'pi pi-refresh' },
] as const

const activeTab = ref<typeof tabs[number]['value']>('general')

// PCL 布局的左侧分类通过 ?tab= 指定要打开的分页
const route = useRoute()
const tabValues = tabs.map((tab) => tab.value)

function tabFromQuery(): (typeof tabs)[number]['value'] | null {
  const value = String(route.query.tab || '')
  return (tabValues as readonly string[]).includes(value)
    ? (value as (typeof tabs)[number]['value'])
    : null
}

const initialTab = tabFromQuery()
if (initialTab) activeTab.value = initialTab

watch(
  () => route.query.tab,
  () => {
    const tab = tabFromQuery()
    if (tab) activeTab.value = tab
  }
)

const currentTheme = ref('light')
const toast = reactive({
  show: false,
  message: '',
  type: 'success',
  icon: 'pi pi-check'
})

// UI-18 修复: 保存 toast 的 setTimeout 返回值, 在组件卸载时清理, 避免卸载后状态更新
let toastTimer: ReturnType<typeof setTimeout> | null = null

const themes = [
  { value: 'light', label: '浅色', icon: 'pi pi-sun' },
  { value: 'dark', label: '深色', icon: 'pi pi-moon' },
  { value: 'system', label: '跟随系统', icon: 'pi pi-desktop' },
]

const defaultSettings = {
  ui: { theme: 'light' },
  java: {
    path: '',
    maxMemory: 4096,
    minMemory: 2048,
    extraArgs: '-XX:+UseG1GC -XX:+ParallelRefProcEnabled'
  },
  download: {
    source: 'bmclapi',
    threads: 8,
    speedLimit: 0,
    curseforgeApiKey: ''
  },
  launch: {
    checkUpdates: true,
    autoLaunch: false,
    autoRestart: false,
    startMinimized: false,
    showDebugInfo: false,
    verifyIntegrity: true,
    autoBackupWorlds: true,
    worldBackupLimit: 5,
    gameDirectory: '.minecraft',
    windowTitle: 'Minecraft'
  }
}

/** Java 自动检测进行中 (避免重复点击) */
const javaScanning = ref(false)

/** 可单独配置路径的 Java 大版本 */
const javaPathRows = ['25', '21', '17', '8']

const settings = reactive({
  gamePath: defaultSettings.launch.gameDirectory,
  jvmMemory: defaultSettings.java.maxMemory,
  windowTitle: defaultSettings.launch.windowTitle,
  javaVersion: 'auto',
  javaPath: defaultSettings.java.path,
  javaPaths: {
    '25': '',
    '21': '',
    '17': '',
    '8': '',
  } as Record<string, string>,
  jvmArgs: defaultSettings.java.extraArgs,
  downloadSource: defaultSettings.download.source,
  downloadThreads: defaultSettings.download.threads,
  downloadSpeedLimit: defaultSettings.download.speedLimit,
  curseforgeApiKey: defaultSettings.download.curseforgeApiKey,
  defaultIsolateVersion: false,
  updateRepo: '',
  githubToken: '',
  checkUpdates: defaultSettings.launch.checkUpdates,
  autoLaunch: defaultSettings.launch.autoLaunch,
  autoRestart: defaultSettings.launch.autoRestart,
  startMinimized: defaultSettings.launch.startMinimized,
  showDebugInfo: defaultSettings.launch.showDebugInfo,
  verifyIntegrity: defaultSettings.launch.verifyIntegrity,
  autoBackupWorlds: defaultSettings.launch.autoBackupWorlds,
  worldBackupLimit: defaultSettings.launch.worldBackupLimit,
  // 正版 / 皮肤站账号的登录有效期（天），0 = 永不过期
  accountSessionDays: 7,
})

/** 可选的登录有效期 */
const accountSessionOptions = [
  { value: 7, label: '7 天（推荐）' },
  { value: 14, label: '14 天' },
  { value: 30, label: '30 天' },
  { value: 90, label: '90 天' },
  { value: 0, label: '永不过期' },
]
const forcingRelogin = ref(false)

// 皮肤设置
const skinSettings = reactive({
  enabled: true,
  serverUrl: 'https://littleskin.cn',
  littleskinClientId: '',
  littleskinClientSecret: '',
  littleskinRedirectUri: 'http://127.0.0.1/callback',
})

// 个性化设置相关
// 默认个性化设置
const defaultPersonalization = {
  bgImage: 'bg-none',
  sakuraEnabled: false,
  blurPause: true,
  sakuraCount: 15,
  petalColor: '#ffb3c6',
  petalStyle: 'sakura',
  themeColor: 'default',
  blurRadius: 1,
  windowOpacity: 100,
  contentSurfaceOpacity: 55,
  cardOpacity: 100,
  modalSurfaceOpacity: 100,
  windowRadius: 12,
  homeTitle: '',
  homeSubtitle: ''
}

// 个性化设置
const personalization = reactive({ ...defaultPersonalization })

// 自定义背景预览
const customBgPreview = ref('')

// 视频背景
const customVideoInput = ref<HTMLInputElement | null>(null)
const customVideoUrl = ref('')
const customVideoSize = ref(0)
const customVideoText = computed(() => {
  if (!customVideoUrl.value) return '可选 MP4 视频作为背景，自动循环静音播放（建议使用较短的循环视频）'
  const mb = customVideoSize.value / (1024 * 1024)
  const sizeText = mb >= 1 ? `${mb.toFixed(1)} MB` : `${Math.max(1, Math.round(customVideoSize.value / 1024))} KB`
  return `已选择视频背景（${sizeText}），点击「视频背景」可重新选择`
})

// 窗口大小显示
const windowSize = reactive({
  width: window.innerWidth,
  height: window.innerHeight
})

function updateWindowSize() {
  windowSize.width = window.innerWidth
  windowSize.height = window.innerHeight
}

// 背景图片选项
const backgroundOptions = ref([
  { value: 'bg-none', label: '无背景', preview: '' },
  { value: 'bg-2', label: '背景 2', preview: '/assets/bg-2.webp' },
  { value: 'bg-3', label: '背景 3', preview: '/assets/bg-3.webp' },
  { value: 'bg-4', label: '背景 4', preview: '/assets/bg-4.webp' }
])

// 花瓣样式选项
const petalStyles = ref([
  { value: 'sakura', label: '樱花', icon: '🌸' },
  { value: 'leaf', label: '落叶', icon: '🍃' },
  { value: 'snow', label: '雪花', icon: '❄️' },
  { value: 'star', label: '星光', icon: '⭐' }
])

// 主题色选项
const themeColors = ref([
  { value: 'default', label: '默认蓝', color: '#3b82f6' },
  { value: 'pink', label: '樱花粉', color: '#ff6b8a' },
  { value: 'blue', label: '天空蓝', color: '#6ba3ff' },
  { value: 'purple', label: '梦幻紫', color: '#a06bff' },
  { value: 'green', label: '清新绿', color: '#6bcf7f' },
  { value: 'orange', label: '暖阳橙', color: '#ffa06b' }
])

// Bug F-08 修复(方案B): 主题更改时同时保存到后端, 后端为唯一真相源
// 移除 localStorage 存储, 避免重启后 localStorage 与后端配置不一致
watch(currentTheme, async (newTheme) => {
  localStorage.setItem('zty-theme', newTheme)
  applyTheme()
  // 保存到后端, 确保重启后主题一致
  try {
    await configStore.updateUiConfig({ theme: newTheme })
  } catch (e) {
    console.warn('主题保存到后端失败:', e)
  }
  showToast('主题已更改', 'success')
})

function applyTheme() {
  if (currentTheme.value === 'dark' || (currentTheme.value === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches)) {
    document.documentElement.classList.add('dark')
  } else {
    document.documentElement.classList.remove('dark')
  }
}

function setTheme(theme: string) {
  currentTheme.value = theme
  // 通知外壳同步主题状态, 避免标题栏图标与实际主题不一致
  window.dispatchEvent(new CustomEvent('zty-theme-changed', { detail: theme }))
}

function showToast(message: string, type: 'success' | 'error' | 'info' = 'success') {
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
  }, 3000)
}

// 加载个性化设置
function loadPersonalizationFromStorage() {
  try {
    const saved = localStorage.getItem('zty-personalization')
    if (saved) {
      const parsed = JSON.parse(saved)
      // 旧版本默认值 bg-1 没有对应资源, 归一为无背景, 否则列表里没有选中项
      if (parsed.bgImage === 'bg-1') parsed.bgImage = 'bg-none'
      // 旧配置可能把表面透明度调到极低导致界面不可读, 加载时归一到安全下限
      parsed.contentSurfaceOpacity = Math.max(55, Number(parsed.contentSurfaceOpacity) || 55)
      parsed.cardOpacity = Math.max(85, Number(parsed.cardOpacity) || 85)
      parsed.modalSurfaceOpacity = Math.max(90, Number(parsed.modalSurfaceOpacity) || 90)
      Object.assign(personalization, { ...defaultPersonalization, ...parsed })
    }
  } catch (e) {
    console.warn('加载个性化设置失败:', e)
  }
}

// 保存个性化设置
function savePersonalization() {
  try {
    localStorage.setItem('zty-personalization', JSON.stringify(personalization))
  } catch (e) {
    console.warn('保存个性化设置失败:', e)
  }
}

/** 保存主页自定义文案, 并通知已打开的主页立即刷新 */
function saveHomeCopy() {
  savePersonalization()
  window.dispatchEvent(
    new CustomEvent('zty-home-copy-changed', {
      detail: {
        title: personalization.homeTitle.trim(),
        subtitle: personalization.homeSubtitle.trim()
      }
    })
  )
  showToast('主页文案已保存', 'success')
}

// 选择背景图片
function selectBackground(bgValue: string) {
  personalization.bgImage = bgValue
  savePersonalization()
  diyEffects.loadSettings()
  showToast(`背景已切换为${backgroundOptions.value.find(bg => bg.value === bgValue)?.label || '自定义'}`, 'success')
}

// 选择自定义背景
function chooseCustomBackground() {
  // 触发文件选择
  const input = document.createElement('input')
  input.type = 'file'
  input.accept = 'image/*'
  input.onchange = handleCustomBgChange
  input.click()
}

// 处理自定义背景选择
function handleCustomBgChange(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return

  const reader = new FileReader()
  reader.onload = (e) => {
    const result = e.target?.result as string
    if (result) {
      customBgPreview.value = result
      personalization.bgImage = 'custom'
      // 保存自定义背景数据到单独 key
      localStorage.setItem('zty-custom-bg', result)
      savePersonalization()
      diyEffects.loadSettings()
      showToast('自定义背景已设置', 'success')
    }
  }
  reader.readAsDataURL(file)
}

// 选择自定义视频背景 (MP4)
function chooseCustomVideo() {
  const input = customVideoInput.value
  if (!input) return
  input.value = ''
  input.click()
}

async function handleCustomVideoChange(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return

  if (!file.type.startsWith('video/')) {
    showToast('请选择视频文件（MP4 等）', 'error')
    return
  }
  // 视频存进 IndexedDB, 这里限制大小避免占用过多磁盘
  if (file.size > 300 * 1024 * 1024) {
    showToast('视频过大，请选择 300MB 以内的文件', 'error')
    return
  }

  try {
    await saveBackgroundVideo(file)
    customVideoSize.value = file.size
    customVideoUrl.value = await getBackgroundVideoUrl()
    personalization.bgImage = 'custom-video'
    savePersonalization()
    diyEffects.loadSettings()
    showToast('视频背景已设置', 'success')
  } catch (e) {
    console.error('设置视频背景失败:', e)
    showToast('视频背景设置失败: ' + (e as Error).message, 'error')
  }
}

async function removeCustomVideo() {
  await clearBackgroundVideo()
  customVideoUrl.value = ''
  customVideoSize.value = 0
  if (personalization.bgImage === 'custom-video') {
    personalization.bgImage = 'bg-none'
    savePersonalization()
    diyEffects.loadSettings()
  }
  showToast('视频背景已移除', 'info')
}

// 重置个性化设置
function resetPersonalization() {
  Object.assign(personalization, defaultPersonalization)
  customBgPreview.value = ''
  localStorage.removeItem('zty-custom-bg')
  customVideoUrl.value = ''
  customVideoSize.value = 0
  void clearBackgroundVideo()
  savePersonalization()
  diyEffects.resetToDefaults()
  showToast('个性化设置已恢复默认', 'info')
}

// 重置窗口大小到默认 1200×800
async function resetWindowSize() {
  try {
    const win = getCurrentWindow()
    await win.setSize(new LogicalSize(1200, 800))
    await win.center()
    updateWindowSize()
    showToast('窗口大小已恢复默认', 'success')
  } catch (e) {
    console.error('恢复窗口大小失败:', e)
    showToast('恢复窗口大小失败', 'error')
  }
}

// 观察个性化设置变化并自动保存 + 实时应用效果
watch(personalization, () => {
  savePersonalization()
  diyEffects.loadSettings()
}, { deep: true })

// UI-10 修复: importSettings 校验导入的 JSON 数据, 避免恶意或损坏的设置导致配置异常
function validateSettings(data: any): { valid: boolean; errors: string[] } {
  const errors: string[] = []

  if (data === null || typeof data !== 'object') {
    return { valid: false, errors: ['数据必须是一个对象'] }
  }

  // 字段类型校验: 仅校验存在的字段, 不强制要求所有字段
  if (data.gamePath !== undefined && typeof data.gamePath !== 'string') {
    errors.push('gamePath 必须是字符串')
  }
  if (data.jvmMemory !== undefined) {
    if (typeof data.jvmMemory !== 'number' || Number.isNaN(data.jvmMemory)) {
      errors.push('jvmMemory 必须是数字')
    } else if (data.jvmMemory < 0 || data.jvmMemory > 65536) {
      errors.push('jvmMemory 必须在 0-65536 范围内')
    }
  }
  if (data.windowTitle !== undefined && typeof data.windowTitle !== 'string') {
    errors.push('windowTitle 必须是字符串')
  }
  if (data.javaPath !== undefined && typeof data.javaPath !== 'string') {
    errors.push('javaPath 必须是字符串')
  }
  if (data.jvmArgs !== undefined && typeof data.jvmArgs !== 'string') {
    errors.push('jvmArgs 必须是字符串')
  }
  if (data.javaVersion !== undefined && !['auto', '8', '11', '16', '17', '21', '25'].includes(data.javaVersion)) {
    errors.push('javaVersion 值无效，必须为 auto/8/11/16/17/21/25')
  }
  if (data.downloadSource !== undefined && !['mojang', 'bmclapi', 'mcbbs'].includes(data.downloadSource)) {
    errors.push('downloadSource 值无效，必须为 mojang/bmclapi/mcbbs')
  }
  if (data.downloadThreads !== undefined) {
    if (typeof data.downloadThreads !== 'number' || Number.isNaN(data.downloadThreads)) {
      errors.push('downloadThreads 必须是数字')
    } else if (data.downloadThreads < 1 || data.downloadThreads > 16) {
      errors.push('downloadThreads 必须在 1-16 范围内')
    }
  }
  if (data.downloadSpeedLimit !== undefined) {
    if (typeof data.downloadSpeedLimit !== 'number' || Number.isNaN(data.downloadSpeedLimit)) {
      errors.push('downloadSpeedLimit 必须是数字')
    } else if (data.downloadSpeedLimit < 0) {
      errors.push('downloadSpeedLimit 不能为负数')
    }
  }
  // 布尔字段校验
  const boolFields = ['checkUpdates', 'autoLaunch', 'autoRestart', 'startMinimized', 'showDebugInfo', 'verifyIntegrity']
  for (const f of boolFields) {
    if (data[f] !== undefined && typeof data[f] !== 'boolean') {
      errors.push(`${f} 必须是布尔值`)
    }
  }

  return { valid: errors.length === 0, errors }
}

async function saveSettings() {
  try {
    isSaving.value = true

    // UI-05 修复: 从 store 读取现有 minMemory, 避免硬编码 2048 覆盖用户已有配置
    // (UI 中没有 minMemory 输入框, 保留原值而非强制覆盖)
    const existingMinMemory = configStore.config?.java?.minMemory ?? defaultSettings.java.minMemory

    // UI-15 修复: 使用 batchUpdateConfig 一次性并行更新所有配置模块, 只触发一次 loadConfig
    // 旧实现顺序调用 4 个 updateXxxConfig, 每个内部都 reload, 共 4 次 loadConfig, 存在并发竞态
    await configStore.batchUpdateConfig({
      ui: {
        theme: currentTheme.value,
        updateRepo: settings.updateRepo.trim(),
        githubToken: settings.githubToken.trim()
      },
      java: {
        path: settings.javaPath,
        maxMemory: settings.jvmMemory,
        minMemory: existingMinMemory,
        extraArgs: settings.jvmArgs,
        // Bug F-02 修复(方案B): 补充缺失的 javaVersion 字段
        version: settings.javaVersion,
        // 按 Java 大版本预设的路径, 启动时无需再扫描系统
        paths: { ...settings.javaPaths }
      },
      download: {
        source: settings.downloadSource,
        threads: settings.downloadThreads,
        speedLimit: settings.downloadSpeedLimit,
        curseforgeApiKey: settings.curseforgeApiKey.trim(),
        defaultIsolateVersion: settings.defaultIsolateVersion
      },
      // Bug F-02 修复(方案B): 补充所有缺失的 game 配置字段
      game: {
        gameDirectory: settings.gamePath,
        windowTitle: settings.windowTitle,
        checkUpdates: settings.checkUpdates,
        autoLaunch: settings.autoLaunch,
        autoRestart: settings.autoRestart,
        startMinimized: settings.startMinimized,
        showDebugInfo: settings.showDebugInfo,
        verifyIntegrityOnLaunch: settings.verifyIntegrity,
        autoBackupWorlds: settings.autoBackupWorlds,
        worldBackupLimit: Math.min(50, Math.max(1, settings.worldBackupLimit || 1))
      },
      skin: {
        authlib_injector_enabled: skinSettings.enabled,
        offline_skin_server_url: skinSettings.serverUrl,
        littleskinClientId: skinSettings.littleskinClientId,
        littleskinClientSecret: skinSettings.littleskinClientSecret,
        littleskinRedirectUri: skinSettings.littleskinRedirectUri,
      }
    })

    // 登录有效期需要在后端触发「重新起算」，不能只依赖批量更新（否则会漏掉有效期校验）
    if (settings.accountSessionDays !== (configStore.config?.ui?.accountSessionDays ?? 7)) {
      try {
        const affected = await setAccountSessionDays(settings.accountSessionDays)
        if (affected > 0) {
          showToast(`已把 ${affected} 个账号的有效期按新设置重新起算`, 'info')
        }
      } catch (e) {
        console.error('保存登录有效期失败:', e)
      }
    }

    // 保存完成后从 store 同步 UI，确保显示的是后端实际持久化的值
    loadFromStore()

    // 同步"启动时最小化"本地标记, 保证下次启动窗口初始化阶段即可生效
    try {
      localStorage.setItem('zty-start-minimized', settings.startMinimized ? '1' : '0')
    } catch {
      // 忽略隐私模式存储失败
    }

    showToast('设置已保存', 'success')
  } catch (e) {
    console.error('保存设置失败:', e)
    showToast('保存失败: ' + (e as Error).message, 'error')
  } finally {
    isSaving.value = false
  }
}

/** 立即让所有正版 / 皮肤站账号的登录状态失效（下次启动游戏需重新登录） */
async function forceReloginAll() {
  const days = settings.accountSessionDays
  const confirmed = await askConfirm({
    title: '全部退出登录',
    message: `所有正版与皮肤站账号会立即需要重新登录${days === 0 ? '（当前设置为永不过期，仍会强制退出一次）' : `（有效期按 ${days} 天重新计算）`}。离线账号不受影响。`,
    confirmText: '确认'
  })
  if (!confirmed) return
  forcingRelogin.value = true
  try {
    const accounts = await api.msaGetSavedAccounts().catch(() => ({ accounts: [] }))
    const ygg = await api.yggdrasilGetAccounts().catch(() => ({ accounts: [] }))
    let count = 0
    // 把 last_login_at 回拨到「有效期起点 - days 再往前 1 秒」，等价于已过期
    for (const acc of accounts.accounts || []) {
      await api
        .expireAccountSession('microsoft', acc.uuid)
        .then(() => count++)
        .catch((e) => console.warn('使微软账号失效失败:', e))
    }
    for (const acc of ygg.accounts || []) {
      await api
        .expireAccountSession('yggdrasil', acc.uuid, acc.server_url)
        .then(() => count++)
        .catch((e) => console.warn('使皮肤站账号失效失败:', e))
    }
    showToast(count > 0 ? `已让 ${count} 个账号退出登录` : '没有需要退出的账号', 'success')
  } finally {
    forcingRelogin.value = false
  }
}

// ===== 启动器更新 =====
const checkingUpdate = ref(false)
const updateInfo = ref<LauncherUpdateInfo | null>(null)
const updateError = ref('')
const downloadingUpdate = ref('')
const updateDownloadedPath = ref('')

function formatAssetSize(bytes: number): string {
  if (!bytes) return '未知大小'
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}

async function checkUpdate() {
  if (checkingUpdate.value) return
  checkingUpdate.value = true
  updateError.value = ''
  updateInfo.value = null
  updateDownloadedPath.value = ''
  try {
    updateInfo.value = await checkLauncherUpdate()
  } catch (e) {
    updateError.value = '检查更新失败: ' + (e as Error).message
  } finally {
    checkingUpdate.value = false
  }
}

async function downloadUpdate(asset: LauncherUpdateAsset) {
  if (downloadingUpdate.value) return
  downloadingUpdate.value = asset.name
  updateError.value = ''
  try {
    updateDownloadedPath.value = await downloadLauncherUpdate(asset.url, asset.name, asset.digest ?? null, asset.size ?? null)
    showToast('更新安装包已下载', 'success')
  } catch (e) {
    updateError.value = '下载更新失败: ' + (e as Error).message
  } finally {
    downloadingUpdate.value = ''
  }
}

function resetSettings() {
  Object.assign(settings, {
    gamePath: defaultSettings.launch.gameDirectory,
    jvmMemory: defaultSettings.java.maxMemory,
    windowTitle: defaultSettings.launch.windowTitle,
    javaVersion: 'auto',
    javaPath: defaultSettings.java.path,
    javaPaths: { '25': '', '21': '', '17': '', '8': '' },
    jvmArgs: defaultSettings.java.extraArgs,
    downloadSource: defaultSettings.download.source,
    downloadThreads: defaultSettings.download.threads,
    downloadSpeedLimit: defaultSettings.download.speedLimit,
    curseforgeApiKey: defaultSettings.download.curseforgeApiKey,
    defaultIsolateVersion: false,
    updateRepo: '',
    githubToken: '',
    checkUpdates: defaultSettings.launch.checkUpdates,
    autoLaunch: defaultSettings.launch.autoLaunch,
    autoRestart: defaultSettings.launch.autoRestart,
    startMinimized: defaultSettings.launch.startMinimized,
    showDebugInfo: defaultSettings.launch.showDebugInfo,
    verifyIntegrity: defaultSettings.launch.verifyIntegrity,
    autoBackupWorlds: defaultSettings.launch.autoBackupWorlds,
    worldBackupLimit: defaultSettings.launch.worldBackupLimit,
  })
  showToast('设置已恢复默认', 'info')
}

async function resetAllSettings() {
  if (
    await askConfirm({
      title: '恢复默认设置',
      message: '所有设置项会回到初始值，外观与个性化也会重置。',
      confirmText: '恢复默认'
    })
  ) {
    // 1. 重置通用/游戏/Java/下载等设置
    resetSettings()
    // 2. 重置主题
    localStorage.removeItem('zty-theme')
    currentTheme.value = 'light'
    applyTheme()
    // 3. 重置个性化设置
    resetPersonalization()
    // 4. 持久化到后端
    await saveSettings()
    showToast('所有设置已恢复默认', 'success')
  }
}

async function exportSettings() {
  try {
    // 弹出保存对话框让用户选择路径
    const savePath = await saveFileDialog('导出设置', 'zty-settings.json', 'json')
    if (!savePath) return

    // 读取自定义背景数据（如果有）
    let customBgData: string | null = null
    if (personalization.bgImage === 'custom') {
      try {
        customBgData = localStorage.getItem('zty-custom-bg')
      } catch {}
    }

    // 构建完整导出数据（包含个性化、皮肤等所有设置）
    const data = {
      version: '1.0',
      exportedAt: new Date().toISOString(),
      settings: { ...settings },
      skin: { ...skinSettings },
      personalization: { ...personalization },
      customBg: customBgData,
      theme: currentTheme.value
    }

    const content = JSON.stringify(data, null, 2)
    await exportSettingsFile(savePath, content)
    showToast(`设置已导出到: ${savePath}`, 'success')
  } catch (e: any) {
    const msg = typeof e === 'string' ? e : e?.message || '未知错误'
    console.error('导出设置失败:', msg)
    showToast('导出失败: ' + msg, 'error')
  }
}

async function importSettings() {
  const input = document.createElement('input')
  input.type = 'file'
  input.accept = '.json'
  input.onchange = async (e: any) => {
    const file = e.target.files[0]
    if (file) {
      const reader = new FileReader()
      reader.onload = async (event: any) => {
        try {
          const data = JSON.parse(event.target.result)
          // UI-10 修复: 校验导入的 JSON 数据, 防止恶意或损坏的字段导致配置异常
          const settingsData = data.settings || data
          const result = validateSettings(settingsData)
          if (!result.valid) {
            showToast('导入失败：' + result.errors.join('; '), 'error')
            return
          }

          // 1. 导入通用设置（仅赋值已校验通过的字段）
          if (data.settings) {
            Object.assign(settings, data.settings)
          } else {
            Object.assign(settings, settingsData)
          }

          // 2. 导入主题
          if (data.theme && typeof data.theme === 'string' && ['light', 'dark', 'system'].includes(data.theme)) {
            currentTheme.value = data.theme
            localStorage.setItem('zty-theme', data.theme)
            applyTheme()
          }

          // 3. 导入个性化设置（deep watcher 会自动触发 savePersonalization + diyEffects.loadSettings）
          if (data.personalization) {
            Object.assign(personalization, { ...defaultPersonalization, ...data.personalization })
          }

          // 4. 导入自定义背景
          if (data.customBg && typeof data.customBg === 'string') {
            try {
              localStorage.setItem('zty-custom-bg', data.customBg)
            } catch {}
          }

          // 5. 导入皮肤设置
          if (data.skin) {
            Object.assign(skinSettings, data.skin)
          }

          // 6. 保存到后端（持久化所有设置）
          await saveSettings()

          showToast('设置已导入并应用', 'success')
        } catch {
          showToast('导入失败：文件格式错误', 'error')
        }
      }
      reader.readAsText(file)
    }
  }
  input.click()
}

async function browseGamePath() {
  try {
    const dir = await openDirectoryDialog('选择游戏目录')
    if (dir) {
      settings.gamePath = dir
      showToast('已选择游戏目录', 'success')
    }
  } catch (e) {
    console.error('选择目录失败:', e)
    showToast('选择目录失败', 'error')
  }
}

async function browseJavaPath() {
  try {
    const file = await openFileDialog('选择 Java 可执行文件', 'exe')
    if (file) {
      settings.javaPath = file
      showToast('已选择 Java 路径', 'success')
    }
  } catch (e) {
    console.error('选择文件失败:', e)
    showToast('选择文件失败', 'error')
  }
}

/** 为指定 Java 大版本选择可执行文件 */
async function browseJavaVersionPath(version: string) {
  try {
    const file = await openFileDialog(`选择 Java ${version} 可执行文件`, 'exe')
    if (file) {
      settings.javaPaths[version] = file
      showToast(`已设置 Java ${version} 路径`, 'success')
    }
  } catch (e) {
    console.error('选择 Java 路径失败:', e)
    showToast('选择文件失败', 'error')
  }
}

async function detectJava() {
  if (javaScanning.value) return
  javaScanning.value = true
  try {
    showToast('正在检测 Java 版本...', 'info')
    const result = await scanJavaVersions()
    if (result.found_javas && result.found_javas.length > 0) {
      // 优先使用推荐的 Java，否则使用第一个找到的
      const recommended = result.recommended_java || result.found_javas[0]
      settings.javaPath = recommended.path
      settings.javaVersion = recommended.version.split('.')[0]
      showToast(`已自动选择 Java ${recommended.version}`, 'success')
    } else {
      showToast('未找到任何 Java 版本', 'error')
    }
  } catch (e) {
    console.error('检测 Java 失败:', e)
    showToast(`检测 Java 失败: ${(e as Error).message || e}`, 'error')
  } finally {
    javaScanning.value = false
  }
}

async function loadFromStore() {
  // 从 store 加载设置
  const cfg = configStore.config
  if (cfg) {
    settings.gamePath = cfg.game?.gameDirectory || cfg.game?.game_directory || '.minecraft'
    // UI-04 修复: 数值字段使用 ?? 而非 ||, 避免 0 值被错误回退为默认值
    settings.jvmMemory = cfg.java?.maxMemory ?? 4096
    settings.windowTitle = cfg.game?.windowTitle || 'Minecraft'
    settings.javaPath = cfg.java?.path ?? ''
    settings.jvmArgs = cfg.java?.extraArgs ?? '-XX:+UseG1GC -XX:+ParallelRefProcEnabled'
    // Bug F-02 修复(方案B): 加载 javaVersion 字段
    settings.javaVersion = cfg.java?.version ?? 'auto'
    // 按 Java 大版本预设的路径
    const savedPaths = cfg.java?.paths || {}
    settings.javaPaths = {
      '25': savedPaths['25'] || '',
      '21': savedPaths['21'] || '',
      '17': savedPaths['17'] || '',
      '8': savedPaths['8'] || '',
    }
    settings.downloadSource = cfg.download?.source ?? 'bmclapi'
    settings.downloadThreads = cfg.download?.threads ?? 8
    settings.downloadSpeedLimit = cfg.download?.speedLimit ?? 0  // 0 = 不限制
    settings.curseforgeApiKey = cfg.download?.curseforgeApiKey ?? ''
    settings.defaultIsolateVersion = cfg.download?.defaultIsolateVersion ?? false
    settings.updateRepo = cfg.ui?.updateRepo ?? ''
    settings.githubToken = cfg.ui?.githubToken ?? ''
    settings.checkUpdates = cfg.game?.checkUpdates ?? true
    settings.autoLaunch = cfg.game?.autoLaunch ?? false
    settings.autoRestart = cfg.game?.autoRestart ?? false
    settings.startMinimized = cfg.game?.startMinimized ?? false
    settings.showDebugInfo = cfg.game?.showDebugInfo ?? false
    settings.verifyIntegrity = cfg.game?.verifyIntegrityOnLaunch ?? true
    settings.autoBackupWorlds = cfg.game?.autoBackupWorlds ?? true
    settings.worldBackupLimit = cfg.game?.worldBackupLimit ?? 5
    settings.accountSessionDays = cfg.ui?.accountSessionDays ?? 7
    try {
      localStorage.setItem('zty-start-minimized', settings.startMinimized ? '1' : '0')
    } catch {
      // 忽略隐私模式存储失败
    }

    // 加载主题
    if (cfg.ui?.theme) {
      currentTheme.value = cfg.ui.theme
    }

    // 加载皮肤设置
    skinSettings.enabled = cfg.skin?.authlib_injector_enabled ?? true
    skinSettings.serverUrl = cfg.skin?.offline_skin_server_url || 'https://littleskin.cn'
    skinSettings.littleskinClientId = cfg.skin?.littleskinClientId ?? ''
    skinSettings.littleskinClientSecret = cfg.skin?.littleskinClientSecret ?? ''
    skinSettings.littleskinRedirectUri = cfg.skin?.littleskinRedirectUri || 'http://127.0.0.1/callback'
  }
}

onMounted(async () => {
  // 加载本地主题
  const saved = localStorage.getItem('zty-theme')
  if (saved) currentTheme.value = saved
  applyTheme()

  // 加载个性化设置
  loadPersonalizationFromStorage()

  // 恢复已保存的视频背景
  void (async () => {
    try {
      const blob = await getBackgroundVideoBlob()
      if (!blob) return
      customVideoSize.value = blob.size
      customVideoUrl.value = await getBackgroundVideoUrl()
    } catch (e) {
      console.warn('读取视频背景失败:', e)
    }
  })()

  // 加载 store 中的设置
  try {
    await configStore.loadConfig()
    loadFromStore()
  } catch (e) {
    console.error('加载设置失败:', e)
  }

  // 窗口大小显示
  window.addEventListener('resize', updateWindowSize)
})

// UI-18 修复: 组件卸载时清理 toast timer, 避免卸载后回调仍执行状态更新
onUnmounted(() => {
  if (toastTimer) {
    clearTimeout(toastTimer)
    toastTimer = null
  }
  window.removeEventListener('resize', updateWindowSize)
})
</script>

<style scoped>
.page-container {
  width: 100%;
}

.page-header { margin-bottom: 20px; }
.page-title { font-size: 22px; font-weight: 600; color: var(--text-primary); margin: 0 0 4px; }
.page-subtitle { font-size: 13px; color: var(--text-secondary); margin: 0; }

/* 左侧标签页布局 */
.settings-layout {
  display: grid;
  grid-template-columns: minmax(288px, 320px) minmax(0, 1fr);
  gap: 16px;
  align-items: start;
}

.settings-sidebar {
  position: sticky;
  top: 24px;
  padding: 4px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
}

.tab-nav {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.tab-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 36px;
  padding: 0 10px;
  background: transparent;
  border: none;
  border-radius: var(--ctl-radius);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  text-align: left;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.tab-item:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.tab-item.active {
  background: var(--accent-soft);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.tab-item i {
  font-size: 15px;
  color: inherit;
}

/* 右侧内容区: 美西螈把内容也做成一张独立面板卡 */
.settings-content {
  min-width: 0;
  min-height: 480px;
  padding: 24px;
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.tab-panel {
  display: flex;
  flex-direction: column;
}

.panel-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
}

.panel-title i {
  font-size: 15px;
  color: inherit;
}

.panel-title-mt { margin-top: 32px; }

.panel-desc {
  margin: 4px 0 0;
  font-size: 12px;
  color: var(--text-muted);
}

/* 设置分组: 标题 + 分隔线, 不做卡片套卡片 */
.settings-card {
  display: flex;
  flex-direction: column;
  margin-top: 12px;
  padding: 4px 16px 8px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
}

.settings-card-mt { margin-top: 24px; }

/* 悬浮工具箱快捷键 */
.overlay-hotkey-grid {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--text-secondary);
}

.overlay-hotkey-grid kbd {
  display: inline-block;
  min-width: 104px;
  margin-right: 8px;
  padding: 2px 6px;
  border: 1px solid var(--border);
  border-radius: 4px;
  background: var(--bg-tertiary);
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-primary);
}

.setting-item {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 24px;
  padding: 12px 0;
  border-bottom: 1px solid var(--border);
}

.setting-item:last-child { border-bottom: none; }

.setting-item-column {
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
}

.setting-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.setting-label {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.setting-desc {
  font-size: 12px;
  color: var(--text-muted);
  line-height: 1.5;
}

.settings-card > .panel-title { padding: 14px 0 6px; }

.setting-note {
  margin: 10px 0;
  padding: 12px;
  background: var(--bg-secondary);
  border-radius: var(--ctl-radius);
  font-size: 12px;
  line-height: 1.7;
  color: var(--text-secondary);
}

.setting-note p { margin: 2px 0; }

.theme-selector {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.theme-btn {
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
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.theme-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.theme-btn.active {
  background: var(--accent-soft);
  border-color: var(--accent-line);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

.input-group {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 320px;
  max-width: 100%;
}

.setting-input {
  width: 240px;
  height: 36px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.setting-input.small {
  width: 88px;
  font-family: var(--font-mono);
}

.input-group .setting-input {
  flex: 1;
  width: auto;
  min-width: 0;
}

.input-group .setting-input.small {
  flex: 0 0 88px;
}

.setting-item-column .setting-input { width: 100%; }

.setting-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.input-suffix {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-muted);
  white-space: nowrap;
}

.btn-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 36px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-secondary);
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.btn-icon:hover:not(:disabled) {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.btn-icon:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-icon i { font-size: 14px; }

.setting-select {
  height: 36px;
  min-width: 160px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
}

/* 开关保留胶囊形: 控件语义 */
.toggle-btn {
  position: relative;
  width: 44px;
  height: 24px;
  padding: 0;
  border: none;
  border-radius: var(--radius-md);
  background: var(--bg-tertiary);
  cursor: pointer;
  flex-shrink: 0;
  transition: background-color 0.15s ease;
}

.toggle-btn.active { background: var(--primary); }

.toggle-slider {
  position: absolute;
  top: 3px;
  left: 3px;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: #fff;
  transition: left 0.15s ease;
}

.toggle-btn.active .toggle-slider { left: 23px; }

/* 数据管理 */
.data-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  padding: 16px 0;
}

/* 按钮: 一个主色, 无渐变, 无发光, 悬停不位移 */
.btn-primary,
.btn-secondary,
.btn-danger {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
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

.btn-primary:hover:not(:disabled) { background: #1d4ed8; }

.btn-secondary {
  background: var(--bg-primary);
  border-color: var(--border);
  color: var(--text-primary);
}

.btn-secondary:hover:not(:disabled) { background: var(--bg-tertiary); }

.btn-danger {
  background: #dc2626;
  color: #fff;
}

.btn-danger:hover:not(:disabled) { background: #b91c1c; }

.btn-primary:disabled,
.btn-secondary:disabled,
.btn-danger:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-sm {
  height: 30px;
  padding: 0 10px;
  font-size: 12px;
}

/* 操作按钮 */
.actions-bar {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 24px;
  padding-top: 16px;
  border-top: 1px solid var(--border);
}

/* Toast */
.toast {
  position: fixed;
  right: 24px;
  bottom: 24px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 14px;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--panel-radius);
  box-shadow: var(--shadow-lg);
  z-index: 1000;
}

.toast.success i { color: var(--success-ink); }
.toast.error i { color: var(--danger-ink); }
.toast.info i { color: var(--primary); }
.toast span { font-size: 13px; color: var(--text-primary); }

.toast-enter-active,
.toast-leave-active {
  transition: opacity 0.2s ease, transform 0.2s ease;
}

.toast-enter-from,
.toast-leave-to {
  opacity: 0;
  transform: translateY(8px);
}

@media (max-width: 800px) {
  .settings-layout { grid-template-columns: minmax(0, 1fr); }
  .settings-sidebar { position: static; }
  .tab-nav { flex-direction: row; overflow-x: auto; }
  .tab-item { width: auto; white-space: nowrap; }
  .setting-item { grid-template-columns: minmax(0, 1fr); gap: 8px; }
  .setting-input { width: 100%; }
}

/* ============ 个性化设置样式 ============ */

/* 个性化页: 每个分组是一张独立卡片, 有边界和内边距, 避免只剩分隔线 */
.personalize-panel .settings-card {
  margin-top: 16px;
  padding: 4px 16px 8px;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--bg-primary);
}

/* 纯按钮的收尾分组不需要卡片外壳 */
.personalize-panel .settings-card:last-of-type {
  padding: 0;
  border: none;
  background: transparent;
}

.personalize-panel .setting-item {
  padding: 12px 0;
}

.personalize-panel .personalize-bg-grid,
.personalize-panel .personalize-theme-grid,
.personalize-panel .personalize-style-grid {
  padding-bottom: 12px;
}

.personalize-section-title {
  margin: 0;
  padding: 14px 0 6px;
  font-size: 13px;
  font-weight: 600;
  color: var(--text-secondary);
}

/* 背景图片网格 */
.personalize-bg-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(132px, 1fr));
  gap: 8px;
  padding: 8px 0 12px;
}

.personalize-bg-item {
  position: relative;
  aspect-ratio: 16 / 9;
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  cursor: pointer;
  transition: border-color 0.15s ease;
}

.personalize-bg-item:hover {
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

.personalize-bg-item.active {
  border-color: var(--primary);
}

.personalize-bg-preview {
  width: 100%;
  height: 100%;
  background-size: cover;
  background-position: center;
  background-repeat: no-repeat;
  display: flex;
  align-items: center;
  justify-content: center;
}

.personalize-bg-item.personalize-bg-custom .personalize-bg-preview {
  background-color: var(--bg-tertiary);
}

.personalize-bg-item.personalize-bg-custom .personalize-bg-preview i {
  font-size: 18px;
  color: var(--text-muted);
}

/* 视频背景卡片 */
.personalize-video-preview {
  overflow: hidden;
  background: var(--bg-tertiary);
}

.personalize-video-preview video {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.personalize-video-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  padding-bottom: 12px;
}

.personalize-video-info {
  font-size: 12px;
  color: var(--text-muted);
  line-height: 1.6;
}

.personalize-bg-label {
  position: absolute;
  bottom: 0;
  left: 0;
  right: 0;
  padding: 3px 6px;
  background: rgba(0, 0, 0, 0.55);
  color: #fff;
  font-size: 11px;
  font-weight: 400;
  text-align: center;
}

/* 个性化滑块 */
.personalize-slider {
  width: 220px;
  height: 4px;
  border-radius: 2px;
  background: var(--border);
  outline: none;
  accent-color: var(--primary);
}

/* 颜色选择器 */
.personalize-color-input {
  width: 36px;
  height: 36px;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: none;
  cursor: pointer;
}

/* 样式按钮网格 */
.personalize-style-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 8px;
  padding: 8px 0 12px;
}

.personalize-style-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 32px;
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.personalize-style-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.personalize-style-btn.active {
  background: var(--accent-soft);
  border-color: var(--accent-line);
  color: color-mix(in srgb, var(--primary) 80%, var(--text-primary));
}

/* 主题色网格 */
.personalize-theme-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
  padding: 8px 0 12px;
}

.personalize-theme-btn {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 36px;
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.personalize-theme-btn:hover {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.personalize-theme-btn.active {
  border-color: var(--theme-color, var(--primary));
  background: color-mix(in srgb, var(--theme-color, var(--primary)) 10%, transparent);
  color: var(--text-primary);
}

.personalize-theme-dot {
  width: 12px;
  height: 12px;
  border-radius: 50%;
  background: var(--theme-color, var(--primary));
  flex-shrink: 0;
}

/* 重置按钮 */
.personalize-reset-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  width: 100%;
  height: 36px;
  margin: 12px 0;
  padding: 0 16px;
  border: 1px solid color-mix(in srgb, var(--danger) 34%, transparent);
  border-radius: var(--ctl-radius);
  background: transparent;
  color: var(--danger-ink);
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}

.personalize-reset-btn:hover {
  background: color-mix(in srgb, var(--danger) 8%, transparent);
}

.personalize-reset-btn i {
  font-size: 14px;
}

/* 响应式调整 */
@media (max-width: 1024px) {
  .personalize-bg-grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .personalize-theme-grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}

@media (max-width: 640px) {
  .personalize-bg-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .personalize-style-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .personalize-theme-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .personalize-slider {
    width: 100%;
  }
}

/* 启动器更新 */
.update-result-card {
  margin-top: 16px;
}

.update-result {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px 12px;
  border-radius: var(--ctl-radius);
  font-size: 13px;
  line-height: 1.6;
}

.update-result.info {
  background: var(--bg-secondary);
  color: var(--text-secondary);
}

.update-result.error {
  margin-top: 12px;
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  color: var(--danger-ink);
}

.update-version-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 12px 0;
}

.update-version-row > div {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.update-current {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}

.update-latest {
  font-size: 12px;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
}

.update-badge {
  flex-shrink: 0;
  padding: 2px 6px;
  border-radius: 4px;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
  font-size: 11px;
}

.update-badge.new {
  background: color-mix(in srgb, var(--success) 12%, transparent);
  color: var(--success-ink);
}

.update-notes {
  margin: 12px 0;
  max-height: 220px;
  overflow: auto;
  padding: 12px;
  border-radius: var(--ctl-radius);
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 1.6;
  white-space: pre-wrap;
}

.update-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  padding-bottom: 12px;
}

.update-downloaded {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin: 12px 0;
  padding: 10px 12px;
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--success) 10%, transparent);
  color: var(--success-ink);
  font-size: 12px;
  line-height: 1.6;
}

/* ===== Axolotl 风格重构 ===== */
.ax-page-header {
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

.settings-page .settings-sidebar {
  padding: 12px;
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

/* 每个标签对应的内容页: 完整面板边框, 圆角与透明度跟随个性化 */
.settings-page .settings-content {
  padding: 24px;
  background: var(--surface-2);
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-lg);
}

.settings-page .tab-panel {
  max-width: 1024px;
  margin: 0 auto;
}

.settings-page .tab-nav {
  gap: 2px;
}

.settings-page .tab-item {
  height: 36px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  font-size: 14px;
  font-weight: 600;
  color: var(--text-secondary);
}

.settings-page .tab-item:hover {
  background: var(--surface-3);
  color: var(--text-primary);
}

.settings-page .tab-item.active {
  background: var(--primary);
  color: #fff;
}

.settings-page .panel-title {
  font-size: 14px;
  font-weight: 700;
}

.settings-page .panel-desc {
  font-size: 12px;
  color: var(--text-muted);
}

/* 设置分组: 完整边框卡片, 底色/描边/圆角全部走个性化变量 */
.settings-page .settings-card {
  margin-top: 12px;
  padding: 2px 16px;
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-md);
  background: var(--surface-3);
}

.settings-page .personalize-panel .settings-card {
  padding: 2px 16px;
  border: 1px solid var(--surface-4);
  border-radius: var(--radius-md);
  background: var(--surface-3);
}

.settings-page .personalize-panel .settings-card:last-of-type {
  padding: 0;
  border: none;
  background: transparent;
  box-shadow: none;
}

.settings-page .setting-item {
  padding: 14px 0;
}

.settings-page .setting-label {
  font-size: 14px;
  font-weight: 600;
}

.settings-page .setting-desc {
  font-size: 13px;
}

.settings-page .setting-note,
.settings-page .update-notes {
  background: var(--surface-3);
}

.settings-page .theme-btn,
.settings-page .personalize-style-btn,
.settings-page .personalize-theme-btn,
.settings-page .setting-input,
.settings-page .setting-select,
.settings-page .btn-icon {
  background: var(--surface-4);
  border-radius: var(--radius-md);
}

.settings-page .theme-btn,
.settings-page .personalize-style-btn,
.settings-page .personalize-theme-btn,
.settings-page .btn-icon {
  box-shadow: inset 0 0 0 1px var(--surface-5);
}

.settings-page .theme-btn:hover,
.settings-page .personalize-style-btn:hover,
.settings-page .personalize-theme-btn:hover,
.settings-page .btn-icon:hover:not(:disabled) {
  background: var(--surface-4);
  filter: brightness(var(--hover-brightness, 0.96));
}

.settings-page .theme-btn.active,
.settings-page .personalize-style-btn.active,
.settings-page .personalize-theme-btn.active {
  background: color-mix(in srgb, var(--primary) 14%, var(--surface-3));
  border-color: var(--primary);
  color: var(--primary);
}

.settings-page .personalize-bg-item {
  border-radius: var(--radius-md);
}

.settings-page .btn-primary,
.settings-page .btn-secondary,
.settings-page .btn-danger {
  height: 36px;
  border-radius: var(--radius-md);
  font-size: 14px;
  font-weight: 600;
}

.settings-page .btn-primary {
  background: var(--primary-dark);
}

.settings-page .btn-secondary {
  background: var(--surface-4);
  border-color: transparent;
  box-shadow: inset 0 0 0 1px var(--surface-5);
}

.settings-page .btn-secondary:hover:not(:disabled) {
  background: var(--surface-4);
  filter: brightness(var(--hover-brightness, 0.96));
}

/* ===== 外观: 首页布局与主题色 ===== */
.layout-choice-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  width: 100%;
}

.layout-choice {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 10px;
  border: 2px solid var(--surface-4);
  border-radius: var(--radius-lg);
  background: var(--surface-3);
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.layout-choice:hover {
  border-color: var(--surface-5);
}

.layout-choice.active {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--primary) 8%, var(--surface-3));
}

.layout-choice-preview {
  display: block;
  overflow: hidden;
  border-radius: var(--radius-sm);
}

.layout-choice-meta {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 0 2px 2px;
}

.layout-choice-title {
  font-size: 13px;
  font-weight: 700;
  color: var(--text-primary);
}

.layout-choice-desc {
  font-size: 12px;
  line-height: 1.45;
  color: var(--text-muted);
}

.layout-choice-check {
  position: absolute;
  top: 14px;
  right: 14px;
  padding: 3px;
  border-radius: 50%;
  background: var(--primary);
  color: #fff;
  font-size: 10px;
}

.theme-color-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
  gap: 8px;
  width: 100%;
}

.theme-color-btn {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--surface-5);
  border-radius: var(--radius-md);
  background: var(--surface-4);
  color: var(--text-primary);
  font: inherit;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease, filter 0.15s ease;
}

.theme-color-btn:hover {
  filter: brightness(var(--hover-brightness, 0.96));
}

.theme-color-btn.active {
  border-color: var(--theme-color, var(--primary));
  background: color-mix(in srgb, var(--theme-color, var(--primary)) 12%, var(--surface-4));
}

.theme-color-dot {
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--theme-color, var(--primary));
}

/* 界面布局: 三选一, 卡片内左图右文, 小屏改为上下排列 */
.ui-layout-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
  width: 100%;
}

.ui-layout-grid .layout-choice {
  gap: 8px;
}

.ui-layout-grid .layout-choice-desc {
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

@media (max-width: 1100px) {
  .ui-layout-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 640px) {
  .layout-choice-grid {
    grid-template-columns: minmax(0, 1fr);
  }

  .ui-layout-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}

/* ===== PCL 布局内嵌: 去掉页面标题与自身侧栏, 只保留白色卡片 ===== */
.settings-page.pcl-embedded {
  padding: 0;
  background: transparent;
}

.settings-page.pcl-embedded .ax-page-header {
  display: none;
}

.settings-page.pcl-embedded .settings-layout {
  display: block;
}

.settings-page.pcl-embedded .settings-content {
  min-height: 0;
  padding: 0;
  background: transparent;
  border: none;
  border-radius: 0;
}

.settings-page.pcl-embedded .settings-card {
  margin-bottom: 10px;
  border: 1px solid #d6e6f7;
  border-radius: 4px;
  background: #fff;
}

.settings-page.pcl-embedded .panel-title {
  font-size: 14px;
  color: #343d4a;
}

.settings-page.pcl-embedded .panel-desc {
  color: #8c8c8c;
}

.settings-page.pcl-embedded .tab-panel {
  max-width: 720px;
  margin: 0;
}
</style>
