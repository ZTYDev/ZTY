use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha1::{Sha1, Digest};
use tokio::io::AsyncWriteExt;
use tracing::{info, warn, error};

// 统一下载器子模块 (移植自 oaoi): 源冷却 / 限速 / 健康判断 / Range 探测 / 候选源规划
// + 连接池 / 分片状态机 / 下载专用 runtime (本次修复启用)
pub mod downloader;

// 引入源冷却模块 (按 oaoi 策略: 官方源优先, BMCLAPI 回退, 压力错误触发 15s 冷却)
use downloader::source_cooldown::{SourceCooldowns, is_source_pressure_error};
// 修复3: 引入分片状态机 + 连接池, 用于 client.jar 切片下载
use downloader::segment::{
    all_segments_done, current_downloaded, first_segment_error, fresh_segments,
    max_connections_for_size, next_waiting_segment, snapshot_segments, split_largest_segment,
    update_max_connections_seen, FileRuntimeState, Segment,
};
use downloader::pool::ConnectionPool;
// 修复4: 引入下载专用 runtime, 隔离 IO 与 UI 线程
use downloader::runtime::shared_download_runtime;
// 修复3: 引入 Range 探测
use downloader::probe::{parse_probe_response, resolve_total, probe_range, PROBE_TIMEOUT};
// 修复3: 引入健康监测
use downloader::health::{CandidateHealth, CandidateHealthAction, CandidateHealthConfig};

/// 原版下载源冷却时长 (与 oaoi vanilla_download_options.source_cooldown_duration 一致)
const VANILLA_SOURCE_COOLDOWN: Duration = Duration::from_secs(15);

/// 修复1: 资源对象并发下载数量 (与 oaoi max_active_files 一致)。
/// 资源对象成千上万, 顺序下载每个都要等 RTT, 是 ZTY 下载慢于 oaoi 的主因之一。
const ASSET_DOWNLOAD_CONCURRENCY: usize = 16;

/// 修复1: 库文件并发下载数量 (从原 8 提到 16, 与 oaoi 一致)。
const LIBRARY_DOWNLOAD_CONCURRENCY: usize = 16;

/// 修复3: client.jar 切片下载的最大并发连接数 (与 oaoi vanilla_download_options 一致)。
/// 单文件 16 个 HTTP Range 并行切片, 是 ZTY 下载慢于 oaoi 的最大根因。
const JAR_SEGMENT_MAX_CONNECTIONS: usize = 16;

/// 修复3: client.jar 切片下载的最小切片大小 (2MB, 与 oaoi 一致)。
/// 小于此值不切片, 避免小文件开多连接的开销。
const JAR_MIN_SPLIT_SIZE: u64 = 2 * 1024 * 1024;

/// 修复5: 下载源优先级策略。
///
/// - OfficialFirst: 官方源优先, BMCLAPI 作为回退 (默认, 符合约束)
/// - MirrorFirst: 镜像源 (BMCLAPI) 优先, 官方作为回退 (国内弱网用户可选)
/// - Auto: 按 URL 域名决定 (官方域名 → 镜像优先; 否则官方优先)
///
/// 注意: 即便选 MirrorFirst, 也会遵守 429/503 等压力错误的 15s 冷却约束,
/// 不会无脑压垮镜像源。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum DownloadSourcePriority {
    /// 官方源优先 (默认, 符合项目约束: 优先官方源避免 BMCLAPI 429)
    #[default]
    OfficialFirst,
    /// 镜像源优先 (国内弱网用户可选)
    MirrorFirst,
    /// 自动: 检测到官方域名则优先用镜像, 否则优先用官方
    Auto,
}

