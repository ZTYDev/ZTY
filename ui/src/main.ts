import { createApp } from 'vue'
import { createPinia } from 'pinia'
import PrimeVue from 'primevue/config'
import ToastService from 'primevue/toastservice'
import DialogService from 'primevue/dialogservice'
import ConfirmationService from 'primevue/confirmationservice'
import 'primevue/resources/themes/lara-light-blue/theme.css'
import 'primevue/resources/primevue.min.css'
import 'primeicons/primeicons.css'
import 'primeflex/primeflex.css'
import App from './App.vue'
import router from './router'
import { vSlidingPill } from './directives/slidingPill'
import { tooltipDirective } from './shims/modrinth-ui/directives/tooltip'
import { applyUiLayout, syncUiLayoutFromBackend, type UiLayoutMode } from './utils/uiLayout'
import { initAppearance } from './utils/appearanceBoot'
import { useAccountStore } from './stores/account'
import { initSmoothTabs } from './utils/smoothTabs'
import './style.css'
import './styles/axolotl-icons.css'
import './styles/ax-pages.css'
import './styles/motion.css'
import './styles/lab-tokens.css'

/**
 * 订阅后端广播的布局变更。
 *
 * 后端在 update_config_internal 里比对旧值后 emit `ui-layout-changed`,
 * 其它窗口（以及本窗口通过别的入口改配置的场景）都能即时套用新外壳。
 * 浏览器调试环境没有事件系统, 直接跳过。
 */
async function watchBackendLayout() {
  try {
    const { listen } = await import('@tauri-apps/api/event')
    await listen<string>('ui-layout-changed', (event) => {
      const value = event.payload
      if (value === 'zty' || value === 'axolotl' || value === 'pcl') {
        applyUiLayout(value as UiLayoutMode)
      }
    })
  } catch {
    // 没有 Tauri 事件系统时忽略
  }
}

/**
 * 旧账号迁移完成通知。
 *
 * 后端把 accounts.json 合并进 ms_accounts.json 的动作挪到了后台线程，
 * 完成时广播 accounts-migrated，这里在最早时机注册监听并重载账号列表，
 * 否则账号页可能先读到迁移前的空列表。浏览器调试环境没有事件系统，直接跳过。
 */
function watchAccountsMigrated(loadAccounts: () => Promise<void>) {
  void (async () => {
    try {
      const { listen } = await import('@tauri-apps/api/event')
      await listen<number>('accounts-migrated', () => {
        void loadAccounts()
      })
    } catch {
      // 没有 Tauri 事件系统时忽略
    }
  })()
}

/**
 * 布局事实来源在后端 config.toml, 挂载前先同步一次。
 *
 * 用 localStorage 的缓存值先渲染, 读到后端值再纠正, 可以避免首帧空白,
 * 也不会因为等待 invoke 而拖慢启动。
 */
async function bootstrap() {
  await syncUiLayoutFromBackend().catch(() => null)

  // 首屏之前先定明暗与底色: 选布局页、引导流程和加载屏都靠这两个类
  initAppearance()

  const app = createApp(App)

  const pinia = createPinia()
  app.use(pinia)
  app.use(router)
  app.use(PrimeVue)
  app.use(ToastService)
  app.use(DialogService)
  app.use(ConfirmationService)
  app.directive('sliding-pill', vSlidingPill)
  app.directive('tooltip', tooltipDirective)

  app.mount('#app')

  watchAccountsMigrated(() => useAccountStore().loadAccounts())

  // 三套布局的导航标签与页面标签栏统一使用滑动胶囊
  initSmoothTabs()

  // 通知后端首屏已加载: 若 WebView2 创建失败, 后端看门狗会给出错误提示而不是静默留空窗口
  void (async () => {
    try {
      const { invoke } = await import('@tauri-apps/api/core')
      await invoke('frontend_ready')
    } catch {
      // 浏览器调试环境无 Tauri 后端, 忽略
    }
  })()

  void watchBackendLayout()
}

void bootstrap()
