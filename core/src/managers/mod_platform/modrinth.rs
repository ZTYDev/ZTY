use super::{
    ModDependency, ModDetail, ModFile, ModPlatform, ModVersion, PlatformError, SearchParams,
    SearchResult,
};
use reqwest::Client;
use serde::Deserialize;
use std::time::Duration;

// Modrinth API 强制要求设置唯一标识应用的 User-Agent
// 格式: 用户名/启动器名/版本号 (联系方式)
// 参考: https://docs.modrinth.com/api/
const MODRINTH_USER_AGENT: &str = concat!("ZTY/", env!("CARGO_PKG_VERSION"), " (https://github.com/ZTYDev/ZTY)");

// Modrinth API 限流: 每分钟 300 次请求 (基于 IP)
// 参考: https://docs.modrinth.com/api/
const MAX_RETRIES: u32 = 3;
const RETRY_BASE_DELAY_MS: u64 = 1000;

fn handle_api_response(response: reqwest::Response) -> Result<reqwest::Response, PlatformError> {
    let status = response.status();
    if status.is_success() {
        Ok(response)
    } else {
        let status_code = status.as_u16();
        match status_code {
            404 => Err(PlatformError::NotFound),
            429 => Err(PlatformError::RateLimited),
            _ => {
                let reason = status.canonical_reason().unwrap_or("Unknown");
                Err(PlatformError::HttpStatus(status_code, reason.to_string()))
            }
        }
    }
}

const MODRINTH_API_BASE: &str = "https://api.modrinth.com/v2";

pub struct ModrinthClient {
    client: Client,
}

impl ModrinthClient {
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(MODRINTH_USER_AGENT)
            .build()
            .expect("Failed to build Modrinth client");

