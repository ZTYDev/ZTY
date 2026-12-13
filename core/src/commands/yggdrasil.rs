//! Yggdrasil (皮肤站) 账号 Tauri 命令
//!
//! 提供第三方皮肤站账号的登录、刷新、删除、选中、获取令牌等功能.
//! 支持 Blessing Skin Server / LittleSkin 等基于 Yggdrasil API 的服务器.
//!
//! 安全注意:
//! - access_token / client_token 加密存储 (机器绑定密钥)
//! - 前端 AccountInfo 仅返回脱敏字段 (无 access_token / client_token)
//! - 启动游戏时通过 yggdrasil_get_account_token 临时获取 access_token

use crate::auth::yggdrasil;
use crate::managers::{yggdrasil_store, authlib_injector};
use crate::utils::mask_token;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use tauri::command;
use tracing::{info, warn, error};

use crate::managers::yggdrasil_store::{
    YggdrasilAccount, YggdrasilAccountInfo,
};

/// 共享 HTTP 客户端 (30s 超时, 项目硬约束)
fn get_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("创建 Yggdrasil HTTP 客户端失败")
    })
}

/// 登录请求参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilLoginRequest {
    /// 皮肤站根 URL (如 https://littlesk.in)
    pub server_url: String,
    /// 邮箱或用户名
    pub username: String,
    /// 密码
    pub password: String,
}

/// 登录响应 (前端展示用)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilLoginResponse {
    pub success: bool,
    pub account: Option<YggdrasilAccountInfo>,
    pub error: Option<String>,
}

/// 账号令牌信息 (启动游戏专用)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilAccountToken {
    pub server_url: String,
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub client_token: String,
    /// authlib-injector.jar 完整路径 (None 表示未安装)
    pub authlib_injector_jar: Option<String>,
    /// 预取的服务器元数据 (Base64), 用于 -Dauthlibinjector.yggdrasil.prefetched
    pub prefetched_metadata: Option<String>,
}

/// 账号列表响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilAccountListResponse {
    pub accounts: Vec<YggdrasilAccountInfo>,
    /// 当前选中的 (server_url, uuid) 元组, None 表示无选中
    pub selected: Option<(String, String)>,
}

/// 通用操作结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilOperationResult {
    pub success: bool,
    pub message: String,
}

// ===================== 命令实现 =====================

