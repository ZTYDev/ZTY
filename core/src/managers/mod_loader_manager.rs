//! 模组加载器管理器
//!
//! 支持 Fabric / Forge / Quilt / NeoForge 四种主流加载器:
//! - 获取指定 Minecraft 版本可用的加载器版本列表
//! - 判断加载器与 Minecraft 版本的兼容性
//! - 下载并集成加载器 profile JSON 到 versions 目录
//!
//! 所有加载器元数据请求优先使用 BMCLAPI 国内镜像, 失败回退官方源.
//!
//! 加载器安装原理:
//! - Fabric/Quilt: 通过 meta API 获取 profile JSON (包含 inheritsFrom 指向原版版本),
//!   将其写入 `versions/<mc_version>-<loader>/<mc_version>-<loader>.json`.
//! - Forge/NeoForge: 通过 BMCLAPI maven 获取预构建的 version JSON, 同样写入 versions 目录.
//! 启动器后续按通用 Minecraft 版本启动流程处理 (依赖原版版本作为 inheritsFrom).

use std::path::PathBuf;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

/// 模组加载器类型
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum ModLoaderType {
    Fabric,
    Forge,
    Quilt,
    NeoForge,
}

impl ModLoaderType {
    pub fn as_str(&self) -> &'static str {
        match self {
            ModLoaderType::Fabric => "fabric",
            ModLoaderType::Forge => "forge",
            ModLoaderType::Quilt => "quilt",
            ModLoaderType::NeoForge => "neoforge",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            ModLoaderType::Fabric => "Fabric",
            ModLoaderType::Forge => "Forge",
            ModLoaderType::Quilt => "Quilt",
            ModLoaderType::NeoForge => "NeoForge",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "fabric" => Some(ModLoaderType::Fabric),
            "forge" => Some(ModLoaderType::Forge),
            "quilt" => Some(ModLoaderType::Quilt),
            "neoforge" => Some(ModLoaderType::NeoForge),
            _ => None,
        }
    }

    pub fn all() -> &'static [ModLoaderType] {
        &[
            ModLoaderType::Fabric,
            ModLoaderType::Forge,
            ModLoaderType::Quilt,
            ModLoaderType::NeoForge,
        ]
    }
}

/// 加载器版本项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoaderVersion {
    /// 加载器版本号 (如 Fabric "0.16.0", Forge "47.3.0")
    pub version: String,
    /// 显示名称 (如 "Fabric Loader 0.16.0")
    pub display_name: String,
    /// 是否为稳定版 (Forge 的 recommended, Fabric 的 stable)
    pub stable: bool,
    /// 发布时间 (ISO 8601, 可选)
    pub release_time: Option<String>,
}

/// 加载器兼容性信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoaderCompatibility {
    /// 加载器类型
    pub loader: ModLoaderType,
    /// 是否支持该 Minecraft 版本
    pub supported: bool,
    /// 不支持时的原因说明 (genuine incompatibility, e.g. "Forge 不支持快照版本")
    pub reason: Option<String>,
    /// 该 MC 版本可用的加载器版本列表 (supported=false 时为空)
    pub versions: Vec<LoaderVersion>,
    /// 获取失败时的错误信息 (fetch error, e.g. "网络请求失败")
    /// 与 reason 区分: reason 表示"该加载器本质上不支持此 MC 版本",
    /// error 表示"无法获取加载器信息" (网络问题/API 不可达), 可重试.
    #[serde(default)]
    pub error: Option<String>,
}

/// 加载器安装请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoaderInstallRequest {
    /// Minecraft 版本 ID (如 "1.20.1")
    pub minecraft_version: String,
    /// 加载器类型
    pub loader: ModLoaderType,
    /// 加载器版本号 (来自 LoaderVersion.version)
    pub loader_version: String,
    /// 可选: 自定义版本 ID (默认 "<mc_version>-<loader>")
    pub custom_version_id: Option<String>,
}

/// 加载器安装结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoaderInstallResult {
    /// 实际生成的版本 ID (如 "1.20.1-fabric")
    pub version_id: String,
    /// 版本 JSON 文件路径
    pub version_json_path: String,
    /// 主类
    pub main_class: String,
    /// 继承的原版版本
    pub inherits_from: String,
}

/// 模组加载器管理器
pub struct ModLoaderManager {
    pub http_client: Client,
    /// 游戏根目录 (含 versions/ 子目录)
    pub game_directory: PathBuf,
}

impl ModLoaderManager {
    pub fn new(game_directory: PathBuf) -> Self {
        // Bug 修复: 之前 timeout=15s 对大响应 (Fabric 581KB / Quilt 870KB / Forge 209KB) 过短,
        // 在慢网络下会超时导致 "获取失败". 增加到 30s.
        // connect_timeout 也增加到 10s 应对网络波动.
        let client = Client::builder()
            .user_agent("ZestToYouLauncher/1.0")
            .timeout(std::time::Duration::from_secs(30))
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| Client::new());

