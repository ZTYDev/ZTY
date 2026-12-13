pub mod curseforge;
pub mod mcmod;
pub mod modrinth;
pub mod translate;

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModPlatform {
    Modrinth,
    CurseForge,
    Mcmod,
}

impl fmt::Display for ModPlatform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModPlatform::Modrinth => write!(f, "Modrinth"),
            ModPlatform::CurseForge => write!(f, "CurseForge"),
            ModPlatform::Mcmod => write!(f, "MC百科"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub platform: ModPlatform,
    pub project_id: String,
    pub slug: String,
    pub name: String,
    pub summary: String,
    pub author: String,
    pub downloads: u64,
    pub logo_url: Option<String>,
    pub categories: Vec<String>,
    pub updated_at: String,
    /// 翻译后的名称 (中文搜索时自动翻译)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translated_name: Option<String>,
    /// 翻译后的摘要 (中文搜索时自动翻译)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translated_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModDetail {
    pub platform: ModPlatform,
    pub project_id: String,
    pub slug: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    pub followers: Option<u64>,
    pub logo_url: Option<String>,
    pub website_url: Option<String>,
    pub source_url: Option<String>,
    pub issues_url: Option<String>,
    pub categories: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    pub license: Option<String>,
    /// MC百科详情页解析出的 Modrinth slug (用于跳转到可下载平台)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modrinth_slug: Option<String>,
    /// MC百科详情页解析出的 CurseForge slug (用于跳转到可下载平台)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curseforge_slug: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModVersion {
    pub platform: ModPlatform,
    pub project_id: String,
    pub version_id: String,
    pub name: String,
    pub version_number: String,
    pub changelog: Option<String>,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub release_type: String,
    pub downloads: u64,
    pub date_published: String,
    pub files: Vec<ModFile>,
    pub dependencies: Vec<ModDependency>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModFile {
    pub file_id: String,
    pub file_name: String,
    pub file_size: u64,
    pub download_url: String,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModDependency {
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub dependency_type: String,
    pub file_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchParams {
    pub query: String,
    pub game_version: Option<String>,
    pub loader: Option<String>,
    pub category: Option<String>,
    pub sort_by: Option<String>,
    pub limit: u32,
    pub offset: u32,
    /// P1-10: 项目类型, 默认 "mod", 资源包搜索时传 "resourcepack"
    pub project_type: Option<String>,
}

impl Default for SearchParams {
    fn default() -> Self {
        SearchParams {
            query: String::new(),
            game_version: None,
            loader: None,
            category: None,
            sort_by: None,
            limit: 20,
            offset: 0,
            project_type: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("HTTP request failed: {0}")]
    HttpError(String),
    #[error("HTTP {0}: {1}")]
    HttpStatus(u16, String),
    #[error("API error: {0}")]
    ApiError(String),
    #[error("Parse error: {0}")]
    ParseError(String),
    #[error("Not found")]
    NotFound,
    #[error("Rate limited")]
    RateLimited,
}

impl From<reqwest::Error> for PlatformError {
    fn from(e: reqwest::Error) -> Self {
        PlatformError::HttpError(e.to_string())
    }
}

impl From<serde_json::Error> for PlatformError {
    fn from(e: serde_json::Error) -> Self {
        PlatformError::ParseError(e.to_string())
    }
}