/// 用户名密码登录皮肤站
#[command]
pub async fn yggdrasil_login(
    req: YggdrasilLoginRequest,
) -> Result<YggdrasilLoginResponse, String> {
    info!(
        "[YggdrasilCmd] 登录: 用户={}, 服务器={}",
        req.username, req.server_url
    );

    // 1. 规范化服务器 URL 并解析真实 API 根 (兼容用户填写皮肤站主页的情况)
    let server_url = match yggdrasil::resolve_api_base(get_http_client(), &req.server_url).await {
        Ok(u) => u,
        Err(e) => {
            return Ok(YggdrasilLoginResponse {
                success: false,
                account: None,
                error: Some(e),
            });
        }
    };

    // 2. 获取服务器元数据 (得到 server_name)
    let http_client = get_http_client();
    let metadata = match yggdrasil::fetch_server_metadata(http_client, &server_url).await {
        Ok(m) => m,
        Err(e) => {
            warn!("[YggdrasilCmd] 获取服务器元数据失败 (继续登录): {}", e);
            yggdrasil::YggdrasilServerMetadata {
                server_name: None,
                implementation_name: None,
                signature_publickey: None,
            }
        }
    };
    let server_name = metadata.server_name
        .unwrap_or_else(|| "未知皮肤站".to_string());

    // 3. 调用 /authserver/authenticate
    let auth_resp = match yggdrasil::authenticate(
        http_client,
        &server_url,
        &req.username,
        &req.password,
        None,
    ).await {
        Ok(r) => r,
        Err(e) => {
            return Ok(YggdrasilLoginResponse {
                success: false,
                account: None,
                error: Some(e),
            });
        }
    };

    // 4. 解析 selected_profile (取玩家 UUID/名称)
    let profile = match auth_resp.selected_profile {
        Some(p) => p,
        None => {
            // 没有选中 profile, 尝试取 available_profiles 第一个
            auth_resp.available_profiles.into_iter().next()
                .ok_or_else(|| "服务器返回空 profile (该账号无角色), 请先在皮肤站创建角色".to_string())?
        }
    };

    // 5. 获取玩家资料 (皮肤/披风 URL)
    let skin_url;
    let cape_url;
    match yggdrasil::fetch_profile(http_client, &server_url, &profile.id).await {
        Ok(p) => {
            skin_url = p.skin_url;
            cape_url = p.cape_url;
        }
        Err(e) => {
            warn!("[YggdrasilCmd] 获取玩家资料失败 (继续保存账号): {}", e);
            skin_url = None;
            cape_url = None;
        }
    }

    // 6. 保存账号到本地
    let now = chrono::Utc::now().to_rfc3339();
    let account = YggdrasilAccount {
        server_url: server_url.clone(),
        server_name: server_name.clone(),
        username: profile.name.clone(),
        uuid: profile.id.clone(),
        access_token: auth_resp.access_token.clone(),
        client_token: auth_resp.client_token.clone(),
        skin_url: skin_url.clone(),
        cape_url: cape_url.clone(),
        is_selected: false, // 字段级合并会保留旧值
        created_at: now.clone(),
        last_login_at: Some(now.clone()),
    };

    if let Err(e) = yggdrasil_store::save_account(account.clone()) {
        error!("[YggdrasilCmd] 保存账号失败: {}", e);
        return Ok(YggdrasilLoginResponse {
            success: false,
            account: None,
            error: Some(format!("账号登录成功但保存失败: {}", e)),
        });
    }

    // 新登录的账号设为当前选中账号, 否则启动游戏时找不到可用账号
    let _ = yggdrasil_store::clear_selection();
    if let Err(e) = yggdrasil_store::select_account(&account.server_url, &account.uuid) {
        warn!("[YggdrasilCmd] 设为选中账号失败 (忽略): {}", e);
    }

    info!(
        "[YggdrasilCmd] 登录并保存成功: {} @ {} (access={})",
        account.username,
        account.server_url,
        mask_token(&account.access_token)
    );

    Ok(YggdrasilLoginResponse {
        success: true,
        account: Some(YggdrasilAccountInfo {
            server_url: account.server_url.clone(),
            server_name: account.server_name.clone(),
            username: account.username.clone(),
            uuid: account.uuid.clone(),
            skin_url: account.skin_url.clone(),
            cape_url: account.cape_url.clone(),
            is_selected: true,
            expires_at: crate::managers::account_session::expires_at(
                &now,
                None,
                crate::managers::account_session::session_days(),
            ),
            created_at: account.created_at.clone(),
            last_login_at: account.last_login_at.clone(),
        }),
        error: None,
    })
}

/// 加载所有已保存的皮肤站账号
#[command]
pub async fn yggdrasil_get_accounts() -> Result<YggdrasilAccountListResponse, String> {
    info!("[YggdrasilCmd] 加载皮肤站账号列表");
    let accounts = yggdrasil_store::load_all_account_infos();
    let selected = accounts
        .iter()
        .find(|a| a.is_selected)
        .map(|a| (a.server_url.clone(), a.uuid.clone()));
    Ok(YggdrasilAccountListResponse {
        accounts,
        selected,
    })
}

/// 删除指定皮肤站账号
#[command]
pub async fn yggdrasil_delete_account(
    server_url: String,
    uuid: String,
) -> Result<YggdrasilOperationResult, String> {
    info!("[YggdrasilCmd] 删除账号: {} @ {}", uuid, server_url);
    // 先尝试注销服务器端令牌 (失败不阻塞删除)
    if let Some(acc) = yggdrasil_store::load_all_accounts()
        .into_iter()
        .find(|a| a.uuid == uuid && a.server_url == server_url)
    {
        let http_client = get_http_client();
        let api_base = yggdrasil::resolve_api_base(http_client, &acc.server_url)
            .await
            .unwrap_or_else(|_| acc.server_url.clone());
        if let Err(e) = yggdrasil::invalidate(
            http_client,
            &api_base,
            &acc.access_token,
            &acc.client_token,
        ).await {
            warn!("[YggdrasilCmd] 注销服务器端令牌失败 (忽略): {}", e);
        }
    }
    match yggdrasil_store::remove_account(&server_url, &uuid) {
        Ok(()) => Ok(YggdrasilOperationResult {
            success: true,
            message: format!("已删除账号: {} @ {}", uuid, server_url),
        }),
        Err(e) => Ok(YggdrasilOperationResult {
            success: false,
            message: e,
        }),
    }
}

