use std::io::Write;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::{LinkMode, LinkPhase, LinkRole, LinkSession, NetplayState};

pub const EASYTIER_HOST_IP: &str = "10.144.144.1";
pub const EASYTIER_GAME_PORT: u16 = 25655;

const PUBLIC_NODES: [&str; 4] = [
    "wss://et.chinokou.cn",
    "tcp://easytier.weiai.org.cn:11010",
    "tcp://et-cn-02.kivotos.online:11010",
    "tcp://183.230.36.171:11010",
];

const FALLBACK_ZIP: &str = "https://github.com/EasyTier/EasyTier/releases/download/v2.6.4/easytier-windows-x86_64-v2.6.4.zip";
const MIRRORS: [&str; 2] = ["https://gh-proxy.com/", "https://ghfast.top/"];

fn et_dir() -> PathBuf {
    crate::utils::get_app_base_dir().join("easytier")
}

#[cfg(windows)]
fn is_elevated() -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    std::process::Command::new("fsutil")
        .args(["dirty", "query", &drive])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn is_elevated() -> bool {
    false
}

fn ensure_platform() -> Result<(), String> {
    if !cfg!(windows) {
        return Err("EasyTier 模式目前仅支持 Windows".into());
    }
    if !is_elevated() {
        return Err("EasyTier 需要创建虚拟网卡，请以管理员身份运行启动器后重试".into());
    }
    Ok(())
}

fn network_identity(room: &str) -> (String, String) {
    let key = room.trim().to_uppercase();
    let name = format!("zty-{}", key.to_lowercase());
    let mut hasher = Sha256::new();
    hasher.update(b"zty-easytier:");
    hasher.update(key.as_bytes());
    let secret = format!("{:x}", hasher.finalize());
    (name, secret[..32].to_string())
}

async fn resolve_zip_url(client: &reqwest::Client) -> String {
    let request = client
        .get("https://api.github.com/repos/EasyTier/EasyTier/releases/latest")
        .header("User-Agent", "ZestToYou/1.0")
        .send()
        .await;
    if let Ok(response) = request {
        if let Ok(json) = response.json::<Value>().await {
            if let Some(url) = json
                .get("assets")
                .and_then(|v| v.as_array())
                .and_then(|assets| {
                    assets.iter().find_map(|asset| {
                        let name = asset.get("name")?.as_str()?;
                        if name.contains("windows-x86_64") && name.ends_with(".zip") {
                            asset.get("browser_download_url")?.as_str().map(|s| s.to_string())
                        } else {
                            None
                        }
                    })
                })
            {
                return url;
            }
        }
    }
    FALLBACK_ZIP.to_string()
}

fn render_download_progress(label: &str, received: u64, total: u64) -> String {
    const WIDTH: usize = 24;
    let received_mb = received as f64 / 1048576.0;
    if total == 0 {
        return format!("{} 已下载 {:.1} MB", label, received_mb);
    }
    let ratio = (received as f64 / total as f64).clamp(0.0, 1.0);
    let filled = (ratio * WIDTH as f64).round() as usize;
    let bar = format!(
        "{}{}",
        "\u{2588}".repeat(filled.min(WIDTH)),
        "\u{2591}".repeat(WIDTH - filled.min(WIDTH))
    );
    format!(
        "{} [{}] {:>5.1}%  {:.1}/{:.1} MB",
        label,
        bar,
        ratio * 100.0,
        received_mb,
        total as f64 / 1048576.0
    )
}

