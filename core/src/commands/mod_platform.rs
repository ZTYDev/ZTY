use crate::managers::mod_metadata::ModMetadata;
use crate::managers::mod_platform::{
    curseforge::CurseForgeClient, mcmod::McmodClient, modrinth::ModrinthClient,
    translate::TranslateClient, ModDetail, ModVersion, PlatformError, SearchParams, SearchResult,
};
use futures_util::StreamExt;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

pub struct ModPlatformState {
    pub modrinth: Arc<ModrinthClient>,
    pub curseforge: Arc<CurseForgeClient>,
    pub mcmod: Arc<McmodClient>,
    pub translate: Arc<TranslateClient>,
}

impl ModPlatformState {
    pub fn new() -> Self {
        ModPlatformState {
            modrinth: Arc::new(ModrinthClient::new()),
            curseforge: Arc::new(CurseForgeClient::new()),
            mcmod: Arc::new(McmodClient::new()),
            translate: Arc::new(TranslateClient::new()),
        }
    }
}

const MAX_MODPACK_ENTRIES: usize = 100_000;
const MAX_MODPACK_EXTRACT_BYTES: u64 = 4 * 1024 * 1024 * 1024;

fn ensure_parent_dirs_within(
    root: &std::path::Path,
    rel_file: &std::path::Path,
) -> Result<(), String> {
    use std::path::Component;
    let mut current = root.to_path_buf();
    let parent = rel_file
        .parent()
        .unwrap_or_else(|| std::path::Path::new(""));
    for comp in parent.components() {
        match comp {
            Component::Normal(part) => {
                current.push(part);
                if current.exists() {
                    crate::utils::security::validate_path_within(root, &current)
                        .map_err(|e| format!("路径越界: {}", e))?;
                } else {
                    std::fs::create_dir(&current).map_err(|e| format!("创建目录失败: {}", e))?;
                }
            }
            _ => return Err(format!("非法路径条目: {}", rel_file.display())),
        }
    }
    Ok(())
}

/// 读取 CurseForge API Key, 未配置时给出可操作的提示。
fn curseforge_key(
    config_state: &State<'_, crate::commands::config::AppState>,
) -> Result<String, String> {
    let key = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .download
        .curseforge_api_key
        .trim()
        .to_string();
    if key.is_empty() {
        return Err("未配置 CurseForge API Key，请在「设置 → 下载」中填写后重试".to_string());
    }
    Ok(key)
}

impl Default for ModPlatformState {
    fn default() -> Self {
        Self::new()
    }
}

fn normalize_game_version(game_version: Option<String>) -> Option<String> {
    game_version
        .map(|v| crate::utils::version_display_id(v.trim()))
        .filter(|v| !v.is_empty())
}

#[tauri::command]
pub async fn search_mods(
    state: State<'_, ModPlatformState>,
    config_state: State<'_, crate::commands::config::AppState>,
    platform: String,
    query: String,
    game_version: Option<String>,
    loader: Option<String>,
    category: Option<String>,
    sort_by: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
    project_type: Option<String>,
    // 前端「自动翻译」开关: 为 true 时即使搜索词不是中文, 也把结果名称/简介翻译成中文
    auto_translate: Option<bool>,
) -> Result<Vec<SearchResult>, String> {
    let game_version = normalize_game_version(game_version);
    // 中文搜索: 检测查询词是否包含中文
    // 如果包含中文, 先翻译成英文用于 Modrinth API 搜索
    // 搜索完成后再将结果翻译回中文显示
    // MC百科本身就是中文站点, 不做翻译.
    let is_mcmod = platform.eq_ignore_ascii_case("mcmod");
    let (search_query, is_chinese_search) = if !is_mcmod && TranslateClient::contains_chinese(&query) {
        match state.translate.translate(&query, "en").await {
            Ok(en_query) => {
                tracing::info!("[搜索翻译] 中文 '{}' -> 英文 '{}'", query, en_query);
                (en_query, true)
            }
            Err(e) => {
                tracing::warn!("[搜索翻译] 中文转英文失败, 使用原文搜索: {}", e);
                (query, false)
            }
        }
    } else {
        (query, false)
    };

    let params = SearchParams {
        query: search_query,
        game_version,
        loader,
        category,
        sort_by,
        limit: limit.unwrap_or(20),
        offset: offset.unwrap_or(0),
        project_type,
    };

    let mut results = match platform.to_lowercase().as_str() {
        "modrinth" | "all" => state.modrinth.search_mods(&params).await,
        "curseforge" => {
            let key = curseforge_key(&config_state)?;
            state.curseforge.search_mods(&key, &params).await
        }
        "mcmod" => state.mcmod.search_mods(&params).await,
        _ => return Err(format!("Unknown platform: {}", platform)),
    };

    let mut results = results.map_err(|e| match e {
        PlatformError::RateLimited => "API 调用频率过高，请稍后再试".to_string(),
        PlatformError::NotFound => "未找到相关模组".to_string(),
        other => other.to_string(),
    })?;

    // 中文搜索或开启自动翻译时: 将搜索结果翻译回中文
    if (is_chinese_search || auto_translate.unwrap_or(false)) && !results.is_empty() {
        let names: Vec<String> = results.iter().map(|r| r.name.clone()).collect();
        let summaries: Vec<String> = results.iter().map(|r| r.summary.clone()).collect();

        let (translated_names, translated_summaries) = tokio::join!(
            state.translate.translate_batch(&names, "zh"),
            state.translate.translate_batch(&summaries, "zh"),
        );

        for (i, result) in results.iter_mut().enumerate() {
            if i < translated_names.len() && !translated_names[i].is_empty() {
                result.translated_name = Some(translated_names[i].clone());
            }
            if i < translated_summaries.len() && !translated_summaries[i].is_empty() {
                result.translated_summary = Some(translated_summaries[i].clone());
            }
        }
    }

    Ok(results)
}

#[tauri::command]
pub async fn get_mod_detail(
    state: State<'_, ModPlatformState>,
    config_state: State<'_, crate::commands::config::AppState>,
    platform: String,
    project_id: String,
) -> Result<ModDetail, String> {
    let result = match platform.to_lowercase().as_str() {
        "modrinth" | "all" => state.modrinth.get_mod(&project_id).await,
        "curseforge" => {
            let key = curseforge_key(&config_state)?;
            state.curseforge.get_mod(&key, &project_id).await
        }
        "mcmod" => state.mcmod.get_mod(&project_id).await,
        _ => return Err(format!("Unknown platform: {}", platform)),
    };

    result.map_err(|e| match e {
        PlatformError::RateLimited => "API 调用频率过高，请稍后再试".to_string(),
        PlatformError::NotFound => "未找到该模组".to_string(),
        other => other.to_string(),
    })
}

#[tauri::command]
pub async fn get_platform_mod_versions(
    state: State<'_, ModPlatformState>,
    config_state: State<'_, crate::commands::config::AppState>,
    platform: String,
    project_id: String,
    game_version: Option<String>,
    loader: Option<String>,
) -> Result<Vec<ModVersion>, String> {
    let game_version = normalize_game_version(game_version);
    let result = match platform.to_lowercase().as_str() {
        "modrinth" | "all" => {
            state
                .modrinth
                .get_mod_versions(&project_id, game_version.as_deref(), loader.as_deref())
                .await
        }
        "curseforge" => {
            let key = curseforge_key(&config_state)?;
            state
                .curseforge
                .get_mod_versions(&key, &project_id, game_version.as_deref(), loader.as_deref())
                .await
        }
        "mcmod" => {
            // MC百科只提供资料, 文件托管在 CurseForge / Modrinth.
            // 详情页的「相关链接」解析出 slug 后复用对应平台的版本列表.
            let detail = match state.mcmod.get_mod(&project_id).await {
                Ok(detail) => detail,
                Err(e) => return Err(e.to_string()),
            };
            let mut versions: Vec<ModVersion> = Vec::new();

            if let Some(slug) = detail.modrinth_slug.as_deref() {
                match state
                    .modrinth
                    .get_mod_versions(slug, game_version.as_deref(), loader.as_deref())
                    .await
                {
                    Ok(list) => versions = list,
                    Err(e) => tracing::warn!("[MC百科] Modrinth 版本获取失败 {}: {}", slug, e),
                }
            }

            if versions.is_empty() {
                if let Some(slug) = detail.curseforge_slug.as_deref() {
                    match curseforge_key(&config_state) {
                        Ok(key) => {
                            if let Some(cf_id) = resolve_curseforge_project_id(
                                &state.curseforge,
                                &key,
                                slug,
                            )
                            .await
                            {
                                match state
                                    .curseforge
                                    .get_mod_versions(
                                        &key,
                                        &cf_id,
                                        game_version.as_deref(),
                                        loader.as_deref(),
                                    )
                                    .await
                                {
                                    Ok(list) => versions = list,
                                    Err(e) => {
                                        tracing::warn!(
                                            "[MC百科] CurseForge 版本获取失败 {}: {}",
                                            slug,
                                            e
                                        )
                                    }
                                }
                            }
                        }
                        Err(e) => tracing::warn!("[MC百科] {}", e),
                    }
                }
            }

            Ok(versions)
        }
        _ => return Err(format!("Unknown platform: {}", platform)),
    };

    result.map_err(|e| match e {
        PlatformError::RateLimited => "API 调用频率过高，请稍后再试".to_string(),
        PlatformError::NotFound => "未找到该模组的版本".to_string(),
        other => other.to_string(),
    })
}

/// 把 CurseForge 的 slug 解析成数字项目 ID (CF API 的文件接口只接受数字 ID)
async fn resolve_curseforge_project_id(
    client: &CurseForgeClient,
    api_key: &str,
    slug: &str,
) -> Option<String> {
    let params = SearchParams {
        query: slug.to_string(),
        limit: 10,
        ..Default::default()
    };
    let results = client.search_mods(api_key, &params).await.ok()?;
    results
        .into_iter()
        .find(|item| item.slug.eq_ignore_ascii_case(slug))
        .map(|item| item.project_id)
}

#[tauri::command]
pub async fn get_mod_categories(
    state: State<'_, ModPlatformState>,
    config_state: State<'_, crate::commands::config::AppState>,
    platform: String,
    project_type: Option<String>,
) -> Result<Vec<serde_json::Value>, String> {
    match platform.to_lowercase().as_str() {
        "modrinth" | "all" => {
            let categories = state
                .modrinth
                .get_categories()
                .await
                .map_err(|e| e.to_string())?;
            Ok(categories
                .iter()
                .filter(|c| c.project_type.as_deref() == Some("mod") || c.project_type.is_none())
                .map(|c| {
                    serde_json::json!({
                        "id": c.slug,
                        "name": c.name,
                        "slug": c.slug,
                        "icon_url": c.icon,
                    })
                })
                .collect())
        }
        "curseforge" => {
            let key = curseforge_key(&config_state)?;
            let categories = state
                .curseforge
                .get_categories(&key, project_type.as_deref())
                .await
                .map_err(|e| e.to_string())?;
            Ok(categories
                .iter()
                .map(|c| {
                    serde_json::json!({
                        "id": c.get("id").and_then(|v| v.as_u64()).map(|id| id.to_string()).unwrap_or_default(),
                        "name": c.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                        "slug": c.get("slug").and_then(|v| v.as_str()).unwrap_or(""),
                        "icon_url": c.get("iconUrl").and_then(|v| v.as_str()),
                    })
                })
                .collect())
        }
        "mcmod" => Ok(McmodClient::categories()),
        _ => Err(format!("Unknown platform: {}", platform)),
    }
}

#[tauri::command]
pub async fn download_mod_file(
    _state: State<'_, ModPlatformState>,
    download_url: String,
    file_name: String,
    target_dir: String,
) -> Result<String, String> {
    use std::io::Write;
    const MAX_DOWNLOAD_BYTES: u64 = 1024 * 1024 * 1024;

    if !download_url.starts_with("https://") {
        return Err("下载链接必须是 https 地址".to_string());
    }
    crate::utils::validate_file_name(&file_name)?;
    let target_dir_path = std::path::PathBuf::from(&target_dir);
    ensure_allowed_download_dir(&target_dir_path)?;
    let target_path = target_dir_path.join(&file_name);
    if let Some(parent) = target_path.parent() {
        if crate::utils::security::validate_path_within(&target_dir_path, parent).is_err() {
            return Err("目标路径越界".to_string());
        }
    }
    if std::fs::symlink_metadata(&target_path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err("目标文件是符号链接，拒绝写入".to_string());
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let response = client
        .get(&download_url)
        .send()
        .await
        .map_err(|e| format!("下载失败: {}", e))?;

    // 官方 CDN 不可达时自动回退 MCIM 国内镜像 (仅针对 Modrinth 的 cdn.modrinth.com)
    let response = if response.status().is_success() {
        response
    } else {
        let mirror_url =
            crate::managers::mod_platform::modrinth::ModrinthClient::mcim_file_url(&download_url);
        if mirror_url == download_url {
            return Err(format!("下载失败: HTTP {}", response.status()));
        }
        if !mirror_url.starts_with("https://") {
            return Err(format!("下载失败: HTTP {} (镜像地址无效)", response.status()));
        }
        tracing::warn!(
            "[Modrinth] CDN 返回 {}, 回退 MCIM 镜像: {}",
            response.status(),
            mirror_url
        );
        client
            .get(&mirror_url)
            .send()
            .await
            .map_err(|e| format!("下载失败(含镜像回退): {}", e))?
    };

    if !response.status().is_success() {
        return Err(format!("下载失败: HTTP {}", response.status()));
    }
    if let Some(len) = response.content_length() {
        if len > MAX_DOWNLOAD_BYTES {
            return Err(format!("文件过大 ({} 字节)，超过 1 GB 上限", len));
        }
    }

    let mut file =
        std::fs::File::create(&target_path).map_err(|e| format!("创建文件失败: {}", e))?;
    let mut stream = response.bytes_stream();
    let mut written: u64 = 0;
    let write_result: Result<(), String> = async {
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| format!("读取数据失败: {}", e))?;
            written += chunk.len() as u64;
            if written > MAX_DOWNLOAD_BYTES {
                return Err("文件过大，超过 1 GB 上限".to_string());
            }
            file.write_all(&chunk)
                .map_err(|e| format!("写入文件失败: {}", e))?;
        }
        file.flush().map_err(|e| format!("写入文件失败: {}", e))?;
        Ok(())
    }
    .await;
    if let Err(e) = write_result {
        drop(file);
        let _ = std::fs::remove_file(&target_path);
        return Err(e);
    }

    Ok(target_path.to_string_lossy().to_string())
}

