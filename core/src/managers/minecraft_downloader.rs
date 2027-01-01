use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::io::AsyncSeekExt;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use tracing::{debug, error, info, warn};

use crate::managers::version_download::downloader::{
    global_connection_pool, global_source_cooldowns, is_source_pressure_error, max_connections_for_size,
    parse_probe_response, plan_candidates, CandidateHealth, CandidateHealthAction, CandidateHealthConfig,
    DownloadCandidate, DownloadControl, DownloadEngineOptions, DEFAULT_COOLDOWN_SECS,
};

// ============================================================================
// 多镜像源配置
// 优先级: BMCLAPI (国内快) > 清华镜像 > Mojang 官方
// ============================================================================

/// Minecraft 下载源配置
#[derive(Debug, Clone, Default)]
pub struct DownloadSources {
    /// 版本清单地址（支持多地址回退）
    pub version_manifest_urls: Vec<&'static str>,
    /// 资源下载地址（替换 https://resources.download.minecraft.net/）
    pub resource_base_urls: Vec<&'static str>,
    /// 资源索引文件地址（BMCLAPI 根路径不含 /assets，官方用 asset_index.url 直接回退）
    pub asset_index_base_urls: Vec<&'static str>,
    /// 库文件地址（替换 https://libraries.minecraft.net/）
    pub library_base_urls: Vec<&'static str>,
    /// Mojang Java 运行时地址
    pub mojang_java_base_urls: Vec<&'static str>,
}

impl DownloadSources {
    pub fn new() -> Self {
        // 源配置遵循 BMCLAPI 官方文档 https://bmclapidoc.bangbang93.com/
        // 仅保留 3 个源: BMCLAPI (默认, 国内镜像) > Mojang 官方 > 清华镜像
        // BMCLAPI 已镜像 Forge/NeoForge/Fabric 的官方 maven 内容 (见文档中各映射规则),
        // 因此不再需要单独配置 Forge/NeoForge/Fabric 官方 maven 源.
        // Quilt 库因 BMCLAPI 上游 bug 暂不可用, 由 library_urls_for_lib 兜底官方 maven.
        Self {
            // 版本清单: BMCLAPI > Mojang 官方 (清华不镜像此接口)
            version_manifest_urls: vec![
                "https://bmclapi2.bangbang93.com/mc/game/version_manifest_v2.json",
                "https://launchermeta.mojang.com/mc/game/version_manifest_v2.json",
            ],
            // 资源文件: BMCLAPI > Mojang 官方
            resource_base_urls: vec![
                "https://bmclapi2.bangbang93.com/assets",
                "https://resources.download.minecraft.net",
            ],
            // 资源索引文件: BMCLAPI 根路径 (无 /assets), 空条目触发 replace_version_url 回退官方
            asset_index_base_urls: vec![
                "https://bmclapi2.bangbang93.com",
                "",
            ],
            // 库文件: BMCLAPI > Mojang 官方 > 清华镜像 (共 3 个源)
            // BMCLAPI 已镜像 Forge/NeoForge/Fabric 的库 (https://bmclapi2.bangbang93.com/maven),
            // 不再单独配置这些加载器的官方 maven 源.
            library_base_urls: vec![
                "https://bmclapi2.bangbang93.com/maven",
                "https://libraries.minecraft.net",
                "https://mirrors.tuna.tsinghua.edu.cn/minecraft/libs",
            ],
            // Mojang Java Runtime: BMCLAPI > Mojang 官方
            mojang_java_base_urls: vec![
                "https://bmclapi2.bangbang93.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json",
                "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json",
            ],
        }
    }

    /// 替换 version.json 中的 URL 为镜像源
    /// 支持：
    /// - launchermeta.mojang.com / launcher.mojang.com / piston-meta.mojang.com / piston-data.mojang.com → 镜像基础
    /// - https://libraries.minecraft.net/ → BMCLAPI maven
    /// - https://resources.download.minecraft.net/ → BMCLAPI assets
    ///
    /// 注意: 替换目标必须以 '/' 结尾, 否则原 URL 中被匹配掉的斜杠会丢失,
    /// 导致 `bmclapi2.bangbang93.comv1/...` 这类缺斜杠的非法 URL。
    pub fn replace_version_url(&self, url: &str) -> String {
        // 镜像基础地址, 保证以 '/' 结尾, 避免拼接时丢失路径分隔符
        let manifest_base = format!("{}/", self.version_manifest_base().trim_end_matches('/'));
        let library_base = format!("{}/", self.library_base_urls[0].trim_end_matches('/'));
        let resource_base = format!("{}/", self.resource_base_urls[0].trim_end_matches('/'));

        let mut replaced = url
            // 版本 JSON 和相关文件 (含 piston-meta / piston-data, 用于版本元数据与对象下载)
            .replace("https://launchermeta.mojang.com/", &manifest_base)
            .replace("http://launchermeta.mojang.com/", &manifest_base)
            .replace("https://launcher.mojang.com/", &manifest_base)
            .replace("http://launcher.mojang.com/", &manifest_base)
            .replace("https://launcher.files.minecraft.net/", &manifest_base)
            .replace("http://launcher.files.minecraft.net/", &manifest_base)
            .replace("https://piston-meta.mojang.com/", &manifest_base)
            .replace("http://piston-meta.mojang.com/", &manifest_base)
            .replace("https://piston-data.mojang.com/", &manifest_base)
            .replace("http://piston-data.mojang.com/", &manifest_base)
            // 库文件：libraries.minecraft.net → BMCLAPI maven
            .replace("https://libraries.minecraft.net/", &library_base)
            .replace("http://libraries.minecraft.net/", &library_base)
            // 资源文件：resources.download.minecraft.net → BMCLAPI assets
            .replace("https://resources.download.minecraft.net/", &resource_base)
            .replace("http://resources.download.minecraft.net/", &resource_base);
        replaced
    }

    /// 获取版本清单基础地址（用于替换 manifest URL）
    pub fn version_manifest_base(&self) -> String {
        let url = self.version_manifest_urls[0];
        url.trim_end_matches("/mc/game/version_manifest_v2.json")
            .to_string()
    }

    /// 将 library 路径转为所有候选镜像 URL 列表（用于多源故障转移）
    ///
    /// Bug-070 修复：原实现 `for base in &self.library_base_urls` 循环首次迭代即 return，
    /// 等价于仅使用第一个源，其余镜像源永远用不到。现改为返回所有候选 URL，
    /// 供调用方逐一尝试直至成功或全部失败。
    ///
    /// 返回顺序：配置的所有非空库镜像源（BMCLAPI > 清华 > 官方等），
    /// 若全为空则兜底 Mojang 官方源。
    /// Bug-070 修复: 返回库文件的所有候选 URL (所有镜像源 + Mojang 官方兜底).
    /// 此前该函数为死代码且实现具有误导性 (循环收集但调用方未使用).
    /// 现统一为返回所有候选 URL 的 Vec, 供调用方按序尝试.
    pub fn library_url(&self, lib_path: &str) -> Vec<String> {
        let mut urls: Vec<String> = Vec::new();
        // 收集所有非空镜像源
        for base in &self.library_base_urls {
            if !base.is_empty() {
                urls.push(format!("{}/{}", base.trim_end_matches('/'), lib_path));
            }
        }
        // 兜底：所有配置源都为空时回退到 Mojang 官方源
        if urls.is_empty() {
            urls.push(format!("https://libraries.minecraft.net/{}", lib_path));
        }
        urls
    }

    /// 根据库名智能选择源顺序并构造候选 URL 列表.
    ///
    /// 源配置遵循 BMCLAPI 官方文档 https://bmclapidoc.bangbang93.com/:
    /// - BMCLAPI 已镜像 Forge/NeoForge/Fabric 的官方 maven 内容,
    ///   因此这些库直接走默认 3 源顺序 (BMCLAPI > Mojang > 清华) 即可.
    /// - Quilt 库因 BMCLAPI 上游 bug 暂不可用 (文档明确标注),
    ///   必须从 Quilt 官方 maven 下载, 因此对 `org.quiltmc:` 库优先使用官方源.
    ///
    /// 这样既保持简洁的 3 源配置, 又能处理 Quilt 的特殊情况.
    pub fn library_urls_for_lib(&self, lib_name: &str, lib_path: &str) -> Vec<String> {
        let quilt_maven = "https://maven.quiltmc.org/repository/release";

        // Quilt 库: BMCLAPI 上游 bug 导致 404, 必须从官方 maven 下载
        let is_quilt_lib = lib_name.starts_with("org.quiltmc:");

        let mut urls: Vec<String> = Vec::new();

        if is_quilt_lib {
            // Quilt 自己的库: 优先官方 maven, 再尝试默认源作为回退 (以防官方 maven 不可用)
            urls.push(format!("{}/{}", quilt_maven.trim_end_matches('/'), lib_path));
            for base in &self.library_base_urls {
                if !base.is_empty() {
                    urls.push(format!("{}/{}", base.trim_end_matches('/'), lib_path));
                }
            }
        } else {
            // 其他库 (含 Forge/NeoForge/Fabric): 走默认 3 源顺序
            // BMCLAPI 已镜像 Forge/NeoForge/Fabric 的 maven 内容, 无需特殊处理
            for base in &self.library_base_urls {
                if !base.is_empty() {
                    urls.push(format!("{}/{}", base.trim_end_matches('/'), lib_path));
                }
            }
        }

        // 兜底：所有配置源都为空时回退到 Mojang 官方源
        if urls.is_empty() {
            urls.push(format!("https://libraries.minecraft.net/{}", lib_path));
        }
        urls
    }

    /// 将资源 hash 路径转为镜像 URL 列表
    /// Bug-070 修复: 返回所有候选 URL 而非仅第一个, 供调用方按序尝试.
    pub fn resource_url(&self, sub_dir: &str, hash: &str) -> Vec<String> {
        let mut urls: Vec<String> = Vec::new();
        for base in &self.resource_base_urls {
            if !base.is_empty() {
                urls.push(format!("{}/{}/{}", base.trim_end_matches('/'), sub_dir, hash));
            }
        }
        if urls.is_empty() {
            urls.push(format!("https://resources.download.minecraft.net/{}/{}", sub_dir, hash));
        }
        urls
    }

    /// Mojang Java Runtime 全量列表 URL
    pub fn mojang_java_all_url(&self) -> String {
        self.mojang_java_base_urls[0].to_string()
    }
}


