import { createRouter, createWebHashHistory } from 'vue-router'
import { defineAsyncComponent, defineComponent, h } from 'vue'
import LayoutHost from '@/layouts/LayoutHost.vue'
import { hasChosenUiLayout, uiLayout } from '@/utils/uiLayout'

/**
 * 按当前布局挑选页面组件:
 * - zty: 使用 v3.8.14 的原版页面
 * - axolotl: 使用当前打磨过的页面
 * - pcl: 传入 pclLoader 时使用 PCL 专属页面, 否则回退到 axolotl 页面
 */
function pageFor(
  ztyLoader: () => Promise<{ default: unknown }>,
  axolotlLoader: () => Promise<{ default: unknown }>,
  pclLoader?: () => Promise<{ default: unknown }>
) {
  const ZtyPage = defineAsyncComponent(ztyLoader)
  const AxolotlPage = defineAsyncComponent(axolotlLoader)
  const PclPage = pclLoader ? defineAsyncComponent(pclLoader) : null
  return defineComponent({
    name: 'LayoutPage',
    setup() {
      return () => {
        if (uiLayout.value === 'zty') return h(ZtyPage)
        if (uiLayout.value === 'pcl' && PclPage) return h(PclPage)
        return h(AxolotlPage)
      }
    }
  })
}

