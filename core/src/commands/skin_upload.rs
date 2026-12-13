//! 皮肤上传 (正版账号 / 皮肤站账号)
//!
//! - 正版账号: 调用 Mojang 皮肤接口, 把本地 PNG 同步到账号
//! - 皮肤站账号: 调用 Blessing Skin 标准接口 (authlib-injector 兼容)
//!
//! 离线账号不走这里, 由前端绑定本地皮肤文件后由 authlib-injector 本地注入.

use std::sync::OnceLock;

use tauri::command;
use tracing::{info, warn};

use crate::auth::token_store;
use crate::managers::offline_skin;
use crate::managers::yggdrasil_store;

const MOJANG_SKIN_URL: &str = "https://api.minecraftservices.com/minecraft/profile/skins";

fn get_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .expect("创建皮肤上传 HTTP 客户端失败")
    })
}

/// multipart 中的一个字段
struct Part {
    name: String,
    filename: Option<String>,
    content_type: Option<String>,
    data: Vec<u8>,
}

impl Part {
    fn text(name: &str, value: &str) -> Self {
        Self {
            name: name.to_string(),
            filename: None,
            content_type: None,
            data: value.as_bytes().to_vec(),
        }
    }

    fn file(name: &str, filename: &str, content_type: &str, data: Vec<u8>) -> Self {
        Self {
            name: name.to_string(),
            filename: Some(filename.to_string()),
            content_type: Some(content_type.to_string()),
            data,
        }
    }
}

/// 手工拼装 multipart/form-data 请求体, 避免为 reqwest 追加 multipart 特性依赖
fn build_multipart(parts: &[Part], boundary: &str) -> Vec<u8> {
    let mut body: Vec<u8> = Vec::new();
    for part in parts {
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        match &part.filename {
            Some(filename) => {
                body.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\n",
                        part.name, filename
                    )
                    .as_bytes(),
                );
                let content_type = part
                    .content_type
                    .clone()
                    .unwrap_or_else(|| "application/octet-stream".to_string());
                body.extend_from_slice(format!("Content-Type: {}\r\n\r\n", content_type).as_bytes());
            }
            None => {
                body.extend_from_slice(
                    format!("Content-Disposition: form-data; name=\"{}\"\r\n\r\n", part.name)
                        .as_bytes(),
                );
            }
        }
        body.extend_from_slice(&part.data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());
    body
}

fn new_boundary() -> String {
    format!(
        "----ZtySkinBoundary{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    )
}

/// 校验皮肤 PNG: 签名 + 尺寸 (64x64 或 64x32)
fn validate_skin_png(data: &[u8]) -> Result<(), String> {
    if data.len() < 24 {
        return Err("皮肤文件不是有效的 PNG".to_string());
    }
    if &data[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("皮肤文件不是有效的 PNG".to_string());
    }
    let width = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
    let height = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
    if width != 64 || (height != 64 && height != 32) {
        return Err(format!(
            "皮肤尺寸必须是 64x64 或 64x32, 当前为 {}x{}",
            width, height
        ));
    }
    Ok(())
}

/// 读取皮肤库中的皮肤文件并校验
fn read_skin_file(file_name: &str) -> Result<Vec<u8>, String> {
    let path = offline_skin::skin_file_path(file_name)?;
    let data = std::fs::read(&path).map_err(|e| format!("读取皮肤文件失败: {e}"))?;
    validate_skin_png(&data)?;
    Ok(data)
}

/// 从 Mojang session server 解析出账号当前皮肤纹理地址
async fn resolve_skin_url_from_session_server(uuid: &str) -> Option<String> {
    use base64::Engine as _;

    let compact = uuid.replace('-', "");
    if compact.is_empty() {
        return None;
    }
    let url = format!(
        "https://sessionserver.mojang.com/session/minecraft/profile/{}",
        compact
    );
    let response = get_http_client().get(&url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let json: serde_json::Value = response.json().await.ok()?;
    let value = json
        .get("properties")?
        .as_array()?
        .first()?
        .get("value")?
        .as_str()?;
    let decoded = base64::engine::general_purpose::STANDARD.decode(value).ok()?;
    let textures: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    textures
        .get("textures")?
        .get("SKIN")?
        .get("url")?
        .as_str()
        .map(|value| value.to_string())
}

async fn download_skin_bytes(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("请求 {} 失败: {}", url, e))?;
    if !response.status().is_success() {
        return Err(format!("{} 返回 HTTP {}", url, response.status()));
    }
    Ok(response
        .bytes()
        .await
        .map_err(|e| format!("读取 {} 数据失败: {}", url, e))?
        .to_vec())
}

/// 获取玩家当前皮肤 (多源回退): session server -> 账号皮肤地址 -> Minotar CDN
///
/// 返回 64x64/64x32 PNG 的 data URL, 供 3D 预览直接使用.
#[command]
pub async fn fetch_player_skin_data_url(
    uuid: Option<String>,
    username: Option<String>,
    skin_url: Option<String>,
) -> Result<String, String> {
    use base64::Engine as _;

    let client = get_http_client();
    let mut candidates: Vec<String> = Vec::new();

    if let Some(id) = uuid.as_deref().filter(|value| !value.trim().is_empty()) {
        // session server 返回的是账号真实皮肤纹理 (最准确)
        if let Some(url) = resolve_skin_url_from_session_server(id).await {
            candidates.push(url);
        }
    }
    if let Some(url) = skin_url
        .as_deref()
        .filter(|value| value.starts_with("http://") || value.starts_with("https://"))
    {
        candidates.push(url.to_string());
    }
    if let Some(id) = uuid.as_deref().filter(|value| !value.trim().is_empty()) {
        candidates.push(format!("https://minotar.net/skin/{}", id));
    }
    if let Some(name) = username.as_deref().filter(|value| !value.trim().is_empty()) {
        candidates.push(format!("https://minotar.net/skin/{}", name));
    }

    if candidates.is_empty() {
        return Err("缺少 UUID 或用户名, 无法获取皮肤".to_string());
    }

    let mut last_error = String::new();
    for url in candidates {
        match download_skin_bytes(client, &url).await {
            Ok(bytes) => match validate_skin_png(&bytes) {
                Ok(()) => {
                    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
                    info!("[SkinFetch] 皮肤获取成功: {}", url);
                    return Ok(format!("data:image/png;base64,{}", encoded));
                }
                Err(e) => {
                    last_error = format!("{}: {}", url, e);
                }
            },
            Err(e) => {
                last_error = e;
            }
        }
    }

    Err(format!("获取玩家皮肤失败: {}", last_error))
}

/// 下载远程皮肤图片并转成 data URL (用于皮肤站/正版皮肤预览)
#[command]
pub async fn fetch_remote_skin_data_url(url: String) -> Result<String, String> {
    use base64::Engine as _;

    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("皮肤地址无效".to_string());
    }
    let response = get_http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("下载皮肤失败: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("下载皮肤失败: HTTP {}", response.status()));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("读取皮肤数据失败: {e}"))?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:image/png;base64,{}", encoded))
}

