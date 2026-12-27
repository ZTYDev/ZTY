use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Serialize;
use sysinfo::System;
use tokio::net::TcpStream;

const DOWNLOAD_URL: &str = "https://www.radmin-vpn.com/";
const MAX_NODES: usize = 8;
const PING_TIMEOUT: Duration = Duration::from_millis(1200);
const PORT_TIMEOUT: Duration = Duration::from_millis(900);

#[derive(Debug, Clone, Serialize)]
pub struct RadminNode {
    pub id: Option<String>,
    pub name: Option<String>,
    pub ip: Option<String>,
    pub online: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RadminStatus {
    pub installed: bool,
    pub version: Option<String>,
    pub install_path: Option<String>,
    pub executable_path: Option<String>,
    pub running: bool,
    pub service_running: bool,
    pub adapter_present: bool,
    pub adapter_up: bool,
    pub adapter_name: Option<String>,
    pub virtual_ip: Option<String>,
    pub network_name: Option<String>,
    pub nodes: Vec<RadminNode>,
    pub download_url: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MinecraftAddress {
    pub address: String,
    pub reachable: bool,
    pub message: String,
}

pub fn download_url() -> &'static str {
    DOWNLOAD_URL
}

#[cfg(windows)]
pub fn detect_status(probe_nodes: bool) -> RadminStatus {
    let install = detect_install();
    let running = is_process_running();
    let service_running = is_service_running("RvControlSvc");
    let adapter = read_adapter();
    let log_state = read_service_state();
    let mut nodes = log_state.nodes;
    if probe_nodes && adapter.ipv4.is_some() {
        let pinged = discover_nodes(adapter.if_index, adapter.ipv4.as_deref());
        for node in pinged {
            if !nodes.iter().any(|existing| existing.ip == node.ip) {
                nodes.push(node);
            }
        }
    }
    nodes.sort_by(|left, right| right.online.cmp(&left.online));
    nodes.truncate(24);
    let message = status_message(
        install.is_some(),
        running,
        service_running,
        adapter.present,
        adapter.up,
        adapter.ipv4.is_some(),
        log_state.network_name.is_some(),
    );
    RadminStatus {
        installed: install.is_some(),
        version: install.as_ref().and_then(|item| item.version.clone()),
        install_path: install.as_ref().and_then(|item| item.directory.clone()),
        executable_path: install.as_ref().and_then(|item| item.executable.clone()),
        running,
        service_running,
        adapter_present: adapter.present,
        adapter_up: adapter.up,
        adapter_name: adapter.name,
        virtual_ip: adapter.ipv4,
        network_name: log_state.network_name,
        nodes,
        download_url: DOWNLOAD_URL.to_string(),
        message,
    }
}

#[cfg(not(windows))]
pub fn detect_status(_probe_nodes: bool) -> RadminStatus {
    RadminStatus {
        installed: false,
        version: None,
        install_path: None,
        executable_path: None,
        running: false,
        service_running: false,
        adapter_present: false,
        adapter_up: false,
        adapter_name: None,
        virtual_ip: None,
        network_name: None,
        nodes: Vec::new(),
        download_url: DOWNLOAD_URL.to_string(),
        message: "Radmin LAN / VPN 目前仅支持 Windows".to_string(),
    }
}

pub fn launch() -> Result<String, String> {
    let executable = detect_install()
        .and_then(|item| item.executable)
        .ok_or_else(|| "未找到 Radmin VPN，请先完成安装".to_string())?;
    Command::new(&executable)
        .spawn()
        .map_err(|error| format!("无法打开 Radmin VPN：{}", error))?;
    Ok(executable)
}

pub async fn check_minecraft_address(ip: String, port: u16) -> MinecraftAddress {
    let valid_ip = ip.parse::<std::net::Ipv4Addr>().is_ok();
    if !valid_ip || port == 0 {
        return MinecraftAddress {
            address: format!("{}:{}", ip, port),
            reachable: false,
            message: "请先填写有效的虚拟 IP 和 Minecraft 端口".to_string(),
        };
    }
    let address = format!("{}:{}", ip, port);
    let reachable = tokio::time::timeout(
        PORT_TIMEOUT,
        TcpStream::connect((ip.as_str(), port)),
    )
    .await
    .map(|result| result.is_ok())
    .unwrap_or(false);
    let message = if reachable {
        format!("{} 可以建立 TCP 连接", address)
    } else {
        format!(
            "{} 暂时无法连接；请确认房主已开放局域网、端口正确，且 Radmin 网络与防火墙允许访问",
            address
        )
    };
    MinecraftAddress {
        address,
        reachable,
        message,
    }
}

struct InstallInfo {
    version: Option<String>,
    directory: Option<String>,
    executable: Option<String>,
}

struct AdapterInfo {
    if_index: u32,
    present: bool,
    up: bool,
    name: Option<String>,
    ipv4: Option<String>,
}

fn status_message(
    installed: bool,
    running: bool,
    service_running: bool,
    adapter_present: bool,
    adapter_up: bool,
    has_ip: bool,
    has_network: bool,
) -> String {
    if !installed {
        return "尚未检测到 Radmin LAN / VPN，请先下载并安装".to_string();
    }
    if !service_running {
        return "Radmin LAN / VPN 控制服务未运行，请以管理员身份修复或重启 Radmin".to_string();
    }
    if !adapter_present {
        return "未检测到 Radmin 虚拟网卡，请完成安装后重启电脑或修复安装".to_string();
    }
    if !adapter_up {
        return "Radmin 虚拟网卡已禁用，请在 Windows 网络连接中启用它".to_string();
    }
    if !has_ip {
        return "虚拟网卡尚未分配 IP，请打开 Radmin 并加入网络".to_string();
    }
    if !has_network {
        return "虚拟网卡已连接，但尚未加入 Radmin 网络；请在 Radmin 中创建或加入网络".to_string();
    }
    if !running {
        return "Radmin 网络已就绪，但管理界面未打开".to_string();
    }
    "Radmin 虚拟局域网已就绪".to_string()
}

#[cfg(windows)]
fn detect_install() -> Option<InstallInfo> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY};
    use winreg::RegKey;

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let uninstall_path = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    for access in [KEY_READ, KEY_READ | KEY_WOW64_32KEY] {
        let Ok(root) = hklm.open_subkey_with_flags(uninstall_path, access) else {
            continue;
        };
        for key_name in root.enum_keys().flatten() {
            let Ok(key) = root.open_subkey(&key_name) else {
                continue;
            };
            let display_name = key.get_value::<String, _>("DisplayName").unwrap_or_default();
            let lower_name = display_name.to_ascii_lowercase();
            if !lower_name.contains("radmin vpn") && !lower_name.contains("radmin lan") {
                continue;
            }
            let location = key
                .get_value::<String, _>("InstallLocation")
                .ok()
                .filter(|value| !value.trim().is_empty());
            let icon = key
                .get_value::<String, _>("DisplayIcon")
                .ok()
                .map(|value| value.trim_matches('"').to_string());
            let executable = find_gui_executable(location.as_deref(), icon.as_deref());
            return Some(InstallInfo {
                version: key.get_value("DisplayVersion").ok(),
                directory: location,
                executable,
            });
        }
    }

    for directory in default_install_directories() {
        if let Some(executable) = find_gui_in_directory(&directory) {
            return Some(InstallInfo {
                version: None,
                directory: Some(directory.to_string_lossy().into_owned()),
                executable: Some(executable),
            });
        }
    }
    None
}

