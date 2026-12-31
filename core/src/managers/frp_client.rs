
use parking_lot::Mutex as PlMutex;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

pub struct FrpRuntime {
    pub child: tokio::process::Child,
    pub stdin: Option<tokio::process::ChildStdin>,
    pub logs: Arc<PlMutex<VecDeque<String>>>,
    pub config_path: Option<PathBuf>,
}

impl Drop for FrpRuntime {
    fn drop(&mut self) {
        if let Some(path) = self.config_path.take() {
            let _ = std::fs::remove_file(path);
        }
        let _ = self.child.start_kill();
    }
}

pub fn write_private_frpc_config(toml_text: &str) -> Result<PathBuf, String> {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!(
        "zty-frpc-{}.toml",
        uuid::Uuid::new_v4().simple()
    ));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(0x80);
    }
    let mut file = opts
        .open(&path)
        .map_err(|e| format!("创建 frpc 配置文件失败: {}", e))?;
    if let Err(e) = file.write_all(toml_text.as_bytes()).and_then(|_| file.flush()) {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(format!("写入 frpc 配置文件失败: {}", e));
    }
    Ok(path)
}

fn sanitize_toml_value(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c == '"' || c == '\\' || c == '\n' || c == '\r' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrpcKind {
    Official,
    OpenFrp,
}

impl FrpcKind {
    pub fn parse(value: &str) -> Self {
        if value.eq_ignore_ascii_case("openfrp") {
            FrpcKind::OpenFrp
        } else {
            FrpcKind::Official
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            FrpcKind::Official => "official",
            FrpcKind::OpenFrp => "openfrp",
        }
    }
}

pub fn frp_dir() -> PathBuf {
    crate::utils::get_app_base_dir().join("frp")
}

pub fn frp_instance_dir(id: &str) -> PathBuf {
    frp_dir().join(sanitize_dir_name(id))
}

fn sanitize_dir_name(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn frpc_exe_name(kind: FrpcKind) -> &'static str {
    match kind {
        FrpcKind::Official => "frpc.exe",
        FrpcKind::OpenFrp => "frpc_of.exe",
    }
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .connect_timeout(std::time::Duration::from_secs(10))
        .user_agent("ZestToYou/1.0")
        .build()
        .map_err(|e| e.to_string())
}

pub async fn ensure_frpc(kind: FrpcKind) -> Result<PathBuf, String> {
    let dir = frp_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 FRP 目录失败: {}", e))?;
    let exe = dir.join(frpc_exe_name(kind));
    if exe.exists() {
        return Ok(exe);
    }

    let client = http_client()?;
    match kind {
        FrpcKind::Official => {
            let url = resolve_official_frpc_url(&client).await?;
            if url.to_lowercase().ends_with(".zip") {
                let zip_path = dir.join("frpc_official.zip");
                download_to(&client, &url, &zip_path).await?;
                extract_frpc(&zip_path, &exe)?;
                let _ = std::fs::remove_file(&zip_path);
            } else {
                download_to(&client, &url, &exe).await?;
            }
        }
        FrpcKind::OpenFrp => {
            let url = resolve_openfrp_frpc_url(&client).await?;
            let zip_path = dir.join("frpc_openfrp.zip");
            download_to(&client, &url, &zip_path).await?;
            extract_frpc(&zip_path, &exe)?;
            let _ = std::fs::remove_file(&zip_path);
        }
    }

    if !exe.exists() {
        return Err("frpc 下载失败: 未生成可执行文件".to_string());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755));
    }

    Ok(exe)
}

async fn resolve_official_frpc_url(client: &reqwest::Client) -> Result<String, String> {
    let api = "https://api.mslmc.cn/v4/download/frpc/Official/amd64?os=10";
    if let Ok(resp) = client.get(api).send().await {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(url) = json
                    .get("data")
                    .and_then(|d| d.get("url"))
                    .and_then(|v| v.as_str())
                {
                    if !url.is_empty() {
                        return Ok(url.to_string());
                    }
                }
            }
        }
    }

    let release: serde_json::Value = client
        .get("https://api.github.com/repos/fatedier/frp/releases/latest")
        .send()
        .await
        .map_err(|e| format!("获取 frpc 下载地址失败: {}", e))?
        .json()
        .await
        .map_err(|e| format!("解析 frpc 发布信息失败: {}", e))?;
    release
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|list| {
            list.iter().find_map(|item| {
                let name = item.get("name")?.as_str()?;
                if name.contains("windows_amd64") && name.ends_with(".zip") {
                    item.get("browser_download_url")?.as_str().map(|s| s.to_string())
                } else {
                    None
                }
            })
        })
        .ok_or_else(|| "未找到 Windows amd64 版 frpc 下载地址".to_string())
}

