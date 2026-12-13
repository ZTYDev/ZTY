export const SCHEMATIC_SOURCES = [
  { id: 'reden', requiresLogin: false, sorts: ['default'] },
  { id: 'buildschematics', requiresLogin: false, sorts: ['default', 'name'] },
  { id: 'shimu', requiresLogin: true, sorts: ['new', 'hot', 'featured'] },
] as const

export type SchematicSource = (typeof SCHEMATIC_SOURCES)[number]['id']
export type SchematicBrowseSource = SchematicSource | 'all'
export type SchematicSort = (typeof SCHEMATIC_SOURCES)[number]['sorts'][number]

export function isSchematicSource(value: unknown): value is SchematicSource {
  return SCHEMATIC_SOURCES.some((source) => source.id === value)
}

export interface SchematicProject {
  source: SchematicSource
  id: string
  title: string
  summary: string
  author: string
  cover: string | null
  gameVersions: string[]
  files: { name: string; size: number | null }[]
  filesResolved: boolean
  sourceUrl: string
}

export interface SchematicDetail extends SchematicProject {
  description: string
  descriptionFormat: 'html' | 'markdown' | 'plain'
}

export interface SchematicPage {
  items: SchematicProject[]
  pageCount: number
  total: number
  failedSources: SchematicSource[]
}

/** Admits files to the preview flow; the native parser validates their NBT format. */
export function isSchematicFileName(name: string): boolean {
  return /\.(litematic|schem|schematic|nbt)$/i.test(name)
}
