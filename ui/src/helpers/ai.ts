import { ref } from 'vue'

export type AIProviderDefinition = {
  id: string
  name: string
  models?: Array<{ id: string; name?: string }>
  [key: string]: unknown
}

export type AIState = {
  providerId?: string
  modelId?: string
  [key: string]: unknown
}

const builtinProvider = {
  provider_id: 'zty-builtin',
  enabled: true,
  custom_name: 'ZTY 内置翻译',
  models: [
    {
      id: 'uapis',
      name: '在线翻译（UAPIS）',
      enabled: true,
    },
  ],
}

/** 模组翻译页面需要的 AI 目录与状态，内置一个可直接使用的翻译提供方。 */
export const sharedAIState: any = ref({
  settings: { enabled: true },
  providers: [builtinProvider],
})

export async function getAICatalog(): Promise<any> {
  return [
    {
      id: 'zty-builtin',
      name: 'ZTY 内置翻译',
      models: [{ id: 'uapis', name: '在线翻译（UAPIS）' }],
    },
  ]
}

export async function getAIState(): Promise<any> {
  return sharedAIState.value
}