const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    {
      path: '/',
      component: LayoutHost,
      children: [
        {
          path: '/',
          name: 'home',
          component: pageFor(
            () => import('@/zty/views/HomeView.vue'),
            () => import('@/views/HomeView.vue'),
            () => import('@/layouts/PclHomeView.vue')
          )
        },
        {
          path: '/versions',
          name: 'versions',
          component: pageFor(
            () => import('@/zty/views/VersionsView.vue'),
            () => import('@/views/VersionsView.vue'),
            () => import('@/layouts/PclDownloadView.vue')
          )
        },
        {
          path: '/library',
          name: 'library',
          component: () => import('@/views/LibraryView.vue')
        },
        {
          path: '/instance/:id',
          name: 'instance',
          component: () => import('@/views/InstanceDetailView.vue')
        },
        {
          path: '/instance/:id/files',
          name: 'instance-files',
          component: () => import('@/views/InstanceFilesView.vue')
        },
        {
          path: '/instance/:id/upgrade',
          name: 'instance-upgrade',
          component: () => import('@/views/InstanceUpgradeView.vue')
        },
        {
          path: '/favorites',
          name: 'favorites',
          component: () => import('@/views/FavoritesView.vue')
        },
        {
          path: '/theme-pack/:packId/:pageId',
          name: 'theme-pack',
          component: () => import('@/views/ThemePackView.vue')
        },
        {
          path: '/help/drop',
          name: 'help-drop',
          component: () => import('@/views/DropHelpView.vue')
        },
        {
          path: '/discover',
          name: 'discover',
          component: () => import('@/views/DiscoverView.vue')
        },
        {
          path: '/project/:id',
          name: 'project',
          component: () => import('@/views/ProjectDetailView.vue')
        },
        {
          path: '/version-manage',
          name: 'version-manage',
          component: pageFor(
            () => import('@/zty/views/VersionsView.vue'),
            () => import('@/views/VersionsView.vue'),
            () => import('@/layouts/PclVersionsView.vue')
          )
        },
        {
          path: '/skins',
          name: 'skins',
          component: pageFor(
            () => import('@/views/SkinsView.vue'),
            () => import('@/views/SkinsView.vue'),
            () => import('@/layouts/PclSkinsView.vue')
          )
        },
        {
          path: '/multiplayer',
          name: 'multiplayer',
          component: pageFor(
            () => import('@/views/MultiplayerView.vue'),
            () => import('@/views/MultiplayerView.vue'),
            () => import('@/layouts/PclServersView.vue')
          )
        },
        {
          path: '/worlds',
          name: 'worlds',
          component: () => import('@/views/WorldsView.vue')
        },
        {
          path: '/lab',
          name: 'lab',
          component: () => import('@/views/LabView.vue')
        },
        {
          path: '/lab/gradient-text',
          name: 'lab-gradient-text',
          component: () => import('@/views/lab/GradientTextView.vue')
        },
        {
          path: '/lab/stronghold',
          name: 'lab-stronghold',
          component: () => import('@/views/lab/StrongholdView.vue')
        },
        {
          path: '/lab/banner-designer',
          name: 'lab-banner-designer',
          component: () => import('@/views/lab/BannerDesignerView.vue')
        },
        {
          path: '/lab/command-generator',
          name: 'lab-command-generator',
          component: () => import('@/views/lab/CommandGeneratorView.vue')
        },
        {
          path: '/lab/recipe-generator',
          name: 'lab-recipe-generator',
          component: () => import('@/views/lab/RecipeGeneratorView.vue')
        },
        {
          path: '/lab/schematic-preview',
          name: 'lab-schematic-preview',
          component: () => import('@/views/lab/SchematicPreviewView.vue')
        },
        {
          path: '/lab/seed-map',
          name: 'lab-seed-map',
          component: () => import('@/views/lab/SeedMapView.vue')
        },
        {
          path: '/lab/mod-translation',
          name: 'lab-mod-translation',
          component: () => import('@/views/lab/ModTranslationView.vue')
        },
        {
          path: '/lab/skin-editor',
          name: 'lab-skin-editor',
          component: () => import('@/views/lab/SkinEditorView.vue')
        },
        {
          path: '/create',
          name: 'create',
          component: () => import('@/views/CreateView.vue')
        },
        {
          path: '/downloads',
          name: 'downloads',
          component: pageFor(
            () => import('@/views/DownloadsView.vue'),
            () => import('@/views/DownloadsView.vue'),
            () => import('@/layouts/PclDownloadsTasksView.vue')
          )
        },
        {
          path: '/accounts',
          name: 'accounts',
          component: pageFor(
            () => import('@/zty/views/AccountsView.vue'),
            () => import('@/views/AccountsView.vue'),
            () => import('@/layouts/PclAccountsView.vue')
          )
        },
        {
          path: '/mods',
          name: 'mods',
          component: pageFor(
            () => import('@/zty/views/ModsView.vue'),
            () => import('@/views/ModsView.vue'),
            () => import('@/layouts/PclModsView.vue')
          )
        },
        {
          path: '/wiki',
          name: 'wiki',
          component: pageFor(
            () => import('@/zty/views/WikiView.vue'),
            () => import('@/views/WikiView.vue'),
            () => import('@/layouts/PclWikiView.vue')
          )
        },
        {
          path: '/radmin',
          name: 'radmin',
          component: () => import('@/views/RadminView.vue')
        },
        {
          path: '/settings',
          name: 'settings',
          component: pageFor(
            () => import('@/zty/views/SettingsView.vue'),
            () => import('@/views/SettingsView.vue'),
            () => import('@/layouts/PclSettingsView.vue')
          )
        },
        {
          path: '/logs',
          name: 'logs',
          component: pageFor(
            () => import('@/zty/views/LogsView.vue'),
            () => import('@/views/LogsView.vue')
          )
        },
        {
          path: '/screenshots',
          name: 'screenshots',
          component: pageFor(
            () => import('@/zty/views/ScreenshotsView.vue'),
            () => import('@/views/ScreenshotsView.vue')
          )
        },
        {
          path: '/help',
          name: 'help',
          component: pageFor(
            () => import('@/zty/views/HelpView.vue'),
            () => import('@/views/HelpView.vue'),
            () => import('@/layouts/PclMoreView.vue')
          )
        },
        {
          path: '/packs',
          name: 'packs',
          component: pageFor(
            () => import('@/zty/views/PacksView.vue'),
            () => import('@/views/PacksView.vue'),
            () => import('@/layouts/PclResourcesView.vue')
          )
        },
        {
          path: '/servers',
          name: 'servers',
          component: pageFor(
            () => import('@/zty/views/ServersView.vue'),
            () => import('@/views/ServersView.vue')
          )
        },
        {
          path: '/echo',
          name: 'echo',
          component: pageFor(
            () => import('@/zty/views/EchoView.vue'),
            () => import('@/views/EchoView.vue')
          )
        },
        {
          path: '/netplay',
          name: 'netplay',
          component: pageFor(
            () => import('@/zty/views/NetplayView.vue'),
            () => import('@/views/NetplayView.vue'),
            () => import('@/layouts/PclServersView.vue')
          )
        },
        {
          path: '/toolbox',
          name: 'toolbox',
          component: () => import('@/views/ToolboxView.vue')
        },
        {
          path: '/blueprint',
          name: 'blueprint',
          component: () => import('@/views/BlueprintView.vue')
        },
        {
          path: '/about',
          name: 'about',
          component: pageFor(
            () => import('@/zty/views/AboutView.vue'),
            () => import('@/views/AboutView.vue')
          )
        },
        {
          path: '/game-launcher',
          name: 'game-launcher',
          component: () => import('@/components/GameLauncher.vue')
        }
      ]
    },
    {
      // 首次启动的「选择界面布局」: 放在主布局之外, 选完立即切到对应外壳
      path: '/choose-layout',
      name: 'choose-layout',
      component: () => import('@/views/ChooseLayoutView.vue'),
      meta: { public: true }
    }
  ]
})

// 布局外壳由 LayoutHost 根据 uiLayout 响应式切换, 换布局时整壳重新挂载。
router.beforeEach((to) => {
  // 首次打开启动器: 先让用户选布局, 选完再进引导 / 首页
  if (to.name === 'choose-layout') {
    return hasChosenUiLayout() ? { path: '/' } : true
  }
  if (!hasChosenUiLayout()) {
    return { name: 'choose-layout' }
  }
  return true
})

export default router