/// 把本地皮肤上传到正版账号 (Mojang 官方接口)
#[command]
pub async fn msa_upload_skin(
    uuid: String,
    file_name: String,
    slim: bool,
) -> Result<(), String> {
    info!("[SkinUpload] 正版账号上传皮肤: uuid={}", uuid);

    let accounts = token_store::load_all_accounts();
    let account = accounts
        .into_iter()
        .find(|a| a.uuid == uuid)
        .ok_or_else(|| "未找到该正版账号".to_string())?;

    if account.access_token.is_empty() {
        return Err("账号令牌缺失, 请重新登录正版账号".to_string());
    }

    let data = read_skin_file(&file_name)?;
    let boundary = new_boundary();
    let body = build_multipart(
        &[
            Part::text("variant", if slim { "slim" } else { "classic" }),
            Part::file("file", "skin.png", "image/png", data),
        ],
        &boundary,
    );

    let response = get_http_client()
        .post(MOJANG_SKIN_URL)
        .header("Authorization", format!("Bearer {}", account.access_token))
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await
        .map_err(|e| format!("请求 Mojang 皮肤接口失败: {e}"))?;

    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        warn!("[SkinUpload] Mojang 返回错误 {}: {}", status, text);
        return Err(format!("上传皮肤失败: HTTP {} {}", status, text));
    }

    info!("[SkinUpload] 正版皮肤上传成功");
    Ok(())
}

/// 把 server_url 归一化为皮肤站站点根地址
fn yggdrasil_origin(server_url: &str) -> String {
    let trimmed = server_url.trim().trim_end_matches('/');
    trimmed
        .trim_end_matches("/api/yggdrasil")
        .trim_end_matches('/')
        .to_string()
}

/// 把本地皮肤上传到皮肤站 (Blessing Skin 标准接口)
#[command]
pub async fn yggdrasil_upload_skin(
    server_url: String,
    uuid: String,
    file_name: String,
    slim: bool,
) -> Result<(), String> {
    info!("[SkinUpload] 皮肤站上传皮肤: {} @ {}", uuid, server_url);

    let accounts = yggdrasil_store::load_all_accounts();
    let account = accounts
        .into_iter()
        .find(|a| a.uuid == uuid && a.server_url == server_url)
        .ok_or_else(|| "未找到该皮肤站账号".to_string())?;

    if account.access_token.is_empty() {
        return Err("账号令牌缺失, 请重新登录皮肤站账号".to_string());
    }

    let origin = yggdrasil_origin(&server_url);
    if origin.is_empty() {
        return Err("皮肤站地址无效".to_string());
    }
    let url = format!("{}/api/user/player/{}/texture", origin, uuid);

    let data = read_skin_file(&file_name)?;
    let boundary = new_boundary();
    let body = build_multipart(
        &[
            Part::file("file", "skin.png", "image/png", data),
            Part::text("model", if slim { "slim" } else { "classic" }),
        ],
        &boundary,
    );

    let response = get_http_client()
        .post(&url)
        .header("Authorization", format!("Bearer {}", account.access_token))
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await
        .map_err(|e| format!("请求皮肤站接口失败: {e}"))?;

    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        warn!("[SkinUpload] 皮肤站返回错误 {}: {}", status, text);
        return Err(format!("上传皮肤失败: HTTP {} {}", status, text));
    }

    info!("[SkinUpload] 皮肤站皮肤上传成功");
    Ok(())
}