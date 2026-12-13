import { computed, ref } from 'vue'
import {
  musicDelete,
  musicEnable,
  musicGetDir,
  musicImport,
  musicIsEnabled,
  musicList,
  musicOpenFolder,
  musicRead,
  type MusicTrack
} from '@/api'

/** 播放模式: 随机 / 单曲循环 / 列表顺序 */
export type MusicPlayMode = 'random' | 'loop' | 'list'

const STORAGE_KEY = 'zty-music-player-config'

interface StoredMusicConfig {
  enabled: boolean
  mode: MusicPlayMode
  volume: number
  /** 启动器启动时是否自动开始播放 */
  autoPlay: boolean
}

function clampVolume(value: number): number {
  if (Number.isNaN(value)) return 0.6
  return Math.min(1, Math.max(0, value))
}

function loadStoredConfig(): StoredMusicConfig {
  const fallback: StoredMusicConfig = { enabled: false, mode: 'list', volume: 0.6, autoPlay: true }
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return fallback
    const data = JSON.parse(raw)
    return {
      enabled: typeof data.enabled === 'boolean' ? data.enabled : false,
      mode:
        data.mode === 'random' || data.mode === 'loop' || data.mode === 'list'
          ? data.mode
          : 'list',
      volume: typeof data.volume === 'number' ? clampVolume(data.volume) : 0.6,
      autoPlay: typeof data.autoPlay === 'boolean' ? data.autoPlay : true
    }
  } catch {
    return fallback
  }
}

function describeError(e: unknown): string {
  if (e instanceof Error) return e.message
  if (typeof e === 'string') return e
  try {
    return JSON.stringify(e)
  } catch {
    return String(e)
  }
}

/**
 * 背景音乐播放器 (全局单例)
 *
 * 音乐来自启动器 ZTY/music 目录, 仅在工具箱开启功能后才创建。
 * 播放器独立于组件生命周期, 切换页面不会停止, 只能手动关闭。
 */
