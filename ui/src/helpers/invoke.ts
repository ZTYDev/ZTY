import * as tauriCore from '@tauri-apps/api/core'

export type InvokeArgs = tauriCore.InvokeArgs
export type InvokeOptions = tauriCore.InvokeOptions

export function convertFileSrc(filePath: string, protocol?: string): string {
  return tauriCore.convertFileSrc(filePath, protocol)
}

export function isTauri(): boolean {
  return tauriCore.isTauri()
}

export async function invoke<T>(
  cmd: string,
  args?: tauriCore.InvokeArgs,
  options?: tauriCore.InvokeOptions,
): Promise<T> {
  if (options !== undefined) return tauriCore.invoke<T>(cmd, args, options)
  if (args !== undefined) return tauriCore.invoke<T>(cmd, args)
  return tauriCore.invoke<T>(cmd)
}
