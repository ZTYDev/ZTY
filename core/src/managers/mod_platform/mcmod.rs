//! MC百科 (mcmod.cn) 模组数据源.
//!
//! MC百科没有公开的 JSON API, 因此这里按网页结构解析:
//! - 关键词搜索: `https://search.mcmod.cn/s?key=...&filter=1`
//! - 分类浏览:   `https://www.mcmod.cn/modlist.html?category=...`
//! - 详情页:     `https://www.mcmod.cn/class/<id>.html`
//!
//! MC百科本身不托管模组文件, 详情页的「相关链接」会给出 CurseForge / Modrinth
//! 项目地址; 下载时由上层命令解析这些 slug 并复用已有平台客户端.

use super::{
    ModDetail, ModPlatform, PlatformError, SearchParams, SearchResult,
};
use base64::Engine as _;
use futures_util::stream::{self, StreamExt};
use regex::Regex;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const SEARCH_URL: &str = "https://search.mcmod.cn/s";
const BASE_URL: &str = "https://www.mcmod.cn";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
const MAX_RETRIES: u32 = 4;

/// MC百科模组主分类 (id, 名称)
pub const CATEGORIES: &[(u32, &str)] = &[
    (1, "科技"),
    (2, "魔法"),
    (23, "实用"),
    (3, "冒险"),
    (4, "农业"),
    (5, "装饰"),
    (24, "辅助"),
    (21, "魔改"),
];

fn category_name(id: u32) -> Option<&'static str> {
    CATEGORIES
        .iter()
        .find(|(cid, _)| *cid == id)
        .map(|(_, name)| *name)
}

fn loader_api(loader: Option<&str>) -> Option<u32> {
    match loader?.to_lowercase().as_str() {
        "forge" => Some(1),
        "fabric" => Some(2),
        "neoforge" => Some(13),
        _ => None,
    }
}

pub struct McmodClient {
    client: reqwest::Client,
    /// 详情页缓存: 打开详情后紧接着请求版本列表时会重复访问百科页, 缓存 10 分钟
    detail_cache: Mutex<HashMap<String, (Instant, String)>>,
    /// 搜索结果封面缓存 (搜索结果本身不含图片, 需要按项目 ID 补取)
    cover_cache: Mutex<HashMap<String, (Instant, Option<String>)>>,
}

impl Default for McmodClient {
    fn default() -> Self {
        Self::new()
    }
}