        ModrinthClient { client }
    }

    /// 发送 GET 请求并处理 429 限流重试 (指数退避)
    /// Modrinth API 限流: 每分钟 300 次请求
    /// 使用 reqwest 的 .query() 方法自动处理 URL 编码, 正确支持中文等非 ASCII 字符
    async fn get_with_retry(
        &self,
        url: &str,
        query: &[(&str, &str)],
    ) -> Result<reqwest::Response, PlatformError> {
        let mut last_err: Option<PlatformError> = None;
        for attempt in 0..=MAX_RETRIES {
            if attempt > 0 {
                // 指数退避: 1s, 2s, 4s
                let delay = RETRY_BASE_DELAY_MS * (1 << (attempt - 1));
                tokio::time::sleep(Duration::from_millis(delay)).await;
                tracing::warn!("[Modrinth] 限流重试 {}/{}: {}", attempt, MAX_RETRIES, url);
            }

            let response = self.client.get(url).query(query).send().await;
            match response {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        return Ok(resp);
                    }
                    if status.as_u16() == 429 && attempt < MAX_RETRIES {
                        // 限流, 可重试
                        last_err = Some(PlatformError::RateLimited);
                        continue;
                    }
                    // 非限流错误或重试次数用尽, 直接返回
                    return handle_api_response(resp);
                }
                Err(e) => {
                    // 网络错误, 可重试
                    if attempt < MAX_RETRIES {
                        last_err = Some(PlatformError::HttpError(e.to_string()));
                        continue;
                    }
                    last_err = Some(PlatformError::HttpError(e.to_string()));
                    break;
                }
            }
        }

        // 官方源在全部重试后仍不可达时, 自动回退到 MCIM 国内镜像。
        // 只在网络错误时回退: 如果是 429 限流或 404, 说明官方源本身是通的,
        // 换成镜像也不会改变结果。
        if matches!(last_err, Some(PlatformError::HttpError(_))) {
            let mirror = Self::mcim_api_url(url);
            if mirror != url {
                tracing::warn!("[Modrinth] 官方源不可达, 回退 MCIM 镜像: {}", mirror);
                return match self.client.get(&mirror).query(query).send().await {
                    Ok(resp) => {
                        if resp.status().is_success() {
                            Ok(resp)
                        } else {
                            handle_api_response(resp)
                        }
                    }
                    Err(e) => Err(PlatformError::HttpError(e.to_string())),
                };
            }
        }

        Err(last_err.unwrap_or(PlatformError::RateLimited))
    }

    /// MCIM 国内镜像的 API 地址
    ///
    /// 按 MCIM 官方文档的域名替换规则:
    /// `https://api.modrinth.com/...` → `https://mod.mcimirror.top/modrinth/...`
    /// 详情见 <https://www.mcimirror.top/>
    fn mcim_api_url(url: &str) -> String {
        url.replace(
            "https://api.modrinth.com/",
            "https://mod.mcimirror.top/modrinth/",
        )
        .replace(
            "http://api.modrinth.com/",
            "https://mod.mcimirror.top/modrinth/",
        )
    }

    /// 把 Modrinth CDN 文件地址改写为 MCIM 镜像地址
    /// `https://cdn.modrinth.com/...` → `https://mod.mcimirror.top/...`
    pub fn mcim_file_url(url: &str) -> String {
        url.replace("https://cdn.modrinth.com/", "https://mod.mcimirror.top/")
            .replace("http://cdn.modrinth.com/", "https://mod.mcimirror.top/")
    }

    pub async fn search_mods(
        &self,
        params: &SearchParams,
    ) -> Result<Vec<SearchResult>, PlatformError> {
        let mut facets: Vec<String> = Vec::new();
        // P1-10: 支持 project_type=resourcepack 等其他项目类型
        let ptype = params
            .project_type
            .clone()
            .unwrap_or_else(|| "mod".to_string());
        facets.push(format!("project_type:{}", ptype));

        if let Some(version) = &params.game_version {
            facets.push(format!("versions:{}", version));
        }
        if let Some(loader) = &params.loader {
            facets.push(format!("categories:{}", loader.to_lowercase()));
        }
        if let Some(category) = &params.category {
            facets.push(format!("categories:{}", category));
        }

        // Modrinth API facets 格式: array[array[string]]
        // 外层数组: AND 逻辑 (各筛选条件需同时满足)
        // 内层数组: OR 逻辑 (同一条件可多选)
        // 正确格式: [["project_type:mod"],["versions:1.20.1"],["categories:fabric"]]
        let facets_str = format!(
            "[{}]",
            facets
                .iter()
                .map(|f| format!("[\"{}\"]", f))
                .collect::<Vec<_>>()
                .join(",")
        );

        let limit_str = params.limit.to_string();
        let offset_str = params.offset.to_string();
        let mut query: Vec<(&str, &str)> = vec![
            ("query", params.query.as_str()),
            ("limit", &limit_str),
            ("offset", &offset_str),
            ("facets", &facets_str),
        ];

        if let Some(sort) = &params.sort_by {
            query.push(("index", self.sort_index(sort)));
        }

        let response = self
            .get_with_retry(&format!("{}/search", MODRINTH_API_BASE), &query)
            .await?;

        let data: ModrinthSearchResponse = response.json().await?;

        let results = data
            .hits
            .into_iter()
            .map(|h| self.modrinth_hit_to_search_result(&h))
            .collect();
        Ok(results)
    }

    pub async fn get_mod(&self, project_id: &str) -> Result<ModDetail, PlatformError> {
        let response = self
            .get_with_retry(
                &format!("{}/project/{}", MODRINTH_API_BASE, project_id),
                &[],
            )
            .await?;

        let data: ModrinthProject = response.json().await?;
        Ok(self.modrinth_project_to_detail(&data))
    }

    pub async fn get_mod_versions(
        &self,
        project_id: &str,
        game_version: Option<&str>,
        loader: Option<&str>,
    ) -> Result<Vec<ModVersion>, PlatformError> {
        let mut query: Vec<(&str, String)> = Vec::new();

        if let Some(version) = game_version {
            query.push(("game_versions", format!("[\"{}\"]", version)));
        }
        if let Some(loader) = loader {
            query.push(("loaders", format!("[\"{}\"]", loader.to_lowercase())));
        }

        let query_ref: Vec<(&str, &str)> = query.iter().map(|(k, v)| (*k, v.as_str())).collect();

        let response = self
            .get_with_retry(
                &format!("{}/project/{}/version", MODRINTH_API_BASE, project_id),
                &query_ref,
            )
            .await?;

        let data: Vec<ModrinthVersion> = response.json().await?;

        let versions: Vec<ModVersion> = data
            .iter()
            .map(|v| self.modrinth_version_to_version(project_id, v))
            .collect();
        Ok(versions)
    }

    pub async fn get_categories(&self) -> Result<Vec<ModrinthCategory>, PlatformError> {
        let response = self
            .get_with_retry(&format!("{}/tag/category", MODRINTH_API_BASE), &[])
            .await?;

        let data: Vec<ModrinthCategory> = response.json().await?;
        Ok(data)
    }

    /// P2-25: 按 slug 搜索 Modrinth 项目, 用于本地安装模组反查平台项目建立关联
    /// 注意: Modrinth 官方建议使用 project_id 而非 slug, 因为 slug 可能被作者修改
    /// 此函数仅用于本地模组反查场景 (本地模组只有 slug/名称, 无 project_id)
    /// 找到后立即通过 project_id 获取完整详情
    pub async fn find_by_slug(&self, slug: &str) -> Result<Option<ModDetail>, PlatformError> {
        // facets 格式: array[array[string]], 每个条件单独一个内层数组 (AND 逻辑)
        let facets_str = "[[\"project_type:mod\"]]";

        let response = self
            .get_with_retry(
                &format!("{}/search", MODRINTH_API_BASE),
                &[("query", slug), ("limit", "5"), ("facets", facets_str)],
            )
            .await?;

        let data: ModrinthSearchResponse = response.json().await?;

        if let Some(hit) = data.hits.iter().find(|h| h.slug.eq_ignore_ascii_case(slug)) {
            // 通过 project_id 获取完整详情 (官方建议使用 project_id)
            return self.get_mod(&hit.project_id).await.map(Some).or(Ok(None));
        }
        if let Some(hit) = data.hits.first() {
            return self.get_mod(&hit.project_id).await.map(Some).or(Ok(None));
        }
        Ok(None)
    }

    fn modrinth_hit_to_search_result(&self, h: &ModrinthSearchHit) -> SearchResult {
        let author = h.author.clone();
        let logo_url = h.icon_url.clone();

        SearchResult {
            platform: ModPlatform::Modrinth,
            project_id: h.project_id.clone(),
            slug: h.slug.clone(),
            name: h.title.clone(),
            summary: h.description.clone(),
            author,
            downloads: h.downloads as u64,
            logo_url,
            categories: h.categories.clone(),
            updated_at: h.date_modified.clone(),
            translated_name: None,
            translated_summary: None,
        }
    }

    fn modrinth_project_to_detail(&self, p: &ModrinthProject) -> ModDetail {
        let author = p.team.clone();
        let logo_url = p.icon_url.clone();

        ModDetail {
            platform: ModPlatform::Modrinth,
            project_id: p.id.clone(),
            slug: p.slug.clone(),
            name: p.title.clone(),
            summary: p.description.clone(),
            description: p.body.clone(),
            author,
            downloads: p.downloads as u64,
            followers: Some(p.followers as u64),
            logo_url,
            website_url: None,
            source_url: p.source_url.clone(),
            issues_url: p.issues_url.clone(),
            categories: p.categories.clone(),
            created_at: p.published.clone(),
            updated_at: p.updated.clone(),
            license: p.license.as_ref().map(|l| l.id.clone()),
            modrinth_slug: None,
            curseforge_slug: None,
        }
    }

    fn modrinth_version_to_version(&self, project_id: &str, v: &ModrinthVersion) -> ModVersion {
        let files: Vec<ModFile> = v
            .files
            .iter()
            .enumerate()
            .map(|(i, f)| ModFile {
                file_id: f
                    .hashes
                    .get("sha1")
                    .cloned()
                    .unwrap_or_else(|| format!("file_{}", i)),
                file_name: f.filename.clone(),
                file_size: f.size as u64,
                download_url: f.url.clone(),
                sha1: f.hashes.get("sha1").cloned(),
                sha512: f.hashes.get("sha512").cloned(),
                is_primary: f.primary,
            })
            .collect();

        let dependencies: Vec<ModDependency> = v
            .dependencies
            .iter()
            .map(|d| ModDependency {
                project_id: d.project_id.clone(),
                version_id: d.version_id.clone(),
                dependency_type: d.dependency_type.clone(),
                file_name: None,
            })
            .collect();

        ModVersion {
            platform: ModPlatform::Modrinth,
            project_id: project_id.to_string(),
            version_id: v.id.clone(),
            name: v.name.clone(),
            version_number: v.version_number.clone(),
            changelog: Some(v.changelog.clone()),
            game_versions: v.game_versions.clone(),
            loaders: v.loaders.clone(),
            release_type: v.version_type.clone(),
            downloads: v.downloads as u64,
            date_published: v.date_published.clone(),
            files,
            dependencies,
        }
    }

    fn sort_index(&self, sort: &str) -> &str {
        match sort.to_lowercase().as_str() {
            "relevance" => "relevance",
            "downloads" => "downloads",
            "follows" => "follows",
            "newest" => "newest",
            "updated" => "updated",
            "popularity" => "popularity",
            _ => "relevance",
        }
    }
}

