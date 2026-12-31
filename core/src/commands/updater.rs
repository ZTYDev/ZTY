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
    pub digest: Option<String>,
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
    if !is_valid_repo(&repo) {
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
                    let digest = asset
                        .get("digest")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    Some(UpdateAsset { name, url, size, digest })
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

fn is_valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(owner), Some(name), None) => {
            !owner.is_empty()
                && !name.is_empty()
                && owner
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        }
        _ => false,
    }
}

const UPDATE_ALLOWED_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

fn is_allowed_update_url(url: &url::Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    match url.host_str() {
        Some(host) => UPDATE_ALLOWED_HOSTS
            .iter()
            .any(|allowed| host.eq_ignore_ascii_case(allowed)),
        None => false,
    }
}

/// 下载更新安装包到下载目录, 返回保存路径。
///
/// 由用户显式点击触发; 不会自动执行安装包。
#[tauri::command]
pub async fn download_launcher_update(
    url: String,
    file_name: String,
    expected_sha256: Option<String>,
    expected_size: Option<u64>,
) -> Result<String, String> {
    use futures_util::StreamExt;
    use sha2::{Digest, Sha256};
    use std::io::Write;
    const MAX_UPDATE_BYTES: u64 = 300 * 1024 * 1024;

    let parsed = url::Url::parse(&url).map_err(|_| "下载地址格式无效".to_string())?;
    if !is_allowed_update_url(&parsed) {
        return Err("下载地址必须来自 GitHub 官方发布域名 (HTTPS)".to_string());
    }
    crate::utils::validate_file_name(&file_name)?;
    let lower_name = file_name.to_ascii_lowercase();
    if !(lower_name.ends_with(".exe") || lower_name.ends_with(".msi")) {
        return Err("安装包文件名只允许 .exe 或 .msi 后缀".to_string());
    }
    let expected_digest = expected_sha256
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .map(|s| {
            s.strip_prefix("sha256:")
                .map(|v| v.to_string())
                .unwrap_or(s)
        })
        .filter(|s| !s.is_empty());
    if let Some(digest) = &expected_digest {
        if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("更新包 SHA-256 摘要格式无效".to_string());
        }
    }

    let download_dir = crate::utils::get_app_base_dir().join("downloads");
    tokio::fs::create_dir_all(&download_dir)
        .await
        .map_err(|e| format!("创建下载目录失败: {}", e))?;
    let canonical_download_dir = download_dir
        .canonicalize()
        .map_err(|e| format!("下载目录不可用: {}", e))?;
    let target = canonical_download_dir.join(&file_name);
    if target.parent() != Some(canonical_download_dir.as_path()) {
        return Err("安装包文件名不合法".to_string());
    }
    let tmp_target = canonical_download_dir.join(format!("{}.part", &file_name));

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .connect_timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))?;

    let mut current_url = parsed.clone();
    let mut response = None;
    for _ in 0..6 {
        let resp = client
            .get(current_url.clone())
            .header("User-Agent", "ZTY-Launcher")
            .header("Accept", "application/octet-stream")
            .send()
            .await
            .map_err(|e| format!("下载更新失败: {}", e))?;
        let status = resp.status();
        if status.is_redirection() {
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "更新地址重定向缺少 Location".to_string())?;
            let next = current_url
                .join(location)
                .map_err(|_| "更新地址重定向目标无效".to_string())?;
            if !is_allowed_update_url(&next) {
                return Err(format!(
                    "更新地址重定向到不允许的域名: {}",
                    next.host_str().unwrap_or("unknown")
                ));
            }
            current_url = next;
            continue;
        }
        response = Some(resp);
        break;
    }
    let response = response.ok_or_else(|| "更新地址重定向次数过多".to_string())?;
    if !response.status().is_success() {
        return Err(format!("下载更新返回 HTTP {}", response.status()));
    }
    if let Some(len) = response.content_length() {
        if len > MAX_UPDATE_BYTES {
            return Err(format!(
                "更新包过大 ({} 字节)，超过 300 MB 上限",
                len
            ));
        }
        if let Some(expected) = expected_size {
            if expected > 0 && len != expected {
                return Err(format!(
                    "更新包大小不一致: 期望 {} 字节，实际 {} 字节",
                    expected, len
                ));
            }
        }
    }

    let mut file =
        std::fs::File::create(&tmp_target).map_err(|e| format!("创建更新文件失败: {}", e))?;
    let mut stream = response.bytes_stream();
    let mut hasher = Sha256::new();
    let mut written: u64 = 0;
    let write_result: Result<(), String> = async {
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| format!("读取更新文件失败: {}", e))?;
            written += chunk.len() as u64;
            if written > MAX_UPDATE_BYTES {
                return Err("更新包过大，超过 300 MB 上限".to_string());
            }
            hasher.update(&chunk);
            file.write_all(&chunk)
                .map_err(|e| format!("保存更新文件失败: {}", e))?;
        }
        file.flush().map_err(|e| format!("保存更新文件失败: {}", e))?;
        Ok(())
    }
    .await;
    if let Err(e) = write_result {
        drop(file);
        let _ = std::fs::remove_file(&tmp_target);
        return Err(e);
    }
    let actual_sha256: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect();
    if let Some(expected) = &expected_size {
        if *expected > 0 && written != *expected {
            let _ = std::fs::remove_file(&tmp_target);
            return Err(format!(
                "更新包大小校验失败: 期望 {} 字节，实际 {} 字节",
                expected, written
            ));
        }
    }
    if let Some(digest) = &expected_digest {
        if &actual_sha256 != digest {
            let _ = std::fs::remove_file(&tmp_target);
            return Err("更新包 SHA-256 校验失败，已删除临时文件".to_string());
        }
    }
    if target.exists() {
        let _ = std::fs::remove_file(&target);
    }
    std::fs::rename(&tmp_target, &target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_target);
        format!("保存更新文件失败: {}", e)
    })?;

    warn!("更新安装包已保存: {:?}", target);
    Ok(target.to_string_lossy().into_owned())
}