#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ManifestVersion {
    pub id: String,
    #[serde(rename = "type")]
    pub version_type: String,
    pub url: String,
    pub time: String,
    #[serde(rename = "releaseTime")]
    pub release_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VersionManifest {
    pub latest: HashMap<String, String>,
    pub versions: Vec<ManifestVersion>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ArtifactInfo {
    pub path: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DownloadsField {
    pub artifact: Option<ArtifactInfo>,
    #[serde(default)]
    pub classifiers: Option<std::collections::HashMap<String, ArtifactInfo>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OsRule {
    pub name: Option<String>,
    // Bug D-11 修复: 添加 arch 字段支持架构规则评估
    #[serde(default)]
    pub arch: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RuleFeatures {
    #[serde(default, rename = "is_demo_user")]
    pub is_demo_user: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LibraryRule {
    pub action: String,
    pub os: Option<OsRule>,
    // Bug D-11 修复: 添加 features 字段支持特性规则评估
    #[serde(default)]
    pub features: Option<RuleFeatures>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LibraryEntry {
    pub name: String,
    pub downloads: Option<DownloadsField>,
    pub rules: Option<Vec<LibraryRule>>,
    #[serde(default)]
    pub natives: Option<std::collections::HashMap<String, String>>,
    /// Fabric/Quilt profile 风格: 只有 maven 根地址, 没有 downloads.artifact
    #[serde(default)]
    pub url: Option<String>,
    /// Fabric/Quilt profile 风格的顶层哈希与大小
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClientDownload {
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Downloads {
    pub client: ClientDownload,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AssetIndexInfo {
    pub id: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JavaVersion {
    pub component: String,
    #[serde(rename = "majorVersion")]
    pub major_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VersionJson {
    pub id: String,
    pub libraries: Vec<LibraryEntry>,
    #[serde(rename = "assetIndex")]
    pub asset_index: AssetIndexInfo,
    pub downloads: Downloads,
    #[serde(rename = "mainClass", default)]
    pub main_class: Option<String>,
    #[serde(default)]
    pub assets: Option<String>,
    #[serde(rename = "javaVersion", default)]
    pub java_version: Option<JavaVersion>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LibraryInfo {
    pub name: String,
    pub path: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<i64>,
    /// Fabric/Quilt 风格库的直接 maven 根地址 (用于镜像失败时兜底)
    pub direct_base: Option<String>,
}

#[derive(Clone)]
pub struct MinecraftDownloader {
    pub base_path: PathBuf,
    /// 游戏目录名（如 ".minecraft"），相对 base_path 解析；若为绝对路径则直接使用
    pub game_directory: String,
    pub http_client: Client,
    pub sources: DownloadSources,
    /// 暂停/取消控制 (仅版本下载任务注入)
    control: Option<Arc<DownloadControl>>,
}

impl MinecraftDownloader {
    pub fn new(base_path: PathBuf) -> Self {
        Self::with_game_directory(base_path, ".minecraft".to_string())
    }

    /// 使用指定的游戏目录创建下载器
    /// - `game_directory` 为绝对路径时直接使用
    /// - `game_directory` 为相对路径时基于 `base_path` 解析
    pub fn with_game_directory(base_path: PathBuf, game_directory: String) -> Self {
        let client = Client::builder()
            .user_agent("ZestToYouLauncher/1.0")
            .timeout(std::time::Duration::from_secs(300))
            // 连接超时收紧到 8 秒: 源不可达时尽快回退到下一个镜像/本地缓存,
            // 避免启动在 0% 卡住十几秒后才失败
            .connect_timeout(std::time::Duration::from_secs(8))
            .pool_max_idle_per_host(5)
            .build()
            .unwrap_or_else(|_| Client::new());

        let game_directory = if game_directory.is_empty() {
            ".minecraft".to_string()
        } else {
            game_directory
        };

        MinecraftDownloader {
            base_path,
            game_directory,
            http_client: client,
            sources: DownloadSources::new(),
            control: None,
        }
    }

    /// 注入暂停/取消控制, 使下载过程中可以暂停与恢复
    pub fn with_control(mut self, control: Arc<DownloadControl>) -> Self {
        self.control = Some(control);
        self
    }

    fn mc_dir(&self) -> PathBuf {
        let p = std::path::Path::new(&self.game_directory);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.base_path.join(&self.game_directory)
        }
    }

    pub fn versions_dir(&self) -> PathBuf {
        self.mc_dir().join("versions")
    }

    fn libraries_dir(&self) -> PathBuf {
        self.mc_dir().join("libraries")
    }

    fn assets_dir(&self) -> PathBuf {
        self.mc_dir().join("assets")
    }

    fn objects_dir(&self) -> PathBuf {
        self.assets_dir().join("objects")
    }

    fn indexes_dir(&self) -> PathBuf {
        self.assets_dir().join("indexes")
    }

    pub async fn get_version_manifest(&self) -> Result<VersionManifest, String> {
        info!("获取Minecraft版本清单...");

        // 每次用户发起下载都从干净的冷却表开始, 避免上一轮失败留下的冷却把这一轮的首选源挡掉
        global_source_cooldowns().clear();

        // 本地清单缓存: 网络不可达时仍能启动已下载的版本, 避免启动卡在 0% 后失败
        let cache_path = self.mc_dir().join("version_manifest_v2.json");
        let cached_text = fs::read_to_string(&cache_path).ok();

        // 按优先级尝试多个清单地址
        for (i, url) in self.sources.version_manifest_urls.iter().enumerate() {
            if i > 0 {
                info!("尝试备用清单源: {}", url);
            }
            match self.fetch_json::<VersionManifest>(url).await {
                Ok(manifest) => {
                    info!("成功获取版本清单 (来源: {})，共 {} 个版本", url, manifest.versions.len());
                    // 写入缓存 (尽力而为, 失败不影响启动)
                    if let Ok(text) = serde_json::to_string(&manifest) {
                        if let Err(e) = fs::write(&cache_path, text) {
                            warn!("版本清单缓存写入失败: {}", e);
                        }
                    }
                    return Ok(manifest);
                }
                Err(e) => {
                    warn!("清单源 {} 失败: {}", url, e);
                }
            }
        }

        // 全部源失败: 回退到本地缓存
        if let Some(text) = cached_text {
            if let Ok(manifest) = serde_json::from_str::<VersionManifest>(&text) {
                warn!(
                    "所有版本清单源均不可达，使用本地缓存 ({} 个版本)",
                    manifest.versions.len()
                );
                return Ok(manifest);
            }
        }

        Err("所有版本清单源均无法访问".to_string())
    }

    /// 通用的多源 JSON 获取（尝试所有源，返回第一个成功的）
    async fn fetch_json<T: serde::de::DeserializeOwned>(&self, url: &str) -> Result<T, String> {
        let text = self
            .http_client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("请求失败: {}", e))?
            .text()
            .await
            .map_err(|e| format!("读取响应失败: {}", e))?;

        serde_json::from_str(&text)
            .map_err(|e| format!("解析 JSON 失败: {}", e))
    }

    pub async fn get_version_json(&self, version_id: &str) -> Result<VersionJson, String> {
        info!("获取版本 {} 的详细JSON...", version_id);

        let mc_dir = self.mc_dir();
        let version_id_str = version_id.to_string();

        // Bug 修复: 先检查本地缓存, 命中则直接返回, 避免每次都拉取版本清单.
        // 这对模组加载器版本的父版本 (原版) 尤其重要: 父版本 JSON 在下载时已写入本地,
        // 后续启动无需再访问网络. 同时也提升原版版本的启动速度.
        let (cached_text, _json_path) = tokio::task::spawn_blocking(move || {
            let version_dir = mc_dir.join("versions").join(&version_id_str);
            let json_path = version_dir.join(format!("{}.json", version_id_str));

            if !json_path.exists() {
                return Ok::<(Option<String>, PathBuf), String>((None, json_path));
            }

            let content = match fs::read_to_string(&json_path) {
                Ok(c) => c,
                Err(_) => return Ok((None, json_path)),
            };

            // 仅当本地 JSON 能成功反序列化为 VersionJson 时才视为有效缓存.
            // 模组加载器 profile JSON (含 inheritsFrom 但缺少 downloads/assetIndex)
            // 无法通过此校验, 会继续走清单 + 下载流程 (但这种情况不应发生,
            // 因为调用方应传入父版本 ID).
            if serde_json::from_str::<VersionJson>(&content).is_ok() {
                Ok((Some(content), json_path))
            } else {
                Ok((None, json_path))
            }
        }).await.map_err(|e| format!("文件读取任务失败: {}", e))??;

        if let Some(text) = cached_text {
            let parsed: VersionJson =
                serde_json::from_str(&text).map_err(|e| format!("解析版本JSON失败: {}", e))?;
            info!("版本 {} JSON 命中本地缓存", version_id);
            return Ok(parsed);
        }

        let manifest = self.get_version_manifest().await?;
        // 本地目录名可能带时间戳后缀 (如 "26.3-20261230153012345"), 清单里只有基础 ID,
        // 查不到时去掉后缀再查一次, 避免本地 JSON 被删后无法重新拉取.
        let lookup_id = if manifest.versions.iter().any(|v| v.id == version_id) {
            version_id.to_string()
        } else {
            crate::utils::version_display_id(version_id)
        };
        let version = manifest
            .versions
            .iter()
            .find(|v| v.id == lookup_id)
            .ok_or_else(|| format!("版本 {} 未在清单中找到", version_id))?;

        let version_url = version.url.clone();

        // 多源回退: 生成所有候选 URL 列表
        let mut candidate_urls: Vec<String> = Vec::new();
        // 先加各镜像源版本
        for base in &self.sources.version_manifest_urls {
            let base = base.trim_end_matches("/mc/game/version_manifest_v2.json");
            let replaced = version_url
                .replace("https://launchermeta.mojang.com/", &format!("{}/", base.trim_end_matches('/')))
                .replace("http://launchermeta.mojang.com/", &format!("{}/", base.trim_end_matches('/')))
                .replace("https://piston-meta.mojang.com/", &format!("{}/", base.trim_end_matches('/')))
                .replace("http://piston-meta.mojang.com/", &format!("{}/", base.trim_end_matches('/')));
            if !candidate_urls.contains(&replaced) {
                candidate_urls.push(replaced);
            }
        }
        // 最后加官方源
        if !candidate_urls.contains(&version_url) {
            candidate_urls.push(version_url.clone());
        }

        // 依次尝试各源
        let mut last_error = String::new();
        let mut downloaded_text: Option<String> = None;

        for (i, url) in candidate_urls.iter().enumerate() {
            if i > 0 {
                info!("版本 JSON 尝试备用源 ({}/{}: {}", i + 1, candidate_urls.len(), url);
            }

            if let Some(snapshot) = global_source_cooldowns().remaining_for_url(url) {
                debug!(
                    "版本 JSON 跳过冷却中的源 {} (剩余 {}s, {})",
                    url,
                    snapshot.remaining.as_secs(),
                    snapshot.reason
                );
                last_error = format!("源 {} 处于冷却中 ({})", url, snapshot.reason);
                continue;
            }

            match self.http_client.get(url).send().await {
                Ok(response) if response.status().is_success() => {
                    match response.text().await {
                        Ok(text) => {
                            match serde_json::from_str::<VersionJson>(&text) {
                                Ok(_) => {
                                    downloaded_text = Some(text);
                                    break;
                                }
                                Err(e) => {
                                    last_error = format!("解析版本JSON失败: {}", e);
                                    warn!("版本 JSON 从 {} 下载成功但解析失败: {}", url, e);
                                }
                            }
                        }
                        Err(e) => {
                            last_error = format!("读取版本JSON响应失败: {}", e);
                            warn!("版本 JSON 从 {} 读取响应失败: {}", url, e);
                        }
                    }
                }
                Ok(response) => {
                    last_error = format!("下载版本JSON失败: HTTP {}", response.status());
                    warn!("版本 JSON 从 {} 下载失败: HTTP {}", url, response.status());
                    Self::cooldown_if_pressured(url, &last_error);
                }
                Err(e) => {
                    last_error = format!("请求版本JSON失败 (URL: {}): {}", url, e);
                    warn!("版本 JSON 从 {} 请求失败: {}", url, e);
                    Self::cooldown_if_pressured(url, &last_error);
                }
            }
        }

        let text = downloaded_text.ok_or_else(|| {
            format!("所有版本 JSON 源均失败: {}", last_error)
        })?;

        let parsed: VersionJson =
            serde_json::from_str(&text).map_err(|e| format!("解析版本JSON失败: {}", e))?;

        let json_path = self.versions_dir().join(version_id).join(format!("{}.json", version_id));
        let text_clone = text.clone();
        let json_path_for_write = json_path.clone();
        tokio::task::spawn_blocking(move || {
            // Bug 修复: 确保版本目录存在后再写入 JSON 文件, 否则在首次下载时
            // versions/<version_id>/ 目录尚未创建, fs::File::create 会因父目录
            // 不存在而失败 (Windows os error 3: 系统找不到指定的路径).
            if let Some(parent) = json_path_for_write.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("创建版本目录失败: {}", e))?;
            }
            let mut file = fs::File::create(&json_path_for_write)
                .map_err(|e| format!("创建版本JSON文件失败: {}", e))?;
            file.write_all(text_clone.as_bytes())
                .map_err(|e| format!("写入版本JSON失败: {}", e))?;
            Ok::<(), String>(())
        }).await.map_err(|e| format!("文件写入任务失败: {}", e))??;

        info!("版本JSON保存到: {:?}", json_path);
        Ok(parsed)
    }

    fn cooldown_if_pressured(url: &str, error: &str) {
        // 源卡死 / 过慢不属于 HTTP 压力错误, 但同样不该再被优先命中, 一并进冷却
        let stalled = error.starts_with("源不稳定:");
        if !stalled && !is_source_pressure_error(error) {
            return;
        }
        let reason: String = error.chars().take(80).collect();
        global_source_cooldowns().mark_url(
            url,
            reason,
            std::time::Duration::from_secs(DEFAULT_COOLDOWN_SECS),
        );
        debug!("源 {} 进入冷却 {}s", url, DEFAULT_COOLDOWN_SECS);
    }

    pub async fn download_libraries(
        &self,
        version_json: &VersionJson,
        callback: Box<dyn Fn(f64, String) + Send>,
    ) -> Result<usize, String> {
        self.download_libraries_with_cancel(version_json, callback, None).await
    }

    /// Bug L-08 修复: 带取消标志的库下载
    pub async fn download_libraries_with_cancel(
        &self,
        version_json: &VersionJson,
        callback: Box<dyn Fn(f64, String) + Send>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<usize, String> {
        info!("开始下载版本 {} 的库文件...", version_json.id);

        let libs_dir = self.libraries_dir();
        tokio::task::spawn_blocking({
            let libs_dir = libs_dir.clone();
            move || {
                fs::create_dir_all(&libs_dir)
                    .map_err(|e| format!("创建库目录失败: {}", e))
            }
        }).await.map_err(|e| format!("创建目录任务失败: {}", e))??;

        let os = current_os_name();

        // 收集普通库 + 原生 classifier 库
        let mut all_libs: Vec<LibraryInfo> = version_json
            .libraries
            .iter()
            .filter(|lib| should_include_library(lib))
            .filter_map(|lib| {
                // 1) 标准 version.json: downloads.artifact
                if let Some(artifact) = lib
                    .downloads
                    .as_ref()
                    .and_then(|d| d.artifact.as_ref())
                {
                    return Some(LibraryInfo {
                        name: lib.name.clone(),
                        path: artifact.path.clone(),
                        url: artifact.url.clone(),
                        sha1: artifact.sha1.clone(),
                        size: artifact.size,
                        direct_base: None,
                    });
                }

                // 2) Fabric/Quilt profile 风格: 只有 name + maven 根 url,
                //    没有 downloads.artifact. 缺少这段会导致 fabric-loader 等库永远不被下载,
                //    启动时报告 ClassNotFoundException: KnotClient.
                let base_url = lib.url.as_ref()?.trim_end_matches('/').to_string();
                let path = Self::maven_path_from_name(&lib.name)?;
                Some(LibraryInfo {
                    name: lib.name.clone(),
                    path,
                    url: base_url.clone(),
                    sha1: lib.sha1.clone(),
                    size: lib.size,
                    direct_base: Some(base_url),
                })
            })
            .collect();

        // 添加原生 classifier 库（如 natives-windows）
        // 模板里的 ${arch} 必须按当前架构替换, 否则 1.7.10 这类 natives-windows-${arch}
        // 的库永远不会被下载, 而完整性校验用的是替换后的名字, 导致校验永远失败。
        let native_arch_suffix = if current_arch_name() == "x86" { "32" } else { "64" };
        for lib in version_json.libraries.iter() {
            if !should_include_library(lib) {
                continue;
            }
            if let Some(natives) = &lib.natives {
                if let Some(classifier_template) = natives.get(os) {
                    let substituted = classifier_template.replace("${arch}", native_arch_suffix);
                    if let Some(downloads) = &lib.downloads {
                        if let Some(classifiers) = &downloads.classifiers {
                            let native_artifact = classifiers
                                .get(&substituted)
                                .or_else(|| classifiers.get(classifier_template));
                            if let Some(native_artifact) = native_artifact {
                                all_libs.push(LibraryInfo {
                                    name: format!("{}:{}", lib.name, substituted),
                                    path: native_artifact.path.clone(),
                                    url: native_artifact.url.clone(),
                                    sha1: native_artifact.sha1.clone(),
                                    size: native_artifact.size,
                                    direct_base: None,
                                });
                            }
                        }
                    }
                }
            }
        }

        let total = all_libs.len();
        info!("需要处理 {} 个库文件 (含原生)", total);

        // 预检查文件是否已存在（批量 spawn_blocking）
        let libs_dir_clone = libs_dir.clone();
        let all_libs_clone = all_libs.clone();
        let existing = tokio::task::spawn_blocking(move || {
            let mut result: Vec<bool> = Vec::with_capacity(total);
            for lib in &all_libs_clone {
                let target_path = libs_dir_clone.join(&lib.path);
                let mut exists = target_path.exists();
                if exists {
                    if let Some(expected_size) = lib.size {
                        if let Ok(meta) = fs::metadata(&target_path) {
                            if meta.len() != expected_size as u64 {
                                exists = false;
                            }
                        }
                    }
                }
                result.push(exists);
            }
            result
        }).await.map_err(|e| format!("文件检查任务失败: {}", e))?;

        let skipped = existing.iter().filter(|&&e| e).count();
        info!("已存在跳过 {} 个，需要下载 {} 个", skipped, total - skipped);

        // 回调初始进度
        if skipped > 0 {
            let pct = if total > 0 { (skipped as f64 / total as f64) * 100.0 } else { 100.0 };
            callback(pct, format!("已存在 {} 个，跳过", skipped));
        }

        // 需要下载的库（带上原始索引）
        let need_download: Vec<(usize, LibraryInfo)> = all_libs
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !existing[*i])
            .map(|(i, lib)| (i, lib))
            .collect();

        if need_download.is_empty() {
            info!("所有库文件已存在，无需下载");
            return Ok(0);
        }

        // 并发下载
        let downloaded = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let failed = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        // Bug D-03 修复(方案B): 收集失败库文件名称列表, 返回包含详细信息的错误
        let failed_names: std::sync::Arc<std::sync::Mutex<Vec<String>>> =
            std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let callback = std::sync::Arc::new(std::sync::Mutex::new(callback));
        let total_arc = total;
        let skipped_arc = skipped;

        let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(
            DownloadEngineOptions::default().max_active_files,
        ));
        let mut handles: Vec<tokio::task::JoinHandle<()>> = Vec::new();

        for (_orig_index, lib) in need_download {
            // Bug L-08 修复: 每个文件下载前检查取消标志
            if let Some(ref flag) = cancel_flag {
                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                    // 取消已触发, abort 所有已 spawn 的任务
                    for h in &handles { h.abort(); }
                    return Err("下载已取消".to_string());
                }
            }
            let permit = semaphore.clone().acquire_owned().await.map_err(|e| e.to_string())?;
            let libs_dir = libs_dir.clone();
            let sources = self.sources.clone();
            let client = self.http_client.clone();
            let downloaded = downloaded.clone();
            let failed = failed.clone();
            let failed_names = failed_names.clone();
            let callback = callback.clone();
            let cancel_for_task = cancel_flag.clone();
            let control_for_task = self.control.clone();

            let handle = tokio::spawn(async move {
                let _permit = permit;
                let target_path = libs_dir.join(&lib.path);

                // Bug D-09 修复: 异步任务中的同步 IO 改用异步或 spawn_blocking
                // 父目录创建已在 download_file_impl 中异步处理, 此处省略

                // Bug 修复: 缩短重试次数 (5 → 3) 和退避时间, 避免 BMCLAPI 限流时
                // 单文件最坏 15 秒 (1+2+4+8) 退避 × 数千文件 = 数小时卡死.
                const MAX_RETRIES: usize = 3;
                let mut success = false;

                'retry: for retry in 0..MAX_RETRIES {
                    // Bug L-08 修复: 每次重试前检查取消
                    if let Some(ref cf) = cancel_for_task {
                        if cf.load(std::sync::atomic::Ordering::SeqCst) {
                            return; // 取消, 不再重试
                        }
                    }
                    if retry > 0 {
                        // 退避: 0.5s, 1s (缩短等待, 让限流更快暴露为失败)
                        tokio::time::sleep(std::time::Duration::from_millis(500 * (1 << (retry - 1)))).await;
                    }

                    // Bug 修复 (日志.txt): 使用智能源选择.
                    // 原 `for base in &sources.library_base_urls` 仅按配置顺序尝试镜像源,
                    // 对 Forge/NeoForge 自己发布的库 (net.minecraftforge:* / net.neoforged:*)
                    // 必然 404, 因为镜像源不镜像这些库.
                    // 改用 library_urls_for_lib 根据库名优先尝试对应官方 maven.
                    let mut candidates = sources.library_urls_for_lib(&lib.name, &lib.path);
                    // Fabric/Quilt profile 库: 镜像不命中时回退到其声明的 maven 根地址
                    if let Some(base) = &lib.direct_base {
                        let direct = format!("{}/{}", base.trim_end_matches('/'), lib.path);
                        if !candidates.iter().any(|url| url == &direct) {
                            candidates.push(direct);
                        }
                    }
                    // 按冷却表重排: 冷却中的源后移, 其余保持配置顺序
                    let candidates: Vec<String> = plan_candidates(
                        candidates
                            .into_iter()
                            .map(|url| DownloadCandidate { url, priority: 0 })
                            .collect(),
                        global_source_cooldowns(),
                        &DownloadEngineOptions::default(),
                    )
                    .into_iter()
                    .map(|candidate| candidate.url)
                    .collect();
                    for lib_url in &candidates {
                        // Bug L-08 修复: 每个源尝试前检查取消
                        if let Some(ref cf) = cancel_for_task {
                            if cf.load(std::sync::atomic::Ordering::SeqCst) {
                                return;
                            }
                        }

                        if let Some(snapshot) = global_source_cooldowns().remaining_for_url(lib_url) {
                            debug!(
                                "库 {} 跳过冷却中的源 {} (剩余 {}s, {})",
                                lib.name,
                                lib_url,
                                snapshot.remaining.as_secs(),
                                snapshot.reason
                            );
                            continue;
                        }

                        match Self::download_file_impl(&client, lib_url, &target_path, lib.size, cancel_for_task.clone(), None, control_for_task.as_deref()).await {
                            Ok(_) => {
                                if let Some(sha) = &lib.sha1 {
                                    // Bug D-09 修复: SHA1 校验放入 spawn_blocking
                                    let tp = target_path.clone();
                                    let sha_clone = sha.clone();
                                    let sha_ok = tokio::task::spawn_blocking(move || {
                                        verify_sha1(&tp, &sha_clone).unwrap_or(false)
                                    }).await.unwrap_or(false);

                                    if sha_ok {
                                        success = true;
                                        break 'retry;
                                    } else {
                                        warn!("库 {} SHA1 校验失败，重试 ({}/{})", lib.name, retry + 1, MAX_RETRIES);
                                        // Bug D-09 修复: 异步删除文件
                                        let _ = tokio::fs::remove_file(&target_path).await;
                                        break; // 跳出 candidates 循环, 进入下一轮 retry
                                    }
                                } else {
                                    success = true;
                                    break 'retry;
                                }
                            }
                            Err(e) => {
                                Self::cooldown_if_pressured(lib_url, &format!("库下载失败: {}", e));
                                if e.contains("567") && lib_url.contains("bmclapi") {
                                    debug!("库 {} 从 {} 下载失败 (BMCLAPI限流): {}", lib.name, lib_url, e);
                                } else {
                                    warn!("库 {} 从 {} 下载失败 ({}/{}): {}", lib.name, lib_url, retry + 1, MAX_RETRIES, e);
                                }
                            }
                        }
                    }
                }

                if success {
                    downloaded.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                } else {
                    failed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    // Bug D-03 修复(方案B): 记录失败的库文件名
                    if let Ok(mut names) = failed_names.lock() {
                        names.push(lib.name.clone());
                    }
                }

                let completed = skipped_arc + downloaded.load(std::sync::atomic::Ordering::SeqCst)
                    + failed.load(std::sync::atomic::Ordering::SeqCst);
                let pct = if total_arc > 0 { (completed as f64 / total_arc as f64) * 100.0 } else { 100.0 };
                let msg = if success {
                    format!("下载: {}", lib.name)
                } else {
                    format!("失败: {}", lib.name)
                };
                if let Ok(cb) = callback.lock() {
                    cb(pct, msg);
                }
            });
            handles.push(handle);
        }

        // Bug L-08 修复: 等待任务期间持续检查取消标志, 触发则 abort 未完成的任务
        for handle in handles {
            // 取消标志已触发: 中止所有剩余任务并立即返回
            if let Some(ref flag) = cancel_flag {
                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                    handle.abort();
                    continue;
                }
            }
            let _ = handle.await;
        }

        // Bug L-08 修复: 取消触发后立即返回错误
        if let Some(ref flag) = cancel_flag {
            if flag.load(std::sync::atomic::Ordering::SeqCst) {
                return Err("下载已取消".to_string());
            }
        }

        let final_downloaded = downloaded.load(std::sync::atomic::Ordering::SeqCst);
        let final_failed = failed.load(std::sync::atomic::Ordering::SeqCst);
        info!(
            "库下载完成: 下载 {}, 跳过 {}, 失败 {}, 共 {}",
            final_downloaded, skipped, final_failed, total
        );

        // Bug D-03 修复(方案B): 库文件下载失败时返回错误, 包含失败的库文件列表
        if final_failed > 0 {
            let names = failed_names.lock()
                .map(|n| n.join(", "))
                .unwrap_or_else(|_| "<unknown>".to_string());
            return Err(format!(
                "{} 个库文件下载失败: {}",
                final_failed, names
            ));
        }

        Ok(final_downloaded)
    }

    pub async fn download_assets(
        &self,
        version_json: &VersionJson,
        callback: Box<dyn Fn(f64, String) + Send>,
    ) -> Result<usize, String> {
        self.download_assets_with_cancel(version_json, callback, None, true).await
    }

    /// Bug L-08 修复: 带取消标志的资源文件下载
    /// verify_hash: 是否对已存在的资源对象做 SHA1 校验 (关闭启动前完整性校验时仅校验大小)
    pub async fn download_assets_with_cancel(
        &self,
        version_json: &VersionJson,
        callback: Box<dyn Fn(f64, String) + Send>,
        cancel_flag: Option<Arc<AtomicBool>>,
        verify_hash: bool,
    ) -> Result<usize, String> {
        info!(
            "开始下载版本 {} 的资源文件 (asset index: {})...",
            version_json.id, version_json.asset_index.id
        );

        let assets_dir = self.assets_dir();
        let objects_dir = self.objects_dir();
        let indexes_dir = self.indexes_dir();

        // 目录创建使用 spawn_blocking
        tokio::task::spawn_blocking({
            let ad = assets_dir.clone();
            let od = objects_dir.clone();
            let id = indexes_dir.clone();
            move || {
                fs::create_dir_all(&ad).map_err(|e| format!("创建资源目录失败: {}", e))?;
                fs::create_dir_all(&od).map_err(|e| format!("创建对象目录失败: {}", e))?;
                fs::create_dir_all(&id).map_err(|e| format!("创建索引目录失败: {}", e))?;
                Ok::<(), String>(())
            }
        }).await.map_err(|e| format!("创建目录任务失败: {}", e))??;

        let index_path = indexes_dir.join(format!("{}.json", version_json.asset_index.id));
        let index_sha = version_json.asset_index.sha1.clone();
        let index_size = version_json.asset_index.size;

        // 检查索引文件完整性
        let index_needs_download = tokio::task::spawn_blocking({
            let ip = index_path.clone();
            let is = index_size;
            let isha = index_sha.clone();
            move || {
                if !ip.exists() {
                    return Ok::<bool, String>(true);
                }
                if let Some(expected_sha) = isha.as_deref() {
                    if !verify_index_integrity(&ip, Some(expected_sha), is) {
                        return Ok::<bool, String>(true);
                    }
                }
                Ok::<bool, String>(false)
            }
        }).await.map_err(|e| format!("索引检查任务失败: {}", e))??;

        if index_needs_download {
            // Bug L-08 修复: 下载索引前检查取消
            if let Some(ref flag) = cancel_flag {
                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                    return Err("下载已取消".to_string());
                }
            }
            info!("下载资源索引文件...");
            if index_path.exists() {
                let _ = tokio::task::spawn_blocking({
                    let ip = index_path.clone();
                    move || fs::remove_file(&ip)
                }).await;
            }
            // 多源回退下载索引
            let mut downloaded = false;
            let mut last_error = String::new();
            for base in &self.sources.asset_index_base_urls {
                // Bug L-08 修复: 每个源尝试前检查取消
                if let Some(ref flag) = cancel_flag {
                    if flag.load(std::sync::atomic::Ordering::SeqCst) {
                        return Err("下载已取消".to_string());
                    }
                }
                let index_url = if !base.is_empty() {
                    format!("{}/indexes/{}.json", base.trim_end_matches('/'), version_json.asset_index.id)
                } else {
                    version_json.asset_index.url.clone()
                };
                match self.download_file(&index_url, &index_path, index_size).await {
                    Ok(_) => {
                        let sha_ok = if let Some(sha) = &index_sha {
                            let sha = sha.clone();
                            let ip = index_path.clone();
                            match tokio::task::spawn_blocking(move || verify_sha1(&ip, &sha)).await {
                                Ok(Ok(ok)) => ok,
                                Ok(Err(e)) => {
                                    error!("索引校验错误: {}", e);
                                    false
                                }
                                Err(e) => {
                                    error!("SHA1验证任务失败: {}", e);
                                    false
                                }
                            }
                        } else {
                            true
                        };
                        if sha_ok {
                            info!("资源索引 SHA1 校验通过");
                            downloaded = true;
                            break;
                        }
                        let _ = tokio::task::spawn_blocking({
                            let ip = index_path.clone();
                            move || fs::remove_file(&ip)
                        }).await;
                        last_error = format!("资源索引 SHA1 校验失败 ({})", index_url);
                        warn!("{}", last_error);
                    }
                    Err(e) => {
                        last_error = e.clone();
                        warn!("资源索引从 {} 下载失败: {}", base, e);
                    }
                }
            }
            if !downloaded {
                return Err(format!("资源索引所有镜像源均下载失败: {}", last_error));
            }
        } else {
            info!("使用已存在的资源索引文件");
        }

        let index_content = tokio::task::spawn_blocking({
            let ip = index_path.clone();
            move || {
                fs::read_to_string(&ip).map_err(|e| format!("读取索引文件失败: {}", e))
            }
        }).await.map_err(|e| format!("读取索引文件任务失败: {}", e))??;

        let index_json: AssetIndexData = serde_json::from_str(&index_content)
            .map_err(|e| format!("解析资源索引JSON失败: {}", e))?;

        // 保留完整信息：hash 就是 SHA1
        let objects_vec: Vec<(String, i64)> = index_json
            .objects
            .into_iter()
            .map(|(_k, v)| (v.hash, v.size))
            .collect();

        let total = objects_vec.len();
        info!("需要处理 {} 个资源对象", total);

        // 批量预检查文件存在性（SHA1 校验确保文件完整）
        // 资源文件数量可能有数千个, SHA1 校验整体耗时较长.
        // 在阻塞任务内部定期检查取消标志, 用户取消后可立即中止, 而不是等全部校验跑完.
        // 同时使用持久化缓存记录 (大小, 修改时间): 未变化的文件直接认为完整, 避免每次启动全量哈希.
        let objects_dir_clone = objects_dir.clone();
        let objects_vec_clone = objects_vec.clone();
        let cancel_for_check = cancel_flag.clone();
        let assets_cache_path = self.base_path.join("assets_verify_cache.json");
        let assets_cache: HashMap<String, (u64, i64)> =
            std::fs::read_to_string(&assets_cache_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
        let (existing, new_cache, cache_dirty) =
            tokio::task::spawn_blocking(move || -> Result<(Vec<bool>, HashMap<String, (u64, i64)>, bool), String> {
                let mut cache = assets_cache;
                let mut dirty = false;
                let mut result: Vec<bool> = Vec::with_capacity(total);
                for (index, (hash, size)) in objects_vec_clone.iter().enumerate() {
                    if index % 64 == 0 {
                        if let Some(flag) = &cancel_for_check {
                            if flag.load(std::sync::atomic::Ordering::SeqCst) {
                                return Err("下载已取消".to_string());
                            }
                        }
                    }
                    // Bug D-12 修复: 统一使用 is_valid_sha1 校验 hash 长度和格式
                    if !is_valid_sha1(hash) {
                        result.push(true);
                        continue;
                    }
                    let sub_dir = &hash[..2];
                    let target_path = objects_dir_clone.join(sub_dir).join(hash);
                    let mut exists = false;
                    if let Ok(meta) = fs::metadata(&target_path) {
                        if meta.len() == *size as u64 {
                            exists = true;
                            if verify_hash {
                                let mtime_nanos = meta
                                    .modified()
                                    .ok()
                                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                    .map(|d| d.as_secs() as i64 * 1_000_000_000 + d.subsec_nanos() as i64)
                                    .unwrap_or(0);
                                // 大小与修改时间都未变化: 直接复用上次的校验结果
                                let cached_ok = cache
                                    .get(hash)
                                    .map_or(false, |&(c_size, c_mtime)| {
                                        c_size == meta.len() && c_mtime == mtime_nanos
                                    });
                                if !cached_ok {
                                    if let Ok(file) = fs::File::open(&target_path) {
                                        let mut hasher = sha1::Sha1::new();
                                        let mut buffer = [0u8; 16384];
                                        let mut reader = std::io::BufReader::new(file);
                                        loop {
                                            match reader.read(&mut buffer) {
                                                Ok(0) => break,
                                                Ok(n) => hasher.update(&buffer[..n]),
                                                Err(_) => break,
                                            }
                                        }
                                        let result = hasher.finalize();
                                        let hex = result.iter().map(|b| format!("{:02x}", b)).collect::<String>();
                                        if hex != hash.to_lowercase() {
                                            exists = false;
                                        } else {
                                            cache.insert(hash.clone(), (meta.len(), mtime_nanos));
                                            dirty = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    result.push(exists);
                }
                Ok((result, cache, dirty))
            }).await.map_err(|e| format!("文件检查任务失败: {}", e))??;

        // 校验通过后写回缓存, 后续启动无需再次哈希未变化的资源文件
        if cache_dirty {
            if let Ok(json) = serde_json::to_string(&new_cache) {
                if let Err(e) = std::fs::write(&assets_cache_path, json) {
                    warn!("写入资源校验缓存失败: {}", e);
                }
            }
        }

        let skipped = existing.iter().filter(|&&e| e).count();
        info!("已存在跳过 {} 个，需要下载 {} 个", skipped, total - skipped);

        if skipped > 0 {
            let pct = if total > 0 { (skipped as f64 / total as f64) * 100.0 } else { 100.0 };
            callback(pct, format!("已存在 {} 个，跳过", skipped));
        }

        // 需要下载的对象
        let need_download: Vec<(usize, String, i64)> = objects_vec
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !existing[*i])
            .map(|(i, (hash, size))| (i, hash, size))
            .collect();

        if need_download.is_empty() {
            info!("所有资源文件已存在，无需下载");
            return Ok(0);
        }

        // 并发下载资源
        let downloaded = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let failed = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let callback = std::sync::Arc::new(std::sync::Mutex::new(callback));
        let total_arc = total;
        let skipped_arc = skipped;

        let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(
            DownloadEngineOptions::default().max_active_files,
        ));
        let mut handles: Vec<tokio::task::JoinHandle<()>> = Vec::new();

        let sources = self.sources.clone();
        let client = self.http_client.clone();

        const MAX_RETRIES: usize = 3;

        for (_orig_index, hash, size) in need_download {
            // Bug L-08 修复: 每个文件下载前检查取消标志
            if let Some(ref flag) = cancel_flag {
                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                    for h in &handles { h.abort(); }
                    return Err("下载已取消".to_string());
                }
            }
            let permit = semaphore.clone().acquire_owned().await.map_err(|e| e.to_string())?;
            let objects_dir = objects_dir.clone();
            let sources = sources.clone();
            let client = client.clone();
            let downloaded = downloaded.clone();
            let failed = failed.clone();
            let callback = callback.clone();
            let cancel_for_task = cancel_flag.clone();
            let control_for_task = self.control.clone();

            let handle = tokio::spawn(async move {
                let _permit = permit;
                // Bug D-12 修复: 统一使用 is_valid_sha1 校验 hash 长度和格式
                if !is_valid_sha1(&hash) {
                    return;
                }
                let sub_dir = &hash[..2];
                let target_path = objects_dir.join(sub_dir).join(&hash);

                let parent_dir = objects_dir.join(sub_dir);
                let _ = fs::create_dir_all(&parent_dir);

                let mut success = false;

                'retry: for retry in 0..MAX_RETRIES {
                    // Bug L-08 修复: 每次重试前检查取消
                    if let Some(ref cf) = cancel_for_task {
                        if cf.load(std::sync::atomic::Ordering::SeqCst) {
                            return;
                        }
                    }
                    if retry > 0 {
                        // 退避: 0.5s, 1s (缩短等待, 避免 BMCLAPI 限流时数千文件累积导致数小时卡死)
                        tokio::time::sleep(std::time::Duration::from_millis(500 * (1 << (retry - 1)))).await;
                    }
                    let asset_candidates: Vec<String> = sources
                        .resource_base_urls
                        .iter()
                        .map(|base| {
                            if !base.is_empty() {
                                format!("{}/{}/{}", base.trim_end_matches('/'), sub_dir, hash)
                            } else {
                                format!("https://resources.download.minecraft.net/{}/{}", sub_dir, hash)
                            }
                        })
                        .collect();
                    let asset_candidates: Vec<String> = plan_candidates(
                        asset_candidates
                            .into_iter()
                            .map(|url| DownloadCandidate { url, priority: 0 })
                            .collect(),
                        global_source_cooldowns(),
                        &DownloadEngineOptions::default(),
                    )
                    .into_iter()
                    .map(|candidate| candidate.url)
                    .collect();
                    for url in &asset_candidates {
                        // Bug L-08 修复: 每个源尝试前检查取消
                        if let Some(ref cf) = cancel_for_task {
                            if cf.load(std::sync::atomic::Ordering::SeqCst) {
                                return;
                            }
                        }

                        if let Some(snapshot) = global_source_cooldowns().remaining_for_url(url) {
                            debug!(
                                "资源 {} 跳过冷却中的源 {} (剩余 {}s, {})",
                                hash,
                                url,
                                snapshot.remaining.as_secs(),
                                snapshot.reason
                            );
                            continue;
                        }

                        match Self::download_file_impl(&client, url, &target_path, Some(size), cancel_for_task.clone(), None, control_for_task.as_deref()).await {
                            Ok(_) => {
                                let sha_ok = tokio::task::spawn_blocking({
                                    let tp = target_path.clone();
                                    let h = hash.clone();
                                    move || {
                                        let mut file = match std::fs::File::open(&tp) {
                                            Ok(f) => f,
                                            Err(_) => return false,
                                        };
                                        let mut hasher = sha1::Sha1::new();
                                        let mut buffer = [0u8; 16384];
                                        loop {
                                            match std::io::Read::read(&mut file, &mut buffer) {
                                                Ok(0) => break,
                                                Ok(n) => hasher.update(&buffer[..n]),
                                                Err(_) => return false,
                                            }
                                        }
                                        let result = hasher.finalize();
                                        let hex = result.iter().map(|b| format!("{:02x}", b)).collect::<String>();
                                        hex == h.to_lowercase()
                                    }
                                }).await.unwrap_or(false);

                                if sha_ok {
                                    success = true;
                                    break 'retry;
                                } else {
                                    warn!("资源 {} SHA1 校验失败，重试 ({}/{})", hash, retry + 1, MAX_RETRIES);
                                    let _ = std::fs::remove_file(&target_path);
                                }
                            }
                            Err(e) => {
                                Self::cooldown_if_pressured(url, &format!("资源下载失败: {}", e));
                                if e.contains("567") && url.contains("bmclapi") {
                                    debug!("资源 {} 从 {} 下载失败 (BMCLAPI限流): {}", hash, url, e);
                                } else {
                                    warn!("资源 {} 从 {} 下载失败: {}", hash, url, e);
                                }
                            }
                        }
                    }
                }

                if success {
                    downloaded.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                } else {
                    failed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }

                let completed = skipped_arc + downloaded.load(std::sync::atomic::Ordering::SeqCst)
                    + failed.load(std::sync::atomic::Ordering::SeqCst);
                let pct = if total_arc > 0 { (completed as f64 / total_arc as f64) * 100.0 } else { 100.0 };
                let msg = if success {
                    format!("下载: {}", hash)
                } else {
                    format!("失败: {}", hash)
                };
                if let Ok(cb) = callback.lock() {
                    cb(pct, msg);
                }
            });
            handles.push(handle);
        }

        // Bug L-08 修复: 等待任务期间持续检查取消标志, 触发则 abort 未完成的任务
        for handle in handles {
            if let Some(ref flag) = cancel_flag {
                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                    handle.abort();
                    continue;
                }
            }
            let _ = handle.await;
        }

        // Bug L-08 修复: 取消触发后立即返回错误
        if let Some(ref flag) = cancel_flag {
            if flag.load(std::sync::atomic::Ordering::SeqCst) {
                return Err("下载已取消".to_string());
            }
        }

        let final_downloaded = downloaded.load(std::sync::atomic::Ordering::SeqCst);
        let final_failed = failed.load(std::sync::atomic::Ordering::SeqCst);
        info!(
            "资源下载完成: 下载 {}, 跳过 {}, 失败 {}, 共 {}",
            final_downloaded, skipped, final_failed, total
        );

        if final_failed > 0 {
            return Err(format!(
                "资源下载失败 {} 个文件，共 {} 个",
                final_failed, total
            ));
        }

        Ok(final_downloaded)
    }

    pub async fn download_version_jar(
        &self,
        version_json: &VersionJson,
        progress_callback: Option<&(dyn Fn(u64, u64) + Send + Sync)>,
    ) -> Result<PathBuf, String> {
        self.download_version_jar_with_cancel(version_json, progress_callback, None)
            .await
    }

    pub async fn download_version_jar_with_cancel(
        &self,
        version_json: &VersionJson,
        progress_callback: Option<&(dyn Fn(u64, u64) + Send + Sync)>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<PathBuf, String> {
        let dest_id = version_json.id.clone();
        self.download_version_jar_to_with_cancel(version_json, &dest_id, progress_callback, cancel_flag)
            .await
    }

    /// 把客户端 JAR 下载到指定版本 ID 的目录.
    ///
    /// 清单 JSON 的 id 与本地目录名可能不一致 (本地目录带时间戳后缀),
    /// 此时按清单 ID 下载会写进另一个目录, 启动器随后仍找不到 JAR.
    pub async fn download_version_jar_to_with_cancel(
        &self,
        version_json: &VersionJson,
        dest_version_id: &str,
        progress_callback: Option<&(dyn Fn(u64, u64) + Send + Sync)>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<PathBuf, String> {
        info!("下载版本 {} 的客户端JAR (目标目录: {})...", version_json.id, dest_version_id);

        let versions_dir = self.versions_dir();
        let version_id_str = dest_version_id.to_string();
        let jar_path = versions_dir.join(&version_id_str).join(format!("{}.jar", version_id_str));

        tokio::task::spawn_blocking({
            let vd = versions_dir.clone();
            move || {
                fs::create_dir_all(&vd).map_err(|e| format!("创建版本目录失败: {}", e))
            }
        }).await.map_err(|e| format!("创建目录任务失败: {}", e))??;

        let client = &version_json.downloads.client;
        // 将 JAR URL 替换为镜像源
        let jar_url = self.sources.replace_version_url(&client.url);
        let original_url = client.url.clone();
        let jar_size = client.size;
        let jar_sha = client.sha1.clone();

        // 文件检查使用 spawn_blocking
        let jar_exists = tokio::task::spawn_blocking({
            let jp = jar_path.clone();
            let js = jar_size;
            move || {
                if !jp.exists() {
                    return Ok::<bool, String>(false);
                }
                if let Some(expected_size) = js {
                    if let Ok(meta) = fs::metadata(&jp) {
                        return Ok::<bool, String>(meta.len() == expected_size as u64);
                    }
                }
                Ok::<bool, String>(false)
            }
        }).await.map_err(|e| format!("文件检查任务失败: {}", e))??;

        if jar_exists {
            info!("客户端JAR已存在且大小匹配: {:?}", jar_path);
            // 文件已存在时也通知一次 100% 进度
            if let Some(cb) = progress_callback {
                let total = jar_size.map(|s| s as u64).unwrap_or(0);
                cb(total, total);
            }
            return Ok(jar_path);
        }

        // Bug D-04 修复(方案B): 统一重试策略 - 5 次重试 + 指数退避.
        // Bug D-05 修复: 通过 download_file_with_progress 实现进度回调.
        // Bug 修复: BMCLAPI 首次失败后, 后续重试一律使用官方源, 不再交替回 BMCLAPI.
        const MAX_RETRIES: u32 = 5;
        let mut last_error = String::new();
        let mut use_official = false;

        for attempt in 0..MAX_RETRIES {
            if attempt > 0 {
                // 指数退避: 1s, 2s, 4s, 8s
                let backoff = 1000u64 * (1 << (attempt - 1));
                tokio::time::sleep(std::time::Duration::from_millis(backoff)).await;
                info!("JAR 下载重试 {}/{}", attempt + 1, MAX_RETRIES);
            }

            // 首次用 BMCLAPI 镜像源; 一旦失败则切换到官方源并保持
            let current_url = if use_official {
                original_url.clone()
            } else {
                jar_url.clone()
            };

            match Self::download_file_impl(
                &self.http_client,
                &current_url,
                &jar_path,
                jar_size,
                cancel_flag.clone(),
                progress_callback,
                self.control.as_deref(),
            )
            .await
            {
                Ok(_) => {
                    // Bug D-04 修复: 下载完成后校验 SHA1, 校验失败则删除文件并重试
                    if let Some(sha) = &jar_sha {
                        let sha = sha.clone();
                        let jar_path_clone = jar_path.clone();
                        let sha_ok = tokio::task::spawn_blocking(move || {
                            verify_sha1(&jar_path_clone, &sha)
                        }).await.map_err(|e| format!("SHA1验证任务失败: {}", e))??;
                        if sha_ok {
                            info!("客户端JAR SHA1校验通过");
                            info!("客户端JAR下载完成: {:?}", jar_path);
                            return Ok(jar_path);
                        } else {
                            warn!("客户端JAR SHA1校验失败, 删除并重试 (attempt {}/{})", attempt + 1, MAX_RETRIES);
                            let _ = tokio::task::spawn_blocking({
                                let jp = jar_path.clone();
                                move || fs::remove_file(&jp)
                            }).await;
                            last_error = "SHA1校验失败".to_string();
                            // SHA1 校验失败说明镜像源文件可能损坏, 切换到官方源
                            if !use_official {
                                use_official = true;
                                info!("SHA1 校验失败, 切换到官方源重试");
                            }
                            continue;
                        }
                    } else {
                        info!("客户端JAR下载完成: {:?}", jar_path);
                        return Ok(jar_path);
                    }
                }
                Err(e) => {
                    Self::cooldown_if_pressured(&current_url, &format!("客户端JAR下载失败: {}", e));
                    warn!("JAR 下载失败 ({}/{}): {}", attempt + 1, MAX_RETRIES, e);
                    last_error = e;
                    // 删除不完整文件
                    let _ = tokio::task::spawn_blocking({
                        let jp = jar_path.clone();
                        move || fs::remove_file(&jp)
                    }).await;
                    // BMCLAPI 失败后切换到官方源并保持, 不再交替回 BMCLAPI
                    if !use_official {
                        use_official = true;
                        info!("JAR 下载回退到官方源");
                    }
                }
            }
        }

        Err(format!("JAR 下载失败, 已重试 {} 次: {}", MAX_RETRIES, last_error))
    }

    pub async fn verify_version_integrity(&self, version_id: &str) -> Result<bool, String> {
        info!("验证版本 {} 的完整性...", version_id);

        let version_dir = self.versions_dir().join(version_id);
        let json_path = version_dir.join(format!("{}.json", version_id));
        let jar_path = version_dir.join(format!("{}.jar", version_id));

        // Bug D-13 修复(方案B): 全面异步化, 将阻塞文件 IO 放入 spawn_blocking,
        // 避免阻塞 tokio 运行时. 文件存在检查使用 tokio::fs, SHA1 计算在阻塞线程中分块读取.
        if !tokio::fs::try_exists(&version_dir).await.unwrap_or(false) {
            return Err(format!("版本目录不存在: {:?}", version_dir));
        }
        if !tokio::fs::try_exists(&json_path).await.unwrap_or(false) {
            return Err(format!("版本JSON不存在: {:?}", json_path));
        }
        if !tokio::fs::try_exists(&jar_path).await.unwrap_or(false) {
            return Err(format!("客户端JAR不存在: {:?}", jar_path));
        }

        let version_json = self.get_version_json(version_id).await?;

        // JAR 大小与 SHA1 校验放入 spawn_blocking (使用同步 fs::metadata + sha1 计算)
        let jar_path_clone = jar_path.clone();
        let jar_size = version_json.downloads.client.size;
        let jar_sha = version_json.downloads.client.sha1.clone();
        let jar_check = tokio::task::spawn_blocking(move || -> Result<(), String> {
            if let Some(expected_size) = jar_size {
                if let Ok(meta) = fs::metadata(&jar_path_clone) {
                    if meta.len() != expected_size as u64 {
                        return Err(format!(
                            "客户端JAR大小不匹配: 期望 {}, 实际 {}",
                            expected_size,
                            meta.len()
                        ));
                    }
                }
            }

            if let Some(sha) = &jar_sha {
                match verify_sha1(&jar_path_clone, sha) {
                    Ok(true) => Ok(()),
                    Ok(false) => Err("客户端JAR SHA1校验失败".to_string()),
                    Err(e) => Err(format!("客户端JAR校验错误: {}", e)),
                }
            } else {
                Ok(())
            }
        })
        .await
        .map_err(|e| format!("JAR 校验任务 join 失败: {}", e))?;
        jar_check?;

        // Bug D-13 修复: 对大量库文件 (可能数百个) 使用并发校验 (tokio::task::JoinSet),
        // 在 spawn_blocking 中执行每个库的阻塞 IO + SHA1 计算.
        let libs_dir = self.libraries_dir();
        let mut join_set: tokio::task::JoinSet<Result<(), String>> = tokio::task::JoinSet::new();
        for lib in version_json.libraries.iter() {
            if !should_include_library(lib) {
                continue;
            }
            let artifact = match lib.downloads.as_ref().and_then(|d| d.artifact.as_ref()) {
                Some(a) => a.clone(),
                None => continue,
            };
            let lib_name = lib.name.clone();
            let lib_path = libs_dir.join(&artifact.path);
            let expected_size = artifact.size;
            let sha = artifact.sha1.clone();
            join_set.spawn_blocking(move || -> Result<(), String> {
                if !lib_path.exists() {
                    return Err(format!("库文件缺失: {}", lib_name));
                }
                if let Some(expected_size) = expected_size {
                    if let Ok(meta) = fs::metadata(&lib_path) {
                        if meta.len() != expected_size as u64 {
                            return Err(format!("库文件大小不匹配: {}", lib_name));
                        }
                    }
                }
                if let Some(sha) = &sha {
                    match verify_sha1(&lib_path, sha) {
                        Ok(true) => Ok(()),
                        Ok(false) => Err(format!("库文件SHA1校验失败: {}", lib_name)),
                        Err(e) => {
                            warn!("库文件 {} 校验错误: {}", lib_name, e);
                            Ok(())
                        }
                    }
                } else {
                    Ok(())
                }
            });
        }
        while let Some(res) = join_set.join_next().await {
            match res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => return Err(e),
                Err(e) => return Err(format!("库校验任务 join 失败: {}", e)),
            }
        }

        // Bug D-15 修复: 在完整性校验中加入 native 库的 hash 校验
        let os = current_os_name();
        let arch = current_arch_name();
        let arch_suffix = if arch == "x86" { "32" } else { "64" };
        for lib in version_json.libraries.iter() {
            if !should_include_library(lib) {
                continue;
            }
            if let Some(natives) = &lib.natives {
                if let Some(classifier_template) = natives.get(os) {
                    let classifier = classifier_template.replace("${arch}", arch_suffix);
                    if let Some(downloads) = &lib.downloads {
                        if let Some(classifiers) = &downloads.classifiers {
                            if let Some(native_artifact) = classifiers.get(&classifier) {
                                let lib_name = format!("{}:{}", lib.name, classifier);
                                let lib_path = libs_dir.join(&native_artifact.path);
                                let expected_size = native_artifact.size;
                                let sha = native_artifact.sha1.clone();
                                join_set.spawn_blocking(move || -> Result<(), String> {
                                    if !lib_path.exists() {
                                        return Err(format!("Native 库文件缺失: {}", lib_name));
                                    }
                                    if let Some(expected_size) = expected_size {
                                        if let Ok(meta) = fs::metadata(&lib_path) {
                                            if meta.len() != expected_size as u64 {
                                                return Err(format!("Native 库文件大小不匹配: {}", lib_name));
                                            }
                                        }
                                    }
                                    if let Some(sha) = &sha {
                                        match verify_sha1(&lib_path, sha) {
                                            Ok(true) => Ok(()),
                                            Ok(false) => Err(format!("Native 库文件SHA1校验失败: {}", lib_name)),
                                            Err(e) => {
                                                warn!("Native 库文件 {} 校验错误: {}", lib_name, e);
                                                Ok(())
                                            }
                                        }
                                    } else {
                                        Ok(())
                                    }
                                });
                            }
                        }
                    }
                }
            }
        }

        while let Some(res) = join_set.join_next().await {
            match res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => return Err(e),
                Err(e) => return Err(format!("Native 库校验任务 join 失败: {}", e)),
            }
        }

        info!("版本 {} 完整性验证通过", version_id);
        Ok(true)
    }

    async fn download_file(
        &self,
        url: &str,
        target_path: &PathBuf,
        expected_size: Option<i64>,
    ) -> Result<(), String> {
        Self::download_file_impl(&self.http_client, url, target_path, expected_size, None, None, self.control.as_deref()).await
    }

    /// 将 maven 名称 (group:artifact:version[:classifier][@ext]) 推导为 libraries 下的相对路径.
    /// 供没有 downloads.artifact 的 Fabric/Quilt profile 库使用.
    fn maven_path_from_name(name: &str) -> Option<String> {
        let (body, ext) = match name.rsplit_once('@') {
            Some((body, ext)) if !ext.contains(':') => (body, ext),
            _ => (name, "jar"),
        };
        let parts: Vec<&str> = body.split(':').collect();
        if parts.len() < 3 {
            return None;
        }
        let group_path = parts[0].replace('.', "/");
        let artifact = parts[1];
        let version = parts[2];
        let classifier = parts.get(3).filter(|c| !c.is_empty());
        let file_name = match classifier {
            Some(classifier) => format!("{}-{}-{}.{}", artifact, version, classifier, ext),
            None => format!("{}-{}.{}", artifact, version, ext),
        };
        Some(format!(
            "{}/{}/{}/{}",
            group_path, artifact, version, file_name
        ))
    }

    /// 供外部模块 (Forge/NeoForge 原生安装器等) 下载任意文件.
    ///
    /// - 多个候选 URL 依次尝试 (镜像在前)
    /// - 已存在且大小/SHA1 校验通过时直接跳过
    /// - 复用全局限速与取消标志
    pub async fn download_url_to(
        &self,
        urls: &[String],
        target_path: &PathBuf,
        expected_size: Option<i64>,
        expected_sha1: Option<&str>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<(), String> {
        if urls.is_empty() {
            return Err(format!("没有可用的下载地址: {:?}", target_path));
        }

        if target_path.exists() {
            let size_ok = match expected_size {
                Some(size) => std::fs::metadata(target_path)
                    .map(|meta| meta.len() == size as u64)
                    .unwrap_or(false),
                None => true,
            };
            if size_ok {
                let sha_ok = match expected_sha1 {
                    Some(sha) => sha1_matches(target_path, sha).await,
                    None => true,
                };
                if sha_ok {
                    return Ok(());
                }
            }
        }

        let mut last_error = String::new();
        for url in urls {
            if let Some(ref flag) = cancel_flag {
                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                    return Err("下载已取消".to_string());
                }
            }

            match Self::download_file_impl(
                &self.http_client,
                url,
                target_path,
                expected_size,
                cancel_flag.clone(),
                None,
                self.control.as_deref(),
            )
            .await
            {
                Ok(()) => {
                    if let Some(sha) = expected_sha1 {
                        if !sha1_matches(target_path, sha).await {
                            let actual = compute_file_sha1(target_path)
                                .unwrap_or_else(|e| format!("<{}>", e));
                            let _ = std::fs::remove_file(target_path);
                            last_error =
                                format!("SHA1 不匹配: 期望 {}, 实际 {} ({})", sha, actual, url);
                            continue;
                        }
                    }
                    return Ok(());
                }
                Err(e) => {
                    Self::cooldown_if_pressured(url, &e);
                    last_error = e;
                }
            }
        }

        Err(last_error)
    }

    /// Bug D-05 修复: 带进度回调的文件下载.
    /// progress_callback: Option<&dyn Fn(downloaded_bytes, total_bytes)>
    async fn download_file_with_progress(
        &self,
        url: &str,
        target_path: &PathBuf,
        expected_size: Option<i64>,
        progress_callback: Option<&(dyn Fn(u64, u64) + Send + Sync)>,
    ) -> Result<(), String> {
        Self::download_file_impl(&self.http_client, url, target_path, expected_size, None, progress_callback, self.control.as_deref()).await
    }

    /// Bug D-07 修复: 添加取消检查支持
    /// cancel_flag: 可选的取消标志, load(true) 表示已取消
    /// control: 可选的暂停控制, 暂停时断开连接并保留 .part, 恢复后通过 Range 续传
    /// progress_callback: 可选的进度回调, 参数为 (已下载字节, 总字节)
    async fn download_file_impl(
        client: &Client,
        url: &str,
        target_path: &PathBuf,
        expected_size: Option<i64>,
        cancel_flag: Option<Arc<AtomicBool>>,
        progress_callback: Option<&(dyn Fn(u64, u64) + Send + Sync)>,
        control: Option<&DownloadControl>,
    ) -> Result<(), String> {
        // Bug D-08 修复: 全部使用异步 IO, 避免阻塞运行时
        let part_path = {
            let mut s = target_path.as_os_str().to_os_string();
            s.push(".part");
            PathBuf::from(s)
        };

        let is_cancelled = || {
            if let Some(ref flag) = cancel_flag {
                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                    return true;
                }
            }
            control.map(|c| c.is_cancelled()).unwrap_or(false)
        };

        // Bug D-07 修复: 下载前检查取消
        if is_cancelled() {
            return Err("下载已取消".to_string());
        }

        // 检查目标文件是否存在 (异步)
        if tokio::fs::try_exists(target_path).await.unwrap_or(false) {
            if let Some(expected) = expected_size {
                if let Ok(meta) = tokio::fs::metadata(target_path).await {
                    if meta.len() == expected as u64 {
                        return Ok(());
                    }
                }
            }
        }

        // 创建父目录 (异步)
        if let Some(parent) = target_path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }

        // 清理可能残留的 .part 文件 (异步)
        let _ = tokio::fs::remove_file(&part_path).await;

        // 开始前先等待暂停解除
        if let Some(c) = control {
            c.wait_while_paused().await?;
        }

        // 大文件优先走分片: Range 探测通过就多连接分段, 任何一步失败都退回单连接流式
        if let Some(expected) = expected_size {
            let total = expected.max(0) as u64;
            if total >= DownloadEngineOptions::default().min_split_size {
                match Self::download_file_segmented(
                    client,
                    url,
                    target_path,
                    total,
                    cancel_flag.clone(),
                    control,
                    progress_callback,
                )
                .await
                {
                    Ok(()) => return Ok(()),
                    Err(e) => {
                        if is_cancelled() {
                            return Err("下载已取消".to_string());
                        }
                        debug!("[downloader] 分片下载回退到单连接 ({}): {}", url, e);
                    }
                }
            }
        }

        // 全局连接池: 单连接流式下载也要先拿许可, 并发总量由池兜底
        let _conn_permit = Self::acquire_global_permit(cancel_flag.clone(), control).await?;

        let mut downloaded_bytes: u64 = 0;
        // Bug D-05 修复: 获取总大小用于进度回调 (优先使用 expected_size, 其次用 content_length)
        let mut total_size: u64 = expected_size.map(|s| s.max(0) as u64).unwrap_or(0);

        // 源健康判定: 读超时不再是唯一兜底, 无进度 / 持续低速都按「源不稳定」换源
        let engine_options = DownloadEngineOptions::default();
        let health_config = CandidateHealthConfig {
            no_progress_timeout: engine_options.candidate_no_progress_timeout,
            low_speed_limit: engine_options.candidate_low_speed_limit,
            low_speed_window: engine_options.candidate_low_speed_window,
        };
        let mut health = CandidateHealth::new(std::time::Instant::now());
        let mut health_tick = std::time::Instant::now();
        let mut delta_since_tick: u64 = 0;

        loop {
            let mut request = client.get(url);
            if downloaded_bytes > 0 {
                request = request.header(
                    reqwest::header::RANGE,
                    format!("bytes={}-", downloaded_bytes),
                );
            }

            let response = request
                .send()
                .await
                .map_err(|e| format!("HTTP请求失败 ({}): {}", url, e))?;
            let status = response.status();

            if downloaded_bytes > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT {
                // 续传成功: 补齐总大小 (首个 chunk 时 content_length 只包含剩余部分)
                if total_size == 0 {
                    total_size = Self::parse_content_range_total(&response)
                        .or_else(|| response.content_length().map(|len| len + downloaded_bytes))
                        .unwrap_or(0);
                }
            } else if status.is_success() {
                if downloaded_bytes > 0 {
                    info!("[downloader] 服务器不支持断点续传, 重新下载: {}", url);
                    downloaded_bytes = 0;
                }
                if total_size == 0 {
                    total_size = expected_size
                        .map(|s| s.max(0) as u64)
                        .or_else(|| response.content_length())
                        .unwrap_or(0);
                }
            } else {
                return Err(format!("下载失败: HTTP {} ({})", status, url));
            }

            // 异步写入 .part 临时文件 (续传时追加)
            let mut open_options = tokio::fs::OpenOptions::new();
            open_options.write(true).create(true);
            if downloaded_bytes == 0 {
                open_options.truncate(true);
            }
            let mut file = open_options
                .open(&part_path)
                .await
                .map_err(|e| format!("创建文件失败 ({:?}): {}", part_path, e))?;
            if downloaded_bytes > 0 {
                file.seek(std::io::SeekFrom::Start(downloaded_bytes))
                    .await
                    .map_err(|e| format!("定位文件失败 ({:?}): {}", part_path, e))?;
            }

            use futures::stream::StreamExt;
            let mut stream = response.bytes_stream();
            let mut paused_here = false;

            'chunks: while let Some(chunk) = match tokio::time::timeout(
                health_config.no_progress_timeout,
                stream.next(),
            )
            .await
            {
                Ok(item) => item,
                Err(_) => {
                    if is_cancelled() {
                        let _ = tokio::fs::remove_file(&part_path).await;
                        return Err("下载已取消".to_string());
                    }
                    if control.map(|c| c.is_paused()).unwrap_or(false) {
                        paused_here = true;
                        break 'chunks;
                    }
                    let _ = tokio::fs::remove_file(&part_path).await;
                    return Err(format!(
                        "源不稳定: candidate stalled, no progress for {}s ({})",
                        health_config.no_progress_timeout.as_secs(),
                        url
                    ));
                }
            } {
                // Bug D-07 修复: 每个 chunk 写入后检查取消
                if is_cancelled() {
                    let _ = tokio::fs::remove_file(&part_path).await;
                    return Err("下载已取消".to_string());
                }

                // 暂停: 释放连接并保留已下载的 .part, 恢复后从断点续传
                if control.map(|c| c.is_paused()).unwrap_or(false) {
                    paused_here = true;
                    break;
                }

                let chunk = chunk.map_err(|e| format!("读取流数据失败: {}", e))?;

                // 全局限速: 所有下载任务共用同一额度
                let throttle_started = std::time::Instant::now();
                if let Err(e) = crate::managers::version_download::downloader::global_throttle()
                    .wait_for_async(chunk.len(), cancel_flag.as_deref())
                    .await
                {
                    let _ = tokio::fs::remove_file(&part_path).await;
                    return Err(if e == "cancelled" {
                        "下载已取消".to_string()
                    } else {
                        format!("限速等待失败: {}", e)
                    });
                }
                // 限速排队不是源的问题, 不能计入卡死判定
                if throttle_started.elapsed() > std::time::Duration::from_millis(200) {
                    health.reset_waiting_time();
                    health_tick = std::time::Instant::now();
                    delta_since_tick = 0;
                }

                file.write_all(&chunk)
                    .await
                    .map_err(|e| format!("写入文件失败: {}", e))?;

                // Bug D-05 修复: 报告下载进度
                downloaded_bytes = downloaded_bytes.saturating_add(chunk.len() as u64);
                if let Some(cb) = progress_callback {
                    cb(downloaded_bytes, total_size);
                }

                delta_since_tick += chunk.len() as u64;
                let window = health_tick.elapsed();
                if window >= std::time::Duration::from_millis(250) {
                    let speed = (delta_since_tick as f64 / window.as_secs_f64().max(0.001)) as u64;
                    if let Some(action) =
                        health.observe(&health_config, delta_since_tick, speed, false, true)
                    {
                        let reason = match action {
                            CandidateHealthAction::SwitchCandidate { reason } => reason,
                            CandidateHealthAction::FailCandidate { reason } => reason,
                        };
                        debug!("源 {} 换源: {}", url, reason);
                        let _ = file.flush().await;
                        drop(file);
                        let _ = tokio::fs::remove_file(&part_path).await;
                        return Err(format!("源不稳定: {} ({})", reason, url));
                    }
                    health_tick = std::time::Instant::now();
                    delta_since_tick = 0;
                }
            }

            let _ = file.flush().await;
            drop(file);
            drop(stream);

            if paused_here {
                if let Some(c) = control {
                    if let Err(e) = c.wait_while_paused().await {
                        let _ = tokio::fs::remove_file(&part_path).await;
                        return Err(e);
                    }
                }
                health.reset_waiting_time();
                health_tick = std::time::Instant::now();
                delta_since_tick = 0;
                continue;
            }

            break;
        }

        // Bug D-07 修复: 下载完成后检查取消
        if is_cancelled() {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err("下载已取消".to_string());
        }

        // 获取文件大小 (异步)
        let final_size = tokio::fs::metadata(&part_path)
            .await
            .map(|m| m.len())
            .unwrap_or(0);

        if let Some(expected) = expected_size {
            if final_size != expected as u64 {
                // 删除 .part 文件 (异步)
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(format!(
                    "文件大小不匹配: 期望 {}, 实际 {} ({:?})",
                    expected, final_size, target_path
                ));
            }
        }

        // 重命名 (使用 spawn_blocking 因为 rename 在某些平台上可能是阻塞的)
        let part_path_clone = part_path.clone();
        let target_path_clone = target_path.clone();
        tokio::task::spawn_blocking(move || {
            std::fs::rename(&part_path_clone, &target_path_clone)
                .map_err(|e| format!("重命名临时文件失败 ({:?} -> {:?}): {}", part_path_clone, target_path_clone, e))
        }).await.map_err(|e| format!("重命名任务失败: {}", e))??;

        Ok(())
    }

    /// 从全局连接池取一个许可 (上限 64)。池是阻塞式的, 因此放到阻塞线程里等。
    async fn acquire_global_permit(
        cancel_flag: Option<Arc<AtomicBool>>,
        control: Option<&DownloadControl>,
    ) -> Result<crate::managers::version_download::downloader::ConnectionPermit, String> {
        if control.map(|c| c.is_cancelled()).unwrap_or(false) {
            return Err("下载已取消".to_string());
        }
        let pool = global_connection_pool();
        let flag = cancel_flag.unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        match tokio::task::spawn_blocking(move || pool.acquire(&flag)).await {
            Ok(Ok(permit)) => Ok(permit),
            Ok(Err(e)) => Err(if e == "cancelled" {
                "下载已取消".to_string()
            } else {
                e
            }),
            Err(e) => Err(format!("申请下载连接许可失败: {}", e)),
        }
    }

    /// 均分 [0, total) 为 conns 段闭区间; 最后一段一定吃到 total-1, 总长度精确且无重叠。
    /// 段数不会超过文件字节数, 每段至少 1 字节。
    fn split_ranges(total: u64, conns: usize) -> Vec<(u64, u64)> {
        if total == 0 {
            return Vec::new();
        }
        let conns = conns.max(1).min(total as usize) as u64;
        let chunk = (total / conns).max(1);
        let mut ranges: Vec<(u64, u64)> = Vec::with_capacity(conns as usize);
        let mut start = 0u64;
        for index in 0..conns {
            let end = if index + 1 == conns {
                total - 1
            } else {
                (start + chunk - 1).min(total - 1)
            };
            ranges.push((start, end));
            start = end + 1;
        }
        ranges
    }

    fn segment_part_path(target_path: &PathBuf, index: usize) -> PathBuf {
        let mut s = target_path.as_os_str().to_os_string();
        s.push(format!(".seg{}", index));
        PathBuf::from(s)
    }

    /// 单文件多连接分段下载: 每个分片独立写成临时文件, 全部成功后再按顺序合并。
    ///
    /// 只要任何一步不符合预期 (服务器不认 Range、远端大小不符、分片长度不符、用户暂停),
    /// 都会清掉临时文件并返回 Err, 由调用方退回单连接流式下载。
    async fn download_file_segmented(
        client: &Client,
        url: &str,
        target_path: &PathBuf,
        total: u64,
        cancel_flag: Option<Arc<AtomicBool>>,
        control: Option<&DownloadControl>,
        progress_callback: Option<&(dyn Fn(u64, u64) + Send + Sync)>,
    ) -> Result<(), String> {
        let options = DownloadEngineOptions::default();

        // 1. Range 探测: 只要 1 个字节, 确认服务器接受分段请求
        let probe_response = client
            .get(url)
            .header(reqwest::header::RANGE, "bytes=0-0")
            .send()
            .await
            .map_err(|e| format!("Range 探测失败: {}", e))?;
        let probe = parse_probe_response(url, probe_response)?;
        if !probe.accepts_range {
            return Err("服务器不接受 Range".to_string());
        }
        let remote_total = probe.total.unwrap_or(0);
        if remote_total != total {
            return Err(format!("远端大小 {} 与期望 {} 不一致", remote_total, total));
        }

        let conns = max_connections_for_size(
            total,
            options.min_split_size,
            if url.contains("bmclapi") {
                8
            } else {
                options.max_connections_per_file.max(1)
            },
        );
        if conns < 2 {
            return Err("文件不值得分片".to_string());
        }

        // 2. 均分区间 (最后一片吃到文件尾, 保证总长度精确)
        let ranges = Self::split_ranges(total, conns);

        // 3. 并发下载各分片: join_all 在同一个任务内并发, 不必要求 'static
        let agg = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let mut tasks = Vec::with_capacity(ranges.len());
        for (index, (from, to)) in ranges.iter().copied().enumerate() {
            let part = Self::segment_part_path(target_path, index);
            let cancel_for_segment = cancel_flag.clone();
            let agg_ref = agg.clone();
            tasks.push(async move {
                Self::download_segment(
                    client,
                    url,
                    from,
                    to,
                    &part,
                    cancel_for_segment,
                    control,
                    progress_callback,
                    &agg_ref,
                    total,
                )
                .await
            });
        }
        let results = futures::future::join_all(tasks).await;

        let mut first_error: Option<String> = None;
        for result in results {
            if let Err(e) = result {
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }
        if let Some(e) = first_error {
            for index in 0..ranges.len() {
                let _ = tokio::fs::remove_file(Self::segment_part_path(target_path, index)).await;
            }
            return Err(e);
        }

        // 4. 按顺序合并到 .part, 再改名 (复用单连接路径的命名约定)
        let mut part_path = target_path.as_os_str().to_os_string();
        part_path.push(".part");
        let part_path = PathBuf::from(part_path);
        let merged = async {
            let mut out = tokio::fs::File::create(&part_path)
                .await
                .map_err(|e| format!("创建合并文件失败: {}", e))?;
            for index in 0..ranges.len() {
                let piece = Self::segment_part_path(target_path, index);
                let mut input = tokio::fs::File::open(&piece)
                    .await
                    .map_err(|e| format!("打开分片文件失败 ({:?}): {}", piece, e))?;
                tokio::io::copy(&mut input, &mut out)
                    .await
                    .map_err(|e| format!("合并分片失败: {}", e))?;
                let _ = tokio::fs::remove_file(&piece).await;
            }
            out.flush().await.map_err(|e| format!("刷新合并文件失败: {}", e))?;
            Ok::<(), String>(())
        }
        .await;

        if let Err(e) = merged {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(e);
        }

        tokio::fs::rename(&part_path, target_path)
            .await
            .map_err(|e| format!("重命名临时文件失败 ({:?}): {}", part_path, e))?;

        if let Some(cb) = progress_callback {
            cb(total, total);
        }
        Ok(())
    }

    /// 下载单个分片到独立临时文件, 长度必须精确等于区间长度。
    #[allow(clippy::too_many_arguments)]
    async fn download_segment(
        client: &Client,
        url: &str,
        from: u64,
        to: u64,
        part_path: &PathBuf,
        cancel_flag: Option<Arc<AtomicBool>>,
        control: Option<&DownloadControl>,
        progress_callback: Option<&(dyn Fn(u64, u64) + Send + Sync)>,
        agg: &Arc<std::sync::atomic::AtomicU64>,
        total: u64,
    ) -> Result<(), String> {
        let _permit = Self::acquire_global_permit(cancel_flag.clone(), control).await?;

        let response = client
            .get(url)
            .header(reqwest::header::RANGE, format!("bytes={}-{}", from, to))
            .send()
            .await
            .map_err(|e| format!("分片请求失败 (bytes {}-{}): {}", from, to, e))?;
        if response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(format!("分片请求未返回 206, 实际 {}", response.status()));
        }

        let mut file = tokio::fs::File::create(part_path)
            .await
            .map_err(|e| format!("创建分片文件失败 ({:?}): {}", part_path, e))?;

        use futures::stream::StreamExt;
        let mut stream = response.bytes_stream();
        let expected = to - from + 1;
        let mut written = 0u64;

        while let Some(chunk) = stream.next().await {
            let cancelled = control.map(|c| c.is_cancelled()).unwrap_or(false)
                || cancel_flag
                    .as_ref()
                    .map(|f| f.load(std::sync::atomic::Ordering::SeqCst))
                    .unwrap_or(false);
            if cancelled {
                let _ = tokio::fs::remove_file(part_path).await;
                return Err("下载已取消".to_string());
            }
            if control.map(|c| c.is_paused()).unwrap_or(false) {
                return Err("用户暂停, 分片下载让回单连接续传".to_string());
            }

            let chunk = chunk.map_err(|e| format!("读取分片数据失败: {}", e))?;
            crate::managers::version_download::downloader::global_throttle()
                .wait_for_async(chunk.len(), cancel_flag.as_deref())
                .await
                .map_err(|e| format!("限速等待失败: {}", e))?;

            file.write_all(&chunk)
                .await
                .map_err(|e| format!("写入分片失败: {}", e))?;
            written += chunk.len() as u64;
            let now = agg.fetch_add(chunk.len() as u64, std::sync::atomic::Ordering::Relaxed)
                + chunk.len() as u64;
            if let Some(cb) = progress_callback {
                cb(now.min(total), total);
            }
        }

        let _ = file.flush().await;
        drop(file);

        if written != expected {
            let _ = tokio::fs::remove_file(part_path).await;
            return Err(format!(
                "分片长度不符 (bytes {}-{}): 期望 {}, 实际 {}",
                from, to, expected, written
            ));
        }
        Ok(())
    }

    /// 解析 Content-Range 响应头中的完整文件大小, 例如 "bytes 0-1023/123456"
    fn parse_content_range_total(response: &reqwest::Response) -> Option<u64> {
        response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)?
            .to_str()
            .ok()?
            .rsplit('/')
            .next()?
            .trim()
            .parse()
            .ok()
    }

    pub async fn fetch_text(&self, url: &str) -> Result<String, String> {
        let response = self.http_client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("HTTP请求失败 ({}): {}", url, e))?;
        if !response.status().is_success() {
            return Err(format!("HTTP请求失败: HTTP {} ({})", response.status(), url));
        }
        response.text().await.map_err(|e| format!("读取响应文本失败: {}", e))
    }
}