fn ensure_allowed_download_dir(target_dir: &std::path::Path) -> Result<(), String> {
    let mut roots: Vec<std::path::PathBuf> = vec![
        crate::utils::get_app_base_dir(),
        crate::utils::configured_game_dir(),
    ];
    if let Some(downloads) = dirs::download_dir() {
        roots.push(downloads);
    }
    if target_dir.exists() {
        for root in &roots {
            if crate::utils::security::validate_path_within(root, target_dir).is_ok() {
                return Ok(());
            }
        }
        return Err(format!(
            "目标目录不在允许的下载范围内: {:?}",
            target_dir
        ));
    }
    for root in &roots {
        if root.canonicalize().is_err() {
            continue;
        }
        let mut ancestor = target_dir.parent();
        while let Some(dir) = ancestor {
            if dir.exists() {
                if crate::utils::security::validate_path_within(root, dir).is_ok() {
                    std::fs::create_dir_all(target_dir)
                        .map_err(|e| format!("创建目标目录失败: {}", e))?;
                    return Ok(());
                }
                break;
            }
            ancestor = dir.parent();
        }
    }
    Err(format!(
        "目标目录不在允许的下载范围内: {:?}",
        target_dir
    ))
}

#[tauri::command]
pub async fn install_mod(
    _state: State<'_, ModPlatformState>,
    app_handle: tauri::AppHandle,
    db_state: State<'_, crate::commands::database::DatabaseAppState>,
    download_url: String,
    file_name: String,
    instance_id: String,
    platform: Option<String>,
    project_id: Option<String>,
    version_id: Option<String>,
    sha1: Option<String>,
    sha512: Option<String>,
    logo_url: Option<String>,
    // 更新场景: 旧版本 jar 文件名 (更新成功后删除)
    replace_file_name: Option<String>,
    // 更新场景: 旧版本记录 ID (与新媒体 ID 不同时删除旧记录)
    replace_mod_id: Option<String>,
) -> Result<serde_json::Value, String> {
    install_mod_core(
        Some(&app_handle),
        db_state.database.clone(),
        download_url,
        file_name,
        instance_id,
        platform,
        project_id,
        version_id,
        sha1,
        sha512,
        logo_url,
        replace_file_name,
        replace_mod_id,
    )
    .await
}

/// `install_mod` 的核心实现, 供启动器内部流程 (如 Fabric API 自动安装) 复用。
///
/// 与命令版本的唯一区别: 不依赖 Tauri `State`, 进度事件在未提供 `app_handle` 时静默跳过。
#[allow(clippy::too_many_arguments)]
pub async fn install_mod_core(
    app_handle: Option<&tauri::AppHandle>,
    database: Arc<parking_lot::Mutex<Option<crate::managers::database::DatabaseManager>>>,
    download_url: String,
    file_name: String,
    instance_id: String,
    platform: Option<String>,
    project_id: Option<String>,
    version_id: Option<String>,
    sha1: Option<String>,
    sha512: Option<String>,
    logo_url: Option<String>,
    replace_file_name: Option<String>,
    replace_mod_id: Option<String>,
) -> Result<serde_json::Value, String> {
    use crate::managers::database::DatabaseError;
    use crate::managers::mod_manager::ModManager;
    use crate::utils::get_app_base_dir;
    use sha1::{Digest, Sha1};
    use sha2::{Digest as Sha2Digest, Sha512};
    use std::io::Write;

    if download_url.is_empty() {
        return Err("下载链接为空".to_string());
    }
    crate::utils::validate_instance_id(&instance_id)?;
    crate::utils::validate_file_name(&file_name)?;

    // 未隔离版本归入全局实例 (文件需放在游戏实际读取的 mods 目录)

    let base_dir = get_app_base_dir();
    let mods_dir = ModManager::get_mods_dir(&instance_id);

    std::fs::create_dir_all(&mods_dir).map_err(|e| format!("创建目录失败: {}", e))?;

    let target_path = mods_dir.join(&file_name);
    // 路径遍历防护: 规范化后验证目标路径仍在 mods 目录内
    // 注意: 文件尚未创建无法 canonicalize, 所以规范化 mods_dir 后拼接 file_name
    // 这样 target 与 mods_dir 都带 \\?\ 前缀, starts_with 比较才正确
    let canonical_mods_dir = mods_dir
        .canonicalize()
        .map_err(|e| format!("规范化 mods_dir 失败: {} (mods_dir={:?})", e, mods_dir))?;
    // 防御 file_name 含路径分隔符的注入 (如 ../ 或绝对路径)
    let file_name_path = std::path::Path::new(&file_name);
    if file_name_path.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        )
    }) {
        return Err(format!(
            "非法文件名: {:?} (components={:?})",
            file_name,
            file_name_path.components().collect::<Vec<_>>()
        ));
    }
    let canonical_target = canonical_mods_dir.join(&file_name);
    if !canonical_target.starts_with(&canonical_mods_dir) {
        return Err(format!(
            "非法文件路径: target={:?} 不在 mods_dir={:?} 内",
            canonical_target, canonical_mods_dir
        ));
    }
    let mut target_path = target_path;

    if target_path.exists() {
        return Err(format!("文件已存在: {}", file_name));
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let mut response = client
        .get(&download_url)
        .send()
        .await
        .map_err(|e| format!("下载失败: {}", e))?;

    // 官方 CDN 不可达时自动回退 MCIM 国内镜像 (与 download_mod_file 保持一致)
    if !response.status().is_success() {
        let mirror_url = ModrinthClient::mcim_file_url(&download_url);
        if mirror_url == download_url {
            return Err(format!("下载失败: HTTP {}", response.status()));
        }
        tracing::warn!(
            "[Modrinth] CDN 返回 {}, 回退 MCIM 镜像: {}",
            response.status(),
            mirror_url
        );
        response = client
            .get(&mirror_url)
            .send()
            .await
            .map_err(|e| format!("下载失败(含镜像回退): {}", e))?;
    }

    if !response.status().is_success() {
        return Err(format!("下载失败: HTTP {}", response.status()));
    }

    let total_size = response.content_length().unwrap_or(0);
    let mut stream = response.bytes_stream();

    let mut file =
        std::fs::File::create(&target_path).map_err(|e| format!("创建文件失败: {}", e))?;
    let mut downloaded: u64 = 0;
    let mut sha1_hasher = Sha1::new();
    let mut sha512_hasher = Sha512::new();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            let _ = std::fs::remove_file(&target_path);
            format!("下载失败: {}", e)
        })?;

        downloaded += chunk.len() as u64;
        sha1_hasher.update(&chunk);
        sha512_hasher.update(&chunk);

        file.write_all(&chunk).map_err(|e| {
            let _ = std::fs::remove_file(&target_path);
            format!("写入文件失败: {}", e)
        })?;

        if total_size > 0 {
            if let Some(app_handle) = app_handle {
                let progress = (downloaded as f64 / total_size as f64 * 100.0) as u8;
                let _ = app_handle.emit(
                    "mod_download_progress",
                    serde_json::json!({
                        "file_name": file_name,
                        "progress": progress,
                        "downloaded": downloaded,
                        "total": total_size,
                    }),
                );
            }
        }
    }

    file.flush().map_err(|e| {
        let _ = std::fs::remove_file(&target_path);
        format!("刷新文件失败: {}", e)
    })?;

    let computed_sha1 = hex::encode(sha1_hasher.finalize());
    let computed_sha512 = hex::encode(sha512_hasher.finalize());

    if let Some(expected_sha1) = &sha1 {
        if !expected_sha1.is_empty() && computed_sha1.to_lowercase() != expected_sha1.to_lowercase()
        {
            let _ = std::fs::remove_file(&target_path);
            return Err(format!(
                "SHA1校验失败: 期望 {}，实际 {}",
                expected_sha1, computed_sha1
            ));
        }
    }

    if let Some(expected_sha512) = &sha512 {
        if !expected_sha512.is_empty()
            && computed_sha512.to_lowercase() != expected_sha512.to_lowercase()
        {
            let _ = std::fs::remove_file(&target_path);
            return Err(format!(
                "SHA512校验失败: 期望 {}，实际 {}",
                expected_sha512, computed_sha512
            ));
        }
    }

    let metadata = ModMetadata::from_jar(&target_path).ok();

    let mod_id = metadata
        .as_ref()
        .map(|m| m.mod_id.clone())
        .unwrap_or_else(|| {
            let stem = std::path::Path::new(&file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown_mod");
            format!("{}_{}", instance_id, stem.replace('.', "_"))
        });

    let internal_mod_id = metadata
        .as_ref()
        .map(|m| m.mod_id.clone())
        .unwrap_or_else(|| {
            let stem = std::path::Path::new(&file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown_mod");
            stem.replace('.', "_")
        });

    let display_name = metadata
        .as_ref()
        .map(|m| m.name.clone())
        .unwrap_or_else(|| file_name.clone());

    let mod_version = metadata
        .as_ref()
        .map(|m| m.version.clone())
        .unwrap_or_else(|| "unknown".to_string());

    let authors = metadata
        .as_ref()
        .map(|m| serde_json::to_string(&m.authors).unwrap_or_default());

    let description = metadata.as_ref().map(|m| m.description.clone());

    let mod_loader = metadata.as_ref().map(|m| format!("{:?}", m.mod_loader));

    let file_size = std::fs::metadata(&target_path)
        .map(|m| m.len() as i64)
        .unwrap_or(0);

    // P1-7: 缓存 logo_url 到数据库; P1-8: 从 JAR 提取图标
    let logo_url_to_save = logo_url.clone();

    // P1-8: 从 JAR 提取图标到本地缓存
    let cache_dir = base_dir.join("cache").join("mod_icons");
    let icon_path = cache_dir.join(format!("{}.png", mod_id));
    if icon_path.exists()
        || crate::managers::mod_metadata::extract_mod_icon(&target_path, &icon_path)
    {
        tracing::debug!("已提取模组图标: {}", icon_path.display());
    }

    let now = chrono::Utc::now().to_rfc3339();

    let mod_data = serde_json::json!({
        "instance_id": instance_id,
        "mod_id": mod_id,
        "internal_mod_id": internal_mod_id,
        "file_name": file_name,
        "display_name": display_name,
        "version": mod_version,
        "authors": authors,
        "description": description,
        "file_size": file_size,
        "enabled": true,
        "mod_loader": mod_loader,
        "installed_at": now,
        "updated_at": now,
        "platform": platform,
        "project_id": project_id,
        "version_id": version_id,
        "source_path": target_path.to_string_lossy().to_string(),
        "logo_url": logo_url_to_save,
    });

    let db = database.lock();
    let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
    let conn = db_manager.get_connection().map_err(|e| e.to_string())?;
    let manager = ModManager::new(conn);

    // 更新前先找出同实例下同一模组的旧记录 (旧版本 jar 或旧的本地扫描 ID):
    // - 同一 mod_id: 覆盖记录, 只需要删掉旧文件
    // - 不同 mod_id (如 local_xxx): 记录与文件都要清理, 否则新老版本会同时留在 mods 里
    let mut stale_mods: Vec<(String, String, bool)> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT mod_id, file_name FROM mods
         WHERE instance_id = ?1
           AND (mod_id = ?2 OR internal_mod_id = ?3)
           AND file_name <> ?4",
    ) {
        if let Ok(rows) = stmt.query_map(
            rusqlite::params![instance_id, mod_id, internal_mod_id, file_name],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(0)? == mod_id,
                ))
            },
        ) {
            for row in rows.flatten() {
                stale_mods.push(row);
            }
        }
    }

    manager
        .batch_save_mods(vec![mod_data.clone()])
        .map_err(|e: DatabaseError| e.to_string())?;

    for (old_mod_id, old_file_name, same_mod_id) in stale_mods {
        let old_path = mods_dir.join(&old_file_name);
        if old_path.exists() && old_path != target_path {
            match std::fs::remove_file(&old_path) {
                Ok(()) => tracing::info!(
                    "已删除模组旧版本文件: {:?} (新文件: {})",
                    old_path,
                    file_name
                ),
                Err(e) => tracing::warn!("删除模组旧版本文件失败: {:?}: {}", old_path, e),
            }
        }
        if !same_mod_id {
            let _ = conn.execute(
                "DELETE FROM mod_dependencies WHERE mod_id = ?1",
                rusqlite::params![old_mod_id],
            );
            let _ = conn.execute(
                "DELETE FROM mods WHERE instance_id = ?1 AND mod_id = ?2",
                rusqlite::params![instance_id, old_mod_id],
            );
        }
    }

    // 更新场景: 前端明确告知被替换的旧文件/旧记录, 直接清理, 避免新旧 jar 共存
    if let Some(old_file) = replace_file_name {
        if !old_file.trim().is_empty() && old_file != file_name {
            let old_path = mods_dir.join(&old_file);
            if old_path.exists() {
                match std::fs::remove_file(&old_path) {
                    Ok(()) => tracing::info!("已删除被替换的旧模组文件: {:?}", old_path),
                    Err(e) => tracing::warn!("删除旧模组文件失败: {:?}: {}", old_path, e),
                }
            }
        }
    }
    if let Some(old_mod_id) = replace_mod_id {
        if !old_mod_id.trim().is_empty() && old_mod_id != mod_id {
            let _ = conn.execute(
                "DELETE FROM mod_dependencies WHERE mod_id = ?1",
                rusqlite::params![old_mod_id],
            );
            let _ = conn.execute(
                "DELETE FROM mods WHERE instance_id = ?1 AND mod_id = ?2",
                rusqlite::params![instance_id, old_mod_id],
            );
        }
    }

    if let Some(meta) = &metadata {
        if !meta.dependencies.is_empty() {
            let dep_infos: Vec<crate::managers::mod_manager::DependencyInfo> = meta
                .dependencies
                .iter()
                .map(|d| {
                    let match_mode = parse_version_match_mode(d.required_version.as_deref());
                    crate::managers::mod_manager::DependencyInfo {
                        mod_id: mod_id.clone(),
                        required_mod_id: d.mod_id.clone(),
                        required_version: d.required_version.clone(),
                        version_match_mode: match_mode,
                        is_optional: d.is_optional,
                    }
                })
                .collect();
            if !dep_infos.is_empty() {
                let _ = manager.batch_add_dependencies(dep_infos);
            }
        }

        let _ = manager.save_mod_version(&mod_id, &mod_version, &file_name, file_size);
    }

    Ok(mod_data)
}

