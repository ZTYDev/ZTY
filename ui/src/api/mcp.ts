import { invoke } from '@tauri-apps/api/core'

export interface McpStatus {
  running: boolean
  port: number
  allow_lan: boolean
  local_url: string
  lan_url: string
  tool_count: number
}

export interface McpConfig {
  enabled: boolean
  port: number
  allowLan: boolean
  token: string
}

export const MCP_CONFIG_KEY = 'zty-mcp-config'

export const DEFAULT_MCP_CONFIG: McpConfig = {
  enabled: false,
  port: 3927,
  allowLan: false,
  token: ''
}

export function loadMcpConfig(): McpConfig {
  try {
    const raw = localStorage.getItem(MCP_CONFIG_KEY)
    if (!raw) return { ...DEFAULT_MCP_CONFIG }
    const data = JSON.parse(raw)
    return {
      enabled: Boolean(data.enabled),
      port: Number(data.port) || DEFAULT_MCP_CONFIG.port,
      allowLan: Boolean(data.allowLan),
      token: typeof data.token === 'string' ? data.token : ''
    }
  } catch {
    return { ...DEFAULT_MCP_CONFIG }
  }
}

export function saveMcpConfig(config: McpConfig) {
  try {
    localStorage.setItem(MCP_CONFIG_KEY, JSON.stringify(config))
  } catch (e) {
    console.warn('保存 MCP 配置失败:', e)
  }
}

export async function mcpStart(port: number, allowLan: boolean, token: string): Promise<McpStatus> {
  return await invoke('mcp_start', { port, allowLan, token })
}

export async function mcpStop(): Promise<McpStatus> {
  return await invoke('mcp_stop')
}

export async function mcpGetStatus(): Promise<McpStatus> {
  return await invoke('mcp_get_status')
}

/** 启动时根据保存的配置自动启动 MCP 服务器 */
export async function autoStartMcpServer() {
  const config = loadMcpConfig()
  if (!config.enabled) return
  try {
    await mcpStart(config.port, config.allowLan, config.token)
    console.info('[MCP] 已按保存的配置自动启动')
  } catch (e) {
    console.warn('[MCP] 自动启动失败:', e)
  }
}