function createMusicPlayer() {
  const stored = loadStoredConfig()

  const enabled = ref(stored.enabled)
  const mode = ref<MusicPlayMode>(stored.mode)
  const volume = ref(stored.volume)
  const autoPlay = ref(stored.autoPlay)

  const tracks = ref<MusicTrack[]>([])
  const currentIndex = ref(-1)
  const playing = ref(false)
  const loading = ref(false)
  const errorMessage = ref('')
  const musicDir = ref('')

  const currentTrack = computed<MusicTrack | null>(
    () => tracks.value[currentIndex.value] ?? null
  )
  const hasTracks = computed(() => tracks.value.length > 0)

  let audio: HTMLAudioElement | null = null
  let objectUrl: string | null = null
  let loadToken = 0

  function persist() {
    try {
      localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({
          enabled: enabled.value,
          mode: mode.value,
          volume: volume.value,
          autoPlay: autoPlay.value
        })
      )
    } catch (e) {
      console.warn('保存背景音乐配置失败:', e)
    }
  }

  function ensureAudio(): HTMLAudioElement {
    if (audio) return audio
    const el = new Audio()
    el.preload = 'auto'
    el.volume = clampVolume(volume.value)
    el.addEventListener('ended', handleEnded)
    el.addEventListener('play', () => {
      playing.value = true
    })
    el.addEventListener('pause', () => {
      playing.value = false
    })
    el.addEventListener('error', () => {
      if (!el.getAttribute('src')) return
      playing.value = false
      errorMessage.value = '音乐播放失败, 文件可能已损坏或被删除'
    })
    audio = el
    return el
  }

  function stopPlayback() {
    loadToken++
    if (audio) {
      audio.pause()
      audio.removeAttribute('src')
      audio.load()
    }
    if (objectUrl) {
      URL.revokeObjectURL(objectUrl)
      objectUrl = null
    }
    playing.value = false
    loading.value = false
  }

  /** 列表变化后同步当前曲目索引; 当前曲目被删除时停止播放 */
  function applyTracks(next: MusicTrack[]) {
    const previousPath = currentTrack.value?.path ?? null
    tracks.value = next

    if (previousPath) {
      const index = next.findIndex((track) => track.path === previousPath)
      if (index >= 0) {
        currentIndex.value = index
      } else {
        currentIndex.value = -1
        stopPlayback()
        errorMessage.value = '当前音乐已被删除, 播放已停止'
      }
      return
    }

    if (currentIndex.value >= next.length) {
      currentIndex.value = -1
    }
  }

  function pickRandomIndex(exclude: number): number {
    const count = tracks.value.length
    if (count <= 1) return 0
    let index = Math.floor(Math.random() * count)
    if (index === exclude) index = (index + 1) % count
    return index
  }

  function handleEnded() {
    if (!tracks.value.length) return
    if (mode.value === 'loop') {
      const el = ensureAudio()
      el.currentTime = 0
      el.play().catch(() => {
        playing.value = false
      })
      return
    }
    void playNext()
  }

  async function playIndex(index: number) {
    const count = tracks.value.length
    if (index < 0 || index >= count) return

    const track = tracks.value[index]
    const token = ++loadToken
    loading.value = true
    errorMessage.value = ''
    currentIndex.value = index

    try {
      const bytes = await musicRead(track.path)
      if (token !== loadToken) return

      // 复制到独立的 ArrayBuffer, 满足 Blob 构造函数的类型要求
      const buffer = new ArrayBuffer(bytes.byteLength)
      new Uint8Array(buffer).set(bytes)
      const blob = new Blob([buffer], { type: 'audio/mpeg' })
      const url = URL.createObjectURL(blob)
      const el = ensureAudio()
      el.src = url
      el.volume = clampVolume(volume.value)
      if (objectUrl) URL.revokeObjectURL(objectUrl)
      objectUrl = url

      await el.play()
    } catch (e) {
      if (token !== loadToken) return
      playing.value = false
      // 自动播放策略拦截时静默处理, 等待用户手动点击播放
      if (!(e instanceof DOMException && e.name === 'NotAllowedError')) {
        errorMessage.value = `播放失败: ${describeError(e)}`
      }
    } finally {
      if (token === loadToken) loading.value = false
    }
  }

  async function playNext() {
    const count = tracks.value.length
    if (!count) return
    const current = currentIndex.value
    if (current < 0) {
      await playIndex(0)
      return
    }
    const next =
      mode.value === 'random'
        ? pickRandomIndex(current)
        : (current + 1) % count
    await playIndex(next)
  }

  async function playPrev() {
    const count = tracks.value.length
    if (!count) return
    const current = currentIndex.value
    if (current < 0) {
      await playIndex(0)
      return
    }
    const prev =
      mode.value === 'random'
        ? pickRandomIndex(current)
        : (current - 1 + count) % count
    await playIndex(prev)
  }

  async function togglePlay() {
    if (!enabled.value || !hasTracks.value) return

    if (currentIndex.value < 0 || !objectUrl) {
      await playIndex(0)
      return
    }

    const el = ensureAudio()
    if (el.paused) {
      try {
        await el.play()
      } catch (e) {
        if (!(e instanceof DOMException && e.name === 'NotAllowedError')) {
          errorMessage.value = `播放失败: ${describeError(e)}`
        }
      }
    } else {
      el.pause()
    }
  }

  async function refreshTracks() {
    if (!enabled.value) {
      tracks.value = []
      return
    }
    try {
      applyTracks(await musicList())
      if (!musicDir.value) {
        musicDir.value = await musicGetDir()
      }
    } catch (e) {
      errorMessage.value = describeError(e)
    }
  }

  /** 开启功能: 创建 ZTY/music 目录并开始播放 */
  async function enable() {
    errorMessage.value = ''
    try {
      musicDir.value = await musicEnable()
      enabled.value = true
      persist()
      await refreshTracks()
      if (hasTracks.value) {
        const start =
          mode.value === 'random' ? pickRandomIndex(-1) : 0
        await playIndex(start)
      }
    } catch (e) {
      errorMessage.value = describeError(e)
    }
  }

  /** 手动关闭播放器 (保留 music 文件夹与音乐文件) */
  function close() {
    stopPlayback()
    enabled.value = false
    tracks.value = []
    currentIndex.value = -1
    errorMessage.value = ''
    persist()
  }

  async function importTrack(source: string) {
    errorMessage.value = ''
    try {
      applyTracks(await musicImport(source))
    } catch (e) {
      errorMessage.value = describeError(e)
    }
  }

  async function removeTrack(path: string) {
    try {
      applyTracks(await musicDelete(path))
    } catch (e) {
      errorMessage.value = describeError(e)
    }
  }

  async function openFolder() {
    try {
      musicDir.value = await musicOpenFolder()
    } catch (e) {
      errorMessage.value = describeError(e)
    }
  }

  function setMode(value: MusicPlayMode) {
    mode.value = value
    persist()
  }

  function setVolume(value: number) {
    volume.value = clampVolume(value)
    if (audio) audio.volume = volume.value
    persist()
  }

  /** 设置启动器启动时是否自动播放 */
  function setAutoPlay(value: boolean) {
    autoPlay.value = value
    persist()
  }

  /** 应用启动时恢复上次开启的播放器 */
  async function restore() {
    if (!enabled.value) return
    try {
      if (!(await musicIsEnabled())) {
        enabled.value = false
        persist()
        return
      }
      musicDir.value = await musicGetDir()
      await refreshTracks()
      // 用户关闭了「启动时自动播放」时只恢复列表, 不主动开始播放
      if (hasTracks.value && autoPlay.value) {
        const start = mode.value === 'random' ? pickRandomIndex(-1) : 0
        await playIndex(start)
      }
    } catch (e) {
      console.warn('恢复背景音乐失败:', e)
    }
  }

  return {
    enabled,
    mode,
    volume,
    autoPlay,
    tracks,
    currentIndex,
    playing,
    loading,
    errorMessage,
    musicDir,
    currentTrack,
    hasTracks,
    enable,
    close,
    togglePlay,
    playIndex,
    playNext,
    playPrev,
    refreshTracks,
    importTrack,
    removeTrack,
    openFolder,
    setMode,
    setVolume,
    setAutoPlay,
    restore
  }
}

type MusicPlayer = ReturnType<typeof createMusicPlayer>

let instance: MusicPlayer | null = null

export function useMusicPlayer(): MusicPlayer {
  if (!instance) {
    instance = createMusicPlayer()
  }
  return instance
}