/// 安装 Fabric 加载器后自动安装 Fabric API (与 PCL 行为一致)
///
/// - 从 Modrinth 获取与 MC 版本 / Fabric 加载器匹配的最新 Fabric API
/// - 目标实例中已有同一版本的 Fabric API 时直接跳过
/// - 下载并写入实例 mods 目录, 同时落库使模组列表可见
///
/// 返回值用于日志展示; 调用方通常只记录失败日志, 不影响版本本身的安装结果。
pub async fn auto_install_fabric_api(
    database: Arc<parking_lot::Mutex<Option<crate::managers::database::DatabaseManager>>>,
    instance_id: &str,
    mc_version: &str,
) -> Result<String, String> {
    use rusqlite::OptionalExtension;

    let mc_version = crate::utils::version_display_id(mc_version);
    let client = ModrinthClient::new();
    let versions = client
        .get_mod_versions("fabric-api", Some(mc_version.as_str()), Some("fabric"))
        .await
        .map_err(|e| format!("获取 Fabric API 版本列表失败: {}", e))?;

    // Modrinth 返回按发布时间倒序, 优先选择稳定版
    let version = versions
        .iter()
        .find(|v| v.release_type == "release")
        .or_else(|| versions.first())
        .ok_or_else(|| format!("MC {} 暂无可用的 Fabric API 版本", mc_version))?;

    let file = version
        .files
        .iter()
        .find(|f| f.is_primary)
        .or_else(|| version.files.first())
        .ok_or_else(|| "Fabric API 版本缺少可下载文件".to_string())?;

    // 目标实例中已存在同一版本的 Fabric API 时跳过, 避免重复下载.
    // 不同版本仍继续安装, 由 install_mod_core 替换旧文件 (如更换 MC 版本).
    {
        let guard = database.lock();
        if let Some(db) = guard.as_ref() {
            if let Ok(conn) = db.get_connection() {
                let installed: bool = conn
                    .query_row(
                        "SELECT file_name FROM mods
                         WHERE instance_id = ?1 AND (mod_id = 'fabric-api' OR internal_mod_id = 'fabric-api')
                         LIMIT 1",
                        rusqlite::params![instance_id],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()
                    .unwrap_or(None)
                    .map(|name| {
                        name == file.file_name
                            && crate::managers::mod_manager::ModManager::get_mods_dir(instance_id)
                                .join(&name)
                                .exists()
                    })
                    .unwrap_or(false);
                if installed {
                    return Ok("Fabric API 已存在, 跳过安装".to_string());
                }
            }
        }
    }

    install_mod_core(
        None,
        database,
        file.download_url.clone(),
        file.file_name.clone(),
        instance_id.to_string(),
        Some("modrinth".to_string()),
        Some("fabric-api".to_string()),
        Some(version.version_id.clone()),
        file.sha1.clone(),
        file.sha512.clone(),
        None,
        None,
        None,
    )
    .await?;

    Ok(format!("已安装 Fabric API {}", version.version_number))
}

#[derive(serde::Serialize)]
pub struct ModUpdateInfo {
    pub mod_id: String,
    pub display_name: String,
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub platform: String,
    pub project_id: String,
    pub download_url: Option<String>,
    pub file_name: Option<String>,
    /// 当前已安装的旧文件名 (更新成功后用于删除旧 jar)
    pub current_file_name: String,
}

fn parse_semver(version: &str) -> Option<(u64, u64, u64)> {
    let v = version.trim_start_matches('v').trim_start_matches('=');
    let parts: Vec<&str> = v.split(&['.', '-', '+'][..]).collect();
    if parts.len() < 3 {
        return None;
    }
    let major: u64 = parts[0].parse().ok()?;
    let minor: u64 = parts[1].parse().ok()?;
    let patch: u64 = parts[2].parse().ok()?;
    Some((major, minor, patch))
}

fn version_is_newer(current: &str, latest: &str) -> bool {
    if current.is_empty() || latest.is_empty() {
        return false;
    }
    if current == latest {
        return false;
    }
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => latest != current,
    }
}

#[tauri::command]
pub async fn check_mod_updates(
    state: State<'_, ModPlatformState>,
    config_state: State<'_, crate::commands::config::AppState>,
    db_state: State<'_, crate::commands::database::DatabaseAppState>,
    instance_id: Option<String>,
    game_version: Option<String>,
    loader: Option<String>,
) -> Result<Vec<ModUpdateInfo>, String> {
    let game_version = normalize_game_version(game_version);
    use crate::managers::mod_manager::ModManager;
    use futures_util::stream::{self, StreamExt};

    // P2-25: 收集当前实例的模组 (包括本地安装的, 无 platform/project_id)
    // 本地模组通过 internal_mod_id 反查平台建立关联
    // 注意: 必须按 instance_id 过滤, 否则隔离版本检测更新会显示全局实例的模组
    let instance_filter = instance_id.filter(|id| !id.trim().is_empty());
    let mods_to_check: Vec<(
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = {
        let db = db_state.database.lock();
        let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
        let conn = db_manager.get_connection().map_err(|e| e.to_string())?;
        let manager = ModManager::new(conn);
        let mods = manager.get_all_mods().map_err(|e| e.to_string())?;

        mods.iter()
            .filter(|m| match instance_filter.as_deref() {
                Some(instance) => m["instance_id"].as_str() == Some(instance),
                None => true,
            })
            .filter_map(|m| {
                let mod_id = m["mod_id"].as_str().unwrap_or("").to_string();
                let file_name = m["file_name"].as_str().unwrap_or("").to_string();
                let display_name = m["display_name"].as_str().unwrap_or("").to_string();
                let current_version = m["version"].as_str().unwrap_or("").to_string();
                let platform = m["platform"].as_str().map(|s| s.to_string());
                let project_id = m["project_id"].as_str().map(|s| s.to_string());
                let internal_mod_id = m["internal_mod_id"].as_str().map(|s| s.to_string());
                if mod_id.is_empty() {
                    return None;
                }
                Some((
                    mod_id,
                    file_name,
                    display_name,
                    current_version,
                    platform,
                    project_id,
                    internal_mod_id,
                ))
            })
            .collect()
    };

    // P2-16: 并发查询 (5 并发)
    let modrinth = state.modrinth.clone();
    let cf = state.curseforge.clone();
    let cf_key = config_state
        .config_manager
        .get_config()
        .map(|c| c.download.curseforge_api_key.trim().to_string())
        .unwrap_or_default();

    let updates: Vec<ModUpdateInfo> = stream::iter(mods_to_check.into_iter())
        .map(
            |(
                mod_id,
                file_name,
                display_name,
                current_version,
                platform_opt,
                project_id_opt,
                internal_mod_id_opt,
            )| {
                let mr = modrinth.clone();
                let cf_client = cf.clone();
                let cf_key = cf_key.clone();
                let gv = game_version.clone();
                let ld = loader.clone();
                async move {
                    // P2-25: 本地安装的模组 (无 platform/project_id), 通过 internal_mod_id 反查
                    let (platform, project_id) = if let (Some(p), Some(pid)) =
                        (platform_opt.as_ref(), project_id_opt.as_ref())
                    {
                        if !p.is_empty() && !pid.is_empty() {
                            (p.clone(), pid.clone())
                        } else if let Some(slug) = &internal_mod_id_opt {
                            // 尝试在 Modrinth 查找
                            if let Ok(Some(detail)) = mr.find_by_slug(slug).await {
                                return build_update_info(
                                    mod_id,
                                    file_name,
                                    display_name,
                                    current_version,
                                    "modrinth".to_string(),
                                    detail.project_id,
                                    &mr,
                                    &cf_client,
                                    &cf_key,
                                    &gv,
                                    &ld,
                                )
                                .await;
                            }
                            return None;
                        } else {
                            return None;
                        }
                    } else if let Some(slug) = &internal_mod_id_opt {
                        if let Ok(Some(detail)) = mr.find_by_slug(slug).await {
                            return build_update_info(
                                mod_id,
                                file_name,
                                display_name,
                                current_version,
                                "modrinth".to_string(),
                                detail.project_id,
                                &mr,
                                &cf_client,
                                &cf_key,
                                &gv,
                                &ld,
                            )
                            .await;
                        }
                        return None;
                    } else {
                        return None;
                    };

                    build_update_info(
                        mod_id,
                        file_name,
                        display_name,
                        current_version,
                        platform,
                        project_id,
                        &mr,
                        &cf_client,
                        &cf_key,
                        &gv,
                        &ld,
                    )
                    .await
                }
            },
        )
        .buffer_unordered(5)
        .filter_map(|x| async move { x })
        .collect()
        .await;

    // 同一实例里同一个模组可能被重复入库 (如本地扫描 ID 与平台元数据 ID 不同),
    // 按 平台项目 ID / 显示名 去重, 避免更新列表条目数翻倍.
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let updates: Vec<ModUpdateInfo> = updates
        .into_iter()
        .filter(|u| {
            let key = if u.project_id.is_empty() {
                format!("name:{}", u.display_name.to_lowercase())
            } else {
                format!("{}:{}", u.platform.to_lowercase(), u.project_id)
            };
            seen.insert(key)
        })
        .collect();

    Ok(updates)
}

/// P2-16: 辅助函数 - 构建单个模组的更新信息
async fn build_update_info(
    mod_id: String,
    current_file_name: String,
    display_name: String,
    current_version: String,
    platform: String,
    project_id: String,
    modrinth: &ModrinthClient,
    curseforge: &CurseForgeClient,
    curseforge_key: &str,
    game_version: &Option<String>,
    loader: &Option<String>,
) -> Option<ModUpdateInfo> {
    let versions_result = match platform.to_lowercase().as_str() {
        "modrinth" => {
            modrinth
                .get_mod_versions(&project_id, game_version.as_deref(), loader.as_deref())
                .await
        }
        "curseforge" => {
            if curseforge_key.is_empty() {
                return None;
            }
            curseforge
                .get_mod_versions(curseforge_key, &project_id, game_version.as_deref(), loader.as_deref())
                .await
        }
        _ => return None,
    };

    if let Ok(versions) = versions_result {
        if let Some(latest) = versions.first() {
            let has_update = version_is_newer(&current_version, &latest.version_number);
            return Some(ModUpdateInfo {
                mod_id,
                display_name,
                current_version: current_version.clone(),
                latest_version: latest.version_number.clone(),
                has_update,
                platform: platform.clone(),
                project_id: project_id.clone(),
                download_url: latest.files.first().map(|f| f.download_url.clone()),
                file_name: latest.files.first().map(|f| f.file_name.clone()),
                current_file_name,
            });
        }
    }
    None
}

#[tauri::command]
pub async fn get_mod_version_dependencies(
    state: State<'_, ModPlatformState>,
    config_state: State<'_, crate::commands::config::AppState>,
    platform: String,
    project_id: String,
    version_id: String,
    game_version: Option<String>,
    loader: Option<String>,
) -> Result<Vec<crate::managers::mod_platform::ModDependency>, String> {
    let game_version = normalize_game_version(game_version);
    let versions = match platform.to_lowercase().as_str() {
        "modrinth" | "all" => {
            state
                .modrinth
                .get_mod_versions(&project_id, game_version.as_deref(), loader.as_deref())
                .await
        }
        "curseforge" => {
            // CurseForge 的依赖直接带在文件信息里, 无需再拉取依赖详情
            let key = curseforge_key(&config_state)?;
            let dependencies = state
                .curseforge
                .get_version_dependencies(
                    &key,
                    &project_id,
                    &version_id,
                    game_version.as_deref(),
                    loader.as_deref(),
                )
                .await
                .map_err(|e| match e {
                    PlatformError::RateLimited => "API 调用频率过高，请稍后再试".to_string(),
                    PlatformError::NotFound => "未找到该模组的依赖".to_string(),
                    other => other.to_string(),
                })?;
            return Ok(dependencies);
        }
        _ => return Err(format!("Unknown platform: {}", platform)),
    }
    .map_err(|e| match e {
        PlatformError::RateLimited => "API 调用频率过高，请稍后再试".to_string(),
        PlatformError::NotFound => "未找到该模组的版本".to_string(),
        other => other.to_string(),
    })?;

    let version = versions
        .iter()
        .find(|v| v.version_id == version_id)
        .or_else(|| versions.first())
        .ok_or("未找到指定版本")?;

    Ok(version.dependencies.clone())
}

#[tauri::command]
pub async fn install_local_mod(
    db_state: State<'_, crate::commands::database::DatabaseAppState>,
    file_path: String,
    instance_id: String,
) -> Result<serde_json::Value, String> {
    use crate::managers::mod_manager::ModManager;
    use crate::managers::mod_metadata::ModMetadata;
    use std::path::Path;

    let src_path = Path::new(&file_path);
    if !src_path.exists() {
        return Err(format!("文件不存在: {}", file_path));
    }

    // 未隔离版本归入全局实例

    let file_name = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("无法获取文件名")?
        .to_string();

    let metadata = ModMetadata::from_jar(src_path).ok();

    let mods_dir = ModManager::get_mods_dir(&instance_id);
    std::fs::create_dir_all(&mods_dir).map_err(|e| format!("创建目录失败: {}", e))?;

    let target_path = mods_dir.join(&file_name);
    if src_path != target_path {
        std::fs::copy(src_path, &target_path).map_err(|e| format!("复制文件失败: {}", e))?;
    }

    let mod_id = metadata
        .as_ref()
        .map(|m| m.mod_id.clone())
        .unwrap_or_else(|| {
            let stem = Path::new(&file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown_mod");
            format!("{}_{}", instance_id, stem.replace('.', "_"))
        });

    let internal_mod_id = metadata
        .as_ref()
        .map(|m| m.mod_id.clone())
        .unwrap_or_else(|| {
            let stem = Path::new(&file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown_mod");
            stem.replace('.', "_")
        });

    let display_name = metadata
        .as_ref()
        .map(|m| m.name.clone())
        .unwrap_or_else(|| file_name.clone());

    let mod_version = metadata
        .as_ref()
        .map(|m| m.version.clone())
        .unwrap_or_else(|| "unknown".to_string());

    let authors = metadata
        .as_ref()
        .map(|m| serde_json::to_string(&m.authors).unwrap_or_default());

    let description = metadata.as_ref().map(|m| m.description.clone());

    let mod_loader = metadata.as_ref().map(|m| format!("{:?}", m.mod_loader));

    let file_size = std::fs::metadata(&target_path)
        .map(|m| m.len() as i64)
        .unwrap_or(0);

    let now = chrono::Utc::now().to_rfc3339();

    let mod_data = serde_json::json!({
        "instance_id": instance_id,
        "mod_id": mod_id,
        "internal_mod_id": internal_mod_id,
        "file_name": file_name,
        "display_name": display_name,
        "version": mod_version,
        "authors": authors,
        "description": description,
        "file_size": file_size,
        "enabled": true,
        "mod_loader": mod_loader,
        "installed_at": now,
        "updated_at": now,
        "platform": null,
        "project_id": null,
        "version_id": null,
        "source_path": target_path.to_string_lossy().to_string(),
    });

    let db = db_state.database.lock();
    let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
    let conn = db_manager.get_connection().map_err(|e| e.to_string())?;
    let manager = ModManager::new(conn);

    manager
        .batch_save_mods(vec![mod_data.clone()])
        .map_err(|e: crate::managers::database::DatabaseError| e.to_string())?;

    // 清掉该模组旧的依赖记录, 避免依赖表随重复安装不断累积
    if metadata.is_some() {
        let _ = conn.execute(
            "DELETE FROM mod_dependencies WHERE mod_id = ?1",
            rusqlite::params![mod_id],
        );
    }

    if let Some(meta) = &metadata {
        if !meta.dependencies.is_empty() {
            let dep_infos: Vec<crate::managers::mod_manager::DependencyInfo> = meta
                .dependencies
                .iter()
                .map(|d| {
                    // 与平台安装路径保持一致, 支持 [1.2.3,2.0.0) 这类 Maven 区间
                    let match_mode = parse_version_match_mode(d.required_version.as_deref());
                    crate::managers::mod_manager::DependencyInfo {
                        mod_id: mod_id.clone(),
                        required_mod_id: d.mod_id.clone(),
                        required_version: d.required_version.clone(),
                        version_match_mode: match_mode,
                        is_optional: d.is_optional,
                    }
                })
                .collect();
            if !dep_infos.is_empty() {
                let _ = manager.batch_add_dependencies(dep_infos);
            }
        }

        let _ = manager.save_mod_version(&mod_id, &mod_version, &file_name, file_size);
    }

    Ok(mod_data)
}

/// 通用文件下载辅助函数: 下载 URL 内容到指定路径 (旧版, 无进度无哈希校验)
/// 保留作为简单场景的回退, 新代码应使用 download_with_progress
async fn download_file(url: &str, dest_path: &std::path::Path) -> Result<u64, String> {
    use std::io::Write;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("下载失败: {}", e))?;

    if !response.status().is_success() {
        return Err(format!("下载失败: HTTP {}", response.status()));
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("读取数据失败: {}", e))?;

    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;
    }

    let mut file = std::fs::File::create(dest_path).map_err(|e| format!("创建文件失败: {}", e))?;
    file.write_all(&bytes)
        .map_err(|e| format!("写入文件失败: {}", e))?;

    Ok(bytes.len() as u64)
}

/// 模组下载共用 HTTP 客户端: 复用连接池, 避免每个文件都重新建立 TCP/TLS 连接
fn mod_download_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: std::sync::OnceLock<Result<reqwest::Client, String>> =
        std::sync::OnceLock::new();
    match CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| e.to_string())
    }) {
        Ok(client) => Ok(client),
        Err(e) => Err(e.clone()),
    }
}

