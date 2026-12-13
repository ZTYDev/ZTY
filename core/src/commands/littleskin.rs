//! LittleSkin OAuth Tauri 命令
//!
//! 提供两种登录方式:
//! 1. 自动模式: 启动本地 HTTP 服务器监听回调, 自动捕获授权码
//! 2. 手动模式: 用户从浏览器地址栏复制授权码后提交
//!
//! 登录成功后自动保存账号到 yggdrasil_store, 与通用 Yggdrasil 账号共享存储.

use crate::auth::littleskin;
use crate::managers::yggdrasil_store;
use crate::managers::authlib_injector;
use crate::utils::mask_token;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use tauri::{command, State};
use tokio::sync::Mutex;
use tracing::{info, warn, error};

use crate::managers::yggdrasil_store::YggdrasilAccountInfo;

/// 读取皮肤站设置中的 LittleSkin OAuth 应用配置
fn read_oauth_config(
    state: &State<'_, crate::commands::config::AppState>,
) -> Result<littleskin::OAuthClientConfig, String> {
    let config = state.config_manager.get_config().map_err(|e| e.to_string())?;
    Ok(littleskin::OAuthClientConfig::from_config(&config.skin))
}

// ===================== HTTP 客户端 =====================

fn get_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("创建 LittleSkin HTTP 客户端失败")
    })
}

// ===================== 回调服务器状态 =====================

/// OAuth 回调服务器全局状态
struct CallbackState {
    /// TCP 监听器 (已绑定到端口 80)
    listener: Option<tokio::net::TcpListener>,
    /// CSRF state token
    state: String,
    /// 是否已收到回调
    code_received: bool,
    /// 收到的授权码
    code: Option<String>,
    /// 错误信息
    error: Option<String>,
}

static CALLBACK_STATE: OnceLock<Mutex<Option<CallbackState>>> = OnceLock::new();

fn get_callback_state() -> &'static Mutex<Option<CallbackState>> {
    CALLBACK_STATE.get_or_init(|| Mutex::new(None))
}

/// 当前等待回调的后台任务句柄 (用于取消/重试时及时释放监听端口)
static CALLBACK_TASK: OnceLock<Mutex<Option<tokio::task::AbortHandle>>> = OnceLock::new();

fn get_callback_task() -> &'static Mutex<Option<tokio::task::AbortHandle>> {
    CALLBACK_TASK.get_or_init(|| Mutex::new(None))
}

/// 中止上一次的回调等待任务, 释放监听端口
async fn abort_callback_task() {
    if let Some(handle) = get_callback_task().lock().await.take() {
        handle.abort();
    }
}

// ===================== 数据结构 =====================

/// 启动认证响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LittleskinAuthStartResponse {
    /// 自动模式是否可用
    pub auto_available: bool,
    /// 授权 URL (浏览器打开此地址)
    pub url: String,
    /// 如果自动模式不可用, 说明原因
    pub auto_error: Option<String>,
}

/// 轮询认证结果响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LittleskinPollResponse {
    /// 是否已完成 (成功或失败)
    pub done: bool,
    /// 登录成功时返回的账号信息
    pub account: Option<YggdrasilAccountInfo>,
    /// 错误信息
    pub error: Option<String>,
    /// 需要用户选择角色时返回可选角色列表 (选中后调用 littleskin_select_profile)
    #[serde(default)]
    pub profiles: Option<Vec<LittleskinProfileOption>>,
}

/// 用户可选择的 LittleSkin 游戏角色
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LittleskinProfileOption {
    pub id: String,
    pub name: String,
}

/// 手动登录请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LittleskinManualLoginRequest {
    /// 用户从浏览器复制到的授权码
    pub code: String,
}

// ===================== 命令 =====================