        Self {
            http_client: client,
            game_directory,
        }
    }

    /// 拼接 versions 目录路径
    pub fn versions_dir(&self) -> PathBuf {
        self.game_directory.join("versions")
    }

    // ========================================================================
    // 兼容性检查
    // ========================================================================

    /// 判断 Minecraft 版本号是否支持指定加载器
    /// (基于该加载器的官方支持矩阵; 不实际请求 API)
    pub fn check_support(loader: ModLoaderType, mc_version: &str) -> (bool, Option<String>) {
        // 解析主版本号: 支持 "1.20.1", "1.20", "25w01a" 等
        let parsed = Self::parse_mc_version(mc_version);
        match loader {
            ModLoaderType::Fabric => {
                // Fabric 支持 1.14+ (快照也能用), 还支持部分 b1.7.3 旧版本
                if parsed.is_snapshot {
                    // 快照版需要查询 API 才能确定, 默认认为支持
                    return (true, None);
                }
                if let Some((major, minor, _patch)) = parsed.numeric {
                    // 1.14+ 支持
                    if major == 1 && minor >= 14 {
                        return (true, None);
                    }
                    // 1.13 及以下不支持 (b1.7.3 除外, 简化处理)
                    if major == 1 && minor < 14 {
                        return (
                            false,
                            Some("Fabric 仅支持 1.14 及以上版本".to_string()),
                        );
                    }
                }
                (true, None)
            }
            ModLoaderType::Quilt => {
                if parsed.is_snapshot {
                    return (true, None);
                }
                if let Some((major, minor, _patch)) = parsed.numeric {
                    if major == 1 && minor >= 14 {
                        return (true, None);
                    }
                    if major == 1 && minor < 14 {
                        return (
                            false,
                            Some("Quilt 仅支持 1.14 及以上版本".to_string()),
                        );
                    }
                }
                (true, None)
            }
            ModLoaderType::Forge => {
                if parsed.is_snapshot {
                    return (
                        false,
                        Some("Forge 通常不支持快照版本".to_string()),
                    );
                }
                if let Some((major, minor, _patch)) = parsed.numeric {
                    if major == 1 && minor >= 13 {
                        return (true, None);
                    }
                    if major == 1 && minor < 13 {
                        // 旧版本 (1.7-1.12) 也支持但建议手动安装, 此处标记为部分支持
                        return (
                            true,
                            Some("旧版本 Forge 支持有限, 推荐使用 1.13 及以上".to_string()),
                        );
                    }
                }
                (true, None)
            }
            ModLoaderType::NeoForge => {
                if parsed.is_snapshot {
                    return (
                        false,
                        Some("NeoForge 暂不支持快照版本, 请选择正式版".to_string()),
                    );
                }
                if let Some((major, minor, patch)) = parsed.numeric {
                    // 1.20.1 的历史 NeoForge 以 net.neoforged:forge 47.1.x 发布 (仍可正常安装)
                    if major == 1 && minor == 20 && patch == 1 {
                        return (true, None);
                    }
                    // NeoForge 从 1.20.2 开始使用 net.neoforged:neoforge 发布
                    if major == 1 && minor == 20 {
                        if patch < 2 {
                            return (
                                false,
                                Some("NeoForge 不支持该版本, 请使用 Forge".to_string()),
                            );
                        }
                        return (true, None);
                    }
                    if major == 1 && minor > 20 {
                        return (true, None);
                    }
                    // 26.x 起 Minecraft 改为年份版本号 (如 26.3), NeoForge 同步使用
                    // <mc_major>.<mc_minor>.<mc_patch>.<build> 格式 (如 26.3.0.100)
                    if major >= 26 {
                        return (true, None);
                    }
                    return (
                        false,
                        Some("NeoForge 仅支持 1.20.1 及 1.20.2 以上的版本".to_string()),
                    );
                }
                (true, None)
            }
        }
    }

    /// 解析 MC 版本号
    fn parse_mc_version(version: &str) -> ParsedMcVersion {
        // 快照格式: 两位年份 + w + 周次 (如 24w14a, 25w01b)
        let lower = version.to_lowercase();
        if lower.len() >= 4 {
            let prefix = &lower[..2];
            let third = lower.chars().nth(2).unwrap_or(' ');
            if prefix.chars().all(|c| c.is_ascii_digit())
                && third == 'w'
                && lower[3..].chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
            {
                return ParsedMcVersion {
                    numeric: None,
                    is_snapshot: true,
                };
            }
        }
        // 新版快照/预发布命名: 26.4-snapshot-7 / 26.3-pre-2 / 26.3-rc-1
        if lower.contains("-snapshot") || lower.contains("-pre-") || lower.contains("-rc-") {
            return ParsedMcVersion {
                numeric: None,
                is_snapshot: true,
            };
        }
        // 数字版本号 1.20.1 / 1.20 / 1.21 / 26.3
        let parts: Vec<&str> = version.split('.').collect();
        if parts.is_empty() {
            return ParsedMcVersion {
                numeric: None,
                is_snapshot: false,
            };
        }
        let major = parts[0].parse::<u32>().ok();
        if let Some(major) = major {
            let minor = parts.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
            let patch = parts.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
            return ParsedMcVersion {
                numeric: Some((major, minor, patch)),
                is_snapshot: false,
            };
        }
        ParsedMcVersion {
            numeric: None,
            is_snapshot: false,
        }
    }

    // ========================================================================
    // 加载器版本列表查询
    // ========================================================================

    /// 获取所有加载器在指定 MC 版本上的兼容性信息
    ///
    /// 并行请求 4 个加载器, 缩短总耗时 (避免单个加载器请求超时阻塞其他加载器).
    pub async fn get_all_loaders(
        &self,
        mc_version: &str,
    ) -> Result<Vec<LoaderCompatibility>, String> {
        let (fabric, forge, quilt, neoforge) = tokio::join!(
            self.get_loader_versions(ModLoaderType::Fabric, mc_version),
            self.get_loader_versions(ModLoaderType::Forge, mc_version),
            self.get_loader_versions(ModLoaderType::Quilt, mc_version),
            self.get_loader_versions(ModLoaderType::NeoForge, mc_version),
        );
        Ok(vec![fabric, forge, quilt, neoforge])
    }

    /// 获取单个加载器在指定 MC 版本上的兼容性信息
    pub async fn get_loader_versions(
        &self,
        loader: ModLoaderType,
        mc_version: &str,
    ) -> LoaderCompatibility {
        let (supported, reason) = Self::check_support(loader, mc_version);
        if !supported {
            // Genuine incompatibility: 该加载器本质上不支持此 MC 版本
            return LoaderCompatibility {
                loader,
                supported: false,
                reason,
                versions: Vec::new(),
                error: None,
            };
        }

        let versions_result = match loader {
            ModLoaderType::Fabric => self.fetch_fabric_loader_versions(mc_version).await,
            ModLoaderType::Forge => self.fetch_forge_loader_versions(mc_version).await,
            ModLoaderType::Quilt => self.fetch_quilt_loader_versions(mc_version).await,
            ModLoaderType::NeoForge => self.fetch_neoforge_loader_versions(mc_version).await,
        };

        match versions_result {
            Ok(versions) => {
                if versions.is_empty() {
                    // 该 MC 版本暂无可用加载器版本 (罕见, 但并非"不兼容")
                    LoaderCompatibility {
                        loader,
                        supported: false,
                        reason: Some("该 MC 版本暂无可用的加载器版本".to_string()),
                        versions,
                        error: None,
                    }
                } else {
                    LoaderCompatibility {
                        loader,
                        supported: true,
                        reason,
                        versions,
                        error: None,
                    }
                }
            }
            Err(e) => {
                warn!(
                    "获取 {} 在 MC {} 的加载器版本失败: {}",
                    loader.display_name(),
                    mc_version,
                    e
                );
                // Fetch error: 网络问题或 API 不可达, 与"不兼容"区分
                LoaderCompatibility {
                    loader,
                    supported: false,
                    reason: None,
                    versions: Vec::new(),
                    error: Some(format!("获取加载器版本失败: {}", e)),
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Fabric
    // -----------------------------------------------------------------------

    /// Fabric loader 版本列表
    async fn fetch_fabric_loader_versions(
        &self,
        mc_version: &str,
    ) -> Result<Vec<LoaderVersion>, String> {
        // 多源故障转移: BMCLAPI (默认) → 官方源
        // 遵循 BMCLAPI 官方文档: https://bmclapidoc.bangbang93.com/
        // - BMCLAPI 镜像 Fabric meta (https://bmclapi2.bangbang93.com/fabric-meta)
        // - 官方源 meta.fabricmc.net 作为回退 (BMCLAPI 限流 429 时使用)
        let urls = [
            format!(
                "https://bmclapi2.bangbang93.com/fabric-meta/v2/versions/loader/{}",
                mc_version
            ),
            format!(
                "https://meta.fabricmc.net/v2/versions/loader/{}",
                mc_version
            ),
        ];

        let json_value = self.fetch_json_first_success(&urls).await?;
        // Fabric 返回: [{ "loader": { "version": "...", "stable": true }, "intermediary": {...} }, ...]
        let arr = json_value
            .as_array()
            .ok_or_else(|| "Fabric loader 响应格式错误: 期望数组".to_string())?;
        let mut result = Vec::new();
        for item in arr {
            if let Some(loader_obj) = item.get("loader") {
                let version = loader_obj
                    .get("version")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if version.is_empty() {
                    continue;
                }
                let stable = loader_obj
                    .get("stable")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                result.push(LoaderVersion {
                    display_name: format!("Fabric Loader {}", version),
                    version,
                    stable,
                    release_time: None,
                });
            }
        }
        Ok(result)
    }

    // -----------------------------------------------------------------------
    // Forge
    // -----------------------------------------------------------------------

    /// Forge loader 版本列表
    async fn fetch_forge_loader_versions(
        &self,
        mc_version: &str,
    ) -> Result<Vec<LoaderVersion>, String> {
        // 多源故障转移: BMCLAPI (默认) → 官方源
        // 遵循 BMCLAPI 官方文档: https://bmclapidoc.bangbang93.com/
        // - BMCLAPI 镜像 Forge maven (https://bmclapi2.bangbang93.com/maven)
        // - 官方源 files.minecraftforge.net 作为回退
        // 注: 华为云镜像 repo.huaweicloud.com/maven/* 实际返回 HTML SPA 页面, 不可用
        let promotions_urls = [
            "https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/promotions_slim.json".to_string(),
            "https://files.minecraftforge.net/maven/net/minecraftforge/forge/promotions_slim.json".to_string(),
        ];

        // Bug 修复: fetch_json_first_success 只检查 JSON 解析成功, 不检查内容是否包含目标 MC 版本.
        // BMCLAPI 的 promotions_slim.json 已过时 (仅到 1.15.2), 会被当作成功返回,
        // 但提取 1.20.1-recommended 时找不到. 修复: 如果当前源不包含目标 key, 尝试下一个源.
        let mut promotions = None;
        for url in &promotions_urls {
            match self.http_client.get(url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(text) = resp.text().await {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                            // 检查是否包含目标 MC 版本的 recommended/latest key
                            let rec_key = format!("{}-recommended", mc_version);
                            let lat_key = format!("{}-latest", mc_version);
                            let has_target = v.get("promos")
                                .and_then(|p| p.as_object())
                                .map(|p| p.contains_key(&rec_key) || p.contains_key(&lat_key))
                                .unwrap_or(false);
                            if has_target {
                                promotions = Some(v);
                                break;
                            }
                            // 不包含目标 key, 继续尝试下一个源
                        }
                    }
                }
                _ => continue,
            }
        }
        let promotions = match promotions {
            Some(v) => v,
            None => serde_json::json!({}), // 所有源都不包含目标 key, 后续从 maven-metadata.xml 提取
        };
        let promos = promotions
            .get("promos")
            .and_then(|p| p.as_object())
            .cloned()
            .unwrap_or_default();

        // recommended 与 latest 版本号
        let recommended_key = format!("{}-recommended", mc_version);
        let latest_key = format!("{}-latest", mc_version);
        let recommended = promos.get(&recommended_key).and_then(|v| v.as_str());
        let latest = promos.get(&latest_key).and_then(|v| v.as_str());

        // 尝试获取该 MC 版本所有可用版本 (从 maven-metadata.xml 解析)
        // 多源: 官方源 → BMCLAPI
        // 注: BMCLAPI 的 maven-metadata.xml 实测返回 403, 必须使用官方源;
        // 但保留 BMCLAPI 作为回退, 以防官方源不可达时仍能获取部分版本信息.
        let maven_urls = [
            "https://files.minecraftforge.net/maven/net/minecraftforge/forge/maven-metadata.xml".to_string(),
            "https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/maven-metadata.xml".to_string(),
        ];

        let mut versions: Vec<LoaderVersion> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

        // 先添加 recommended/latest (若存在)
        if let Some(r) = recommended {
            if !seen.contains(r) {
                seen.insert(r.to_string());
                versions.push(LoaderVersion {
                    version: r.to_string(),
                    display_name: format!("Forge {} (推荐)", r),
                    stable: true,
                    release_time: None,
                });
            }
        }
        if let Some(l) = latest {
            if !seen.contains(l) {
                seen.insert(l.to_string());
                versions.push(LoaderVersion {
                    version: l.to_string(),
                    display_name: format!("Forge {} (最新)", l),
                    stable: false,
                    release_time: None,
                });
            }
        }

        // 从 maven-metadata.xml 获取所有版本 (该文件包含所有 MC 版本混合的版本号)
        // 形式为 "<mc_version>-<forge_version>" 如 "1.20.1-47.3.0"
        //
        // Bug 修复: 之前版本在第一个成功 HTTP 响应后立即 break, 即使提取的版本数为 0.
        // 当 BMCLAPI 的 maven-metadata.xml 已过时 (仅到 1.18.2) 时, 1.20.1 提取到 0 个版本,
        // 代码会停止尝试并返回空列表, 导致用户看到 "Forge 不兼容".
        // 修复: 只有提取到至少 1 个版本才停止; 否则继续尝试下一个源.
        let mut tried_any_source = false;
        for url in &maven_urls {
            match self.http_client.get(url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(text) = resp.text().await {
                        let extracted = Self::extract_forge_versions_from_xml(&text, mc_version);
                        if !extracted.is_empty() {
                            for v in extracted {
                                if !seen.contains(&v) {
                                    seen.insert(v.clone());
                                    versions.push(LoaderVersion {
                                        display_name: format!("Forge {}", v),
                                        version: v,
                                        stable: false,
                                        release_time: None,
                                    });
                                }
                            }
                            tried_any_source = true;
                            break; // 提取到版本才停止
                        }
                        // 提取到 0 个版本, 继续尝试下一个源 (BMCLAPI 过时数据 → 官方源)
                    }
                }
                _ => continue,
            }
        }
        // 如果所有源都尝试过但未提取到任何版本, 至少标记 tried_any_source=true
        // 避免未使用变量警告
        let _ = tried_any_source;

        Ok(versions)
    }

    /// 从 maven-metadata.xml 中提取指定 MC 版本对应的 Forge 版本号
    /// XML 中 <version> 形如 "1.20.1-47.3.0" 或 "1.20.1-47.3.0-1.7.10" 等
    fn extract_forge_versions_from_xml(xml: &str, mc_version: &str) -> Vec<String> {
        let mut result = Vec::new();
        let prefix = format!("{}-", mc_version);
        // 简单 XML 解析: 提取所有 <version>...</version>
        let mut start = 0;
        while let Some(s) = xml[start..].find("<version>") {
            let abs_start = start + s + "<version>".len();
            if let Some(e) = xml[abs_start..].find("</version>") {
                let ver_str = &xml[abs_start..abs_start + e];
                if ver_str.starts_with(&prefix) {
                    // 去掉 "<mc_version>-" 前缀
                    let forge_ver = &ver_str[prefix.len()..];
                    if !forge_ver.is_empty() {
                        result.push(forge_ver.to_string());
                    }
                }
                start = abs_start + e + "</version>".len();
            } else {
                break;
            }
        }
        result
    }

    // -----------------------------------------------------------------------
    // Quilt
    // -----------------------------------------------------------------------

    /// Quilt loader 版本列表
    async fn fetch_quilt_loader_versions(
        &self,
        mc_version: &str,
    ) -> Result<Vec<LoaderVersion>, String> {
        // 多源故障转移: 官方源 → BMCLAPI
        // - 官方源 meta.quiltmc.org 国内可达
        // - BMCLAPI 的 /quilt-meta/v3/versions/loader/{mc_version} 端点不可用 (404), 仅作回退尝试
        // 注: 华为云镜像 repo.huaweicloud.com/quilt-meta/* 实际返回 HTML SPA 页面, 不可用
        let urls = [
            format!(
                "https://meta.quiltmc.org/v3/versions/loader/{}",
                mc_version
            ),
            format!(
                "https://bmclapi2.bangbang93.com/quilt-meta/v3/versions/loader/{}",
                mc_version
            ),
        ];

        let json_value = self.fetch_json_first_success(&urls).await?;
        let arr = json_value
            .as_array()
            .ok_or_else(|| "Quilt loader 响应格式错误: 期望数组".to_string())?;
        let mut result = Vec::new();
        for item in arr {
            if let Some(loader_obj) = item.get("loader") {
                let version = loader_obj
                    .get("version")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if version.is_empty() {
                    continue;
                }
                let stable = loader_obj
                    .get("stable")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                result.push(LoaderVersion {
                    display_name: format!("Quilt Loader {}", version),
                    version,
                    stable,
                    release_time: None,
                });
            }
        }
        Ok(result)
    }

    // -----------------------------------------------------------------------
    // NeoForge
    // -----------------------------------------------------------------------

    /// NeoForge loader 版本列表
    ///
    /// 版本号规则 (随 Minecraft 版本号体系变化):
    /// - 1.20.1: 历史版本发布在 `net.neoforged:forge`, 版本号形如 `1.20.1-47.1.106`
    /// - 1.20.2 ~ 1.21.x: `net.neoforged:neoforge`, 版本号形如 `20.2.3-beta` / `21.1.265`
    /// - 26.x 起 (Minecraft 改为年份版本号): 版本号形如 `26.3.0.100` (前 3 段即 MC 版本)
    ///
    /// 多源故障转移: BMCLAPI → 官方源
    async fn fetch_neoforge_loader_versions(
        &self,
        mc_version: &str,
    ) -> Result<Vec<LoaderVersion>, String> {
        // 1.20.1 走独立的兼容产物 (net.neoforged:forge)
        if Self::is_legacy_neoforge_mc(mc_version) {
            return self.fetch_legacy_neoforge_versions(mc_version).await;
        }

        // maven-metadata.xml 包含所有 NeoForge 版本号, 需按 mc_version 过滤
        // 多源: BMCLAPI (默认) → 官方源
        let maven_urls = [
            "https://bmclapi2.bangbang93.com/maven/net/neoforged/neoforge/maven-metadata.xml".to_string(),
            "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml".to_string(),
        ];

        let mut versions: Vec<LoaderVersion> = Vec::new();
        // 只有提取到至少 1 个版本才停止; 否则继续尝试下一个源
        // (BMCLAPI 的元数据可能滞后, 提取到 0 个版本时回退官方源)
        for url in &maven_urls {
            match self.http_client.get(url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(text) = resp.text().await {
                        let extracted = Self::extract_neoforge_versions_from_xml(&text, mc_version);
                        if !extracted.is_empty() {
                            for v in extracted {
                                versions.push(LoaderVersion {
                                    display_name: format!("NeoForge {}", v),
                                    version: v.clone(),
                                    stable: !v.contains('-'),
                                    release_time: None,
                                });
                            }
                            break;
                        }
                    }
                }
                _ => continue,
            }
        }

        Ok(versions)
    }

    /// 是否为使用 net.neoforged:forge (47.1.x) 的 NeoForge 历史版本 (MC 1.20.1)
    fn is_legacy_neoforge_mc(mc_version: &str) -> bool {
        matches!(
            Self::parse_mc_version(mc_version).numeric,
            Some((1, 20, 1))
        )
    }

    /// NeoForge 1.20.1 历史版本列表 (net.neoforged:forge, 版本号形如 1.20.1-47.1.106)
    async fn fetch_legacy_neoforge_versions(
        &self,
        mc_version: &str,
    ) -> Result<Vec<LoaderVersion>, String> {
        let maven_urls = [
            "https://bmclapi2.bangbang93.com/maven/net/neoforged/forge/maven-metadata.xml"
                .to_string(),
            "https://maven.neoforged.net/releases/net/neoforged/forge/maven-metadata.xml"
                .to_string(),
        ];
        let prefix = format!("{}-", mc_version);

        for url in &maven_urls {
            match self.http_client.get(url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(text) = resp.text().await {
                        let mut versions: Vec<LoaderVersion> = Vec::new();
                        for ver in Self::xml_version_tags(&text) {
                            // 元数据中个别条目缺少 MC 前缀 (如 "47.1.82")
                            let loader_version = if let Some(stripped) = ver.strip_prefix(&prefix) {
                                stripped.to_string()
                            } else if ver.starts_with("47.") {
                                ver.clone()
                            } else {
                                continue;
                            };
                            versions.push(LoaderVersion {
                                display_name: format!("NeoForge {} (1.20.1)", loader_version),
                                version: loader_version,
                                stable: true,
                                release_time: None,
                            });
                        }
                        if !versions.is_empty() {
                            versions.sort_by(|a, b| {
                                let ka = Self::neoforge_sort_key(&a.version);
                                let kb = Self::neoforge_sort_key(&b.version);
                                kb.1.cmp(&ka.1)
                            });
                            return Ok(versions);
                        }
                    }
                }
                _ => continue,
            }
        }
        Err("获取 NeoForge 1.20.1 版本列表失败".to_string())
    }

    /// 从 maven-metadata.xml 中提取指定 MC 版本对应的 NeoForge 版本号
    ///
    /// NeoForge 版本号到 MC 版本的映射规则 (见 `neoforge_version_to_mc`):
    /// - "20.2.3-beta" → MC 1.20.2, "21.1.265" → MC 1.21.1, "21.9.16-beta" → MC 1.21.9
    /// - "26.3.0.101" → MC 26.3, "26.1.2.126" → MC 26.1.2
    /// - 为快照构建的版本 (含 +snapshot / -alpha / -pre / -rc) 不参与正式版匹配
    fn extract_neoforge_versions_from_xml(xml: &str, mc_version: &str) -> Vec<String> {
        let mut result: Vec<String> = Self::xml_version_tags(xml)
            .into_iter()
            .filter(|ver| !Self::neoforge_version_is_snapshot_build(ver))
            .filter(|ver| {
                Self::neoforge_version_to_mc(ver)
                    .map(|mapped| mapped == mc_version)
                    .unwrap_or(false)
            })
            .collect();

        // 新版本优先: 用户默认选中的就是最新可用版本
        result.sort_by(|a, b| {
            let ka = Self::neoforge_sort_key(a);
            let kb = Self::neoforge_sort_key(b);
            ka.0.cmp(&kb.0).then_with(|| kb.1.cmp(&ka.1))
        });
        result
    }

    /// 提取 XML 中所有 `<version>...</version>` 的文本
    fn xml_version_tags(xml: &str) -> Vec<String> {
        let mut result = Vec::new();
        let mut start = 0;
        while let Some(s) = xml[start..].find("<version>") {
            let abs_start = start + s + "<version>".len();
            if let Some(e) = xml[abs_start..].find("</version>") {
                result.push(xml[abs_start..abs_start + e].trim().to_string());
                start = abs_start + e + "</version>".len();
            } else {
                break;
            }
        }
        result
    }

    /// NeoForge 版本号 → 对应 Minecraft 版本号
    ///
    /// - 旧格式 (3 段): `21.1.265` → MC `1.21.1`, `20.2.3-beta` → MC `1.20.2`
    /// - 新格式 (4 段, 26.x 起): `26.3.0.101` → MC `26.3`, `26.1.2.126` → MC `26.1.2`
    /// - 无法识别的条目 (如 `0.25w14craftmine.3-beta`) 返回 None
    fn neoforge_version_to_mc(ver: &str) -> Option<String> {
        // 去掉预发布/快照后缀: 26.1.0.0-alpha.1+snapshot-1
        let core = ver.split(['+', '-']).next().unwrap_or("");
        let parts: Vec<u32> = core
            .split('.')
            .map(|s| s.parse::<u32>().ok())
            .collect::<Option<Vec<u32>>>()?;
        match parts.len() {
            3 if parts[0] >= 20 => Some(if parts[1] == 0 {
                format!("1.{}", parts[0])
            } else {
                format!("1.{}.{}", parts[0], parts[1])
            }),
            4 if parts[0] >= 26 => Some(if parts[2] == 0 {
                format!("{}.{}", parts[0], parts[1])
            } else {
                format!("{}.{}.{}", parts[0], parts[1], parts[2])
            }),
            _ => None,
        }
    }

    /// 是否为给快照版本准备的 NeoForge 构建 (不参与正式版匹配)
    fn neoforge_version_is_snapshot_build(ver: &str) -> bool {
        let lower = ver.to_lowercase();
        lower.contains("+snapshot")
            || lower.contains("-alpha")
            || lower.contains("-pre")
            || lower.contains("-rc")
    }

    /// 版本排序键: (是否为预发布, 数字段列表)
    fn neoforge_sort_key(ver: &str) -> (bool, Vec<u32>) {
        let core = ver.split(['+', '-']).next().unwrap_or("");
        (
            ver.contains('-'),
            core.split('.')
                .filter_map(|s| s.parse::<u32>().ok())
                .collect(),
        )
    }

    // ========================================================================
    // 加载器 profile JSON 获取与安装
    // ========================================================================

    /// 安装指定加载器到本地 versions 目录
    ///
    /// 步骤:
    /// 1. 获取加载器 profile JSON (Fabric/Quilt 通过 meta API, Forge/NeoForge 通过 maven)
    /// 2. 写入 `versions/<version_id>/<version_id>.json`
    /// 3. 返回安装结果 (版本 ID, 路径, mainClass, inheritsFrom)
    ///
    /// 注意: 此函数不下载原版版本文件, 调用方应确保原版版本已下载或在下载流程中.
    pub async fn install_loader(
        &self,
        request: &LoaderInstallRequest,
    ) -> Result<LoaderInstallResult, String> {
        let version_id = request.custom_version_id.clone().unwrap_or_else(|| {
            format!(
                "{}-{}",
                request.minecraft_version,
                request.loader.as_str()
            )
        });
        crate::utils::validate_version_id(&version_id)?;
        // 本地目录名可能带时间戳后缀, 拉取加载器 profile 必须用真实游戏版本号
        let profile_mc_version = crate::utils::version_display_id(&request.minecraft_version);

        let mut profile_json = match request.loader {
            ModLoaderType::Fabric => {
                self.fetch_fabric_profile_json(
                    &profile_mc_version,
                    &request.loader_version,
                )
                .await?
            }
            ModLoaderType::Quilt => {
                self.fetch_quilt_profile_json(
                    &profile_mc_version,
                    &request.loader_version,
                )
                .await?
            }
            ModLoaderType::Forge => {
                self.fetch_forge_version_json(
                    &profile_mc_version,
                    &request.loader_version,
                )
                .await?
            }
            ModLoaderType::NeoForge => {
                self.fetch_neoforge_version_json(&profile_mc_version, &request.loader_version)
                    .await?
            }
        };

        // 提取关键信息
        let main_class = profile_json
            .get("mainClass")
            .and_then(|v| v.as_str())
            .unwrap_or("net.minecraft.client.main.Main")
            .to_string();
        let inherits_from = profile_json
            .get("inheritsFrom")
            .and_then(|v| v.as_str())
            .unwrap_or(&request.minecraft_version)
            .to_string();

        // Bug 修复: version.json 中的 id 字段可能与实际版本 ID 不一致
        // (例如 Forge installer.jar 中的 version.json 的 id 是 "1.20.2-forge-48.1.0",
        // 但启动器创建的版本 ID 是 "1.20.2-forge"). 需要将 id 替换为实际版本 ID,
        // 否则 Minecraft 启动时可能因 id 不匹配而报错.
        if let Some(obj) = profile_json.as_object_mut() {
            obj.insert("id".to_string(), serde_json::Value::String(version_id.clone()));
        }

        // 写入版本目录
        let version_dir = self.versions_dir().join(&version_id);
        std::fs::create_dir_all(&version_dir)
            .map_err(|e| format!("创建版本目录失败: {}", e))?;
        let version_json_path = version_dir.join(format!("{}.json", version_id));
        let pretty = serde_json::to_string_pretty(&profile_json)
            .map_err(|e| format!("序列化 profile JSON 失败: {}", e))?;
        std::fs::write(&version_json_path, pretty)
            .map_err(|e| format!("写入 version JSON 失败: {}", e))?;

        info!(
            "[mod-loader] {} 安装完成: {} (inheritsFrom: {})",
            request.loader.display_name(),
            version_id,
            inherits_from
        );

        Ok(LoaderInstallResult {
            version_id,
            version_json_path: version_json_path.to_string_lossy().to_string(),
            main_class,
            inherits_from,
        })
    }

    /// Fabric profile JSON (含 inheritsFrom)
    async fn fetch_fabric_profile_json(
        &self,
        mc_version: &str,
        loader_version: &str,
    ) -> Result<serde_json::Value, String> {
        // 多源: BMCLAPI (默认) → 官方源
        // 遵循 BMCLAPI 官方文档: https://bmclapidoc.bangbang93.com/
        let urls = [
            format!(
                "https://bmclapi2.bangbang93.com/fabric-meta/v2/versions/loader/{}/{}/profile/json",
                mc_version, loader_version
            ),
            format!(
                "https://meta.fabricmc.net/v2/versions/loader/{}/{}/profile/json",
                mc_version, loader_version
            ),
        ];
        self.fetch_json_first_success(&urls).await
    }

    /// Quilt profile JSON (含 inheritsFrom)
    async fn fetch_quilt_profile_json(
        &self,
        mc_version: &str,
        loader_version: &str,
    ) -> Result<serde_json::Value, String> {
        // 多源: 官方源 → BMCLAPI
        // 注: BMCLAPI 文档明确标注 Quilt "由于上游API存在bug，暂时不可用",
        // 因此 Quilt 必须优先使用官方源, BMCLAPI 仅作回退尝试.
        let urls = [
            format!(
                "https://meta.quiltmc.org/v3/versions/loader/{}/{}/profile/json",
                mc_version, loader_version
            ),
            format!(
                "https://bmclapi2.bangbang93.com/quilt-meta/v3/versions/loader/{}/{}/profile/json",
                mc_version, loader_version
            ),
        ];
        self.fetch_json_first_success(&urls).await
    }

    /// forge version JSON (含 inheritsFrom, libraries)
    /// Bug 修复: Forge 已停止提供独立 version JSON 文件 (HTTP 404),
    /// 必须从 installer.jar 中提取 version.json。
    /// installer.jar 内部结构:
    ///   - version.json: 完整的 Minecraft 版本 JSON (含 mainClass, inheritsFrom, libraries)
    ///   - install_profile.json: 安装配置
    ///   - data/: 数据文件 (client.lzma, server.lzma 等)
    ///   - maven/: 内嵌的 maven 库 (新版 installer 可能没有)
    ///
    /// BMCLAPI 路径: https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/{mc_version}-{forge_version}/forge-{mc_version}-{forge_version}-installer.jar
    async fn fetch_forge_version_json(
        &self,
        mc_version: &str,
        forge_version: &str,
    ) -> Result<serde_json::Value, String> {
        let version_str = format!("{}-{}", mc_version, forge_version);
        // 1. 先尝试直接下载 version JSON (旧版本可能还有)
        // 多源: BMCLAPI (默认) → 官方源
        let json_urls = [
            format!(
                "https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/{}/forge-{}.json",
                version_str, version_str
            ),
            format!(
                "https://files.minecraftforge.net/maven/net/minecraftforge/forge/{}/forge-{}.json",
                version_str, version_str
            ),
        ];
        if let Ok(json) = self.fetch_json_first_success(&json_urls).await {
            info!("[mod-loader] Forge version JSON 直接下载成功: {}", version_str);
            return Ok(json);
        }

        // 2. 回退: 下载 installer.jar 并提取 version.json
        info!("[mod-loader] version JSON 不可用, 尝试从 installer.jar 提取: {}", version_str);
        // 多源: BMCLAPI (默认) → 官方源
        let installer_urls = [
            format!(
                "https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/{}/forge-{}-installer.jar",
                version_str, version_str
            ),
            format!(
                "https://maven.minecraftforge.net/net/minecraftforge/forge/{}/forge-{}-installer.jar",
                version_str, version_str
            ),
            format!(
                "https://files.minecraftforge.net/maven/net/minecraftforge/forge/{}/forge-{}-installer.jar",
                version_str, version_str
            ),
        ];

        // Bug 修复 (偶发失败): installer.jar 体积较大 (数 MB ~ 数十 MB), 原 30s 总超时
        // 在慢网络下会在读取响应体时超时 ("operation timed out"). 另外, 某个镜像可能
        // 返回 200 但内容是错误页或损坏的 zip, 旧实现取到第一份字节就停止, 不会继续
        // 尝试其它源. 现改为 "下载 → 提取 → 解析" 整条链路成功才算成功,
        // 任一环节失败都继续尝试下一个源, 网络类错误还会重试一次.
        let json = self
            .fetch_installer_version_json(&installer_urls, "Forge")
            .await
            .map_err(|e| format!("Forge installer 下载或解析失败: {}", e))?;
        info!("[mod-loader] 从 installer.jar 提取 version.json 成功: {}", version_str);
        Ok(json)
    }

    /// 从 jar (zip) 字节流中提取 version.json 内容
    fn extract_version_json_from_jar(bytes: &[u8]) -> Result<String, String> {
        let cursor = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(cursor)
            .map_err(|e| format!("打开 zip 失败: {}", e))?;
        let mut file = archive.by_name("version.json")
            .map_err(|e| format!("查找 version.json 失败: {}", e))?;
        let mut content = String::new();
        std::io::Read::read_to_string(&mut file, &mut content)
            .map_err(|e| format!("读取 version.json 失败: {}", e))?;
        Ok(content)
    }

    /// NeoForge version JSON
    /// Bug 修复: NeoForge 也停止提供独立 version JSON 文件 (HTTP 404),
    /// 必须从 installer.jar 中提取 version.json (与 Forge 相同的处理方式).
    /// 注意 MC 1.20.1 的历史版本发布在 net.neoforged:forge, 版本号为 `1.20.1-47.1.106`.
    async fn fetch_neoforge_version_json(
        &self,
        mc_version: &str,
        neoforge_version: &str,
    ) -> Result<serde_json::Value, String> {
        // 解析产物坐标: (artifactId, 完整 artifact 版本号)
        // - 常规: net/neoforged/neoforge/{ver} → neoforge-{ver}
        // - 1.20.1: net/neoforged/forge/1.20.1-{ver} → forge-1.20.1-{ver}
        let (artifact_dir, artifact_name, artifact_version) =
            if Self::is_legacy_neoforge_mc(mc_version) {
                let full = format!("{}-{}", mc_version, neoforge_version);
                ("net/neoforged/forge", "forge", full)
            } else {
                ("net/neoforged/neoforge", "neoforge", neoforge_version.to_string())
            };

        // 1. 先尝试直接下载 version JSON
        // 多源: BMCLAPI (默认) → 官方源
        let json_urls = [
            format!(
                "https://bmclapi2.bangbang93.com/maven/{}/{}/{}-{}.json",
                artifact_dir, artifact_version, artifact_name, artifact_version
            ),
            format!(
                "https://maven.neoforged.net/releases/{}/{}/{}-{}.json",
                artifact_dir, artifact_version, artifact_name, artifact_version
            ),
        ];
        if let Ok(json) = self.fetch_json_first_success(&json_urls).await {
            info!("[mod-loader] NeoForge version JSON 直接下载成功: {}", artifact_version);
            return Ok(json);
        }

        // 2. 回退: 下载 installer.jar 并提取 version.json
        info!("[mod-loader] version JSON 不可用, 尝试从 installer.jar 提取: {}", artifact_version);
        // 多源: BMCLAPI (默认) → 官方源
        let installer_urls = [
            format!(
                "https://bmclapi2.bangbang93.com/maven/{}/{}/{}-{}-installer.jar",
                artifact_dir, artifact_version, artifact_name, artifact_version
            ),
            format!(
                "https://maven.neoforged.net/releases/{}/{}/{}-{}-installer.jar",
                artifact_dir, artifact_version, artifact_name, artifact_version
            ),
        ];

        // Bug 修复 (偶发失败): 与 Forge 相同, installer 体积较大且镜像可能返回无效内容,
        // 改为逐源执行 "下载 → 提取 → 解析", 失败即切换下一个源, 网络错误重试一次.
        let json = self
            .fetch_installer_version_json(&installer_urls, "NeoForge")
            .await
            .map_err(|e| format!("NeoForge installer 下载或解析失败: {}", e))?;
        info!("[mod-loader] 从 installer.jar 提取 version.json 成功: {}", artifact_version);
        Ok(json)
    }

    // ========================================================================
    // 通用辅助
    // ========================================================================

    /// 下载 installer.jar 并提取其中的 version.json.
    ///
    /// 大文件在慢网络下需要远长于 JSON 请求的时间, 因此每条请求单独设置 300s 超时,
    /// 避免沿用 http_client 的 30s 总超时导致读取响应体时 "operation timed out".
    /// 不同镜像偶尔会返回 200 + 错误页/截断内容, 所以必须校验内容,
    /// 任一环节失败都继续尝试下一个源; 网络类错误对同一源额外重试一次.
    async fn fetch_installer_version_json(
        &self,
        urls: &[String],
        loader_name: &str,
    ) -> Result<serde_json::Value, String> {
        let mut errors: Vec<String> = Vec::new();
        for (i, url) in urls.iter().enumerate() {
            if i > 0 {
                info!("[mod-loader] {} 尝试备用源: {}", loader_name, url);
            }
            for attempt in 1..=2 {
                let request = self
                    .http_client
                    .get(url)
                    .timeout(std::time::Duration::from_secs(300));
                match request.send().await {
                    Ok(resp) if resp.status().is_success() => {
                        let bytes = match resp.bytes().await {
                            Ok(b) => b,
                            Err(e) => {
                                warn!(
                                    "[mod-loader] 读取 {} 响应失败 (第 {} 次): {}",
                                    url, attempt, e
                                );
                                errors.push(format!("{} 读取响应失败: {}", url, e));
                                // 超时已经耗尽了单次 300s 配额, 不再重试, 直接换源
                                if e.is_timeout() {
                                    break;
                                }
                                continue;
                            }
                        };
                        // 内容已拿到, 但仍可能不是有效的 installer.jar
                        match Self::extract_version_json_from_jar(&bytes) {
                            Ok(json_str) => match serde_json::from_str::<serde_json::Value>(&json_str) {
                                Ok(v) => return Ok(v),
                                Err(e) => {
                                    warn!("[mod-loader] {} 的 version.json 解析失败: {}", url, e);
                                    errors.push(format!("{} version.json 解析失败: {}", url, e));
                                    break;
                                }
                            },
                            Err(e) => {
                                warn!("[mod-loader] 从 {} 提取 version.json 失败: {}", url, e);
                                errors.push(format!("{} 提取 version.json 失败: {}", url, e));
                                break;
                            }
                        }
                    }
                    Ok(resp) => {
                        warn!("[mod-loader] {} 返回 HTTP {}", url, resp.status());
                        errors.push(format!("{} 返回 HTTP {}", url, resp.status()));
                        break;
                    }
                    Err(e) => {
                        warn!("[mod-loader] 请求 {} 失败 (第 {} 次): {}", url, attempt, e);
                        errors.push(format!("{} 请求失败: {}", url, e));
                        // 超时已经耗尽了单次 300s 配额, 不再重试, 直接换源
                        if e.is_timeout() {
                            break;
                        }
                        continue;
                    }
                }
            }
        }
        Err(format!(
            "所有 {} installer 源均失败: {}",
            loader_name,
            errors.join("; ")
        ))
    }

    /// 按顺序尝试多个 JSON URL, 返回第一个成功解析的 JSON 值
    async fn fetch_json_first_success(
        &self,
        urls: &[String],
    ) -> Result<serde_json::Value, String> {
        let mut last_error = String::new();
        for (i, url) in urls.iter().enumerate() {
            if i > 0 {
                info!("[mod-loader] 尝试备用源: {}", url);
            }
            match self.http_client.get(url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    match resp.text().await {
                        Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
                            Ok(v) => return Ok(v),
                            Err(e) => {
                                last_error = format!("JSON 解析失败: {}", e);
                                warn!("[mod-loader] {} 返回的 JSON 解析失败: {}", url, e);
                            }
                        },
                        Err(e) => {
                            last_error = format!("读取响应失败: {}", e);
                            warn!("[mod-loader] 读取 {} 响应失败: {}", url, e);
                        }
                    }
                }
                Ok(resp) => {
                    last_error = format!("HTTP {}", resp.status());
                    warn!("[mod-loader] {} 返回 HTTP {}", url, resp.status());
                }
                Err(e) => {
                    last_error = format!("请求失败: {}", e);
                    warn!("[mod-loader] 请求 {} 失败: {}", url, e);
                }
            }
        }
        Err(format!("所有源均失败: {}", last_error))
    }
}