/// P2-20: 带进度反馈与哈希校验的流式下载
/// - 通过 app_handle 发送 `download_file_progress` 事件 (单文件粒度, 区别于整合包/依赖的整体进度)
/// - 支持 SHA1/SHA512 校验, 失败则删除文件并返回错误
/// - progress_event 可指定自定义事件名 (默认 "download_file_progress")
/// - 进度事件按 150ms 节流: 分片过密时高频 emit 会拖慢下载并卡住界面
async fn download_with_progress(
    app_handle: &tauri::AppHandle,
    url: &str,
    dest_path: &std::path::Path,
    file_name: &str,
    expected_sha1: Option<&str>,
    expected_sha512: Option<&str>,
    progress_event: Option<&str>,
) -> Result<u64, String> {
    use sha1::{Digest, Sha1};
    use sha2::{Digest as Sha2Digest, Sha512};
    use std::io::Write;

    if url.is_empty() {
        return Err("下载链接为空".to_string());
    }

    let client = mod_download_client()?;

    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("下载失败: {}", e))?;

    if !response.status().is_success() {
        return Err(format!("下载失败: HTTP {}", response.status()));
    }

    let total_size = response.content_length().unwrap_or(0);
    let mut stream = response.bytes_stream();

    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;
    }

    let mut file = std::fs::File::create(dest_path).map_err(|e| format!("创建文件失败: {}", e))?;
    let mut downloaded: u64 = 0;
    let mut sha1_hasher = Sha1::new();
    let mut sha512_hasher = Sha512::new();
    let event_name = progress_event.unwrap_or("download_file_progress");
    let mut last_emit: Option<std::time::Instant> = None;

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            let _ = std::fs::remove_file(dest_path);
            format!("下载失败: {}", e)
        })?;

        if let Err(e) = crate::managers::version_download::downloader::global_throttle()
            .wait_for_async(chunk.len(), None)
            .await
        {
            let _ = std::fs::remove_file(dest_path);
            return Err(format!("限速等待失败: {}", e));
        }

        downloaded += chunk.len() as u64;
        sha1_hasher.update(&chunk);
        sha512_hasher.update(&chunk);

        file.write_all(&chunk).map_err(|e| {
            let _ = std::fs::remove_file(dest_path);
            format!("写入文件失败: {}", e)
        })?;

        if total_size > 0 {
            let should_emit = last_emit
                .map(|t| t.elapsed() >= std::time::Duration::from_millis(150))
                .unwrap_or(true);
            if should_emit {
                last_emit = Some(std::time::Instant::now());
                let progress = (downloaded as f64 / total_size as f64 * 100.0) as u8;
                let _ = app_handle.emit(
                    event_name,
                    serde_json::json!({
                        "file_name": file_name,
                        "progress": progress,
                        "downloaded": downloaded,
                        "total": total_size,
                    }),
                );
            }
        }
    }

    // 补发一次 100%, 节流可能吞掉最后的分片事件
    if total_size > 0 {
        let _ = app_handle.emit(
            event_name,
            serde_json::json!({
                "file_name": file_name,
                "progress": 100u8,
                "downloaded": downloaded,
                "total": total_size,
            }),
        );
    }

    file.flush().map_err(|e| {
        let _ = std::fs::remove_file(dest_path);
        format!("刷新文件失败: {}", e)
    })?;

    // P2-31: 哈希校验
    let computed_sha1 = hex::encode(sha1_hasher.finalize());
    let computed_sha512 = hex::encode(sha512_hasher.finalize());

    if let Some(expected) = expected_sha1 {
        if !expected.is_empty() && computed_sha1.to_lowercase() != expected.to_lowercase() {
            let _ = std::fs::remove_file(dest_path);
            return Err(format!(
                "SHA1校验失败: 期望 {}，实际 {}",
                expected, computed_sha1
            ));
        }
    }

    if let Some(expected) = expected_sha512 {
        if !expected.is_empty() && computed_sha512.to_lowercase() != expected.to_lowercase() {
            let _ = std::fs::remove_file(dest_path);
            return Err(format!(
                "SHA512校验失败: 期望 {}，实际 {}",
                expected, computed_sha512
            ));
        }
    }

    Ok(downloaded)
}

/// 写入模组到数据库的通用辅助函数 (元数据解析 + 入库 + 依赖记录 + 版本历史)
/// P0-2/P0-3: import_modpack 和 install_mod_dependencies 复用此函数完成入库
fn register_mod_in_db(
    conn: &rusqlite::Connection,
    target_path: &std::path::Path,
    file_name: &str,
    instance_id: &str,
    platform: Option<&str>,
    project_id: Option<&str>,
    version_id: Option<&str>,
    logo_url: Option<&str>,
) -> Result<serde_json::Value, String> {
    use crate::managers::database::DatabaseError;
    use crate::managers::mod_manager::DependencyInfo;
    use crate::managers::mod_manager::ModManager;

    let metadata = ModMetadata::from_jar(target_path).ok();

    let mod_id = metadata
        .as_ref()
        .map(|m| m.mod_id.clone())
        .unwrap_or_else(|| {
            let stem = std::path::Path::new(file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown_mod");
            format!("{}_{}", instance_id, stem.replace('.', "_"))
        });

    let internal_mod_id = metadata
        .as_ref()
        .map(|m| m.mod_id.clone())
        .unwrap_or_else(|| {
            let stem = std::path::Path::new(file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown_mod");
            stem.replace('.', "_")
        });

    let display_name = metadata
        .as_ref()
        .map(|m| m.name.clone())
        .unwrap_or_else(|| file_name.to_string());

    let mod_version = metadata
        .as_ref()
        .map(|m| m.version.clone())
        .unwrap_or_else(|| "unknown".to_string());

    let authors = metadata
        .as_ref()
        .map(|m| serde_json::to_string(&m.authors).unwrap_or_default());

    let description = metadata.as_ref().map(|m| m.description.clone());

    let mod_loader = metadata.as_ref().map(|m| format!("{:?}", m.mod_loader));

    let file_size = std::fs::metadata(target_path)
        .map(|m| m.len() as i64)
        .unwrap_or(0);

    let now = chrono::Utc::now().to_rfc3339();

    let mod_data = serde_json::json!({
        "instance_id": instance_id,
        "mod_id": mod_id,
        "internal_mod_id": internal_mod_id,
        "file_name": file_name,
        "display_name": display_name,
        "version": mod_version,
        "authors": authors,
        "description": description,
        "file_size": file_size,
        "enabled": true,
        "mod_loader": mod_loader,
        "installed_at": now,
        "updated_at": now,
        "platform": platform,
        "project_id": project_id,
        "version_id": version_id,
        "source_path": target_path.to_string_lossy().to_string(),
        "logo_url": logo_url,
    });

    let manager = ModManager::new(conn);
    manager
        .batch_save_mods(vec![mod_data.clone()])
        .map_err(|e: DatabaseError| e.to_string())?;

    // 重新注册同一模组时先清掉它旧的依赖记录,
    // 否则依赖表会不断累积过期条目, 依赖检测列表越来越长.
    if metadata.is_some() {
        let _ = conn.execute(
            "DELETE FROM mod_dependencies WHERE mod_id = ?1",
            rusqlite::params![mod_id],
        );
    }

    if let Some(meta) = &metadata {
        if !meta.dependencies.is_empty() {
            let dep_infos: Vec<DependencyInfo> = meta
                .dependencies
                .iter()
                .map(|d| {
                    let match_mode = parse_version_match_mode(d.required_version.as_deref());
                    DependencyInfo {
                        mod_id: mod_id.clone(),
                        required_mod_id: d.mod_id.clone(),
                        required_version: d.required_version.clone(),
                        version_match_mode: match_mode,
                        is_optional: d.is_optional,
                    }
                })
                .collect();
            if !dep_infos.is_empty() {
                let _ = manager.batch_add_dependencies(dep_infos);
            }
        }

        let _ = manager.save_mod_version(&mod_id, &mod_version, file_name, file_size);
    }

    Ok(mod_data)
}

/// P2-22: 完整的 Fabric 版本范围语法解析
/// 支持: "1.0.0" (exact), ">=1.0.0" (min), ">1.0.0" (min exclusive),
///       "<=2.0.0" (max), "<2.0.0" (max exclusive), "[1.0,2.0)" (range),
///       "[1.0,)" (min only), "(,2.0]" (max only), "^1.0.0" (compatible),
///       "*" / 任意 (any)
fn parse_version_match_mode(version: Option<&str>) -> String {
    match version {
        Some(v) if v.starts_with('[') || v.starts_with('(') => "range".to_string(),
        Some(v) if v.starts_with('=') => "exact".to_string(),
        Some(v) if v.starts_with('^') => "compatible".to_string(),
        Some(v) if v.starts_with('>') => "min".to_string(),
        Some(v) if v.starts_with('<') => "max".to_string(),
        Some(v) if v == "*" || v.is_empty() => "any".to_string(),
        Some(_) => "exact".to_string(),
        None => "any".to_string(),
    }
}

/// 下载并入库模组的完整流程 (整合包导入/依赖安装复用)
/// 整合 install_mod 的核心逻辑: 下载 + 哈希校验 + 元数据解析 + 入库 + 依赖记录 + 版本历史
async fn download_and_register_mod(
    app_handle: &tauri::AppHandle,
    db_conn: &rusqlite::Connection,
    mods_dir: &std::path::Path,
    download_url: &str,
    file_name: &str,
    instance_id: &str,
    platform: Option<&str>,
    project_id: Option<&str>,
    version_id: Option<&str>,
    expected_sha1: Option<&str>,
    expected_sha512: Option<&str>,
    logo_url: Option<&str>,
    progress_event: Option<&str>,
) -> Result<serde_json::Value, String> {
    let target_path = mods_dir.join(file_name);

    // 路径安全检查: 规范化后比较, 避免 Windows \\?\ 前缀不一致导致误判
    let canonical_mods_dir = mods_dir
        .canonicalize()
        .map_err(|e| format!("规范化路径失败: {}", e))?;
    let file_name_path = std::path::Path::new(file_name);
    if file_name_path.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir | std::path::Component::RootDir
        )
    }) {
        return Err("非法文件路径".to_string());
    }
    let canonical_target = canonical_mods_dir.join(file_name);
    if !canonical_target.starts_with(&canonical_mods_dir) {
        return Err("非法文件路径".to_string());
    }

    if target_path.exists() {
        return Err(format!("文件已存在: {}", file_name));
    }

    download_with_progress(
        app_handle,
        download_url,
        &target_path,
        file_name,
        expected_sha1,
        expected_sha512,
        progress_event,
    )
    .await?;

    register_mod_in_db(
        db_conn,
        &target_path,
        file_name,
        instance_id,
        platform,
        project_id,
        version_id,
        logo_url,
    )
}

