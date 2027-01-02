//! CurseForge 平台客户端。
//!
//! 官方 API 需要 `x-api-key` 请求头。启动器内置了一把官方 Key 作为兜底,
//! 用户未在「设置 → 下载」中填写时直接用它, 填写了则优先用用户的 Key。
//!
//! 只实现与 Modrinth 对齐的能力: 搜索、详情、文件列表、分类、依赖。
//! CurseForge 的文件下载地址由 API 返回, 若作者禁止第三方下载则为空。

use serde_json::Value;

use super::{
    ModDependency, ModDetail, ModFile, ModPlatform, ModVersion, PlatformError, SearchParams,
    SearchResult,
};

const CURSEFORGE_API_BASE: &str = "https://api.curseforge.com/v1";
/// 启动器内置的 CurseForge 官方 API Key: 用户未配置时使用, 保证模组搜索开箱可用。
/// 用户在「设置 → 下载」填写的 Key 优先于它。
pub const BUILTIN_API_KEY: &str = "$2a$10$wa0fzhJ8Z6DvIRofuK9La.xQeSC7j0TWw6uZFwf4e9RFb5c2nMqba";
const GAME_ID_MINECRAFT: u32 = 432;
const CLASS_ID_MOD: u32 = 6;
const CLASS_ID_RESOURCEPACK: u32 = 12;
const CLASS_ID_MODPACK: u32 = 4471;
const CLASS_ID_SHADER: u32 = 6552;
const CLASS_ID_DATAPACK: u32 = 6945;

/// 把前端 project_type 映射为 CurseForge 的 classId
fn class_id_for(project_type: Option<&str>) -> u32 {
    match project_type {
        Some("resourcepack") => CLASS_ID_RESOURCEPACK,
        Some("modpack") => CLASS_ID_MODPACK,
        Some("shader") => CLASS_ID_SHADER,
        Some("datapack") => CLASS_ID_DATAPACK,
        _ => CLASS_ID_MOD,
    }
}

pub struct CurseForgeClient {
    client: reqwest::Client,
}

impl Default for CurseForgeClient {
    fn default() -> Self {
        Self::new()
    }
}