/// 启动 LittleSkin OAuth 认证
///
/// 自动模式: 尝试绑定端口 80 启动本地回调服务器
/// 手动模式: 端口 80 被占用时返回授权 URL 供用户手动操作
#[command]
pub async fn littleskin_start_auth(
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<LittleskinAuthStartResponse, String> {
    info!("[LittleSkinCmd] 启动 OAuth 认证");
    let oauth_config = read_oauth_config(&config_state)?;
    // 重试前先结束上一次等待任务, 避免端口仍被占用导致回退到手动模式
    abort_callback_task().await;

    // 尝试启动本地回调服务器
    match littleskin::start_local_server(&oauth_config).await {
        Ok((listener, state)) => {
            let url = littleskin::build_authorize_url(&oauth_config, &state);
            info!("[LittleSkinCmd] 自动模式可用, 授权 URL: {}", url);

            // 保存服务器状态
            let mut guard = get_callback_state().lock().await;
            *guard = Some(CallbackState {
                listener: Some(listener),
                state: state.clone(),
                code_received: false,
                code: None,
                error: None,
            });

            // 启动后台任务等待回调
            let state_clone = state.clone();
            let task = tokio::spawn(async move {
                if let Err(e) = wait_for_callback_background(state_clone).await {
                    warn!("[LittleSkinCmd] 后台回调等待失败: {}", e);
                    let mut guard = get_callback_state().lock().await;
                    if let Some(ref mut s) = *guard {
                        s.error = Some(e);
                    }
                }
            });
            *get_callback_task().lock().await = Some(task.abort_handle());

            Ok(LittleskinAuthStartResponse {
                auto_available: true,
                url,
                auto_error: None,
            })
        }
        Err(e) => {
            // 自动模式不可用, 用手动兜底
            let state = uuid::Uuid::new_v4().to_string();
            let url = littleskin::build_authorize_url(&oauth_config, &state);
            warn!("[LittleSkinCmd] 自动模式不可用 ({}), 回退到手动模式", e);

            // 也保存 state 以便手动验证 (但不需要 listener)
            let mut guard = get_callback_state().lock().await;
            *guard = Some(CallbackState {
                listener: None,
                state,
                code_received: false,
                code: None,
                error: None,
            });

            Ok(LittleskinAuthStartResponse {
                auto_available: false,
                url,
                auto_error: Some(e),
            })
        }
    }
}

/// 后台等待回调
async fn wait_for_callback_background(expected_state: String) -> Result<(), String> {
    // 从全局状态中取出 listener
    let listener = {
        let mut guard = get_callback_state().lock().await;
        guard.as_mut()
            .and_then(|s| s.listener.take())
            .ok_or_else(|| "回调服务器未初始化".to_string())?
    };

    let mut listener = listener; // 取出所有权

    // 等待回调
    let code = littleskin::wait_for_callback(
        &mut listener,
        &expected_state,
        littleskin::CALLBACK_TIMEOUT_SECS,
    ).await?;

    // 存储授权码
    let mut guard = get_callback_state().lock().await;
    if let Some(ref mut s) = *guard {
        s.code_received = true;
        s.code = Some(code.clone());
        info!("[LittleSkinCmd] 已收到授权码, 等待前端提交完成");
    }

    Ok(())
}

/// 登录中间状态: 账号下有多个角色时, 等待用户选择其中一个
struct PendingProfileChoice {
    access_token: String,
    profiles: Vec<littleskin::YggProfile>,
}

static PENDING_PROFILE_CHOICE: OnceLock<Mutex<Option<PendingProfileChoice>>> = OnceLock::new();

fn pending_profile_choice() -> &'static Mutex<Option<PendingProfileChoice>> {
    PENDING_PROFILE_CHOICE.get_or_init(|| Mutex::new(None))
}

/// 登录第一步的结果
enum LoginOutcome {
    /// 已直接完成 (单角色)
    Done(YggdrasilAccountInfo),
    /// 账号下有多个角色, 需要用户选择
    Choose(Vec<LittleskinProfileOption>),
}

fn login_outcome_to_response(outcome: LoginOutcome) -> LittleskinPollResponse {
    match outcome {
        LoginOutcome::Done(account) => LittleskinPollResponse {
            done: true,
            account: Some(account),
            error: None,
            profiles: None,
        },
        LoginOutcome::Choose(profiles) => LittleskinPollResponse {
            done: true,
            account: None,
            error: None,
            profiles: Some(profiles),
        },
    }
}

