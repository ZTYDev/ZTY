import { invoke } from '@tauri-apps/api/core'
import { createSafeListener } from './index'

/** 服务器实例 */
export interface ServerInstance {
  id: string
  name: string
  dir: string
  core_type: string
  mc_version: string
  core_file: string
  java_path: string
  memory_mb: number
  jvm_args: string
  port: number
}

export interface CoreVersionInfo {
  description: string
  versions: string[]
}

export interface CreateServerRequest {
  name: string
  dir: string
  core_type: string
  mc_version: string
  build?: string
  port: number
  memory_mb?: number
  java_path?: string
  jvm_args?: string
}

export interface ServerRuntimeInfo {
  id: string
  running: boolean
  pid: number
  started_at: string
}

export interface ServerCoreProgress {
  id: string
  stage: 'preparing' | 'downloading' | 'installing' | 'completed'
  file: string
  percent: number
}

export interface ServerLogPayload {
  id: string
  line: string
}

export interface ServerExitPayload {
  id: string
  code: number
}

export async function serverHostCoreTypes(): Promise<string[]> {
  return await invoke('server_host_core_types')
}

export async function serverHostCoreVersions(core: string): Promise<CoreVersionInfo> {
  return await invoke('server_host_core_versions', { core })
}

export async function serverHostCoreBuilds(core: string, version: string): Promise<string[]> {
  return await invoke('server_host_core_builds', { core, version })
}

export async function serverHostList(): Promise<ServerInstance[]> {
  return await invoke('server_host_list')
}

export async function serverHostCreate(request: CreateServerRequest): Promise<ServerInstance> {
  return await invoke('server_host_create', { request })
}

export async function serverHostUpdate(instance: ServerInstance): Promise<ServerInstance> {
  return await invoke('server_host_update', { instance })
}

export async function serverHostDelete(id: string, deleteFiles: boolean): Promise<void> {
  await invoke('server_host_delete', { id, deleteFiles })
}

export async function serverHostOpenDir(id: string): Promise<void> {
  await invoke('server_host_open_dir', { id })
}

export async function serverHostStart(id: string): Promise<ServerRuntimeInfo> {
  return await invoke('server_host_start', { id })
}

export async function serverHostStop(id: string): Promise<boolean> {
  return await invoke('server_host_stop', { id })
}

export async function serverHostSendCommand(id: string, command: string): Promise<void> {
  await invoke('server_host_send_command', { id, command })
}

export async function serverHostStatus(id: string): Promise<ServerRuntimeInfo> {
  return await invoke('server_host_status', { id })
}

export async function serverHostLogs(id: string): Promise<string[]> {
  return await invoke('server_host_logs', { id })
}

export function listenToServerCoreProgress(cb: (payload: ServerCoreProgress) => void): () => void {
  return createSafeListener<ServerCoreProgress>('server_core_progress', cb, 'server_core_progress: 浏览器模式不可用')
}

export function listenToServerLog(cb: (payload: ServerLogPayload) => void): () => void {
  return createSafeListener<ServerLogPayload>('server_host_log', cb, 'server_host_log: 浏览器模式不可用')
}

export function listenToServerExit(cb: (payload: ServerExitPayload) => void): () => void {
  return createSafeListener<ServerExitPayload>('server_host_exit', cb, 'server_host_exit: 浏览器模式不可用')
}
