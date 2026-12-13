use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tracing::{error, info, warn};

/// GitHub 镜像加速源配置
///
/// 支持不同的 URL 拼接方式，未来可扩展更多加速源。
/// 所有镜像源都遵循相同的路径前缀拼接约定: mirror_base + "/" + github_url
#[derive(Debug, Clone)]
pub struct GhMirror {
    pub name: &'static str,
    pub base_url: &'static str,
}

impl GhMirror {
    /// 将 GitHub URL 转换为加速镜像 URL
    pub fn build_url(&self, github_url: &str) -> String {
        format!("{}{}", self.base_url, github_url)
    }
}

/// 默认 GitHub 加速源列表（按优先级排序）
pub fn default_gh_mirrors() -> Vec<GhMirror> {
    vec![
        GhMirror { name: "ghproxy", base_url: "https://ghproxy.com/" },
        GhMirror { name: "ghfast", base_url: "https://ghfast.top/" },
        GhMirror { name: "99wrt", base_url: "https://gh.99wrt.com/" },
    ]
}

/// 检查 URL 是否已经是国内加速源（避免重复加速）
fn is_domestic_mirror_url(url: &str) -> bool {
    url.contains("tuna.tsinghua")
        || url.contains("huaweicloud")
        || url.contains("mirrors.")
        || url.contains("ghproxy")
        || url.contains("ghfast")
        || url.contains("99wrt")
}

/// 为 GitHub URL 生成加速下载列表（加速源在前，官方源在后）
fn build_github_download_urls(github_url: &str) -> Vec<String> {
    let mirrors = default_gh_mirrors();
    let mut urls = Vec::with_capacity(mirrors.len() + 1);
    for m in &mirrors {
        urls.push(m.build_url(github_url));
    }
    urls.push(github_url.to_string());
    urls
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum JavaDistribution {
    #[serde(rename = "temurin")]
    Temurin,
    #[serde(rename = "mojang")]
    Mojang,
    #[serde(rename = "liberica")]
    Liberica,
    #[serde(rename = "zulu")]
    Zulu,
    #[serde(rename = "corretto")]
    Corretto,
}

impl std::fmt::Display for JavaDistribution {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JavaDistribution::Temurin => write!(f, "temurin"),
            JavaDistribution::Mojang => write!(f, "mojang"),
            JavaDistribution::Liberica => write!(f, "liberica"),
            JavaDistribution::Zulu => write!(f, "zulu"),
            JavaDistribution::Corretto => write!(f, "corretto"),
        }
    }
}

impl std::str::FromStr for JavaDistribution {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "temurin" => Ok(JavaDistribution::Temurin),
            "mojang" => Ok(JavaDistribution::Mojang),
            "liberica" => Ok(JavaDistribution::Liberica),
            "zulu" => Ok(JavaDistribution::Zulu),
            "corretto" => Ok(JavaDistribution::Corretto),
            _ => Err(format!("Unknown Java distribution: {}", s)),
        }
    }
}

impl Default for JavaDistribution {
    fn default() -> Self {
        JavaDistribution::Temurin
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JavaPlatform {
    pub os: String,
    pub arch: String,
}

impl JavaPlatform {
    pub fn new() -> Self {
        let os = std::env::consts::OS.to_string();
        let arch = std::env::consts::ARCH.to_string();
        JavaPlatform { os, arch }
    }

    pub fn os_for_url(&self) -> String {
        match self.os.as_str() {
            "windows" => "windows".to_string(),
            "macos" => "mac".to_string(),
            _ => "linux".to_string(),
        }
    }

    /// Bug JD-03 修复: 返回 Adoptium/Temurin API 与文件名使用的架构短名.
    /// Adoptium API 要求 "x64"/"aarch64"/"x32", 而非原始 "x86_64".
    pub fn arch_for_adoptium(&self) -> &'static str {
        match self.arch.as_str() {
            "x86_64" | "x64" => "x64",
            "aarch64" => "aarch64",
            "x86" | "i686" => "x32",
            _ => "x64",
        }
    }
}

impl Default for JavaPlatform {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JavaDownloadInfo {
    pub download_url: String,
    pub file_name: String,
    pub file_size: i64,
    // Bug D-07 修复(方案B): 添加 SHA256 校验和字段, 下载完成后校验完整性.
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JavaDownloadProgress {
    pub version: String,
    pub distribution: String,
    pub percentage: f64,
    pub downloaded: u64,
    pub total: u64,
    /// 实时下载速度 (字节/秒)
    #[serde(default)]
    pub speed: f64,
    /// 预计剩余秒数
    #[serde(default)]
    pub eta: u64,
}

/// Java 下载速度/剩余时间估算 (指数移动平均平滑, 避免数值抖动)
#[derive(Debug)]
pub struct JavaSpeedMeter {
    last: std::time::Instant,
    last_bytes: u64,
    speed_bps: f64,
}

impl JavaSpeedMeter {
    pub fn new() -> Self {
        Self {
            last: std::time::Instant::now(),
            last_bytes: 0,
            speed_bps: 0.0,
        }
    }

    /// 传入当前累计已下载字节, 返回 (平滑速度, 预计剩余秒数)
    pub fn update(&mut self, downloaded: u64, total: u64) -> (f64, u64) {
        let elapsed = self.last.elapsed().as_secs_f64();
        if elapsed >= 0.2 {
            let delta = downloaded.saturating_sub(self.last_bytes);
            let instant = delta as f64 / elapsed;
            self.speed_bps = if self.speed_bps <= 0.0 {
                instant
            } else {
                self.speed_bps * 0.7 + instant * 0.3
            };
            self.last = std::time::Instant::now();
            self.last_bytes = downloaded;
        }
        let eta = if self.speed_bps > 0.0 && total > downloaded {
            ((total - downloaded) as f64 / self.speed_bps) as u64
        } else {
            0
        };
        (self.speed_bps, eta)
    }
}

impl Default for JavaSpeedMeter {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JavaManifest {
    pub version: String,
    pub distribution: String,
    pub platform: String,
    pub architecture: String,
    pub install_path: String,
    pub install_date: String,
    pub executable: String,
}

#[derive(Clone)]
pub struct JavaDownloader {
    pub base_path: PathBuf,
    pub java_dir: PathBuf,
    pub java_urls_cache: HashMap<String, String>,
}

impl JavaDownloader {
    pub fn new(base_path: PathBuf) -> Self {
        let java_dir = base_path.join("java");
        Self {
            base_path,
            java_dir,
            java_urls_cache: HashMap::new(),
        }
    }

    pub fn get_supported_distributions(&self) -> Vec<String> {
        vec![
            "temurin".to_string(),
            "mojang".to_string(),
            "liberica".to_string(),
            "zulu".to_string(),
            "corretto".to_string(),
        ]
    }

    #[allow(dead_code)]
    pub fn get_supported_versions(&self) -> Vec<u32> {
        vec![8, 11, 17, 21, 25]
    }

    pub fn get_current_platform(&self) -> JavaPlatform {
        JavaPlatform::new()
    }

    /// 探测 URL 的重定向目标（最多跟随 5 次），返回最终重定向 URL
    /// Bug JD-35 修复: HEAD 返回 405 (Method Not Allowed) 或失败时回退到 GET.
    async fn probe_redirect_url(url: &str) -> Option<String> {
        let client = match reqwest::Client::builder()
            .user_agent("ZestToYouLauncher/1.0")
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(10))
            .build()
        {
            Ok(c) => c,
            Err(_) => return None,
        };

