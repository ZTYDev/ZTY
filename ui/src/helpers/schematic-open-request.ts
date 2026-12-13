type SchematicOpenListener = (path: string) => void

const listeners = new Set<SchematicOpenListener>()

export function requestSchematicOpen(path: string): boolean {
  for (const listener of listeners) listener(path)
  return listeners.size > 0
}

export function onSchematicOpenRequest(listener: SchematicOpenListener): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}
