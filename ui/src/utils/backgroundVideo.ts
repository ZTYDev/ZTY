// 自定义视频背景 (MP4) 的本地存储.
// 视频体积远大于 localStorage 配额, 因此使用 IndexedDB 保存 Blob,
// 运行时生成 object URL 供背景层播放.

const DB_NAME = 'zty-media'
const DB_VERSION = 1
const STORE_NAME = 'backgrounds'
const VIDEO_KEY = 'background-video'

let currentVideoUrl: string | null = null

function openDatabase(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    if (typeof indexedDB === 'undefined') {
      reject(new Error('当前环境不支持本地视频存储'))
      return
    }
    const request = indexedDB.open(DB_NAME, DB_VERSION)
    request.onupgradeneeded = () => {
      const db = request.result
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        db.createObjectStore(STORE_NAME)
      }
    }
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error || new Error('无法打开本地存储'))
  })
}

async function withStore<T>(
  mode: IDBTransactionMode,
  run: (store: IDBObjectStore) => IDBRequest<T>
): Promise<T> {
  const db = await openDatabase()
  try {
    return await new Promise<T>((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, mode)
      const request = run(tx.objectStore(STORE_NAME))
      request.onsuccess = () => resolve(request.result)
      request.onerror = () => reject(request.error || new Error('本地存储操作失败'))
    })
  } finally {
    db.close()
  }
}

/** 保存视频背景, 覆盖旧文件 */
export async function saveBackgroundVideo(file: Blob): Promise<void> {
  await withStore('readwrite', (store) => store.put(file, VIDEO_KEY))
  revokeBackgroundVideoUrl()
}

export async function getBackgroundVideoBlob(): Promise<Blob | null> {
  try {
    const value = await withStore<Blob | undefined>('readonly', (store) => store.get(VIDEO_KEY))
    return value instanceof Blob ? value : null
  } catch {
    return null
  }
}

/** 获取可直接用于 <video src> 的地址, 同一会话内复用同一个 object URL */
export async function getBackgroundVideoUrl(): Promise<string> {
  if (currentVideoUrl) return currentVideoUrl
  const blob = await getBackgroundVideoBlob()
  if (!blob) return ''
  currentVideoUrl = URL.createObjectURL(blob)
  return currentVideoUrl
}

export function revokeBackgroundVideoUrl() {
  if (currentVideoUrl) {
    URL.revokeObjectURL(currentVideoUrl)
    currentVideoUrl = null
  }
}

export async function hasBackgroundVideo(): Promise<boolean> {
  const blob = await getBackgroundVideoBlob()
  return !!blob
}

export async function clearBackgroundVideo(): Promise<void> {
  try {
    await withStore('readwrite', (store) => store.delete(VIDEO_KEY))
  } catch {
    // 删除失败时仍清理内存中的 URL
  }
  revokeBackgroundVideoUrl()
}
