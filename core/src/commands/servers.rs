//! 服务器列表管理 (servers.dat)。
//!
//! Minecraft 的服务器列表保存在 `<游戏目录>/servers.dat`, 格式为 gzip 压缩的 NBT。
//! 这里实现一个最小可用的 NBT 读写器: 只修改 `servers` 列表中的 `name` / `ip`,
//! 其余标签 (图标、acceptTextures、未知字段) 原样保留, 避免破坏用户数据。
//!
//! 写入流程: 先备份为 servers.dat.bak, 再写临时文件并替换, 防止中途失败损坏原文件。

use std::io::{Read, Write};
use std::path::PathBuf;

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::Serialize;
use tauri::State;
use tracing::{info, warn};

// ==================== 最小 NBT 实现 ====================

#[derive(Debug, Clone)]
enum Nbt {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(Vec<Nbt>),
    Compound(Vec<(String, Nbt)>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

const MAX_DEPTH: usize = 64;

fn read_u8<R: Read>(r: &mut R) -> Result<u8, String> {
    let mut buf = [0u8; 1];
    r.read_exact(&mut buf).map_err(|e| format!("读取 NBT 失败: {}", e))?;
    Ok(buf[0])
}

fn read_i16<R: Read>(r: &mut R) -> Result<i16, String> {
    let mut buf = [0u8; 2];
    r.read_exact(&mut buf).map_err(|e| format!("读取 NBT 失败: {}", e))?;
    Ok(i16::from_be_bytes(buf))
}

fn read_i32<R: Read>(r: &mut R) -> Result<i32, String> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf).map_err(|e| format!("读取 NBT 失败: {}", e))?;
    Ok(i32::from_be_bytes(buf))
}

fn read_i64<R: Read>(r: &mut R) -> Result<i64, String> {
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf).map_err(|e| format!("读取 NBT 失败: {}", e))?;
    Ok(i64::from_be_bytes(buf))
}

fn read_string<R: Read>(r: &mut R) -> Result<String, String> {
    let len = read_i16(r)?;
    if len < 0 {
        return Err("NBT 字符串长度非法".to_string());
    }
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)
        .map_err(|e| format!("读取 NBT 字符串失败: {}", e))?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn read_payload<R: Read>(r: &mut R, tag: u8, depth: usize) -> Result<Nbt, String> {
    if depth > MAX_DEPTH {
        return Err("NBT 嵌套过深".to_string());
    }
    Ok(match tag {
        0 => Nbt::End,
        1 => Nbt::Byte(read_u8(r)? as i8),
        2 => Nbt::Short(read_i16(r)?),
        3 => Nbt::Int(read_i32(r)?),
        4 => Nbt::Long(read_i64(r)?),
        5 => Nbt::Float(f32::from_bits(read_i32(r)? as u32)),
        6 => Nbt::Double(f64::from_bits(read_i64(r)? as u64)),
        7 => {
            let len = read_i32(r)?;
            if len < 0 {
                return Err("NBT 字节数组长度非法".to_string());
            }
            let mut buf = vec![0u8; len as usize];
            r.read_exact(&mut buf)
                .map_err(|e| format!("读取 NBT 字节数组失败: {}", e))?;
            Nbt::ByteArray(buf.into_iter().map(|b| b as i8).collect())
        }
        8 => Nbt::String(read_string(r)?),
        9 => {
            let elem_tag = read_u8(r)?;
            let len = read_i32(r)?;
            if len < 0 {
                return Err("NBT 列表长度非法".to_string());
            }
            let mut items = Vec::with_capacity(len as usize);
            for _ in 0..len {
                items.push(read_payload(r, elem_tag, depth + 1)?);
            }
            Nbt::List(items)
        }
        10 => {
            let mut entries = Vec::new();
            loop {
                let child_tag = read_u8(r)?;
                if child_tag == 0 {
                    break;
                }
                let name = read_string(r)?;
                let value = read_payload(r, child_tag, depth + 1)?;
                entries.push((name, value));
            }
            Nbt::Compound(entries)
        }
        11 => {
            let len = read_i32(r)?;
            if len < 0 {
                return Err("NBT 整型数组长度非法".to_string());
            }
            let mut items = Vec::with_capacity(len as usize);
            for _ in 0..len {
                items.push(read_i32(r)?);
            }
            Nbt::IntArray(items)
        }
        12 => {
            let len = read_i32(r)?;
            if len < 0 {
                return Err("NBT 长整型数组长度非法".to_string());
            }
            let mut items = Vec::with_capacity(len as usize);
            for _ in 0..len {
                items.push(read_i64(r)?);
            }
            Nbt::LongArray(items)
        }
        other => return Err(format!("不支持的 NBT 标签类型: {}", other)),
    })
}