/// 解析后的 Minecraft 版本信息
#[derive(Debug, Clone)]
struct ParsedMcVersion {
    /// 数字版本号 (major, minor, patch)
    numeric: Option<(u32, u32, u32)>,
    /// 是否为快照版本 (如 24w14a)
    is_snapshot: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_mc_version() {
        assert_eq!(
            ModLoaderManager::parse_mc_version("1.20.1").numeric,
            Some((1, 20, 1))
        );
        assert_eq!(
            ModLoaderManager::parse_mc_version("1.20").numeric,
            Some((1, 20, 0))
        );
        assert!(ModLoaderManager::parse_mc_version("24w14a").is_snapshot);
        assert!(ModLoaderManager::parse_mc_version("25w01b").is_snapshot);
        assert!(!ModLoaderManager::parse_mc_version("1.20.1").is_snapshot);
    }

    #[test]
    fn test_check_support_fabric() {
        let (sup, _) = ModLoaderManager::check_support(ModLoaderType::Fabric, "1.20.1");
        assert!(sup);
        let (sup, _) = ModLoaderManager::check_support(ModLoaderType::Fabric, "1.13.2");
        assert!(!sup);
    }

    #[test]
    fn test_check_support_neoforge() {
        let (sup, _) = ModLoaderManager::check_support(ModLoaderType::NeoForge, "1.20.1");
        assert!(sup);
        let (sup, _) = ModLoaderManager::check_support(ModLoaderType::NeoForge, "1.21");
        assert!(sup);
        let (sup, _) = ModLoaderManager::check_support(ModLoaderType::NeoForge, "1.19.2");
        assert!(!sup);
        // 26.x 起 Minecraft 使用年份版本号, NeoForge 同步支持
        let (sup, _) = ModLoaderManager::check_support(ModLoaderType::NeoForge, "26.3");
        assert!(sup);
        let (sup, _) = ModLoaderManager::check_support(ModLoaderType::NeoForge, "26.4-snapshot-7");
        assert!(!sup);
    }