/// 完成 OAuth 登录第一步: 兑换授权码 + 获取用户信息 + 获取角色列表
///
/// 只有一个角色时直接完成登录; 多个角色时保存待选状态, 交由用户选择.
async fn begin_oauth_login(
    code: &str,
    oauth_config: &littleskin::OAuthClientConfig,
) -> Result<LoginOutcome, String> {
    let http_client = get_http_client();

    // 1. 兑换授权码 -> OAuth token
    info!("[LittleSkinCmd] 步骤1: 兑换授权码");
    let oauth_token = littleskin::exchange_code(http_client, oauth_config, code).await?;

    // 2. 获取用户信息 (用于显示)
    info!("[LittleSkinCmd] 步骤2: 获取用户信息");
    let user_info = littleskin::get_user_info(http_client, &oauth_token.access_token).await;
    match &user_info {
        Ok(u) => info!("[LittleSkinCmd] 用户信息: {}", serde_json::to_string(u).unwrap_or_default()),
        Err(e) => warn!("[LittleSkinCmd] 获取用户信息失败 (继续): {}", e),
    }

    // 3. 获取 Yggdrasil 档案列表
    info!("[LittleSkinCmd] 步骤3: 获取 Yggdrasil 档案");
    let profiles = littleskin::get_yggdrasil_profiles(http_client, &oauth_token.access_token).await?;

    if profiles.is_empty() {
        return Err("该 LittleSkin 账号下没有游戏角色, 请先在 LittleSkin 创建角色".to_string());
    }

    // 多角色: 保存令牌与角色列表, 由前端弹出选择框
    if profiles.len() > 1 {
        let options: Vec<LittleskinProfileOption> = profiles
            .iter()
            .map(|p| LittleskinProfileOption {
                id: p.id.clone(),
                name: p.name.clone(),
            })
            .collect();
        info!("[LittleSkinCmd] 账号下有 {} 个角色, 等待用户选择", options.len());
        *pending_profile_choice().lock().await = Some(PendingProfileChoice {
            access_token: oauth_token.access_token,
            profiles,
        });
        return Ok(LoginOutcome::Choose(options));
    }

    info!("[LittleSkinCmd] 使用角色: {} ({})", profiles[0].name, profiles[0].id);
    let account = finish_oauth_login(&oauth_token.access_token, &profiles[0]).await?;
    Ok(LoginOutcome::Done(account))
}

/// 登录第二步: 为选定角色创建 Minecraft 令牌并保存账号
async fn finish_oauth_login(
    access_token: &str,
    profile: &littleskin::YggProfile,
) -> Result<YggdrasilAccountInfo, String> {
    let http_client = get_http_client();

    // 4. 创建 Minecraft 令牌
    info!("[LittleSkinCmd] 步骤4: 创建 Minecraft 令牌");
    let mc_token = littleskin::create_minecraft_token(
        http_client,
        access_token,
        &profile.id,
    ).await?;

    // 5. 保存账号到 yggdrasil_store
    // 先尝试从 profile 的 properties 中解析皮肤/披风
    let mut skin_url = None;
    let mut cape_url = None;
    for prop in &profile.properties {
        if prop.name == "textures" {
            if let Ok(decoded) = crate::auth::yggdrasil::decode_textures(&prop.value) {
                skin_url = decoded.skin;
                cape_url = decoded.cape;
            }
        }
    }

    // 如果从 properties 没获取到皮肤, 通过 Yggdrasil profile API 获取
    // 注意: 必须使用 API 根地址 (littleskin.cn/api/yggdrasil), 官网主页下没有 Yggdrasil 路由
    if skin_url.is_none() && cape_url.is_none() {
        match crate::auth::yggdrasil::fetch_profile(
            http_client,
            littleskin::API_BASE,
            &mc_token.selected_profile.id,
        ).await {
            Ok(p) => {
                skin_url = p.skin_url;
                cape_url = p.cape_url;
            }
            Err(e) => warn!("[LittleSkinCmd] 获取玩家资料失败 (皮肤信息可能缺失): {}", e),
        }
    }

    let now = chrono::Utc::now().to_rfc3339();
    let account = yggdrasil_store::YggdrasilAccount {
        server_url: littleskin::API_BASE.to_string(),
        server_name: "LittleSkin".to_string(),
        username: mc_token.selected_profile.name.clone(),
        uuid: mc_token.selected_profile.id.clone(),
        access_token: mc_token.access_token.clone(),
        client_token: mc_token.client_token.clone(),
        skin_url: skin_url.clone(),
        cape_url: cape_url.clone(),
        is_selected: false,
        created_at: now.clone(),
        last_login_at: Some(now),
    };

    // 保存前先清除其他选中, 然后设当前账号为选中
    let _ = yggdrasil_store::clear_selection();
    if let Err(e) = yggdrasil_store::save_account(account) {
        return Err(format!("保存账号失败: {}", e));
    }
    // 旧版本把皮肤站主页 (https://littleskin.cn) 当作 server_url 保存, 迁移时清理该遗留条目
    if let Err(e) = yggdrasil_store::remove_account(
        littleskin::AUTH_BASE,
        &mc_token.selected_profile.id,
    ) {
        warn!("[LittleSkinCmd] 清理旧版本账号记录失败 (忽略): {}", e);
    }
    let _ = yggdrasil_store::select_account(
        littleskin::API_BASE,
        &mc_token.selected_profile.id,
    );

    info!(
        "[LittleSkinCmd] 登录成功: {} @ LittleSkin (access={})",
        mc_token.selected_profile.name,
        mask_token(&mc_token.access_token)
    );

    // 构建返回信息
    Ok(YggdrasilAccountInfo {
        server_url: littleskin::API_BASE.to_string(),
        server_name: "LittleSkin".to_string(),
        username: mc_token.selected_profile.name,
        uuid: mc_token.selected_profile.id,
        skin_url,
        cape_url,
        is_selected: true,
        created_at: chrono::Utc::now().to_rfc3339(),
        last_login_at: Some(chrono::Utc::now().to_rfc3339()),
        // 刚登录完成, 有效期从现在开始计算
        expires_at: crate::managers::account_session::expires_at(
            &chrono::Utc::now().to_rfc3339(),
            None,
            crate::managers::account_session::session_days(),
        ),
    })
}