fn read_float<R: Read>(r: &mut R) -> Result<f32, String> {
    let bits = read_i32(r)?;
    Ok(f32::from_bits(bits as u32))
}

fn read_double<R: Read>(r: &mut R) -> Result<f64, String> {
    let bits = read_i64(r)?;
    Ok(f64::from_bits(bits as u64))
}

/// 读取完整的 NBT 根标签 (必须为 Compound)。
fn read_root<R: Read>(r: &mut R) -> Result<Nbt, String> {
    let tag = read_u8(r)?;
    if tag == 0 {
        return Ok(Nbt::End);
    }
    let _root_name = read_string(r)?;
    let value = if tag == 5 {
        Nbt::Float(read_float(r)?)
    } else if tag == 6 {
        Nbt::Double(read_double(r)?)
    } else {
        read_payload(r, tag, 0)?
    };
    Ok(value)
}

fn tag_id(value: &Nbt) -> u8 {
    match value {
        Nbt::End => 0,
        Nbt::Byte(_) => 1,
        Nbt::Short(_) => 2,
        Nbt::Int(_) => 3,
        Nbt::Long(_) => 4,
        Nbt::Float(_) => 5,
        Nbt::Double(_) => 6,
        Nbt::ByteArray(_) => 7,
        Nbt::String(_) => 8,
        Nbt::List(_) => 9,
        Nbt::Compound(_) => 10,
        Nbt::IntArray(_) => 11,
        Nbt::LongArray(_) => 12,
    }
}

fn write_string<W: Write>(w: &mut W, value: &str) -> std::io::Result<()> {
    let bytes = value.as_bytes();
    if bytes.len() > i16::MAX as usize {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "NBT 字符串过长",
        ));
    }
    w.write_all(&(bytes.len() as i16).to_be_bytes())?;
    w.write_all(bytes)
}

fn write_payload<W: Write>(w: &mut W, value: &Nbt) -> std::io::Result<()> {
    match value {
        Nbt::End => {}
        Nbt::Byte(v) => w.write_all(&[*v as u8])?,
        Nbt::Short(v) => w.write_all(&v.to_be_bytes())?,
        Nbt::Int(v) => w.write_all(&v.to_be_bytes())?,
        Nbt::Long(v) => w.write_all(&v.to_be_bytes())?,
        Nbt::Float(v) => w.write_all(&v.to_bits().to_be_bytes())?,
        Nbt::Double(v) => w.write_all(&v.to_bits().to_be_bytes())?,
        Nbt::ByteArray(items) => {
            w.write_all(&(items.len() as i32).to_be_bytes())?;
            for item in items {
                w.write_all(&[*item as u8])?;
            }
        }
        Nbt::String(text) => write_string(w, text)?,
        Nbt::List(items) => {
            // 空列表的元素类型按 String 写 (Minecraft 可正常解析)
            let elem_tag = items.first().map(tag_id).unwrap_or(8);
            w.write_all(&[elem_tag])?;
            w.write_all(&(items.len() as i32).to_be_bytes())?;
            for item in items {
                write_payload(w, item)?;
            }
        }
        Nbt::Compound(entries) => {
            for (name, child) in entries {
                let tag = tag_id(child);
                if tag == 0 {
                    continue;
                }
                w.write_all(&[tag])?;
                write_string(w, name)?;
                write_payload(w, child)?;
            }
            w.write_all(&[0])?;
        }
        Nbt::IntArray(items) => {
            w.write_all(&(items.len() as i32).to_be_bytes())?;
            for item in items {
                w.write_all(&item.to_be_bytes())?;
            }
        }
        Nbt::LongArray(items) => {
            w.write_all(&(items.len() as i32).to_be_bytes())?;
            for item in items {
                w.write_all(&item.to_be_bytes())?;
            }
        }
    }
    Ok(())
}