#[cfg(not(windows))]
fn detect_install() -> Option<InstallInfo> {
    None
}

#[cfg(windows)]
fn default_install_directories() -> Vec<PathBuf> {
    let mut directories = Vec::new();
    for variable in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(program_files) = std::env::var_os(variable) {
            let base = PathBuf::from(program_files);
            directories.push(base.join("Radmin VPN"));
            directories.push(base.join("Radmin LAN"));
        }
    }
    directories
}

fn find_gui_executable(location: Option<&str>, icon: Option<&str>) -> Option<String> {
    if let Some(icon) = icon {
        let path = Path::new(icon);
        if path.is_file() && is_gui_name(path) {
            return Some(icon.to_string());
        }
    }
    if let Some(location) = location {
        let directory = Path::new(location);
        if let Some(path) = find_gui_in_directory(directory) {
            return Some(path);
        }
    }
    #[cfg(windows)]
    for directory in default_install_directories() {
        if let Some(path) = find_gui_in_directory(&directory) {
            return Some(path);
        }
    }
    None
}

fn find_gui_in_directory(directory: &Path) -> Option<String> {
    for name in [
        "RvRvpnGui.exe",
        "RadminVPN.exe",
        "RadminLAN.exe",
        "RadminLanGui.exe",
        "Radmin VPN.exe",
        "Radmin LAN.exe",
    ] {
        let path = directory.join(name);
        if path.is_file() {
            return Some(path.to_string_lossy().into_owned());
        }
    }
    None
}

