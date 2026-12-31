//! 离线账号本地皮肤管理
//!
//! 仅单机生效, 不依赖皮肤站. 支持:
//! - 本地 PNG 图片导入, 绑定当前离线 UUID, 仅单机自己可见
//! - 输入任意正版游戏 ID, 后台抓取官方皮肤缓存至本地单机使用
//!
//! ⚠ 注意: 此皮肤仅本地生效, 在多人游戏服务器上不会显示.
//!
//! 存储路径: <app_base_dir>/offline_skins/
//! 皮肤映射文件: <app_base_dir>/offline_skins/skin_map.json

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tracing::{info, warn, error};

use crate::utils::{get_app_base_dir, atomic_write};

/// 离线皮肤存储子目录名
const OFFLINE_SKIN_DIR: &str = "offline_skins";

/// 皮肤映射文件名 (uuid -> 皮肤信息)
const SKIN_MAP_FILE: &str = "skin_map.json";

/// 离线皮肤信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineSkinInfo {
    /// 皮肤 UUID (绑定的离线账号 UUID)
    pub uuid: String,
    /// 皮肤文件名 (如 "custom_xxx.png" 或 "mojang_xxx.png")
    pub file_name: String,
    /// 皮肤显示名称
    pub display_name: String,
    /// 是否为 slim 模型 (Alex 模型)
    pub is_slim: bool,
    /// 皮肤来源: "import" / "mojang_fetch"
    pub source: String,
    /// 导入/抓取时的原始来源描述
    pub source_description: Option<String>,
}

/// 皮肤映射存储结构
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct SkinMapStore {
    #[serde(default)]
    pub skins: Vec<OfflineSkinInfo>,
}

fn get_offline_skin_dir() -> PathBuf {
    let dir = get_app_base_dir().join(OFFLINE_SKIN_DIR);
    fs::create_dir_all(&dir).ok();
    dir
}

fn get_skin_map_path() -> PathBuf {
    get_offline_skin_dir().join(SKIN_MAP_FILE)
}

fn load_skin_map() -> SkinMapStore {
    let path = get_skin_map_path();
    if !path.exists() {
        return SkinMapStore::default();
    }
    match fs::read_to_string(&path) {
        Ok(content) => {
            serde_json::from_str(&content).unwrap_or_default()
        }
        Err(e) => {
            warn!("[OfflineSkin] 读取皮肤映射文件失败: {}", e);
            SkinMapStore::default()
        }
    }
}

fn save_skin_map(store: &SkinMapStore) -> Result<(), String> {
    let path = get_skin_map_path();
    let content = serde_json::to_string_pretty(store)
        .map_err(|e| format!("序列化皮肤映射失败: {}", e))?;
    atomic_write(&path, content.as_bytes())
        .map_err(|e| format!("写入皮肤映射文件失败: {}", e))?;
    info!("[OfflineSkin] 已保存 {} 条皮肤映射", store.skins.len());
    Ok(())
}

/// 获取离线账号已绑定的皮肤列表
pub fn get_offline_skins() -> Vec<OfflineSkinInfo> {
    load_skin_map().skins
}

/// 获取某个离线 UUID 当前绑定的皮肤
pub fn get_skin_for_uuid(uuid: &str) -> Option<OfflineSkinInfo> {
    let store = load_skin_map();
    store.skins.into_iter().find(|s| s.uuid == uuid)
}

