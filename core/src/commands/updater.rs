//! 启动器自动更新检查。
//!
//! 更新源来自「设置 → 更新」中的 GitHub 仓库 (`owner/repo`)。
//! 只做检查与提示, 不自动替换正在运行的程序: 用户点击「前往下载」后
//! 在浏览器中打开 Release 页面, 由安装包完成覆盖安装, 避免热更新失败导致启动器损坏。

use serde::Serialize;
use tauri::{Manager, State};
use tracing::{info, warn};

#[derive(Debug, Serialize)]
pub struct UpdateAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Serialize)]
pub struct UpdateInfo {
    /// 是否配置了更新源
    pub configured: bool,
    /// 当前启动器版本
    pub current_version: String,
    /// 最新版本号 (已去掉 v 前缀)
    pub latest_version: Option<String>,
    /// 是否存在更新
    pub has_update: bool,
    pub name: Option<String>,
    pub notes: Option<String>,
    /// Release 页面地址
    pub page_url: Option<String>,
    pub assets: Vec<UpdateAsset>,
}

/// 版本号比较: 按点分段逐段比较数字部分, 非数字字符忽略。
fn version_is_newer(latest: &str, current: &str) -> bool {
    let parse = |value: &str| -> Vec<u64> {
        value
            .trim()
            .trim_start_matches(|c: char| c == 'v' || c == 'V')
            .split('.')
            .map(|part| {
                let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
                digits.parse::<u64>().unwrap_or(0)
            })
            .collect()
    };
    let latest = parse(latest);
    let current = parse(current);
    let len = latest.len().max(current.len());
    for index in 0..len {
        let l = latest.get(index).copied().unwrap_or(0);
        let c = current.get(index).copied().unwrap_or(0);
        if l != c {
            return l > c;
        }
    }
    false
}

/// 检查启动器更新。
///
/// 未配置 `ui.updateRepo` 时返回 `configured = false`, 前端据此提示用户填写仓库。
#[tauri::command]
pub async fn check_launcher_update(
    app: tauri::AppHandle,
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<UpdateInfo, String> {
    let repo = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .ui
        .update_repo
        .trim()
        .to_string();

    let current_version = app.package_info().version.to_string();

    if repo.is_empty() {
        return Ok(UpdateInfo {
            configured: false,
            current_version,
            latest_version: None,
            has_update: false,
            name: None,
            notes: None,
            page_url: None,
            assets: Vec::new(),
        });
    }

    // 只接受 owner/repo, 防止被写入任意 URL
    if !repo.contains('/') || repo.contains(char::is_whitespace) {
        return Err("更新源格式应为 owner/repo".to_string());
    }

    let url = format!("https://api.github.com/repos/{}/releases/latest", repo);
    info!("检查启动器更新: {}", url);

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))?;

    let response = client
        .get(&url)
        .header("User-Agent", "ZTY-Launcher")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("请求更新源失败: {}", e))?;

    if !response.status().is_success() {
        // 仓库还没有发布任何 Release 时 GitHub 返回 404, 这不算错误
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(UpdateInfo {
                configured: true,
                current_version,
                latest_version: None,
                has_update: false,
                name: None,
                notes: None,
                page_url: Some(format!("https://github.com/{}/releases", repo)),
                assets: Vec::new(),
            });
        }
        return Err(format!("更新源返回 HTTP {}", response.status()));
    }

    let data: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("解析更新信息失败: {}", e))?;

    let tag = data
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let latest_version = tag
        .trim_start_matches(|c: char| c == 'v' || c == 'V')
        .to_string();
    let has_update = !latest_version.is_empty() && version_is_newer(&latest_version, &current_version);

    let assets = data
        .get("assets")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|asset| {
                    let name = asset.get("name")?.as_str()?.to_string();
                    let url = asset.get("browser_download_url")?.as_str()?.to_string();
                    let size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                    Some(UpdateAsset { name, url, size })
                })
                .collect()
        })
        .unwrap_or_default();

    info!(
        "更新检查完成: current={}, latest={}, has_update={}",
        current_version, latest_version, has_update
    );

    Ok(UpdateInfo {
        configured: true,
        current_version,
        latest_version: if latest_version.is_empty() {
            None
        } else {
            Some(latest_version)
        },
        has_update,
        name: data.get("name").and_then(|v| v.as_str()).map(|s| s.to_string()),
        notes: data
            .get("body")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        page_url: data
            .get("html_url")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        assets,
    })
}

/// 下载更新安装包到下载目录, 返回保存路径。
///
/// 由用户显式点击触发; 不会自动执行安装包。
#[tauri::command]
pub async fn download_launcher_update(
    url: String,
    file_name: String,
) -> Result<String, String> {
    if !url.starts_with("https://") {
        return Err("下载地址必须是 HTTPS".to_string());
    }
    let safe_name = file_name.replace(
        |c: char| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'),
        "_",
    );
    if safe_name.trim().is_empty() {
        return Err("安装包文件名不合法".to_string());
    }

    let download_dir = crate::utils::get_app_base_dir().join("downloads");
    tokio::fs::create_dir_all(&download_dir)
        .await
        .map_err(|e| format!("创建下载目录失败: {}", e))?;
    let target = download_dir.join(&safe_name);

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))?;
    let response = client
        .get(&url)
        .header("User-Agent", "ZTY-Launcher")
        .send()
        .await
        .map_err(|e| format!("下载更新失败: {}", e))?;
    if !response.status().is_success() {
        return Err(format!("下载更新返回 HTTP {}", response.status()));
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("读取更新文件失败: {}", e))?;
    tokio::fs::write(&target, &bytes)
        .await
        .map_err(|e| format!("保存更新文件失败: {}", e))?;

    warn!("更新安装包已保存: {:?}", target);
    Ok(target.to_string_lossy().into_owned())
}
