use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

// 统一下载器子模块 (移植自 oaoi): 源冷却 / 限速 / 健康判断 / Range 探测 / 候选源规划
// + 连接池 / 分片状态机 / 下载专用 runtime
pub mod downloader;

// 引入源冷却模块 (按 oaoi 策略: 官方源优先, BMCLAPI 回退, 压力错误触发 15s 冷却)
use downloader::pool::ConnectionPool;
use downloader::source_cooldown::SourceCooldowns;

/// 原版下载源冷却时长 (与 oaoi vanilla_download_options.source_cooldown_duration 一致)
const VANILLA_SOURCE_COOLDOWN: Duration = Duration::from_secs(15);

/// 下载源优先级策略。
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

