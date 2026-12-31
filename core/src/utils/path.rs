use std::path::{Path, PathBuf};

/// S-11 修复: 获取应用基础目录
///
/// 优先级:
/// 1. 环境变量 ZTY_DATA_DIR (允许用户覆盖)
/// 2. 可执行文件父目录下的 ZTY 子目录
/// 3. 系统标准数据目录 (Windows: %APPDATA%\ZestToYou, Linux/macOS: ~/.local/share/ZestToYou)
///
/// 旧代码在第 2 步失败时回退到当前工作目录 (".")，存在安全风险:
/// 攻击者控制启动目录即可控制数据存储位置。
/// S-11 修复后使用系统标准数据目录作为安全后备。
pub fn get_app_base_dir() -> PathBuf {
    // 1. 环境变量覆盖
    if let Ok(dir) = std::env::var("ZTY_DATA_DIR") {
        let path = PathBuf::from(dir);
        if path.is_absolute() {
            return path;
        }
    }

    // 2. 从可执行文件路径推导
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            return exe_dir.join("ZTY");
        }
    }

    // 3. S-11 修复: 使用系统标准数据目录作为安全后备, 而非当前工作目录
    // 旧代码: unwrap_or_else(|| PathBuf::from("."))  ← 不安全
    tracing::warn!("S-11: 获取可执行文件路径失败, 回退到系统标准数据目录");

    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("ZestToYou");
        }
    }

    #[cfg(not(windows))]
    {
        // XDG_DATA_HOME 优先, 其次 ~/.local/share
        if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
            if !xdg_data.is_empty() {
                return PathBuf::from(xdg_data).join("ZestToYou");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                return PathBuf::from(home).join(".local/share/ZestToYou");
            }
        }
    }

    // 最终后备: 使用当前目录 (仅在前所有方法都失败时)
    PathBuf::from(".").join("ZTY")
}

pub fn ensure_app_base_dir() -> PathBuf {
    let dir = get_app_base_dir();
    std::fs::create_dir_all(&dir).ok();
    dir
}

/// 解析游戏目录 (`.minecraft`) 的绝对路径.
///
/// - 相对路径基于 ZTY 数据目录解析 (与配置注释、模组加载器安装、启动逻辑保持一致)
/// - 绝对路径直接使用
pub fn resolve_game_dir(base_dir: &Path, game_directory: &str) -> PathBuf {
    let raw = if game_directory.trim().is_empty() {
        ".minecraft"
    } else {
        game_directory
    };
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(raw)
    }
}

/// 从持久化配置读取游戏目录 (供没有 Config State 的管理器复用同一套路径规则)
pub fn configured_game_dir() -> PathBuf {
    let data_dir = get_app_base_dir();
    let config = crate::managers::ConfigManager::new()
        .get_config()
        .unwrap_or_default();
    resolve_game_dir(&data_dir, &config.game.game_directory)
}

// ===================== 版本 ID 时间戳后缀 =====================

/// 版本 ID 时间戳后缀的长度: `%Y%m%d%H%M%S%3f` = 14 + 3 位数字
const VERSION_TIMESTAMP_LEN: usize = 17;

/// 拆出序列化 ID 末尾的时间戳后缀.
///
/// 形式: `<基础 ID>-<17 位时间戳>` 或 `<基础 ID>-<17 位时间戳>-<序号>`.
/// 返回 (基础 ID, 时间戳). 不含时间戳后缀时原样返回, 第二项为 None.
pub fn split_version_timestamp(version_id: &str) -> (String, Option<String>) {
    let parts: Vec<&str> = version_id.rsplitn(3, '-').collect();
    // parts 逆序: [末段, 前段, 剩余...]
    if parts.len() >= 2 {
        let last = parts[0];
        let prev = parts[1];
        if last.chars().all(|c| c.is_ascii_digit())
            && prev.len() == VERSION_TIMESTAMP_LEN
            && is_valid_version_timestamp(prev)
        {
            let rest_len = version_id.len().saturating_sub(last.len() + prev.len() + 2);
            let base = &version_id[..rest_len];
            if !base.is_empty() {
                return (base.to_string(), Some(prev.to_string()));
            }
        }
        if last.len() == VERSION_TIMESTAMP_LEN && is_valid_version_timestamp(last) {
            let base = &version_id[..version_id.len().saturating_sub(last.len() + 1)];
            if !base.is_empty() {
                return (base.to_string(), Some(last.to_string()));
            }
        }
    }
    (version_id.to_string(), None)
}

