export type GameInstance = {
  id: string
  name: string
  path: string
  icon?: string
  icon_path?: string
  game_version: string
  loader: string
  loader_version?: string
  last_played?: string
  install_stage?: string
  [key: string]: unknown
}

export type SchematicSource = {
  type: string
  [key: string]: unknown
}
