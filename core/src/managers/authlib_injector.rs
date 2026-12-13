//! authlib-injector 下载与管理
//!
//! authlib-injector 是一个 Java agent, 用于劫持 Minecraft 的 authlib 调用,
//! 将其重定向到第三方 Yggdrasil (皮肤站) 服务器, 实现皮肤/披风加载.
//!
//! 项目地址: <https://github.com/yushijinhun/authlib-injector>
//!
//! 本模块负责:
//! 1. 检查本地是否已下载 authlib-injector.jar
//! 2. 下载 authlib-injector.jar (官方源优先)
//! 3. 计算 SHA256 校验下载文件完整性
//! 4. 预取服务器元数据 (Base64 编码), 用于 -Dauthlibinjector.yggdrasil.prefetched
//!
//! 存储路径: <app_base_dir>/authlib-injector/authlib-injector.jar
//!
//! 安全约束:
//! - HTTP 请求超时 30s (项目硬约束)
//! - 下载失败清理半写入文件
//! - SHA256 校验失败拒绝使用, 重新下载

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use sha2::{Sha256, Digest};
use tracing::{info, warn, error};

use crate::utils::{get_app_base_dir, atomic_write};

/// authlib-injector 官方版本信息接口 (提供当前 artifact 直链与 SHA256)
const AUTHLIB_INJECTOR_VERSION_URL: &str = "https://authlib-injector.yushi.moe/artifact/latest.json";

/// 兜底静态下载地址 (latest.json 不可用时使用, 对应 1.2.8 构建)
const AUTHLIB_INJECTOR_OFFICIAL_URL: &str =
    "https://authlib-injector.yushi.moe/artifact/56/authlib-injector-1.2.8.jar";

/// BMCLAPI 镜像兜底地址 (与官方同一 artifact 路径)
const AUTHLIB_INJECTOR_BMCLAPI_URL: &str =
    "https://bmclapi2.bangbang93.com/mirrors/authlib-injector/artifact/56/authlib-injector-1.2.8.jar";

/// authlib-injector 存储子目录名
const AUTHLIB_INJECTOR_DIR: &str = "authlib-injector";

/// authlib-injector.jar 文件名
const AUTHLIB_INJECTOR_JAR: &str = "authlib-injector.jar";

/// authlib-injector 版本文件 (记录当前下载的版本号)
const AUTHLIB_INJECTOR_VERSION_FILE: &str = "version.txt";

/// 下载失败最大重试次数
const MAX_DOWNLOAD_RETRIES: u32 = 3;

/// 获取 authlib-injector 目录路径
pub fn get_authlib_injector_dir() -> PathBuf {
    let dir = get_app_base_dir().join(AUTHLIB_INJECTOR_DIR);
    fs::create_dir_all(&dir).ok();
    dir
}

/// 获取 authlib-injector.jar 完整路径
pub fn get_authlib_injector_jar_path() -> PathBuf {
    get_authlib_injector_dir().join(AUTHLIB_INJECTOR_JAR)
}

/// 检查本地是否已下载 authlib-injector.jar 且非空
pub fn is_authlib_injector_installed() -> bool {
    let path = get_authlib_injector_jar_path();
    path.exists() && path.is_file() && path.metadata().map(|m| m.len() > 0).unwrap_or(false)
}

/// 计算 SHA256 (16 进制小写)
fn compute_sha256(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// 下载文件 (HTTP, 30s 超时)
async fn download_file(
    http_client: &reqwest::Client,
    url: &str,
) -> Result<Vec<u8>, String> {
    info!("[AuthlibInjector] 开始下载: {}", url);
    let resp = http_client
        .get(url)
        .send()
        .await
        .map_err(|e| {
            error!("[AuthlibInjector] 下载失败: {}", e);
            format!("下载失败: {}", e)
        })?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("下载失败 (HTTP {})", status));
    }

    let bytes = resp.bytes().await
        .map_err(|e| format!("读取响应体失败: {}", e))?;

    info!("[AuthlibInjector] 下载完成: {} 字节", bytes.len());
    Ok(bytes.to_vec())
}

/// 写入 authlib-injector.jar 到本地 (原子写入)
fn write_jar_to_disk(bytes: &[u8]) -> Result<PathBuf, String> {
    let jar_path = get_authlib_injector_jar_path();
    atomic_write(&jar_path, bytes)
        .map_err(|e| {
            // 下载失败清理半写入文件 (项目硬约束)
            let _ = fs::remove_file(&jar_path);
            format!("写入 authlib-injector.jar 失败: {}", e)
        })?;
    info!("[AuthlibInjector] 已写入: {}", jar_path.display());
    Ok(jar_path)
}

