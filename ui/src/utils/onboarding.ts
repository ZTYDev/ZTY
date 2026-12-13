import { computed, ref } from 'vue'

// 首次启动引导: 只记录"已完成 / 已跳过"的步骤 id 与整体完成标记
const DONE_KEY = 'zty-onboarding-v1'
const STEPS_KEY = 'zty-onboarding-steps-v1'

function readDone(): boolean {
  if (typeof window === 'undefined') return true
  try {
    return localStorage.getItem(DONE_KEY) === 'done'
  } catch {
    return true
  }
}

function readSteps(): string[] {
  if (typeof window === 'undefined') return []
  try {
    const raw = localStorage.getItem(STEPS_KEY)
    const parsed = raw ? JSON.parse(raw) : []
    return Array.isArray(parsed) ? parsed.filter((item) => typeof item === 'string') : []
  } catch {
    return []
  }
}

const finished = ref(readDone())
const completedSteps = ref<string[]>(readSteps())

export const onboardingFinished = finished
export const onboardingCompletedSteps = completedSteps

export function markOnboardingStepDone(id: string) {
  if (completedSteps.value.includes(id)) return
  completedSteps.value = [...completedSteps.value, id]
  try {
    localStorage.setItem(STEPS_KEY, JSON.stringify(completedSteps.value))
  } catch {
    // 忽略存储失败
  }
}

export function completeOnboarding() {
  finished.value = true
  try {
    localStorage.setItem(DONE_KEY, 'done')
  } catch {
    // 忽略存储失败
  }
}

export function resetOnboarding() {
  finished.value = false
  completedSteps.value = []
  try {
    localStorage.removeItem(DONE_KEY)
    localStorage.removeItem(STEPS_KEY)
  } catch {
    // 忽略存储失败
  }
}

export function useOnboarding() {
  return {
    finished,
    completedSteps,
    shouldShow: computed(() => !finished.value),
    markStepDone: markOnboardingStepDone,
    complete: completeOnboarding,
    reset: resetOnboarding
  }
}