    #[test]
    fn test_parse_mc_version_new_scheme() {
        assert_eq!(
            ModLoaderManager::parse_mc_version("26.3").numeric,
            Some((26, 3, 0))
        );
        assert!(ModLoaderManager::parse_mc_version("26.4-snapshot-7").is_snapshot);
        assert!(ModLoaderManager::parse_mc_version("26.3-pre-2").is_snapshot);
        assert!(ModLoaderManager::parse_mc_version("26.3-rc-1").is_snapshot);
    }

    #[test]
    fn test_neoforge_version_to_mc() {
        assert_eq!(
            ModLoaderManager::neoforge_version_to_mc("20.2.3-beta").as_deref(),
            Some("1.20.2")
        );
        assert_eq!(
            ModLoaderManager::neoforge_version_to_mc("21.1.265").as_deref(),
            Some("1.21.1")
        );
        assert_eq!(
            ModLoaderManager::neoforge_version_to_mc("21.0.167").as_deref(),
            Some("1.21")
        );
        assert_eq!(
            ModLoaderManager::neoforge_version_to_mc("21.11.48").as_deref(),
            Some("1.21.11")
        );
        assert_eq!(
            ModLoaderManager::neoforge_version_to_mc("26.3.0.101").as_deref(),
            Some("26.3")
        );
        assert_eq!(
            ModLoaderManager::neoforge_version_to_mc("26.1.2.126").as_deref(),
            Some("26.1.2")
        );
        assert_eq!(
            ModLoaderManager::neoforge_version_to_mc("0.25w14craftmine.3-beta"),
            None
        );
    }