/// 为离线 UUID 设置皮肤 (内置皮肤或已导入的自定义皮肤)
pub fn assign_skin_to_uuid(
    uuid: &str,
    file_name: &str,
    display_name: &str,
    is_slim: bool,
    source: &str,
    source_description: Option<String>,
) -> Result<OfflineSkinInfo, String> {
    if uuid.trim().is_empty() {
        return Err("UUID 不能为空".to_string());
    }

    // 验证皮肤文件存在
    let skin_path = get_offline_skin_dir().join(file_name);
    if !skin_path.exists() {
        error!("[OfflineSkin] 皮肤文件不存在: {:?}", skin_path);
        return Err(format!("皮肤文件不存在: {} (路径: {:?})", file_name, skin_path));
    }

    let info = OfflineSkinInfo {
        uuid: uuid.to_string(),
        file_name: file_name.to_string(),
        display_name: display_name.to_string(),
        is_slim,
        source: source.to_string(),
        source_description,
    };

    let mut store = load_skin_map();
    // 移除该 UUID 的旧绑定
    store.skins.retain(|s| s.uuid != uuid);
    store.skins.push(info.clone());
    save_skin_map(&store)?;

    info!("[OfflineSkin] 已为 UUID={} 绑定皮肤: {}", uuid, file_name);
    Ok(info)
}

/// 解析皮肤库中某个文件名的绝对路径 (用于上传到正版/皮肤站账号)
pub fn skin_file_path(file_name: &str) -> Result<PathBuf, String> {
    let safe_name = Path::new(file_name)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "皮肤文件名无效".to_string())?;
    let path = get_offline_skin_dir().join(safe_name);
    if !path.exists() {
        return Err(format!("皮肤文件不存在: {}", file_name));
    }
    Ok(path)
}

/// 导入本地 PNG 皮肤文件, 返回文件名
pub fn import_skin_png(
    source_path: &Path,
) -> Result<(String, String), String> {
    // 读取 PNG 文件
    let png_data = fs::read(source_path)
        .map_err(|e| format!("读取皮肤文件失败: {}", e))?;

    // 验证文件格式 (尝试解码 PNG)
    let _ = image::load_from_memory(&png_data)
        .map_err(|e| format!("无效的 PNG 文件: {}", e))?;

    // 生成唯一文件名
    let file_id = uuid::Uuid::new_v4().to_string();
    let file_name = format!("custom_{}.png", file_id);

    // 写入皮肤目录
    let dest_path = get_offline_skin_dir().join(&file_name);
    atomic_write(&dest_path, &png_data)
        .map_err(|e| format!("写入皮肤文件失败: {}", e))?;

    let display_name = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("自定义皮肤")
        .to_string();

    info!("[OfflineSkin] 已导入自定义皮肤: {} -> {}", source_path.display(), file_name);
    Ok((file_name, display_name))
}