fn write_root<W: Write>(w: &mut W, value: &Nbt) -> std::io::Result<()> {
    let tag = tag_id(value);
    w.write_all(&[tag])?;
    write_string(w, "")?;
    write_payload(w, value)
}

// ==================== servers.dat 操作 ====================

#[derive(Debug, Serialize)]
pub struct ServerEntry {
    pub index: usize,
    pub name: String,
    pub ip: String,
    /// servers.dat 中保存的图标 (data:image/png;base64,...), 可能为空
    pub icon: Option<String>,
}

fn servers_path(config_state: &State<'_, crate::commands::config::AppState>) -> Result<PathBuf, String> {
    let data_dir = crate::utils::get_app_base_dir();
    let game_directory = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .game
        .game_directory;
    Ok(crate::utils::resolve_game_dir(&data_dir, &game_directory).join("servers.dat"))
}

fn parse_servers(bytes: &[u8]) -> Result<Vec<(String, String, Option<String>)>, String> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut decoder = GzDecoder::new(bytes);
    let root = match read_root(&mut decoder) {
        Ok(root) => root,
        Err(_) => {
            // 少数服务器列表未压缩, 直接按未压缩 NBT 再试一次
            let mut raw = std::io::Cursor::new(bytes);
            read_root(&mut raw)?
        }
    };

    let Nbt::Compound(entries) = root else {
        return Err("servers.dat 根标签不是 Compound".to_string());
    };
    let Some((_, Nbt::List(servers))) = entries.into_iter().find(|(name, _)| name.as_str() == "servers")
    else {
        return Ok(Vec::new());
    };

    let mut result = Vec::new();
    for item in servers {
        if let Nbt::Compound(fields) = item {
            let name = fields
                .iter()
                .find(|(key, _)| key.as_str() == "name")
                .and_then(|(_, value)| match value {
                    Nbt::String(text) => Some(text.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let ip = fields
                .iter()
                .find(|(key, _)| key.as_str() == "ip")
                .and_then(|(_, value)| match value {
                    Nbt::String(text) => Some(text.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let icon = fields
                .iter()
                .find(|(key, _)| key.as_str() == "icon")
                .and_then(|(_, value)| match value {
                    Nbt::String(text) if !text.is_empty() => Some(text.clone()),
                    _ => None,
                });
            result.push((name, ip, icon));
        }
    }
    Ok(result)
}

/// 读取完整 NBT 树, 找不到 servers 列表时返回空列表。
fn load_tree(path: &PathBuf) -> Result<Nbt, String> {
    if !path.is_file() {
        return Ok(Nbt::Compound(vec![(
            "servers".to_string(),
            Nbt::List(Vec::new()),
        )]));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("读取 servers.dat 失败: {}", e))?;
    if bytes.is_empty() {
        return Ok(Nbt::Compound(vec![(
            "servers".to_string(),
            Nbt::List(Vec::new()),
        )]));
    }
    let mut decoder = GzDecoder::new(bytes.as_slice());
    read_root(&mut decoder).or_else(|_| {
        let mut raw = std::io::Cursor::new(bytes.as_slice());
        read_root(&mut raw)
    })
}

fn servers_list_mut(tree: &mut Nbt) -> &mut Vec<Nbt> {
    let Nbt::Compound(entries) = tree else {
        // 调用方始终传入 Compound; 这里返回一个静态空列表不安全, 因此用 unreachable 兜底
        unreachable!("servers.dat 根标签必须是 Compound")
    };
    if !entries.iter().any(|(name, _)| name.as_str() == "servers") {
        entries.push(("servers".to_string(), Nbt::List(Vec::new())));
    }
    let index = entries
        .iter()
        .position(|(name, _)| name.as_str() == "servers")
        .expect("刚插入 servers");
    match &mut entries[index].1 {
        Nbt::List(items) => items,
        other => {
            *other = Nbt::List(Vec::new());
            match other {
                Nbt::List(items) => items,
                _ => unreachable!(),
            }
        }
    }
}

fn set_string_field(fields: &mut Vec<(String, Nbt)>, key: &str, value: &str) {
    if let Some(entry) = fields.iter_mut().find(|(name, _)| name.as_str() == key) {
        entry.1 = Nbt::String(value.to_string());
    } else {
        fields.push((key.to_string(), Nbt::String(value.to_string())));
    }
}

/// 校验服务器地址: 支持 `host`、`host:port`、`[IPv6]`、`[IPv6]:port`。
/// 拒绝空白、非法字符以及越界端口, 避免 `not_a_server!!` 之类的输入入库。
fn validate_host_port(ip: &str) -> Result<(), String> {
    let format_error = || "服务器地址格式不正确, 请输入 主机名:端口 (端口 1-65535)".to_string();

    let (host, port) = if let Some(rest) = ip.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or_else(|| format_error())?;
        let port = if after.is_empty() {
            None
        } else if let Some(port) = after.strip_prefix(':') {
            Some(port)
        } else {
            return Err(format_error());
        };
        (host, port)
    } else if let Some((host, port)) = ip.rsplit_once(':') {
        // 有多个冒号时视为裸 IPv6, 不解析端口 (需要端口的 IPv6 应写成 [addr]:port)
        if host.contains(':') {
            (ip, None)
        } else {
            (host, Some(port))
        }
    } else {
        (ip, None)
    };

    if host.is_empty() {
        return Err("服务器地址的主机部分不能为空".to_string());
    }
    let host_valid = host
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '_' | ':'));
    if !host_valid {
        return Err(format_error());
    }

    if let Some(port) = port {
        let port: u32 = port.parse().map_err(|_| format_error())?;
        if port == 0 || port > 65535 {
            return Err("端口必须在 1-65535 之间".to_string());
        }
    }

    Ok(())
}

fn validate_server(name: &str, ip: &str) -> Result<(String, String), String> {
    let name = name.trim().to_string();
    let ip = ip.trim().to_string();
    if ip.is_empty() {
        return Err("服务器地址不能为空".to_string());
    }
    if ip.len() > 255 || name.len() > 255 {
        return Err("服务器名称或地址过长".to_string());
    }
    if ip.chars().any(|c| c.is_control()) || name.chars().any(|c| c.is_control()) {
        return Err("名称或地址包含非法字符".to_string());
    }
    validate_host_port(&ip)?;
    let display_name = if name.is_empty() { ip.clone() } else { name };
    Ok((display_name, ip))
}

/// 读取 NBT 服务器条目的 ip 字段, 用于重复地址检测。
fn server_entry_ip(item: &Nbt) -> Option<&str> {
    let Nbt::Compound(fields) = item else {
        return None;
    };
    fields.iter().find_map(|(key, value)| {
        if key.as_str() == "ip" {
            if let Nbt::String(text) = value {
                return Some(text.as_str());
            }
        }
        None
    })
}

fn save_tree(path: &PathBuf, tree: &Nbt) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建游戏目录失败: {}", e))?;
    }
    // 备份原文件
    if path.is_file() {
        let backup = path.with_extension("dat.bak");
        if let Err(e) = std::fs::copy(path, &backup) {
            warn!("备份 servers.dat 失败 (继续写入): {}", e);
        }
    }

    let temp = path.with_extension("dat.tmp");
    {
        let file = std::fs::File::create(&temp).map_err(|e| format!("创建临时文件失败: {}", e))?;
        let mut encoder = GzEncoder::new(file, Compression::default());
        write_root(&mut encoder, tree).map_err(|e| format!("写入 NBT 失败: {}", e))?;
        encoder
            .finish()
            .map_err(|e| format!("关闭 gzip 流失败: {}", e))?;
    }

    if path.exists() {
        std::fs::remove_file(path).map_err(|e| format!("替换 servers.dat 失败: {}", e))?;
    }
    std::fs::rename(&temp, path).map_err(|e| format!("写入 servers.dat 失败: {}", e))?;
    Ok(())
}

