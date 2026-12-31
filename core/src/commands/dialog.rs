use parking_lot::Mutex;
use rfd::AsyncFileDialog;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::command;

/// 用户通过保存对话框主动选择的路径白名单.
/// 只有这些路径允许被 export_settings_file 等"用户导出"命令写入.
static APPROVED_SAVE_PATHS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
static APPROVED_DIR_ROOTS: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();

fn approved_save_paths() -> &'static Mutex<HashSet<PathBuf>> {
    APPROVED_SAVE_PATHS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn approved_dir_roots() -> &'static Mutex<Vec<PathBuf>> {
    APPROVED_DIR_ROOTS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn record_approved_directory(path: &PathBuf) {
    let mut roots = approved_dir_roots().lock();
    if roots.len() > 32 {
        roots.clear();
    }
    if !roots.iter().any(|p| p == path) {
        roots.push(path.clone());
    }
}

pub fn approved_directory_roots() -> Vec<PathBuf> {
    approved_dir_roots().lock().clone()
}

/// 消费一个已由保存对话框确认的路径. 返回 false 表示该路径未授权.
pub fn take_approved_save_path(path: &str) -> bool {
    approved_save_paths().lock().remove(&PathBuf::from(path))
}

/// 解析过滤器字符串为 rfd 需要的扩展名列表.
/// 兼容前端多种写法: "jar" / "*.jar" / "zip,mrpack" / "*.jar;*.jar.disabled".
/// 传入 "*" 或解析结果为空时不添加过滤器 (允许选择任意文件).
fn parse_extensions(filter: &str) -> Vec<&str> {
    filter
        .split([',', ';'])
        .map(|s| s.trim())
        .map(|s| s.strip_prefix('*').unwrap_or(s))
        .map(|s| s.strip_prefix('.').unwrap_or(s))
        .filter(|s| !s.is_empty() && *s != "*")
        .collect()
}

/// 打开目录选择对话框（异步）。
///
/// 使用 `rfd::AsyncFileDialog`，它在 Windows 上会创建一个带消息泵的独立线程
/// 来运行 Win32 文件对话框，避免了同步 `FileDialog` 在 `spawn_blocking` 线程上
/// 无法弹出对话框的问题。
#[command]
pub async fn open_directory_dialog(title: String) -> Option<String> {
    let mut dialog = AsyncFileDialog::new().set_title(&title);
    if let Some(result) = dialog.pick_folder().await {
        let path = result.path().to_path_buf();
        record_approved_directory(&path);
        Some(path.to_string_lossy().to_string())
    } else {
        None
    }
}

/// 打开文件选择对话框（异步）。
///
/// 同 `open_directory_dialog`，使用 `AsyncFileDialog`。
/// `filter` 为逗号分隔的扩展名列表（如 "exe,dll"），为空则不添加过滤器。
#[command]
pub async fn open_file_dialog(title: String, filter: String) -> Option<String> {
    let mut dialog = AsyncFileDialog::new().set_title(&title);

    let extensions = parse_extensions(&filter);
    if !extensions.is_empty() {
        dialog = dialog.add_filter("Files", &extensions);
    }

    if let Some(result) = dialog.pick_file().await {
        Some(result.path().to_string_lossy().to_string())
    } else {
        None
    }
}

/// 打开多文件选择对话框（异步），返回所选文件路径列表。
#[command]
pub async fn open_files_dialog(title: String, filter: String) -> Vec<String> {
    let mut dialog = AsyncFileDialog::new().set_title(&title);

    let extensions = parse_extensions(&filter);
    if !extensions.is_empty() {
        dialog = dialog.add_filter("Files", &extensions);
    }

    match dialog.pick_files().await {
        Some(files) => files
            .into_iter()
            .map(|f| f.path().to_string_lossy().to_string())
            .collect(),
        None => Vec::new(),
    }
}

/// 保存文件对话框（异步）。
///
/// 让用户选择保存位置和文件名。`default_name` 为建议文件名, `filter` 为逗号分隔扩展名。
#[command]
pub async fn save_file_dialog(title: String, default_name: String, filter: String) -> Option<String> {
    let mut dialog = AsyncFileDialog::new().set_title(&title).set_file_name(&default_name);

    let extensions = parse_extensions(&filter);
    if !extensions.is_empty() {
        dialog = dialog.add_filter("Files", &extensions);
    }

    if let Some(result) = dialog.save_file().await {
        let path = result.path().to_string_lossy().to_string();
        let mut approved = approved_save_paths().lock();
        // 防止长期运行导致集合无限增长
        if approved.len() > 64 {
            approved.clear();
        }
        approved.insert(PathBuf::from(&path));
        Some(path)
    } else {
        None
    }
}