/// 写入版本号文件 (记录 SHA256, 用于下次启动校验)
fn write_version_file(sha256: &str) -> Result<(), String> {
    let path = get_authlib_injector_dir().join(AUTHLIB_INJECTOR_VERSION_FILE);
    atomic_write(&path, sha256.as_bytes())
        .map_err(|e| format!("写入版本文件失败: {}", e))?;
    Ok(())
}

/// 读取已记录的 SHA256 (用于校验本地文件)
pub fn read_recorded_sha256() -> Option<String> {
    let path = get_authlib_injector_dir().join(AUTHLIB_INJECTOR_VERSION_FILE);
    fs::read_to_string(&path).ok().map(|s| s.trim().to_string())
}

/// 校验本地 jar 文件的 SHA256 是否与记录一致
pub fn verify_local_jar() -> bool {
    let jar_path = get_authlib_injector_jar_path();
    if !jar_path.exists() {
        return false;
    }
    let bytes = match fs::read(&jar_path) {
        Ok(b) => b,
        Err(e) => {
            warn!("[AuthlibInjector] 读取本地 jar 失败: {}", e);
            return false;
        }
    };
    let actual_sha = compute_sha256(&bytes);
    match read_recorded_sha256() {
        Some(expected_sha) if expected_sha == actual_sha => {
            info!("[AuthlibInjector] 本地 jar SHA256 校验通过");
            true
        }
        Some(expected_sha) => {
            warn!(
                "[AuthlibInjector] 本地 jar SHA256 不匹配 (期望: {}, 实际: {}), 需重新下载",
                expected_sha, actual_sha
            );
            false
        }
        None => {
            // 没有版本文件, 假定有效 (兼容旧版)
            warn!("[AuthlibInjector] 缺少版本文件, 跳过 SHA256 校验");
            true
        }
    }
}

/// 从官方接口获取最新版本信息和 SHA256
async fn fetch_latest_version_info(
    http_client: &reqwest::Client,
) -> Result<(String, String), String> {
    info!("[AuthlibInjector] 获取最新版本信息: {}", AUTHLIB_INJECTOR_VERSION_URL);

    let resp = http_client
        .get(AUTHLIB_INJECTOR_VERSION_URL)
        .send()
        .await
        .map_err(|e| format!("获取版本信息失败: {}", e))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("获取版本信息失败 (HTTP {})", status));
    }

    let body = resp.text().await.map_err(|e| format!("读取版本信息响应失败: {}", e))?;

    let value: serde_json::Value = serde_json::from_str(&body)
        .map_err(|e| format!("版本信息 JSON 解析失败: {}", e))?;

    // 从 latest.json 中提取 download_url 和 sha256
    // latest.json 格式: { "version": "...", "download_url": "...", "checksums": { "sha256": "..." } }
    let download_url = value.get("download_url")
        .or_else(|| value.get("downloadUrl"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "版本信息缺少 download_url 字段".to_string())?
        .to_string();

    let sha256 = value.get("checksums")
        .or_else(|| value.get("checksum"))
        .and_then(|v| v.get("sha256").or_else(|| v.get("SHA256")))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_default();

    info!("[AuthlibInjector] 最新版本信息: download_url={}, sha256={}", download_url, if sha256.is_empty() { "无" } else { &sha256 });
    Ok((download_url, sha256))
}

/// 带重试的下载逻辑
async fn download_with_retry(
    http_client: &reqwest::Client,
    url: &str,
    expected_sha256: Option<&str>,
) -> Result<Vec<u8>, String> {
    let mut last_error = String::new();
    for attempt in 1..=MAX_DOWNLOAD_RETRIES {
        if attempt > 1 {
            info!("[AuthlibInjector] 第 {}/{} 次重试下载...", attempt, MAX_DOWNLOAD_RETRIES);
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }

        match download_file(http_client, url).await {
            Ok(bytes) => {
                // 验证大小 (至少 50KB)
                if bytes.len() < 50 * 1024 {
                    last_error = format!("下载文件大小异常 ({} 字节)", bytes.len());
                    warn!("[AuthlibInjector] {} (尝试 {}/{})", last_error, attempt, MAX_DOWNLOAD_RETRIES);
                    continue;
                }

                // 如果提供了期望 SHA256, 校验下载内容
                if let Some(expected) = expected_sha256 {
                    if !expected.is_empty() {
                        let actual = compute_sha256(&bytes);
                        if actual != expected {
                            last_error = format!(
                                "SHA256 不匹配 (期望: {}, 实际: {})",
                                expected, actual
                            );
                            warn!("[AuthlibInjector] {} (尝试 {}/{})", last_error, attempt, MAX_DOWNLOAD_RETRIES);
                            continue;
                        }
                    }
                }

                info!("[AuthlibInjector] 下载成功 (尝试 {})", attempt);
                return Ok(bytes);
            }
            Err(e) => {
                last_error = e;
                warn!("[AuthlibInjector] 下载失败: {} (尝试 {}/{})", last_error, attempt, MAX_DOWNLOAD_RETRIES);
            }
        }
    }
    Err(format!("下载失败, 已重试 {} 次: {}", MAX_DOWNLOAD_RETRIES, last_error))
}