impl McmodClient {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(USER_AGENT)
            .build()
            .expect("Failed to build MC百科 client");
        McmodClient {
            client,
            detail_cache: Mutex::new(HashMap::new()),
            cover_cache: Mutex::new(HashMap::new()),
        }
    }

    /// 分类列表 (供前端筛选下拉框使用)
    pub fn categories() -> Vec<serde_json::Value> {
        CATEGORIES
            .iter()
            .map(|(id, name)| {
                serde_json::json!({
                    "id": id.to_string(),
                    "name": name,
                    "slug": id.to_string(),
                    "icon_url": null,
                })
            })
            .collect()
    }

    async fn get_html(&self, url: &str) -> Result<String, PlatformError> {
        let mut last_error: Option<PlatformError> = None;
        for attempt in 0..=MAX_RETRIES {
            if attempt > 0 {
                let delay = 600u64 * (1 << (attempt - 1));
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }

            let response = match self
                .client
                .get(url)
                .header("Referer", "https://www.mcmod.cn/")
                .header(
                    "Accept",
                    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
                )
                .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
                .send()
                .await
            {
                Ok(response) => response,
                Err(e) => {
                    // 网络/TLS 抖动时重试
                    last_error = Some(PlatformError::HttpError(e.to_string()));
                    if attempt < MAX_RETRIES {
                        continue;
                    }
                    return Err(PlatformError::HttpError(e.to_string()));
                }
            };

            let status = response.status();
            if status == reqwest::StatusCode::NOT_FOUND {
                return Err(PlatformError::NotFound);
            }
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                last_error = Some(PlatformError::RateLimited);
                continue;
            }
            if !status.is_success() {
                return Err(PlatformError::HttpStatus(
                    status.as_u16(),
                    status.canonical_reason().unwrap_or("Unknown").to_string(),
                ));
            }

            let html = match response.text().await {
                Ok(html) => html,
                Err(e) => {
                    last_error = Some(PlatformError::HttpError(e.to_string()));
                    if attempt < MAX_RETRIES {
                        continue;
                    }
                    return Err(PlatformError::HttpError(e.to_string()));
                }
            };

            // MC百科的搜索频率限制页面 (约 20KB, 含「搜索太频繁」)
            if html.len() < 45_000 && html.contains("搜索太频繁") {
                last_error = Some(PlatformError::RateLimited);
                continue;
            }
            // 触发人机验证时直接提示用户稍后再试
            if html.contains("cc_captcha") && html.len() < 60_000 {
                return Err(PlatformError::ApiError(
                    "MC百科暂时要求人机验证, 请稍后再试或先在浏览器打开 mcmod.cn".to_string(),
                ));
            }

            return Ok(html);
        }

        Err(last_error.unwrap_or(PlatformError::RateLimited))
    }

    pub async fn search_mods(
        &self,
        params: &SearchParams,
    ) -> Result<Vec<SearchResult>, PlatformError> {
        let query = params.query.trim();
        let limit = params.limit.max(1);
        let offset = params.offset;
        // 每页固定 30 条 (MC百科搜索结果约 30 条/页)
        let page = offset / limit + 1;

        let url = if !query.is_empty() {
            format!(
                "{SEARCH_URL}?key={}&filter=1&page={}",
                urlencoding::encode(query),
                page
            )
        } else {
            let mut url = format!("{BASE_URL}/modlist.html?page={}", page);
            if let Some(category) = params.category.as_deref().filter(|c| !c.trim().is_empty()) {
                url.push_str(&format!("&category={}", urlencoding::encode(category)));
            }
            if let Some(game_version) = params.game_version.as_deref().filter(|v| !v.is_empty()) {
                url.push_str(&format!("&mcver={}", urlencoding::encode(game_version)));
            }
            if let Some(api) = loader_api(params.loader.as_deref()) {
                url.push_str(&format!("&api={}", api));
            }
            url
        };

        tracing::info!("[MC百科] 搜索: {}", url);
        let html = self.get_html(&url).await?;

        let mut results = if query.is_empty() {
            parse_modlist(&html, params.category.as_deref())
        } else {
            parse_search(&html)
        };

        // 关键词搜索不支持服务端分类过滤, 在当前页结果上按主分类筛选
        if !query.is_empty() {
            if let Some(category) = params
                .category
                .as_deref()
                .and_then(|id| id.parse::<u32>().ok())
                .and_then(category_name)
            {
                results.retain(|item| item.categories.iter().any(|c| c == category));
            }
        }

        results.truncate(limit as usize);
        if !query.is_empty() {
            self.enrich_covers(&mut results).await;
        }
        Ok(results)
    }

    /// 搜索结果补取封面: MC百科搜索结果本身不含图片, 需要访问详情页解析封面.
    /// 并发限制为 5, 并缓存 30 分钟, 避免重复搜索时反复请求.
    async fn enrich_covers(&self, results: &mut [SearchResult]) {
        let mut pending: Vec<String> = Vec::new();
        {
            let cache = match self.cover_cache.lock() {
                Ok(cache) => cache,
                Err(_) => return,
            };
            for item in results.iter_mut() {
                if item.logo_url.is_some() {
                    continue;
                }
                if let Some((cached_at, cover)) = cache.get(&item.project_id) {
                    if cached_at.elapsed() < Duration::from_secs(1_800) {
                        item.logo_url = cover.clone();
                        continue;
                    }
                }
                pending.push(item.project_id.clone());
            }
        }
        pending.sort();
        pending.dedup();
        if pending.is_empty() {
            return;
        }

        let fetched: Vec<(String, Option<String>)> = stream::iter(pending)
            .map(|id| async move {
                let cover = self.fetch_cover(&id).await;
                (id, cover)
            })
            .buffer_unordered(5)
            .collect()
            .await;

        if let Ok(mut cache) = self.cover_cache.lock() {
            for (id, cover) in &fetched {
                cache.insert(id.clone(), (Instant::now(), cover.clone()));
            }
        }

        let covers: HashMap<&str, &Option<String>> = fetched
            .iter()
            .map(|(id, cover)| (id.as_str(), cover))
            .collect();
        for item in results.iter_mut() {
            if item.logo_url.is_none() {
                item.logo_url = covers
                    .get(item.project_id.as_str())
                    .and_then(|cover| (*cover).clone());
            }
        }
    }

    /// 只抓取单个详情页的封面图片地址 (不做重试, 失败返回 None)
    async fn fetch_cover(&self, project_id: &str) -> Option<String> {
        let id = project_id.trim();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let url = format!("{BASE_URL}/class/{id}.html");
        let response = self
            .client
            .get(&url)
            .header("Referer", "https://www.mcmod.cn/")
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let html = response.text().await.ok()?;
        capture(re_cover(), &html).map(|src| normalize_url(&src))
    }

    pub async fn get_mod(&self, project_id: &str) -> Result<ModDetail, PlatformError> {
        let id = project_id.trim();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            return Err(PlatformError::NotFound);
        }
        let url = format!("{BASE_URL}/class/{id}.html");

        if let Ok(cache) = self.detail_cache.lock() {
            if let Some((cached_at, html)) = cache.get(id) {
                if cached_at.elapsed() < Duration::from_secs(600) {
                    return Ok(parse_detail(id, &url, html));
                }
            }
        }

        let html = self.get_html(&url).await?;
        if let Ok(mut cache) = self.detail_cache.lock() {
            cache.insert(id.to_string(), (Instant::now(), html.clone()));
        }
        Ok(parse_detail(id, &url, &html))
    }
}