impl DownloadSourcePriority {
    /// 从 AppConfig.download.source 字段解析优先级。
    ///
    /// 兼容历史值:
    /// - "bmclapi" / "mirror" → MirrorFirst
    /// - "official" / "mojang" → OfficialFirst
    /// - "auto" → Auto
    /// - 空 / 未知 → OfficialFirst (保守默认, 符合约束)
    pub fn from_config_source(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "bmclapi" | "mirror" | "镜像优先" => DownloadSourcePriority::MirrorFirst,
            "official" | "mojang" | "官方优先" => DownloadSourcePriority::OfficialFirst,
            "auto" | "自动" => DownloadSourcePriority::Auto,
            _ => DownloadSourcePriority::OfficialFirst,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("网络请求失败: {0}")]
    Request(#[from] reqwest::Error),
    #[error("IO错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON解析失败: {0}")]
    Json(#[from] serde_json::Error),
    #[error("版本未找到: {0}")]
    VersionNotFound(String),
    #[error("下载被取消")]
    Cancelled,
    #[error("其他错误: {0}")]
    Other(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum DownloadStatus {
    Idle,
    Fetching,
    Downloading { progress: u64, total: u64 },
    Verifying,
    Extracting,
    Paused,
    Completed,
    Failed(String),
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinecraftVersion {
    pub id: String,
    #[serde(rename = "type")]
    pub version_type: String,
    pub url: String,
    pub time: String,
    #[serde(rename = "releaseTime")]
    pub release_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionManifest {
    pub latest: HashMap<String, String>,
    pub versions: Vec<MinecraftVersion>,
}

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub version_id: String,
    pub status: DownloadStatus,
    pub speed: f64,
    pub eta: u64,
}

pub struct VersionDownloadManager {
    client: Arc<Client>,
    pub base_path: PathBuf,
    pub downloads: Arc<Mutex<HashMap<String, DownloadProgress>>>,
    /// 源冷却表 (移植自 oaoi): 跨文件共享, 压力错误触发 15s 冷却, 候选源中冷却中的源被跳过
    cooldowns: Arc<SourceCooldowns>,
    /// 修复5: 下载源优先级策略, 由用户配置决定 (默认 OfficialFirst, 符合约束)
    source_priority: DownloadSourcePriority,
    /// 修复3: 全局连接池, 跨文件共享, 限制总并发连接数 (移植自 oaoi ConnectionPool)
    /// 用于 client.jar 切片下载, 避免单文件 16 连接 + 多文件 16 连接 = 数百连接压垮系统
    connection_pool: Arc<ConnectionPool>,
}

impl Clone for VersionDownloadManager {
    fn clone(&self) -> Self {
        Self {
            client: self.client.clone(),
            base_path: self.base_path.clone(),
            downloads: self.downloads.clone(),
            cooldowns: self.cooldowns.clone(),
            source_priority: self.source_priority,
            connection_pool: self.connection_pool.clone(),
        }
    }
}

impl VersionDownloadManager {
    pub fn new(base_path: PathBuf) -> Self {
        // 保留原构造 (向后兼容): 默认使用 .minecraft
        Self::with_game_directory(base_path, ".minecraft".to_string())
    }

    /// Bug D-04 修复: 接受用户配置的 game_directory, 与 MinecraftDownloader 路径统一.
    /// - `game_directory` 为绝对路径时直接使用
    /// - `game_directory` 为相对路径时基于 `base_path` 解析
    pub fn with_game_directory(base_path: PathBuf, game_directory: String) -> Self {
        Self::with_game_directory_and_priority(base_path, game_directory, DownloadSourcePriority::default())
    }

    /// 修复5: 显式指定下载源优先级构造 (从 AppConfig 注入)。
    pub fn with_game_directory_and_priority(
        base_path: PathBuf,
        game_directory: String,
        source_priority: DownloadSourcePriority,
    ) -> Self {
        // 修复2+6: HTTP Client 优化 (移植自 oaoi async_http.rs build_client)
        // - pool_max_idle_per_host: 5 → 64 (避免连接复用率低)
        // - pool_idle_timeout: 显式 90s, 避免短空闲就回收
        // - tcp_keepalive: 30s, 复用 TCP 连接
        // - connect_timeout: 10s (约束规定)
        // - timeout: 30s (约束规定)
        // - gzip(true): 启用 gzip 解压 (修复6, 加速 JSON 元数据下载)
        // - deflate(true): 启用 deflate 解压 (修复6)
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .connect_timeout(std::time::Duration::from_secs(10))
            .pool_max_idle_per_host(64)
            .pool_idle_timeout(std::time::Duration::from_secs(90))
            .tcp_keepalive(std::time::Duration::from_secs(30))
            .gzip(true)
            .deflate(true)
            .build()
            .expect("Failed to create HTTP client");

        // Bug D-04 修复: 与 MinecraftDownloader::with_game_directory 路径解析逻辑一致
        let game_path = {
            let game_directory = if game_directory.is_empty() {
                ".minecraft".to_string()
            } else {
                game_directory
            };
            let p = std::path::Path::new(&game_directory);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                base_path.join(&game_directory)
            }
        };

        // 确保目录存在
        std::fs::create_dir_all(&game_path).ok();

        // 修复3: 创建全局连接池 (上限 64, 与 oaoi DEFAULT_MAX_GLOBAL_CONNECTIONS 一致)
        // 这个池用于 client.jar 切片下载; 资源对象和库文件的并发由 Semaphore 控制
        let connection_pool = Arc::new(ConnectionPool::new(64));

        Self {
            client: Arc::new(client),
            base_path: game_path,
            downloads: Arc::new(Mutex::new(HashMap::new())),
            cooldowns: Arc::new(SourceCooldowns::default()),
            source_priority,
            connection_pool,
        }
    }

    /// 修复5: 设置下载源优先级 (运行时可调, 由设置页命令调用)。
    pub fn set_source_priority(&mut self, priority: DownloadSourcePriority) {
        self.source_priority = priority;
    }

    /// 修复5: 获取当前下载源优先级。
    pub fn source_priority(&self) -> DownloadSourcePriority {
        self.source_priority
    }

    /// 获取版本目录路径
    pub fn get_versions_dir(&self) -> PathBuf {
        self.base_path.join("versions")
    }

    /// 获取单个版本目录路径
    pub fn get_version_dir(&self, version_id: &str) -> PathBuf {
        self.get_versions_dir().join(version_id)
    }

    /// 生成库文件的多源镜像 URL 列表 (用于多源故障转移)
    ///
    /// 修复5: 候选源顺序由 `source_priority` 决定
    /// - OfficialFirst (默认): 官方 → BMCLAPI (符合约束: 优先官方避免 429)
    /// - MirrorFirst: BMCLAPI → 官方 (国内弱网用户可选, 配合 source_cooldown 仍安全)
    /// - Auto: 官方域名 → 镜像优先; 非官方域名 → 官方优先
    fn library_urls(&self, original_url: &str) -> Vec<String> {
        let mut urls = Vec::new();
        let bmclapi = self.to_bmclapi_url(original_url);
        let is_official = self.is_official_mojang_url(original_url);

        // 统一用 (&str, Option<String>) 避免 match arms 类型不匹配
        let (first, second): (&str, Option<String>) = match self.source_priority {
            DownloadSourcePriority::OfficialFirst => {
                (original_url, Some(bmclapi.clone()).filter(|u| u != original_url))
            }
            DownloadSourcePriority::MirrorFirst => {
                if bmclapi != original_url {
                    (bmclapi.as_str(), Some(original_url.to_string()))
                } else {
                    // 该 URL 没有对应的 BMCLAPI 镜像, 只能用官方源
                    (original_url, None)
                }
            }
            DownloadSourcePriority::Auto => {
                if is_official && bmclapi != original_url {
                    // 官方域名走镜像优先 (国内访问更快)
                    (bmclapi.as_str(), Some(original_url.to_string()))
                } else {
                    // 非官方 URL 或无镜像: 保持原顺序
                    (original_url, Some(bmclapi.clone()).filter(|u| u != original_url))
                }
            }
        };

        urls.push(first.to_string());
        if let Some(second_url) = second {
            if second_url != first {
                urls.push(second_url);
            }
        }
        urls
    }

    /// 修复5 (Auto 模式辅助): 判断 URL 是否为 Mojang 官方域名。
    ///
    /// 命中以下任一域名视为官方源 (国内访问可能较慢):
    /// - piston-meta.mojang.com
    /// - launchermeta.mojang.com
    /// - piston-data.mojang.com
    /// - launcher.mojang.com
    /// - launcher.files.minecraft.net
    /// - libraries.minecraft.net
    /// - resources.download.minecraft.net
    fn is_official_mojang_url(&self, url: &str) -> bool {
        url.contains("piston-meta.mojang.com")
            || url.contains("launchermeta.mojang.com")
            || url.contains("piston-data.mojang.com")
            || url.contains("launcher.mojang.com")
            || url.contains("launcher.files.minecraft.net")
            || url.contains("libraries.minecraft.net")
            || url.contains("resources.download.minecraft.net")
    }

    /// 转换官方URL为BMCLAPI镜像URL (作为官方源失败后的回退)
    ///
    /// 替换策略: 统一替换 `https://<域名>` (含协议前缀) 为 `https://bmclapi2.bangbang93.com`,
    /// 避免只替换裸域名导致 `https://https://bmclapi2.bangbang93.com` 这类双重协议前缀的非法 URL。
    /// 对于带尾斜杠的匹配串, 替换目标也以 '/' 结尾, 避免丢失路径分隔符。
    fn to_bmclapi_url(&self, original_url: &str) -> String {
        // BMCLAPI v2 基础地址 (不带尾斜杠, 按需在替换时添加)
        let bmclapi2 = "https://bmclapi2.bangbang93.com";

        // 版本元数据: piston-meta / launchermeta → BMCLAPI 根
        if original_url.contains("piston-meta.mojang.com")
            || original_url.contains("launchermeta.mojang.com")
        {
            return original_url
                .replace("https://piston-meta.mojang.com/", &format!("{}/", bmclapi2))
                .replace("http://piston-meta.mojang.com/", &format!("{}/", bmclapi2))
                .replace("https://launchermeta.mojang.com/", &format!("{}/", bmclapi2))
                .replace("http://launchermeta.mojang.com/", &format!("{}/", bmclapi2));
        }

        // 资源文件和JAR文件: launcher / piston-data → BMCLAPI 根
        if original_url.contains("launcher.mojang.com")
            || original_url.contains("launcher.files.minecraft.net")
            || original_url.contains("piston-data.mojang.com")
        {
            return original_url
                .replace("https://launcher.mojang.com/", &format!("{}/", bmclapi2))
                .replace("http://launcher.mojang.com/", &format!("{}/", bmclapi2))
                .replace("https://launcher.files.minecraft.net/", &format!("{}/", bmclapi2))
                .replace("http://launcher.files.minecraft.net/", &format!("{}/", bmclapi2))
                .replace("https://piston-data.mojang.com/", &format!("{}/", bmclapi2))
                .replace("http://piston-data.mojang.com/", &format!("{}/", bmclapi2));
        }

        // 库文件
        if original_url.contains("libraries.minecraft.net") {
            return original_url
                .replace("https://libraries.minecraft.net/", &format!("{}/maven/", bmclapi2))
                .replace("http://libraries.minecraft.net/", &format!("{}/maven/", bmclapi2));
        }

        // 资源对象文件
        if original_url.contains("resources.download.minecraft.net") {
            return original_url
                .replace("https://resources.download.minecraft.net/", &format!("{}/assets/", bmclapi2))
                .replace("http://resources.download.minecraft.net/", &format!("{}/assets/", bmclapi2));
        }

        original_url.to_string()
    }

    pub async fn fetch_version_manifest(&self) -> Result<VersionManifest, DownloadError> {
        info!("Fetching Minecraft version manifest");

        // 版本清单: 官方源优先, BMCLAPI 作为官方源失败后的回退 (避免官方源临时不可用)
        // 元数据下载不走源冷却系统 (与 oaoi 一致: 元数据单源直连, 不参与冷却调度)
        let manifest_urls = [
            "https://launchermeta.mojang.com/mc/game/version_manifest_v2.json",
            "https://bmclapi2.bangbang93.com/mc/game/version_manifest_v2.json",
        ];

        for (i, url) in manifest_urls.iter().enumerate() {
            if i > 0 {
                info!("官方源不可用, 尝试 BMCLAPI 镜像: {}", url);
            }
            match self.client.get(*url).send().await {
                Ok(r) if r.status().is_success() => {
                    let manifest: VersionManifest = r.json().await?;
                    info!(
                        "Successfully fetched manifest from {} with {} versions",
                        url,
                        manifest.versions.len()
                    );
                    return Ok(manifest);
                }
                Ok(r) => {
                    warn!("Manifest from {} returned HTTP {}", url, r.status());
                }
                Err(e) => {
                    warn!("Failed to fetch manifest from {}: {}", url, e);
                }
            }
        }

        Err(DownloadError::Other(
            "All version manifest sources failed".to_string(),
        ))
    }

    pub async fn download_version(
        &self,
        version_id: String,
    ) -> Result<(), DownloadError> {
        info!("Starting download for version: {}", version_id);

        {
            let mut downloads = self.downloads.lock().unwrap();
            downloads.insert(
                version_id.clone(),
                DownloadProgress {
                    version_id: version_id.clone(),
                    status: DownloadStatus::Fetching,
                    speed: 0.0,
                    eta: 0,
                },
            );
        }

        if is_cancelled(&self.downloads, &version_id) {
            return Err(DownloadError::Cancelled);
        }

        let manifest = self.fetch_version_manifest().await?;

        if is_cancelled(&self.downloads, &version_id) {
            return Err(DownloadError::Cancelled);
        }

        let version = manifest
            .versions
            .iter()
            .find(|v| v.id == version_id)
            .ok_or_else(|| DownloadError::VersionNotFound(version_id.clone()))?;

        {
            let mut downloads = self.downloads.lock().unwrap();
            if let Some(p) = downloads.get_mut(&version_id) {
                p.status = DownloadStatus::Downloading {
                    progress: 0,
                    total: 0,
                };
            }
        }

        let version_dir = self.get_version_dir(&version_id);
        std::fs::create_dir_all(&version_dir)?;

        let json_path = version_dir.join(format!("{}.json", version_id));

        // 版本元数据 JSON: 官方源优先, BMCLAPI 作为官方源失败后的回退
        // 元数据下载不走源冷却系统 (与 oaoi 一致: 元数据不参与冷却调度)
        let response = match self.client.get(&version.url).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => {
                info!("官方源失败, 回退到 BMCLAPI 镜像下载版本信息");
                let bmclapi_version_url = self.to_bmclapi_url(&version.url);
                self.client.get(&bmclapi_version_url).send().await?
            }
        };
        if !response.status().is_success() {
            return Err(DownloadError::Other(format!(
                "Version JSON request failed: HTTP {}",
                response.status()
            )));
        }
        let mut file = tokio::fs::File::create(&json_path).await?;
        let content = response.bytes().await?;
        file.write_all(&content).await?;

        let version_data: serde_json::Value = serde_json::from_slice(&content)?;

        if is_cancelled(&self.downloads, &version_id) {
            return Err(DownloadError::Cancelled);
        }

        let original_jar_url = version_data["downloads"]["client"]["url"]
            .as_str()
            .ok_or_else(|| DownloadError::Other("Missing client download URL".into()))?;

        let jar_size = version_data["downloads"]["client"]["size"]
            .as_u64()
            .unwrap_or(0);

        let jar_expected_sha1 = version_data["downloads"]["client"]["sha1"]
            .as_str()
            .map(|s| s.to_string());

        let jar_path = version_dir.join(format!("{}.jar", version_id));

        // 修复3: client.jar 切片并行下载 (替代原单连接流式)。
        //
        // 原实现 (mod.rs:342-451): 单连接顺序拉取 200MB+, 是 ZTY 下载慢于 oaoi 的最大根因。
        // 新实现: 移植 oaoi 单文件分片策略, 对单文件开 16 个 HTTP Range 并行切片下载。
        //
        // 行为对齐 oaoi (installer/vanilla.rs:444-479):
        // - 候选源顺序由 source_priority 决定 (OfficialFirst/MirrorFirst/Auto)
        // - 跳过冷却中的源; 压力错误触发 15s 冷却
        // - Range 探测: 不支持 Range 的源降级为单连接流式
        // - 动态切片: 慢连接的分片会被切走后半段, 让快连接接管
        // - 进度推送: 速度 / ETA / 已下载字节, 与原 UI 兼容
        // - 取消支持: 取消信号置位后所有 worker 立即退出
        // - SHA1 校验: 下载完成后强制校验 (约束: 文件哈希校验)
        // - 失败清理: 删除 .part 残留文件, 避免冲突
        info!(
            "[JAR] 开始切片下载: version={}, expected_size={}, sha1={}",
            version_id,
            jar_size,
            jar_expected_sha1.as_deref().unwrap_or("<unknown>")
        );

        let jar_candidates = self.library_urls(original_jar_url);

        {
            let mut downloads = self.downloads.lock().unwrap();
            if let Some(p) = downloads.get_mut(&version_id) {
                p.status = DownloadStatus::Downloading {
                    progress: 0,
                    total: jar_size,
                };
            }
        }

        let jar_result = self
            .download_file_segmented(
                &version_id,
                &jar_candidates,
                &jar_path,
                jar_size,
                jar_expected_sha1.as_deref(),
                JAR_SEGMENT_MAX_CONNECTIONS,
                JAR_MIN_SPLIT_SIZE,
            )
            .await;

        match jar_result {
            Ok(downloaded_total) => {
                info!(
                    "[JAR] 切片下载完成: version={}, downloaded={} bytes",
                    version_id, downloaded_total
                );
            }
            Err(err) => {
                let _ = tokio::fs::remove_file(&jar_path).await;
                return Err(err);
            }
        }

        // Set Verifying status
        {
            let mut downloads = self.downloads.lock().unwrap();
            if let Some(p) = downloads.get_mut(&version_id) {
                p.status = DownloadStatus::Verifying;
            }
        }
        info!("Verifying version download: {}", version_id);

        // Verify SHA1 checksum if available in version_data
        if let Some(expected_sha1) = version_data["downloads"]["client"]["sha1"].as_str() {
            let file_bytes = std::fs::read(&jar_path)?;
            let mut hasher = Sha1::new();
            hasher.update(&file_bytes);
            let computed_hex = hex::encode(hasher.finalize());
            if computed_hex != expected_sha1 {
                let msg = format!(
                    "SHA1 verification failed: expected {}, got {}",
                    expected_sha1, computed_hex
                );
                let mut downloads = self.downloads.lock().unwrap();
                if let Some(p) = downloads.get_mut(&version_id) {
                    p.status = DownloadStatus::Failed(msg.clone());
                }
                return Err(DownloadError::Other(msg));
            }
            info!("SHA1 verification passed for version: {}", version_id);
        }

        // Bug D-12 修复(方案B): 下载普通库文件 (非 native 库).
        // Bug D-06 修复: 使用 Semaphore 控制并发下载, 提升下载速度.
        {
            let libraries_dir = self.base_path.join("libraries");
            if let Some(libraries) = version_data["libraries"].as_array() {
                info!("[D-12] 开始下载普通库文件, 共 {} 个库", libraries.len());

                // 收集需要下载的库
                struct LibDownload {
                    name: String,
                    path: String,
                    /// 候选源 URL 列表 (官方源优先, BMCLAPI 镜像作为回退)
                    urls: Vec<String>,
                    size: u64,
                    sha1: Option<String>,
                    target_path: PathBuf,
                }

                let mut need_download: Vec<LibDownload> = Vec::new();

                for lib in libraries {
                    let lib_name = lib["name"].as_str().unwrap_or("<unknown>").to_string();

                    // 跳过不符合当前平台规则的库
                    if let Some(rules) = lib.get("rules").and_then(|r| r.as_array()) {
                        let current_os = if cfg!(target_os = "windows") {
                            "windows"
                        } else if cfg!(target_os = "macos") {
                            "osx"
                        } else {
                            "linux"
                        };
                        let current_arch = if cfg!(target_arch = "x86_64") {
                            "x86_64"
                        } else if cfg!(target_arch = "x86") {
                            "x86"
                        } else if cfg!(target_arch = "aarch64") {
                            "arm64"
                        } else {
                            "x86_64"
                        };
                        let mut allowed = true;
                        for rule in rules {
                            let action = rule["action"].as_str().unwrap_or("");
                            let mut applies = true;

                            if let Some(os_rule) = rule.get("os") {
                                if let Some(os_name) = os_rule["name"].as_str() {
                                    if os_name != current_os {
                                        applies = false;
                                    }
                                }
                                if applies {
                                    if let Some(arch) = os_rule["arch"].as_str() {
                                        let arch_match = if arch == "x86" {
                                            current_arch == "x86"
                                        } else {
                                            current_arch == arch
                                        };
                                        if !arch_match {
                                            applies = false;
                                        }
                                    }
                                }
                            }

                            if applies {
                                if let Some(features) = rule.get("features") {
                                    if features.get("is_demo_user").is_some() {
                                        applies = false;
                                    }
                                }
                            }

                            if applies {
                                allowed = action == "allow";
                            }
                        }
                        if !allowed {
                            continue;
                        }
                    }

                    // 获取库文件下载信息
                    let artifact = match lib.get("downloads")
                        .and_then(|d| d.get("artifact"))
                    {
                        Some(a) => a,
                        None => {
                            warn!("[D-12] 库 {} 无 artifact 数据, 跳过", lib_name);
                            continue;
                        }
                    };

                    let lib_path = artifact["path"].as_str().unwrap_or("");
                    if lib_path.is_empty() {
                        continue;
                    }

                    // 约束: 官方源优先, BMCLAPI 作为回退 (library_urls 返回官方 → BMCLAPI 顺序)
                    let lib_urls = self.library_urls(
                        artifact["url"].as_str().unwrap_or("")
                    );
                    let lib_size = artifact["size"].as_u64().unwrap_or(0);
                    let lib_sha1 = artifact["sha1"].as_str().map(|s| s.to_string());

                    let target_path = libraries_dir.join(lib_path);

                    // 若文件已存在且大小匹配则跳过
                    let mut skip = false;
                    if target_path.exists() && lib_size > 0 {
                        if let Ok(meta) = std::fs::metadata(&target_path) {
                            if meta.len() == lib_size {
                                if let Some(expected_sha) = &lib_sha1 {
                                    if let Ok(file_bytes) = std::fs::read(&target_path) {
                                        let mut hasher = Sha1::new();
                                        hasher.update(&file_bytes);
                                        let computed = hex::encode(hasher.finalize());
                                        if computed == *expected_sha {
                                            skip = true;
                                        } else {
                                            warn!("[D-12] 库 {} SHA1 不匹配, 重新下载", lib_name);
                                        }
                                    }
                                } else {
                                    skip = true;
                                }
                            }
                        }
                    }

                    if !skip {
                        need_download.push(LibDownload {
                            name: lib_name,
                            path: lib_path.to_string(),
                            urls: lib_urls,
                            size: lib_size,
                            sha1: lib_sha1,
                            target_path,
                        });
                    }
                }

                info!("[D-06] 需要下载 {} 个库文件 (并发下载)", need_download.len());

                if !need_download.is_empty() {
                    use std::sync::Arc;
                    use tokio::sync::Semaphore;

                    let semaphore = Arc::new(Semaphore::new(LIBRARY_DOWNLOAD_CONCURRENCY));
                    let mut handles = Vec::new();
                    let failed_libs: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
                    let client = self.client.clone();
                    let downloads = self.downloads.clone();
                    let cooldowns = self.cooldowns.clone();
                    let version_id_clone = version_id.clone();

                    for lib in need_download {
                        let permit = semaphore.clone().acquire_owned().await.unwrap();
                        let client = client.clone();
                        let failed_libs = failed_libs.clone();
                        let downloads = downloads.clone();
                        let cooldowns = cooldowns.clone();
                        let version_id = version_id_clone.clone();

                        let handle = tokio::spawn(async move {
                            let _permit = permit;

                            // 创建父目录
                            if let Some(parent) = lib.target_path.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }

                            // 下载库文件: 多源故障转移 (官方源优先, BMCLAPI 回退), 每源 3 次重试
                            // 按 oaoi 策略 (file_task.rs:216-362):
                            //   1. 候选源中冷却中的源跳过
                            //   2. 压力错误 (429/408/503/522/超时) 触发 mark_url 写入 15s 冷却
                            //   3. 冷却表跨文件共享 (Arc<SourceCooldowns>)
                            let mut download_ok = false;
                            'outer: for (url_idx, url) in lib.urls.iter().enumerate() {
                                if is_cancelled(&downloads, &version_id) {
                                    return;
                                }
                                // 跳过冷却中的源
                                if let Some(snapshot) = cooldowns.remaining_for_url(url) {
                                    info!(
                                        "[D-12] 库 {} 候选源 {} 在冷却中 (剩余 {:?}s, 原因: {}), 跳过",
                                        lib.name, url_idx, snapshot.remaining.as_secs(), snapshot.reason
                                    );
                                    continue;
                                }
                                if url_idx > 0 {
                                    info!("[D-12] 库 {} 切换到回退源 #{}", lib.name, url_idx);
                                }
                                for retry in 0..3u32 {
                                    if is_cancelled(&downloads, &version_id) {
                                        return;
                                    }
                                    if retry > 0 {
                                        tokio::time::sleep(std::time::Duration::from_millis(500 * retry as u64)).await;
                                    }
                                    match client.get(url).send().await {
                                        Ok(resp) if resp.status().is_success() => {
                                            match resp.bytes().await {
                                                Ok(bytes) => {
                                                    // SHA1 校验 (约束: 强制哈希校验)
                                                    if let Some(expected_sha) = &lib.sha1 {
                                                        let mut hasher = Sha1::new();
                                                        hasher.update(&bytes);
                                                        let computed = hex::encode(hasher.finalize());
                                                        if computed != *expected_sha {
                                                            warn!("[D-12] 库 {} SHA1 校验失败 (源 {} 重试 {})", lib.name, url_idx, retry);
                                                            continue;
                                                        }
                                                    }
                                                    // 使用异步文件写入
                                                    match tokio::fs::write(&lib.target_path, &bytes).await {
                                                        Ok(_) => {
                                                            download_ok = true;
                                                            break 'outer;
                                                        }
                                                        Err(e) => {
                                                            warn!("[D-12] 库 {} 写入失败: {} (源 {} 重试 {})", lib.name, e, url_idx, retry);
                                                            continue;
                                                        }
                                                    }
                                                }
                                                Err(e) => {
                                                    let err_msg = e.to_string();
                                                    warn!("[D-12] 库 {} 读取响应失败: {} (源 {} 重试 {})", lib.name, err_msg, url_idx, retry);
                                                    if is_source_pressure_error(&err_msg) {
                                                        let snap = cooldowns.mark_url(url, err_msg.clone(), VANILLA_SOURCE_COOLDOWN);
                                                        info!("[D-12] 库 {} 源 {} 触发冷却 {:?}s", lib.name, url_idx, snap.remaining);
                                                    }
                                                }
                                            }
                                        }
                                        Ok(resp) => {
                                            let err_msg = format!("HTTP {}", resp.status());
                                            warn!("[D-12] 库 {} {} (源 {} 重试 {})", lib.name, err_msg, url_idx, retry);
                                            if is_source_pressure_error(&err_msg) {
                                                let snap = cooldowns.mark_url(url, err_msg.clone(), VANILLA_SOURCE_COOLDOWN);
                                                info!("[D-12] 库 {} 源 {} 触发冷却 {:?}s", lib.name, url_idx, snap.remaining);
                                                break; // 切换到下一个候选源
                                            }
                                        }
                                        Err(e) => {
                                            let err_msg = e.to_string();
                                            warn!("[D-12] 库 {} 请求失败: {} (源 {} 重试 {})", lib.name, err_msg, url_idx, retry);
                                            if is_source_pressure_error(&err_msg) {
                                                let snap = cooldowns.mark_url(url, err_msg.clone(), VANILLA_SOURCE_COOLDOWN);
                                                info!("[D-12] 库 {} 源 {} 触发冷却 {:?}s", lib.name, url_idx, snap.remaining);
                                                break; // 切换到下一个候选源
                                            }
                                        }
                                    }
                                }
                            }
                            if !download_ok {
                                error!("[D-12] 库 {} 下载失败 (所有源均不可用或冷却中)", lib.name);
                                if let Ok(mut failed) = failed_libs.lock() {
                                    failed.push(lib.name);
                                }
                            }
                        });
                        handles.push(handle);
                    }

                    for handle in handles {
                        let _ = handle.await;
                    }

                    if is_cancelled(&self.downloads, &version_id) {
                        return Err(DownloadError::Cancelled);
                    }

                    let failed = failed_libs.lock().unwrap();
                    if !failed.is_empty() {
                        let msg = format!("普通库下载失败: {}", failed.join(", "));
                        let mut downloads = self.downloads.lock().unwrap();
                        if let Some(p) = downloads.get_mut(&version_id) {
                            p.status = DownloadStatus::Failed(msg.clone());
                        }
                        return Err(DownloadError::Other(msg));
                    }
                }
                info!("[D-12] 普通库文件下载完成");
            }
        }

        // Set Extracting status
        {
            let mut downloads = self.downloads.lock().unwrap();
            if let Some(p) = downloads.get_mut(&version_id) {
                p.status = DownloadStatus::Extracting;
            }
        }

        // Extract native libraries
        // Bug D-11 修复: 添加重试机制和多源回退 (与普通库一致)
        // Bug D-14 修复: 根据实际系统架构生成正确的 arch 字符串
        if let Some(libraries) = version_data["libraries"].as_array() {
            let natives_dir = self.base_path.join("natives");
            tokio::fs::create_dir_all(&natives_dir).await?;
            let mut failed_natives: Vec<String> = Vec::new();

            // Bug D-14 修复: 根据实际系统架构生成 arch 字符串
            let arch_str = if cfg!(target_arch = "x86_64") {
                "64"
            } else if cfg!(target_arch = "x86") {
                "32"
            } else if cfg!(target_arch = "aarch64") {
                "64"
            } else {
                "64"
            };

            for lib in libraries {
                if lib.get("natives").is_none() {
                    continue;
                }
                let lib_name = lib["name"].as_str().unwrap_or("<unknown>").to_string();
                let natives = match lib["natives"].as_object() {
                    Some(n) => n,
                    None => continue,
                };
                let os_key = if cfg!(target_os = "windows") {
                    "windows"
                } else if cfg!(target_os = "macos") {
                    "osx"
                } else {
                    "linux"
                };
                let classifier_val = match natives.get(os_key) {
                    Some(v) => v,
                    None => continue,
                };
                // Bug D-14 修复: 使用实际架构替换 ${arch}
                let classifier = classifier_val
                    .as_str()
                    .unwrap_or("")
                    .replace("${arch}", arch_str);
                let classifier_data = match lib
                    .get("downloads")
                    .and_then(|d| d.get("classifiers"))
                    .and_then(|c| c.get(classifier.as_str()))
                {
                    Some(d) => d,
                    None => {
                        warn!("Native 库 {} 缺少 classifier 数据, 跳过", lib_name);
                        continue;
                    }
                };
                let original_url = classifier_data["url"].as_str().unwrap_or("");
                // Bug D-11 修复: 多源回退 URL 列表
                let native_urls = self.library_urls(original_url);
                let expected_sha1 = classifier_data["sha1"].as_str().map(|s| s.to_string());
                let native_path = natives_dir.join(format!("{}.jar", classifier));

                if is_cancelled(&self.downloads, &version_id) {
                    return Err(DownloadError::Cancelled);
                }

                // Bug D-11 修复: 3 次重试 + 多源回退
                // 按 oaoi 策略: 候选源中冷却中的源跳过, 压力错误触发 mark_url 冷却
                let mut download_ok = false;
                let mut last_error = String::new();

                'retry: for retry in 0..3u32 {
                    if is_cancelled(&self.downloads, &version_id) {
                        return Err(DownloadError::Cancelled);
                    }
                    if retry > 0 {
                        tokio::time::sleep(std::time::Duration::from_millis(500 * retry as u64)).await;
                    }

                    for url in &native_urls {
                        // 跳过冷却中的源
                        if let Some(snapshot) = self.cooldowns.remaining_for_url(url) {
                            info!(
                                "Native 库 {} 源 {} 在冷却中 (剩余 {:?}s, 原因: {}), 跳过",
                                lib_name, url, snapshot.remaining.as_secs(), snapshot.reason
                            );
                            continue;
                        }
                        match self.client.get(url).send().await {
                            Ok(resp) if resp.status().is_success() => {
                                match resp.bytes().await {
                                    Ok(bytes) => {
                                        // SHA1 校验
                                        if let Some(expected) = &expected_sha1 {
                                            let mut hasher = Sha1::new();
                                            hasher.update(&bytes);
                                            let computed = hex::encode(hasher.finalize());
                                            if &computed != expected {
                                                warn!("Native 库 {} SHA1 校验失败 (重试 {}, 源: {})", lib_name, retry, url);
                                                last_error = format!("SHA1 校验失败");
                                                continue;
                                            }
                                        }
                                        // 异步写入文件
                                        match tokio::fs::write(&native_path, &bytes).await {
                                            Ok(_) => {
                                                download_ok = true;
                                                break 'retry;
                                            }
                                            Err(e) => {
                                                warn!("Native 库 {} 写入失败: {} (重试 {})", lib_name, e, retry);
                                                last_error = format!("写入失败: {}", e);
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        let err_msg = e.to_string();
                                        warn!("Native 库 {} 读取响应失败: {} (源: {}, 重试 {})", lib_name, err_msg, url, retry);
                                        last_error = format!("读取响应失败: {}", err_msg);
                                        if is_source_pressure_error(&err_msg) {
                                            let snap = self.cooldowns.mark_url(url, err_msg, VANILLA_SOURCE_COOLDOWN);
                                            info!("Native 库 {} 源 {} 触发冷却 {:?}s", lib_name, url, snap.remaining);
                                        }
                                    }
                                }
                            }
                            Ok(resp) => {
                                let err_msg = format!("HTTP {}", resp.status());
                                warn!("Native 库 {} {} (源: {}, 重试 {})", lib_name, err_msg, url, retry);
                                last_error = err_msg.clone();
                                if is_source_pressure_error(&err_msg) {
                                    let snap = self.cooldowns.mark_url(url, err_msg, VANILLA_SOURCE_COOLDOWN);
                                    info!("Native 库 {} 源 {} 触发冷却 {:?}s", lib_name, url, snap.remaining);
                                }
                            }
                            Err(e) => {
                                let err_msg = e.to_string();
                                warn!("Native 库 {} 请求失败: {} (源: {}, 重试 {})", lib_name, err_msg, url, retry);
                                last_error = format!("请求失败: {}", err_msg);
                                if is_source_pressure_error(&err_msg) {
                                    let snap = self.cooldowns.mark_url(url, err_msg, VANILLA_SOURCE_COOLDOWN);
                                    info!("Native 库 {} 源 {} 触发冷却 {:?}s", lib_name, url, snap.remaining);
                                }
                            }
                        }
                    }
                }

                if !download_ok {
                    let msg = format!(
                        "Native 库 {} 下载失败 (已重试 3 次): {}",
                        lib_name, last_error
                    );
                    error!("{}", msg);
                    failed_natives.push(lib_name.clone());
                    if lib_name.contains("lwjgl") {
                        let mut downloads = self.downloads.lock().unwrap();
                        if let Some(p) = downloads.get_mut(&version_id) {
                            p.status = DownloadStatus::Failed(msg.clone());
                        }
                        return Err(DownloadError::Other(msg));
                    }
                    continue;
                }

                // 解压 - 使用 spawn_blocking 包装同步 ZIP 操作
                let natives_dir_clone = natives_dir.clone();
                let native_path_clone = native_path.clone();
                let lib_name_clone = lib_name.clone();
                let extract_result = tokio::task::spawn_blocking(move || -> Result<(), DownloadError> {
                    let zip_file = std::fs::File::open(&native_path_clone).map_err(|e| {
                        let msg = format!("Native 库 {} 打开归档失败: {}", lib_name_clone, e);
                        DownloadError::Other(msg)
                    })?;
                    let mut archive = zip::ZipArchive::new(zip_file).map_err(|e| {
                        let msg = format!("Native 库 {} 读取 ZIP 失败: {}", lib_name_clone, e);
                        DownloadError::Other(msg)
                    })?;
                    for i in 0..archive.len() {
                        let mut entry = archive.by_index(i).map_err(|e| {
                            let msg = format!("Native 库 {} 读取条目 {} 失败: {}", lib_name_clone, i, e);
                            DownloadError::Other(msg)
                        })?;
                        let name = entry.mangled_name();
                        let name_str = name.to_string_lossy().to_string();
                        if name_str.contains("META-INF") {
                            continue;
                        }
                        let out_path = natives_dir_clone.join(&name);
                        if let Some(parent) = out_path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        if entry.is_file() {
                            let mut out = std::fs::File::create(&out_path)?;
                            std::io::copy(&mut entry, &mut out)?;
                        }
                    }
                    let _ = std::fs::remove_file(&native_path_clone);
                    Ok(())
                }).await;

                match extract_result {
                    Ok(Ok(())) => {
                        info!("Native 库 {} 提取成功", lib_name);
                    }
                    Ok(Err(e)) => {
                        error!("Native 库 {} 解压失败: {}", lib_name, e);
                        failed_natives.push(lib_name.clone());
                        if lib_name.contains("lwjgl") {
                            return Err(e);
                        }
                    }
                    Err(join_err) => {
                        error!("Native 库 {} 解压任务失败: {}", lib_name, join_err);
                        failed_natives.push(lib_name.clone());
                        if lib_name.contains("lwjgl") {
                            return Err(DownloadError::Other(format!("解压任务失败: {}", join_err)));
                        }
                    }
                }
            }
            if !failed_natives.is_empty() {
                warn!("部分 native 库失败: {}", failed_natives.join(", "));
            }
        }

        // Bug D-01 修复: 下载资源索引与资源对象
        if let Some(asset_index_info) = version_data["assetIndex"].as_object() {
            let asset_index_id = asset_index_info["id"].as_str().unwrap_or(&version_id);
            let asset_index_url = asset_index_info["url"].as_str().unwrap_or("");
            let asset_index_sha1 = asset_index_info["sha1"].as_str();

            let assets_dir = self.base_path.join("assets");
            let indexes_dir = assets_dir.join("indexes");
            let objects_dir = assets_dir.join("objects");
            std::fs::create_dir_all(&indexes_dir)?;
            std::fs::create_dir_all(&objects_dir)?;

            let index_path = indexes_dir.join(format!("{}.json", asset_index_id));

            // 1. 下载资源索引
            // 按 oaoi 策略 (vanilla.rs:562-575, use_mirror=false): 仅使用官方源 (piston-meta),
            // 无 BMCLAPI 兜底, 无冷却。失败即返回错误。
            if asset_index_url.is_empty() {
                return Err(DownloadError::Other("资源索引 URL 为空".to_string()));
            }
            if is_cancelled(&self.downloads, &version_id) {
                return Err(DownloadError::Cancelled);
            }
            let mut index_downloaded = false;
            match self.client.get(asset_index_url).send().await {
                Ok(r) if r.status().is_success() => {
                    let bytes = r.bytes().await?;
                    // SHA1 校验
                    if let Some(expected) = asset_index_sha1 {
                        let mut hasher = Sha1::new();
                        hasher.update(&bytes);
                        if hex::encode(hasher.finalize()) != expected {
                            warn!("[D-01] 资源索引 SHA1 不匹配");
                            return Err(DownloadError::Other("资源索引 SHA1 校验失败".to_string()));
                        }
                    }
                    std::fs::write(&index_path, &bytes)?;
                    index_downloaded = true;
                }
                Ok(r) => {
                    warn!("[D-01] 资源索引 HTTP {}", r.status());
                }
                Err(e) => {
                    warn!("[D-01] 资源索引请求失败: {}", e);
                }
            }
            if !index_downloaded {
                return Err(DownloadError::Other("资源索引下载失败".to_string()));
            }

            // 2. 解析索引, 下载资源对象
            let index_content = std::fs::read_to_string(&index_path)?;
            let index_json: serde_json::Value = serde_json::from_str(&index_content)?;
            let objects = index_json["objects"].as_object()
                .ok_or_else(|| DownloadError::Other("资源索引格式错误".to_string()))?;

            info!("[D-01] 资源对象总数: {}", objects.len());

            // 修复1: 资源对象并发下载 (替代原顺序循环)。
            //
            // 原实现: `for (_, obj) in objects` 顺序下载, 每个对象都要等 RTT。
            // 5000+ 资源对象 × 50ms RTT = 250s, 这是 ZTY 下载慢于 oaoi 的第二大根因。
            //
            // 新实现: 与 oaoi 一致, 全局 16 个文件并发 (Semaphore=16)。
            // - 候选源顺序由 source_priority 决定 (OfficialFirst/MirrorFirst/Auto)
            // - 跳过冷却中的源; 压力错误触发 15s 冷却
            // - SHA1 强制校验 (约束: 文件哈希校验)
            // - 已存在且大小匹配则跳过 (幂等)
            // - 失败对象记入失败列表, 不阻塞其他对象
            {
                use tokio::sync::Semaphore;

                // 收集需要下载的资源对象
                struct AssetDownload {
                    hash: String,
                    size: u64,
                    target_path: PathBuf,
                    candidates: Vec<String>,
                }

                let mut need_download_assets: Vec<AssetDownload> = Vec::new();
                for (_, obj) in objects {
                    let hash = obj["hash"].as_str().unwrap_or("").to_string();
                    let size = obj["size"].as_u64().unwrap_or(0);
                    // Bug D-12 修复: 统一使用 is_valid_sha1 校验 hash 长度和格式
                    if !is_valid_sha1(&hash) { continue; }

                    let sub_dir = &hash[..2];
                    let target_path = objects_dir.join(sub_dir).join(&hash);

                    // 已存在且大小匹配则跳过
                    if target_path.exists() {
                        if let Ok(meta) = std::fs::metadata(&target_path) {
                            if meta.len() == size { continue; }
                        }
                    }

                    // 修复5: 候选源顺序由 source_priority 决定
                    let official_url = format!(
                        "https://resources.download.minecraft.net/{}/{}",
                        sub_dir, hash
                    );
                    let bmclapi_url = format!(
                        "https://bmclapi2.bangbang93.com/assets/{}/{}",
                        sub_dir, hash
                    );
                    let candidates: Vec<String> = match self.source_priority {
                        DownloadSourcePriority::OfficialFirst => vec![official_url, bmclapi_url],
                        DownloadSourcePriority::MirrorFirst => vec![bmclapi_url, official_url],
                        DownloadSourcePriority::Auto => {
                            // 官方域名资源对象, 镜像优先 (国内更快)
                            vec![bmclapi_url, official_url]
                        }
                    };

                    need_download_assets.push(AssetDownload {
                        hash,
                        size,
                        target_path,
                        candidates,
                    });
                }

                let total_assets = need_download_assets.len();
                info!(
                    "[D-01] 需要下载 {} 个资源对象 (并发 {})",
                    total_assets, ASSET_DOWNLOAD_CONCURRENCY
                );

                if !need_download_assets.is_empty() {
                    let semaphore = Arc::new(Semaphore::new(ASSET_DOWNLOAD_CONCURRENCY));
                    let mut handles = Vec::new();
                    let failed_assets: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
                    let client = self.client.clone();
                    let downloads = self.downloads.clone();
                    let cooldowns = self.cooldowns.clone();
                    let version_id_clone = version_id.clone();

                    let mut completed_assets = 0u64;

                    for asset in need_download_assets {
                        let permit = semaphore.clone().acquire_owned().await.unwrap();
                        let client = client.clone();
                        let failed_assets = failed_assets.clone();
                        let downloads = downloads.clone();
                        let cooldowns = cooldowns.clone();
                        let version_id = version_id_clone.clone();

                        let handle = tokio::spawn(async move {
                            let _permit = permit;

                            // 创建父目录
                            if let Some(parent) = asset.target_path.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }

                            if is_cancelled(&downloads, &version_id) {
                                return;
                            }

                            // 多源故障转移: 候选源中冷却中的源跳过, 压力错误触发 mark_url
                            let mut download_ok = false;
                            'asset_outer: for (url_idx, url) in asset.candidates.iter().enumerate() {
                                if is_cancelled(&downloads, &version_id) {
                                    return;
                                }
                                if let Some(snapshot) = cooldowns.remaining_for_url(url) {
                                    info!(
                                        "[D-01] 资源 {} 候选源 {} 在冷却中 (剩余 {:?}s, 原因: {}), 跳过",
                                        asset.hash, url_idx, snapshot.remaining.as_secs(), snapshot.reason
                                    );
                                    continue;
                                }
                                if url_idx > 0 {
                                    info!("[D-01] 资源 {} 切换到回退源 #{}", asset.hash, url_idx);
                                }
                                match client.get(url.as_str()).send().await {
                                    Ok(resp) if resp.status().is_success() => {
                                        match resp.bytes().await {
                                            Ok(bytes) => {
                                                // SHA1 校验 (约束: 强制哈希校验)
                                                let mut hasher = Sha1::new();
                                                hasher.update(&bytes);
                                                if hex::encode(hasher.finalize()) != asset.hash {
                                                    warn!(
                                                        "[D-01] 资源 {} SHA1 校验失败 (源 {})",
                                                        asset.hash, url_idx
                                                    );
                                                    continue;
                                                }
                                                if std::fs::write(&asset.target_path, &bytes).is_ok() {
                                                    download_ok = true;
                                                    break 'asset_outer;
                                                } else {
                                                    warn!(
                                                        "[D-01] 资源 {} 写入失败 (源 {})",
                                                        asset.hash, url_idx
                                                    );
                                                }
                                            }
                                            Err(e) => {
                                                let err_msg = e.to_string();
                                                warn!(
                                                    "[D-01] 资源 {} 读取响应失败: {} (源 {})",
                                                    asset.hash, err_msg, url_idx
                                                );
                                                if is_source_pressure_error(&err_msg) {
                                                    let snap = cooldowns.mark_url(
                                                        url,
                                                        err_msg.clone(),
                                                        VANILLA_SOURCE_COOLDOWN,
                                                    );
                                                    info!(
                                                        "[D-01] 资源 {} 源 {} 触发冷却 {:?}s",
                                                        asset.hash, url_idx, snap.remaining
                                                    );
                                                    break; // 切换到下一个候选源
                                                }
                                            }
                                        }
                                    }
                                    Ok(resp) => {
                                        let err_msg = format!("HTTP {}", resp.status());
                                        warn!(
                                            "[D-01] 资源 {} {} (源 {})",
                                            asset.hash, err_msg, url_idx
                                        );
                                        if is_source_pressure_error(&err_msg) {
                                            let snap = cooldowns.mark_url(
                                                url,
                                                err_msg.clone(),
                                                VANILLA_SOURCE_COOLDOWN,
                                            );
                                            info!(
                                                "[D-01] 资源 {} 源 {} 触发冷却 {:?}s",
                                                asset.hash, url_idx, snap.remaining
                                            );
                                            break; // 切换到下一个候选源
                                        }
                                    }
                                    Err(e) => {
                                        let err_msg = e.to_string();
                                        warn!(
                                            "[D-01] 资源 {} 请求失败: {} (源 {})",
                                            asset.hash, err_msg, url_idx
                                        );
                                        if is_source_pressure_error(&err_msg) {
                                            let snap = cooldowns.mark_url(
                                                url,
                                                err_msg.clone(),
                                                VANILLA_SOURCE_COOLDOWN,
                                            );
                                            info!(
                                                "[D-01] 资源 {} 源 {} 触发冷却 {:?}s",
                                                asset.hash, url_idx, snap.remaining
                                            );
                                            break; // 切换到下一个候选源
                                        }
                                    }
                                }
                            }
                            if !download_ok {
                                if let Ok(mut failed) = failed_assets.lock() {
                                    failed.push(asset.hash.clone());
                                }
                            }
                        });
                        handles.push(handle);
                    }

                    for handle in handles {
                        let _ = handle.await;
                        completed_assets += 1;
                    }

                    if is_cancelled(&self.downloads, &version_id) {
                        return Err(DownloadError::Cancelled);
                    }

                    let failed = failed_assets.lock().unwrap();
                    if !failed.is_empty() {
                        warn!(
                            "[D-01] {} 个资源对象下载失败 (前 10 个): {}",
                            failed.len(),
                            failed.iter().take(10).cloned().collect::<Vec<_>>().join(", ")
                        );
                    }
                    info!(
                        "[D-01] 资源对象下载完成: {}/{} 成功",
                        completed_assets - failed.len() as u64,
                        completed_assets
                    );
                }
            }
            info!("[D-01] 资源对象下载完成");
        }

        {
            let mut downloads = self.downloads.lock().unwrap();
            if let Some(p) = downloads.get_mut(&version_id) {
                p.status = DownloadStatus::Completed;
            }
        }

        info!("Successfully downloaded version: {}", version_id);
        Ok(())
    }