/// 后台异步检查 authlib-injector 更新
///
/// 请求官方更新接口获取最新版本信息, 与本地 SHA256 比较,
/// 不匹配时静默下载新版文件. 下载完成二次校验哈希, 校验失败自动重试.
/// 所有错误仅记录日志, 不向外传播 (不阻塞游戏启动).
pub async fn background_check_update() {
    info!("[AuthlibInjector] 开始后台异步更新检查...");

    if !is_authlib_injector_installed() {
        info!("[AuthlibInjector] 本地未安装, 由 ensure_installed 处理下载");
        return;
    }

    let http_client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            warn!("[AuthlibInjector] 创建 HTTP 客户端失败: {}", e);
            return;
        }
    };

    // 获取最新版本信息
    let (download_url, expected_sha256) = match fetch_latest_version_info(&http_client).await {
        Ok(info) => info,
        Err(e) => {
            warn!("[AuthlibInjector] 获取最新版本信息失败: {} (跳过更新)", e);
            return;
        }
    };

    // 如果本地已安装且 SHA256 匹配最新版本, 无需更新
    if !expected_sha256.is_empty() {
        let local_bytes = match std::fs::read(get_authlib_injector_jar_path()) {
            Ok(b) => b,
            Err(e) => {
                warn!("[AuthlibInjector] 读取本地 jar 失败: {} (将重新下载)", e);
                // 继续下载流程
                let _ = download_and_install(&http_client, &download_url, Some(&expected_sha256)).await;
                return;
            }
        };
        let local_sha = compute_sha256(&local_bytes);
        if local_sha == expected_sha256 {
            info!("[AuthlibInjector] 本地已是最新版本 (SHA256={})", local_sha);
            return;
        }
        info!("[AuthlibInjector] 检测到新版本: 本地 SHA256={}, 最新={}, 开始更新", local_sha, expected_sha256);
    } else {
        info!("[AuthlibInjector] 无 SHA256 信息, 直接下载最新版替换本地文件");
    }

    // 下载并安装最新版
    let result = download_and_install(&http_client, &download_url, Some(&expected_sha256)).await;
    match result {
        Ok(_) => info!("[AuthlibInjector] 后台更新完成"),
        Err(e) => warn!("[AuthlibInjector] 后台更新失败: {} (保留本地版本)", e),
    }
}

/// 下载并安装 authlib-injector.jar (带重试)
async fn download_and_install(
    http_client: &reqwest::Client,
    url: &str,
    expected_sha256: Option<&str>,
) -> Result<PathBuf, String> {
    let bytes = download_with_retry(http_client, url, expected_sha256).await?;

    // 计算 SHA256 (用于版本文件)
    let sha256 = compute_sha256(&bytes);

    // 写入磁盘
    let jar_path = write_jar_to_disk(&bytes)?;
    write_version_file(&sha256)?;

    info!(
        "[AuthlibInjector] 安装成功: {} (SHA256={})",
        jar_path.display(),
        sha256
    );
    Ok(jar_path)
}

