import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import * as api from '@/api'

export interface GameProcess {
  pid: number
  version: string
  username: string
  start_time: string
  status: 'running' | 'stopped' | 'crashed'
  exit_code?: number
  cpu_usage?: number
  memory_usage?: number
  notes: string[]
}

export interface LaunchHistory {
  id: number
  version: string
  username: string
  start_time: string
  end_time?: string
  exit_code?: number
  crashed: boolean
}

export const useGameStore = defineStore('game', () => {
  const runningGames = ref<GameProcess[]>([])
  const launchHistory = ref<LaunchHistory[]>([])
  const currentGame = ref<GameProcess | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)

  const isGameRunning = computed(() => runningGames.value.length > 0)
  const gameCount = computed(() => runningGames.value.length)

  async function initProcessManager(basePath: string) {
    loading.value = true
    try {
      await api.initProcessManager(basePath)
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      loading.value = false
    }
  }

  async function startGame(config: api.GameStartConfig) {
    loading.value = true
    error.value = null

    try {
      const process = await api.startGame(config)
      runningGames.value.push(process as unknown as GameProcess)
      currentGame.value = process as unknown as GameProcess
      return process
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      throw e
    } finally {
      loading.value = false
    }
  }

  async function stopGame(pid: number, gracefulTimeoutSeconds?: number) {
    try {
      await api.stopProcess(pid, gracefulTimeoutSeconds)
      const index = runningGames.value.findIndex(g => g.pid === pid)
      if (index !== -1) {
        runningGames.value.splice(index, 1)
      }
      if (currentGame.value?.pid === pid) {
        currentGame.value = null
      }
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      throw e
    }
  }

  async function stopAllGames(force: boolean = false) {
    try {
      await api.killAllProcesses(force)
      runningGames.value = []
      currentGame.value = null
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      throw e
    }
  }

  async function refreshRunningGames() {
    try {
      const processes = await api.getRunningProcesses()
      runningGames.value = processes as unknown as GameProcess[]
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    }
  }

  async function loadLaunchHistory(limit: number = 50) {
    loading.value = true
    try {
      const history = await api.getLaunchHistory(limit)
      launchHistory.value = history as unknown as LaunchHistory[]
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      loading.value = false
    }
  }

  async function getProcessResourceStats(pid: number) {
    try {
      return await api.getProcessResourceStats(pid)
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      return null
    }
  }

  async function getCrashReport(pid: number) {
    try {
      return await api.getCrashReport(pid)
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      return null
    }
  }

  async function addProcessNote(pid: number, note: string) {
    try {
      await api.addProcessNote(pid, note)
      const game = runningGames.value.find(g => g.pid === pid)
      if (game) {
        game.notes.push(note)
      }
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      throw e
    }
  }

  function setCurrentGame(game: GameProcess | null) {
    currentGame.value = game
  }

  function clearError() {
    error.value = null
  }

  return {
    runningGames,
    launchHistory,
    currentGame,
    loading,
    error,
    isGameRunning,
    gameCount,
    initProcessManager,
    startGame,
    stopGame,
    stopAllGames,
    refreshRunningGames,
    loadLaunchHistory,
    getProcessResourceStats,
    getCrashReport,
    addProcessNote,
    setCurrentGame,
    clearError
  }
})
