<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'

const router = useRouter()
const hovering = ref(false)

const supported = [
  { icon: '/axolotl-icons/instances/grass-block.webp', title: '整合包', desc: '.mrpack / .zip 格式的整合包，拖入后自动创建实例' },
  { icon: '/axolotl-icons/instances/anvil.png', title: '世界存档', desc: '.zip 存档包，拖入后会导入到所选实例' },
  { icon: '/axolotl-icons/instances/stone.webp', title: '模组文件', desc: '.jar 模组，自动放入当前实例的 mods 目录' },
  { icon: '/axolotl-icons/instances/command-block.png', title: '资源包', desc: '.zip 资源包，拖入后放入 resourcepacks 目录' }
]

function onDragOver() {
  hovering.value = true
}

function onDragLeave() {
  hovering.value = false
}

function onDrop() {
  hovering.value = false
}
</script>

<template>
  <div class="ax-page">
    <button class="ax-back" @click="router.back()">
      <i class="pi pi-arrow-left"></i>
      <span>返回</span>
    </button>

    <header class="ax-page-header">
      <div class="ax-page-heading">
        <h1 class="ax-page-title">拖放导入</h1>
        <p class="ax-page-sub">把文件直接拖到启动器窗口任意位置即可导入</p>
      </div>
    </header>

    <div
      class="drop-zone"
      :class="{ hovering }"
      @dragover.prevent="onDragOver"
      @dragleave.prevent="onDragLeave"
      @drop.prevent="onDrop"
    >
      <i class="pi pi-cloud-upload drop-zone-icon"></i>
      <strong>把文件拖到这里</strong>
      <span>支持整合包、世界、模组与资源包</span>
    </div>

    <div class="ax-grid cols-2">
      <article v-for="item in supported" :key="item.title" class="ax-card drop-item">
        <img :src="item.icon" alt="" class="drop-item-icon" />
        <div class="drop-item-copy">
          <strong>{{ item.title }}</strong>
          <span>{{ item.desc }}</span>
        </div>
      </article>
    </div>
  </div>
</template>

<style scoped>
.ax-back {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  width: fit-content;
  border: none;
  background: transparent;
  color: var(--text-muted);
  font-family: inherit;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}

.ax-back:hover {
  color: var(--text-primary);
}

.drop-zone {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 56px 20px;
  border: 2px dashed var(--surface-5);
  border-radius: var(--panel-radius);
  background: var(--surface-2);
  color: var(--text-muted);
  transition: border-color 0.15s ease, background-color 0.15s ease;
}

.drop-zone.hovering {
  border-color: var(--primary);
  background: var(--accent-soft);
  color: var(--primary);
}

.drop-zone-icon {
  font-size: 36px;
}

.drop-zone strong {
  font-size: 16px;
  color: var(--text-primary);
}

.drop-zone span {
  font-size: 13px;
}

.drop-item {
  display: flex;
  align-items: center;
  gap: 14px;
}

.drop-item-icon {
  width: 44px;
  height: 44px;
  object-fit: contain;
  image-rendering: pixelated;
  flex-shrink: 0;
}

.drop-item-copy {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.drop-item-copy strong {
  font-size: 14px;
  color: var(--text-primary);
}

.drop-item-copy span {
  font-size: 12.5px;
  line-height: 1.5;
  color: var(--text-muted);
}
</style>