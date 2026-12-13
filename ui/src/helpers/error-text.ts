export function errorMessage(error: unknown): string | null {
  try {
    if (error && typeof error === 'object' && 'message' in error) {
      const message = (error as { message?: unknown }).message
      if (typeof message === 'string') return message
    }
  } catch {
    // 无法读取时视为没有 message
  }
  return null
}

export function errorText(error: unknown, unknownError = '未知错误'): string {
  const message = errorMessage(error)
  if (message !== null) return message
  if (error === null || error === undefined) return unknownError
  try {
    if (typeof error === 'object') {
      const details = JSON.stringify(error)
      return typeof details === 'string' ? details : unknownError
    }
    return String(error)
  } catch {
    return unknownError
  }
}
