//! 游戏悬浮工具箱
//!
//! - 独立的透明置顶窗口, 用于在游戏运行时显示悬浮小条
//! - 全局快捷键 (Ctrl+Shift+Z / ← / → / Space / S)
//! - 截图与 FPS 读取 (截图仅在 Windows 下实现)
//!
//! 悬浮窗仅在开发者 / 内测密码解锁后由前端启用.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State};

use crate::commands::config::AppState;
use crate::utils::get_app_base_dir;

const OVERLAY_LABEL: &str = "overlay";
const COLLAPSED_WIDTH: f64 = 420.0;
const COLLAPSED_HEIGHT: f64 = 56.0;
const EXPANDED_WIDTH: f64 = 360.0;
const EXPANDED_HEIGHT: f64 = 452.0;
const TOP_MARGIN: f64 = 18.0;

pub struct OverlayState {
    pub enabled: Arc<AtomicBool>,
    pub expanded: Arc<AtomicBool>,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(false)),
            expanded: Arc::new(AtomicBool::new(false)),
        }
    }
}

fn overlay_window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    app.get_webview_window(OVERLAY_LABEL)
        .ok_or_else(|| "悬浮窗未创建".to_string())
}

/// 让悬浮窗不抢焦点、不出现在 Alt+Tab 列表中
#[cfg(windows)]
pub fn apply_overlay_window_style(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    if let Ok(hwnd) = window.hwnd() {
        let handle = hwnd.0 as isize;
        unsafe {
            let style = GetWindowLongPtrW(handle, GWL_EXSTYLE);
            let next = style | (WS_EX_NOACTIVATE as isize) | (WS_EX_TOOLWINDOW as isize);
            if next != style {
                SetWindowLongPtrW(handle, GWL_EXSTYLE, next);
            }
        }
    }
}

/// 将悬浮窗放到当前/主显示器的顶部中央 (仅在首次创建时调用, 之后位置由用户拖动决定)
pub fn place_overlay_initial(window: &tauri::WebviewWindow) {
    if let Err(e) = position_overlay(window, COLLAPSED_WIDTH) {
        tracing::warn!("定位悬浮窗失败: {}", e);
    }
}

fn position_overlay(window: &tauri::WebviewWindow, width: f64) -> Result<(), String> {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());

    if let Some(monitor) = monitor {
        let scale = monitor.scale_factor();
        let size = monitor.size().to_logical::<f64>(scale);
        let pos = monitor.position().to_logical::<f64>(scale);
        let x = pos.x + ((size.width - width) / 2.0).max(0.0);
        let y = pos.y + TOP_MARGIN;
        window
            .set_position(LogicalPosition::new(x, y))
            .map_err(|e| format!("设置悬浮窗位置失败: {e}"))?;
    }
    Ok(())
}

/// 调整尺寸后保证窗口仍完整落在显示器可视区域内 (用户拖动过位置时也不越界)
fn keep_overlay_in_monitor(window: &tauri::WebviewWindow) {
    let monitor = match window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten())
    {
        Some(monitor) => monitor,
        None => return,
    };

    let scale = monitor.scale_factor();
    let monitor_pos = monitor.position().to_logical::<f64>(scale);
    let monitor_size = monitor.size().to_logical::<f64>(scale);
    let outer = match window.outer_size() {
        Ok(size) => size.to_logical::<f64>(scale),
        Err(_) => return,
    };
    let current = match window.outer_position() {
        Ok(pos) => pos.to_logical::<f64>(scale),
        Err(_) => return,
    };

    let right = monitor_pos.x + monitor_size.width;
    let bottom = monitor_pos.y + monitor_size.height;

    let max_x = (right - outer.width).max(monitor_pos.x);
    let max_y = (bottom - outer.height).max(monitor_pos.y);
    let min_y = monitor_pos.y;

    let x = current.x.min(max_x).max(monitor_pos.x);
    // 展开后若高度超出屏幕, 向上顶到边界内; 收起后允许回到原位置附近
    let y = current.y.min(max_y).max(min_y);

    if (x - current.x).abs() > 0.5 || (y - current.y).abs() > 0.5 {
        let _ = window.set_position(LogicalPosition::new(x, y));
    }
}