/// 整合包导入进度事件
/// stage: downloading (下载) / registering (入库) / extracting (解压覆盖) / completed (完成)
fn emit_modpack_progress(
    app_handle: &tauri::AppHandle,
    stage: &str,
    current: usize,
    total: usize,
    current_file: &str,
) {
    let _ = app_handle.emit(
        "modpack_import_progress",
        serde_json::json!({
            "stage": stage,
            "current": current,
            "total": total,
            "current_file": current_file,
            "status": stage,
        }),
    );
}

/// 导入整合包 (.zip)
/// 仅支持 Modrinth (modrinth.index.json) 格式
/// P0-2: 下载后解析元数据 + 入库
/// P1-6: 并发下载 + 重试; P2-30: 读取 manifest 元数据返回; P2-31: SHA1/SHA512 校验
/// P2-32: include_optional 控制是否安装可选模组
#[tauri::command]
pub async fn import_modpack(
    app_handle: tauri::AppHandle,
    _state: State<'_, ModPlatformState>,
    db_state: State<'_, crate::commands::database::DatabaseAppState>,
    file_path: String,
    instance_id: String,
    include_optional: Option<bool>,
) -> Result<serde_json::Value, String> {
    use crate::managers::mod_manager::ModManager;
    use futures_util::stream::{self, StreamExt};
    use std::io::Read;
    use zip::ZipArchive;

    let include_opt = include_optional.unwrap_or(false);
    crate::utils::validate_instance_id(&instance_id)?;

    // 未隔离版本归入全局实例

    let zip_path = std::path::Path::new(&file_path);
    if !zip_path.exists() {
        return Err(format!("文件不存在: {}", file_path));
    }

    let file = std::fs::File::open(zip_path).map_err(|e| format!("打开文件失败: {}", e))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("读取 ZIP 失败: {}", e))?;

    // 解析整合包清单 (仅 Modrinth 格式)
    let mut modrinth_index: Option<serde_json::Value> = None;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取 ZIP 条目失败: {}", e))?;
        let name = entry.name().to_string();
        if name == "modrinth.index.json" {
            let mut content = String::new();
            entry
                .read_to_string(&mut content)
                .map_err(|e| format!("读取 modrinth.index.json 失败: {}", e))?;
            modrinth_index = serde_json::from_str(&content).ok();
        }
    }

    let mods_dir = ModManager::get_mods_dir(&instance_id);
    std::fs::create_dir_all(&mods_dir).map_err(|e| format!("创建 mods 目录失败: {}", e))?;

    // 实例根目录 (overrides 解压目标)
    // 全局实例对应游戏实际目录 (<gameDir>), 隔离版本对应 ZTY/instances/<id>
    let instance_dir = if instance_id == "global" {
        crate::utils::configured_game_dir()
    } else {
        crate::utils::ensure_instance_data_dir(&instance_id)
    };
    std::fs::create_dir_all(&instance_dir).map_err(|e| format!("创建实例目录失败: {}", e))?;

    // P2-30: 读取整合包元数据 (游戏版本 + 加载器), 供前端提示安装/切换
    let mut manifest_meta: serde_json::Value = serde_json::json!({});

    // 下载任务定义
    struct DownloadTask {
        url: String,
        file_name: String,
        dest: std::path::PathBuf,
        project_id: Option<String>,
        version_id: Option<String>,
        sha1: Option<String>,
        sha512: Option<String>,
        required: bool,
    }

    let mut download_tasks: Vec<DownloadTask> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    if let Some(index) = &modrinth_index {
        // Modrinth 整合包
        // P2-30: 提取游戏版本与加载器信息
        let deps = &index["dependencies"];
        let mc_version = deps["minecraft"].as_str().unwrap_or("").to_string();
        let mut loaders: Vec<String> = Vec::new();
        for key in ["fabric-loader", "forge", "neoforge", "quilt-loader"] {
            if let Some(v) = deps[key].as_str() {
                let loader_name = match key {
                    "fabric-loader" => format!("fabric-{}", v),
                    "quilt-loader" => format!("quilt-{}", v),
                    _ => format!("{}-{}", key, v),
                };
                loaders.push(loader_name);
            }
        }
        manifest_meta = serde_json::json!({
            "format": "modrinth",
            "minecraft_version": mc_version,
            "mod_loaders": loaders,
            "name": index["name"].as_str().unwrap_or(""),
            "version": index["versionId"].as_str().unwrap_or(""),
        });

        let files = index["files"]
            .as_array()
            .ok_or("modrinth.index.json 缺少 files 数组")?;
        for f in files {
            let path = f["path"].as_str().unwrap_or("");
            let downloads = f["downloads"].as_array();
            if path.is_empty() {
                continue;
            }

            // P2-32: Modrinth 的 env 字段判断 client/server 必需性, 资源类文件默认安装
            // Modrinth 整合包的 files 没有 required 字段, 用 env.client 判断
            let env_required = f["env"]["client"]
                .as_str()
                .map(|s| s == "required" || s == "optional")
                .unwrap_or(true);

            let url = downloads
                .and_then(|arr| arr.first())
                .and_then(|u| u.as_str())
                .unwrap_or("");
            if url.is_empty() {
                errors.push(format!("缺少下载链接: {}", path));
                continue;
            }

            // path 为相对实例根的路径 (如 "mods/foo.jar"), 拒绝绝对路径与 .. 遍历
            let path_obj = std::path::Path::new(path);
            if path_obj.is_absolute() || path.contains("..") {
                errors.push(format!("非法路径被拒绝: {}", path));
                continue;
            }
            let dest = instance_dir.join(path);

            // P2-31: Modrinth 提供 sha1/sha512
            let sha1 = f["hashes"]["sha1"].as_str().map(|s| s.to_string());
            let sha512 = f["hashes"]["sha512"].as_str().map(|s| s.to_string());
            let file_size = f["fileSize"].as_u64().unwrap_or(0);

            // 仅 mods/ 目录下的 .jar 需要入库
            let is_mod = path.starts_with("mods/") && path.ends_with(".jar");
            let file_name = path_obj
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown")
                .to_string();

            download_tasks.push(DownloadTask {
                url: url.to_string(),
                file_name: file_name.clone(),
                dest: dest.clone(),
                project_id: None, // Modrinth 整合包不直接提供 project_id 映射
                version_id: None,
                sha1,
                sha512,
                required: env_required,
            });

            // 标记是否需要入库 (仅 mods/*.jar)
            let _ = is_mod; // 通过后续 dest 路径判断
            let _ = file_size;
        }
    } else {
        return Err(
            "无法识别的整合包格式: 未找到 modrinth.index.json (仅支持 Modrinth 格式)".to_string(),
        );
    }

    // P1-6: 并发下载 (5 并发) + 单文件失败重试 2 次
    let total_tasks = download_tasks.len();
    let mods_dir_clone = mods_dir.clone();
    let app_handle_clone = app_handle.clone();
    // 进度按「已完成数」上报: 若按「已开始数」上报, 并发窗口内进度会提前跳到总数,
    // 界面会表现为卡在最后一个文件上 (实际是尾部几个并发任务还在下载).
    let completed_downloads = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let download_results: Vec<(usize, Result<u64, String>, DownloadTask)> =
        stream::iter(download_tasks.into_iter().enumerate())
            .map(|(idx, task)| {
                let app_h = app_handle_clone.clone();
                let mods_d = mods_dir_clone.clone();
                let completed = completed_downloads.clone();
                async move {
                    // 跳过已存在的文件
                    if task.dest.exists() {
                        let done = completed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                        emit_modpack_progress(
                            &app_h,
                            "downloading",
                            done,
                            total_tasks,
                            &task.file_name,
                        );
                        return (idx, Ok(0), task);
                    }

                    // 路径安全检查: 规范化后比较, 避免 Windows \\?\ 前缀不一致导致误判
                    if let Ok(canonical_mods) = mods_d.canonicalize() {
                        let dest_file_name = task.dest.file_name();
                        let canonical_dest = match dest_file_name {
                            Some(name) => canonical_mods.join(name),
                            None => task.dest.clone(),
                        };
                        if !canonical_dest.starts_with(&canonical_mods) {
                            let done =
                                completed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                            emit_modpack_progress(
                                &app_h,
                                "downloading",
                                done,
                                total_tasks,
                                &task.file_name,
                            );
                            return (idx, Err("非法文件路径".to_string()), task);
                        }
                    }

                    // P1-6: 重试 2 次
                    let mut last_result: Result<u64, String> = Err("下载未开始".to_string());
                    for attempt in 0..3u8 {
                        last_result = download_with_progress(
                            &app_h,
                            &task.url,
                            &task.dest,
                            &task.file_name,
                            task.sha1.as_deref(),
                            task.sha512.as_deref(),
                            Some("modpack_file_download_progress"),
                        )
                        .await;

                        if last_result.is_ok() {
                            break;
                        }
                        // 删除可能的残留文件
                        let _ = std::fs::remove_file(&task.dest);
                        if attempt < 2 {
                            tokio::time::sleep(std::time::Duration::from_millis(
                                500 * (attempt as u64 + 1),
                            ))
                            .await;
                        }
                    }

                    let done = completed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    emit_modpack_progress(
                        &app_h,
                        "downloading",
                        done,
                        total_tasks,
                        &task.file_name,
                    );
                    (idx, last_result, task)
                }
            })
            .buffer_unordered(5)
            .collect()
            .await;

    // P0-2: 入库 (顺序, 避免 SQLite 写锁竞争)
    let mut mods_installed: u64 = 0;
    let mut downloaded_jars: Vec<(std::path::PathBuf, String, Option<String>, Option<String>)> =
        Vec::new();

    for (_, result, task) in download_results {
        match result {
            Ok(_) => {
                mods_installed += 1;
                // 仅 mods/ 目录下的 .jar 需要入库
                let is_mod_jar = task.dest.to_string_lossy().contains("mods/")
                    && task.dest.extension().map(|e| e == "jar").unwrap_or(false);
                if is_mod_jar {
                    downloaded_jars.push((
                        task.dest,
                        task.file_name,
                        task.project_id,
                        task.version_id,
                    ));
                }
            }
            Err(e) => {
                if task.required {
                    errors.push(format!("下载失败 {}: {}", task.file_name, e));
                }
            }
        }
    }

    // P0-2: 批量入库
    // Modrinth 整合包的 mod 来自 Modrinth (尽管 modrinth.index.json 不直接带 project_id,
    // 但下载链接来自 Modrinth CDN, 后续可通过 find_by_slug 补全)
    let import_platform: Option<&str> = Some("modrinth");
    let total_jars = downloaded_jars.len();
    if total_jars > 0 {
        emit_modpack_progress(&app_handle, "registering", 0, total_jars, "");
    }
    {
        let db = db_state.database.lock();
        let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
        let conn = db_manager.get_connection().map_err(|e| e.to_string())?;
        // 整批入库放在单个事务里: 逐个 mod 提交会让每个 mod 触发一次 fsync,
        // 模组数量多时尾部会明显卡顿 ("最后一个很慢")
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        for (i, (jar_path, file_name, project_id, version_id)) in downloaded_jars.iter().enumerate()
        {
            if let Err(e) = register_mod_in_db(
                &tx,
                jar_path,
                file_name,
                &instance_id,
                import_platform,
                project_id.as_deref(),
                version_id.as_deref(),
                None, // logo_url 后续通过 get_installed_mod_logos 补全
            ) {
                tracing::warn!("入库失败 {}: {}", file_name, e);
                errors.push(format!("入库失败 {}: {}", file_name, e));
            }
            if (i + 1) % 20 == 0 || i + 1 == total_jars {
                emit_modpack_progress(&app_handle, "registering", i + 1, total_jars, file_name);
            }
        }
        if let Err(e) = tx.commit() {
            errors.push(format!("模组信息写入数据库失败: {}", e));
        }
    }

    // 解压 overrides/ (与 client-overrides/) 到实例目录
    // 先收集待解压条目, 便于上报解压进度; 否则文件较多时会长时间无任何反馈
    if archive.len() > MAX_MODPACK_ENTRIES {
        return Err(format!(
            "整合包条目数量 {} 超过上限 {}，已拒绝解压",
            archive.len(),
            MAX_MODPACK_ENTRIES
        ));
    }
    let mut override_indices: Vec<usize> = Vec::new();
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("读取 ZIP 条目失败: {}", e))?;
        let name = entry.name();
        if name.ends_with('/') {
            continue;
        }
        if name.starts_with("overrides/") || name.starts_with("client-overrides/") {
            override_indices.push(i);
        }
    }

    let total_overrides = override_indices.len();
    if total_overrides > 0 {
        emit_modpack_progress(&app_handle, "extracting", 0, total_overrides, "");
    }

    let mut extracted_files: Vec<std::path::PathBuf> = Vec::new();
    let mut total_extracted_bytes: u64 = 0;
    let extract_result: Result<(), String> = (|| {
        for (n, i) in override_indices.iter().enumerate() {
            let mut entry = archive
                .by_index(*i)
                .map_err(|e| format!("读取 ZIP 条目失败: {}", e))?;
            let enclosed = match entry.enclosed_name() {
                Some(path) => path,
                None => {
                    errors.push(format!("跳过非法路径条目: {}", entry.name()));
                    continue;
                }
            };
            let rel_path = if let Ok(rel) = enclosed.strip_prefix("overrides") {
                rel.to_path_buf()
            } else if let Ok(rel) = enclosed.strip_prefix("client-overrides") {
                rel.to_path_buf()
            } else {
                continue;
            };
            if rel_path.as_os_str().is_empty() {
                continue;
            }
            ensure_parent_dirs_within(&instance_dir, &rel_path)?;
            let dest = instance_dir.join(&rel_path);
            let safe_dest = crate::utils::security::validate_path_within(&instance_dir, &dest)
                .map_err(|e| format!("路径越界: {}", e))?;
            let remaining = MAX_MODPACK_EXTRACT_BYTES.saturating_sub(total_extracted_bytes);
            let mut out_file =
                std::fs::File::create(&safe_dest).map_err(|e| format!("创建文件失败: {}", e))?;
            let copied = std::io::copy(&mut (&mut entry).take(remaining + 1), &mut out_file)
                .map_err(|e| format!("写入文件失败: {}", e))?;
            if copied > remaining {
                drop(out_file);
                let _ = std::fs::remove_file(&safe_dest);
                return Err(format!(
                    "整合包 overrides 解压总大小超过 {} MB 上限，已中止",
                    MAX_MODPACK_EXTRACT_BYTES / (1024 * 1024)
                ));
            }
            total_extracted_bytes += copied;
            extracted_files.push(safe_dest);
            if (n + 1) % 25 == 0 || n + 1 == total_overrides {
                emit_modpack_progress(&app_handle, "extracting", n + 1, total_overrides, &rel_path.to_string_lossy());
            }
        }
        Ok(())
    })();
    if let Err(e) = extract_result {
        for path in extracted_files.iter().rev() {
            let _ = std::fs::remove_file(path);
        }
        return Err(e);
    }
    let overrides_extracted = extracted_files.len() as u64;

    emit_modpack_progress(&app_handle, "completed", 0, 0, "");

    Ok(serde_json::json!({
        "mods_installed": mods_installed,
        "overrides_extracted": overrides_extracted,
        "errors": errors,
        "manifest_meta": manifest_meta,
    }))
}