/// 计算文件 SHA1 (阻塞版, 供 spawn_blocking 调用)
fn compute_file_sha1(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)
        .map_err(|e| format!("打开文件失败 ({:?}): {}", path, e))?;
    let mut hasher = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| format!("读取文件失败 ({:?}): {}", path, e))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// SHA1 校验 (异步包装)
async fn sha1_matches(path: &std::path::Path, expected: &str) -> bool {
    let path = path.to_path_buf();
    let expected = expected.to_string();
    match tokio::task::spawn_blocking(move || compute_file_sha1(&path)).await {
        Ok(Ok(actual)) => actual.eq_ignore_ascii_case(&expected),
        _ => false,
    }
}

impl Default for MinecraftDownloader {
    fn default() -> Self {
        MinecraftDownloader::new(PathBuf::from("."))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct ObjectEntry {
    pub hash: String,
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct AssetIndexData {
    pub objects: HashMap<String, ObjectEntry>,
}

fn current_os_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "windows"
    }
    #[cfg(target_os = "macos")]
    {
        "osx"
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        "linux"
    }
}

pub fn should_include_library(lib: &LibraryEntry) -> bool {
    // Bug D-11 修复(方案B): 完全重写规则评估, 严格遵循 Minecraft 官方规范.
    // 1. 默认 allowed = true (无规则时包含)
    // 2. 按规则数组顺序依次评估
    // 3. 每条规则检查 os (name, arch) 和 features 是否匹配当前环境
    // 4. 匹配的规则覆盖前一个结果
    // 5. 不增加任何额外的覆盖逻辑
    let rules = match &lib.rules {
        Some(r) if !r.is_empty() => r,
        _ => return true, // 无规则时默认包含
    };

    let os = current_os_name();
    let cur_arch = current_arch_name();
    let mut allowed = true; // 默认包含

    for rule in rules {
        let mut applies = true;

        // 检查 os 条件
        if let Some(os_rule) = &rule.os {
            if let Some(name) = &os_rule.name {
                if name != os {
                    applies = false;
                }
            }
            if applies {
                if let Some(arch) = &os_rule.arch {
                    let arch_match = if arch == "x86" {
                        cur_arch == "x86"
                    } else {
                        cur_arch == arch.as_str()
                    };
                    if !arch_match {
                        applies = false;
                    }
                }
            }
        }

        // 检查 features 条件 (如 is_demo_user 等)
        // 非演示用户场景下, 带 features 的规则默认不匹配
        if applies {
            if let Some(features) = &rule.features {
                if features.is_demo_user.is_some() {
                    applies = false;
                }
            }
        }

        // 匹配的规则覆盖前一个结果
        if applies {
            allowed = rule.action == "allow";
        }
    }

    allowed
}

/// Bug D-11 修复: 获取当前架构名称, 支持 x86_64/x86/aarch64/arm
fn current_arch_name() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        "x86_64"
    }
    #[cfg(target_arch = "x86")]
    {
        "x86"
    }
    #[cfg(target_arch = "aarch64")]
    {
        "arm64"
    }
    #[cfg(target_arch = "arm")]
    {
        "arm32"
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86", target_arch = "aarch64", target_arch = "arm")))]
    {
        "x86_64"
    }
}

