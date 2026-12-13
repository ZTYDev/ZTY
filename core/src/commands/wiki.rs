//! Minecraft Wiki 内置浏览器
//!
//! 在主窗口内嵌一个子 WebView 展示 zh.minecraft.wiki, 无需跳出启动器打开系统浏览器.
//! 子 WebView 是原生控件, 始终浮在 HTML 之上, 因此由前端上报内容区矩形
//! (逻辑像素, 相对主窗口客户区左上角), 窗口尺寸变化时重新同步.

use std::sync::atomic::{AtomicUsize, Ordering};

use tauri::webview::{NewWindowResponse, WebviewBuilder};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Rect, Url, WebviewUrl, WebviewWindowBuilder,
};

const WIKI_LABEL: &str = "wiki-page";
const WIKI_HOME: &str = "https://zh.minecraft.wiki/";

/// 独立内置浏览器窗口的 label 计数器 (每个窗口一个独立 label)
static BROWSER_SEQ: AtomicUsize = AtomicUsize::new(0);

/// 在独立的内置浏览器窗口中打开网页.
///
/// 与 Wiki 子视图不同, 这里创建的是 Tauri 独立窗口 (WebviewWindow),
/// 页面不再浮在启动器内容区之上, 可以自由切换启动器标签页.
#[tauri::command]
pub async fn open_internal_browser(
    app: AppHandle,
    url: String,
    title: Option<String>,
) -> Result<(), String> {
    let parsed = Url::parse(&url).map_err(|e| format!("URL 无效: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("仅支持 http/https 地址".to_string());
    }

    // 同一地址已打开时直接聚焦, 避免重复窗口
    for (label, window) in app.webview_windows() {
        if !label.starts_with("browser-") {
            continue;
        }
        if window.url().map(|current| current.as_str() == parsed.as_str()).unwrap_or(false) {
            let _ = window.show();
            let _ = window.set_focus();
            return Ok(());
        }
    }

    let seq = BROWSER_SEQ.fetch_add(1, Ordering::Relaxed);
    let label = format!("browser-{seq}");
    let window_title = title
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| {
            parsed
                .host_str()
                .map(|host| host.to_string())
                .unwrap_or_else(|| "内置浏览器".to_string())
        });

    let window = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(parsed))
        .title(window_title)
        .inner_size(1120.0, 760.0)
        .min_inner_size(640.0, 480.0)
        .center()
        // 站点内的 target="_blank" 留在当前窗口, 不额外弹出窗口
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()
        .map_err(|e| format!("创建内置浏览器窗口失败: {e}"))?;

    let _ = window.show();
    let _ = window.set_focus();
    tracing::info!("[browser] 已打开独立内置浏览器窗口: {}", url);
    Ok(())
}

/// 注入到页面内的轻量加载提示.
///
/// 通过 WebView2 的初始化脚本注入, 不受站点 CSP 限制;
/// 页面加载完成 (或 15 秒超时) 后自动移除, 避免"看不到任何反馈"的空白感.
const LOADING_OVERLAY_SCRIPT: &str = r#"
(function () {
  if (window.top !== window) return;
  var ID = 'zty-wiki-loading';
  function remove() {
    var el = document.getElementById(ID);
    if (el && el.parentNode) el.parentNode.removeChild(el);
  }
  function show() {
    if (document.getElementById(ID)) return;
    var box = document.createElement('div');
    box.id = ID;
    box.style.position = 'fixed';
    box.style.left = '0';
    box.style.top = '0';
    box.style.right = '0';
    box.style.bottom = '0';
    box.style.zIndex = '2147483647';
    box.style.display = 'flex';
    box.style.flexDirection = 'column';
    box.style.alignItems = 'center';
    box.style.justifyContent = 'center';
    box.style.gap = '12px';
    box.style.background = '#ffffff';
    box.style.color = '#4b5563';
    box.style.fontFamily = 'system-ui, -apple-system, "Microsoft YaHei", sans-serif';
    var dot = document.createElement('div');
    dot.style.width = '30px';
    dot.style.height = '30px';
    dot.style.borderRadius = '50%';
    dot.style.border = '3px solid #3b82f6';
    dot.style.borderTopColor = 'transparent';
    if (dot.animate) {
      dot.animate([{ transform: 'rotate(0deg)' }, { transform: 'rotate(360deg)' }], { duration: 800, iterations: Infinity });
    }
    var text = document.createElement('div');
    text.style.fontSize = '14px';
    text.textContent = '正在加载 Minecraft Wiki...';
    box.appendChild(dot);
    box.appendChild(text);
    (document.body || document.documentElement).appendChild(box);
  }
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', show, { once: true });
  } else {
    show();
  }
  window.addEventListener('load', function () { setTimeout(remove, 600); }, { once: true });
  setTimeout(remove, 15000);
})();
"#;

fn wiki_url() -> Result<Url, String> {
    WIKI_HOME
        .parse()
        .map_err(|e| format!("Minecraft Wiki 地址无效: {e}"))
}

/// 顶部导航栏高度: 内置视图绝不允许覆盖导航栏, 否则用户无法切换标签页.
const NAV_BAR_HEIGHT: f64 = 56.0;

fn build_bounds(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x.max(0.0), y.max(NAV_BAR_HEIGHT)).into(),
        size: LogicalSize::new(width.max(1.0), height.max(1.0)).into(),
    }
}

