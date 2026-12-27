<template>
  <div class="radmin-view" :class="{ embedded }">
    <header v-if="!embedded" class="view-header">
      <div>
        <h2 class="page-title"><i class="pi pi-wifi"></i>Radmin 联机</h2>
        <p class="subtitle">使用 Radmin LAN（原 Radmin VPN）让不同网络的玩家进入同一个虚拟局域网，再连接房主的 Minecraft 世界。</p>
      </div>
      <button class="btn btn-ghost" :disabled="loading" @click="refresh(true)">
        <i class="pi" :class="loading ? 'pi-spin pi-spinner' : 'pi-refresh'"></i>
        刷新并探测节点
      </button>
    </header>
    <div v-else class="embedded-header">
      <p class="subtitle">使用 Radmin LAN（原 Radmin VPN）让不同网络的玩家进入同一个虚拟局域网，再连接房主的 Minecraft 世界。</p>
      <button class="btn btn-ghost" :disabled="loading" @click="refresh(true)">
        <i class="pi" :class="loading ? 'pi-spin pi-spinner' : 'pi-refresh'"></i>
        刷新并探测节点
      </button>
    </div>

    <div v-if="error" class="error-banner">
      <i class="pi pi-exclamation-triangle"></i>
      <span>{{ error }}</span>
      <button class="icon-button" title="关闭" @click="error = ''"><i class="pi pi-times"></i></button>
    </div>

    <section v-if="!initialized" class="install-card">
      <div class="install-symbol"><i class="pi pi-spin pi-spinner"></i></div>
      <div class="install-content">
        <span class="eyebrow">环境检测</span>
        <h3>正在检测 Radmin LAN</h3>
        <p>正在检查安装信息、控制服务、虚拟网卡和网络状态。</p>
      </div>
    </section>

    <section v-else-if="!status.installed" class="install-card">
      <div class="install-symbol"><i class="pi pi-download"></i></div>
      <div class="install-content">
        <span class="eyebrow">尚未安装</span>
        <h3>先安装 Radmin LAN</h3>
        <p>ZTY 不会捆绑或静默安装第三方程序。请前往 Radmin 官网下载 Radmin LAN（原 Radmin VPN）Windows 版，安装完成后重新检测。安装过程中若提示安装虚拟网卡，请允许。</p>
        <div class="install-actions">
          <button class="btn btn-primary" @click="openDownload"><i class="pi pi-external-link"></i>打开官方下载页</button>
          <button class="btn btn-secondary" :disabled="loading" @click="refresh(false)"><i class="pi pi-refresh"></i>我已安装，重新检测</button>
        </div>
      </div>
    </section>

    <template v-else>
      <section class="status-card" :class="{ ready }">
        <div class="status-main">
          <div class="status-icon"><i :class="ready ? 'pi pi-check-circle' : 'pi pi-wifi'"></i></div>
          <div class="status-copy">
            <div class="status-title-row">
              <h3>{{ ready ? '虚拟局域网已就绪' : '还需要完成一些设置' }}</h3>
              <span v-if="status.version" class="version-tag">Radmin LAN {{ status.version }}</span>
            </div>
            <p>{{ status.message }}</p>
          </div>
        </div>
        <div class="status-actions">
          <button class="btn btn-primary" :disabled="launching" @click="launch">
            <i class="pi" :class="launching ? 'pi-spin pi-spinner' : 'pi-external-link'"></i>
            打开 Radmin LAN
          </button>
          <button v-if="!status.running" class="btn btn-ghost" @click="refresh(false)">重新检测</button>
        </div>
      </section>

      <div class="diagnostic-grid">
        <div class="metric-card">
          <span class="metric-label"><i class="pi pi-desktop"></i>管理程序</span>
          <strong>{{ status.running ? '已打开' : '未打开' }}</strong>
          <small>{{ status.running ? 'Radmin LAN 正在运行' : '可点击上方按钮打开' }}</small>
          <span class="metric-dot" :class="status.running ? 'on' : 'off'"></span>
        </div>
        <div class="metric-card">
          <span class="metric-label"><i class="pi pi-cog"></i>控制服务</span>
          <strong>{{ status.service_running ? '运行中' : '未运行' }}</strong>
          <small>RvControlSvc</small>
          <span class="metric-dot" :class="status.service_running ? 'on' : 'off'"></span>
        </div>
        <div class="metric-card">
          <span class="metric-label"><i class="pi pi-id-card"></i>虚拟网卡</span>
          <strong>{{ adapterLabel }}</strong>
          <small>{{ status.adapter_name || '未检测到 Radmin 网卡' }}</small>
          <span class="metric-dot" :class="status.adapter_up ? 'on' : status.adapter_present ? 'warn' : 'off'"></span>
        </div>
        <div class="metric-card">
          <span class="metric-label"><i class="pi pi-users"></i>节点状态</span>
          <strong>{{ status.nodes.length ? `${onlineNodes} / ${status.nodes.length}` : '暂未发现' }}</strong>
          <small>{{ status.nodes.length ? '在线节点 / 已发现节点' : '点击“刷新并探测节点”' }}</small>
          <span class="metric-dot" :class="onlineNodes ? 'on' : 'off'"></span>
        </div>
      </div>

      <div class="workspace-grid">
        <section class="panel invite-panel">
          <div class="panel-heading">
            <div>
              <span class="eyebrow">房间信息</span>
              <h3>邀请同一网络的玩家</h3>
            </div>
            <button class="btn btn-ghost sm" :disabled="!address" @click="copyInvite">
              <i :class="copied === 'invite' ? 'pi pi-check' : 'pi pi-copy'"></i>
              {{ copied === 'invite' ? '已复制' : '复制邀请' }}
            </button>
          </div>

          <div class="field-grid">
            <label class="field">
              <span>网络名称</span>
              <input v-model="networkName" maxlength="64" placeholder="先在 Radmin 中创建或加入网络" />
              <small v-if="status.network_name">已从 Radmin 自动识别当前网络，可手动修改邀请文案。</small>
              <small v-else>未检测到当前网络；请先在 Radmin 中创建或加入网络，再加入后会重新刷新。</small>
            </label>
            <label class="field">
              <span>网络密码</span>
              <span class="password-input">
                <input v-model="networkPassword" :type="showPassword ? 'text' : 'password'" maxlength="64" placeholder="在 Radmin 主界面查看" autocomplete="off" />
                <button type="button" class="password-toggle" :title="showPassword ? '隐藏密码' : '显示密码'" @click="showPassword = !showPassword">
                  <i :class="showPassword ? 'pi pi-eye-slash' : 'pi pi-eye'"></i>
                </button>
              </span>
              <small>Radmin 不会向外部程序提供密码。请从 Radmin 主界面查看并输入，仅保留在当前页面，不会保存或上传。</small>
            </label>
          </div>

          <div class="address-box">
            <div class="address-heading">
              <span>房主的 Minecraft 连接地址</span>
              <span class="address-source">使用房主的 Radmin 虚拟 IP</span>
            </div>
            <div class="address-row">
              <code :class="{ placeholder: !address }">{{ address || '等待获取虚拟 IP' }}</code>
              <button class="btn btn-secondary sm" :disabled="!address" @click="copy(address, 'address')">
                <i :class="copied === 'address' ? 'pi pi-check' : 'pi pi-copy'"></i>
                {{ copied === 'address' ? '已复制' : '复制地址' }}
              </button>
            </div>
            <div class="port-row">
              <label>
                <span>MC 端口</span>
                <input v-model.number="port" type="number" min="1" max="65535" />
              </label>
              <button class="btn btn-secondary" :disabled="checking || !address" @click="checkAddress">
                <i class="pi" :class="checking ? 'pi-spin pi-spinner' : 'pi-search'"></i>
                检测游戏端口
              </button>
            </div>
            <p v-if="addressCheck" class="check-result" :class="addressCheck.reachable ? 'success' : 'warning'">
              <i :class="addressCheck.reachable ? 'pi pi-check-circle' : 'pi pi-info-circle'"></i>
              {{ addressCheck.message }}
            </p>
            <p v-else class="field-help">这里的端口是房主已开放的局域网端口或专用服务器端口，不是 Radmin 虚拟网卡的固定端口。</p>
          </div>

          <div v-if="status.nodes.length" class="node-list">
            <div class="node-heading"><span>虚拟网络节点</span><small>Radmin 日志与网卡探测结果</small></div>
            <div v-for="(node, index) in status.nodes" :key="node.id || node.ip || index" class="node-row">
              <span class="node-ip">
                <i class="pi pi-desktop"></i>
                <span>{{ node.name || node.ip || '未知节点' }}</span>
                <small v-if="node.id">#{{ node.id }}</small>
                <small v-else-if="node.ip && node.name">{{ node.ip }}</small>
              </span>
              <span class="node-state" :class="node.online ? 'online' : 'unknown'">
                <i :class="node.online ? 'pi pi-check-circle' : 'pi pi-question-circle'"></i>
                {{ node.online
                  ? (node.source === 'log' ? 'Radmin 已连接' : 'Ping 有响应')
                  : (node.source === 'log' ? 'Radmin 已断开' : '无响应 / 可能禁 ping') }}
              </span>
              <button v-if="node.ip" class="text-button" :disabled="!port" @click="copy(`${node.ip}:${port}`, node.ip)">
                <i :class="copied === node.ip ? 'pi pi-check' : 'pi pi-copy'"></i>
                复制此 IP 的 MC 地址
              </button>
              <span v-else class="node-no-ip">日志不包含此节点 IP</span>
            </div>
          </div>
        </section>

        <aside class="panel guide-panel">
          <div class="panel-heading">
            <div>
              <span class="eyebrow">第一次使用</span>
              <h3>按顺序完成联机</h3>
            </div>
          </div>
          <ol class="guide-steps">
            <li>
              <span class="step-number">1</span>
              <div><strong>双方安装并打开 Radmin</strong><p>房主和玩家都需要安装 Radmin VPN，并允许虚拟网卡驱动。</p></div>
            </li>
            <li>
              <span class="step-number">2</span>
              <div><strong>房主创建网络，玩家加入</strong><p>在 Radmin 中点击“创建网络”，填写名称和密码；玩家选择“加入网络”，输入相同信息。</p></div>
            </li>
            <li>
              <span class="step-number">3</span>
              <div><strong>房主开放 Minecraft 世界</strong><p>进入存档后选择“对局域网开放”，记下游戏聊天栏显示的端口。专用服务器则使用 server.properties 中的端口。</p></div>
            </li>
            <li>
              <span class="step-number">4</span>
              <div><strong>玩家连接房主的虚拟 IP</strong><p>把上方生成的地址发给玩家。玩家在 Minecraft 的“多人游戏 → 直接连接”中输入 <code>房主虚拟IP:端口</code>。</p></div>
            </li>
            <li>
              <span class="step-number">5</span>
              <div><strong>连不上时先检测端口</strong><p>使用“检测游戏端口”。若失败，检查双方是否在同一网络、端口是否填错，以及 Windows 防火墙是否允许 Java 和 Minecraft。</p></div>
            </li>
          </ol>
          <div class="guide-note">
            <i class="pi pi-shield"></i>
            <p>Ping 无响应不代表节点离线；Minecraft 能建立 TCP 连接才是更直接的判断。不同游戏版本、模组和整合包仍需保持一致。</p>
          </div>
        </aside>
      </div>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { useRadmin } from '@/composables/useRadmin'

