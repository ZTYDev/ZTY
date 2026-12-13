<template>
  <div class="about-panel fade-in">
    <!-- 应用信息卡片 -->
    <div class="about-card hero-card">
      <div class="hero-logo">
        <img src="/logo.png" alt="Zest To You" class="logo-img" />
      </div>
      <div class="hero-info">
        <h2 class="app-title">Zest To You</h2>
        <p class="app-tagline">现代化 Minecraft 启动器</p>
        <div v-if="appVersion" class="version-badge">
          <i class="pi pi-tag"></i>
          <span>v{{ appVersion }}</span>
        </div>
      </div>
    </div>

    <!-- 功能特性 -->
    <div class="about-card">
      <h3 class="card-title"><i class="pi pi-star"></i> 功能特性</h3>
      <div class="feature-grid">
        <div class="feature-item">
          <i class="pi pi-box"></i>
          <div class="feature-text">
            <span class="feature-name">版本管理</span>
            <span class="feature-desc">支持原版、Forge、Fabric、NeoForge</span>
          </div>
        </div>
        <div class="feature-item">
          <i class="pi pi-th-large"></i>
          <div class="feature-text">
            <span class="feature-name">模组管理</span>
            <span class="feature-desc">集成 Modrinth 模组平台</span>
          </div>
        </div>
        <div class="feature-item">
          <i class="pi pi-link"></i>
          <div class="feature-text">
            <span class="feature-name">联机功能</span>
            <span class="feature-desc">P2P 联机与中继服务器支持</span>
          </div>
        </div>
        <div class="feature-item">
          <i class="pi pi-user"></i>
          <div class="feature-text">
            <span class="feature-name">账号管理</span>
            <span class="feature-desc">支持微软正版与离线登录</span>
          </div>
        </div>
        <div class="feature-item">
          <i class="pi pi-download"></i>
          <div class="feature-text">
            <span class="feature-name">高速下载</span>
            <span class="feature-desc">多线程下载与多源加速</span>
          </div>
        </div>
        <div class="feature-item">
          <i class="pi pi-java"></i>
          <div class="feature-text">
            <span class="feature-name">Java 管理</span>
            <span class="feature-desc">自动检测与一键安装</span>
          </div>
        </div>
      </div>
    </div>

    <!-- 技术栈 -->
    <div class="about-card">
      <h3 class="card-title"><i class="pi pi-code"></i> 技术栈</h3>
      <div class="tech-list">
        <div class="tech-item">
          <span class="tech-name">Tauri 2.0</span>
          <span class="tech-desc">桌面应用框架</span>
        </div>
        <div class="tech-item">
          <span class="tech-name">Rust</span>
          <span class="tech-desc">后端核心语言</span>
        </div>
        <div class="tech-item">
          <span class="tech-name">Vue 3</span>
          <span class="tech-desc">前端 UI 框架</span>
        </div>
        <div class="tech-item">
          <span class="tech-name">TypeScript</span>
          <span class="tech-desc">前端类型安全</span>
        </div>
        <div class="tech-item">
          <span class="tech-name">SQLite</span>
          <span class="tech-desc">本地数据存储</span>
        </div>
        <div class="tech-item">
          <span class="tech-name">Tailwind CSS</span>
          <span class="tech-desc">样式工具框架</span>
        </div>
      </div>
    </div>

    <!-- 反馈 -->
    <div class="about-card">
      <h3 class="card-title"><i class="pi pi-envelope"></i> 反馈与建议</h3>
      <p class="feedback-desc">
        遇到 Bug、想提功能建议，或想反馈使用体验，欢迎发邮件给我。
        附上日志文件能更快定位问题。
      </p>
      <div class="feedback-row">
        <span class="feedback-mail">{{ FEEDBACK_EMAIL }}</span>
        <button class="feedback-btn" @click="copyEmail">
          <i :class="copied ? 'pi pi-check' : 'pi pi-copy'"></i>
          <span>{{ copied ? '已复制' : '复制邮箱' }}</span>
        </button>
        <button class="feedback-btn primary" @click="sendMail">
          <i class="pi pi-send"></i>
          <span>发送邮件</span>
        </button>
      </div>
      <p v-if="feedbackTip" class="feedback-tip">
        <i class="pi pi-exclamation-circle"></i>
        {{ feedbackTip }}
      </p>
      <p class="feedback-hint">
        <i class="pi pi-info-circle"></i>
        日志位于 ZTY 数据目录的 logs 文件夹，也可以在「日志」页面一键导出压缩包，作为附件发送。
      </p>
    </div>

    <!-- 赞助 -->
    <div class="about-card sponsor-card">
      <h3 class="card-title"><i class="pi pi-heart"></i> 支持开发者</h3>
      <p class="sponsor-desc">
        Zest To You 是免费开源的启动器，开发与维护都需要投入大量时间与精力。
        如果你觉得它对你有帮助，欢迎前往爱发电赞助我一杯咖啡，你的支持是我持续更新的动力。
      </p>
      <button class="sponsor-btn" @click="openSponsor">
        <i class="pi pi-heart-fill"></i>
        <span>前往爱发电赞助</span>
      </button>
    </div>

    <!-- 版权信息 -->
    <div class="about-card copyright-card">
      <h3 class="card-title"><i class="pi pi-info-circle"></i> 版权信息</h3>
      <p class="copyright-text">
        Zest To You 是一款开源的 Minecraft 启动器。
      </p>
      <p class="copyright-text">
        Minecraft 是 Mojang Studios 的商标。本启动器不隶属于 Mojang Studios 或 Microsoft。
      </p>
      <p class="copyright-text muted">
        © {{ currentYear }} Zest To You. 保留所有权利。
      </p>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, onMounted, onUnmounted } from 'vue'