/// 打开/显示内置 Wiki 视图, 同时更新内容区矩形
///
/// 注意: 必须是 async 命令. `Window::add_child` 内部会把创建任务投递到主线程并等待,
/// 如果命令本身在主线程同步执行, 会造成事件循环自锁 (表现为整个启动器的后端无响应,
/// 所有按钮点击都"没反应"). 异步命令运行在 tokio 线程, 可避免该问题.
#[tauri::command]
pub async fn wiki_browser_open(
    app: AppHandle,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let bounds = build_bounds(x, y, width, height);
    tracing::info!(
        "[wiki] 打开内置视图: x={}, y={}, w={}, h={}",
        x, y, width, height
    );

    if let Some(webview) = app.get_webview(WIKI_LABEL) {
        webview
            .set_bounds(bounds)
            .map_err(|e| format!("更新 Wiki 视图区域失败: {e}"))?;
        webview
            .show()
            .map_err(|e| format!("显示 Wiki 视图失败: {e}"))?;
        return Ok(());
    }

    let window = app
        .get_window("main")
        .ok_or_else(|| "主窗口不存在".to_string())?;

    let builder = WebviewBuilder::new(WIKI_LABEL, WebviewUrl::External(wiki_url()?))
        // 创建时不抢占主界面焦点, 用户点击内置页面后才会获得焦点
        .focused(false)
        // 页面内的加载提示 (页面加载完成或超时后自动移除)
        .initialization_script(LOADING_OVERLAY_SCRIPT)
        // 仅允许网页协议跳转, 避免拖入文件或自定义协议把内置视图变成文件浏览器
        .on_navigation(|url| matches!(url.scheme(), "http" | "https" | "about"))
        // 站内 target="_blank" 链接统一留在内置视图中, 不额外弹出窗口
        .on_new_window(|_, _| NewWindowResponse::Deny)
        // 记录页面加载状态, 便于排查"一直加载"问题
        .on_page_load(|_webview, payload| {
            tracing::info!(
                "[wiki] 页面加载状态: {:?} {}",
                payload.event(),
                payload.url()
            );
        });

    let webview = window
        .add_child(builder, bounds.position, bounds.size)
        .map_err(|e| format!("创建 Wiki 视图失败: {e}"))?;
    // 立即显示原生视图: 由注入的加载提示负责过渡,
    // 避免"页面还没加载完成就一直只看到启动器占位"的观感.
    webview
        .show()
        .map_err(|e| format!("显示 Wiki 视图失败: {e}"))?;
    Ok(())
}

/// 同步内容区矩形 (窗口尺寸变化 / 页面布局变化时调用)
#[tauri::command]
pub fn wiki_browser_set_bounds(
    app: AppHandle,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let Some(webview) = app.get_webview(WIKI_LABEL) else {
        return Ok(());
    };
    webview
        .set_bounds(build_bounds(x, y, width, height))
        .map_err(|e| format!("更新 Wiki 视图区域失败: {e}"))
}

/// 显示内置视图
#[tauri::command]
pub fn wiki_browser_show(app: AppHandle) -> Result<(), String> {
    if let Some(webview) = app.get_webview(WIKI_LABEL) {
        webview
            .show()
            .map_err(|e| format!("显示 Wiki 视图失败: {e}"))?;
    }
    Ok(())
}

/// 离开 Wiki 页面时隐藏, 保留 WebView 以便下次打开时秒开
#[tauri::command]
pub fn wiki_browser_hide(app: AppHandle) -> Result<(), String> {
    if let Some(webview) = app.get_webview(WIKI_LABEL) {
        webview
            .hide()
            .map_err(|e| format!("隐藏 Wiki 视图失败: {e}"))?;
    }
    Ok(())
}

/// 离开 Wiki 页面时销毁内置视图.
///
/// 相比 hide(), 直接销毁能确保子 WebView 的窗口句柄一定被移除,
/// 不会因为原生控件残留在页面之上而挡住其它标签页的点击.
#[tauri::command]
pub fn wiki_browser_close(app: AppHandle) -> Result<(), String> {
    let Some(window) = app.get_window("main") else {
        tracing::warn!("[wiki] 关闭内置视图失败: 主窗口不存在");
        return Ok(());
    };

    // 不依赖 label 精确匹配: 关闭主窗口下除主 WebView 之外的所有子 WebView.
    // 这样即使内部生成的 label 与预期不一致, 也能保证内置视图被移除,
    // 不会残留在 HTML 之上挡住其它标签页的点击.
    let main_label = window.label().to_string();
    let mut closed_any = false;
    for webview in window.webviews() {
        let label = webview.label().to_string();
        if label == main_label {
            continue;
        }
        tracing::info!("[wiki] 关闭子视图: {}", label);
        let _ = webview.hide();
        if let Err(e) = webview.close() {
            tracing::warn!("[wiki] 关闭子视图失败 {}: {}", label, e);
            let _ = webview.hide();
        }
        closed_any = true;
    }
    if !closed_any {
        tracing::debug!("[wiki] 当前没有需要关闭的内置视图");
    }
    Ok(())
}

#[tauri::command]
pub fn wiki_browser_reload(app: AppHandle) -> Result<(), String> {
    if let Some(webview) = app.get_webview(WIKI_LABEL) {
        webview
            .eval("location.reload()")
            .map_err(|e| format!("刷新 Wiki 页面失败: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub fn wiki_browser_home(app: AppHandle) -> Result<(), String> {
    if let Some(webview) = app.get_webview(WIKI_LABEL) {
        webview
            .navigate(wiki_url()?)
            .map_err(|e| format!("返回 Wiki 首页失败: {e}"))?;
    }
    Ok(())
}