fn resize_overlay(window: &tauri::WebviewWindow, expanded: bool) -> Result<(), String> {
    let (width, height) = if expanded {
        (EXPANDED_WIDTH, EXPANDED_HEIGHT)
    } else {
        (COLLAPSED_WIDTH, COLLAPSED_HEIGHT)
    };
    window
        .set_size(LogicalSize::new(width, height))
        .map_err(|e| format!("设置悬浮窗大小失败: {e}"))?;
    window
        .set_always_on_top(true)
        .map_err(|e| format!("设置悬浮窗置顶失败: {e}"))?;
    keep_overlay_in_monitor(window);
    Ok(())
}

fn show_overlay_impl(app: &AppHandle, state: &OverlayState) -> Result<(), String> {
    state.expanded.store(false, Ordering::Relaxed);
    let window = overlay_window(app)?;
    resize_overlay(&window, false)?;
    window.show().map_err(|e| format!("显示悬浮窗失败: {e}"))?;
    let _ = window.emit("overlay-collapsed", ());
    Ok(())
}

fn hide_overlay_impl(app: &AppHandle, state: &OverlayState) -> Result<(), String> {
    state.expanded.store(false, Ordering::Relaxed);
    let window = overlay_window(app)?;
    // 先恢复为收起态尺寸再隐藏: 否则下次显示 / 残留时仍是 360x452 的大窗口,
    // 在桌面上留下透明遮挡区, 且小条文案被 360 宽度截断.
    resize_overlay(&window, false)?;
    window.hide().map_err(|e| format!("隐藏悬浮窗失败: {e}"))?;
    Ok(())
}

fn toggle_overlay_impl(app: &AppHandle, state: &OverlayState) -> Result<(), String> {
    if !state.enabled.load(Ordering::Relaxed) {
        return Ok(());
    }
    let window = overlay_window(app)?;
    let visible = window.is_visible().unwrap_or(false);
    if visible {
        hide_overlay_impl(app, state)
    } else {
        show_overlay_impl(app, state)
    }
}

#[tauri::command]
pub fn overlay_set_enabled(
    app: AppHandle,
    state: State<'_, OverlayState>,
    enabled: bool,
) -> Result<(), String> {
    state.enabled.store(enabled, Ordering::Relaxed);
    if enabled {
        show_overlay_impl(&app, &state)
    } else {
        hide_overlay_impl(&app, &state)
    }
}

#[tauri::command]
pub fn overlay_is_enabled(state: State<'_, OverlayState>) -> bool {
    state.enabled.load(Ordering::Relaxed)
}

#[tauri::command]
pub fn overlay_show(app: AppHandle, state: State<'_, OverlayState>) -> Result<(), String> {
    if !state.enabled.load(Ordering::Relaxed) {
        return Err("悬浮工具箱尚未启用".to_string());
    }
    show_overlay_impl(&app, &state)
}

#[tauri::command]
pub fn overlay_hide(app: AppHandle, state: State<'_, OverlayState>) -> Result<(), String> {
    hide_overlay_impl(&app, &state)
}

#[tauri::command]
pub fn overlay_toggle(app: AppHandle, state: State<'_, OverlayState>) -> Result<(), String> {
    toggle_overlay_impl(&app, &state)
}

#[tauri::command]
pub fn overlay_set_expanded(
    app: AppHandle,
    state: State<'_, OverlayState>,
    expanded: bool,
) -> Result<(), String> {
    state.expanded.store(expanded, Ordering::Relaxed);
    let window = overlay_window(&app)?;
    resize_overlay(&window, expanded)
}

/// 从游戏窗口切回启动器并展开 AI 助手面板
#[tauri::command]
pub fn overlay_focus_main(app: AppHandle) -> Result<(), String> {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
    let _ = app.emit_to("main", "overlay-open-ai", ());
    Ok(())
}

#[derive(Serialize)]
pub struct ScreenshotResult {
    pub path: String,
}