defineProps<{ embedded?: boolean }>()

const {
  status,
  loading,
  initialized,
  launching,
  checking,
  error,
  networkName,
  networkPassword,
  showPassword,
  port,
  addressCheck,
  copied,
  virtualIp,
  address,
  ready,
  onlineNodes,
  refresh,
  launch,
  openDownload,
  checkAddress,
  copy,
  copyInvite,
} = useRadmin()

const adapterLabel = computed(() => {
  if (!status.value.adapter_present) return '未检测到'
  if (!status.value.adapter_up) return '已禁用'
  return virtualIp.value || '已连接 / 无 IP'
})
</script>

<style scoped>
.radmin-view { display: flex; flex-direction: column; gap: 16px; min-width: 0; padding-bottom: 24px; }
.radmin-view.embedded { padding-bottom: 0; }
.view-header, .embedded-header { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; }
.embedded-header .subtitle { margin-top: 0; }
.embedded-header .btn { flex-shrink: 0; }
.page-title { display: flex; align-items: center; gap: 9px; margin: 0; color: var(--text-primary); font-size: 23px; font-weight: 650; }
.page-title i { color: var(--primary); font-size: 21px; }
.subtitle { margin: 6px 0 0; color: var(--text-secondary); font-size: 13px; line-height: 1.65; }
.btn { display: inline-flex; align-items: center; justify-content: center; gap: 7px; min-height: 36px; padding: 7px 14px; border: 1px solid transparent; border-radius: var(--ctl-radius); font: inherit; font-size: 13px; cursor: pointer; transition: background .16s ease, border-color .16s ease, transform .16s ease; }
.btn:disabled { opacity: .55; cursor: not-allowed; }
.btn:not(:disabled):active { transform: translateY(1px); }
.btn-primary { background: var(--primary); color: var(--on-primary, #fff); }
.btn-secondary { border-color: var(--border); background: var(--bg-secondary); color: var(--text-primary); }
.btn-ghost { border-color: var(--border); background: transparent; color: var(--text-secondary); }
.btn.sm { min-height: 30px; padding: 5px 10px; font-size: 12px; }
.error-banner { display: flex; align-items: center; gap: 9px; padding: 11px 13px; border: 1px solid color-mix(in srgb, var(--danger) 35%, transparent); border-radius: var(--ctl-radius); background: color-mix(in srgb, var(--danger) 8%, transparent); color: var(--danger-ink); font-size: 13px; }
.error-banner span { flex: 1; }
.icon-button { border: 0; background: transparent; color: inherit; cursor: pointer; }
.install-card { display: flex; align-items: center; gap: 22px; padding: 30px; border: 1px solid var(--border); border-radius: var(--card-radius); background: var(--bg-primary); }
.install-symbol { display: grid; place-items: center; flex: 0 0 72px; height: 72px; border-radius: 20px; background: var(--accent-soft); color: var(--primary); font-size: 30px; }
.install-content { max-width: 720px; }
.install-content h3 { margin: 4px 0 8px; font-size: 21px; }
.install-content p { margin: 0; color: var(--text-secondary); font-size: 13px; line-height: 1.8; }
.install-actions { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 18px; }
.eyebrow { color: var(--text-muted); font-size: 11px; font-weight: 650; letter-spacing: .08em; text-transform: uppercase; }
.status-card { display: flex; align-items: center; justify-content: space-between; gap: 18px; padding: 18px 20px; border: 1px solid color-mix(in srgb, var(--warning) 35%, var(--border)); border-radius: var(--card-radius); background: color-mix(in srgb, var(--warning) 7%, var(--bg-primary)); }
.status-card.ready { border-color: color-mix(in srgb, var(--success) 35%, var(--border)); background: color-mix(in srgb, var(--success) 7%, var(--bg-primary)); }
.status-main { display: flex; align-items: center; gap: 14px; min-width: 0; }
.status-icon { display: grid; place-items: center; flex: 0 0 44px; height: 44px; border-radius: 13px; background: color-mix(in srgb, var(--warning) 14%, transparent); color: var(--warning-ink); font-size: 21px; }
.ready .status-icon { background: color-mix(in srgb, var(--success) 14%, transparent); color: var(--success-ink); }
.status-title-row { display: flex; align-items: center; flex-wrap: wrap; gap: 9px; }
.status-copy h3 { margin: 0; font-size: 16px; }
.status-copy p { margin: 5px 0 0; color: var(--text-secondary); font-size: 12px; line-height: 1.6; }
.version-tag { padding: 2px 7px; border: 1px solid var(--border); border-radius: 5px; color: var(--text-muted); font-size: 11px; }
.status-actions { display: flex; flex-shrink: 0; gap: 8px; }
.diagnostic-grid { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; }
.metric-card { position: relative; display: flex; flex-direction: column; gap: 5px; padding: 15px 16px; border: 1px solid var(--border); border-radius: var(--card-radius); background: var(--bg-primary); }
.metric-label { display: flex; align-items: center; gap: 6px; color: var(--text-muted); font-size: 11px; }
.metric-card strong { overflow: hidden; color: var(--text-primary); font-family: var(--font-mono); font-size: 15px; text-overflow: ellipsis; white-space: nowrap; }
.metric-card small { overflow: hidden; color: var(--text-muted); font-size: 11px; text-overflow: ellipsis; white-space: nowrap; }
.metric-dot { position: absolute; top: 17px; right: 15px; width: 7px; height: 7px; border-radius: 50%; background: var(--text-muted); }
.metric-dot.on { background: var(--success); box-shadow: 0 0 0 3px color-mix(in srgb, var(--success) 13%, transparent); }
.metric-dot.warn { background: var(--warning); }
.metric-dot.off { background: color-mix(in srgb, var(--text-muted) 45%, transparent); }
.workspace-grid { display: grid; grid-template-columns: minmax(0, 1.25fr) minmax(330px, .75fr); gap: 14px; align-items: start; }
.panel { padding: 19px; border: 1px solid var(--border); border-radius: var(--card-radius); background: var(--bg-primary); }
.panel-heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; margin-bottom: 17px; }
.panel-heading h3 { margin: 4px 0 0; font-size: 16px; }
.field-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 13px; }
.field { display: flex; flex-direction: column; gap: 6px; min-width: 0; }
.field > span:first-child, .port-row label > span { color: var(--text-secondary); font-size: 12px; font-weight: 550; }
.field input, .port-row input { width: 100%; height: 37px; padding: 0 11px; border: 1px solid var(--border); border-radius: var(--ctl-radius); outline: none; background: var(--bg-secondary); color: var(--text-primary); font: inherit; font-size: 13px; }
.field input:focus, .port-row input:focus { border-color: var(--primary); box-shadow: 0 0 0 3px var(--accent-soft); }
.field small { color: var(--text-muted); font-size: 11px; line-height: 1.55; }
.password-input { position: relative; display: block; }
.password-input input { padding-right: 38px; }
.password-toggle { position: absolute; top: 1px; right: 1px; display: grid; place-items: center; width: 35px; height: 35px; border: 0; background: transparent; color: var(--text-muted); cursor: pointer; }
.address-box { margin-top: 17px; padding: 15px; border: 1px solid var(--border); border-radius: calc(var(--ctl-radius) + 2px); background: var(--bg-secondary); }
.address-heading { display: flex; justify-content: space-between; gap: 10px; color: var(--text-primary); font-size: 12px; font-weight: 600; }
.address-source { color: var(--text-muted); font-size: 11px; font-weight: 400; }
.address-row { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-top: 10px; }
.address-row code { overflow: hidden; color: var(--text-primary); font-family: var(--font-mono); font-size: clamp(18px, 2.1vw, 25px); font-weight: 650; text-overflow: ellipsis; white-space: nowrap; }
.address-row code.placeholder { color: var(--text-muted); font-size: 15px; font-weight: 400; }
.port-row { display: flex; align-items: flex-end; gap: 10px; margin-top: 13px; padding-top: 13px; border-top: 1px solid var(--border); }
.port-row label { display: flex; align-items: center; gap: 9px; }
.port-row input { width: 110px; height: 34px; }
.port-row .btn { margin-left: auto; }
.field-help { margin: 10px 0 0; color: var(--text-muted); font-size: 11px; line-height: 1.6; }
.check-result { display: flex; align-items: flex-start; gap: 7px; margin: 11px 0 0; font-size: 12px; line-height: 1.6; }
.check-result.success { color: var(--success-ink); }
.check-result.warning { color: var(--warning-ink); }
.node-list { margin-top: 16px; }
.node-heading { display: flex; justify-content: space-between; margin-bottom: 7px; color: var(--text-secondary); font-size: 12px; font-weight: 600; }
.node-heading small { color: var(--text-muted); font-weight: 400; }
.node-row { display: grid; grid-template-columns: minmax(120px, 1fr) minmax(150px, auto) auto; align-items: center; gap: 10px; padding: 9px 0; border-top: 1px solid var(--border); font-size: 12px; }
.node-ip { display: flex; align-items: center; gap: 7px; min-width: 0; font-family: var(--font-mono); }
.node-ip span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.node-ip small { color: var(--text-muted); font-size: 10px; }
.node-no-ip { color: var(--text-muted); font-size: 11px; }
.node-state { display: inline-flex; align-items: center; gap: 5px; }
.node-state.online { color: var(--success-ink); }
.node-state.unknown { color: var(--text-muted); }
.text-button { padding: 3px 0; border: 0; background: transparent; color: var(--primary); font: inherit; font-size: 11px; cursor: pointer; }
.guide-steps { display: flex; flex-direction: column; gap: 16px; margin: 0; padding: 0; list-style: none; }
.guide-steps li { display: flex; gap: 11px; }
.step-number { display: grid; place-items: center; flex: 0 0 25px; height: 25px; border-radius: 8px; background: var(--accent-soft); color: var(--primary); font-size: 12px; font-weight: 700; }
.guide-steps strong { font-size: 13px; font-weight: 600; }
.guide-steps p { margin: 4px 0 0; color: var(--text-secondary); font-size: 12px; line-height: 1.7; }
.guide-steps code { padding: 1px 4px; border-radius: 4px; background: var(--bg-secondary); font-family: var(--font-mono); font-size: 11px; }
.guide-note { display: flex; gap: 9px; margin-top: 18px; padding: 12px; border-radius: var(--ctl-radius); background: var(--bg-secondary); color: var(--text-muted); }
.guide-note i { margin-top: 2px; color: var(--primary); }
.guide-note p { margin: 0; font-size: 11px; line-height: 1.7; }
@media (max-width: 1100px) { .diagnostic-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); } .workspace-grid { grid-template-columns: 1fr; } }
@media (max-width: 720px) { .view-header, .embedded-header, .status-card, .address-heading { flex-direction: column; } .field-grid, .diagnostic-grid { grid-template-columns: 1fr; } .node-row { grid-template-columns: 1fr; } .port-row { flex-wrap: wrap; } .address-row { align-items: flex-start; flex-direction: column; } }
</style>