    /// 修复3: 单文件分片并行下载 (移植自 oaoi DownloadManager::download_one)。
    ///
    /// 对单个大文件 (如 client.jar 200MB+) 开启 N 个 HTTP Range 并行切片下载,
    /// 是 ZTY 下载慢于 oaoi 的最大根因的修复。
    ///
    /// 行为对齐 oaoi (installer/vanilla.rs:444-479 + downloader/file_task.rs):
    /// 1. 候选源遍历, 跳过冷却中的源; 失败时若是压力错误则触发 15s 冷却
    /// 2. Range 探测: 不支持 Range 的源降级为单连接流式
    /// 3. 动态切片: 慢连接的分片会被 split_largest_segment 切走后半段, 让快连接接管
    /// 4. 进度推送: 通过 self.downloads HashMap 更新 progress/speed/eta
    /// 5. 取消支持: 通过 is_cancelled 检查
    /// 6. SHA1 强制校验 (约束: 文件哈希校验)
    /// 7. 失败回退到下一个候选源
    /// 8. 全部候选源失败则返回错误
    async fn download_file_segmented(
        &self,
        version_id: &str,
        candidates: &[String],
        dest: &std::path::Path,
        expected_size: u64,
        expected_sha1: Option<&str>,
        max_connections: usize,
        min_split_size: u64,
    ) -> Result<u64, DownloadError> {
        use std::io::SeekFrom;
        use tokio::io::{AsyncSeekExt, AsyncWriteExt};

        // 边界: 空文件
        if expected_size == 0 {
            tokio::fs::File::create(dest).await?;
            return Ok(0);
        }

        for (candidate_idx, candidate_url) in candidates.iter().enumerate() {
            // 跳过冷却中的源
            if let Some(snapshot) = self.cooldowns.remaining_for_url(candidate_url) {
                info!(
                    "[SEG] 候选源 {} 在冷却中 (剩余 {:?}s, 原因: {}), 跳过",
                    candidate_idx,
                    snapshot.remaining.as_secs(),
                    snapshot.reason
                );
                continue;
            }

            if candidate_idx > 0 {
                info!("[SEG] 切换到回退源 #{}: {}", candidate_idx, candidate_url);
            }

            // 1. 探测候选源是否支持 Range
            let probe_result = self.probe_range_support(candidate_url).await;
            let (total_size, accepts_range) = match probe_result {
                Ok((total_opt, ar)) => {
                    let total = match total_opt {
                        Some(t) => t,
                        None => match resolve_total(total_opt, Some(expected_size)) {
                            Ok(Some(t)) => t,
                            _ => expected_size,
                        },
                    };
                    (total, ar)
                }
                Err(e) => {
                    warn!("[SEG] 候选源 {} 探测失败: {}", candidate_idx, e);
                    if is_source_pressure_error(&e) {
                        let snap = self
                            .cooldowns
                            .mark_url(candidate_url, e, VANILLA_SOURCE_COOLDOWN);
                        info!(
                            "[SEG] 候选源 {} 触发冷却 {:?}s",
                            candidate_idx,
                            snap.remaining
                        );
                    }
                    continue;
                }
            };

            // 2. 不支持 Range 则降级为单连接流式
            if !accepts_range {
                info!(
                    "[SEG] 候选源 {} 不支持 Range, 降级为单连接流式",
                    candidate_idx
                );
                return self
                    .download_file_streaming(
                        version_id,
                        candidate_url,
                        dest,
                        total_size,
                        expected_sha1,
                    )
                    .await;
            }

            // 3. 支持 Range, 启动分片并行下载
            let max_conns =
                max_connections_for_size(total_size, min_split_size, max_connections);
            info!(
                "[SEG] 候选源 {} 支持 Range, 文件大小 {} 字节, 使用 {} 个分片并发",
                candidate_idx, total_size, max_conns
            );

            // 创建主文件 (truncate 到目标大小)
            let file = tokio::fs::File::create(dest).await?;
            file.set_len(total_size).await?;
            // 用 Arc<Mutex<File>> 串行化写入, 不同 worker 写不同 offset
            // (File::seek+write 在 OS 层面也是串行的, mutex 开销可忽略)
            let file = Arc::new(tokio::sync::Mutex::new(file));

            // 初始化分片状态机 (单个 [0, total-1] 分片, 后续动态切片)
            let state = Arc::new(FileRuntimeState::fresh(version_id.to_string(), total_size));
            let cancel = Arc::new(AtomicBool::new(false));
            let start_time = std::time::Instant::now();

            // 启动进度汇报任务 (250ms 一次, 与 oaoi progress_tick 一致)
            let progress_state = state.clone();
            let progress_downloads = self.downloads.clone();
            let progress_version_id = version_id.to_string();
            let progress_cancel = cancel.clone();
            let progress_total = total_size;
            let progress_handle = tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    if progress_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let downloaded = current_downloaded(&progress_state);
                    let elapsed = start_time.elapsed().as_secs_f64();
                    let speed = if elapsed > 0.0 {
                        downloaded as f64 / elapsed
                    } else {
                        0.0
                    };
                    let mut downloads = progress_downloads.lock().unwrap();
                    if let Some(p) = downloads.get_mut(&progress_version_id) {
                        p.speed = speed;
                        p.eta = if speed > 0.0 {
                            (progress_total.saturating_sub(downloaded) as f64 / speed) as u64
                        } else {
                            0
                        };
                        p.status = DownloadStatus::Downloading {
                            progress: downloaded,
                            total: progress_total,
                        };
                    }
                    drop(downloads);
                    if all_segments_done(&progress_state) {
                        return;
                    }
                    // 外部取消信号
                    if is_cancelled(&progress_downloads, &progress_version_id) {
                        progress_cancel.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            });

            // 启动 worker 任务
            let mut worker_handles = Vec::new();
            for worker_id in 0..max_conns {
                // reqwest::Client 内部已经是 Arc-based, clone 便宜
                let client = reqwest::Client::clone(self.client.as_ref());
                let url = candidate_url.clone();
                let file = file.clone();
                let state = state.clone();
                let cooldowns = self.cooldowns.clone();
                let cancel = cancel.clone();
                let pool = self.connection_pool.clone();
                let version_id_clone = version_id.to_string();
                let downloads = self.downloads.clone();
                let buffer_size = 64 * 1024usize; // 64KB, 与 oaoi buffer_size 一致

                let handle = tokio::spawn(async move {
                    segment_worker(
                        worker_id,
                        client,
                        url,
                        file,
                        state,
                        cooldowns,
                        cancel,
                        downloads,
                        version_id_clone,
                        pool,
                        buffer_size,
                    )
                    .await;
                });
                worker_handles.push(handle);
            }

            // 等待所有 worker 完成
            for handle in worker_handles {
                let _ = handle.await;
            }

            // 通知进度任务退出
            cancel.store(true, Ordering::Relaxed);
            let _ = progress_handle.await;

            // 检查取消
            if is_cancelled(&self.downloads, version_id) {
                return Err(DownloadError::Cancelled);
            }

            // 检查分片错误
            if let Some(err) = first_segment_error(&state) {
                if err == "cancelled" {
                    return Err(DownloadError::Cancelled);
                }
                warn!(
                    "[SEG] 候选源 {} 分片下载失败: {}",
                    candidate_idx, err
                );
                if is_source_pressure_error(&err) {
                    let snap = self
                        .cooldowns
                        .mark_url(candidate_url, err, VANILLA_SOURCE_COOLDOWN);
                    info!(
                        "[SEG] 候选源 {} 触发冷却 {:?}s",
                        candidate_idx,
                        snap.remaining
                    );
                }
                continue; // 尝试下一个候选源
            }

            // 检查所有分片是否完成
            if !all_segments_done(&state) {
                warn!(
                    "[SEG] 候选源 {} 分片未全部完成, 尝试下一源",
                    candidate_idx
                );
                continue;
            }

            // flush 文件
            {
                let mut f = file.lock().await;
                f.flush().await?;
            }

            let downloaded = current_downloaded(&state);

            // SHA1 校验 (约束: 强制哈希校验)
            if let Some(expected) = expected_sha1 {
                let file_bytes = std::fs::read(dest)?;
                let mut hasher = Sha1::new();
                hasher.update(&file_bytes);
                let computed = hex::encode(hasher.finalize());
                if computed != expected {
                    warn!(
                        "[SEG] SHA1 校验失败: expected {}, got {}",
                        expected, computed
                    );
                    continue; // 尝试下一个候选源
                }
                info!("[SEG] SHA1 校验通过");
            }

            return Ok(downloaded);
        }