async fn download_zip(state: &NetplayState, client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let mut candidates = vec![url.to_string()];
    for mirror in MIRRORS {
        candidates.push(format!("{}{}", mirror, url));
    }
    let mut last = String::new();
    for (index, candidate) in candidates.iter().enumerate() {
        state.log(format!("下载 EasyTier 内核（线路 {}）：{}", index + 1, candidate));
        match client.get(candidate).send().await {
            Ok(response) if response.status().is_success() => {
                let total = response.content_length().unwrap_or(0);
                let mut received: u64 = 0;
                let mut buffer: Vec<u8> = Vec::with_capacity(total as usize);
                let mut stream = response.bytes_stream();
                let mut last_report = std::time::Instant::now();
                let mut stream_error: Option<String> = None;
                state.log_progress(render_download_progress("下载 EasyTier 内核", 0, total));
                loop {
                    match futures_util::StreamExt::next(&mut stream).await {
                        Some(Ok(chunk)) => {
                            received += chunk.len() as u64;
                            buffer.extend_from_slice(&chunk);
                            if last_report.elapsed() >= Duration::from_millis(150) {
                                state.log_progress(render_download_progress(
                                    "下载 EasyTier 内核",
                                    received,
                                    total,
                                ));
                                last_report = std::time::Instant::now();
                            }
                        }
                        Some(Err(e)) => {
                            stream_error = Some(e.to_string());
                            break;
                        }
                        None => break,
                    }
                }
                state.end_progress();
                if let Some(err) = stream_error {
                    last = err;
                    continue;
                }
                if buffer.len() > 1024 * 1024 {
                    state.log(format!(
                        "EasyTier 内核下载完成（{:.1} MB）",
                        buffer.len() as f64 / 1048576.0
                    ));
                    return Ok(buffer);
                }
                last = format!("文件过小: {} 字节", buffer.len());
            }
            Ok(response) => last = format!("HTTP {}", response.status()),
            Err(e) => last = e.to_string(),
        }
        state.end_progress();
    }
    Err(format!("下载 EasyTier 失败: {}", last))
}

fn extract_core(zip_bytes: &[u8], dir: &std::path::Path) -> Result<(), String> {
    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| format!("解析 EasyTier 压缩包失败: {}", e))?;
    let mut core_saved = false;
    let mut wintun_saved = false;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| format!("读取压缩包失败: {}", e))?;
        let name = entry.name().to_lowercase();
        let target = if name.ends_with("easytier-core.exe") {
            core_saved = true;
            dir.join("easytier-core.exe")
        } else if name.ends_with("wintun.dll") {
            wintun_saved = true;
            dir.join("wintun.dll")
        } else {
            continue;
        };
        let mut file = std::fs::File::create(&target).map_err(|e| format!("写入 {} 失败: {}", target.display(), e))?;
        std::io::copy(&mut entry, &mut file).map_err(|e| format!("解压失败: {}", e))?;
        let _ = file.flush();
    }
    if !core_saved || !wintun_saved {
        return Err("EasyTier 压缩包缺少 easytier-core.exe 或 wintun.dll".into());
    }
    Ok(())
}

async fn ensure_core(state: &NetplayState) -> Result<PathBuf, String> {
    let dir = et_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 EasyTier 目录失败: {}", e))?;
    let exe = dir.join("easytier-core.exe");
    if exe.exists() && dir.join("wintun.dll").exists() {
        return Ok(exe);
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .connect_timeout(Duration::from_secs(15))
        .user_agent("ZestToYou/1.0")
        .build()
        .map_err(|e| e.to_string())?;
    state.log("正在检查 EasyTier 内核，首次使用需要联网下载（约 10 MB）…");
    let url = resolve_zip_url(&client).await;
    state.log(format!("已确定 EasyTier 下载地址：{}", url));
    let bytes = download_zip(state, &client, &url).await?;
    state.log("正在解压 EasyTier 内核…");
    extract_core(&bytes, &dir)?;
    if !exe.exists() {
        return Err("EasyTier 下载完成但未找到 easytier-core.exe".into());
    }
    state.log("EasyTier 内核已就绪");
    Ok(exe)
}

fn spawn_core(state: &NetplayState, exe: &std::path::Path, args: &[String]) -> Result<tokio::process::Child, String> {
    let dir = et_dir();
    let mut command = tokio::process::Command::new(exe);
    command
        .args(args)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|e| format!("启动 EasyTier 失败: {}", e))?;
    if let Some(stdout) = child.stdout.take() {
        pump(state.clone(), stdout);
    }
    if let Some(stderr) = child.stderr.take() {
        pump(state.clone(), stderr);
    }
    Ok(child)
}

fn pump<R>(state: NetplayState, reader: R)
where
    R: AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            state.log(format!("[EasyTier] {}", trimmed));
        }
    });
}

fn parse_custom_peers(raw: Option<&str>) -> Result<Vec<String>, String> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let peers: Vec<String> = raw
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .filter(|s| s.contains("://"))
        .map(|s| s.to_string())
        .collect();
    if !raw.trim().is_empty() && peers.is_empty() {
        return Err("自定义节点格式无效，请填写如 wss://host 或 tcp://host:11010".into());
    }
    Ok(peers)
}