/// 截图前短暂隐藏悬浮窗, 避免把悬浮窗本身截进画面
#[cfg(windows)]
fn capture_without_overlay(app: &AppHandle) -> Result<Vec<u8>, String> {
    let window = app.get_webview_window(OVERLAY_LABEL);
    let was_visible = window
        .as_ref()
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    if was_visible {
        if let Some(w) = window.as_ref() {
            let _ = w.hide();
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
    let result = capture_screen_png();
    if was_visible {
        if let Some(w) = window.as_ref() {
            let _ = w.show();
        }
    }
    result
}

#[tauri::command]
pub fn overlay_capture_screenshot(app: AppHandle) -> Result<ScreenshotResult, String> {
    #[cfg(windows)]
    let png = capture_without_overlay(&app)?;
    #[cfg(not(windows))]
    let png = {
        let _ = app;
        capture_screen_png()?
    };
    let dir = get_app_base_dir().join("screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建截图目录失败: {e}"))?;
    let file_name = format!("ZTY_{}.png", chrono::Local::now().format("%Y%m%d_%H%M%S"));
    let path = dir.join(file_name);
    std::fs::write(&path, png).map_err(|e| format!("保存截图失败: {e}"))?;
    Ok(ScreenshotResult {
        path: path.to_string_lossy().to_string(),
    })
}

/// 尝试从 latest.log 读取 FPS (部分整合包/优化模组会输出 fps 信息)
#[tauri::command]
pub fn overlay_get_fps(state: State<'_, AppState>) -> Option<u32> {
    let config = state.config_manager.get_config().ok()?;
    let raw = PathBuf::from(&config.game.game_directory);
    let game_dir = if raw.is_absolute() {
        raw
    } else {
        get_app_base_dir().join(raw)
    };
    let log_path = game_dir.join("logs").join("latest.log");
    let content = read_file_tail(&log_path, 128 * 1024)?;
    let re = regex::Regex::new(r"(?i)(\d{1,4})\s*fps").ok()?;
    let mut latest: Option<u32> = None;
    for caps in re.captures_iter(&content) {
        if let Some(value) = caps.get(1).and_then(|m| m.as_str().parse::<u32>().ok()) {
            latest = Some(value);
        }
    }
    latest
}

fn read_file_tail(path: &Path, max_bytes: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(max_bytes);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).to_string())
}

#[cfg(windows)]
fn capture_screen_png() -> Result<Vec<u8>, String> {
    use std::ffi::c_void;
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, GetDeviceCaps, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HORZRES, SRCCOPY, VERTRES,
    };

    unsafe {
        let screen = GetDC(0);
        if screen == 0 {
            return Err("获取屏幕 DC 失败".to_string());
        }
        let width = GetDeviceCaps(screen, HORZRES as i32);
        let height = GetDeviceCaps(screen, VERTRES as i32);
        if width <= 0 || height <= 0 {
            ReleaseDC(0, screen);
            return Err("获取屏幕尺寸失败".to_string());
        }

        let mem = CreateCompatibleDC(screen);
        if mem == 0 {
            ReleaseDC(0, screen);
            return Err("创建内存 DC 失败".to_string());
        }
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        if bitmap == 0 {
            DeleteDC(mem);
            ReleaseDC(0, screen);
            return Err("创建截图位图失败".to_string());
        }

        let old = SelectObject(mem, bitmap);
        let copied = BitBlt(mem, 0, 0, width, height, screen, 0, 0, SRCCOPY | CAPTUREBLT);
        if copied == 0 {
            SelectObject(mem, old);
            DeleteObject(bitmap);
            DeleteDC(mem);
            ReleaseDC(0, screen);
            return Err("截取屏幕失败".to_string());
        }

        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // 负高度表示自上而下的像素顺序
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };

        let mut buffer = vec![0u8; (width as usize) * (height as usize) * 4];
        let lines = GetDIBits(
            mem,
            bitmap,
            0,
            height as u32,
            buffer.as_mut_ptr() as *mut c_void,
            &mut info,
            DIB_RGB_COLORS,
        );

        SelectObject(mem, old);
        DeleteObject(bitmap);
        DeleteDC(mem);
        ReleaseDC(0, screen);

        if lines == 0 {
            return Err("读取屏幕像素失败".to_string());
        }

        // BGRA -> RGBA
        for pixel in buffer.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }

        let image = image::RgbaImage::from_raw(width as u32, height as u32, buffer)
            .ok_or_else(|| "构建截图图像失败".to_string())?;
        let mut png = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|e| format!("编码截图失败: {e}"))?;
        Ok(png)
    }
}