fn is_valid_version_timestamp(ts: &str) -> bool {
    if ts.len() != VERSION_TIMESTAMP_LEN || !ts.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let year: u32 = ts[0..4].parse().unwrap_or(0);
    let month: u32 = ts[4..6].parse().unwrap_or(0);
    let day: u32 = ts[6..8].parse().unwrap_or(0);
    let hour: u32 = ts[8..10].parse().unwrap_or(0);
    let minute: u32 = ts[10..12].parse().unwrap_or(0);
    let second: u32 = ts[12..14].parse().unwrap_or(0);
    (2000..=2099).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour <= 23
        && minute <= 59
        && second <= 59
}

fn is_windows_reserved_name(name: &str) -> bool {
    let trimmed = name.trim_end_matches(|c| c == '.' || c == ' ');
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn validate_path_segment(label: &str, value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("{} 不能为空", label));
    }
    if value != value.trim() {
        return Err(format!("{} 首尾不能包含空白字符", label));
    }
    if value.chars().count() > 128 {
        return Err(format!("{} 过长 (最多 128 个字符)", label));
    }
    if value == "." || value == ".." || value.starts_with('.') {
        return Err(format!("{} 不能以点开头或仅为 . / ..", label));
    }
    if value.ends_with('.') || value.ends_with(' ') {
        return Err(format!("{} 不能以点或空格结尾", label));
    }
    if value
        .chars()
        .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return Err(format!("{} 不能包含 / \\ : * ? \" < > | 或控制字符", label));
    }
    if is_windows_reserved_name(value) {
        return Err(format!("{} 不能使用 Windows 保留名称", label));
    }
    Ok(())
}

/// 校验版本 ID 是否为安全的单层目录名
pub fn validate_version_id(id: &str) -> Result<(), String> {
    validate_path_segment("版本 ID", id)
}

/// 校验实例 ID (允许特殊值 global 表示未隔离的全局实例)
pub fn validate_instance_id(id: &str) -> Result<(), String> {
    if id == "global" {
        return Ok(());
    }
    validate_path_segment("实例 ID", id)
}

/// 校验单个文件名 (不允许路径分隔符、穿越片段与保留名)
pub fn validate_file_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("文件名不能为空".to_string());
    }
    if name != name.trim() {
        return Err("文件名首尾不能包含空白字符".to_string());
    }
    if name.chars().count() > 200 {
        return Err("文件名过长 (最多 200 个字符)".to_string());
    }
    if name == "." || name == ".." || name.starts_with('.') {
        return Err("文件名不能以点开头或仅为 . / ..".to_string());
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("文件名不能以点或空格结尾".to_string());
    }
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return Err("文件名不能包含 / \\ : * ? \" < > | 或控制字符".to_string());
    }
    if is_windows_reserved_name(name) {
        return Err("文件名不能使用 Windows 保留名称".to_string());
    }
    Ok(())
}

/// 用于界面展示的版本 ID: 去掉末尾的时间戳后缀
pub fn version_display_id(version_id: &str) -> String {
    split_version_timestamp(version_id).0
}

/// 版本目录内保存时间戳的文件名
pub const VERSION_TIMESTAMP_FILE: &str = ".zty-timestamp";

/// 生成不会重复的版本 ID: `<基础 ID>-<时间戳>`, 冲突时追加序号
///
/// 通过原子创建目录占位, 并发调用也不会拿到同一个 ID.
pub fn unique_version_id(versions_root: &Path, base_id: &str, timestamp: &str) -> String {
    let base = version_display_id(base_id);
    let mut index = 1;
    loop {
        let candidate = if index == 1 {
            format!("{}-{}", base, timestamp)
        } else {
            format!("{}-{}-{}", base, timestamp, index)
        };
        match std::fs::create_dir(versions_root.join(&candidate)) {
            Ok(()) => return candidate,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                index += 1;
            }
            Err(_) => return candidate,
        }
    }
}

