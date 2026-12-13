import { invoke } from '@tauri-apps/api/core'
import { createSafeListener } from './index'

/** 映射隧道 */
export interface FrpTunnel {
  id: string
  name: string
  /** custom | openfrp */
  mode: string
  server_addr: string
  server_port: number
  token: string
  local_ip: string
  local_port: number
  remote_port: number
  /** tcp | udp */
  protocol: string
  use_tls: boolean
  compression: boolean
  openfrp_proxy_id: string
}

export interface FrpConfig {
  openfrp_token: string
  tunnels: FrpTunnel[]
}

export interface TunnelStatus {
  id: string
  running: boolean
}

export interface FrpLogPayload {
  tunnel_id: string
  line: string
}

export interface OpenFrpUser {
  username: string
  email: string
  used: number
  traffic: number
}

export interface OpenFrpProxy {
  id: string
  name: string
  proxy_type: string
  local_port: number
  remote_port: number
  node: string
}

export async function frpGetConfig(): Promise<FrpConfig> {
  return await invoke('frp_get_config')
}

export async function frpSaveConfig(config: FrpConfig): Promise<void> {
  await invoke('frp_save_config', { config })
}

export async function frpEnsureClient(kind: 'official' | 'openfrp'): Promise<string> {
  return await invoke('frp_ensure_client', { kind })
}

export async function frpStartTunnel(tunnelId: string): Promise<void> {
  await invoke('frp_start_tunnel', { tunnelId })
}

export async function frpStopTunnel(tunnelId: string): Promise<boolean> {
  return await invoke('frp_stop_tunnel', { tunnelId })
}

export async function frpGetStatus(): Promise<TunnelStatus[]> {
  return await invoke('frp_get_status')
}

export async function frpGetLogs(tunnelId: string): Promise<string[]> {
  return await invoke('frp_get_logs', { tunnelId })
}

export async function frpOpenDir(tunnelId?: string): Promise<void> {
  await invoke('frp_open_dir', { tunnelId: tunnelId ?? null })
}

export async function openfrpVerifyToken(token: string): Promise<OpenFrpUser> {
  return await invoke('openfrp_verify_token', { token })
}

export async function openfrpListProxies(token: string): Promise<OpenFrpProxy[]> {
  return await invoke('openfrp_list_proxies', { token })
}

export function listenToFrpLog(cb: (payload: FrpLogPayload) => void): () => void {
  return createSafeListener<FrpLogPayload>('frp_tunnel_log', cb, 'frp_tunnel_log: 浏览器模式不可用')
}

// ==================== FRP 联机 ====================

export interface FrpNetplayInfo {
  active: boolean
  role: '' | 'host' | 'guest'
  room: string
  key: string
  local_port: number
  server_addr: string
  server_port: number
}

export interface FrpNetplayLogPayload {
  line: string
}

export interface FrpDefaultServer {
  addr: string
  port: number
}

export async function netplayFrpDefaultServer(): Promise<FrpDefaultServer> {
  return await invoke('netplay_frp_default_server')
}

export async function netplayFrpStartHost(
  room: string,
  port: number,
  key: string,
  serverAddr: string,
  serverPort: number
): Promise<FrpNetplayInfo> {
  return await invoke('netplay_frp_start_host', { room, port, key, serverAddr, serverPort })
}

export async function netplayFrpStartGuest(
  room: string,
  localPort: number,
  key: string,
  serverAddr: string,
  serverPort: number
): Promise<FrpNetplayInfo> {
  return await invoke('netplay_frp_start_guest', { room, localPort, key, serverAddr, serverPort })
}

export async function netplayFrpStatus(): Promise<FrpNetplayInfo> {
  return await invoke('netplay_frp_status')
}

export async function netplayFrpLogs(): Promise<string[]> {
  return await invoke('netplay_frp_logs')
}

export async function netplayFrpStop(): Promise<boolean> {
  return await invoke('netplay_frp_stop')
}

export function listenToNetplayFrpLog(cb: (payload: FrpNetplayLogPayload) => void): () => void {
  return createSafeListener<FrpNetplayLogPayload>('netplay_frp_log', cb, 'netplay_frp_log: 浏览器模式不可用')
}