        let mut current_url = url.to_string();
        for _ in 0..5 {
            // 先尝试 HEAD
            let resp_result = client.head(&current_url).send().await;
            // HEAD 不被允许 (405) 或失败时回退到 GET
            let resp = match resp_result {
                Ok(r) if r.status() == reqwest::StatusCode::METHOD_NOT_ALLOWED => {
                    match client.get(&current_url).send().await {
                        Ok(g) => g,
                        Err(_) => return None,
                    }
                }
                Ok(r) => r,
                Err(_) => {
                    // HEAD 失败也尝试 GET
                    match client.get(&current_url).send().await {
                        Ok(g) => g,
                        Err(_) => return None,
                    }
                }
            };

            let status = resp.status();
            if status.is_redirection() {
                if let Some(location) = resp.headers().get(reqwest::header::LOCATION) {
                    if let Ok(loc_str) = location.to_str() {
                        // 处理相对路径
                        if loc_str.starts_with("http") {
                            current_url = loc_str.to_string();
                        } else {
                            // 相对路径，尝试拼接
                            if let Ok(base) = reqwest::Url::parse(&current_url) {
                                if let Ok(joined) = base.join(loc_str) {
                                    current_url = joined.to_string();
                                } else {
                                    return None;
                                }
                            } else {
                                return None;
                            }
                        }
                        continue;
                    }
                }
            }
            // 非重定向状态，返回当前 URL
            return Some(current_url);
        }
        Some(current_url)
    }

    pub fn load_mirror_urls(&mut self) -> Result<(), String> {
        let mirror_file = self.base_path.join("java.txt");
        if !mirror_file.exists() {
            return Ok(());
        }

        let content = fs::read_to_string(&mirror_file)
            .map_err(|e| format!("读取 java.txt 失败: {}", e))?;

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once(':') {
                let key = key.trim().to_string();
                let value = value.trim().to_string();
                if !value.is_empty() {
                    self.java_urls_cache.insert(key, value);
                }
            }
        }

        Ok(())
    }

    fn get_mirror_url(&self, key: &str) -> Option<String> {
        self.java_urls_cache.get(key).cloned()
    }