/// 确保 authlib-injector.jar 已安装, 未安装或校验失败时下载 (带重试)
///
/// 返回: jar 文件完整路径
pub async fn ensure_installed() -> Result<PathBuf, String> {
    // 已安装且校验通过, 直接返回路径
    if is_authlib_injector_installed() && verify_local_jar() {
        let path = get_authlib_injector_jar_path();
        info!("[AuthlibInjector] 本地已安装且校验通过: {}", path.display());
        return Ok(path);
    }

    // 创建 HTTP 客户端 (30s 超时)
    let http_client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))?;

    // 候选下载地址: 优先 latest.json 动态直链 (BMCLAPI 镜像在前), 再回退到静态地址
    let mut candidates: Vec<(String, Option<String>)> = Vec::new();
    match fetch_latest_version_info(&http_client).await {
        Ok((download_url, sha256)) => {
            let expected = if sha256.is_empty() { None } else { Some(sha256) };
            let mirror = download_url.replace(
                "https://authlib-injector.yushi.moe",
                "https://bmclapi2.bangbang93.com/mirrors/authlib-injector",
            );
            if mirror != download_url {
                candidates.push((mirror, expected.clone()));
            }
            candidates.push((download_url, expected));
        }
        Err(e) => {
            warn!("[AuthlibInjector] 获取版本信息失败, 使用静态地址: {}", e);
        }
    }
    candidates.push((AUTHLIB_INJECTOR_OFFICIAL_URL.to_string(), None));
    candidates.push((AUTHLIB_INJECTOR_BMCLAPI_URL.to_string(), None));

    let mut last_error = String::new();
    for (url, expected_sha) in candidates {
        match download_with_retry(&http_client, &url, expected_sha.as_deref()).await {
            Ok(bytes) => {
                let sha256 = compute_sha256(&bytes);
                let jar_path = write_jar_to_disk(&bytes)?;
                write_version_file(&sha256)?;
                info!(
                    "[AuthlibInjector] 安装成功: {} (源: {}, SHA256={})",
                    jar_path.display(),
                    url,
                    sha256
                );
                return Ok(jar_path);
            }
            Err(e) => {
                warn!("[AuthlibInjector] 从 {} 下载失败: {}", url, e);
                last_error = e;
            }
        }
    }

    Err(format!("authlib-injector 下载失败: {}", last_error))
}

/// 预取服务器元数据, 生成 -Dauthlibinjector.yggdrasil.prefetched 参数值
///
/// 参数值是服务器元数据 JSON 的 Base64 编码, 用于 authlib-injector 跳过运行时获取元数据.
pub async fn prefetch_server_metadata(
    http_client: &reqwest::Client,
    server_url: &str,
) -> Result<String, String> {
    use base64::Engine as _;
    let base = crate::auth::yggdrasil::normalize_server_url(server_url)?;
    info!("[AuthlibInjector] 预取服务器元数据: {}", base);

    let resp = http_client
        .get(&base)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("预取元数据失败: {}", e))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("预取元数据失败 (HTTP {})", status));
    }

    let body = resp.text().await
        .map_err(|e| format!("读取元数据响应失败: {}", e))?;

    // 验证 JSON 合法性
    let _: serde_json::Value = serde_json::from_str(&body)
        .map_err(|e| format!("服务器元数据不是合法 JSON: {}", e))?;

    // Base64 编码 (无换行, 标准 base64)
    let encoded = base64::engine::general_purpose::STANDARD.encode(body.as_bytes());
    info!(
        "[AuthlibInjector] 预取元数据成功: 原始 {} 字节, 编码后 {} 字节",
        body.len(),
        encoded.len()
    );
    Ok(encoded)
}

/// 构建 authlib-injector 的 JVM 参数
///
/// # 参数
/// * `jar_path` - authlib-injector.jar 完整路径
/// * `prefetched` - 预取的服务器元数据 (Base64), None 时 authlib-injector 运行时获取
pub fn build_authlib_injector_jvm_args(
    jar_path: &Path,
    prefetched: Option<&str>,
) -> Vec<String> {
    let mut args = Vec::new();
    args.push(format!("-javaagent:{}", jar_path.to_string_lossy()));
    if let Some(prefetched) = prefetched {
        args.push(format!(
            "-Dauthlibinjector.yggdrasil.prefetched={}",
            prefetched
        ));
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_sha256() {
        let data = b"hello world";
        let hash = compute_sha256(data);
        assert_eq!(hash, "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9");
    }

    #[test]
    fn test_jar_path_under_app_dir() {
        let path = get_authlib_injector_jar_path();
        assert!(path.starts_with(get_app_base_dir()));
        assert!(path.ends_with(AUTHLIB_INJECTOR_JAR));
    }

    #[test]
    fn test_build_jvm_args_without_prefetched() {
        let path = PathBuf::from("/tmp/authlib-injector.jar");
        let args = build_authlib_injector_jvm_args(&path, None);
        assert_eq!(args, vec!["-javaagent:/tmp/authlib-injector.jar"]);
    }

    #[test]
    fn test_build_jvm_args_with_prefetched() {
        let path = PathBuf::from("/tmp/authlib-injector.jar");
        let args = build_authlib_injector_jvm_args(&path, Some("abc123"));
        assert_eq!(
            args,
            vec![
                "-javaagent:/tmp/authlib-injector.jar",
                "-Dauthlibinjector.yggdrasil.prefetched=abc123"
            ]
        );
    }
}