fn safe_instance_segment(instance_id: &str) -> String {
    if validate_instance_id(instance_id).is_ok() {
        instance_id.to_string()
    } else {
        "__invalid_instance__".to_string()
    }
}

// ===================== 版本隔离实例目录 =====================

/// 版本隔离实例根目录: `ZTY/instances`
///
/// 每个开启隔离的版本都拥有独立子目录, 存放模组/存档/配置/日志/资源包等,
/// 与公共的游戏安装目录 (`.minecraft`) 完全分离.
pub fn instances_root() -> PathBuf {
    get_app_base_dir().join("instances")
}

/// 指定版本的隔离实例数据目录: `ZTY/instances/<version_id>`
pub fn instance_data_dir(instance_id: &str) -> PathBuf {
    instances_root().join(safe_instance_segment(instance_id))
}

/// 旧版隔离实例数据目录: `ZTY/versions/<version_id>`
///
/// 仅用于从旧布局迁移数据. 新代码不得再写入该目录.
pub fn legacy_instance_data_dir(instance_id: &str) -> PathBuf {
    get_app_base_dir()
        .join("versions")
        .join(safe_instance_segment(instance_id))
}

/// 递归复制目录 (目标已存在的文件跳过)
fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_all(&path, &target)?;
        } else if !target.exists() {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

/// 把旧版隔离目录 (`ZTY/versions/<id>`) 迁移到新目录 (`ZTY/instances/<id>`).
///
/// - 优先使用 rename (同盘瞬间完成); 失败时逐项复制后删除源文件
/// - 目标已存在同名文件时保留目标, 避免覆盖用户新数据
/// - 迁移完成后删除空的旧目录
fn migrate_legacy_instance(instance_id: &str, target: &Path) {
    let legacy = legacy_instance_data_dir(instance_id);
    if !legacy.is_dir() {
        return;
    }
    // 防御: 若旧目录中直接存在 `<id>.json`, 说明它是游戏版本安装目录而非隔离数据目录
    if legacy.join(format!("{}.json", instance_id)).exists() {
        return;
    }

    std::fs::create_dir_all(target).ok();
    let Ok(entries) = std::fs::read_dir(&legacy) else {
        return;
    };
    for entry in entries.flatten() {
        let src = entry.path();
        let dst = target.join(entry.file_name());
        if dst.exists() {
            // 目标已有数据, 跳过并保留两份, 由用户自行确认
            continue;
        }
        if std::fs::rename(&src, &dst).is_ok() {
            continue;
        }
        if src.is_dir() {
            if let Err(e) = copy_dir_all(&src, &dst) {
                tracing::warn!("迁移隔离数据失败 {:?} -> {:?}: {}", src, dst, e);
                continue;
            }
        } else if let Err(e) = std::fs::copy(&src, &dst) {
            tracing::warn!("迁移隔离数据失败 {:?} -> {:?}: {}", src, dst, e);
            continue;
        }
        let _ = std::fs::remove_file(&src);
        let _ = std::fs::remove_dir_all(&src);
    }
    // 清空后的旧目录删除, 避免下次重复扫描
    if std::fs::read_dir(&legacy)
        .map(|mut it| it.next().is_none())
        .unwrap_or(false)
    {
        let _ = std::fs::remove_dir(&legacy);
    }
    tracing::info!("[instance] 已将旧隔离目录迁移到 {:?}", target);
}

/// 确保实例数据目录存在, 并在首次访问时迁移旧版 `ZTY/versions/<id>` 数据
pub fn ensure_instance_data_dir(instance_id: &str) -> PathBuf {
    let target = instance_data_dir(instance_id);
    migrate_legacy_instance(instance_id, &target);
    std::fs::create_dir_all(&target).ok();
    target
}

/// 启动时批量迁移所有旧版隔离实例目录
pub fn migrate_all_legacy_instances() {
    let legacy_root = get_app_base_dir().join("versions");
    let Ok(entries) = std::fs::read_dir(&legacy_root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if path.join(format!("{}.json", name)).exists() {
            continue;
        }
        ensure_instance_data_dir(name);
    }
}