// ===================== HTML 解析辅助 =====================

fn regex_cached<'a>(cell: &'a OnceLock<Regex>, pattern: &str) -> &'a Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("invalid mcmod regex"))
}

fn re_class_id() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"/class/(\d+)\.html"#)
}

fn re_head_title() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"(?s)class="head".*?<a[^>]*href="[^"]*/class/\d+\.html"[^>]*>(.*?)</a>"#)
}

fn re_body() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"(?s)<div class="body">(.*?)</div>"#)
}

fn re_snapshot() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"快照时间：</span><span class="value">([^<]+)</span>"#)
}

fn re_category_icon() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"class="c_(\d+)""#)
}

fn re_sub_category() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"class="normal"[^>]*>([^<]+)</a>"#)
}

fn re_h3() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r"(?s)<h3>(.*?)</h3>")
}

fn re_h4() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r"(?s)<h4>(.*?)</h4>")
}

fn re_cover() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"(?s)class="class-cover-image".*?<img[^>]+src="([^"]+)""#)
}

fn re_mold_link() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"(?s)id="MoldLink"[^>]*>([^<]+)</a>"#)
}

fn re_tag_link() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"(?s)模组标签:.*?<ul>(.*?)</ul>"#)
}

fn re_tag_name() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"(?s)</i>\s*([^<]+)</a>"#)
}

fn re_loader_li() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"(?s)运作方式:(.*?)</li>"#)
}

fn re_anchor_text() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#">([^<>]+)</a>"#)
}

fn re_license() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"(?s)class="class-source source-\d+"[^>]*>([^<]+)</div>"#)
}

fn re_download_count() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"共\s*([\d,]+)\s*次下载"#)
}

fn re_created() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"data-original-title="([^"]+)"[^>]*>收录时间:"#)
}

fn re_updated() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"data-original-title="([^"]+)"[^>]*>最后编辑:"#)
}

fn re_href() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r#"href="([^"]+)""#)
}

fn re_script() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r"(?is)<script.*?</script>")
}

fn re_style() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r"(?is)<style.*?</style>")
}

