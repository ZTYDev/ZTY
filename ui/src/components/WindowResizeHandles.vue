<template>
  <div class="window-resize-layer" aria-hidden="true">
    <div
      v-for="handle in handles"
      :key="handle.dir"
      class="window-resize-handle"
      :class="handle.cls"
      @mousedown.prevent="beginResize(handle.dir)"
    ></div>
  </div>
</template>

<script setup lang="ts">
import { getCurrentWindow } from '@tauri-apps/api/window'

type ResizeDirection =
  | 'East'
  | 'North'
  | 'NorthEast'
  | 'NorthWest'
  | 'South'
  | 'SouthEast'
  | 'SouthWest'
  | 'West'

const handles: { dir: ResizeDirection; cls: string }[] = [
  { dir: 'North', cls: 'n' },
  { dir: 'South', cls: 's' },
  { dir: 'East', cls: 'e' },
  { dir: 'West', cls: 'w' },
  { dir: 'NorthWest', cls: 'nw' },
  { dir: 'NorthEast', cls: 'ne' },
  { dir: 'SouthWest', cls: 'sw' },
  { dir: 'SouthEast', cls: 'se' }
]

let resizing = false

async function beginResize(direction: ResizeDirection) {
  if (resizing) return
  try {
    const win = getCurrentWindow()
    if (await win.isMaximized()) return
    resizing = true
    await win.startResizeDragging(direction)
  } catch (e) {
    console.warn('窗口缩放失败:', e)
  } finally {
    resizing = false
  }
}
</script>

<style scoped>
.window-resize-layer {
  position: fixed;
  inset: 0;
  z-index: 950;
  pointer-events: none;
}

.window-resize-handle {
  position: absolute;
  pointer-events: auto;
}

.window-resize-handle.n,
.window-resize-handle.s {
  left: 10px;
  right: 10px;
  height: 5px;
}

.window-resize-handle.n {
  top: 0;
  cursor: ns-resize;
}

.window-resize-handle.s {
  bottom: 0;
  cursor: ns-resize;
}

.window-resize-handle.e,
.window-resize-handle.w {
  top: 10px;
  bottom: 10px;
  width: 5px;
}

.window-resize-handle.e {
  right: 0;
  cursor: ew-resize;
}

.window-resize-handle.w {
  left: 0;
  cursor: ew-resize;
}

.window-resize-handle.nw,
.window-resize-handle.ne,
.window-resize-handle.sw,
.window-resize-handle.se {
  width: 12px;
  height: 12px;
}

.window-resize-handle.nw {
  top: 0;
  left: 0;
  cursor: nwse-resize;
}

.window-resize-handle.se {
  bottom: 0;
  right: 0;
  cursor: nwse-resize;
}

.window-resize-handle.ne {
  top: 0;
  right: 0;
  cursor: nesw-resize;
}

.window-resize-handle.sw {
  bottom: 0;
  left: 0;
  cursor: nesw-resize;
}
</style>
