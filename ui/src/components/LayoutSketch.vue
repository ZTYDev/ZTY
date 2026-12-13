<script setup lang="ts">
import type { UiLayoutMode } from '@/utils/uiLayout'

/**
 * 三种界面布局的矢量示意图。
 *
 * 文字一律用骨架条代替, 颜色全部取自主题变量, 因此外层套 dark / light
 * 类就能预览对应主题; 三张图共用同一个 240×150 的窗口画框。
 */
defineProps<{
  mode: UiLayoutMode
}>()

// 美西螈左侧竖向导航的 5 个滑块位置
const railY = [26, 44, 62, 80]
// ZTY 顶部导航的 6 个横排项
const topNavX = [74, 92, 110, 128, 146, 164]
</script>

<template>
  <svg class="layout-sketch" viewBox="0 0 240 150" fill="none" aria-hidden="true">
    <rect width="240" height="150" rx="10" fill="var(--bg-secondary)" />

    <!-- ===== 美西螈: 顶部标题栏 + 左侧竖向导航 + 右侧边栏 ===== -->
    <template v-if="mode === 'axolotl'">
      <path d="M0 12 a10 10 0 0 1 10 -10 h220 a10 10 0 0 1 10 10 v14 h-240 z" fill="var(--bg-tertiary)" />
      <circle cx="13" cy="14" r="3.5" fill="var(--primary)" />
      <rect x="21" y="12" width="30" height="4" rx="2" fill="var(--border)" />
      <circle cx="198" cy="14" r="2.5" fill="var(--border)" />
      <circle cx="208" cy="14" r="2.5" fill="var(--border)" />
      <circle cx="218" cy="14" r="2.5" fill="var(--border)" />
      <rect x="0" y="26" width="26" height="124" fill="var(--bg-tertiary)" />
      <rect
        v-for="(y, index) in railY"
        :key="y"
        x="8"
        :y="y"
        width="10"
        height="10"
        rx="3"
        :fill="index === 0 ? 'var(--primary)' : 'var(--border)'"
      />
      <rect x="26" y="26" width="156" height="124" rx="8" fill="var(--bg-primary)" />
      <rect x="34" y="34" width="52" height="6" rx="3" fill="var(--border)" />
      <rect x="34" y="46" width="140" height="38" rx="6" fill="var(--bg-tertiary)" />
      <rect x="40" y="52" width="24" height="24" rx="4" fill="var(--border)" />
      <rect x="70" y="54" width="52" height="5" rx="2.5" fill="var(--border)" />
      <rect x="70" y="65" width="34" height="4" rx="2" fill="var(--bg-secondary)" />
      <rect x="136" y="54" width="32" height="16" rx="5" fill="var(--primary)" />
      <rect x="34" y="92" width="67" height="26" rx="6" fill="var(--bg-tertiary)" />
      <rect x="107" y="92" width="67" height="26" rx="6" fill="var(--bg-tertiary)" />
      <rect x="40" y="99" width="30" height="4" rx="2" fill="var(--border)" />
      <rect x="113" y="99" width="36" height="4" rx="2" fill="var(--border)" />
      <rect x="34" y="124" width="140" height="20" rx="6" fill="var(--bg-tertiary)" />
      <rect x="40" y="130" width="44" height="4" rx="2" fill="var(--border)" />
      <rect x="188" y="26" width="52" height="124" fill="var(--bg-tertiary)" />
      <rect x="194" y="32" width="30" height="4" rx="2" fill="var(--border)" />
      <rect x="194" y="42" width="40" height="22" rx="5" fill="var(--bg-primary)" />
      <circle cx="204" cy="53" r="6" fill="var(--border)" />
      <rect x="214" y="49" width="16" height="4" rx="2" fill="var(--border)" />
      <rect x="194" y="70" width="40" height="4" rx="2" fill="var(--border)" />
      <rect x="194" y="78" width="30" height="4" rx="2" fill="var(--border)" />
    </template>

    <!-- ===== ZTY: 顶部水平导航 + 通栏内容 ===== -->
    <template v-else-if="mode === 'zty'">
      <path d="M0 10 a10 10 0 0 1 10 -10 h220 a10 10 0 0 1 10 10 v26 h-240 z" fill="var(--bg-tertiary)" />
      <circle cx="13" cy="13" r="3.5" fill="var(--primary)" />
      <rect x="21" y="11" width="26" height="4" rx="2" fill="var(--border)" />
      <rect x="60" y="8" width="112" height="14" rx="7" fill="var(--bg-primary)" />
      <rect
        v-for="(x, index) in topNavX"
        :key="x"
        :x="x"
        y="13"
        :width="index === 4 ? 12 : 10"
        height="4"
        rx="2"
        :fill="index === 0 ? 'var(--primary)' : 'var(--border)'"
      />
      <circle cx="198" cy="15" r="3" fill="var(--border)" />
      <circle cx="210" cy="15" r="3" fill="var(--border)" />
      <circle cx="222" cy="15" r="3" fill="var(--border)" />
      <rect x="8" y="42" width="224" height="100" rx="8" fill="var(--bg-primary)" />
      <rect x="16" y="50" width="64" height="6" rx="3" fill="var(--border)" />
      <rect x="16" y="62" width="140" height="40" rx="6" fill="var(--bg-tertiary)" />
      <rect x="23" y="69" width="26" height="26" rx="4" fill="var(--border)" />
      <rect x="55" y="72" width="54" height="5" rx="2.5" fill="var(--border)" />
      <rect x="55" y="83" width="34" height="4" rx="2" fill="var(--bg-secondary)" />
      <rect x="122" y="72" width="28" height="15" rx="5" fill="var(--primary)" />
      <rect x="164" y="62" width="62" height="40" rx="6" fill="var(--bg-tertiary)" />
      <circle cx="176" cy="74" r="6" fill="var(--border)" />
      <rect x="188" y="70" width="28" height="4" rx="2" fill="var(--border)" />
      <rect x="188" y="79" width="20" height="4" rx="2" fill="var(--border)" />
      <rect x="16" y="110" width="68" height="26" rx="6" fill="var(--bg-tertiary)" />
      <rect x="90" y="110" width="68" height="26" rx="6" fill="var(--bg-tertiary)" />
      <rect x="164" y="110" width="62" height="26" rx="6" fill="var(--bg-tertiary)" />
      <rect x="23" y="117" width="34" height="4" rx="2" fill="var(--border)" />
      <rect x="97" y="117" width="40" height="4" rx="2" fill="var(--border)" />
      <rect x="171" y="117" width="30" height="4" rx="2" fill="var(--border)" />
    </template>

    <!-- ===== PCL: 极窄标题条 + 顶部横向标签 ===== -->
    <template v-else>
      <path d="M0 10 a10 10 0 0 1 10 -10 h220 a10 10 0 0 1 10 10 v14 h-240 z" fill="var(--bg-tertiary)" />
      <circle cx="12" cy="7" r="2.5" fill="var(--primary)" />
      <rect x="18" y="5" width="26" height="4" rx="2" fill="var(--border)" />
      <circle cx="200" cy="7" r="2" fill="var(--border)" />
      <circle cx="208" cy="7" r="2" fill="var(--border)" />
      <circle cx="216" cy="7" r="2" fill="var(--border)" />

      <!-- 顶部标签: 启动 / 下载 / 联机 / 设置 -->
      <rect x="0" y="24" width="240" height="22" fill="var(--bg-secondary)" />
      <rect x="12" y="30" width="22" height="5" rx="2.5" fill="var(--primary)" />
      <rect x="12" y="42" width="22" height="2" rx="1" fill="var(--primary)" />
      <rect x="42" y="30" width="22" height="5" rx="2.5" fill="var(--border)" />
      <rect x="72" y="30" width="22" height="5" rx="2.5" fill="var(--border)" />
      <rect x="102" y="30" width="22" height="5" rx="2.5" fill="var(--border)" />

      <!-- 内容区 -->
      <rect x="10" y="54" width="220" height="88" rx="3" fill="var(--bg-primary)" />
      <rect x="18" y="62" width="54" height="6" rx="3" fill="var(--border)" />
      <rect x="18" y="74" width="204" height="34" rx="3" fill="var(--bg-tertiary)" />
      <rect x="24" y="81" width="28" height="20" rx="2" fill="var(--border)" />
      <rect x="60" y="84" width="58" height="5" rx="2.5" fill="var(--border)" />
      <rect x="60" y="93" width="36" height="4" rx="2" fill="var(--bg-secondary)" />
      <rect x="168" y="82" width="46" height="16" rx="3" fill="var(--primary)" />
      <rect x="18" y="116" width="98" height="20" rx="3" fill="var(--bg-tertiary)" />
      <rect x="124" y="116" width="98" height="20" rx="3" fill="var(--bg-tertiary)" />
      <rect x="24" y="122" width="42" height="4" rx="2" fill="var(--border)" />
      <rect x="130" y="122" width="48" height="4" rx="2" fill="var(--border)" />
    </template>
  </svg>
</template>

<style scoped>
.layout-sketch {
  display: block;
  width: 100%;
  height: auto;
}
</style>