/// 选中指定皮肤站账号 (取消本存储内其他选中)
///
/// 跨存储互斥 (清空 MSA / 离线账号选中) 由前端 store 协调.
#[command]
pub async fn yggdrasil_select_account(
    server_url: String,
    uuid: String,
) -> Result<YggdrasilOperationResult, String> {
    info!("[YggdrasilCmd] 选中账号: {} @ {}", uuid, server_url);
    match yggdrasil_store::select_account(&server_url, &uuid) {
        Ok(()) => Ok(YggdrasilOperationResult {
            success: true,
            message: format!("已选中账号: {} @ {}", uuid, server_url),
        }),
        Err(e) => Ok(YggdrasilOperationResult {
            success: false,
            message: e,
        }),
    }
}

/// 取消所有皮肤站账号的选中状态 (跨存储切换时调用)
#[command]
pub async fn yggdrasil_clear_selection() -> Result<YggdrasilOperationResult, String> {
    info!("[YggdrasilCmd] 取消所有皮肤站账号选中");
    match yggdrasil_store::clear_selection() {
        Ok(()) => Ok(YggdrasilOperationResult {
            success: true,
            message: "已取消所有选中".to_string(),
        }),
        Err(e) => Ok(YggdrasilOperationResult {
            success: false,
            message: e,
        }),
    }
}

/// 刷新皮肤站账号令牌
#[command]
pub async fn yggdrasil_refresh_account(
    server_url: String,
    uuid: String,
) -> Result<YggdrasilOperationResult, String> {
    info!("[YggdrasilCmd] 刷新账号令牌: {} @ {}", uuid, server_url);

    // 1. 加载账号
    let accounts = yggdrasil_store::load_all_accounts();
    let account = accounts.into_iter()
        .find(|a| a.uuid == uuid && a.server_url == server_url)
        .ok_or_else(|| format!("未找到账号: {} @ {}", uuid, server_url))?;

    // 登录有效期校验: 到期后不再静默刷新, 必须让用户重新登录
    let session_days = crate::managers::account_session::session_days();
    if crate::managers::account_session::is_expired(
        &account.created_at,
        account.last_login_at.as_deref(),
        session_days,
    ) {
        warn!(
            "[YggdrasilCmd] 账号 {} 登录有效期已过 ({} 天), 拒绝刷新",
            uuid, session_days
        );
        return Ok(YggdrasilOperationResult {
            success: false,
            message: format!("登录已过期（有效期 {} 天），请重新登录皮肤站账号", session_days),
        });
    }

    // 2. 调用 /authserver/refresh (先解析真实 API 根, 兼容旧账号保存的主页地址)
    let http_client = get_http_client();
    let api_base = yggdrasil::resolve_api_base(http_client, &account.server_url)
        .await
        .unwrap_or_else(|_| account.server_url.clone());
    let new_auth = match yggdrasil::refresh(
        http_client,
        &api_base,
        &account.access_token,
        &account.client_token,
    ).await {
        Ok(r) => r,
        Err(e) => {
            return Ok(YggdrasilOperationResult {
                success: false,
                message: format!("账号已过期, 请重新登录: {}", e),
            });
        }
    };

    // 3. 重新获取玩家资料 (刷新皮肤/披风 URL)
    let (new_skin, new_cape) = match yggdrasil::fetch_profile(
        http_client,
        &api_base,
        &account.uuid,
    ).await {
        Ok(p) => (p.skin_url, p.cape_url),
        Err(e) => {
            warn!("[YggdrasilCmd] 刷新后获取资料失败 (保留旧值): {}", e);
            (account.skin_url.clone(), account.cape_url.clone())
        }
    };

    // 4. 写回存储 (使用 update_account_fields_if_exists 避免 TOCTOU)
    let new_access = new_auth.access_token;
    let new_client = new_auth.client_token;
    let server_url_for_update = account.server_url.clone();
    let uuid_for_update = account.uuid.clone();
    let new_skin_clone = new_skin.clone();
    let new_cape_clone = new_cape.clone();
    match yggdrasil_store::update_account_fields_if_exists(
        &server_url_for_update,
        &uuid_for_update,
        |existing| {
            existing.set_access_token(&new_access)?;
            existing.set_client_token(&new_client)?;
            existing.skin_url = new_skin_clone;
            existing.cape_url = new_cape_clone;
            existing.last_login_at = Some(chrono::Utc::now().to_rfc3339());
            Ok(())
        },
    ) {
        Ok(()) => {
            info!(
                "[YggdrasilCmd] 刷新成功: {} @ {} (access={})",
                uuid, server_url, mask_token(&new_access)
            );
            Ok(YggdrasilOperationResult {
                success: true,
                message: "刷新成功".to_string(),
            })
        }
        Err(e) => Ok(YggdrasilOperationResult {
            success: false,
            message: format!("账号已被删除, 刷新结果未保存: {}", e),
        }),
    }
}

