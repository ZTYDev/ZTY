//! 回声洞 (留言板)。
//!
//! 采用「本地 + GitHub Issues」双轨:
//! - 本地: 留言先写入 SQLite, 保证离线也能用
//! - GitHub: 读取 `ui.update_repo` 指定仓库的 Issues (公开仓库可匿名读取),
//!   配置 `ui.githubToken` 后发布留言会同步创建 Issue, 实现多人共享
//!
//! 匿名读取受 GitHub 60 次/小时限制, 因此列表结果只做轻量合并, 不做全量缓存。

use serde::Serialize;
use tauri::State;
use tracing::{info, warn};

use crate::commands::database::DatabaseAppState;

const MAX_CONTENT_LEN: usize = 500;
const MAX_AUTHOR_LEN: usize = 32;

#[derive(Debug, Serialize)]
pub struct EchoItem {
    /// 本地记录 id 或 GitHub issue id
    pub id: i64,
    pub author: String,
    pub content: String,
    pub created_at: String,
    pub likes: i64,
    /// "local" 或 "github"
    pub source: String,
    /// GitHub issue 的网页地址
    pub url: Option<String>,
    /// GitHub issue 编号 (点赞 / 跳转用)
    pub number: Option<u64>,
    /// 是否可删除 (GitHub 留言不能在启动器内删除)
    pub can_delete: bool,
}

fn validate(author: &str, content: &str) -> Result<(String, String), String> {
    let author = author.trim();
    let content = content.trim();
    if content.is_empty() {
        return Err("留言内容不能为空".to_string());
    }
    if content.chars().count() > MAX_CONTENT_LEN {
        return Err(format!("留言最多 {} 个字符", MAX_CONTENT_LEN));
    }
    let author = if author.is_empty() { "匿名" } else { author };
    if author.chars().count() > MAX_AUTHOR_LEN {
        return Err(format!("昵称最多 {} 个字符", MAX_AUTHOR_LEN));
    }
    Ok((author.to_string(), content.to_string()))
}

/// 读取回声洞使用的仓库与 Token。
fn echo_repo(config_state: &State<'_, crate::commands::config::AppState>) -> (String, String) {
    let config = config_state.config_manager.get_config();
    match config {
        Ok(config) => (
            config.ui.update_repo.trim().to_string(),
            config.ui.github_token.trim().to_string(),
        ),
        Err(_) => (String::new(), String::new()),
    }
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))
}

/// 拉取 GitHub Issues 作为共享留言。
async fn fetch_github_echoes(repo: &str, token: &str) -> Result<Vec<EchoItem>, String> {
    if repo.is_empty() || !repo.contains('/') {
        return Ok(Vec::new());
    }

    let client = http_client()?;
    let mut request = client
        .get(format!("https://api.github.com/repos/{}/issues", repo))
        .query(&[
            ("state", "open"),
            ("per_page", "50"),
            ("sort", "created"),
            ("direction", "desc"),
        ])
        .header("User-Agent", "ZTY-Launcher")
        .header("Accept", "application/vnd.github+json");
    if !token.is_empty() {
        request = request.header("Authorization", format!("Bearer {}", token));
    }

    let response = request
        .send()
        .await
        .map_err(|e| format!("请求 GitHub 失败: {}", e))?;
    if !response.status().is_success() {
        return Err(format!("GitHub 返回 HTTP {}", response.status()));
    }

    let data: Vec<serde_json::Value> = response
        .json()
        .await
        .map_err(|e| format!("解析 GitHub 留言失败: {}", e))?;

    let mut result = Vec::new();
    for issue in data {
        // Pull Request 也会出现在 issues 接口里, 直接跳过
        if issue.get("pull_request").is_some() {
            continue;
        }
        let number = issue.get("number").and_then(|v| v.as_u64());
        let body = issue
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        // 空正文时退回标题, 避免出现空白留言
        let content = if body.is_empty() {
            issue
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        } else {
            body
        };
        if content.is_empty() {
            continue;
        }

        result.push(EchoItem {
            id: issue.get("id").and_then(|v| v.as_i64()).unwrap_or(-1),
            author: issue
                .get("user")
                .and_then(|u| u.get("login"))
                .and_then(|v| v.as_str())
                .unwrap_or("GitHub 用户")
                .to_string(),
            content,
            created_at: issue
                .get("created_at")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            likes: issue
                .get("reactions")
                .and_then(|r| r.get("+1"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
            source: "github".to_string(),
            url: issue
                .get("html_url")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            number,
            can_delete: false,
        });
    }

    info!("从 GitHub 读取 {} 条回声洞留言", result.len());
    Ok(result)
}

#[tauri::command]
pub async fn list_echoes(
    state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<Vec<EchoItem>, String> {
    let db = state.database.clone();
    let mut items: Vec<EchoItem> = tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        let rows = manager.list_echoes().map_err(|e| e.to_string())?;
        Ok::<Vec<EchoItem>, String>(
            rows.iter()
                .map(|row| EchoItem {
                    id: row["id"].as_i64().unwrap_or(0),
                    author: row["author"].as_str().unwrap_or("匿名").to_string(),
                    content: row["content"].as_str().unwrap_or("").to_string(),
                    created_at: row["created_at"].as_str().unwrap_or("").to_string(),
                    likes: row["likes"].as_i64().unwrap_or(0),
                    source: "local".to_string(),
                    url: None,
                    number: None,
                    can_delete: true,
                })
                .collect(),
        )
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))??;

    // GitHub 不可达不影响本地留言展示
    let (repo, token) = echo_repo(&config_state);
    if !repo.is_empty() {
        match fetch_github_echoes(&repo, &token).await {
            Ok(remote) => items.extend(remote),
            Err(e) => warn!("读取 GitHub 回声洞失败: {}", e),
        }
    }

    items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(items)
}

/// 发布留言。本地始终保存; 配置了 Token 时同步到 GitHub Issues。
///
/// 返回 `{ local_id, github_posted, github_error }`, 前端据此提示用户。
#[tauri::command]
pub async fn add_echo(
    state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
    author: String,
    content: String,
) -> Result<serde_json::Value, String> {
    let (author, content) = validate(&author, &content)?;

    let db = state.database.clone();
    let author_for_db = author.clone();
    let content_for_db = content.clone();
    let local_id = tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager
            .add_echo(&author_for_db, &content_for_db)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))??;

    let (repo, token) = echo_repo(&config_state);
    let mut github_posted = false;
    let mut github_error: Option<String> = None;

    if repo.is_empty() {
        github_error = Some("未配置更新仓库，留言仅保存在本机".to_string());
    } else if token.is_empty() {
        github_error = Some("未配置 GitHub Token，留言仅保存在本机".to_string());
    } else {
        match post_github_echo(&repo, &token, &author, &content).await {
            Ok(()) => github_posted = true,
            Err(e) => github_error = Some(e),
        }
    }

    Ok(serde_json::json!({
        "local_id": local_id,
        "github_posted": github_posted,
        "github_error": github_error,
    }))
}