        Err(DownloadError::Other(
            "切片下载失败: 所有候选源均不可用或冷却中".to_string(),
        ))
    }

    /// 修复3: 探测候选源是否支持 Range (移植自 oaoi probe_candidate)。
    ///
    /// 发送 `Range: bytes=0-0` 请求, 解析响应:
    /// - 206 Partial Content + Content-Range → 支持 Range, 提取 total
    /// - 200 OK + Content-Length → 不支持 Range, total 从 Content-Length
    /// - 其他 → 失败
    async fn probe_range_support(
        &self,
        url: &str,
    ) -> Result<(Option<u64>, bool), String> {
        let (probe_start, probe_end) = probe_range(1); // 0-0
        let response = self
            .client
            .get(url)
            .header(
                reqwest::header::RANGE,
                format!("bytes={}-{}", probe_start, probe_end),
            )
            .timeout(PROBE_TIMEOUT)
            .send()
            .await
            .map_err(|e| format!("probe request failed: {}", e))?;

        let probe = parse_probe_response(url, response)?;
        Ok((probe.total, probe.accepts_range))
    }

    /// 修复3: 单连接流式下载 (Range 不支持时的降级路径)。
    ///
    /// 与原 client.jar 单连接流式下载行为一致, 用于候选源不支持 Range 的情况。
    async fn download_file_streaming(
        &self,
        version_id: &str,
        url: &str,
        dest: &std::path::Path,
        total_size: u64,
        expected_sha1: Option<&str>,
    ) -> Result<u64, DownloadError> {
        use tokio::io::AsyncWriteExt;

        info!("[STREAM] 开始单连接流式下载: {}", url);

        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| DownloadError::Other(format!("stream request failed: {}", e)))?;

        if !response.status().is_success() {
            return Err(DownloadError::Other(format!(
                "stream request failed: HTTP {}",
                response.status()
            )));
        }

        let total = response.content_length().unwrap_or(total_size);
        let mut file = tokio::fs::File::create(dest).await?;
        let mut stream = response.bytes_stream();
        let mut downloaded = 0u64;
        let start_time = std::time::Instant::now();

        while let Some(chunk) = futures::stream::StreamExt::next(&mut stream).await {
            if is_cancelled(&self.downloads, version_id) {
                let _ = tokio::fs::remove_file(dest).await;
                return Err(DownloadError::Cancelled);
            }
            let chunk = chunk?;
            if let Err(e) = downloader::global_throttle()
                .wait_for_async(chunk.len(), None)
                .await
            {
                let _ = tokio::fs::remove_file(dest).await;
                return Err(DownloadError::Other(format!("限速等待失败: {}", e)));
            }
            file.write_all(&chunk).await?;
            downloaded += chunk.len() as u64;

            let elapsed = start_time.elapsed().as_secs_f64();
            let speed = if elapsed > 0.0 {
                downloaded as f64 / elapsed
            } else {
                0.0
            };
            let mut downloads = self.downloads.lock().unwrap();
            if let Some(p) = downloads.get_mut(version_id) {
                p.speed = speed;
                p.eta = if speed > 0.0 {
                    (total.saturating_sub(downloaded) as f64 / speed) as u64
                } else {
                    0
                };
                p.status = DownloadStatus::Downloading {
                    progress: downloaded,
                    total,
                };
            }
        }

        file.flush().await?;

        // SHA1 校验
        if let Some(expected) = expected_sha1 {
            let file_bytes = std::fs::read(dest)?;
            let mut hasher = Sha1::new();
            hasher.update(&file_bytes);
            let computed = hex::encode(hasher.finalize());
            if computed != expected {
                return Err(DownloadError::Other(format!(
                    "SHA1 verification failed: expected {}, got {}",
                    expected, computed
                )));
            }
            info!("[STREAM] SHA1 校验通过");
        }

        Ok(downloaded)
    }

    pub fn get_progress(&self, version_id: &str) -> Option<DownloadProgress> {
        self.downloads.lock().unwrap().get(version_id).cloned()
    }

    pub fn get_all_progress(&self) -> Vec<DownloadProgress> {
        self.downloads.lock().unwrap().values().cloned().collect()
    }

    pub fn cancel_download(&self, version_id: &str) {
        let mut downloads = self.downloads.lock().unwrap();
        if let Some(p) = downloads.get_mut(version_id) {
            p.status = DownloadStatus::Cancelled;
        } else {
            // 即使下载尚未注册，也插入 Cancelled 状态，
            // 这样 download_version 任务启动后检查 is_cancelled 会立即检测到取消
            downloads.insert(
                version_id.to_string(),
                DownloadProgress {
                    version_id: version_id.to_string(),
                    status: DownloadStatus::Cancelled,
                    speed: 0.0,
                    eta: 0,
                },
            );
        }
    }

    pub fn is_active(&self, version_id: &str) -> bool {
        let guard = self.downloads.lock().unwrap();
        guard
            .get(version_id)
            .map(|p| {
                matches!(
                    p.status,
                    DownloadStatus::Fetching
                        | DownloadStatus::Downloading { .. }
                        | DownloadStatus::Verifying
                        | DownloadStatus::Extracting
                        | DownloadStatus::Paused
                )
            })
            .unwrap_or(false)
    }

    /// 检查指定版本是否已被取消
    pub fn is_cancelled(&self, version_id: &str) -> bool {
        let guard = self.downloads.lock().unwrap();
        guard
            .get(version_id)
            .map(|p| p.status == DownloadStatus::Cancelled)
            .unwrap_or(false)
    }

    /// 暂停指定版本的下载 (已结束的任务不会被改写)
    pub fn pause_download(&self, version_id: &str) -> bool {
        let mut downloads = self.downloads.lock().unwrap();
        if let Some(p) = downloads.get_mut(version_id) {
            if matches!(
                p.status,
                DownloadStatus::Completed
                    | DownloadStatus::Failed(_)
                    | DownloadStatus::Cancelled
                    | DownloadStatus::Paused
            ) {
                return false;
            }
            p.status = DownloadStatus::Paused;
            return true;
        }
        false
    }

    /// 恢复指定版本的下载
    pub fn resume_download(&self, version_id: &str) -> bool {
        let mut downloads = self.downloads.lock().unwrap();
        if let Some(p) = downloads.get_mut(version_id) {
            if p.status == DownloadStatus::Paused {
                p.status = DownloadStatus::Downloading {
                    progress: 0,
                    total: 0,
                };
                return true;
            }
        }
        false
    }

    /// 检查指定版本是否处于暂停状态
    pub fn is_paused(&self, version_id: &str) -> bool {
        let guard = self.downloads.lock().unwrap();
        guard
            .get(version_id)
            .map(|p| p.status == DownloadStatus::Paused)
            .unwrap_or(false)
    }

    /// 标记任务已完成 (刷新页面后据此判断是否仍在安装)
    pub fn mark_completed(&self, version_id: &str) {
        let mut downloads = self.downloads.lock().unwrap();
        if let Some(p) = downloads.get_mut(version_id) {
            p.status = DownloadStatus::Completed;
            p.speed = 0.0;
            p.eta = 0;
        }
    }

    /// 标记任务失败 (取消状态不会被覆盖)
    pub fn mark_failed(&self, version_id: &str, error: String) {
        let mut downloads = self.downloads.lock().unwrap();
        if let Some(p) = downloads.get_mut(version_id) {
            if p.status != DownloadStatus::Cancelled {
                p.status = DownloadStatus::Failed(error);
                p.speed = 0.0;
                p.eta = 0;
            }
        }
    }

    pub fn extract_version_data(&self, version_id: &str, version: &MinecraftVersion, version_data: &serde_json::Value) -> Result<serde_json::Value, DownloadError> {
        let main_class = version_data["mainClass"].as_str().unwrap_or("net.minecraft.client.main.Main").to_string();
        let assets = version_data["assets"].as_str().unwrap_or(version_id).to_string();
        // Bug VD-01 修复: Mojang 版本清单中 majorVersion 字段为数字 (例如 17, 21),
        // 原 `as_str()` 对数字永远返回 None, 导致回退分支失效。
        // 与 commands/version.rs、game_launcher.rs、minecraft_downloader.rs 保持一致,
        // 优先按数字解析; 同时保留对字符串形式的兼容 (防御性处理)。
        let java_version = if let Some(component) = version_data["javaVersion"]["component"].as_str() {
            component.to_string()
        } else if let Some(major) = version_data["javaVersion"]["majorVersion"].as_u64() {
            major.to_string()
        } else if let Some(major) = version_data["javaVersion"]["majorVersion"].as_str() {
            major.to_string()
        } else {
            "21".to_string()
        };

        Ok(serde_json::json!({
            "version_id": version_id,
            "version_type": version.version_type,
            "release_time": version.release_time,
            "time": version.time,
            "main_class": main_class,
            "assets": assets,
            "java_version": java_version,
            "server_jar": false,
            "is_custom": false
        }))
    }
}