/// 安装模组依赖
/// 若提供 platform 与 project_id, 则按其拉取版本依赖; 否则从数据库回查
/// P0-3: 下载后解析元数据 + 入库; P0-4: 传入 game_version/loader 避免装错版本
/// P1-13: include_optional 控制是否安装可选依赖; P2-15: selected_versions 支持指定版本
/// P2-18: 进度显示依赖名称而非 project_id
#[tauri::command]
pub async fn install_mod_dependencies(
    app_handle: tauri::AppHandle,
    state: State<'_, ModPlatformState>,
    config_state: State<'_, crate::commands::config::AppState>,
    db_state: State<'_, crate::commands::database::DatabaseAppState>,
    mod_id: String,
    instance_id: String,
    platform: Option<String>,
    project_id: Option<String>,
    game_version: Option<String>,
    loader: Option<String>,
    include_optional: Option<bool>,
    selected_versions: Option<std::collections::HashMap<String, String>>,
) -> Result<serde_json::Value, String> {
    use crate::managers::mod_manager::ModManager;
    use futures_util::stream::{self, StreamExt};

    let include_opt = include_optional.unwrap_or(false);
    crate::utils::validate_instance_id(&instance_id)?;
    let game_version = normalize_game_version(game_version);

    // 未隔离版本归入全局实例 (依赖也写入游戏实际读取的目录)

    // 回查数据库补全 platform/project_id/version_id
    let (platform_str, project_id_str, version_id_str): (String, String, Option<String>) = {
        let db = db_state.database.lock();
        let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
        let conn = db_manager.get_connection().map_err(|e| e.to_string())?;

        let row = conn
            .query_row(
                "SELECT platform, project_id, version_id FROM mods WHERE mod_id = ?1 AND instance_id = ?2",
                rusqlite::params![mod_id, instance_id],
                |row| Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                )),
            )
            .ok();

        let p = platform
            .clone()
            .or_else(|| row.as_ref().and_then(|r| r.0.clone()))
            .unwrap_or_default();
        let pid = project_id
            .clone()
            .or_else(|| row.as_ref().and_then(|r| r.1.clone()))
            .unwrap_or_default();
        let vid = row.and_then(|r| r.2);

        // 本地扫描/手动导入的模组没有 platform/project_id,
        // 退回到其它实例中同名模组的平台信息 (同一个 jar 之前从平台安装过)。
        if p.trim().is_empty() || pid.trim().is_empty() {
            let fallback = conn
                .query_row(
                    "SELECT platform, project_id, version_id FROM mods
                     WHERE (mod_id = ?1 OR internal_mod_id = ?1)
                       AND platform IS NOT NULL AND TRIM(platform) <> ''
                       AND project_id IS NOT NULL AND TRIM(project_id) <> ''
                     ORDER BY (instance_id = ?2) DESC, updated_at DESC
                     LIMIT 1",
                    rusqlite::params![mod_id, instance_id],
                    |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, Option<String>>(2)?,
                        ))
                    },
                )
                .ok();
            if let Some((fp, fpid, fvid)) = fallback {
                (
                    fp.unwrap_or_default(),
                    fpid.unwrap_or_default(),
                    vid.or(fvid),
                )
            } else {
                (p, pid, vid)
            }
        } else {
            (p, pid, vid)
        }
    };

    if platform_str.is_empty() || project_id_str.is_empty() {
        return Err(format!(
            "无法自动获取依赖：模组 {} 缺少来源平台信息（可能是从本地文件导入的）",
            mod_id
        ));
    }

    // P0-4: 传入 game_version 和 loader 过滤, 避免取到不兼容版本
    let versions_result = match platform_str.to_lowercase().as_str() {
        "modrinth" => {
            state
                .modrinth
                .get_mod_versions(&project_id_str, game_version.as_deref(), loader.as_deref())
                .await
        }
        "curseforge" => {
            let key = curseforge_key(&config_state)?;
            state
                .curseforge
                .get_mod_versions(&key, &project_id_str, game_version.as_deref(), loader.as_deref())
                .await
        }
        _ => return Err(format!("未知平台: {}", platform_str)),
    }
    .map_err(|e| match e {
        PlatformError::RateLimited => "API 调用频率过高，请稍后再试".to_string(),
        PlatformError::NotFound => "未找到该模组的版本".to_string(),
        other => other.to_string(),
    })?;

    let version = if let Some(vid) = &version_id_str {
        versions_result.iter().find(|v| v.version_id == *vid)
    } else {
        None
    }
    .or_else(|| versions_result.first())
    .ok_or("未找到指定版本")?;

    // P1-13: 根据 include_optional 决定是否包含 optional 依赖
    // required/embedded_library 总是安装; optional 仅在 include_optional=true 时安装
    let deps_to_install: Vec<&crate::managers::mod_platform::ModDependency> = version
        .dependencies
        .iter()
        .filter(|d| {
            match d.dependency_type.as_str() {
                "required" | "embedded_library" => true,
                "optional" | "include" => include_opt,
                _ => false, // 跳过 tool/incompatible/unknown
            }
        })
        .collect();

    let total = deps_to_install.len();
    let mut installed: u64 = 0;
    let mut failed: u64 = 0;
    let mut skipped: u64 = 0;
    let mut details: Vec<serde_json::Value> = Vec::new();

    let mods_dir = ModManager::get_mods_dir(&instance_id);
    std::fs::create_dir_all(&mods_dir).map_err(|e| format!("创建 mods 目录失败: {}", e))?;

    // P2-18: 预查依赖项目名称, 用于进度显示
    let mut name_map: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for dep in &deps_to_install {
        if let Some(pid) = &dep.project_id {
            if !pid.is_empty() && !name_map.contains_key(pid) {
                let name = match platform_str.to_lowercase().as_str() {
                    "modrinth" => state.modrinth.get_mod(pid).await.ok().map(|d| d.name),
                    "curseforge" => {
                        let key = curseforge_key(&config_state)?;
                        state.curseforge.get_mod(&key, pid).await.ok().map(|d| d.name)
                    }
                    _ => None,
                };
                if let Some(n) = name {
                    name_map.insert(pid.clone(), n);
                }
            }
        }
    }

    // 收集下载任务 (依赖项目 ID, 依赖名称, 文件信息)
    struct DepTask {
        dep_pid: String,
        dep_name: String,
        url: String,
        file_name: String,
        version_id: String,
        sha1: Option<String>,
        sha512: Option<String>,
    }

    let mut dep_tasks: Vec<DepTask> = Vec::new();

    for (i, dep) in deps_to_install.iter().enumerate() {
        let dep_pid = match &dep.project_id {
            Some(p) if !p.is_empty() => p.clone(),
            _ => {
                skipped += 1;
                details.push(serde_json::json!({
                    "current_dep": dep.dependency_type.clone(),
                    "dep_name": dep.dependency_type.clone(),
                    "status": "skipped",
                    "reason": "依赖缺少 project_id",
                }));
                continue;
            }
        };

        let dep_name = name_map
            .get(&dep_pid)
            .cloned()
            .unwrap_or_else(|| dep_pid.clone());

        let _ = app_handle.emit(
            "dependency_install_progress",
            serde_json::json!({
                "current": i + 1,
                "total": total,
                "current_dep": dep_name,
                "status": "resolving",
            }),
        );

        // P0-4: 传入 game_version/loader 拉取兼容版本
        let dep_versions = match platform_str.to_lowercase().as_str() {
            "modrinth" => {
                state
                    .modrinth
                    .get_mod_versions(&dep_pid, game_version.as_deref(), loader.as_deref())
                    .await
            }
            "curseforge" => {
                let key = curseforge_key(&config_state)?;
                state
                    .curseforge
                    .get_mod_versions(&key, &dep_pid, game_version.as_deref(), loader.as_deref())
                    .await
            }
            _ => unreachable!(),
        };

        match dep_versions {
            Ok(vers) if !vers.is_empty() => {
                // P2-15: 优先使用用户选择的版本
                let selected = selected_versions.as_ref().and_then(|m| m.get(&dep_pid));
                let chosen = if let Some(vid) = selected {
                    vers.iter().find(|v| v.version_id == *vid)
                } else {
                    None
                }
                .or_else(|| vers.first());

                if let Some(latest) = chosen {
                    if let Some(file_info) = latest.files.first() {
                        let url = &file_info.download_url;
                        let fname = &file_info.file_name;
                        if url.is_empty() || fname.is_empty() {
                            failed += 1;
                            details.push(serde_json::json!({
                                "current_dep": dep_name,
                                "status": "failed",
                                "reason": "缺少下载链接",
                            }));
                            continue;
                        }
                        dep_tasks.push(DepTask {
                            dep_pid: dep_pid.clone(),
                            dep_name: dep_name.clone(),
                            url: url.clone(),
                            file_name: fname.clone(),
                            version_id: latest.version_id.clone(),
                            sha1: file_info.sha1.clone(),
                            sha512: file_info.sha512.clone(),
                        });
                    } else {
                        failed += 1;
                        details.push(serde_json::json!({
                            "current_dep": dep_name,
                            "status": "failed",
                            "reason": "无可用文件",
                        }));
                    }
                } else {
                    failed += 1;
                    details.push(serde_json::json!({
                        "current_dep": dep_name,
                        "status": "failed",
                        "reason": "无可用版本",
                    }));
                }
            }
            Ok(_) => {
                failed += 1;
                details.push(serde_json::json!({
                    "current_dep": dep_name,
                    "status": "failed",
                    "reason": "无可用版本",
                }));
            }
            Err(e) => {
                failed += 1;
                details.push(serde_json::json!({
                    "current_dep": dep_name,
                    "status": "failed",
                    "reason": e.to_string(),
                }));
            }
        }
    }

    // P1-6: 并发下载依赖 (5 并发) + 重试 2 次
    let total_tasks = dep_tasks.len();
    let app_handle_clone = app_handle.clone();

    let download_results: Vec<(Result<u64, String>, DepTask)> = stream::iter(dep_tasks.into_iter())
        .enumerate()
        .map(|(idx, task)| {
            let app_h = app_handle_clone.clone();
            let mods_d = mods_dir.clone();
            async move {
                let _ = app_h.emit(
                    "dependency_install_progress",
                    serde_json::json!({
                        "current": idx + 1,
                        "total": total_tasks,
                        "current_dep": task.dep_name.clone(),
                        "status": "installing",
                    }),
                );

                let target_path = mods_d.join(&task.file_name);
                if target_path.exists() {
                    return (Ok(0), task);
                }

                // 重试 2 次
                let mut last_err = String::new();
                for attempt in 0..3u8 {
                    let result = download_with_progress(
                        &app_h,
                        &task.url,
                        &target_path,
                        &task.file_name,
                        task.sha1.as_deref(),
                        task.sha512.as_deref(),
                        Some("dependency_file_download_progress"),
                    )
                    .await;

                    match result {
                        Ok(size) => return (Ok(size), task),
                        Err(e) => {
                            last_err = e;
                            let _ = std::fs::remove_file(&target_path);
                            if attempt < 2 {
                                tokio::time::sleep(std::time::Duration::from_millis(
                                    500 * (attempt as u64 + 1),
                                ))
                                .await;
                            }
                        }
                    }
                }
                (Err(last_err), task)
            }
        })
        .buffer_unordered(5)
        .collect()
        .await;

    // P0-3: 入库 + 收集结果
    for (result, task) in download_results {
        match result {
            Ok(_) => {
                // 跳过已存在的
                let target_path = mods_dir.join(&task.file_name);
                if !target_path.exists() {
                    skipped += 1;
                    details.push(serde_json::json!({
                        "current_dep": task.dep_name,
                        "status": "skipped",
                        "reason": "文件已存在",
                    }));
                    continue;
                }
                // P0-3: 入库
                let register_result = {
                    let db = db_state.database.lock();
                    let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
                    let conn = db_manager.get_connection().map_err(|e| e.to_string())?;
                    register_mod_in_db(
                        conn,
                        &target_path,
                        &task.file_name,
                        &instance_id,
                        Some(&platform_str),
                        Some(&task.dep_pid),
                        Some(&task.version_id),
                        None,
                    )
                };
                match register_result {
                    Ok(_) => {
                        installed += 1;
                        details.push(serde_json::json!({
                            "current_dep": task.dep_name,
                            "status": "installed",
                            "file": task.file_name,
                        }));
                    }
                    Err(e) => {
                        failed += 1;
                        details.push(serde_json::json!({
                            "current_dep": task.dep_name,
                            "status": "failed",
                            "reason": format!("入库失败: {}", e),
                        }));
                    }
                }
            }
            Err(e) => {
                failed += 1;
                details.push(serde_json::json!({
                    "current_dep": task.dep_name,
                    "status": "failed",
                    "reason": e,
                }));
            }
        }
    }

    Ok(serde_json::json!({
        "installed": installed,
        "failed": failed,
        "skipped": skipped,
        "details": details,
    }))
}