async fn post_github_echo(
    repo: &str,
    token: &str,
    author: &str,
    content: &str,
) -> Result<(), String> {
    let client = http_client()?;
    let response = client
        .post(format!("https://api.github.com/repos/{}/issues", repo))
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "ZTY-Launcher")
        .header("Accept", "application/vnd.github+json")
        .json(&serde_json::json!({
            "title": format!("回声洞 · {}", author),
            "body": content,
        }))
        .send()
        .await
        .map_err(|e| format!("发布到 GitHub 失败: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!(
            "发布到 GitHub 失败: HTTP {} {}",
            status,
            body.chars().take(200).collect::<String>()
        ));
    }

    info!("回声洞留言已发布到 {}", repo);
    Ok(())
}

/// 给 GitHub 留言点个赞 (GitHub reaction +1)。
#[tauri::command]
pub async fn like_github_echo(
    config_state: State<'_, crate::commands::config::AppState>,
    number: u64,
) -> Result<(), String> {
    let (repo, token) = echo_repo(&config_state);
    if repo.is_empty() {
        return Err("未配置更新仓库".to_string());
    }
    if token.is_empty() {
        return Err("未配置 GitHub Token，无法给共享留言点赞".to_string());
    }

    let client = http_client()?;
    let response = client
        .post(format!(
            "https://api.github.com/repos/{}/issues/{}/reactions",
            repo, number
        ))
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "ZTY-Launcher")
        .header("Accept", "application/vnd.github+json")
        .json(&serde_json::json!({ "content": "+1" }))
        .send()
        .await
        .map_err(|e| format!("点赞失败: {}", e))?;

    // 409 表示已经点过赞, 视为成功
    if response.status().is_success() || response.status().as_u16() == 409 {
        Ok(())
    } else {
        Err(format!("点赞失败: HTTP {}", response.status()))
    }
}

/// 删除本地留言。
#[tauri::command]
pub async fn delete_echo(state: State<'_, DatabaseAppState>, id: i64) -> Result<bool, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.delete_echo(id).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 本地留言点赞 / 取消点赞, 返回最新点赞数。
#[tauri::command]
pub async fn like_echo(
    state: State<'_, DatabaseAppState>,
    id: i64,
    liked: bool,
) -> Result<i64, String> {
    let db = state.database.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock();
        let manager = guard.as_ref().ok_or("数据库未初始化".to_string())?;
        manager.like_echo(id, liked).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 返回回声洞当前使用的仓库, 供前端展示与跳转。
#[tauri::command]
pub fn echo_repo_url(
    config_state: State<'_, crate::commands::config::AppState>,
) -> String {
    let (repo, _) = echo_repo(&config_state);
    if repo.is_empty() {
        String::new()
    } else {
        format!("https://github.com/{}", repo)
    }
}