fn is_cancelled(
    downloads: &Mutex<HashMap<String, DownloadProgress>>,
    version_id: &str,
) -> bool {
    let guard = downloads.lock().unwrap();
    guard
        .get(version_id)
        .map(|p| p.status == DownloadStatus::Cancelled)
        .unwrap_or(false)
}

/// Bug D-12 修复: 统一 hash 长度校验
/// SHA-1 应为 40 字符, SHA-256 应为 64 字符
fn is_valid_sha1(hash: &str) -> bool {
    if hash.len() != 40 {
        return false;
    }
    hash.chars().all(|c| c.is_ascii_hexdigit())
}

#[allow(dead_code)]
fn is_valid_sha256(hash: &str) -> bool {
    if hash.len() != 64 {
        return false;
    }
    hash.chars().all(|c| c.is_ascii_hexdigit())
}

/// 修复3: 分片下载 worker (移植自 oaoi file_task.rs segment worker)。
///
/// 每个 worker 循环:
/// 1. 从全局连接池获取许可 (限制总并发连接数)
/// 2. 从 state 获取下一个待运行的分片 (或动态切片产生的新分片)
/// 3. 发送 Range 请求
/// 4. 流式写入文件对应偏移
/// 5. 更新 segment.cursor
/// 6. 分片完成后 mark done, 释放连接许可, 继续获取下一个分片
/// 7. 失败时 mark segment failed, 释放许可
/// 8. 取消信号置位时立即返回
async fn segment_worker(
    worker_id: usize,
    client: reqwest::Client,
    url: String,
    file: Arc<tokio::sync::Mutex<tokio::fs::File>>,
    state: Arc<FileRuntimeState>,
    cooldowns: Arc<SourceCooldowns>,
    cancel: Arc<AtomicBool>,
    downloads: Arc<Mutex<HashMap<String, DownloadProgress>>>,
    version_id: String,
    pool: Arc<ConnectionPool>,
    buffer_size: usize,
) {
    use std::io::SeekFrom;
    use tokio::io::{AsyncSeekExt, AsyncWriteExt};

    loop {
        if cancel.load(Ordering::Relaxed) || is_cancelled(&downloads, &version_id) {
            return;
        }

        // 获取下一个待运行的分片 (若所有分片已被占用, 尝试动态切片)
        let segment = match next_waiting_segment(&state) {
            Some(s) => s,
            None => {
                // 没有可运行分片, 尝试 split_largest_segment 切出新的
                let new_seg = split_largest_segment(&state, JAR_MIN_SPLIT_SIZE);
                match new_seg {
                    Some(s) => s,
                    None => {
                        // 没有可切的分片, 说明所有分片都在跑或都完成
                        // 等待一会儿再检查
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        if all_segments_done(&state) {
                            return;
                        }
                        continue;
                    }
                }
            }
        };

        // 获取连接池许可 (阻塞, 限制全局总连接数)
        let permit = match pool.acquire(&cancel) {
            Ok(p) => p,
            Err(_) => {
                segment.mark_stopped();
                return;
            }
        };

        // 发送 Range 请求
        let start = segment.cursor.load(Ordering::Relaxed);
        let end = segment.end.load(Ordering::Relaxed);
        if start > end {
            segment.mark_stopped();
            let _ = permit; // 释放许可
            continue;
        }
        let range_header = format!("bytes={}-{}", start, end);
        let response = client
            .get(url.as_str())
            .header(reqwest::header::RANGE, range_header.clone())
            .timeout(Duration::from_secs(30))
            .send()
            .await;

        let response = match response {
            Ok(r) if r.status() == reqwest::StatusCode::PARTIAL_CONTENT || r.status().is_success() => r,
            Ok(r) => {
                let err_msg = format!("HTTP {}", r.status());
                warn!(
                    "[SEG-W{}] 分片 {} Range 请求失败: {}",
                    worker_id, segment.id, err_msg
                );
                if is_source_pressure_error(&err_msg) {
                    let snap = cooldowns.mark_url(&url, err_msg.clone(), VANILLA_SOURCE_COOLDOWN);
                    info!(
                        "[SEG-W{}] 分片 {} 源触发冷却 {:?}s",
                        worker_id, segment.id, snap.remaining
                    );
                }
                segment.fail(format!("range request failed: {}", err_msg));
                let _ = permit;
                return;
            }
            Err(e) => {
                let err_msg = e.to_string();
                warn!(
                    "[SEG-W{}] 分片 {} Range 请求失败: {}",
                    worker_id, segment.id, err_msg
                );
                if is_source_pressure_error(&err_msg) {
                    let snap = cooldowns.mark_url(&url, err_msg.clone(), VANILLA_SOURCE_COOLDOWN);
                    info!(
                        "[SEG-W{}] 分片 {} 源触发冷却 {:?}s",
                        worker_id, segment.id, snap.remaining
                    );
                }
                segment.fail(format!("range request error: {}", err_msg));
                let _ = permit;
                return;
            }
        };

        // 流式写入文件对应偏移
        let mut stream = response.bytes_stream();
        let mut current_offset = start;
        let mut error: Option<String> = None;

        while let Some(chunk_result) = futures::stream::StreamExt::next(&mut stream).await {
            if cancel.load(Ordering::Relaxed) || is_cancelled(&downloads, &version_id) {
                segment.fail("cancelled".to_string());
                let _ = permit;
                return;
            }
            match chunk_result {
                Ok(chunk) => {
                    let chunk_len = chunk.len() as u64;
                    if let Err(e) = downloader::global_throttle()
                        .wait_for_async(chunk.len(), Some(cancel.as_ref()))
                        .await
                    {
                        error = Some(if e == "cancelled" {
                            "cancelled".to_string()
                        } else {
                            format!("限速等待失败: {}", e)
                        });
                        break;
                    }
                    // 写入文件对应偏移 (串行化, 不同 worker 写不同 offset)
                    {
                        let mut f = file.lock().await;
                        if let Err(e) = f.seek(SeekFrom::Start(current_offset)).await {
                            error = Some(format!("seek failed: {}", e));
                            break;
                        }
                        if let Err(e) = f.write_all(&chunk).await {
                            error = Some(format!("write failed: {}", e));
                            break;
                        }
                    }
                    current_offset += chunk_len;
                    segment.cursor.fetch_add(chunk_len, Ordering::Relaxed);
                    segment.record_write(chunk_len);
                }
                Err(e) => {
                    error = Some(format!("stream read failed: {}", e));
                    break;
                }
            }
        }

        drop(permit);

        if let Some(err) = error {
            warn!(
                "[SEG-W{}] 分片 {} 流式写入失败: {}",
                worker_id, segment.id, err
            );
            segment.fail(err);
            return;
        }

        // 分片完成
        let end = segment.end.load(Ordering::Relaxed);
        let cursor = segment.cursor.load(Ordering::Relaxed);
        if cursor > end {
            segment.done.store(true, Ordering::Relaxed);
        } else {
            // cursor 未到达 end, 标记完成 (理论上不该发生, 防御性处理)
            warn!(
                "[SEG-W{}] 分片 {} 未完成: cursor={}, end={}",
                worker_id, segment.id, cursor, end
            );
            segment.done.store(true, Ordering::Relaxed);
        }
        segment.mark_stopped();
    }
}
