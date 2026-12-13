export async function abortable<T>(
  request: Promise<T>,
  signal: AbortSignal | undefined,
  onAbort: (late: Promise<T>) => void,
): Promise<T> {
  if (!signal) return await request
  if (signal.aborted) {
    onAbort(request)
    throw signal.reason
  }
  let stop = () => {}
  const aborted = new Promise<never>((_, reject) => {
    const abort = () => {
      onAbort(request)
      reject(signal.reason)
    }
    signal.addEventListener('abort', abort, { once: true })
    stop = () => signal.removeEventListener('abort', abort)
  })
  try {
    return await Promise.race([request, aborted])
  } finally {
    stop()
  }
}
