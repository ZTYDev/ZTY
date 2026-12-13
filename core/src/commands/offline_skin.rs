//! 离线账号本地皮肤管理 Tauri 命令
//!
//! 提供本地 PNG 导入、正版皮肤抓取等功能.
//! 仅单机生效, 不依赖皮肤站.
//!
//! ⚠ 注意: 此皮肤仅本地生效, 在多人游戏服务器上不会显示.

use std::sync::OnceLock;
use tauri::command;
use tracing::info;

use crate::managers::offline_skin;
use crate::managers::offline_skin::OfflineSkinInfo;

/// 共享 HTTP 客户端 (30s 超时)
fn get_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("创建离线皮肤 HTTP 客户端失败")
    })
}

/// 获取所有离线皮肤绑定信息
#[command]
pub async fn offline_skin_get_all() -> Result<Vec<OfflineSkinInfo>, String> {
    info!("[OfflineSkinCmd] 获取所有离线皮肤绑定");
    Ok(offline_skin::get_offline_skins())
}

/// 获取指定离线 UUID 的皮肤绑定
#[command]
pub async fn offline_skin_get_for_uuid(uuid: String) -> Result<Option<OfflineSkinInfo>, String> {
    info!("[OfflineSkinCmd] 获取 UUID={} 的离线皮肤", uuid);
    Ok(offline_skin::get_skin_for_uuid(&uuid))
}

/// 导入本地 PNG 皮肤文件
#[command]
pub async fn offline_skin_import_png(source_path: String) -> Result<(String, String), String> {
    info!("[OfflineSkinCmd] 导入本地皮肤: {}", source_path);
    let path = std::path::PathBuf::from(&source_path);
    offline_skin::import_skin_png(&path)
}

/// 导入本地 PNG 并直接绑定到离线 UUID
#[command]
pub async fn offline_skin_import_and_assign(
    uuid: String,
    source_path: String,
    display_name: String,
) -> Result<OfflineSkinInfo, String> {
    info!("[OfflineSkinCmd] 导入并绑定皮肤: {} @ {}", source_path, uuid);
    let path = std::path::PathBuf::from(&source_path);
    let (file_name, _) = offline_skin::import_skin_png(&path)?;
    let is_slim = file_name.contains("slim");
    offline_skin::assign_skin_to_uuid(
        &uuid,
        &file_name,
        &display_name,
        is_slim,
        "import",
        Some(display_name.clone()),
    )
}

/// 从 Mojang 官方 API 抓取正版玩家皮肤
#[command]
pub async fn offline_skin_fetch_official(username: String) -> Result<(String, String, bool), String> {
    info!("[OfflineSkinCmd] 抓取正版玩家皮肤: {}", username);
    let http_client = get_http_client();
    offline_skin::fetch_official_skin(http_client, &username).await
}

/// 将已存在的皮肤文件绑定到离线 UUID
#[command]
pub async fn offline_skin_assign(
    uuid: String,
    file_name: String,
    display_name: String,
    is_slim: bool,
    source: String,
) -> Result<OfflineSkinInfo, String> {
    info!("[OfflineSkinCmd] 绑定皮肤: {} -> {}", file_name, uuid);
    offline_skin::assign_skin_to_uuid(
        &uuid,
        &file_name,
        &display_name,
        is_slim,
        &source,
        None,
    )
}

/// 获取皮肤文件的 Base64 数据 URL
#[command]
pub async fn offline_skin_get_thumbnail(file_name: String) -> Result<String, String> {
    offline_skin::get_skin_thumbnail_base64(&file_name)
}

/// 移除离线 UUID 的皮肤绑定
#[command]
pub async fn offline_skin_remove(uuid: String) -> Result<(), String> {
    info!("[OfflineSkinCmd] 移除 UUID={} 的皮肤绑定", uuid);
    offline_skin::remove_skin_assignment(&uuid)
}