async fn resolve_openfrp_frpc_url(client: &reqwest::Client) -> Result<String, String> {
    let json: serde_json::Value = client
        .get("https://api.openfrp.net/commonQuery/get?key=software")
        .send()
        .await
        .map_err(|e| format!("获取 OpenFrp 客户端信息失败: {}", e))?
        .json()
        .await
        .map_err(|e| format!("解析 OpenFrp 客户端信息失败: {}", e))?;

    let data = json.get("data").ok_or("OpenFrp 客户端信息为空")?;
    let latest = data
        .get("latest")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let sources = data
        .get("source")
        .and_then(|v| v.as_array())
        .ok_or("OpenFrp 下载源为空")?;

    for source in sources {
        if let Some(base) = source.get("value").and_then(|v| v.as_str()) {
            let url = format!("{}{}frpc_windows_amd64.zip", base, latest);
            return Ok(url);
        }
    }
    Err("未找到 OpenFrp frpc 下载源".to_string())
}

async fn download_to(client: &reqwest::Client, url: &str, dest: &Path) -> Result<(), String> {
    use futures_util::StreamExt;
    use std::io::Write as _;

    const MAX_FRPC_BYTES: u64 = 200 * 1024 * 1024;
    if !url.starts_with("https://") {
        return Err("frpc 下载地址必须使用 HTTPS".to_string());
    }
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("下载 frpc 失败: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("下载 frpc 失败: HTTP {}", resp.status()));
    }
    if let Some(len) = resp.content_length() {
        if len > MAX_FRPC_BYTES {
            return Err("frpc 压缩包超过大小限制".to_string());
        }
    }
    let mut file = std::fs::File::create(dest).map_err(|e| format!("创建 frpc 文件失败: {}", e))?;
    let mut stream = resp.bytes_stream();
    let mut written: u64 = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("读取 frpc 数据失败: {}", e))?;
        written = written.saturating_add(chunk.len() as u64);
        if written > MAX_FRPC_BYTES {
            drop(file);
            let _ = std::fs::remove_file(dest);
            return Err("frpc 压缩包超过大小限制".to_string());
        }
        file.write_all(&chunk)
            .map_err(|e| format!("写入 frpc 失败: {}", e))?;
    }
    file.flush().map_err(|e| format!("写入 frpc 失败: {}", e))
}

fn extract_frpc(zip_path: &Path, dest_exe: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("打开压缩包失败: {}", e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("解析压缩包失败: {}", e))?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取压缩包条目失败: {}", e))?;
        let name = entry.name().to_string();
        let lower = name.to_lowercase();
        if lower.ends_with("frpc.exe") || lower.ends_with("frpc") {
            let mut out =
                std::fs::File::create(dest_exe).map_err(|e| format!("创建 frpc 失败: {}", e))?;
            std::io::copy(&mut entry, &mut out).map_err(|e| format!("解压 frpc 失败: {}", e))?;
            return Ok(());
        }
    }
    Err("压缩包中未找到 frpc 可执行文件".to_string())
}

pub fn spawn_frpc(
    app_handle: &AppHandle,
    exe: &Path,
    args: &[String],
    work_dir: &Path,
    event: &str,
    extra: serde_json::Value,
) -> Result<FrpRuntime, String> {
    std::fs::create_dir_all(work_dir).map_err(|e| format!("创建 FRP 工作目录失败: {}", e))?;

    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(args)
        .current_dir(work_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| format!("启动 frpc 失败: {}", e))?;
    let stdin = child.stdin.take();
    let logs: Arc<PlMutex<VecDeque<String>>> = Arc::new(PlMutex::new(VecDeque::new()));

    if let Some(stdout) = child.stdout.take() {
        pump_output(app_handle.clone(), stdout, logs.clone(), event.to_string(), extra.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        pump_output(app_handle.clone(), stderr, logs.clone(), event.to_string(), extra);
    }

    Ok(FrpRuntime {
        child,
        stdin,
        logs,
        config_path: None,
    })
}

fn pump_output<R>(
    app_handle: AppHandle,
    reader: R,
    logs: Arc<PlMutex<VecDeque<String>>>,
    event: String,
    extra: serde_json::Value,
) where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut lines = BufReader::new(reader).lines();
        loop {
            match lines.next_line().await {
                Ok(Some(raw)) => {
                    let line = strip_ansi(&raw);
                    if line.trim().is_empty() {
                        continue;
                    }
                    {
                        let mut buf = logs.lock();
                        buf.push_back(line.clone());
                        while buf.len() > 500 {
                            buf.pop_front();
                        }
                    }
                    let mut payload = extra.clone();
                    payload["line"] = serde_json::Value::String(line);
                    let _ = app_handle.emit(&event, payload);
                }
                Ok(None) => break,
                Err(_) => break,
            }
        }
    });
}