import { getVersion } from '@tauri-apps/api/app'
import { open as shellOpen } from '@tauri-apps/plugin-shell'

/** 反馈邮箱 */
const FEEDBACK_EMAIL = 'zty0216mc@outlook.com'

/** 爱发电赞助地址 */
const SPONSOR_URL = 'https://afdian.com/a/z-t-y'

const appVersion = ref('')
const currentYear = new Date().getFullYear()
const copied = ref(false)
const feedbackTip = ref('')
let copyTimer: ReturnType<typeof setTimeout> | null = null

onMounted(async () => {
  try {
    appVersion.value = await getVersion()
  } catch (e) {
    console.warn('获取应用版本失败:', e)
  }
})

onUnmounted(() => {
  if (copyTimer) clearTimeout(copyTimer)
  copyTimer = null
})

/** 复制邮箱到剪贴板 (没有邮件客户端时也能手动发信) */
async function copyEmail() {
  try {
    await navigator.clipboard.writeText(FEEDBACK_EMAIL)
    copied.value = true
    feedbackTip.value = ''
    if (copyTimer) clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copied.value = false
      copyTimer = null
    }, 2000)
  } catch (e) {
    console.warn('复制邮箱失败:', e)
    feedbackTip.value = `自动复制失败，请手动记录邮箱：${FEEDBACK_EMAIL}`
  }
}

/** 调起系统邮件客户端; 失败时退化为复制邮箱 */
async function sendMail() {
  const subject = '[ZTY 反馈] '
  const body = [
    '',
    '',
    '---',
    `启动器版本: ${appVersion.value || '未知'}`,
    `系统: ${navigator.userAgent}`,
    '',
    '问题描述:',
    '复现步骤:'
  ].join('\n')

  const mailto = `mailto:${FEEDBACK_EMAIL}?subject=${encodeURIComponent(subject)}&body=${encodeURIComponent(body)}`
  try {
    feedbackTip.value = ''
    await shellOpen(mailto)
  } catch (e) {
    console.warn('打开邮件客户端失败, 已改为复制邮箱:', e)
    await copyEmail()
    feedbackTip.value = '未找到可用的邮件客户端，邮箱已复制，请手动粘贴到你常用的邮箱里发送。'
  }
}

/** 打开爱发电赞助页面 */
async function openSponsor() {
  try {
    await shellOpen(SPONSOR_URL)
  } catch (e) {
    console.warn('打开赞助页面失败:', e)
  }
}
</script>