/// 完成自动登录: 兑换授权码并保存账号
#[command]
pub async fn littleskin_complete_auto(
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<LittleskinPollResponse, String> {
    let oauth_config = read_oauth_config(&config_state)?;
    // 检查回调状态
    let (code_received, code, error) = {
        let guard = get_callback_state().lock().await;
        match &*guard {
            Some(s) => (s.code_received, s.code.clone(), s.error.clone()),
            None => return Ok(LittleskinPollResponse {
                done: true,
                account: None,
                error: Some("未启动认证流程, 请先点击登录".to_string()),
                profiles: None,
            }),
        }
    };

    // 有错误
    if let Some(err) = error {
        // 清理状态
        let mut guard = get_callback_state().lock().await;
        *guard = None;
        return Ok(LittleskinPollResponse {
            done: true,
            account: None,
            error: Some(err),
            profiles: None,
        });
    }

    // 未收到回调
    if !code_received || code.is_none() {
        return Ok(LittleskinPollResponse {
            done: false,
            account: None,
            error: None,
            profiles: None,
        });
    }

    let code = code.unwrap();

    // 清理状态 (在开始兑换前清理, 防止重复提交)
    {
        let mut guard = get_callback_state().lock().await;
        *guard = None;
    }

    // 兑换授权码并保存账号 (多角色时返回角色列表供前端选择)
    match begin_oauth_login(&code, &oauth_config).await {
        Ok(outcome) => Ok(login_outcome_to_response(outcome)),
        Err(e) => Ok(LittleskinPollResponse {
            done: true,
            account: None,
            error: Some(e),
            profiles: None,
        }),
    }
}

/// 用户从角色列表中选择一个角色后完成登录
#[command]
pub async fn littleskin_select_profile(uuid: String) -> Result<LittleskinPollResponse, String> {
    info!("[LittleSkinCmd] 用户选择角色: {}", uuid);

    let pending = pending_profile_choice().lock().await.take();
    let Some(pending) = pending else {
        return Err("登录会话已失效, 请重新点击登录".to_string());
    };

    let profile = match pending.profiles.iter().find(|p| p.id == uuid) {
        Some(p) => p.clone(),
        None => {
            // 选择失败时放回待选状态, 允许用户重新选择
            *pending_profile_choice().lock().await = Some(pending);
            return Err("所选角色不存在, 请重新选择".to_string());
        }
    };

    match finish_oauth_login(&pending.access_token, &profile).await {
        Ok(account_info) => Ok(LittleskinPollResponse {
            done: true,
            account: Some(account_info),
            error: None,
            profiles: None,
        }),
        Err(e) => Ok(LittleskinPollResponse {
            done: true,
            account: None,
            error: Some(e),
            profiles: None,
        }),
    }
}

/// 取消 OAuth 认证 (清理状态)
#[command]
pub async fn littleskin_cancel_auth() -> Result<(), String> {
    info!("[LittleSkinCmd] 取消 OAuth 认证");
    abort_callback_task().await;
    let mut guard = get_callback_state().lock().await;
    *guard = None;
    *pending_profile_choice().lock().await = None;
    Ok(())
}

/// 手动登录: 用户提供授权码完成登录
#[command]
pub async fn littleskin_manual_login(
    config_state: State<'_, crate::commands::config::AppState>,
    code: String,
) -> Result<LittleskinPollResponse, String> {
    info!("[LittleSkinCmd] 手动登录");
    let oauth_config = read_oauth_config(&config_state)?;

    // 清理之前的回调状态 (如有)
    {
        let mut guard = get_callback_state().lock().await;
        *guard = None;
    }

    if code.trim().is_empty() {
        return Ok(LittleskinPollResponse {
            done: true,
            account: None,
            error: Some("授权码不能为空".to_string()),
            profiles: None,
        });
    }

    match begin_oauth_login(code.trim(), &oauth_config).await {
        Ok(outcome) => Ok(login_outcome_to_response(outcome)),
        Err(e) => Ok(LittleskinPollResponse {
            done: true,
            account: None,
            error: Some(e),
            profiles: None,
        }),
    }
}