pub fn strip_ansi(input: &str) -> String {
    if !input.contains('\x1B') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1B' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

pub fn is_port_in_use(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    std::net::TcpListener::bind(("127.0.0.1", port)).is_err()
}

#[allow(clippy::too_many_arguments)]
pub fn build_custom_toml(
    server_addr: &str,
    server_port: u16,
    token: &str,
    proxy_name: &str,
    protocol: &str,
    local_ip: &str,
    local_port: u16,
    remote_port: u16,
    use_tls: bool,
    compression: bool,
) -> String {
    let safe_name = sanitize_toml_value(proxy_name);
    let safe_addr = sanitize_toml_value(server_addr);
    let safe_protocol = match protocol {
        "udp" => "udp",
        _ => "tcp",
    };
    let safe_local_ip = sanitize_toml_value(local_ip);
    let auth = if token.trim().is_empty() {
        String::new()
    } else {
        format!(
            "auth.method = \"token\"\nauth.token = \"{}\"\n",
            sanitize_toml_value(token.trim())
        )
    };
    format!(
        "serverAddr = \"{addr}\"\n\
         serverPort = {port}\n\
         {auth}\
         transport.tls.enable = {tls}\n\n\
         [[proxies]]\n\
         name = \"{name}\"\n\
         type = \"{ptype}\"\n\
         localIP = \"{lip}\"\n\
         localPort = {lport}\n\
         remotePort = {rport}\n\
         transport.useCompression = {comp}\n",
        addr = safe_addr,
        port = server_port,
        auth = auth,
        tls = use_tls,
        name = safe_name,
        ptype = safe_protocol,
        lip = safe_local_ip,
        lport = local_port,
        rport = remote_port,
        comp = compression,
    )
}

pub fn build_stcp_host_toml(
    server_addr: &str,
    server_port: u16,
    room: &str,
    port: u16,
    key: &str,
) -> String {
    let safe_room = sanitize_toml_value(room);
    let safe_key = sanitize_toml_value(key);
    format!(
        "serverAddr = \"{addr}\"\n\
         serverPort = {sport}\n\n\
         [[proxies]]\n\
         name = \"{name}\"\n\
         type = \"stcp\"\n\
         secretKey = \"{key}\"\n\
         localIP = \"127.0.0.1\"\n\
         localPort = {lport}\n",
        addr = sanitize_toml_value(server_addr),
        sport = server_port,
        name = safe_room,
        key = safe_key,
        lport = port,
    )
}

pub fn build_stcp_visitor_toml(
    server_addr: &str,
    server_port: u16,
    room: &str,
    local_port: u16,
    key: &str,
) -> String {
    let safe_room = sanitize_toml_value(room);
    let safe_key = sanitize_toml_value(key);
    format!(
        "serverAddr = \"{addr}\"\n\
         serverPort = {sport}\n\n\
         [[visitors]]\n\
         name = \"relay_visitor\"\n\
         type = \"stcp\"\n\
         serverName = \"{name}\"\n\
         secretKey = \"{key}\"\n\
         bindAddr = \"127.0.0.1\"\n\
         bindPort = {lport}\n",
        addr = sanitize_toml_value(server_addr),
        sport = server_port,
        name = safe_room,
        key = safe_key,
        lport = local_port,
    )
}

pub fn pick_free_port(preferred: u16) -> u16 {
    if preferred != 0 && !is_port_in_use(preferred) {
        return preferred;
    }
    for port in 25566..25666u16 {
        if !is_port_in_use(port) {
            return port;
        }
    }
    preferred
}