/// 列出服务器列表。
#[tauri::command]
pub async fn list_servers(
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<Vec<ServerEntry>, String> {
    let path = servers_path(&config_state)?;
    tokio::task::spawn_blocking(move || {
        let bytes = if path.is_file() {
            std::fs::read(&path).map_err(|e| format!("读取 servers.dat 失败: {}", e))?
        } else {
            Vec::new()
        };
        let servers = parse_servers(&bytes)?;
        Ok(servers
            .into_iter()
            .enumerate()
            .map(|(index, (name, ip, icon))| ServerEntry {
                index,
                name,
                ip,
                icon,
            })
            .collect())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 添加一个服务器。
#[tauri::command]
pub async fn add_server(
    config_state: State<'_, crate::commands::config::AppState>,
    name: String,
    ip: String,
) -> Result<(), String> {
    let path = servers_path(&config_state)?;
    let (name, ip) = validate_server(&name, &ip)?;
    tokio::task::spawn_blocking(move || {
        let mut tree = load_tree(&path)?;
        let list = servers_list_mut(&mut tree);
        if list
            .iter()
            .any(|item| server_entry_ip(item).is_some_and(|existing| existing.eq_ignore_ascii_case(&ip)))
        {
            return Err("该服务器地址已存在".to_string());
        }
        list.push(Nbt::Compound(vec![
            ("name".to_string(), Nbt::String(name)),
            ("ip".to_string(), Nbt::String(ip)),
        ]));
        save_tree(&path, &tree)
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))??;
    info!("已添加服务器");
    Ok(())
}

/// 修改指定位置的服务器名称与地址。
#[tauri::command]
pub async fn update_server(
    config_state: State<'_, crate::commands::config::AppState>,
    index: usize,
    name: String,
    ip: String,
) -> Result<(), String> {
    let path = servers_path(&config_state)?;
    let (name, ip) = validate_server(&name, &ip)?;
    tokio::task::spawn_blocking(move || {
        let mut tree = load_tree(&path)?;
        let list = servers_list_mut(&mut tree);
        let duplicated = list.iter().enumerate().any(|(i, item)| {
            i != index
                && server_entry_ip(item).is_some_and(|existing| existing.eq_ignore_ascii_case(&ip))
        });
        if duplicated {
            return Err("该服务器地址已存在".to_string());
        }
        let Some(Nbt::Compound(fields)) = list.get_mut(index) else {
            return Err("服务器条目不存在".to_string());
        };
        set_string_field(fields, "name", &name);
        set_string_field(fields, "ip", &ip);
        save_tree(&path, &tree)
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))??;
    info!("已更新服务器 #{}", index);
    Ok(())
}

/// 删除指定位置的服务器。
#[tauri::command]
pub async fn delete_server(
    config_state: State<'_, crate::commands::config::AppState>,
    index: usize,
) -> Result<(), String> {
    let path = servers_path(&config_state)?;
    tokio::task::spawn_blocking(move || {
        let mut tree = load_tree(&path)?;
        let list = servers_list_mut(&mut tree);
        if index >= list.len() {
            return Err("服务器条目不存在".to_string());
        }
        list.remove(index);
        save_tree(&path, &tree)
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))??;
    info!("已删除服务器 #{}", index);
    Ok(())
}

/// 在系统文件管理器中打开游戏目录 (servers.dat 所在位置)。
#[tauri::command]
pub fn open_servers_folder(
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<String, String> {
    let path = servers_path(&config_state)?;
    let dir = path.parent().ok_or("无法获取游戏目录")?.to_path_buf();
    if !dir.is_dir() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("创建游戏目录失败: {}", e))?;
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }

    Ok(dir.to_string_lossy().into_owned())
}