#[cfg(not(windows))]
fn capture_screen_png() -> Result<Vec<u8>, String> {
    Err("当前系统暂不支持一键截图".to_string())
}

/// 注册全局快捷键; 仅 Windows 平台实现
pub fn register_global_hotkeys(app: AppHandle) {
    #[cfg(windows)]
    std::thread::spawn(move || unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            RegisterHotKey, UnregisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

        const ID_TOGGLE: i32 = 1;
        const ID_PREV: i32 = 2;
        const ID_NEXT: i32 = 3;
        const ID_PLAY: i32 = 4;
        const ID_SHOT: i32 = 5;

        let modifiers = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
        // VK: Z / Left / Right / Space / S
        let bindings: [(i32, u32); 5] = [
            (ID_TOGGLE, 0x5A),
            (ID_PREV, 0x25),
            (ID_NEXT, 0x27),
            (ID_PLAY, 0x20),
            (ID_SHOT, 0x53),
        ];

        for (id, vk) in bindings {
            if RegisterHotKey(0, id, modifiers, vk) == 0 {
                tracing::warn!("注册全局快捷键失败: id={}, vk={}", id, vk);
            }
        }

        let mut msg: MSG = std::mem::zeroed();
        loop {
            let result = GetMessageW(&mut msg, 0, 0, 0);
            if result <= 0 {
                break;
            }
            if msg.message != WM_HOTKEY {
                continue;
            }
            // 悬浮工具箱未启用时, 所有快捷键均不响应
            let overlay_enabled = app
                .try_state::<OverlayState>()
                .map(|state| state.enabled.load(Ordering::Relaxed))
                .unwrap_or(false);
            if !overlay_enabled {
                continue;
            }
            match msg.wParam as i32 {
                ID_TOGGLE => {
                    let app_clone = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        if let Some(state) = app_clone.try_state::<OverlayState>() {
                            if state.enabled.load(Ordering::Relaxed) {
                                if let Err(e) = toggle_overlay_impl(&app_clone, &state) {
                                    tracing::warn!("切换悬浮窗失败: {}", e);
                                }
                            }
                        }
                    });
                }
                ID_PREV => {
                    let _ = app.emit_to("main", "overlay-hotkey", serde_json::json!({ "action": "music-prev" }));
                }
                ID_NEXT => {
                    let _ = app.emit_to("main", "overlay-hotkey", serde_json::json!({ "action": "music-next" }));
                }
                ID_PLAY => {
                    let _ = app.emit_to("main", "overlay-hotkey", serde_json::json!({ "action": "music-toggle" }));
                }
                ID_SHOT => {
                    let app_clone = app.clone();
                    let capture_app = app.clone();
                    std::thread::spawn(move || match capture_without_overlay(&capture_app) {
                        Ok(png) => {
                            let dir = get_app_base_dir().join("screenshots");
                            let _ = std::fs::create_dir_all(&dir);
                            let path = dir.join(format!(
                                "ZTY_{}.png",
                                chrono::Local::now().format("%Y%m%d_%H%M%S")
                            ));
                            match std::fs::write(&path, png) {
                                Ok(_) => {
                                    let payload = serde_json::json!({
                                        "success": true,
                                        "path": path.to_string_lossy().to_string()
                                    });
                                    let _ = app_clone.emit_to("overlay", "overlay-screenshot-result", payload);
                                }
                                Err(e) => {
                                    let _ = app_clone.emit_to("overlay", "overlay-screenshot-result", serde_json::json!({
                                        "success": false,
                                        "path": "",
                                        "error": format!("保存截图失败: {e}")
                                    }));
                                }
                            }
                        }
                        Err(e) => {
                            let _ = app_clone.emit_to("overlay", "overlay-screenshot-result", serde_json::json!({
                                "success": false,
                                "path": "",
                                "error": e
                            }));
                        }
                    });
                }
                _ => {}
            }
        }

        for (id, _) in bindings {
            UnregisterHotKey(0, id);
        }
    });

    #[cfg(not(windows))]
    {
        let _ = app;
    }
}