    pub async fn get_download_info(
        &self,
        version: u32,
        distribution: &JavaDistribution,
    ) -> Result<JavaDownloadInfo, String> {
        let platform = JavaPlatform::new();
        let file_name = self.build_file_name(version, distribution, &platform);

        // === 组 -1：用户自定义镜像（最高优先级）===
        // Bug JD-31 修复: load_mirror_urls 加载的 java.txt 镜像 URL 此前从未被使用,
        // 此处在所有内置源之前优先探测用户自定义镜像.
        let mut group_custom: Vec<String> = Vec::new();
        let key = format!("{}-{}", distribution, version);
        if let Some(url) = self.get_mirror_url(&key) {
            group_custom.push(url);
        }
        let key_all = format!("all-{}", version);
        if let Some(url) = self.get_mirror_url(&key_all) {
            group_custom.push(url);
        }

        if !group_custom.is_empty() {
            info!("[Java] 组 -1 并发探测 {} 个用户自定义 URL", group_custom.len());
            if let Some((url, size)) = self.probe_urls_concurrent(&group_custom).await {
                info!("[Java] 组 -1 命中用户自定义镜像: {} (大小: {})", url, size);
                return Ok(JavaDownloadInfo {
                    download_url: url,
                    file_name: file_name.clone(),
                    file_size: size as i64,
                    sha256: None,
                });
            }
            warn!("[Java] 组 -1 用户自定义镜像未命中，继续尝试内置源...");
        }

        // === 组 0：国内镜像（最高优先级，速度最快）===
        let mut group0: Vec<String> = Vec::new();

        if *distribution == JavaDistribution::Temurin {
            // 清华镜像优先使用目录实时解析 (硬编码版本号会随时间失效返回 404)
            if let Some(url) = self.resolve_tsinghua_latest(version, &platform).await {
                info!("[Java] 清华镜像实时解析命中: {}", url);
                group0.push(url);
            } else {
                group0.extend(self.build_tsinghua_quick_urls(version, &platform));
            }
            let huawei_urls = self.build_huawei_quick_urls(version, &platform);
            group0.extend(huawei_urls);
        }

        if !group0.is_empty() {
            info!("[Java] 组 0 并发探测 {} 个 URL (国内镜像：清华 + 华为)", group0.len());
            if let Some((url, size)) = self.probe_urls_concurrent(&group0).await {
                info!("[Java] 组 0 命中国内镜像: {} (大小: {})", url, size);
                return Ok(JavaDownloadInfo {
                    download_url: url,
                    file_name: file_name.clone(),
                    file_size: size as i64,
                    sha256: None,
                });
            }
            warn!("[Java] 组 0 国内镜像未命中，继续尝试官方源...");
        }

        // === 组 1：API 动态源（优先级最高，自动获取最新版本）===
        let mut group1: Vec<String> = Vec::new();

        // 1a. Adoptium API latest（302 重定向到 GitHub release，稳定）
        if *distribution == JavaDistribution::Temurin {
            group1.push(format!(
                "https://api.adoptium.net/v3/binary/latest/{}/ga/{}/{}/jdk/hotspot/normal/eclipse?project=jdk",
                version, platform.os_for_url(), platform.arch_for_adoptium()
            ));
        }

        // 1b. Zulu latest API（Azul，全球 CDN）
        if *distribution == JavaDistribution::Zulu {
            let zulu_os = match platform.os.as_str() {
                "windows" => "win",
                "macos" => "macosx",
                _ => "linux",
            };
            let zulu_arch = match platform.arch.as_str() {
                "aarch64" => "aarch64",
                _ => "x64",
            };
            let ext = if platform.os == "windows" { "zip" } else { "tar.gz" };
            group1.push(format!(
                "https://api.azul.com/zulu/download/community/v1.0/binary/latest/?jdk_version={}&os={}&arch={}&hw_bitness=64&ext={}",
                version, zulu_os, zulu_arch, ext
            ));
        }

        // 1c. Corretto latest API（亚马逊 CDN，302 重定向）
        if let Some(url) = self.build_corretto_latest_url(version, &platform) {
            group1.push(url);
        }

        // 1d. 华为镜像（国内 CDN，速度快）—— 仅 17/21/25，华为无 Java 8/11
        if *distribution == JavaDistribution::Temurin {
            group1.extend(self.build_huawei_quick_urls(version, &platform));
        }

        // 1e. 清华镜像硬编码 releases（作为组 1 末尾的备选）
        let tsinghua_urls = self.build_tsinghua_quick_urls(version, &platform);
        group1.extend(tsinghua_urls);

        info!("[Java] 组 1 并发探测 {} 个 URL (API + 华为镜像 + 清华)", group1.len());
        if let Some((url, size)) = self.probe_urls_concurrent(&group1).await {
            info!("[Java] 组 1 命中: {} (大小: {})", url, size);
            return Ok(JavaDownloadInfo {
                download_url: url,
                file_name: file_name.clone(),
                file_size: size as i64,
                sha256: None,
            });
        }

        // === 组 2：GitHub Releases API（查询最新 release 的实际资产 URL）===
        warn!("[Java] 组 1 探测失败，尝试组 2（GitHub Releases API）...");
        if *distribution == JavaDistribution::Temurin {
            let os_str = match platform.os.as_str() {
                "windows" => "windows",
                "macos" => "mac",
                _ => "linux",
            };
            let arch_str = match platform.arch.as_str() {
                "x64" => "x64",
                "aarch64" => "aarch64",
                "x86" => "x86-32",
                _ => "x64",
            };
            let ext = if platform.os == "windows" { "zip" } else { "tar.gz" };
            let short_ext = if platform.os == "windows" { "zip" } else { "tar.gz" };

            // 尝试 GitHub API 获取最新 release 的 Windows x64 ZIP URL
            let api_url = format!(
                "https://api.github.com/repos/adoptium/temurin{}-binaries/releases/latest",
                version
            );
            info!("[Java] 查询 GitHub API: {}", api_url);

            // Bug JD-36 修复: 从环境变量读取 GitHub Token 附加到请求, 避免匿名 60 次/小时限流.
            let gh_token = std::env::var("GITHUB_TOKEN")
                .or_else(|_| std::env::var("GH_TOKEN"))
                .ok();

            let client = reqwest::Client::builder()
                .user_agent("ZestToYouLauncher/1.0")
                .timeout(Duration::from_secs(10))
                .build()
                .ok();

            if let Some(client) = client {
                let mut req = client.get(&api_url);
                if let Some(ref token) = gh_token {
                    req = req.header(reqwest::header::AUTHORIZATION, format!("Bearer {}", token));
                }
                if let Ok(resp) = req.send().await {
                    if resp.status().is_success() {
                        if let Ok(json) = resp.json::<serde_json::Value>().await {
                            let tag = json.get("tag_name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            let assets_opt = json.get("assets").and_then(|v| v.as_array());

                            // 查找匹配平台的文件名模式
                            let pattern = format!(
                                "OpenJDK{}U-jdk_{}_{}_hotspot",
                                version, arch_str, os_str
                            );
                            info!("[Java] GitHub latest tag: {}, 搜索: {}", tag, pattern);

                            if let Some(assets) = assets_opt {
                                for asset in assets {
                                    let name = asset.get("name")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("");
                                    let browser_url = asset.get("browser_download_url")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("");
                                    if name.contains(&pattern) && name.ends_with(short_ext) {
                                        info!("[Java] GitHub 命中: {}", name);
                                        // Bug D-07 修复: 从 GitHub API digest 字段提取 SHA256 校验和
                                        let sha256 = asset.get("digest")
                                            .and_then(|d| d.get("sha256"))
                                            .and_then(|v| v.as_str())
                                            .map(|s| s.to_string());
                                        return Ok(JavaDownloadInfo {
                                            download_url: browser_url.to_string(),
                                            file_name: name.to_string(),
                                            file_size: asset.get("size")
                                                .and_then(|v| v.as_i64())
                                                .unwrap_or(0),
                                            sha256,
                                        });
                                    }
                                }
                            }

                            // 如果 API 找到了 tag 但没找到匹配的 asset，尝试直接构造 URL
                            if !tag.is_empty() {
                                // Bug JD-04 修复: hotspot 后必须用下划线连接版本号, 而非点号.
                                let version_part = tag.trim_start_matches("jdk-").replace("+", "_");
                                let direct_url = format!(
                                    "https://github.com/adoptium/temurin{}-binaries/releases/download/{}/OpenJDK{}U-jdk_{}_{}_hotspot_{}.{}",
                                    version, tag, version, arch_str, os_str, version_part, ext
                                );
                                info!("[Java] 尝试 GitHub 直链: {}", direct_url);
                                if let Some(size) = self.probe_single_head(&direct_url).await {
                                    let filename = format!(
                                        "OpenJDK{}U-jdk_{}_{}_hotspot_{}.{}",
                                        version, arch_str, os_str, version_part, ext
                                    );
                                    return Ok(JavaDownloadInfo {
                                        download_url: direct_url,
                                        file_name: filename,
                                        file_size: size as i64,
                                        sha256: None,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        // === 组 3：GitHub Temurin 直链 + Liberica（已知可用版本）===
        warn!("[Java] 组 2 探测失败，尝试组 3（GitHub 直链已知版本）...");
        let mut group3: Vec<String> = Vec::new();

        if *distribution == JavaDistribution::Temurin {
            let arch = match platform.arch.as_str() {
                "x64" => "x64",
                "aarch64" => "aarch64",
                "x86" => "x86-32",
                _ => "x64",
            };
            let os = match platform.os.as_str() {
                "windows" => "windows",
                "macos" => "mac",
                _ => "linux",
            };
            let ext = if platform.os == "windows" { "zip" } else { "tar.gz" };
            // Temurin 25 使用新格式 jdk-25.0.X+Y（patch.build）
            let builds_25: Vec<(&str, &str)> = vec![
                ("25.0.3", "9"),
                ("25.0.2", "10"),
                ("25.0.1", "8"),
            ];
            for (patch, build) in builds_25 {
                let gh_url = format!(
                    "https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.{}+{}/OpenJDK25U-jdk_{}_{}_hotspot_25.{}_{}.{}",
                    patch, build, arch, os, patch, build, ext
                );
                group3.extend(build_github_download_urls(&gh_url));
            }
            // Java 8 使用特殊的 jdk8u+xxx-bxx 格式
            // Bug JD-05 修复: 文件名中 build_tag 必须移除连字符 ("8u432-b06" → "8u432b06"),
            // 但 URL 路径段保留原始 build_tag.
            let builds_8: Vec<&str> = vec!["8u432-b06", "8u422-b08", "8u412-b08"];
            for build_tag in builds_8 {
                let file_build = build_tag.replace('-', ""); // "8u432-b06" -> "8u432b06"
                let gh_url = format!(
                    "https://github.com/adoptium/temurin8-binaries/releases/download/{}/OpenJDK8U-jdk_{}_{}_hotspot_{}.{}",
                    build_tag, arch, os, file_build, ext
                );
                group3.extend(build_github_download_urls(&gh_url));
            }
            // Bug JD-06 修复: 11/17/21 必须使用完整版本号 jdk-{major}.{patch}+{build},
            // 文件名为 hotspot_{major}.{patch}_{build}, 而非 hotspot_{major}_{build}.
            let builds_other: Vec<(&str, &str)> = match version {
                21 => vec![("21.0.5", "11"), ("21.0.4", "7"), ("21.0.3", "9")],
                17 => vec![("17.0.13", "11"), ("17.0.12", "7"), ("17.0.11", "10")],
                11 => vec![("11.0.25", "9"), ("11.0.24", "8"), ("11.0.23", "9")],
                _ => vec![],
            };
            for (ver_tag, build) in builds_other {
                let gh_url = format!(
                    "https://github.com/adoptium/temurin{major}-binaries/releases/download/jdk-{ver_tag}+{build}/OpenJDK{major}U-jdk_{arch}_{os}_hotspot_{ver_tag}_{build}.{ext}",
                    major = version, ver_tag = ver_tag, build = build, arch = arch, os = os, ext = ext
                );
                group3.extend(build_github_download_urls(&gh_url));
            }
        }

        if *distribution == JavaDistribution::Liberica {
            let ext = if platform.os == "windows" { "zip" } else { "tar.gz" };
            let l_os = match platform.os.as_str() {
                "windows" => "windows",
                "macos" => "macos",
                _ => "linux",
            };
            let l_arch = match platform.arch.as_str() {
                "x64" => "amd64",
                "aarch64" => "aarch64",
                "x86" => "i686",
                _ => "amd64",
            };
            // Bug JD-07 修复: URL 必须包含完整的 build 标签后缀 (如 "21.0.6+12"),
            // 原实现只存 minor 版本号, 导致所有 Liberica URL 返回 404.
            let builds: Vec<(&str, &str)> = match version {
                25 => vec![("25.0.1", "8"), ("25.0.0", "11")],
                21 => vec![("21.0.6", "12"), ("21.0.5", "11"), ("21.0.4", "7")],
                17 => vec![("17.0.14", "10"), ("17.0.13", "11"), ("17.0.12", "7")],
                11 => vec![("11.0.26", "4"), ("11.0.25", "9"), ("11.0.24", "8")],
                8 => vec![("8u432", "b06"), ("8u422", "b08"), ("8u412", "b08")],
                _ => vec![],
            };
            for (ver, build) in builds {
                let full_tag = format!("{}+{}", ver, build); // "21.0.6+12"
                group3.push(format!(
                    "https://download.bell-sw.com/java/{}/bellsoft-jdk{}-{}-{}.{}",
                    full_tag, full_tag, l_os, l_arch, ext
                ));
            }
        }

        info!("[Java] 组 3 并发探测 {} 个 URL (GitHub 直链 + Liberica)", group3.len());
        if let Some((url, size)) = self.probe_urls_concurrent(&group3).await {
            info!("[Java] 组 3 命中: {} (大小: {})", url, size);
            return Ok(JavaDownloadInfo {
                download_url: url,
                file_name: file_name.clone(),
                file_size: size as i64,
                sha256: None,
            });
        }

        // === 最终回退：Corretto AWS latest ===
        let fallback = format!(
            "https://corretto.aws/downloads/latest/amazon-corretto-{}-{}-{}-jdk.{}",
            version,
            match platform.arch.as_str() {
                "x64" => "x64",
                "aarch64" => "aarch64",
                _ => "x64",
            },
            if platform.os == "windows" { "windows" } else { "linux" },
            if platform.os == "windows" { "zip" } else { "tar.gz" }
        );
        if let Some(size) = self.probe_single_head(&fallback).await {
            info!("[Java] 最终回退源命中: {} (大小: {})", fallback, size);
            return Ok(JavaDownloadInfo {
                download_url: fallback,
                file_name: file_name.clone(),
                file_size: size as i64,
                sha256: None,
            });
        }

        error!(
            "[Java] 所有下载源均无法访问 (version={}, distribution={})",
            version, distribution
        );
        Err(format!(
            "Java {} {} 下载失败：所有镜像源均无法访问，请检查网络或稍后重试",
            version, distribution
        ))
    }

    /// 实时解析清华 Adoptium 目录, 返回当前镜像的最新 JDK 归档直链.
    ///
    /// 硬编码版本号会随时间失效 (目录只保留最新构建), 因此优先走目录解析.
    async fn resolve_tsinghua_latest(
        &self,
        version: u32,
        platform: &JavaPlatform,
    ) -> Option<String> {
        let ext = if platform.os == "windows" { "zip" } else { "tar.gz" };
        let arch_path = match platform.arch.as_str() {
            "x86_64" | "x64" => "x64",
            "x86" | "i686" => "x32",
            "aarch64" => "aarch64",
            _ => "x64",
        };
        let os_path = match platform.os.as_str() {
            "windows" => "windows",
            "macos" => "mac",
            _ => "linux",
        };

        let dir = format!(
            "https://mirrors.tuna.tsinghua.edu.cn/Adoptium/{}/jdk/{}/{}/",
            version, arch_path, os_path
        );

        let client = reqwest::Client::builder()
            .user_agent("ZestToYouLauncher/1.0")
            .timeout(Duration::from_secs(10))
            .build()
            .ok()?;

        let html = client.get(&dir).send().await.ok()?.text().await.ok()?;

        let prefix = format!(
            "OpenJDK{}U-jdk_{}_{}_hotspot_",
            version, arch_path, os_path
        );
        let suffix = format!(".{}", ext);

        for part in html.split("href=\"") {
            let name = part.split('"').next().unwrap_or("");
            if name.starts_with(&prefix) && name.ends_with(&suffix) {
                return Some(format!("{}{}", dir, name));
            }
        }
        None
    }

    fn build_tsinghua_quick_urls(&self, version: u32, platform: &JavaPlatform) -> Vec<String> {
        let mut urls = Vec::new();
        let ext = if platform.os == "windows" { "zip" } else { "tar.gz" };
        // Bug JD-11 修复: aarch64 应映射为 "aarch64" 而非 "arm",
        // 清华 Adoptium 目录实际使用 "aarch64".
        let arch_path = match platform.arch.as_str() {
            "x86_64" | "x64" => "x64",
            "x86" | "i686" => "x32",
            "aarch64" => "aarch64",
            _ => "x64",
        };
        let os_path = match platform.os.as_str() {
            "windows" => "windows",
            "macos" => "mac",
            _ => "linux",
        };

        if version == 8 {
            // 清华已把 Java 8 迁移到 Adoptium 目录, 文件名同样使用 hotspot 格式
            let releases: Vec<&str> = vec!["8u504b01", "8u482b01", "8u462b01"];
            let base = "https://mirrors.tuna.tsinghua.edu.cn/Adoptium";
            for rel in releases {
                urls.push(format!(
                    "{}/{}/jdk/{}/{}/OpenJDK8U-jdk_{}_{}_hotspot_{}.{}",
                    base, version, arch_path, os_path, arch_path, os_path, rel, ext
                ));
            }
        } else {
            let releases: Vec<&str> = match version {
                25 => vec!["25.0.3_9", "25.0.2_7", "25.0.1_7", "25.0.0_11"],
                21 => vec!["21.0.12.1_1", "21.0.11_10", "21.0.10_7", "21.0.9_10"],
                17 => vec!["17.0.20.1_1", "17.0.19_7", "17.0.18_8", "17.0.17_10"],
                11 => vec!["11.0.32.1_1", "11.0.31_9", "11.0.30_8", "11.0.29_7"],
                _ => vec![],
            };

            let base = "https://mirrors.tuna.tsinghua.edu.cn/Adoptium";
            for rel in releases {
                urls.push(format!(
                    "{}/{}/jdk/{}/{}/OpenJDK{}U-jdk_{}_{}_hotspot_{}.{}",
                    base, version, arch_path, os_path, version, arch_path, os_path, rel, ext
                ));
            }
        }
        urls
    }

    fn build_huawei_quick_urls(&self, version: u32, platform: &JavaPlatform) -> Vec<String> {
        let mut urls = Vec::new();

        // 华为镜像仅提供 17/21/25 等较新版本, 8 与 11 无对应目录
        if !matches!(version, 17 | 21 | 25) {
            return urls;
        }

        // 华为 openjdk 目录的实际结构:
        //   https://mirrors.huaweicloud.com/openjdk/{major}/openjdk-{major}_{os}-{arch}_bin.{ext}
        let ext = if platform.os == "windows" { "zip" } else { "tar.gz" };
        let os_str = match platform.os.as_str() {
            "windows" => "windows",
            "macos" => "macos",
            _ => "linux",
        };
        let arch_str = match platform.arch.as_str() {
            "x86_64" | "x64" => "x64",
            "aarch64" => "aarch64",
            "x86" | "i686" => "x32",
            _ => "x64",
        };

        urls.push(format!(
            "https://mirrors.huaweicloud.com/openjdk/{}/openjdk-{}_{}-{}_bin.{}",
            version, version, os_str, arch_str, ext
        ));
        urls
    }

    fn build_corretto_latest_url(&self, version: u32, platform: &JavaPlatform) -> Option<String> {
        let ext = if platform.os == "windows" { "zip" } else { "tar.gz" };
        let arch = match platform.arch.as_str() {
            "x64" => "x64",
            "aarch64" => "aarch64",
            "x86" => "x86",
            _ => "x64",
        };
        // Bug JD-12 修复: 增加 macOS 分支, 原代码将 macOS 落入 _ => return None.
        let os = match platform.os.as_str() {
            "windows" => "windows",
            "linux" => "linux",
            "macos" => "macos",
            _ => return None,
        };
        Some(format!(
            "https://corretto.aws/downloads/latest/amazon-corretto-{}-{}-{}-jdk.{}",
            version, arch, os, ext
        ))
    }

    async fn probe_urls_concurrent(&self, urls: &[String]) -> Option<(String, u64)> {
        if urls.is_empty() {
            return None;
        }

        let client = reqwest::Client::builder()
            .user_agent("ZestToYouLauncher/1.0")
            .timeout(Duration::from_secs(8))
            .build()
            .ok()?;

        let client = std::sync::Arc::new(client);
        // Bug JD-24 修复: 使用 CancellationToken 在首个成功后取消其余任务, 避免浪费带宽.
        let cancel = tokio_util::sync::CancellationToken::new();

        let mut handles = Vec::with_capacity(urls.len());
        for url in urls.iter().cloned() {
            let c = client.clone();
            let cancel = cancel.clone();
            handles.push(tokio::spawn(async move {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => None,
                    res = async {
                        if let Some(size) = Self::probe_single_head_impl(&c, &url).await {
                            Some((url, size))
                        } else {
                            None
                        }
                    } => res,
                }
            }));
        }

        // 并发等待，任一成功即取消其余
        let mut result: Option<(String, u64)> = None;
        for handle in handles {
            match handle.await {
                Ok(Some((url, size))) => {
                    if result.is_none() {
                        cancel.cancel();
                        result = Some((url, size));
                    }
                }
                _ => {}
            }
        }
        result
    }

    async fn probe_single_head(&self, url: &str) -> Option<u64> {
        let client = reqwest::Client::builder()
            .user_agent("ZestToYouLauncher/1.0")
            .timeout(Duration::from_secs(10))
            .build()
            .ok()?;
        Self::probe_single_head_impl(&client, url).await
    }

    async fn probe_single_head_impl(client: &reqwest::Client, url: &str) -> Option<u64> {
        // Bug JD-19 修复: 无 content-length 的响应不应返回 Some(0),
        // 否则会被误判为有效 URL. HEAD 成功但无 size 时返回 None 让探测继续.
        if let Ok(resp) = client.head(url).send().await {
            if resp.status().is_success() {
                if let Some(size) = resp.content_length() {
                    if size > 0 {
                        return Some(size);
                    }
                }
                // HEAD 成功但无 content-length, 不能确信有效性, 继续尝试 GET
            }
        }
        // HEAD 失败或无 content-length, 尝试 GET
        if let Ok(resp) = client.get(url).send().await {
            if resp.status().is_success() {
                if let Some(size) = resp.content_length() {
                    if size > 0 {
                        return Some(size);
                    }
                }
                // GET 成功但无 content-length: 返回 1 标记"可达但大小未知",
                // 调用方在所有源都无真实 size 时可接受此标记.
                return Some(1);
            }
        }
        None
    }

    fn build_file_name(
        &self,
        version: u32,
        distribution: &JavaDistribution,
        platform: &JavaPlatform,
    ) -> String {
        let ext = if platform.os == "windows" { "zip" } else { "tar.gz" };
        format!(
            "{}-jdk{}-{}-{}.{}",
            distribution, version, platform.os, platform.arch, ext
        )
    }

    pub fn get_install_dir(&self, version: u32, distribution: &JavaDistribution) -> PathBuf {
        let platform = JavaPlatform::new();
        self.java_dir.join(format!(
            "{}-{}-{}",
            distribution, version, platform.arch
        ))
    }

    pub async fn download_java(
        &self,
        _version: u32,
        _distribution: &JavaDistribution,
        url: &str,
        file_name: &str,
        expected_size: i64,
        // Bug D-07 修复(方案B): 接收 SHA256 校验和, 下载完成后校验完整性.
        expected_sha256: Option<&str>,
        progress_callback: Box<dyn Fn(f64, u64, u64) + Send + Sync>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<PathBuf, String> {
        let downloads_dir = self.base_path.join("downloads");
        fs::create_dir_all(&downloads_dir)
            .map_err(|e| format!("创建下载目录失败: {}", e))?;

        let file_path = downloads_dir.join(file_name);
        // 转为 Arc 以便分片任务并发持有进度回调
        let progress_callback: Arc<dyn Fn(f64, u64, u64) + Send + Sync> = progress_callback.into();

        // Bug D-07 修复: 若文件已存在且 SHA256 校验通过, 跳过下载.
        // Bug JD-17 修复: 无 expected_size 时引入最小阈值, 防止残留的小文件被误判为有效.
        // Bug JD-27 修复: SHA256 比较改为大小写不敏感 (外部可能提供大写).
        const MIN_VALID_JDK_SIZE: u64 = 20 * 1024 * 1024; // 20MB, 任何完整 JDK 都应超过此值
        if file_path.exists() {
            let actual_size = fs::metadata(&file_path).map(|m| m.len()).unwrap_or(0);
            let size_ok = if expected_size > 0 {
                actual_size == expected_size as u64
            } else {
                actual_size >= MIN_VALID_JDK_SIZE
            };
            if size_ok {
                if let Some(expected) = expected_sha256 {
                    match Self::compute_sha256(&file_path).await {
                        Ok(actual) if actual.eq_ignore_ascii_case(expected) => {
                            info!("[Java] 已存在文件 SHA256 校验通过, 跳过下载: {:?}", file_path);
                            return Ok(file_path);
                        }
                        Ok(_) => {
                            info!("[Java] 已存在文件 SHA256 不匹配, 重新下载");
                            let _ = fs::remove_file(&file_path);
                        }
                        Err(e) => {
                            warn!("[Java] 计算已存在文件 SHA256 失败: {}, 重新下载", e);
                            let _ = fs::remove_file(&file_path);
                        }
                    }
                } else {
                    // Bug: 无 SHA256 时只校验大小, 若上次下载中途断流, 文件被预分配到完整大小
                    // 但内容含空洞, 解压会报 "Could not find EOCD". 这里补一次归档有效性校验.
                    match Self::validate_archive_async(&file_path, file_name).await {
                        Ok(()) => {
                            info!("[Java] 已存在文件大小 {} 字节，跳过下载", actual_size);
                            return Ok(file_path);
                        }
                        Err(e) => {
                            warn!("[Java] 已存在归档不可用 ({}), 删除后重新下载", e);
                            let _ = fs::remove_file(&file_path);
                        }
                    }
                }
            } else {
                info!("[Java] 已存在文件大小 {} 不符（期望 {}），重新下载", actual_size, expected_size);
                let _ = fs::remove_file(&file_path);
            }
        }

        // 构建下载 URL 列表：
        // 如果是 GitHub URL，优先尝试国内加速源
        // 其他 URL 先直接尝试，如果失败会自动检测是否 GitHub 重定向
        let mut download_urls: Vec<String> = Vec::new();
        let is_github = url.contains("github.com");
        let is_domestic = is_domestic_mirror_url(url);

        if is_github && !is_domestic {
            // GitHub 源且未经过国内加速：先加速，再官方
            download_urls = build_github_download_urls(url);
        } else {
            // 非 GitHub 源或已是国内加速 URL：直接下载
            download_urls.push(url.to_string());
        }

        // Java 归档是大文件, 不设置整体超时以免慢速但正常的下载被中断;
        // 仅限制连接建立时间, 并扩大空闲连接池以支撑 8 路分片并发
        let client = reqwest::Client::builder()
            .user_agent("ZestToYouLauncher/1.0")
            .connect_timeout(Duration::from_secs(20))
            .pool_max_idle_per_host(16)
            .build()
            .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))?;

        // 如果不是 GitHub 也不是国内源，先探测重定向目标
        // 如果重定向到 GitHub，把加速 URL 加到列表前面
        if !is_github && !is_domestic {
            if let Some(redirect_url) = Self::probe_redirect_url(url).await {
                if redirect_url.contains("github.com") {
                    info!("[Java] 检测到重定向到 GitHub，加入加速源: {}", redirect_url);
                    let mut mirror_urls = build_github_download_urls(&redirect_url);
                    // 去掉最后一个（官方源），因为 redirect_url 本身就是官方源
                    mirror_urls.pop();
                    mirror_urls.extend(download_urls);
                    download_urls = mirror_urls;
                }
            }
        }

        let mut last_error = String::new();

        for (idx, dl_url) in download_urls.iter().enumerate() {
            // 检查取消
            if let Some(ref flag) = cancel_flag {
                if flag.load(Ordering::SeqCst) {
                    return Err("下载已取消".to_string());
                }
            }

            if idx > 0 {
                info!("[Java] 尝试加速源 {}/{}: {}", idx, download_urls.len() - 1, dl_url);
            }

            match self.download_single_file(
                &client,
                dl_url,
                &file_path,
                expected_size,
                &progress_callback,
                cancel_flag.clone(),
            ).await {
                Ok(_) => {
                    // Bug D-07 修复(方案B): 下载完成后校验 SHA256, 失败则删除文件并尝试下一个源.
                    // Bug JD-27 修复: SHA256 比较改为大小写不敏感.
                    if let Some(expected) = expected_sha256 {
                        match Self::compute_sha256(&file_path).await {
                            Ok(actual) if actual.eq_ignore_ascii_case(expected) => {
                                info!("[Java] SHA256 校验通过: {:?}", file_path);
                            }
                            Ok(actual) => {
                                let msg = format!(
                                    "[Java] SHA256 校验失败 (源 {}): 期望 {}, 实际 {}",
                                    dl_url, expected, actual
                                );
                                warn!("{}", msg);
                                let _ = std::fs::remove_file(&file_path);
                                last_error = msg;
                                continue;
                            }
                            Err(e) => {
                                let msg = format!("[Java] 计算 SHA256 失败: {}", e);
                                warn!("{}", msg);
                                let _ = std::fs::remove_file(&file_path);
                                last_error = msg;
                                continue;
                            }
                        }
                    }
                    // 归档完整性校验: 镜像返回 HTML 错误页或断流产生的残缺 ZIP 不能直接解压.
                    match Self::validate_archive_async(&file_path, file_name).await {
                        Ok(()) => {
                            info!("[Java] 下载完成: {:?}", file_path);
                            return Ok(file_path);
                        }
                        Err(e) => {
                            let msg = format!("[Java] 归档校验失败 (源 {}): {}", dl_url, e);
                            warn!("{}", msg);
                            let _ = std::fs::remove_file(&file_path);
                            last_error = msg;
                            continue;
                        }
                    }
                }
                Err(e) => {
                    last_error = e;
                    warn!("[Java] 从 {} 下载失败: {}", dl_url, last_error);
                    // 删除不完整的文件
                    let _ = std::fs::remove_file(&file_path);
                }
            }
        }

        Err(format!("所有下载源均失败: {}", last_error))
    }

    /// 校验下载到的 Java 归档能否被正常打开.
    ///
    /// 部分镜像或加速源会返回 HTML 错误页, 或在连接中途断流; 此时文件大小可能与
    /// 声明一致 (分片下载会预分配文件), 但内容并不是有效压缩包. 若直接解压会报
    /// "invalid Zip archive: Could not find EOCD" 并终止整个启动流程, 因此需要
    /// 在解压前甄别, 失败时换下一个下载源.
    async fn validate_archive_async(file_path: &Path, file_name: &str) -> Result<(), String> {
        let lower = file_name.to_lowercase();
        let is_zip = lower.ends_with(".zip");
        let is_tar_gz = lower.ends_with(".tar.gz") || lower.ends_with(".tgz");
        if !is_zip && !is_tar_gz {
            return Ok(());
        }

        let path = file_path.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let file = std::fs::File::open(&path)
                .map_err(|e| format!("打开归档失败: {}", e))?;
            if is_zip {
                zip::ZipArchive::new(std::io::BufReader::new(file))
                    .map(|_| ())
                    .map_err(|e| format!("ZIP 归档损坏: {}", e))
            } else {
                use flate2::read::GzDecoder;
                let mut archive = tar::Archive::new(GzDecoder::new(file));
                archive
                    .entries()
                    .map_err(|e| format!("TAR.GZ 归档损坏: {}", e))
                    .map(|_| ())
            }
        })
        .await
        .map_err(|e| format!("归档校验任务失败: {}", e))?
    }

    /// Bug D-07 修复(方案B): 计算文件 SHA256 校验和.
    /// Bug JD-13 修复: 同步文件 IO 在 async 函数中调用会阻塞 runtime,
    /// 改为 spawn_blocking 卸载到阻塞线程池.
    async fn compute_sha256(file_path: &Path) -> Result<String, String> {
        let path = file_path.to_path_buf();
        tokio::task::spawn_blocking(move || Self::compute_sha256_blocking(&path))
            .await
            .map_err(|e| format!("SHA256 计算任务失败: {}", e))?
    }

    /// 同步实现, 供 spawn_blocking 调用
    fn compute_sha256_blocking(file_path: &Path) -> Result<String, String> {
        let mut file = std::fs::File::open(file_path)
            .map_err(|e| format!("打开文件失败: {}", e))?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = io::Read::read(&mut file, &mut buf)
                .map_err(|e| format!("读取文件失败: {}", e))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(hex::encode(hasher.finalize()))
    }

    /// 分片下载触发阈值 (小于该值直接单连接下载)
    const JAVA_SEGMENT_MIN_SIZE: u64 = 4 * 1024 * 1024;
    /// 分片下载的并发连接数
    const JAVA_SEGMENT_COUNT: u64 = 8;
    /// 连接停滞超时: 超过该时间没有收到任何数据即判定为卡死并换源
    const JAVA_STALL_TIMEOUT: Duration = Duration::from_secs(45);

    /// 探测下载地址的总大小与是否支持 Range 分片
    async fn probe_download_meta(client: &reqwest::Client, url: &str) -> (u64, bool) {
        if let Ok(resp) = client
            .get(url)
            .header(reqwest::header::RANGE, "bytes=0-0")
            .send()
            .await
        {
            if resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
                if let Some(total) = Self::parse_content_range_total(&resp) {
                    if total > 0 {
                        return (total, true);
                    }
                }
            }
            if resp.status().is_success() {
                return (resp.content_length().unwrap_or(0), false);
            }
        }
        (0, false)
    }

    /// 解析 Content-Range 中的完整文件大小, 例如 "bytes 0-0/123456"
    fn parse_content_range_total(resp: &reqwest::Response) -> Option<u64> {
        resp.headers()
            .get(reqwest::header::CONTENT_RANGE)?
            .to_str()
            .ok()?
            .rsplit('/')
            .next()?
            .trim()
            .parse()
            .ok()
    }

    async fn download_single_file(
        &self,
        client: &reqwest::Client,
        url: &str,
        file_path: &PathBuf,
        expected_size: i64,
        progress_callback: &Arc<dyn Fn(f64, u64, u64) + Send + Sync>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<(), String> {
        // 先探测总大小与 Range 支持, 大文件走多连接分片下载
        let (remote_size, supports_range) = Self::probe_download_meta(client, url).await;
        let total_bytes = if remote_size > 0 {
            remote_size
        } else {
            expected_size.max(0) as u64
        };

        if supports_range && total_bytes >= Self::JAVA_SEGMENT_MIN_SIZE {
            match Self::download_segmented(
                client,
                url,
                file_path,
                total_bytes,
                progress_callback,
                cancel_flag.clone(),
            )
            .await
            {
                Ok(()) => return Ok(()),
                Err(e) => {
                    if e == "下载已取消" {
                        return Err(e);
                    }
                    warn!("[Java] 分片下载失败, 回退单连接: {}", e);
                    let _ = tokio::fs::remove_file(file_path).await;
                }
            }
        }

        // 单连接流式下载 (服务器不支持 Range 或文件较小)
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("下载请求失败 ({})：{}", url, e))?;

        if !response.status().is_success() {
            return Err(format!("下载失败: HTTP {}", response.status()));
        }

        let total_bytes = if total_bytes > 0 {
            total_bytes
        } else {
            response.content_length().unwrap_or(0)
        };

        let mut file = tokio::fs::File::create(file_path)
            .await
            .map_err(|e| format!("创建文件失败: {}", e))?;

        use futures::StreamExt;
        let mut downloaded: u64 = 0;
        let mut stream = response.bytes_stream();
        let mut last_emit = std::time::Instant::now();

        loop {
            // 检查取消
            if let Some(ref flag) = cancel_flag {
                if flag.load(Ordering::SeqCst) {
                    drop(file);
                    let _ = std::fs::remove_file(file_path);
                    return Err("下载已取消".to_string());
                }
            }

            // 连接停滞保护: 避免网络半断开时进度条永远卡在某一百分比
            let next = match tokio::time::timeout(Self::JAVA_STALL_TIMEOUT, stream.next()).await {
                Ok(next) => next,
                Err(_) => {
                    drop(file);
                    let _ = std::fs::remove_file(file_path);
                    return Err(format!(
                        "下载连接超时: {} 秒未收到数据",
                        Self::JAVA_STALL_TIMEOUT.as_secs()
                    ));
                }
            };
            let Some(chunk) = next else { break };

            let chunk = chunk.map_err(|e| format!("下载数据失败: {}", e))?;

            // 全局限速: 与游戏/模组下载共用同一额度
            if let Err(e) = crate::managers::version_download::downloader::global_throttle()
                .wait_for_async(chunk.len(), cancel_flag.as_deref())
                .await
            {
                drop(file);
                let _ = std::fs::remove_file(file_path);
                return Err(if e == "cancelled" {
                    "下载已取消".to_string()
                } else {
                    format!("限速等待失败: {}", e)
                });
            }

            file.write_all(&chunk)
                .await
                .map_err(|e| format!("写入文件失败: {}", e))?;
            downloaded += chunk.len() as u64;

            // 进度事件节流, 避免每块数据都触发一次前端更新
            if last_emit.elapsed() >= Duration::from_millis(120) {
                last_emit = std::time::Instant::now();
                // Bug JD-32 修复: 进度百分比 clamp 到 [0, 100], 防止超过 100%
                let progress = if total_bytes > 0 {
                    let raw = (downloaded as f64 / total_bytes as f64) * 100.0;
                    raw.clamp(0.0, 100.0)
                } else {
                    0.0
                };
                (*progress_callback)(progress, downloaded, total_bytes);
            }
        }

        file.flush()
            .await
            .map_err(|e| format!("刷新文件失败: {}", e))?;
        // 注意: response 已在 bytes_stream() 时 move, 此处复用之前提取的 total_bytes.
        if total_bytes > 0 && downloaded < total_bytes {
            let _ = tokio::fs::remove_file(file_path).await;
            return Err(format!(
                "下载不完整: 实际 {} 字节 < 声明 {} 字节",
                downloaded, total_bytes
            ));
        }

        Ok(())
    }

    /// 多连接分片下载单个大文件, 显著提升 Java 运行时归档的下载速度
    async fn download_segmented(
        client: &reqwest::Client,
        url: &str,
        file_path: &PathBuf,
        total: u64,
        progress_callback: &Arc<dyn Fn(f64, u64, u64) + Send + Sync>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<(), String> {
        if let Some(ref flag) = cancel_flag {
            if flag.load(Ordering::SeqCst) {
                return Err("下载已取消".to_string());
            }
        }

        // 预分配文件, 各分片使用独立句柄写入互不重叠的区间
        {
            let file = tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(file_path)
                .await
                .map_err(|e| format!("创建文件失败: {}", e))?;
            file.set_len(total)
                .await
                .map_err(|e| format!("预分配文件失败: {}", e))?;
        }

        let seg_count = Self::JAVA_SEGMENT_COUNT;
        let seg_size = (total + seg_count - 1) / seg_count;
        let downloaded = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let last_emit = Arc::new(std::sync::Mutex::new(std::time::Instant::now()));
        let mut handles = Vec::new();

        for index in 0..seg_count {
            let start = index * seg_size;
            if start >= total {
                break;
            }
            let end = (start + seg_size - 1).min(total - 1);

            let client = client.clone();
            let url = url.to_string();
            let path = file_path.clone();
            let downloaded = downloaded.clone();
            let cancel = cancel_flag.clone();
            let last_emit = last_emit.clone();
            let progress_callback = progress_callback.clone();

            handles.push(tokio::spawn(async move {
                let mut file = tokio::fs::OpenOptions::new()
                    .write(true)
                    .open(&path)
                    .await
                    .map_err(|e| format!("打开文件失败: {}", e))?;
                file.seek(std::io::SeekFrom::Start(start))
                    .await
                    .map_err(|e| format!("定位分片位置失败: {}", e))?;

                let response = client
                    .get(&url)
                    .header(reqwest::header::RANGE, format!("bytes={}-{}", start, end))
                    .send()
                    .await
                    .map_err(|e| format!("分片请求失败: {}", e))?;
                if response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
                    return Err(format!("服务器未按分片响应: HTTP {}", response.status()));
                }

                use futures::StreamExt;
                let mut stream = response.bytes_stream();
                // 本分片应写入的字节数: 断流时文件虽然被预分配成完整大小,
                // 但缺失区域全是 0, 会导致解压时报 EOCD 错误, 必须逐片校验.
                let expected_len = end - start + 1;
                let mut written: u64 = 0;
                loop {
                    if let Some(ref flag) = cancel {
                        if flag.load(Ordering::SeqCst) {
                            return Err("下载已取消".to_string());
                        }
                    }

                    // 连接停滞保护: 网络半断开时避免分片永久挂起
                    let next = match tokio::time::timeout(Self::JAVA_STALL_TIMEOUT, stream.next()).await {
                        Ok(next) => next,
                        Err(_) => {
                            return Err(format!(
                                "分片 {} 下载超时: {} 秒未收到数据",
                                index,
                                Self::JAVA_STALL_TIMEOUT.as_secs()
                            ));
                        }
                    };
                    let Some(chunk) = next else { break };
                    let chunk = chunk.map_err(|e| format!("读取分片数据失败: {}", e))?;

                    if written + chunk.len() as u64 > expected_len {
                        return Err(format!(
                            "分片 {} 返回数据超出请求范围: {}/{}",
                            index, written, expected_len
                        ));
                    }

                    // 全局限速: 多分片共享同一额度, 不会叠加超速
                    if let Err(e) = crate::managers::version_download::downloader::global_throttle()
                        .wait_for_async(chunk.len(), cancel.as_deref())
                        .await
                    {
                        return Err(if e == "cancelled" {
                            "下载已取消".to_string()
                        } else {
                            format!("限速等待失败: {}", e)
                        });
                    }

                    file.write_all(&chunk)
                        .await
                        .map_err(|e| format!("写入分片数据失败: {}", e))?;
                    written += chunk.len() as u64;

                    let done = downloaded.fetch_add(chunk.len() as u64, Ordering::SeqCst)
                        + chunk.len() as u64;

                    // 进度事件节流: 多连接并发时避免事件风暴
                    let should_emit = {
                        let mut last = last_emit.lock().unwrap();
                        if last.elapsed() >= Duration::from_millis(120) || done >= total {
                            *last = std::time::Instant::now();
                            true
                        } else {
                            false
                        }
                    };
                    if should_emit {
                        let pct = ((done as f64 / total as f64) * 100.0).clamp(0.0, 100.0);
                        (*progress_callback)(pct, done, total);
                    }
                }

                if written != expected_len {
                    return Err(format!(
                        "分片 {} 下载不完整: {}/{} 字节",
                        index, written, expected_len
                    ));
                }

                file.flush()
                    .await
                    .map_err(|e| format!("刷新分片文件失败: {}", e))?;
                Ok::<(), String>(())
            }));
        }

        // 等待所有分片; 任一分片失败则由调用方回退单连接下载
        let mut failure: Option<String> = None;
        for handle in handles {
            match handle.await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    if failure.is_none() {
                        failure = Some(e);
                    }
                }
                Err(e) => {
                    if failure.is_none() {
                        failure = Some(format!("分片任务异常: {}", e));
                    }
                }
            }
        }
        if let Some(e) = failure {
            return Err(e);
        }

        // 预分配会让 metadata 长度恒等于 total, 因此用实际写入字节数判断是否完整
        let actual = downloaded.load(Ordering::SeqCst);
        if actual != total {
            return Err(format!(
                "分片下载大小不匹配: 期望 {}, 实际 {}",
                total, actual
            ));
        }

        (*progress_callback)(100.0, total, total);
        Ok(())
    }

    pub fn extract_java(&self, archive_path: &Path, install_dir: &Path) -> Result<PathBuf, String> {
        if install_dir.exists() {
            if let Ok(_entries) = fs::read_dir(install_dir) {
                if self.verify_java_installation(install_dir) {
                    info!("[Java] 使用已有的安装目录: {:?}", install_dir);
                    return Ok(install_dir.to_path_buf());
                }
            }
            info!("[Java] 移除旧的安装目录: {:?}", install_dir);
            let _ = fs::remove_dir_all(install_dir);
        }

        fs::create_dir_all(install_dir)
            .map_err(|e| format!("创建安装目录失败: {}", e))?;

        let path_str = archive_path.to_string_lossy().to_lowercase();

        if path_str.ends_with(".zip") {
            #[cfg(target_os = "windows")]
            {
                self.extract_zip_windows(archive_path, install_dir)?;
            }
            #[cfg(not(target_os = "windows"))]
            {
                return Err("ZIP 解压仅支持 Windows".to_string());
            }
        } else if path_str.ends_with(".tar.gz") || path_str.ends_with(".tgz") {
            self.extract_tar_gz(archive_path, install_dir)?;
        } else {
            return Err(format!("不支持的压缩格式: {:?}", archive_path));
        }

        // 如果解压后只有一个顶层目录，把其内容向上提升一级
        // Bug JD-25 修复: rename 失败时 (跨挂载点) 回退到 copy_dir_recursive, 而非 fs::copy
        // (fs::copy 不支持目录复制).
        if let Ok(mut entries) = fs::read_dir(install_dir) {
            if let Some(Ok(entry)) = entries.next() {
                let path = entry.path();
                if path.is_dir() && entries.next().is_none() {
                    let single_dir = path;
                    if let Ok(files) = fs::read_dir(&single_dir) {
                        for f in files.flatten() {
                            let dest = install_dir.join(f.file_name());
                            if let Err(e) = fs::rename(f.path(), &dest) {
                                warn!("[Java] rename 失败 ({}), 回退到 copy: {}", f.path().display(), e);
                                if f.path().is_dir() {
                                    if let Err(copy_err) = copy_dir_recursive(&f.path(), &dest) {
                                        return Err(format!(
                                            "提升单层目录失败 (rename: {}, copy: {}): {}",
                                            e, copy_err, f.path().display()
                                        ));
                                    }
                                    let _ = fs::remove_dir_all(f.path());
                                } else {
                                    if let Err(copy_err) = fs::copy(f.path(), &dest) {
                                        return Err(format!(
                                            "提升单层文件失败 (rename: {}, copy: {}): {}",
                                            e, copy_err, f.path().display()
                                        ));
                                    }
                                    let _ = fs::remove_file(f.path());
                                }
                            }
                        }
                        let _ = fs::remove_dir(&single_dir);
                    }
                }
            }
        }

        Ok(install_dir.to_path_buf())
    }

    #[cfg(target_os = "windows")]
    fn extract_zip_windows(&self, archive_path: &Path, install_dir: &Path) -> Result<(), String> {
        use std::fs::File;
        use std::io::BufReader;

        let file = File::open(archive_path)
            .map_err(|e| format!("打开文件失败: {}", e))?;
        let reader = BufReader::new(file);

        let mut archive = zip::ZipArchive::new(reader)
            .map_err(|e| format!("读取 ZIP 失败: {}", e))?;

        for i in 0..archive.len() {
            let mut file = archive
                .by_index(i)
                .map_err(|e| format!("读取 ZIP 条目失败: {}", e))?;
            let out_path = install_dir.join(file.mangled_name());

            if file.is_dir() {
                // Bug JD-26 修复: 不再用 .ok() 静默忽略 create_dir_all 错误.
                fs::create_dir_all(&out_path)
                    .map_err(|e| format!("创建目录失败 {:?}: {}", out_path, e))?;
            } else {
                if let Some(p) = out_path.parent() {
                    fs::create_dir_all(p)
                        .map_err(|e| format!("创建父目录失败 {:?}: {}", p, e))?;
                }
                let mut out_file = File::create(&out_path)
                    .map_err(|e| format!("创建文件失败: {}", e))?;
                std::io::copy(&mut file, &mut out_file)
                    .map_err(|e| format!("写入文件失败: {}", e))?;
            }
        }
        Ok(())
    }

    fn extract_tar_gz(&self, archive_path: &Path, install_dir: &Path) -> Result<(), String> {
        use flate2::read::GzDecoder;
        use std::fs::File;
        use tar::Archive;

        let file = File::open(archive_path)
            .map_err(|e| format!("打开文件失败: {}", e))?;
        let tar = GzDecoder::new(file);
        let mut archive = Archive::new(tar);

        archive
            .unpack(install_dir)
            .map_err(|e| format!("解压 TAR.GZ 失败: {}", e))?;

        Ok(())
    }

    pub fn validate_java(&self, install_dir: &Path) -> Result<bool, String> {
        let java_exe = self.get_java_executable(install_dir);
        if !java_exe.exists() {
            return Ok(false);
        }
        Ok(true)
    }

    fn verify_java_installation(&self, install_dir: &Path) -> bool {
        // Bug JD-30 修复: 不仅检查 bin 目录存在, 还要检查 java 可执行文件存在,
        // 防止不完整的解压被误认为有效安装.
        let bin_dir = install_dir.join("bin");
        if !bin_dir.exists() {
            return false;
        }
        let java_exe = self.get_java_executable(install_dir);
        java_exe.exists()
    }

    #[allow(dead_code)]
    pub fn get_java_executable(&self, install_dir: &Path) -> PathBuf {
        #[cfg(target_os = "windows")]
        let exe = install_dir.join("bin").join("java.exe");
        #[cfg(not(target_os = "windows"))]
        let exe = install_dir.join("bin").join("java");
        exe
    }

    pub fn save_manifest(&self, manifest: &JavaManifest) -> Result<(), String> {
        let manifest_dir = self.java_dir.join("manifests");
        fs::create_dir_all(&manifest_dir)
            .map_err(|e| format!("创建清单目录失败: {}", e))?;
        // Bug JD-34 修复: 文件名加入架构信息, 防止不同架构的同版本 manifest 互相覆盖.
        let manifest_file = manifest_dir.join(format!(
            "{}-{}-{}-manifest.json",
            manifest.distribution, manifest.architecture, manifest.version
        ));
        let content = serde_json::to_string_pretty(manifest)
            .map_err(|e| format!("序列化清单失败: {}", e))?;
        fs::write(&manifest_file, content)
            .map_err(|e| format!("写入清单文件失败: {}", e))?;
        Ok(())
    }

    pub fn get_installed_versions(&self) -> Vec<JavaManifest> {
        let mut result: Vec<JavaManifest> = Vec::new();

        // 1. 扫描 manifests 目录
        let manifest_dir = self.java_dir.join("manifests");
        if manifest_dir.exists() {
            if let Ok(entries) = fs::read_dir(&manifest_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|s| s.to_str()) == Some("json") {
                        if let Ok(content) = fs::read_to_string(&path) {
                            if let Ok(manifest) = serde_json::from_str::<JavaManifest>(&content) {
                                result.push(manifest);
                            }
                        }
                    }
                }
            }
        }

        // 2. 扫描 java 安装目录，查找缺失的 manifest
        if self.java_dir.exists() {
            if let Ok(entries) = fs::read_dir(&self.java_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_dir() {
                        continue;
                    }
                    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if name == "manifests" || name == "downloads" {
                        continue;
                    }
                    let bin_dir = path.join("bin");
                    if bin_dir.exists() {
                        // Bug JD-28 修复: Windows 文件系统大小写不敏感, 路径比较需大小写不敏感,
                        // 否则 manifest 与扫描路径大小写不一致时会显示重复条目.
                        let already_known = result.iter().any(|m| {
                            let mp = PathBuf::from(&m.install_path);
                            paths_equal_case_insensitive(&mp, &path)
                        });
                        if !already_known {
                            // 尝试从目录名解析 distribution-version-arch
                            let parts: Vec<&str> = name.splitn(3, '-').collect();
                            let (dist, ver) = match parts.as_slice() {
                                [d, v, ..] => (d.to_string(), v.to_string()),
                                [d, v] => (d.to_string(), v.to_string()),
                                _ => ("unknown".to_string(), "0".to_string()),
                            };
                            let executable = if cfg!(target_os = "windows") {
                                path.join("bin").join("java.exe").to_string_lossy().to_string()
                            } else {
                                path.join("bin").join("java").to_string_lossy().to_string()
                            };
                            result.push(JavaManifest {
                                version: ver,
                                distribution: dist,
                                platform: std::env::consts::OS.to_string(),
                                architecture: std::env::consts::ARCH.to_string(),
                                install_path: path.to_string_lossy().to_string(),
                                install_date: String::new(),
                                executable,
                            });
                        }
                    }
                }
            }
        }

        result
    }
}

impl Default for JavaDownloader {
    fn default() -> Self {
        JavaDownloader::new(PathBuf::from("."))
    }
}

/// Bug JD-25 修复: 递归复制目录 (跨挂载点 rename 失败时的回退方案).
fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目标目录失败: {}", e))?;
    for entry in fs::read_dir(src).map_err(|e| format!("读取源目录失败: {}", e))? {
        let entry = entry.map_err(|e| format!("读取目录项失败: {}", e))?;
        let path = entry.path();
        let dest = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &dest)?;
        } else {
            fs::copy(&path, &dest).map_err(|e| format!("复制文件失败 {:?}: {}", path, e))?;
        }
    }
    Ok(())
}

/// Bug JD-28 修复: 跨平台路径比较, Windows 大小写不敏感, 其他平台精确比较.
fn paths_equal_case_insensitive(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}
