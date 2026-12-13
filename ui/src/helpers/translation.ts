import { ref } from 'vue'

export type TranslationSettings = {
  ai_provider_id: string
  ai_model_id: string
  [key: string]: unknown
}

const settings = ref<TranslationSettings>({
  ai_provider_id: 'zty-builtin',
  ai_model_id: 'uapis',
})

export async function getTranslationSettings(): Promise<any> {
  return { ...settings.value }
}