fn is_gui_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| {
            let lower = name.to_ascii_lowercase();
            lower.contains("vpn") || lower.contains("radminlan") || lower.contains("radmin lan")
        })
        .unwrap_or(false)
}

fn is_process_running() -> bool {
    let mut system = System::new();
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    system.processes().values().any(|process| {
        let name = process.name().to_string_lossy().to_ascii_lowercase();
        name.contains("rvrvpn")
            || name.contains("radminvpn")
            || name.contains("radminlan")
            || name.contains("radmin lan")
            || name.contains("radmin vpn")
    })
}

#[cfg(windows)]
fn is_service_running(name: &str) -> bool {
    let output = hidden_command("sc")
        .args(["query", name])
        .output();
    let Ok(output) = output else {
        return false;
    };
    let text = decode_output(&output.stdout);
    text.lines().any(|line| {
        let line = line.trim();
        line.starts_with("STATE") && line.contains("RUNNING")
    })
}

#[cfg(not(windows))]
fn is_service_running(_name: &str) -> bool {
    false
}

#[cfg(windows)]
fn read_adapter() -> AdapterInfo {
    let script = r"
$adapters = @(Get-NetAdapter -ErrorAction SilentlyContinue | Where-Object { $_.InterfaceDescription -like '*Radmin*' -or $_.Name -like '*Radmin VPN*' })
foreach ($adapter in $adapters) {
  $ip = @(Get-NetIPAddress -InterfaceIndex $adapter.ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue | Where-Object { $_.IPAddress -like '26.*' } | Select-Object -First 1)
  [PSCustomObject]@{ ifIndex = [uint32]$adapter.ifIndex; Present = $true; Up = ($adapter.Status -eq 'Up'); Name = [string]$adapter.Name; IP = [string]$ip.IPAddress } | ConvertTo-Json -Compress
}
";
    let output = run_powershell(script);
    let mut adapter = AdapterInfo {
        if_index: 0,
        present: false,
        up: false,
        name: None,
        ipv4: None,
    };
    for line in output.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue;
        };
        adapter.present = true;
        adapter.if_index = value.get("ifIndex").and_then(|item| item.as_u64()).unwrap_or(0) as u32;
        adapter.up = value.get("Up").and_then(|item| item.as_bool()).unwrap_or(false);
        adapter.name = value
            .get("Name")
            .and_then(|item| item.as_str())
            .filter(|item| !item.is_empty())
            .map(str::to_string);
        adapter.ipv4 = value
            .get("IP")
            .and_then(|item| item.as_str())
            .filter(|item| !item.is_empty())
            .map(str::to_string);
        if adapter.ipv4.is_some() {
            break;
        }
    }
    adapter
}

#[cfg(not(windows))]
fn read_adapter() -> AdapterInfo {
    AdapterInfo {
        if_index: 0,
        present: false,
        up: false,
        name: None,
        ipv4: None,
    }
}