#[tauri::command]
pub async fn resolve_local_mod_platform(
    state: State<'_, ModPlatformState>,
    config_state: State<'_, crate::commands::config::AppState>,
    db_state: State<'_, crate::commands::database::DatabaseAppState>,
    instance_id: String,
    mod_id: String,
) -> Result<Option<serde_json::Value>, String> {
    use crate::managers::mod_manager::ModManager;
    use crate::managers::mod_platform::SearchParams;

    // 读取该模组的内部 ID / 显示名, 用于在各平台反查项目
    let (internal_mod_id, display_name) = {
        let db = db_state.database.lock();
        let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
        let conn = db_manager.get_connection().map_err(|e| e.to_string())?;
        let manager = ModManager::new(conn);
        let mods = manager.get_all_mods().map_err(|e| e.to_string())?;
        let row = mods.iter().find(|m| {
            m["instance_id"].as_str() == Some(instance_id.as_str())
                && m["mod_id"].as_str() == Some(mod_id.as_str())
        });
        match row {
            Some(m) => (
                m["internal_mod_id"].as_str().unwrap_or("").to_string(),
                m["display_name"].as_str().unwrap_or("").to_string(),
            ),
            None => return Ok(None),
        }
    };

    if internal_mod_id.is_empty() && display_name.is_empty() {
        return Ok(None);
    }

    // CurseForge 搜索需要用户配置的 API Key, 未配置时跳过该源
    let curseforge_key = config_state
        .config_manager
        .get_config()
        .ok()
        .map(|c| c.download.curseforge_api_key.trim().to_string())
        .unwrap_or_default();

    // 依次按 模组 ID / 显示名 在启动器支持的所有模组平台搜索
    // (Modrinth / CurseForge / MC百科), 只接受 slug 或名称精确匹配, 避免关联到错误项目.
    let mut matched: Option<(String, String, String, Option<String>, String)> = None;
    'outer: for query in [internal_mod_id.as_str(), display_name.as_str()] {
        let query = query.trim();
        if query.is_empty() {
            continue;
        }
        let params = SearchParams {
            query: query.to_string(),
            limit: 5,
            ..Default::default()
        };
        for platform in ["modrinth", "curseforge", "mcmod"] {
            let results = match platform {
                "modrinth" => state.modrinth.search_mods(&params).await,
                "curseforge" => {
                    if curseforge_key.is_empty() {
                        continue;
                    }
                    state.curseforge.search_mods(&curseforge_key, &params).await
                }
                _ => state.mcmod.search_mods(&params).await,
            };
            let Ok(results) = results else {
                continue;
            };
            if let Some(f) = match_local_mod_result(&results, &internal_mod_id, &display_name) {
                matched = Some((
                    platform.to_string(),
                    f.project_id.clone(),
                    f.name.clone(),
                    f.logo_url.clone(),
                    f.slug.clone(),
                ));
                break 'outer;
            }
        }
    }

    let Some((platform, project_id, name, logo_url, slug)) = matched else {
        return Ok(None);
    };

    // 写回数据库, 后续更新检查/图标加载即可复用平台信息
    {
        let db = db_state.database.lock();
        if let Some(db_manager) = db.as_ref() {
            if let Ok(conn) = db_manager.get_connection() {
                let _ = conn.execute(
                    "UPDATE mods
                     SET platform = ?1, project_id = ?2,
                         logo_url = COALESCE(NULLIF(logo_url, ''), ?3)
                     WHERE instance_id = ?4 AND mod_id = ?5",
                    rusqlite::params![platform, project_id, logo_url, instance_id, mod_id],
                );
            }
        }
    }

    tracing::info!(
        "[mod] 本地模组匹配到 {} 项目: {} (slug={}, project_id={})",
        platform, mod_id, slug, project_id
    );

    Ok(Some(serde_json::json!({
        "platform": platform,
        "project_id": project_id,
        "name": name,
        "logo_url": logo_url,
    })))
}

/// 在搜索结果中按 slug / 名称精确匹配本地模组, 避免模糊命中错误项目
fn match_local_mod_result<'a>(
    results: &'a [SearchResult],
    internal_mod_id: &str,
    display_name: &str,
) -> Option<&'a SearchResult> {
    results
        .iter()
        .find(|r| r.slug.eq_ignore_ascii_case(internal_mod_id))
        .or_else(|| {
            results
                .iter()
                .find(|r| r.name.eq_ignore_ascii_case(display_name))
        })
        .or_else(|| {
            results
                .iter()
                .find(|r| r.slug.eq_ignore_ascii_case(display_name))
        })
}

/// 打开实例的 mods 文件夹
#[tauri::command]
pub async fn open_mods_folder(instance_id: String) -> Result<(), String> {
    use crate::managers::mod_manager::ModManager;

    let mods_dir = ModManager::get_mods_dir(&instance_id);
    std::fs::create_dir_all(&mods_dir).map_err(|e| format!("创建目录失败: {}", e))?;

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&mods_dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&mods_dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&mods_dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }

    Ok(())
}

/// 返回某个实例下各类资源应存放的真实目录
///
/// 前端下载 Mod/资源包/光影时需要知道"装到哪"。规则是:
/// - 隔离实例: `<ZTY>/instances/<id>/mods` 等, 游戏以该目录作为 gameDir
/// - 未隔离 (instance_id 为空或 "global"): `<gameDir>/mods`
///
/// 过去前端用配置里的 gameDir 拼路径, 导致隔离版本的资源全部装进全局目录,
/// 游戏根本读不到。统一由后端给出路径, 避免前后端各写一份规则。
#[tauri::command]
pub async fn get_instance_resource_dirs(
    instance_id: Option<String>,
) -> Result<std::collections::HashMap<String, String>, String> {
    use crate::managers::mod_manager::ModManager;

    let id = instance_id.unwrap_or_default();
    let isolated = !id.trim().is_empty() && id != "global";

    let base = if isolated {
        crate::utils::ensure_instance_data_dir(&id)
    } else {
        crate::utils::configured_game_dir()
    };

    let mut dirs = std::collections::HashMap::new();
    // mods 走 ModManager 的规则, 保证与模组管理页完全一致
    dirs.insert(
        "mods".to_string(),
        ModManager::get_mods_dir(if isolated { &id } else { "global" })
            .to_string_lossy()
            .to_string(),
    );
    for (key, folder) in [
        ("resourcepacks", "resourcepacks"),
        ("shaderpacks", "shaderpacks"),
        ("datapacks", "datapacks"),
        ("saves", "saves"),
    ] {
        let path = base.join(folder);
        let _ = std::fs::create_dir_all(&path);
        dirs.insert(key.to_string(), path.to_string_lossy().to_string());
    }
    dirs.insert("game".to_string(), base.to_string_lossy().to_string());

    Ok(dirs)
}

/// 批量获取已安装模组的真实图标 URL
/// 失败的单个模组不会让整体失败, 只是不出现在返回映射中
#[tauri::command]
pub async fn get_installed_mod_logos(
    state: State<'_, ModPlatformState>,
    config_state: State<'_, crate::commands::config::AppState>,
    db_state: State<'_, crate::commands::database::DatabaseAppState>,
    instance_id: String,
) -> Result<std::collections::HashMap<String, String>, String> {
    use crate::managers::mod_manager::ModManager;

    let (entries, local_icons): (
        Vec<(String, String, String)>,
        Vec<(String, String)>,
    ) = {
        let db = db_state.database.lock();
        let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
        let conn = db_manager.get_connection().map_err(|e| e.to_string())?;
        let manager = ModManager::new(conn);
        let mods = manager.get_all_mods().map_err(|e| e.to_string())?;
        let icon_dir = crate::utils::get_app_base_dir().join("cache").join("mod_icons");

        let mut remote = Vec::new();
        let mut local = Vec::new();
        for m in mods
            .into_iter()
            .filter(|m| m["instance_id"].as_str() == Some(instance_id.as_str()))
        {
            let Some(mod_id) = m["mod_id"].as_str() else {
                continue;
            };
            if mod_id.is_empty() {
                continue;
            }
            let platform = m["platform"].as_str().unwrap_or("");
            let project_id = m["project_id"].as_str().unwrap_or("");
            if !platform.is_empty() && !project_id.is_empty() {
                remote.push((
                    mod_id.to_string(),
                    platform.to_string(),
                    project_id.to_string(),
                ));
            } else {
                // 非平台安装的模组: 使用从 JAR 提取的本地图标缓存
                let icon_path = icon_dir.join(format!("{}.png", mod_id));
                if icon_path.exists() {
                    local.push((
                        mod_id.to_string(),
                        icon_path.to_string_lossy().to_string(),
                    ));
                }
            }
        }
        (remote, local)
    };

    let mut result: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    // 本地图标使用 local: 前缀, 前端会转成可访问的 asset URL
    for (mod_id, path) in local_icons {
        result.insert(mod_id, format!("local:{}", path));
    }
    // 顺序请求避免触发平台限流
    for (mod_id, platform, project_id) in entries {
        let detail = match platform.to_lowercase().as_str() {
            "modrinth" => state.modrinth.get_mod(&project_id).await.ok(),
            "curseforge" => match curseforge_key(&config_state) {
                Ok(key) => state.curseforge.get_mod(&key, &project_id).await.ok(),
                Err(_) => None,
            },
            _ => None,
        };
        if let Some(d) = detail {
            if let Some(url) = d.logo_url {
                result.insert(mod_id, url);
            }
        }
    }

    Ok(result)
}