impl Default for ModrinthClient {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Deserialize)]
struct ModrinthSearchResponse {
    hits: Vec<ModrinthSearchHit>,
    offset: u32,
    limit: u32,
    total_hits: u32,
}

#[derive(Debug, Deserialize)]
struct ModrinthSearchHit {
    project_id: String,
    slug: String,
    title: String,
    description: String,
    categories: Vec<String>,
    #[serde(default)]
    display_categories: Vec<String>,
    author: String,
    downloads: f64,
    follows: f64,
    #[serde(default)]
    icon_url: Option<String>,
    date_modified: String,
    latest_version: String,
    versions: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ModrinthProject {
    id: String,
    slug: String,
    title: String,
    description: String,
    body: String,
    categories: Vec<String>,
    #[serde(default)]
    additional_categories: Vec<String>,
    team: String,
    #[serde(default)]
    icon_url: Option<String>,
    published: String,
    updated: String,
    downloads: f64,
    followers: f64,
    status: String,
    #[serde(default)]
    license: Option<ModrinthLicense>,
    #[serde(default)]
    source_url: Option<String>,
    #[serde(default)]
    issues_url: Option<String>,
    #[serde(default)]
    wiki_url: Option<String>,
    #[serde(default)]
    discord_url: Option<String>,
    #[serde(default)]
    donation_urls: Vec<ModrinthDonationUrl>,
}

#[derive(Debug, Deserialize)]
struct ModrinthLicense {
    id: String,
    name: String,
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ModrinthDonationUrl {
    id: String,
    platform: String,
    url: String,
}

#[derive(Debug, Deserialize)]
struct ModrinthVersion {
    id: String,
    project_id: String,
    name: String,
    version_number: String,
    changelog: String,
    version_type: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    downloads: f64,
    date_published: String,
    files: Vec<ModrinthFile>,
    dependencies: Vec<ModrinthDependency>,
    status: String,
}

#[derive(Debug, Deserialize)]
struct ModrinthFile {
    hashes: std::collections::HashMap<String, String>,
    url: String,
    filename: String,
    primary: bool,
    size: i64,
}

#[derive(Debug, Deserialize)]
struct ModrinthDependency {
    #[serde(default)]
    version_id: Option<String>,
    #[serde(default)]
    project_id: Option<String>,
    dependency_type: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ModrinthCategory {
    pub name: String,
    pub slug: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub header: String,
    #[serde(default)]
    pub project_type: Option<String>,
}