fn re_html_tag() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r"(?s)<[^>]+>")
}

/// 块级标签先替换成空格, 保留段落之间的间隔
fn re_block_tag() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(
        &RE,
        r"(?i)</?(?:p|div|li|ul|ol|tr|td|th|table|h[1-6]|br)\s*/?>",
    )
}

fn re_wiki_tag() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(
        &RE,
        r"(?i)\[(?:/?)(?:h[1-6]|b|i|u|s|color|size|url|img|mark|ban|spoiler|align|quote|code|table|tr|td|th|list|\*)(?:[=:][^\]]*)?\]",
    )
}

fn re_whitespace() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex_cached(&RE, r"\s+")
}

fn capture(re: &Regex, input: &str) -> Option<String> {
    re.captures(input)
        .and_then(|caps| caps.get(1))
        .map(|m| m.as_str().trim().to_string())
}

fn decode_entities(input: &str) -> String {
    input
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

/// 把 HTML 片段转成可读纯文本 (去掉脚本/样式/标签/百科 Wiki 标记)
fn html_to_text(input: &str) -> String {
    let without_script = re_script().replace_all(input, " ");
    let without_style = re_style().replace_all(&without_script, " ");
    let with_block_breaks = re_block_tag().replace_all(&without_style, " ");
    // 行内标签直接去掉, 避免 "JEI<em>物品</em>" 变成 "JEI 物品"
    let without_tags = re_html_tag().replace_all(&with_block_breaks, "");
    let without_wiki = re_wiki_tag().replace_all(&without_tags, " ");
    let decoded = decode_entities(&without_wiki);
    re_whitespace().replace_all(decoded.trim(), " ").to_string()
}

fn truncate_chars(input: &str, max: usize) -> String {
    if input.chars().count() <= max {
        return input.to_string();
    }
    let mut out: String = input.chars().take(max).collect();
    out.push('…');
    out
}

fn normalize_url(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(rest) = trimmed.strip_prefix("//") {
        format!("https://{}", rest)
    } else if trimmed.starts_with('/') {
        format!("{}{}", BASE_URL, trimmed)
    } else {
        trimmed.to_string()
    }
}

fn parse_category_icons(block: &str) -> Vec<String> {
    let mut categories = Vec::new();
    for caps in re_category_icon().captures_iter(block) {
        if let Ok(id) = caps[1].parse::<u32>() {
            if let Some(name) = category_name(id) {
                if !categories.iter().any(|c| c == name) {
                    categories.push(name.to_string());
                }
            }
        }
    }
    categories
}

fn parse_search(html: &str) -> Vec<SearchResult> {
    let mut results = Vec::new();
    for block in html.split(r#"<div class="result-item">"#).skip(1) {
        let Some(project_id) = capture(re_class_id(), block) else {
            continue;
        };
        let title = capture(re_head_title(), block)
            .map(|raw| html_to_text(&raw))
            .unwrap_or_default();
        let summary = capture(re_body(), block)
            .map(|raw| html_to_text(&raw))
            .unwrap_or_default();
        let categories = parse_category_icons(block);
        let updated_at = capture(re_snapshot(), block).unwrap_or_default();

        results.push(SearchResult {
            platform: ModPlatform::Mcmod,
            project_id: project_id.clone(),
            slug: project_id,
            name: if title.is_empty() {
                "未命名模组".to_string()
            } else {
                title
            },
            summary: truncate_chars(&summary, 220),
            author: String::new(),
            downloads: 0,
            logo_url: None,
            categories,
            updated_at,
            translated_name: None,
            translated_summary: None,
        });
    }
    results
}

fn parse_modlist(html: &str, category: Option<&str>) -> Vec<SearchResult> {
    let category_label = category
        .and_then(|id| id.trim().parse::<u32>().ok())
        .and_then(category_name)
        .map(|s| s.to_string());
    let re_name = Regex::new(r#"(?s)<p class="name">.*?>([^<]+)</a>"#).ok();
    let re_ename = Regex::new(r#"(?s)<p class="ename">.*?>([^<]+)</a>"#).ok();
    let re_intro =
        Regex::new(r#"(?s)class="intro-content"><span>(.*?)</span></a>"#).ok();
    let re_cover_in_block = Regex::new(r#"(?s)class="cover".*?<img[^>]+src="([^"]+)""#).ok();

    let mut results = Vec::new();
    for block in html.split(r#"<div class="modlist-block">"#).skip(1) {
        let Some(project_id) = capture(re_class_id(), block) else {
            continue;
        };
        let name = re_name
            .as_ref()
            .and_then(|re| capture(re, block))
            .map(|s| decode_entities(&s))
            .unwrap_or_default();
        let ename = re_ename
            .as_ref()
            .and_then(|re| capture(re, block))
            .map(|s| decode_entities(&s))
            .unwrap_or_default();
        let intro = re_intro
            .as_ref()
            .and_then(|re| capture(re, block))
            .map(|s| html_to_text(&s))
            .unwrap_or_default();
        let logo_url = re_cover_in_block
            .as_ref()
            .and_then(|re| capture(re, block))
            .map(|s| normalize_url(&s));

        let display_name = match (name.is_empty(), ename.is_empty()) {
            (false, false) => format!("{} ({})", name, ename),
            (false, true) => name,
            (true, false) => ename,
            (true, true) => "未命名模组".to_string(),
        };

        results.push(SearchResult {
            platform: ModPlatform::Mcmod,
            project_id: project_id.clone(),
            slug: project_id,
            name: display_name,
            summary: truncate_chars(&intro, 220),
            author: String::new(),
            downloads: 0,
            logo_url,
            categories: category_label.iter().cloned().collect(),
            updated_at: String::new(),
            translated_name: None,
            translated_summary: None,
        });
    }
    results
}

fn extract_related_links(html: &str) -> (Option<String>, Option<String>, Option<String>) {
    let Some(start) = html.find("common-link-frame") else {
        return (None, None, None);
    };
    let slice = &html[start..html.len().min(start + 12_000)];

    let mut curseforge = None;
    let mut modrinth = None;
    let mut github = None;

    for caps in re_href().captures_iter(slice) {
        let raw = decode_entities(&caps[1]);
        let Some(url) = decode_mcmod_target(&raw) else {
            continue;
        };
        let lower = url.to_lowercase();
        if modrinth.is_none() {
            if let Some(pos) = lower.find("modrinth.com/mod/") {
                let slug = url[pos + "modrinth.com/mod/".len()..]
                    .split(['/', '?', '#'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if !slug.is_empty() {
                    modrinth = Some(slug.to_string());
                }
            }
        }
        if curseforge.is_none() {
            if let Some(pos) = lower.find("curseforge.com/minecraft/mc-mods/") {
                let slug = url[pos + "curseforge.com/minecraft/mc-mods/".len()..]
                    .split(['/', '?', '#'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if !slug.is_empty() {
                    curseforge = Some(slug.to_string());
                }
            }
        }
        if github.is_none() && lower.contains("github.com/") {
            github = Some(url.clone());
        }
    }

    (curseforge, modrinth, github)
}

fn decode_mcmod_target(href: &str) -> Option<String> {
    let raw = href.trim();
    if raw.is_empty() || raw.starts_with("javascript:") || raw == "#" {
        return None;
    }
    if let Some(pos) = raw.find("/target/") {
        let token = raw[pos + "/target/".len()..]
            .split(['?', '#', '&'])
            .next()
            .unwrap_or("")
            .trim();
        if !token.is_empty() {
            for engine in [
                base64::engine::general_purpose::STANDARD,
                base64::engine::general_purpose::STANDARD_NO_PAD,
                base64::engine::general_purpose::URL_SAFE_NO_PAD,
            ] {
                if let Ok(bytes) = engine.decode(token) {
                    if let Ok(text) = String::from_utf8(bytes) {
                        return Some(text);
                    }
                }
            }
        }
        return None;
    }
    if raw.starts_with("//") {
        return Some(format!("https://{}", raw.trim_start_matches("//")));
    }
    if raw.starts_with("http://") || raw.starts_with("https://") {
        return Some(raw.to_string());
    }
    None
}

fn extract_main_content(html: &str) -> String {
    let Some(start) = html.find(r#"<li data-id="1" class="text-area common-text font14""#) else {
        return String::new();
    };
    let tail = &html[start..];
    // 取到下一块内容标签为止, 避免把后面的帖子/评论也算进介绍
    let end = tail
        .find(r#"<li data-id="2""#)
        .or_else(|| tail.find(r#"<li data-id="3""#))
        .unwrap_or(tail.len().min(80_000));
    let block = &tail[..end];
    html_to_text(block)
}

fn parse_detail(project_id: &str, url: &str, html: &str) -> ModDetail {
    let title_block = html
        .find(r#"class="class-title""#)
        .map(|idx| &html[idx..html.len().min(idx + 1_500)])
        .unwrap_or("");

    let name = capture(re_h3(), title_block).map(|s| html_to_text(&s)).unwrap_or_default();
    let english_name = capture(re_h4(), title_block)
        .map(|s| html_to_text(&s))
        .unwrap_or_default();
    let display_name = match (name.is_empty(), english_name.is_empty()) {
        (false, false) => format!("{} ({})", name, english_name),
        (false, true) => name,
        (true, false) => english_name,
        (true, true) => format!("MC百科模组 {}", project_id),
    };

    let logo_url = capture(re_cover(), html).map(|s| normalize_url(&s));

    let mut categories: Vec<String> = Vec::new();
    if let Some(main_category) = capture(re_mold_link(), html) {
        categories.push(decode_entities(&main_category));
    }
    if let Some(cat_block) = html.find(r#"class="common-class-category""#) {
        let slice = &html[cat_block..html.len().min(cat_block + 3_000)];
        for caps in re_sub_category().captures_iter(slice) {
            let label = html_to_text(&caps[1]);
            if !label.is_empty() && !categories.iter().any(|c| c == &label) {
                categories.push(label);
            }
        }
    }
    if let Some(tag_block) = capture(re_tag_link(), html) {
        for caps in re_tag_name().captures_iter(&tag_block) {
            let label = html_to_text(&caps[1]);
            if !label.is_empty() && !categories.iter().any(|c| c == &label) {
                categories.push(label);
            }
        }
    }

    // 运作方式: Forge / Fabric / NeoForge ...
    let mut loaders: Vec<String> = Vec::new();
    if let Some(loader_block) = capture(re_loader_li(), html) {
        for caps in re_anchor_text().captures_iter(&loader_block) {
            let label = html_to_text(&caps[1]);
            if !label.is_empty() {
                loaders.push(label);
            }
        }
    }
    for loader in &loaders {
        if !categories.iter().any(|c| c.eq_ignore_ascii_case(loader)) {
            categories.push(loader.clone());
        }
    }

    let description = truncate_chars(&extract_main_content(html), 4_000);
    let summary = truncate_chars(&description, 220);

    let (curseforge_slug, modrinth_slug, github) = extract_related_links(html);

    let license = capture(re_license(), html).map(|s| html_to_text(&s));
    let downloads = capture(re_download_count(), html)
        .map(|raw| raw.replace(',', ""))
        .and_then(|raw| raw.parse::<u64>().ok())
        .unwrap_or(0);
    let created_at = capture(re_created(), html).unwrap_or_default();
    let updated_at = capture(re_updated(), html).unwrap_or_default();

    ModDetail {
        platform: ModPlatform::Mcmod,
        project_id: project_id.to_string(),
        slug: project_id.to_string(),
        name: display_name,
        summary,
        description,
        author: String::new(),
        downloads,
        followers: None,
        logo_url,
        website_url: Some(url.to_string()),
        source_url: github.clone(),
        issues_url: github,
        categories,
        created_at,
        updated_at,
        license,
        modrinth_slug,
        curseforge_slug,
    }
}