    #[test]
    fn test_extract_neoforge_versions_from_xml() {
        let xml = r#"
        <metadata>
          <versioning>
            <versions>
              <version>21.1.80</version>
              <version>21.1.265</version>
              <version>21.11.48</version>
              <version>26.3.0.64-beta</version>
              <version>26.3.0.101</version>
              <version>26.1.0.0-alpha.1+snapshot-1</version>
            </versions>
          </versioning>
        </metadata>
        "#;
        let v = ModLoaderManager::extract_neoforge_versions_from_xml(xml, "1.21.1");
        assert_eq!(v, vec!["21.1.265".to_string(), "21.1.80".to_string()]);

        let v = ModLoaderManager::extract_neoforge_versions_from_xml(xml, "26.3");
        assert_eq!(v, vec!["26.3.0.101".to_string(), "26.3.0.64-beta".to_string()]);
    }

    #[test]
    fn test_extract_forge_versions_from_xml() {
        let xml = r#"
        <metadata>
          <versioning>
            <versions>
              <version>1.20.1-47.3.0</version>
              <version>1.20.1-47.2.0</version>
              <version>1.19.2-43.1.0</version>
            </versions>
          </versioning>
        </metadata>
        "#;
        let v = ModLoaderManager::extract_forge_versions_from_xml(xml, "1.20.1");
        assert_eq!(v, vec!["47.3.0".to_string(), "47.2.0".to_string()]);
    }
}