fn collect_peers(custom: &[String]) -> Vec<String> {
    let mut peers = custom.to_vec();
    for node in PUBLIC_NODES {
        if !peers.iter().any(|p| p == node) {
            peers.push(node.to_string());
        }
    }
    peers
}

fn build_args(room: &str, is_host: bool, peers: &[String]) -> Vec<String> {
    use rand::Rng;
    let (network, secret) = network_identity(room);
    let instance = format!("zty-{}", room.trim().to_lowercase());
    let mut args = vec![
        "--network-name".to_string(),
        network,
        "--network-secret".to_string(),
        secret,
        "--peers".to_string(),
    ];
    for node in peers {
        args.push(node.clone());
    }
    args.extend([
        "--no-listener".to_string(),
        "--rpc-portal".to_string(),
        "0".to_string(),
        "--console-log-level".to_string(),
        "info".to_string(),
        "--dhcp".to_string(),
        "false".to_string(),
        "--instance-name".to_string(),
        instance,
        "--ipv4".to_string(),
    ]);
    if is_host {
        args.push(EASYTIER_HOST_IP.to_string());
    } else {
        let octet = rand::thread_rng().gen_range(2..=254u8);
        args.push(format!("10.144.144.{}", octet));
    }
    args
}

async fn has_local_ip(target: &str) -> bool {
    for adapter in default_net::get_interfaces() {
        for ipv4 in &adapter.ipv4 {
            if ipv4.addr.to_string() == target {
                return true;
            }
        }
    }
    false
}

async fn wait_local_ip(target: &str, timeout: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if has_local_ip(target).await {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
    }
}

async fn run_bridge(
    state: NetplayState,
    listener: TcpListener,
    mc_port: u16,
    mut shutdown: watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    return;
                }
            }
            result = listener.accept() => {
                let Ok((mut downstream, _)) = result else { return };
                let state = state.clone();
                tokio::spawn(async move {
                    match TcpStream::connect(("127.0.0.1", mc_port)).await {
                        Ok(mut upstream) => {
                            let _ = tokio::io::copy_bidirectional(&mut downstream, &mut upstream).await;
                        }
                        Err(e) => {
                            state.log(format!("EasyTier 转发到本机端口 {} 失败：{}", mc_port, e));
                        }
                    }
                });
            }
        }
    }
}

fn log_peers(state: &NetplayState, peers: &[String]) {
    let text: Vec<String> = peers
        .iter()
        .map(|peer| {
            if peer.starts_with("wss://") || peer.starts_with("ws://") {
                format!("{}（TLS）", peer)
            } else {
                peer.clone()
            }
        })
        .collect();
    state.log(format!("EasyTier 节点：{}", text.join("、")));
}

pub async fn start_host(
    state: NetplayState,
    mc_port: u16,
    room: String,
    _peer_name: String,
    custom_peers: Option<String>,
    shutdown: watch::Receiver<bool>,
) -> Result<(), String> {
    if room.trim().is_empty() {
        return Err("请填写房间号".into());
    }
    if mc_port == 0 {
        return Err("请填写 Minecraft 端口".into());
    }
    ensure_platform()?;
    let custom = parse_custom_peers(custom_peers.as_deref())?;
    let peers = collect_peers(&custom);
    let listener = TcpListener::bind(("0.0.0.0", EASYTIER_GAME_PORT))
        .await
        .map_err(|e| format!("端口 {} 被占用: {}", EASYTIER_GAME_PORT, e))?;
    let exe = ensure_core(&state).await?;
    log_peers(&state, &peers);
    let args = build_args(&room, true, &peers);
    let mut child = spawn_core(&state, &exe, &args)?;

    *state.session.lock() = Some(LinkSession {
        role: LinkRole::Host,
        phase: LinkPhase::Connecting,
        room_code: room.clone(),
        minecraft_port: mc_port,
        local_tunnel_port: EASYTIER_GAME_PORT,
        mode: LinkMode::Easytier,
        peer_addr: Some(EASYTIER_HOST_IP.to_string()),
        relay: true,
    });
    state.log(format!(
        "EasyTier 已启动，房间 {}，正在等待虚拟网卡就绪…",
        room
    ));

    let supervisor_state = state.clone();
    let mut supervisor_shutdown = shutdown.clone();
    let bridge_state = state.clone();
    let bridge_shutdown = shutdown.clone();
    state.add_handle(tokio::spawn(async move {
        run_bridge(bridge_state, listener, mc_port, bridge_shutdown).await;
    }));
    state.add_handle(tokio::spawn(async move {
        let ready = wait_local_ip(EASYTIER_HOST_IP, Duration::from_secs(25)).await;
        if ready {
            supervisor_state.set_phase(LinkPhase::TunnelReady);
            supervisor_state.log(format!(
                "EasyTier 虚拟网络已就绪，好友在 Minecraft 中连接 {}:{}",
                EASYTIER_HOST_IP, EASYTIER_GAME_PORT
            ));
        } else {
            supervisor_state
                .log("EasyTier 虚拟网卡未在 25 秒内就绪，请检查管理员权限与防火墙");
            supervisor_state.set_phase(LinkPhase::Failed("EasyTier 网卡未就绪".into()));
        }
        loop {
            tokio::select! {
                _ = supervisor_shutdown.changed() => {
                    if *supervisor_shutdown.borrow() {
                        break;
                    }
                }
                status = child.wait() => {
                    supervisor_state.log(format!("EasyTier 进程已退出：{:?}", status));
                    if supervisor_state
                        .session
                        .lock()
                        .as_ref()
                        .map(|s| matches!(s.phase, LinkPhase::Connecting | LinkPhase::TunnelReady))
                        .unwrap_or(false)
                    {
                        supervisor_state.set_phase(LinkPhase::Failed("EasyTier 进程退出".into()));
                    }
                    return;
                }
            }
        }
        let _ = child.start_kill();
    }));
    Ok(())
}