#[cfg(windows)]
fn discover_nodes(if_index: u32, own_ip: Option<&str>) -> Vec<RadminNode> {
    if if_index == 0 {
        return Vec::new();
    }
    let script = format!(
        r"Get-NetNeighbor -InterfaceIndex {} -AddressFamily IPv4 -ErrorAction SilentlyContinue | Where-Object {{ $_.IPAddress -like '26.*' -and $_.LinkLayerAddress -ne '00-00-00-00-00-00' -and $_.State -ne 'Unreachable' }} | Select-Object -ExpandProperty IPAddress -Unique",
        if_index
    );
    let output = run_powershell(&script);
    let mut addresses = Vec::new();
    for line in output.lines() {
        let ip = line.trim();
        let reserved = matches!(ip, "26.0.0.0" | "26.0.0.1" | "26.255.255.255");
        if !reserved && ip.parse::<std::net::Ipv4Addr>().is_ok() && Some(ip) != own_ip {
            addresses.push(ip.to_string());
        }
        if addresses.len() >= MAX_NODES {
            break;
        }
    }
    std::thread::scope(|scope| {
        let handles: Vec<_> = addresses
            .iter()
            .map(|ip| {
                scope.spawn(move || RadminNode {
                    id: None,
                    name: None,
                    ip: Some(ip.clone()),
                    online: ping_node(ip),
                    source: "ping".to_string(),
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .collect()
    })
}

#[cfg(not(windows))]
fn discover_nodes(_if_index: u32, _own_ip: Option<&str>) -> Vec<RadminNode> {
    Vec::new()
}

struct ServiceLogState {
    network_name: Option<String>,
    nodes: Vec<RadminNode>,
}

fn service_log_path() -> Option<PathBuf> {
    let program_data = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    let path = program_data
        .join("Famatech")
        .join("Radmin VPN")
        .join("service.log");
    path.is_file().then_some(path)
}

fn read_service_state() -> ServiceLogState {
    let Some(path) = service_log_path() else {
        return ServiceLogState {
            network_name: None,
            nodes: Vec::new(),
        };
    };
    let content = std::fs::read(&path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    parse_service_log(&content)
}

fn parse_service_log(content: &str) -> ServiceLogState {
    let mut network_name = None;
    let mut nodes: BTreeMap<String, RadminNode> = BTreeMap::new();
    for line in content.lines() {
        if line.contains("Service starting") {
            network_name = None;
            nodes.clear();
            continue;
        }
        if let Some(name) = quoted_after(line, "You joined network '") {
            network_name = Some(name);
            nodes.clear();
            continue;
        }
        if let Some(name) = quoted_after(line, "You created network '") {
            network_name = Some(name);
            nodes.clear();
            continue;
        }
        if let Some(name) = quoted_after(line, "Network '") {
            if line.contains("was deleted") {
                if network_name.as_deref() == Some(name.as_str()) {
                    network_name = None;
                    nodes.clear();
                }
                continue;
            }
        }
        if line.contains("You left network") || line.contains("Left network") {
            network_name = None;
            nodes.clear();
            continue;
        }
        if let Some((id, name)) = parse_connected_node(line) {
            nodes.insert(
                id.clone(),
                RadminNode {
                    id: Some(id),
                    name: Some(name),
                    ip: None,
                    online: true,
                    source: "log".to_string(),
                },
            );
            continue;
        }
        if let Some((id, name)) = parse_disconnected_node(line) {
            nodes.insert(
                id.clone(),
                RadminNode {
                    id: Some(id),
                    name: Some(name),
                    ip: None,
                    online: false,
                    source: "log".to_string(),
                },
            );
        }
    }
    let mut node_list: Vec<RadminNode> = nodes.into_values().collect();
    node_list.sort_by(|left, right| right.online.cmp(&left.online));
    ServiceLogState {
        network_name,
        nodes: node_list,
    }
}

fn quoted_after(line: &str, marker: &str) -> Option<String> {
    let start = line.find(marker)? + marker.len();
    let tail = &line[start..];
    let end = tail.find('\'')?;
    let value = tail[..end].trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn parse_connected_node(line: &str) -> Option<(String, String)> {
    let rest = line.split("Connected to ").nth(1)?;
    let (id, tail) = rest.split_once("/'")?;
    let id = id.trim();
    if id.is_empty() || !id.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    let name = tail.split('\'').next()?.trim();
    Some((id.to_string(), name.to_string()))
}

fn parse_disconnected_node(line: &str) -> Option<(String, String)> {
    let rest = line.split("Node ").nth(1)?;
    if !rest.contains("disconnected") {
        return None;
    }
    let (id, tail) = rest.split_once("/'")?;
    let id = id.trim();
    if id.is_empty() || !id.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    let name = tail.split('\'').next()?.trim();
    Some((id.to_string(), name.to_string()))
}

#[cfg(windows)]
fn ping_node(ip: &str) -> bool {
    let output = hidden_command("ping")
        .args(["-n", "1", "-w", "800", ip])
        .output();
    let Ok(output) = output else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let text = decode_output(&output.stdout);
    let lower = text.to_ascii_lowercase();
    lower.contains("ttl=") || text.contains("TTL=")
}

#[cfg(not(windows))]
fn ping_node(_ip: &str) -> bool {
    false
}

#[cfg(windows)]
fn run_powershell(script: &str) -> String {
    let output = hidden_command("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .output();
    match output {
        Ok(output) => decode_output(&output.stdout),
        Err(_) => String::new(),
    }
}

#[cfg(windows)]
fn hidden_command(program: &str) -> Command {
    let mut command = Command::new(program);
    crate::utils::hide_console_window(&mut command);
    command
}

#[cfg(windows)]
fn decode_output(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        if !text.contains('\u{fffd}') {
            return text.to_string();
        }
    }
    decode_gbk(bytes)
}

#[cfg(windows)]
fn decode_gbk(bytes: &[u8]) -> String {
    let mut wide = vec![0u16; bytes.len()];
    let length = unsafe {
        windows_sys::Win32::Globalization::MultiByteToWideChar(
            936,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            wide.as_mut_ptr(),
            wide.len() as i32,
        )
    };
    if length <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    unsafe { wide.set_len(length as usize) };
    String::from_utf16_lossy(&wide)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radmin_status_requires_installation() {
        let message = status_message(false, false, false, false, false, false, false);
        assert!(message.contains("尚未检测到"));
    }

    #[test]
    fn parses_service_log_network_and_nodes() {
        let log = "\
2026.12.26 18:46:16.597\tINFO\tService starting...
2026.12.26 18:47:01.918\tUPDATE\tYou joined network '测试网络' as Member
2026.12.26 18:47:08.336\tINFO\tConnected to 200920670/'LAPTOP-A' via TCP/outgoing
2026.12.26 18:54:41.124\tINFO\tNode 200920670/'LAPTOP-A' disconnected
2026.12.26 18:55:00.000\tINFO\tConnected to 200920671/'LAPTOP-B' via UDP/incoming
2026.12.26 19:03:23.139\tINFO\tNode 200920671/'LAPTOP-B' disconnected
";
        let state = parse_service_log(log);
        assert_eq!(state.network_name.as_deref(), Some("测试网络"));
        assert_eq!(state.nodes.len(), 2);
        assert!(!state.nodes[0].online || !state.nodes[1].online);
        let deleted = format!("{}{}UPDATE\tNetwork '测试网络' was deleted by #200920670", log, "2026.12.26 19:03:23.271\t");
        let state = parse_service_log(&deleted);
        assert!(state.network_name.is_none());
        assert!(state.nodes.is_empty());
    }

    #[test]
    fn inspect_local_radmin() {
        if std::env::var("ZTY_INSPECT_RADMIN").as_deref() != Ok("1") {
            return;
        }
        let status = detect_status(true);
        println!("{}", serde_json::to_string_pretty(&status).unwrap());
        assert!(status.installed);
        assert!(status.service_running);
        assert!(status.adapter_present);
        assert!(status.virtual_ip.is_some());
    }

    #[test]
    fn minecraft_address_rejects_invalid_input() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime.block_on(check_minecraft_address("not-an-ip".into(), 25565));
        assert!(!result.reachable);
        assert!(result.message.contains("有效的虚拟 IP"));
    }

    #[test]
    fn minecraft_address_detects_local_listener() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .unwrap();
            let port = listener.local_addr().unwrap().port();
            let accept = tokio::spawn(async move {
                let _ = listener.accept().await;
            });
            let result = check_minecraft_address("127.0.0.1".into(), port).await;
            assert!(result.reachable);
            assert!(result.address.ends_with(&format!(":{}", port)));
            let _ = accept.await;
        });
    }
}
