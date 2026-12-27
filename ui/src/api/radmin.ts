import { invoke } from '@tauri-apps/api/core'

export interface RadminNode {
  id: string | null
  name: string | null
  ip: string | null
  online: boolean
  source: string
}

export interface RadminStatus {
  installed: boolean
  version: string | null
  install_path: string | null
  executable_path: string | null
  running: boolean
  service_running: boolean
  adapter_present: boolean
  adapter_up: boolean
  adapter_name: string | null
  virtual_ip: string | null
  network_name: string | null
  nodes: RadminNode[]
  download_url: string
  message: string
}

export interface MinecraftAddressCheck {
  address: string
  reachable: boolean
  message: string
}

export function radminGetStatus(probeNodes = false): Promise<RadminStatus> {
  return invoke('radmin_get_status', { probeNodes })
}

export function radminLaunch(): Promise<string> {
  return invoke('radmin_launch')
}

export function radminCheckMinecraft(ip: string, port: number): Promise<MinecraftAddressCheck> {
  return invoke('radmin_check_minecraft', { ip, port })
}