pub async fn start_guest(
    state: NetplayState,
    room: String,
    _local_port: u16,
    _peer_name: String,
    custom_peers: Option<String>,
    shutdown: watch::Receiver<bool>,
) -> Result<u16, String> {    if room.trim().is_empty() {
        return Err("请填写房间号".into());
    }
    ensure_platform()?;
    let custom = parse_custom_peers(custom_peers.as_deref())?;
    let peers = collect_peers(&custom);
    let exe = ensure_core(&state).await?;
    log_peers(&state, &peers);
    let args = build_args(&room, false, &peers);
    let mut child = spawn_core(&state, &exe, &args)?;

    *state.session.lock() = Some(LinkSession {
        role: LinkRole::Guest,
        phase: LinkPhase::Connecting,
        room_code: room.clone(),
        minecraft_port: EASYTIER_GAME_PORT,
        local_tunnel_port: EASYTIER_GAME_PORT,
        mode: LinkMode::Easytier,
        peer_addr: Some(EASYTIER_HOST_IP.to_string()),
        relay: true,
    });
    state.log(format!(
        "EasyTier 已启动，正在加入房间 {} 的虚拟网络…",
        room
    ));

    let supervisor_state = state.clone();
    let mut supervisor_shutdown = shutdown.clone();
    state.add_handle(tokio::spawn(async move {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(45);
        let mut ready = false;
        while tokio::time::Instant::now() < deadline {
            if tokio::time::timeout(
                Duration::from_secs(2),
                TcpStream::connect((EASYTIER_HOST_IP, EASYTIER_GAME_PORT)),
            )
            .await
            .map(|r| r.is_ok())
            .unwrap_or(false)
            {
                ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
        if ready {
            supervisor_state.set_phase(LinkPhase::TunnelReady);
            supervisor_state.log(format!(
                "EasyTier 虚拟网络已连通，Minecraft 中连接 {}:{}",
                EASYTIER_HOST_IP, EASYTIER_GAME_PORT
            ));
        } else {
            supervisor_state
                .log("EasyTier 虚拟网络 45 秒内未连通：请确认房主已创建房间、双方网络可用");
            supervisor_state.set_phase(LinkPhase::Failed("EasyTier 网络未连通".into()));
        }
        loop {
            tokio::select! {
                _ = supervisor_shutdown.changed() => {
                    if *supervisor_shutdown.borrow() {
                        break;
                    }
                }
                status = child.wait() => {
                    supervisor_state.log(format!("EasyTier 进程已退出：{:?}", status));
                    supervisor_state.set_phase(LinkPhase::Failed("EasyTier 进程退出".into()));
                    return;
                }
            }
        }
        let _ = child.start_kill();
    }));
    Ok(EASYTIER_GAME_PORT)
}