fn verify_sha1(path: &PathBuf, expected: &str) -> Result<bool, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("打开文件失败 ({:?}): {}", path, e))?;

    let mut hasher = Sha1::new();
    let mut buffer = [0u8; 16384];

    loop {
        let bytes_read = file
            .read(&mut buffer)
            .map_err(|e| format!("读取文件失败: {}", e))?;

        if bytes_read == 0 {
            break;
        }

        hasher.update(&buffer[..bytes_read]);
    }

    let result = hasher.finalize();
    let hex = result
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<Vec<String>>()
        .join("");

    Ok(hex == expected.to_lowercase())
}

fn verify_index_integrity(
    path: &PathBuf,
    expected_sha1: Option<&str>,
    expected_size: Option<i64>,
) -> bool {
    if !path.exists() {
        return false;
    }

    if let Some(size) = expected_size {
        if let Ok(meta) = fs::metadata(path) {
            if meta.len() != size as u64 {
                return false;
            }
        }
    }

    if let Some(sha) = expected_sha1 {
        match verify_sha1(path, sha) {
            Ok(true) => true,
            Ok(false) => false,
            Err(e) => {
                error!("索引校验错误: {}", e);
                false
            }
        }
    } else {
        true
    }
}

/// Bug D-12 修复: 统一 hash 长度校验
/// SHA-1 应为 40 字符, SHA-256 应为 64 字符
fn is_valid_sha1(hash: &str) -> bool {
    if hash.len() != 40 {
        return false;
    }
    hash.chars().all(|c| c.is_ascii_hexdigit())
}