impl CurseForgeClient {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(60))
                .connect_timeout(std::time::Duration::from_secs(15))
                .build()
                .unwrap_or_default(),
        }
    }

    /// 用户配置的 Key 为空时回退到内置 Key。
    pub fn effective_key(config_key: &str) -> &str {
        let key = config_key.trim();
        if key.is_empty() {
            BUILTIN_API_KEY
        } else {
            key
        }
    }

    async fn get(
        &self,
        api_key: &str,
        url: &str,
        query: &[(&str, String)],
    ) -> Result<Value, PlatformError> {
        let key = Self::effective_key(api_key);

        let response = self
            .client
            .get(url)
            .query(query)
            .header("x-api-key", key)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| PlatformError::HttpError(e.to_string()))?;

        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(PlatformError::NotFound);
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(PlatformError::RateLimited);
        }
        if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(PlatformError::ApiError(
                "CurseForge API Key 无效或未授权".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(PlatformError::HttpStatus(status.as_u16(), String::new()));
        }

        response
            .json()
            .await
            .map_err(|e| PlatformError::ParseError(e.to_string()))
    }

    /// CurseForge 用数字枚举表示加载器, 这里做一次映射。
    fn loader_type(loader: Option<&str>) -> Option<u32> {
        match loader?.to_lowercase().as_str() {
            "forge" => Some(1),
            "fabric" => Some(4),
            "quilt" => Some(5),
            "neoforge" => Some(6),
            _ => None,
        }
    }

    fn sort_field(sort_by: Option<&str>) -> Option<u32> {
        match sort_by?.to_lowercase().as_str() {
            "downloads" => Some(6),
            "updated" | "date_modified" => Some(3),
            "newest" | "date_created" => Some(11),
            "name" | "title" => Some(4),
            "popularity" | "relevance" => Some(2),
            _ => None,
        }
    }

    pub async fn search_mods(
        &self,
        api_key: &str,
        params: &SearchParams,
    ) -> Result<Vec<SearchResult>, PlatformError> {
        let class_id = class_id_for(params.project_type.as_deref());

        let mut query: Vec<(&str, String)> = vec![
            ("gameId", GAME_ID_MINECRAFT.to_string()),
            ("classId", class_id.to_string()),
            ("index", params.offset.to_string()),
            ("pageSize", params.limit.clamp(1, 50).to_string()),
        ];
        if !params.query.trim().is_empty() {
            query.push(("searchFilter", params.query.clone()));
        }
        if let Some(version) = &params.game_version {
            query.push(("gameVersion", version.clone()));
        }
        if let Some(loader_type) = Self::loader_type(params.loader.as_deref()) {
            query.push(("modLoaderType", loader_type.to_string()));
        }
        if let Some(category) = &params.category {
            query.push(("categoryId", category.clone()));
        }
        // CurseForge 搜索接口在不指定排序时返回的是一批低下载量的杂项,
        // 默认按热度 (popularity) 排序; 按名称排序时用升序更符合直觉。
        let sort_field = Self::sort_field(params.sort_by.as_deref()).unwrap_or(2);
        query.push(("sortField", sort_field.to_string()));
        query.push((
            "sortOrder",
            if sort_field == 4 { "asc" } else { "desc" }.to_string(),
        ));

        let data = self
            .get(
                api_key,
                &format!("{}/mods/search", CURSEFORGE_API_BASE),
                &query,
            )
            .await?;

        let items = data
            .get("data")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(items
            .iter()
            .map(|item| SearchResult {
                platform: ModPlatform::CurseForge,
                project_id: item
                    .get("id")
                    .and_then(|v| v.as_u64())
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
                slug: item
                    .get("slug")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                name: item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                summary: item
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                author: item
                    .get("authors")
                    .and_then(|v| v.as_array())
                    .and_then(|authors| authors.first())
                    .and_then(|author| author.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                downloads: item
                    .get("downloadCount")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
                logo_url: item
                    .get("logo")
                    .and_then(|logo| logo.get("thumbnailUrl"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                categories: item
                    .get("categories")
                    .and_then(|v| v.as_array())
                    .map(|categories| {
                        categories
                            .iter()
                            .filter_map(|c| c.get("name").and_then(|v| v.as_str()))
                            .map(|s| s.to_string())
                            .collect()
                    })
                    .unwrap_or_default(),
                updated_at: item
                    .get("dateModified")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                translated_name: None,
                translated_summary: None,
            })
            .collect())
    }

    pub async fn get_mod(
        &self,
        api_key: &str,
        project_id: &str,
    ) -> Result<ModDetail, PlatformError> {
        let data = self
            .get(
                api_key,
                &format!("{}/mods/{}", CURSEFORGE_API_BASE, project_id),
                &[],
            )
            .await?;
        let item = data.get("data").ok_or(PlatformError::NotFound)?;

        let links = item.get("links");
        Ok(ModDetail {
            platform: ModPlatform::CurseForge,
            project_id: item
                .get("id")
                .and_then(|v| v.as_u64())
                .map(|id| id.to_string())
                .unwrap_or_else(|| project_id.to_string()),
            slug: item
                .get("slug")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            name: item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            summary: item
                .get("summary")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            description: strip_html(
                item.get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or(""),
            ),
            author: item
                .get("authors")
                .and_then(|v| v.as_array())
                .and_then(|authors| authors.first())
                .and_then(|author| author.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            downloads: item
                .get("downloadCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            followers: None,
            logo_url: item
                .get("logo")
                .and_then(|logo| logo.get("thumbnailUrl"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            website_url: links
                .and_then(|l| l.get("websiteUrl"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            source_url: links
                .and_then(|l| l.get("sourceUrl"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            issues_url: links
                .and_then(|l| l.get("issuesUrl"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            categories: item
                .get("categories")
                .and_then(|v| v.as_array())
                .map(|categories| {
                    categories
                        .iter()
                        .filter_map(|c| c.get("name").and_then(|v| v.as_str()))
                        .map(|s| s.to_string())
                        .collect()
                })
                .unwrap_or_default(),
            created_at: item
                .get("dateCreated")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            updated_at: item
                .get("dateModified")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            license: None,
            modrinth_slug: None,
            curseforge_slug: None,
        })
    }

    pub async fn get_mod_versions(
        &self,
        api_key: &str,
        project_id: &str,
        game_version: Option<&str>,
        loader: Option<&str>,
    ) -> Result<Vec<ModVersion>, PlatformError> {
        let mut query: Vec<(&str, String)> = vec![
            ("index", "0".to_string()),
            ("pageSize", "50".to_string()),
        ];
        if let Some(version) = game_version {
            query.push(("gameVersion", version.to_string()));
        }
        if let Some(loader_type) = Self::loader_type(loader) {
            query.push(("modLoaderType", loader_type.to_string()));
        }

        let data = self
            .get(
                api_key,
                &format!("{}/mods/{}/files", CURSEFORGE_API_BASE, project_id),
                &query,
            )
            .await?;

        let files = data
            .get("data")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(files.iter().map(|file| self.file_to_version(project_id, file)).collect())
    }

    fn file_to_version(&self, project_id: &str, file: &Value) -> ModVersion {
        let file_id = file
            .get("id")
            .and_then(|v| v.as_u64())
            .map(|id| id.to_string())
            .unwrap_or_default();
        let display_name = file
            .get("displayName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let file_name = file
            .get("fileName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let game_versions: Vec<String> = file
            .get("gameVersions")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str())
                    .filter(|s| s.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false))
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default();
        let loaders: Vec<String> = file
            .get("gameVersions")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str())
                    .filter(|s| {
                        matches!(
                            s.to_ascii_lowercase().as_str(),
                            "forge" | "fabric" | "quilt" | "neoforge"
                        )
                    })
                    .map(|s| s.to_ascii_lowercase())
                    .collect()
            })
            .unwrap_or_default();
        let release_type = match file
            .get("releaseType")
            .and_then(|v| v.as_u64())
            .unwrap_or(1)
        {
            2 => "beta",
            3 => "alpha",
            _ => "release",
        };

        let dependencies = file
            .get("dependencies")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|dep| {
                        let mod_id = dep.get("modId").and_then(|v| v.as_u64())?;
                        let relation = dep
                            .get("relationType")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(3);
                        Some(ModDependency {
                            project_id: Some(mod_id.to_string()),
                            version_id: None,
                            dependency_type: match relation {
                                3 => "required",
                                2 => "optional",
                                6 => "embedded",
                                5 => "incompatible",
                                _ => "optional",
                            }
                            .to_string(),
                            file_name: None,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        ModVersion {
            platform: ModPlatform::CurseForge,
            project_id: project_id.to_string(),
            version_id: file_id.clone(),
            name: display_name.clone(),
            version_number: if display_name.is_empty() {
                file_name.clone()
            } else {
                display_name
            },
            changelog: None,
            game_versions,
            loaders,
            release_type: release_type.to_string(),
            downloads: file
                .get("downloadCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            date_published: file
                .get("fileDate")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            files: vec![ModFile {
                file_id,
                file_name,
                file_size: file.get("fileLength").and_then(|v| v.as_u64()).unwrap_or(0),
                download_url: file
                    .get("downloadUrl")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                sha1: file
                    .get("hashes")
                    .and_then(|h| h.as_array())
                    .and_then(|hashes| {
                        hashes.iter().find(|h| {
                            h.get("algo")
                                .and_then(|v| v.as_u64())
                                .map(|algo| algo == 1)
                                .unwrap_or(false)
                        })
                    })
                    .and_then(|h| h.get("value"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                sha512: None,
                is_primary: true,
            }],
            dependencies,
        }
    }

    /// 读取某个版本文件声明的依赖 (前端安装依赖时使用)。
    pub async fn get_version_dependencies(
        &self,
        api_key: &str,
        project_id: &str,
        version_id: &str,
        game_version: Option<&str>,
        loader: Option<&str>,
    ) -> Result<Vec<ModDependency>, PlatformError> {
        let versions = self
            .get_mod_versions(api_key, project_id, game_version, loader)
            .await?;
        Ok(versions
            .into_iter()
            .find(|v| v.version_id == version_id)
            .map(|v| v.dependencies)
            .unwrap_or_default())
    }

    /// 分类列表 (CurseForge 的分类是数字 ID, 与 Modrinth 的 slug 不同)。
    pub async fn get_categories(
        &self,
        api_key: &str,
        project_type: Option<&str>,
    ) -> Result<Vec<Value>, PlatformError> {
        let class_id = class_id_for(project_type);
        let data = self
            .get(
                api_key,
                &format!("{}/categories", CURSEFORGE_API_BASE),
                &[
                    ("gameId", GAME_ID_MINECRAFT.to_string()),
                    ("classId", class_id.to_string()),
                ],
            )
            .await?;
        Ok(data
            .get("data")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default())
    }
}

/// 去掉 CurseForge 描述里的 HTML 标签, 保留可读文本。
fn strip_html(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                output.push(' ');
            }
            _ if !in_tag => output.push(ch),
            _ => {}
        }
    }
    output
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .trim()
        .to_string()
}
