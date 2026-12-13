/**
 * 物理内存总量探测。
 *
 * 后端 sysinfo 只能拿到「当前可用内存」而不是「已安装容量」, 而 PCL 的
 * 「自动分配内存」需要后者来算比例, 所以由前端用浏览器 API 探测后回传给后端。
 *
 * 探测顺序:
 * 1. `performance.memory.jsHeapSizeLimit`（Chromium 系, Tauri WebView2 走这条）
 *    —— 它是 JS 堆上限, 通常是物理内存的 1/4 ~ 1/2, 需要反推;
 * 2. `navigator.deviceMemory`: 粗粒度（0.25/0.5/1/2/4/8）, 只能作为下限;
 * 3. 兜底 8192MB。
 *
 * 结果会缓存到 localStorage, 避免每次启动都重新算。
 */

const STORAGE_KEY = 'zty-physical-memory-mb'
const FALLBACK_MB = 8192
const MIN_MB = 2048
const MAX_MB = 32768

/** 把任意数值按 512MB 向下取整并夹到合法区间 */
function snap(mb: number): number {
  const snapped = Math.floor(mb / 512) * 512
  return Math.min(MAX_MB, Math.max(MIN_MB, snapped))
}

function probe(): number | null {
  if (typeof performance === 'undefined') return null

  // Chromium: jsHeapSizeLimit 约为物理内存的 1/4(64 位) 或 1/2(32 位)。
  // 这里取 4 倍是保守估计, 宁可少分配也不要超过真实容量。
  const memory = (performance as unknown as { memory?: { jsHeapSizeLimit?: number } }).memory
  const heapLimit = memory?.jsHeapSizeLimit
  if (typeof heapLimit === 'number' && heapLimit > 0) {
    const estimated = (heapLimit / 1024 / 1024) * 4
    if (estimated >= MIN_MB) return snap(estimated)
  }

  // 粗粒度兜底: deviceMemory 上限就是 8
  const deviceMemory = (navigator as unknown as { deviceMemory?: number }).deviceMemory
  if (typeof deviceMemory === 'number' && deviceMemory > 0) {
    return snap(deviceMemory * 1024)
  }

  return null
}

/** 读取物理内存总量（MB）。多次调用会命中缓存。 */
export function physicalMemoryMb(): number {
  try {
    const cached = Number(localStorage.getItem(STORAGE_KEY))
    if (Number.isFinite(cached) && cached >= MIN_MB) return cached
  } catch {
    // 忽略隐私模式存储失败
  }

  const detected = probe() ?? FALLBACK_MB
  try {
    localStorage.setItem(STORAGE_KEY, String(detected))
  } catch {
    // 忽略
  }
  return detected
}

/** 清掉缓存, 下次重新探测（换机器 / 改硬件后用得上） */
export function resetPhysicalMemoryCache() {
  try {
    localStorage.removeItem(STORAGE_KEY)
  } catch {
    // 忽略
  }
}