fn is_valid_sha256(hash: &str) -> bool {
    if hash.len() != 64 {
        return false;
    }
    hash.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod segment_tests {
    use super::MinecraftDownloader;

    #[test]
    fn split_ranges_covers_whole_file_without_overlap() {
        let total = 25 * 1024 * 1024u64;
        let ranges = MinecraftDownloader::split_ranges(total, 8);
        assert_eq!(ranges.len(), 8);
        assert_eq!(ranges[0].0, 0);
        assert_eq!(ranges[7].1, total - 1);
        let mut covered = 0u64;
        for (from, to) in &ranges {
            assert!(to >= from, "区间反向: {}-{}", from, to);
            covered += to - from + 1;
        }
        assert_eq!(covered, total, "总长度必须精确等于文件大小");
    }

    #[test]
    fn split_ranges_reports_even_last_segment() {
        let ranges = MinecraftDownloader::split_ranges(10, 3);
        assert_eq!(ranges, vec![(0, 2), (3, 5), (6, 9)]);
    }

    #[test]
    fn split_ranges_handles_single_connection() {
        let ranges = MinecraftDownloader::split_ranges(100, 1);
        assert_eq!(ranges, vec![(0, 99)]);
    }

    #[test]
    fn split_ranges_never_goes_negative_on_tiny_total() {
        let ranges = MinecraftDownloader::split_ranges(3, 8);
        assert_eq!(ranges, vec![(0, 0), (1, 1), (2, 2)]);
        assert!(MinecraftDownloader::split_ranges(0, 8).is_empty());
    }
}
#[cfg(test)]
mod segmented_download_tests {
    use super::MinecraftDownloader;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    const TOTAL: usize = 16 * 1024 * 1024;

    fn payload_byte(index: usize) -> u8 {
        ((index * 31 + 7) % 251) as u8
    }

    fn parse_range(raw: &str) -> Option<(usize, usize)> {
        let (a, b) = raw.split_once('-')?;
        let from: usize = a.trim().parse().ok()?;
        let to: usize = b.trim().parse().ok()?;
        if to < from {
            return None;
        }
        Some((from, to))
    }

    fn spawn_range_server(payload: Arc<Vec<u8>>, stop: Arc<AtomicBool>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("绑定本地端口");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_for_server = hits.clone();

        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        let payload = payload.clone();
                        hits_for_server.fetch_add(1, Ordering::Relaxed);
                        std::thread::spawn(move || {
                            let _ = socket.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                            let mut buf = [0u8; 4096];
                            let mut head: Vec<u8> = Vec::new();
                            loop {
                                match socket.read(&mut buf) {
                                    Ok(0) => break,
                                    Ok(n) => head.extend_from_slice(&buf[..n]),
                                    Err(_) => return,
                                }
                                if head.windows(4).any(|w| w == b"\r\n\r\n") {
                                    break;
                                }
                                if head.len() > 16384 {
                                    return;
                                }
                            }

                            let text = String::from_utf8_lossy(&head).to_ascii_lowercase();
                            let asked = text.lines().find_map(|line| {
                                line.strip_prefix("range: bytes=").map(|v| v.trim().to_string())
                            });
                            let total = payload.len();

                            match asked.as_deref().and_then(parse_range) {
                                Some((from, to)) => {
                                    let end = to.min(total.saturating_sub(1));
                                    if from >= total {
                                        let _ = socket.write_all(
                                            b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                                        );
                                        return;
                                    }
                                    let slice = &payload[from..=end];
                                    let header = format!(
                                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                                        slice.len(),
                                        from,
                                        end,
                                        total
                                    );
                                    let _ = socket.write_all(header.as_bytes());
                                    let _ = socket.write_all(slice);
                                }
                                None => {
                                    let header = format!(
                                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                                        total
                                    );
                                    let _ = socket.write_all(header.as_bytes());
                                    let _ = socket.write_all(&payload[..]);
                                }
                            }
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(_) => return,
                }
            }
        });

        (format!("http://127.0.0.1:{}/client.jar", port), hits)
    }

    #[test]
    fn segmented_download_reassembles_exact_bytes() {
        let payload: Arc<Vec<u8>> = Arc::new((0..TOTAL).map(payload_byte).collect());
        let stop = Arc::new(AtomicBool::new(false));
        let (url, hits) = spawn_range_server(payload.clone(), stop.clone());

        let dir = std::env::temp_dir().join(format!("zty-seg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("client.jar");

        let runtime = tokio::runtime::Runtime::new().expect("创建 runtime");
        let result = runtime.block_on(async {
            let client = reqwest::Client::builder().build().expect("构建客户端");
            MinecraftDownloader::download_file_impl(
                &client,
                &url,
                &target,
                Some(TOTAL as i64),
                None,
                None,
                None,
            )
            .await
        });
        stop.store(true, Ordering::Relaxed);
        result.expect("分片下载应成功");

        let got = std::fs::read(&target).expect("读取下载结果");
        assert_eq!(got.len(), TOTAL, "合并后文件长度必须精确");
        assert_eq!(got, *payload, "合并顺序或字节内容有误");
        let requests = hits.load(Ordering::Relaxed);
        eprintln!("分片测试请求次数: {}", requests);
        assert!(requests >= 9, "应至少有 1 次探测 + 8 个分片请求, 实际 {}", requests);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn falls_back_to_single_stream_without_range_support() {
        let payload: Arc<Vec<u8>> = Arc::new((0..TOTAL).map(payload_byte).collect());
        let stop = Arc::new(AtomicBool::new(false));
        let listener = TcpListener::bind("127.0.0.1:0").expect("绑定本地端口");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let payload_for_server = payload.clone();
        let stop_for_server = stop.clone();
        std::thread::spawn(move || {
            while !stop_for_server.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        let payload = payload_for_server.clone();
                        std::thread::spawn(move || {
                            let _ = socket.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                            let mut buf = [0u8; 4096];
                            let mut head: Vec<u8> = Vec::new();
                            loop {
                                match socket.read(&mut buf) {
                                    Ok(0) => break,
                                    Ok(n) => head.extend_from_slice(&buf[..n]),
                                    Err(_) => return,
                                }
                                if head.windows(4).any(|w| w == b"\r\n\r\n") {
                                    break;
                                }
                            }
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                payload.len()
                            );
                            let _ = socket.write_all(header.as_bytes());
                            let _ = socket.write_all(&payload[..]);
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(_) => return,
                }
            }
        });

        let url = format!("http://127.0.0.1:{}/client.jar", port);
        let dir = std::env::temp_dir().join(format!("zty-seg-norange-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("client.jar");

        let runtime = tokio::runtime::Runtime::new().expect("创建 runtime");
        let result = runtime.block_on(async {
            let client = reqwest::Client::builder().build().expect("构建客户端");
            MinecraftDownloader::download_file_impl(
                &client,
                &url,
                &target,
                Some(TOTAL as i64),
                None,
                None,
                None,
            )
            .await
        });
        stop.store(true, Ordering::Relaxed);
        result.expect("不支持 Range 时应回退单连接并成功");

        let got = std::fs::read(&target).expect("读取下载结果");
        assert_eq!(got, *payload, "回退路径内容必须一致");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
#[cfg(test)]
mod stalled_source_tests {
    use super::MinecraftDownloader;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    #[test]
    fn stalled_source_reports_unstable_instead_of_hanging() {
        let stop = Arc::new(AtomicBool::new(false));
        let listener = TcpListener::bind("127.0.0.1:0").expect("绑定本地端口");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let stop_for_server = stop.clone();

        std::thread::spawn(move || {
            while !stop_for_server.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        std::thread::spawn(move || {
                            let _ = socket.set_read_timeout(Some(std::time::Duration::from_secs(30)));
                            let mut buf = [0u8; 1024];
                            let _ = socket.read(&mut buf);
                            let _ = socket.write_all(
                                b"HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\n",
                            );
                            std::thread::sleep(std::time::Duration::from_secs(30));
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(_) => return,
                }
            }
        });

        let url = format!("http://127.0.0.1:{}/client.jar", port);
        let dir = std::env::temp_dir().join(format!("zty-stall-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("client.jar");

        let started = std::time::Instant::now();
        let runtime = tokio::runtime::Runtime::new().expect("创建 runtime");
        let result = runtime.block_on(async {
            let client = reqwest::Client::builder().build().expect("构建客户端");
            MinecraftDownloader::download_file_impl(
                &client,
                &url,
                &target,
                Some(1048576),
                None,
                None,
                None,
            )
            .await
        });
        let elapsed = started.elapsed();
        stop.store(true, Ordering::Relaxed);

        let error = result.expect_err("卡死的源必须报错而不是一直等");
        eprintln!("卡死测试耗时 {:?}, 错误: {}", elapsed, error);
        assert!(error.starts_with("源不稳定:"), "错误应以源不稳定开头: {}", error);
        assert!(
            elapsed < std::time::Duration::from_secs(20),
            "应在 10 秒无进度超时附近放弃, 实际 {:?}",
            elapsed
        );
        assert!(!dir.join("client.jar").exists(), "卡死源不应留下成品文件");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod resilience_tests {
    use super::MinecraftDownloader;
    use crate::managers::version_download::downloader::{
        global_source_cooldowns, plan_candidates, reset_global_source_cooldowns, DownloadCandidate,
        DownloadEngineOptions,
    };
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    fn spawn_slow_server(stop: Arc<AtomicBool>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("绑定本地端口");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let stop_for_server = stop.clone();
        const TOTAL: usize = 4 * 1024 * 1024;
        const STEP: usize = 2048;

        std::thread::spawn(move || {
            while !stop_for_server.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        std::thread::spawn(move || {
                            let _ = socket.set_read_timeout(Some(std::time::Duration::from_secs(10)));
                            let mut buf = [0u8; 1024];
                            let _ = socket.read(&mut buf);
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                TOTAL
                            );
                            if socket.write_all(header.as_bytes()).is_err() {
                                return;
                            }
                            let block = [7u8; STEP];
                            let mut sent = 0usize;
                            while sent < TOTAL {
                                if socket.write_all(&block).is_err() {
                                    return;
                                }
                                sent += STEP;
                                std::thread::sleep(std::time::Duration::from_millis(250));
                            }
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(_) => return,
                }
            }
        });

        format!("http://127.0.0.1:{}/slow.jar", port)
    }

    fn spawn_status_server(status_line: &'static str, stop: Arc<AtomicBool>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("绑定本地端口");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let stop_for_server = stop.clone();

        std::thread::spawn(move || {
            while !stop_for_server.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        std::thread::spawn(move || {
                            let _ = socket.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                            let mut buf = [0u8; 1024];
                            let _ = socket.read(&mut buf);
                            let response = format!(
                                "HTTP/1.1 {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                                status_line
                            );
                            let _ = socket.write_all(response.as_bytes());
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(_) => return,
                }
            }
        });

        format!("http://127.0.0.1:{}/limited.jar", port)
    }

    #[test]
    fn slow_source_is_flagged_too_slow() {
        let stop = Arc::new(AtomicBool::new(false));
        let url = spawn_slow_server(stop.clone());
        let dir = std::env::temp_dir().join(format!("zty-slow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("slow.jar");

        let started = std::time::Instant::now();
        let runtime = tokio::runtime::Runtime::new().expect("创建 runtime");
        let result = runtime.block_on(async {
            let client = reqwest::Client::builder().build().expect("构建客户端");
            MinecraftDownloader::download_file_impl(
                &client,
                &url,
                &target,
                None,
                None,
                None,
                None,
            )
            .await
        });
        let elapsed = started.elapsed();
        stop.store(true, Ordering::Relaxed);

        let error = result.expect_err("细水长流的源必须被判过慢");
        eprintln!("过慢测试耗时 {:?}, 错误: {}", elapsed, error);
        assert!(error.starts_with("源不稳定:"), "错误应以源不稳定开头: {}", error);
        assert!(error.contains("too slow"), "错误应说明过慢: {}", error);
        assert!(
            elapsed >= std::time::Duration::from_secs(8),
            "过慢判定需要累计 10 秒窗口, 不该秒退, 实际 {:?}",
            elapsed
        );
        assert!(
            elapsed < std::time::Duration::from_secs(25),
            "应在 10 秒窗口附近放弃, 实际 {:?}",
            elapsed
        );
        assert!(!target.exists(), "过慢源不应留下成品文件");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_429_writes_cooldown_and_reorders_candidates() {
        reset_global_source_cooldowns();
        let stop = Arc::new(AtomicBool::new(false));
        let url = spawn_status_server("429 Too Many Requests", stop.clone());
        let dir = std::env::temp_dir().join(format!("zty-429-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("limited.jar");
        let downloader = MinecraftDownloader::with_game_directory(dir.clone(), ".minecraft".into());

        let runtime = tokio::runtime::Runtime::new().expect("创建 runtime");
        let result = runtime.block_on(downloader.download_url_to(
            &[url.clone()],
            &target,
            None,
            None,
            None,
        ));
        stop.store(true, Ordering::Relaxed);

        let error = result.expect_err("429 必须报错");
        eprintln!("429 测试错误: {}", error);
        assert!(error.contains("429"), "错误应带状态码: {}", error);

        let cooldown = global_source_cooldowns()
            .remaining_for_url(&url)
            .expect("429 必须写入冷却表");
        eprintln!("429 冷却剩余 {:?}, 原因 {}", cooldown.remaining, cooldown.reason);
        assert!(
            cooldown.remaining >= std::time::Duration::from_secs(10),
            "冷却时长应接近 15 秒, 实际 {:?}",
            cooldown.remaining
        );

        let healthy = "http://example.invalid/v1/objects/ok.jar".to_string();
        let planned = plan_candidates(
            vec![
                DownloadCandidate {
                    url: url.clone(),
                    priority: 0,
                },
                DownloadCandidate {
                    url: healthy.clone(),
                    priority: 1,
                },
            ],
            global_source_cooldowns(),
            &DownloadEngineOptions::default(),
        );
        assert_eq!(planned[0].url, healthy, "冷却中的源必须被后移");
        assert_eq!(planned[1].url, url, "冷却中的源仍在列表末尾");

        reset_global_source_cooldowns();
        assert!(global_source_cooldowns().is_empty(), "冷却表应能清空");

        let _ = std::fs::remove_dir_all(&dir);
    }
}