/// 导出整合包为 .zip
/// 支持格式: "modrinth" (modrinth.index.json)
/// 已安装模组通过 platform/project_id/version_id 在平台查找下载链接, 查不到则放入 overrides/mods
/// P0-1: 接受 game_version 与 modloader_id 参数, 替换硬编码 "1.0.0" / "forge-1.0.0"
#[tauri::command]
pub async fn export_modpack(
    state: State<'_, ModPlatformState>,
    db_state: State<'_, crate::commands::database::DatabaseAppState>,
    app_handle: tauri::AppHandle,
    instance_id: String,
    output_path: String,
    format: String,
    name: Option<String>,
    version: Option<String>,
    author: Option<String>,
    game_version: Option<String>,
    modloader_id: Option<String>,
) -> Result<String, String> {
    use crate::managers::mod_manager::ModManager;
    use std::io::{Read, Write};
    use std::path::Path;
    use zip::{write::SimpleFileOptions, ZipWriter};

    let fmt = format.to_lowercase();
    if fmt != "modrinth" {
        return Err(format!("不支持的格式: {} (仅支持 modrinth)", format));
    }

    // P0-1: 使用真实的游戏版本与加载器 ID
    let mc_version = normalize_game_version(game_version).unwrap_or_else(|| {
        tracing::warn!("export_modpack: 未传入 game_version, 使用默认值");
        "1.20.1".to_string()
    });
    let loader_id = modloader_id.unwrap_or_else(|| {
        tracing::warn!("export_modpack: 未传入 modloader_id, 使用默认值");
        "forge-47.3.0".to_string()
    });

    let output = Path::new(&output_path);
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建输出目录失败: {}", e))?;
    }

    // 收集已启用模组 (返回的是 serde_json::Value 数组)
    let mods: Vec<serde_json::Value> = {
        let db = db_state.database.lock();
        let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
        let conn = db_manager.get_connection().map_err(|e| e.to_string())?;
        let manager = ModManager::new(conn);
        manager.get_all_mods().map_err(|e| e.to_string())?
    };
    let instance_mods: Vec<_> = mods
        .iter()
        .filter(|m| m["instance_id"].as_str() == Some(instance_id.as_str()))
        .filter(|m| m["enabled"].as_bool() == Some(true))
        .collect();

    let mods_dir = ModManager::get_mods_dir(&instance_id);

    let total = instance_mods.len();
    let mut processed = 0usize;
    let mut modrinth_files: Vec<serde_json::Value> = Vec::new();
    let mut fallback_jars: Vec<(String, std::path::PathBuf)> = Vec::new(); // (file_name, abs_path)

    for m in &instance_mods {
        let file_name = m["file_name"].as_str().unwrap_or("").to_string();
        if file_name.is_empty() {
            continue;
        }
        let jar_path = mods_dir.join(&file_name);
        if !jar_path.exists() {
            tracing::warn!("导出: 模组文件不存在, 跳过: {}", file_name);
            continue;
        }

        let file_size = std::fs::metadata(&jar_path).map(|m| m.len()).unwrap_or(0);

        // 计算 sha1 / sha512
        let (sha1, sha512) = {
            let mut f =
                std::fs::File::open(&jar_path).map_err(|e| format!("打开 JAR 失败: {}", e))?;
            let mut buf = Vec::with_capacity(file_size as usize);
            f.read_to_end(&mut buf)
                .map_err(|e| format!("读取 JAR 失败: {}", e))?;
            (
                {
                    use sha1::{Digest, Sha1};
                    let mut h = Sha1::new();
                    h.update(&buf);
                    hex::encode(h.finalize())
                },
                {
                    use sha2::{Digest, Sha512};
                    let mut h = Sha512::new();
                    h.update(&buf);
                    hex::encode(h.finalize())
                },
            )
        };

        let platform = m["platform"].as_str().unwrap_or("");
        let project_id = m["project_id"].as_str().unwrap_or("");
        let version_id = m["version_id"].as_str().unwrap_or("");

        // Modrinth: downloads 数组, env "required"
        let mut downloads: Vec<String> = Vec::new();
        if !project_id.is_empty()
            && !version_id.is_empty()
            && platform.eq_ignore_ascii_case("modrinth")
        {
            if let Ok(versions) = state
                .modrinth
                .get_mod_versions(project_id, None, None)
                .await
            {
                for v in versions {
                    if v.version_id == version_id {
                        if let Some(primary) = v
                            .files
                            .iter()
                            .find(|f| f.is_primary)
                            .or_else(|| v.files.first())
                        {
                            downloads.push(primary.download_url.clone());
                        }
                        break;
                    }
                }
            }
        }
        if downloads.is_empty() {
            // 无平台信息, 走 overrides
            fallback_jars.push((file_name.clone(), jar_path.clone()));
        } else {
            modrinth_files.push(serde_json::json!({
                "path": format!("mods/{}", file_name),
                "hashes": {
                    "sha1": sha1,
                    "sha512": sha512,
                },
                "downloads": downloads,
                "fileSize": file_size,
                "env": {
                    "client": "required",
                    "server": "required",
                },
            }));
        }

        processed += 1;
        let _ = app_handle.emit(
            "modpack_export_progress",
            serde_json::json!({
                "current": processed,
                "total": total,
                "current_file": file_name,
            }),
        );
    }

    // 写入 zip
    let zip_file =
        std::fs::File::create(&output).map_err(|e| format!("创建输出文件失败: {}", e))?;
    let mut zip = ZipWriter::new(zip_file);
    let file_opts =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    // modrinth.index.json
    // P0-1: 解析 modloader_id 为 Modrinth 依赖格式
    // loader_id 可能是 "fabric-0.15.0", "forge-47.3.0", "quilt-0.20.0", "neoforge-20.1.0"
    let mut modrinth_deps = serde_json::json!({
        "minecraft": mc_version,
    });
    if let Some(split) = loader_id.split_once('-') {
        let (loader_name, loader_ver) = split;
        let dep_key = match loader_name.to_lowercase().as_str() {
            "fabric" => "fabric-loader",
            "quilt" => "quilt-loader",
            "forge" => "forge",
            "neoforge" => "neoforge",
            _ => loader_name,
        };
        modrinth_deps[dep_key] = serde_json::Value::String(loader_ver.to_string());
    }
    let index = serde_json::json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": version.unwrap_or_else(|| "1.0.0".to_string()),
        "name": name.unwrap_or_else(|| "ZTY Export".to_string()),
        "files": modrinth_files,
        "dependencies": modrinth_deps,
    });
    let index_str = serde_json::to_string_pretty(&index)
        .map_err(|e| format!("序列化 modrinth.index.json 失败: {}", e))?;
    zip.start_file("modrinth.index.json", file_opts)
        .map_err(|e| format!("写入 modrinth.index.json 失败: {}", e))?;
    zip.write_all(index_str.as_bytes())
        .map_err(|e| format!("写入 modrinth.index.json 内容失败: {}", e))?;

    // overrides/mods/ 下的 fallback 文件
    for (file_name, abs_path) in &fallback_jars {
        let entry_path = format!("overrides/mods/{}", file_name);
        zip.start_file(&entry_path, file_opts)
            .map_err(|e| format!("写入 overrides 文件失败: {}: {}", file_name, e))?;
        let mut f = std::fs::File::open(abs_path)
            .map_err(|e| format!("打开 JAR 失败: {}: {}", file_name, e))?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)
            .map_err(|e| format!("读取 JAR 失败: {}: {}", file_name, e))?;
        zip.write_all(&buf)
            .map_err(|e| format!("写入 overrides 内容失败: {}: {}", file_name, e))?;
    }

    zip.finish()
        .map_err(|e| format!("完成 ZIP 写入失败: {}", e))?;

    let _ = app_handle.emit(
        "modpack_export_progress",
        serde_json::json!({
            "current": total,
            "total": total,
            "current_file": "完成",
        }),
    );

    Ok(output_path)
}

/// 安装本地资源包文件 (.zip) 到实例的 resourcepacks 目录
/// 自动解析 pack.mcmeta 获取描述/格式版本, 写入数据库
#[tauri::command]
pub async fn install_local_resourcepack(
    db_state: State<'_, crate::commands::database::DatabaseAppState>,
    file_path: String,
    instance_id: String,
) -> Result<serde_json::Value, String> {
    use std::io::Read;
    use std::path::Path;
    use zip::ZipArchive;

    let src_path = Path::new(&file_path);
    if !src_path.exists() {
        return Err(format!("文件不存在: {}", file_path));
    }

    let file_name = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("无法获取文件名")?
        .to_string();

    let file_size = std::fs::metadata(src_path)
        .map(|m| m.len() as i64)
        .unwrap_or(0);

    // 资源包目录: <instance>/resourcepacks
    let instance_dir = if instance_id == "global" {
        crate::utils::configured_game_dir()
    } else {
        crate::utils::ensure_instance_data_dir(&instance_id)
    };
    let rp_dir = instance_dir.join("resourcepacks");
    std::fs::create_dir_all(&rp_dir).map_err(|e| format!("创建 resourcepacks 目录失败: {}", e))?;

    let target_path = rp_dir.join(&file_name);
    if target_path.exists() {
        return Err(format!("资源包已存在: {}", file_name));
    }
    std::fs::copy(src_path, &target_path).map_err(|e| format!("复制文件失败: {}", e))?;

    // 尝试解析 pack.mcmeta
    let (description, pack_version) = (|| -> Option<(String, i64)> {
        let f = std::fs::File::open(&target_path).ok()?;
        let mut archive = ZipArchive::new(f).ok()?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).ok()?;
            if entry.name() == "pack.mcmeta" {
                let mut content = String::new();
                entry.read_to_string(&mut content).ok()?;
                let v: serde_json::Value = serde_json::from_str(&content).ok()?;
                let desc = v["pack"]["description"]
                    .as_str()
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let ver = v["pack"]["pack_format"].as_i64().unwrap_or(0);
                return Some((desc, ver));
            }
        }
        None
    })()
    .unwrap_or((String::new(), 0));

    // P1-11: 从 ZIP 提取 pack.png 图标到 <app>/cache/resourcepack_icons/<file_name>.png
    let rp_id = file_name
        .trim_end_matches(".zip")
        .trim_end_matches(".resourcepack")
        .to_string();
    let icon_cache_dir = crate::utils::get_app_base_dir().join("cache").join("resourcepack_icons");
    let _ = std::fs::create_dir_all(&icon_cache_dir);
    let icon_path = icon_cache_dir.join(format!("{}.png", rp_id));
    if !icon_path.exists() {
        let _ = (|| -> Option<()> {
            let f = std::fs::File::open(&target_path).ok()?;
            let mut archive = ZipArchive::new(f).ok()?;
            let mut entry = archive.by_name("pack.png").ok()?;
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).ok()?;
            // 校验图片魔数
            let is_image = buf.starts_with(b"\x89PNG\r\n\x1a\n")
                || buf.starts_with(b"\xFF\xD8\xFF")
                || buf.starts_with(b"RIFF")
                || buf.starts_with(b"GIF8")
                || buf.starts_with(b"\x00\x00\x01\x00");
            if is_image {
                std::fs::write(&icon_path, &buf).ok()
            } else {
                None
            }
        })();
    }

    let display_name = Path::new(&file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&file_name)
        .to_string();

    let now = chrono::Utc::now().to_rfc3339();

    use crate::managers::mod_manager::ModManager;
    use crate::managers::mod_manager::ResourcePack;
    let db = db_state.database.lock();
    let db_manager = db.as_ref().ok_or("数据库未初始化".to_string())?;
    let conn = db_manager.get_connection().map_err(|e| e.to_string())?;
    let manager = ModManager::new(conn);
    let rp_struct = ResourcePack {
        id: 0,
        name: display_name,
        file_name: file_name.clone(),
        path: target_path.to_string_lossy().to_string(),
        size: file_size,
        description: if description.is_empty() {
            None
        } else {
            Some(description)
        },
        author: None,
        enabled: false,
        install_path: Some(target_path.to_string_lossy().to_string()),
        version: if pack_version > 0 {
            Some(pack_version.to_string())
        } else {
            None
        },
        created_at: now.clone(),
        updated_at: now,
    };
    manager
        .save_resourcepack(&rp_struct)
        .map_err(|e| e.to_string())?;

    let rp_data =
        serde_json::to_value(&rp_struct).map_err(|e| format!("序列化资源包数据失败: {}", e))?;

    Ok(rp_data)
}

/// 打开实例的 resourcepacks 文件夹
#[tauri::command]
pub async fn open_resourcepacks_folder(instance_id: String) -> Result<(), String> {
    let instance_dir = if instance_id == "global" {
        crate::utils::configured_game_dir()
    } else {
        crate::utils::ensure_instance_data_dir(&instance_id)
    };
    let rp_dir = instance_dir.join("resourcepacks");
    std::fs::create_dir_all(&rp_dir).map_err(|e| format!("创建目录失败: {}", e))?;

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&rp_dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&rp_dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&rp_dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }

    Ok(())
}

/// 通用文本翻译命令
/// 用于前端按需翻译模组详情等文本
#[tauri::command]
pub async fn translate_text(
    state: State<'_, ModPlatformState>,
    text: String,
    to_lang: String,
) -> Result<String, String> {
    state.translate.translate(&text, &to_lang).await
}