<style scoped>
.about-panel {
  display: grid;
  gap: 16px;
}

.about-card {
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  padding: 20px;
}

.card-title {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 16px;
}

.card-title i {
  font-size: 16px;
  color: var(--text-secondary);
}

/* Hero 卡片: 纯色底, 标题回到正文色 */
.hero-card {
  display: flex;
  align-items: center;
  gap: 24px;
  background: var(--bg-primary);
}

.hero-logo {
  width: 220px;
  height: 80px;
  flex-shrink: 0;
}

.logo-img {
  width: 100%;
  height: 100%;
  object-fit: contain;
}

.hero-info {
  flex: 1;
  min-width: 0;
}

.app-title {
  font-size: 22px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 4px;
}

.app-tagline {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0 0 12px;
}

.version-badge {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 2px 8px;
  border-radius: 4px;
  background: var(--bg-tertiary);
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 400;
  color: var(--text-secondary);
}

.version-badge i {
  font-size: 11px;
  color: inherit;
}

/* 功能特性 */
.feature-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
  gap: 12px;
}

.feature-item {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 12px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
}

.feature-item i {
  font-size: 16px;
  color: var(--text-secondary);
  margin-top: 2px;
}

.feature-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.feature-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
}

.feature-desc {
  font-size: 12px;
  color: var(--text-secondary);
  line-height: 1.6;
}

/* 技术栈 */
.tech-list {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
  gap: 8px;
}

.tech-item {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 12px 16px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
}

.tech-name {
  font-family: var(--font-mono);
  font-size: 12px;
  font-weight: 500;
  color: var(--text-primary);
}

.tech-desc {
  font-size: 12px;
  color: var(--text-secondary);
}

/* 反馈 */
.feedback-desc {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0 0 16px;
  line-height: 1.7;
}

.feedback-row {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  padding: 12px 16px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
}

.feedback-mail {
  flex: 1;
  min-width: 200px;
  font-family: var(--font-mono);
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  word-break: break-all;
}

.feedback-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.feedback-btn i {
  font-size: 13px;
  color: inherit;
}

.feedback-btn:hover {
  background: var(--bg-tertiary);
}

.feedback-btn.primary {
  background: var(--primary-dark);
  border-color: var(--primary-dark);
  color: #fff;
}

.feedback-btn.primary:hover {
  background: #1d4ed8;
  border-color: #1d4ed8;
}

.feedback-tip {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  margin: 12px 0 0;
  padding: 8px 12px;
  border: 1px solid color-mix(in srgb, var(--warning) 30%, transparent);
  border-radius: var(--ctl-radius);
  background: color-mix(in srgb, var(--warning) 8%, transparent);
  font-size: 12px;
  color: var(--warning-ink);
  line-height: 1.7;
}

.feedback-tip i,
.feedback-hint i {
  font-size: 14px;
  margin-top: 2px;
  color: inherit;
}

.feedback-hint {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  margin: 12px 0 0;
  font-size: 12px;
  color: var(--text-muted);
  line-height: 1.7;
}

/* 赞助: 纯色主按钮, 无渐变无发光 */
.sponsor-card {
  background: var(--bg-primary);
}

.sponsor-desc {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0 0 16px;
  line-height: 1.7;
}

.sponsor-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 36px;
  padding: 0 16px;
  border: 1px solid transparent;
  border-radius: var(--ctl-radius);
  background: var(--primary-dark);
  color: #fff;
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.sponsor-btn:hover {
  background: #1d4ed8;
}

.sponsor-btn i {
  font-size: 14px;
  color: inherit;
}

/* 版权信息 */
.copyright-card .copyright-text {
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 8px;
  line-height: 1.7;
}

.copyright-card .copyright-text.muted {
  color: var(--text-muted);
  margin-top: 12px;
  margin-bottom: 0;
}

@media (max-width: 768px) {
  .hero-card {
    flex-direction: column;
    align-items: flex-start;
    gap: 16px;
  }

  .hero-logo {
    width: 180px;
    height: 64px;
  }
}
</style>