/// 皮肤站角色的皮肤/披风地址
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YggdrasilSkinInfo {
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
}

/// 按需拉取皮肤站角色的皮肤/披风地址
///
/// 用于旧版本登录时未缓存 skin_url 的账号, 或皮肤站更换材质后的刷新.
/// 成功后写回本地存储, 下次可直接读取缓存.
#[command]
pub async fn yggdrasil_fetch_skin(
    server_url: String,
    uuid: String,
) -> Result<YggdrasilSkinInfo, String> {
    info!("[YggdrasilCmd] 拉取角色皮肤: {} @ {}", uuid, server_url);

    let http_client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))?;

    let api_base = yggdrasil::resolve_api_base(&http_client, &server_url).await?;
    let profile = yggdrasil::fetch_profile(&http_client, &api_base, &uuid).await?;

    let skin_url = profile.skin_url;
    let cape_url = profile.cape_url;

    if skin_url.is_some() || cape_url.is_some() {
        let skin_clone = skin_url.clone();
        let cape_clone = cape_url.clone();
        let _ = yggdrasil_store::update_account_fields_if_exists(&server_url, &uuid, |existing| {
            existing.skin_url = skin_clone;
            existing.cape_url = cape_clone;
            Ok(())
        });
    }

    Ok(YggdrasilSkinInfo { skin_url, cape_url })
}

/// 获取皮肤站账号令牌 (启动游戏专用)
///
/// 同时确保 authlib-injector.jar 已安装并预取服务器元数据,
/// 一并返回给前端用于构建 JVM 参数.
#[command]
pub async fn yggdrasil_get_account_token(
    server_url: String,
    uuid: String,
) -> Result<Option<YggdrasilAccountToken>, String> {
    info!("[YggdrasilCmd] 获取账号令牌: {} @ {}", uuid, server_url);

    // 1. 加载账号
    let accounts = yggdrasil_store::load_all_accounts();
    let account = accounts.into_iter()
        .find(|a| a.uuid == uuid && a.server_url == server_url)
        .ok_or_else(|| format!("未找到账号: {} @ {}", uuid, server_url))?;

    // 2. 确保 authlib-injector 已安装
    let jar_path = match authlib_injector::ensure_installed().await {
        Ok(p) => Some(p.to_string_lossy().into_owned()),
        Err(e) => {
            warn!("[YggdrasilCmd] authlib-injector 安装失败 (启动游戏将不加载皮肤): {}", e);
            None
        }
    };

    // 3. 预取服务器元数据 (Base64, 用于 -Dauthlibinjector.yggdrasil.prefetched)
    let prefetched = if jar_path.is_some() {
        let http_client = get_http_client();
        match authlib_injector::prefetch_server_metadata(http_client, &account.server_url).await {
            Ok(p) => Some(p),
            Err(e) => {
                warn!("[YggdrasilCmd] 预取服务器元数据失败 (继续, 但启动游戏可能慢): {}", e);
                None
            }
        }
    } else {
        None
    };

    info!(
        "[YggdrasilCmd] 返回账号令牌: {} @ {} (access={})",
        account.username,
        account.server_url,
        mask_token(&account.access_token)
    );

    Ok(Some(YggdrasilAccountToken {
        server_url: account.server_url,
        username: account.username,
        uuid: account.uuid,
        access_token: account.access_token,
        client_token: account.client_token,
        authlib_injector_jar: jar_path,
        prefetched_metadata: prefetched,
    }))
}

/// 检查 authlib-injector 是否已安装
#[command]
pub async fn yggdrasil_check_authlib_injector() -> Result<bool, String> {
    Ok(authlib_injector::is_authlib_injector_installed()
        && authlib_injector::verify_local_jar())
}

/// 手动安装 authlib-injector (用户可主动触发下载)
#[command]
pub async fn yggdrasil_install_authlib_injector() -> Result<YggdrasilOperationResult, String> {
    info!("[YggdrasilCmd] 手动安装 authlib-injector");
    match authlib_injector::ensure_installed().await {
        Ok(p) => Ok(YggdrasilOperationResult {
            success: true,
            message: format!("已安装: {}", p.display()),
        }),
        Err(e) => Ok(YggdrasilOperationResult {
            success: false,
            message: e,
        }),
    }
}