/// 从 Mojang 官方 API 抓取正版玩家皮肤
///
/// 通过 https://api.mojang.com/users/profiles/minecraft/{username} 获取 UUID,
/// 然后通过 https://sessionserver.mojang.com/session/minecraft/profile/{uuid} 获取皮肤数据.
/// 皮肤数据以 Base64 编码的 textures 属性返回.
pub async fn fetch_official_skin(
    http_client: &reqwest::Client,
    username: &str,
) -> Result<(String, String, bool), String> {
    use base64::Engine as _;

    info!("[OfflineSkin] 抓取正版玩家皮肤: {}", username);

    // 1. 获取 UUID
    let uuid_url = format!(
        "https://api.mojang.com/users/profiles/minecraft/{}",
        username
    );
    let resp = http_client
        .get(&uuid_url)
        .send()
        .await
        .map_err(|e| format!("获取玩家 UUID 失败: {}", e))?;

    let status = resp.status();
    if status.as_u16() == 404 {
        return Err(format!("未找到玩家: {}", username));
    }
    if !status.is_success() {
        return Err(format!("获取 UUID 失败 (HTTP {})", status));
    }

    let body: serde_json::Value = resp.json().await
        .map_err(|e| format!("解析 UUID 响应失败: {}", e))?;
    let uuid = body.get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "响应缺少 id 字段".to_string())?
        .to_string();

    // 2. 获取玩家资料 (含皮肤纹理)
    let profile_url = format!(
        "https://sessionserver.mojang.com/session/minecraft/profile/{}",
        uuid
    );
    let resp = http_client
        .get(&profile_url)
        .send()
        .await
        .map_err(|e| format!("获取玩家资料失败: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("获取玩家资料失败 (HTTP {})", resp.status()));
    }

    let profile: serde_json::Value = resp.json().await
        .map_err(|e| format!("解析玩家资料失败: {}", e))?;

    // 3. 从 properties 中提取 textures
    let mut skin_url = None;
    let mut is_slim = false;

    if let Some(props) = profile.get("properties").and_then(|v| v.as_array()) {
        for prop in props {
            let prop_name = prop.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if prop_name == "textures" {
                if let Some(value_b64) = prop.get("value").and_then(|v| v.as_str()) {
                    if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(value_b64) {
                        if let Ok(texture_json) = serde_json::from_slice::<serde_json::Value>(&decoded) {
                            if let Some(textures) = texture_json.get("textures") {
                                if let Some(skin) = textures.get("SKIN") {
                                    skin_url = skin.get("url").and_then(|v| v.as_str()).map(|s| s.to_string());
                                    // 检查是否为 slim 模型
                                    if let Some(metadata) = skin.get("metadata") {
                                        if let Some(model) = metadata.get("model").and_then(|v| v.as_str()) {
                                            is_slim = model == "slim";
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let skin_url = skin_url.ok_or_else(|| "玩家未设置皮肤".to_string())?;

    // 4. 下载皮肤文件
    let resp = http_client
        .get(&skin_url)
        .send()
        .await
        .map_err(|e| format!("下载皮肤文件失败: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("下载皮肤文件失败 (HTTP {})", resp.status()));
    }

    let png_data = resp.bytes().await
        .map_err(|e| format!("读取皮肤数据失败: {}", e))?
        .to_vec();

    // 5. 保存到本地
    let file_name = format!("mojang_{}.png", uuid::Uuid::new_v4().to_string());
    let dest_path = get_offline_skin_dir().join(&file_name);
    atomic_write(&dest_path, &png_data)
        .map_err(|e| format!("保存皮肤文件失败: {}", e))?;

    info!("[OfflineSkin] 已抓取玩家 {} 的皮肤: {} (slim={})", username, file_name, is_slim);
    Ok((file_name, uuid, is_slim))
}

/// 获取皮肤文件的 Base64 数据 URL (前端用 canvas 自行裁剪头部区域)
pub fn get_skin_thumbnail_base64(file_name: &str) -> Result<String, String> {
    use base64::Engine as _;

    let dir = get_offline_skin_dir();
    let path = dir.join(file_name);
    if !path.exists() {
        return Err(format!("皮肤文件不存在: {}", file_name));
    }

    let bytes = std::fs::read(&path)
        .map_err(|e| format!("读取皮肤文件失败: {}", e))?;

    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:image/png;base64,{}", b64))
}

/// 移除离线 UUID 的皮肤绑定 (恢复默认)
pub fn remove_skin_assignment(uuid: &str) -> Result<(), String> {
    let mut store = load_skin_map();
    let before = store.skins.len();
    store.skins.retain(|s| s.uuid != uuid);
    if before == store.skins.len() {
        return Err(format!("UUID {} 未绑定皮肤", uuid));
    }
    save_skin_map(&store)?;
    info!("[OfflineSkin] 已移除 UUID={} 的皮肤绑定", uuid);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_assign_and_get_skin() {
        let uuid = "test-uuid-12345";
        let dir = get_offline_skin_dir();
        let skin_file = dir.join("steve.png");
        let created = !skin_file.exists();
        if created {
            std::fs::write(&skin_file, b"png").unwrap();
        }
        let result = assign_skin_to_uuid(uuid, "steve.png", "Steve", false, "builtin", None);
        if let Err(e) = &result {
            eprintln!("assign failed: {}", e);
        }
        assert!(result.is_ok());

        let skin = get_skin_for_uuid(uuid);
        assert!(skin.is_some());
        assert_eq!(skin.unwrap().file_name, "steve.png");

        // cleanup
        remove_skin_assignment(uuid).ok();
        if created {
            let _ = std::fs::remove_file(&skin_file);
        }
    }
}
