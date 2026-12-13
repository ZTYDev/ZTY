//! 微软账号认证相关命令
//!
//! 安全注意（Bug-004 修复）：
//! - MicrosoftAccountInfo 不再返回 refresh_token 到前端
//! - access_token 仍返回（启动游戏时需传回 launch_game）
//! - refresh_token 仅在后端加密存储，不暴露到 JS 上下文

use crate::managers::auth_flow::{AuthPhase, AuthProgress, MicrosoftAuthManager};
use crate::auth::token_store::{self, StoredAccount};
use crate::utils::mask_token;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::command;
use tokio::sync::Mutex;
use tracing::{error, info, warn};

// 全局认证管理器实例
lazy_static::lazy_static! {
    static ref AUTH_MANAGER: Arc<Mutex<MicrosoftAuthManager>> = {
        Arc::new(Mutex::new(MicrosoftAuthManager::new()))
    };
}

/// 认证进度状态（用于前端展示）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MicrosoftAuthStatus {
    pub phase: String,
    pub user_code: Option<String>,
    pub verification_uri: Option<String>,
    pub expires_in: Option<u32>,
    pub poll_interval: Option<u32>,  // 微软建议的动态轮询间隔（秒）
    pub message: Option<String>,
    pub error_detail: Option<String>,
    pub account_info: Option<MicrosoftAccountInfo>,
}

impl From<AuthProgress> for MicrosoftAuthStatus {
    fn from(p: AuthProgress) -> Self {
        let phase_str = match p.phase {
            AuthPhase::Idle => "idle",
            AuthPhase::WaitingForCode => "waiting_for_code",
            AuthPhase::WaitingForUserConfirm => "waiting_for_user_confirm",
            AuthPhase::Success => "success",
            AuthPhase::Timeout => "timeout",
            AuthPhase::Failed(ref msg) => {
                if msg.contains("未购买") {
                    "not_purchased"
                } else if msg.contains("地区") {
                    "region_blocked"
                } else {
                    "failed"
                }
            }
        };

        // 转换账号信息（不包含 refresh_token）
        let account_info = p.account_info.map(|a| MicrosoftAccountInfo {
            username: a.username,
            uuid: a.uuid,
            access_token: a.access_token,
            xbox_user_hash: a.xbox_user_hash,
            skin_url: a.skin_url,
            cape_url: a.cape_url,
        });

        Self {
            phase: phase_str.to_string(),
            user_code: p.user_code,
            verification_uri: p.verification_uri,
            expires_in: p.expires_in,
            poll_interval: p.poll_interval,
            message: p.message,
            error_detail: p.error_detail,
            account_info,
        }
    }
}

/// 前端可见的微软账号信息
///
/// Bug-004 修复：不再包含 refresh_token 字段
/// refresh_token 仅在后端加密存储（account_store.rs），用于静默刷新
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MicrosoftAccountInfo {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub xbox_user_hash: String,
    pub skin_url: Option<String>,
    pub cape_url: Option<String>,
}

impl From<crate::managers::auth_flow::MicrosoftAccount> for MicrosoftAccountInfo {
    fn from(a: crate::managers::auth_flow::MicrosoftAccount) -> Self {
        // 转换时丢弃 refresh_token（不下发到前端）
        MicrosoftAccountInfo {
            username: a.username,
            uuid: a.uuid,
            access_token: a.access_token,
            xbox_user_hash: a.xbox_user_hash,
            skin_url: a.skin_url,
            cape_url: a.cape_url,
        }
    }
}

/// 阶段一：发起设备授权
/// 返回验证码和验证网页，供前端展示给用户
#[command]
pub async fn ms_auth_start() -> Result<MicrosoftAuthStatus, String> {
    info!("[命令] ms_auth_start - 发起微软设备授权");

    let progress = {
        let mut manager = AUTH_MANAGER.lock().await;
        manager.start_device_flow().await?
    };

    Ok(progress.into())
}

/// 阶段二+三：轮询检查授权状态
/// 前端需要定时调用此接口，直到 phase 变为 "success" 或 "timeout"
/// 返回当前认证进度状态
#[command]
pub async fn ms_auth_poll() -> Result<MicrosoftAuthStatus, String> {
    info!("[命令] ms_auth_poll - 轮询检查授权状态");

    // 首先检查当前状态
    let (phase, needs_continuation) = {
        let manager = AUTH_MANAGER.lock().await;
        let progress = manager.get_progress();

        // 如果已经完成所有流程，直接返回
        if progress.phase == AuthPhase::Success && progress.account_info.is_some() {
            return Ok(progress.into());
        }

        (progress.phase.clone(), progress.phase == AuthPhase::Success && progress.account_info.is_none())
    };

    // 如果是等待用户确认状态，轮询微软令牌
    if phase == AuthPhase::WaitingForUserConfirm {
        let poll_result = {
            let mut manager = AUTH_MANAGER.lock().await;
            manager.poll_for_ms_token().await
        };

        match poll_result {
            Ok(_) => {
                // 令牌获取成功，继续执行 Xbox/XSTS/Minecraft 流程
            }
            Err(e) if e == "authorization_pending" => {
                // 用户还没确认，继续等待
                let manager = AUTH_MANAGER.lock().await;
                return Ok(manager.get_progress().into());
            }
            Err(_e) => {
                // 其他错误（超时、拒绝等）
                let manager = AUTH_MANAGER.lock().await;
                return Ok(manager.get_progress().into());
            }
        }
    }

    // 检查是否需要继续执行 Xbox/XSTS/Minecraft 流程
    if needs_continuation {
        info!("微软令牌已获取，继续执行 Xbox/XSTS/Minecraft 流程...");

        let ms_token = {
            let manager = AUTH_MANAGER.lock().await;
            manager.get_ms_token()
        };

        if let Some(token) = ms_token {
            let result = {
                let manager = AUTH_MANAGER.lock().await;
                manager.continue_auth_flow(&token).await
            };

            match result {
                Ok(account_info) => {
                    // Bug A-05 修复(方案B): 统一使用新流程保存账号（含 refresh_token），
                    // 避免旧认证流程丢失 refresh_token 导致无法静默刷新。
                    save_account_to_store(&account_info);
                    let mut manager = AUTH_MANAGER.lock().await;
                    manager.progress.account_info = Some(account_info);
                    manager.progress.message = Some("登录成功!".to_string());
                    manager.reset_auth_state(); // 登录完成，重置状态
                }
                Err(e) => {
                    let mut manager = AUTH_MANAGER.lock().await;
                    manager.progress.phase = AuthPhase::Failed(e.clone());
                    manager.progress.error_detail = Some(e);
                    manager.reset_auth_state(); // 登录失败，重置状态
                }
            }
        }
    }

    let manager = AUTH_MANAGER.lock().await;
    let final_progress = manager.get_progress();
    Ok(final_progress.into())
}

/// 完整的微软登录流程（合并版）
/// 适用于不需要前端手动控制轮询的场景
/// 注意：此接口会阻塞直到用户完成授权或超时
#[command]
pub async fn ms_auth_full_login() -> Result<MicrosoftAccountInfo, String> {
    info!("[命令] ms_auth_full_login - 开始完整登录流程");

    // 取消检查点：在开始登录前检查
    if crate::auth::check_cancel().await {
        info!("[命令] ms_auth_full_login - 登录已取消（开始前）");
        return Err("登录已取消".to_string());
    }

    let ms_token = {
        let mut manager = AUTH_MANAGER.lock().await;

        // 检查当前状态
        let progress = manager.get_progress();

        // 如果已经有令牌和账号信息，说明已经完成
        if progress.phase == AuthPhase::Success {
            if let Some(ref account) = progress.account_info {
                info!("登录流程已完成后，跳过设备授权");
                // 返回已有的账号信息（不含 refresh_token）
                return Ok(account.clone().into());
            }
        }

        // 如果正在等待用户确认，说明已经发起了设备授权
        if progress.phase == AuthPhase::WaitingForUserConfirm {
            // 直接进入轮询
        } else {
            // 发起新的设备授权
            let progress = manager.start_device_flow().await?;
            info!("设备授权已发起，验证码: {:?}", progress.user_code);
        }

        // 读取动态轮询间隔
        let poll_secs = manager.get_poll_interval_secs();

        // 阶段二+三：轮询等待用户授权
        loop {
            // 等待轮询间隔（使用微软建议的动态间隔）
            tokio::time::sleep(std::time::Duration::from_secs(poll_secs as u64)).await;

            // 取消检查点：每次轮询前检查是否已被取消
            if crate::auth::check_cancel().await {
                info!("[命令] ms_auth_full_login - 登录已取消（轮询中）");
                manager.reset_auth_state();
                return Err("登录已取消".to_string());
            }

            let poll_result = manager.poll_for_ms_token().await;

            match poll_result {
                Ok(token) => {
                    // 成功获取令牌，退出循环
                    break token;
                }
                Err(e) if e == "authorization_pending" => {
                    // 用户还没确认，继续等待
                    continue;
                }
                Err(e) => {
                    error!("授权轮询出错: {}", e);
                    return Err(e);
                }
            }
        }
    };

    // 取消检查点：在执行 Xbox/XSTS/Minecraft 认证前检查
    if crate::auth::check_cancel().await {
        info!("[命令] ms_auth_full_login - 登录已取消（令牌链前）");
        return Err("登录已取消".to_string());
    }

    // 阶段四~七：执行 Xbox/XSTS/Minecraft 认证
    let account = {
        let manager = AUTH_MANAGER.lock().await;
        manager.continue_auth_flow(&ms_token).await?
    };

    // 更新管理器中的账号信息
    {
        let mut manager = AUTH_MANAGER.lock().await;
        manager.progress.account_info = Some(account.clone());
        manager.progress.message = Some("登录成功!".to_string());
    }

    // Bug A-05 修复(方案B): 统一使用新流程保存账号（含 refresh_token），
    // 避免旧认证流程丢失 refresh_token 导致 access_token 过期后无法静默刷新。
    save_account_to_store(&account);

    info!(
        "微软账号登录成功: {} ({}, access={})",
        account.username, account.uuid, mask_token(&account.access_token)
    );

    Ok(account.into())
}

/// 阶段八：使用刷新令牌静默登录
///
/// 注意：refresh_token 仅作为入参传入，绝不在响应中返回。
#[command]
pub async fn ms_auth_refresh(refresh_token: String) -> Result<MicrosoftAccountInfo, String> {
    info!("[命令] ms_auth_refresh - 使用刷新令牌静默登录");

    // 刷新微软访问令牌
    let ms_token = {
        let manager = AUTH_MANAGER.lock().await;
        manager.refresh_access_token(&refresh_token).await?
    };

    // 使用 continue_auth_flow 执行 Xbox/XSTS/Minecraft 认证
    let account = {
        let manager = AUTH_MANAGER.lock().await;
        manager.continue_auth_flow(&ms_token).await?
    };

    // 更新管理器中的账号信息
    {
        let mut manager = AUTH_MANAGER.lock().await;
        manager.set_ms_token(ms_token);
        manager.progress.account_info = Some(account.clone());
        manager.progress.phase = AuthPhase::Success;
        manager.progress.message = Some("登录成功!".to_string());
    }

    info!(
        "静默登录成功: {} ({}, access={})",
        account.username, account.uuid, mask_token(&account.access_token)
    );

    Ok(account.into())
}

/// 获取当前认证状态（不触发轮询）
#[command]
pub async fn ms_auth_get_status() -> Result<MicrosoftAuthStatus, String> {
    let manager = AUTH_MANAGER.lock().await;
    Ok(manager.get_progress().into())
}

/// Bug A-05 修复(方案B): 将旧流程的 MicrosoftAccount 转换为 StoredAccount 并保存到 token_store。
///
/// 统一使用新流程的存储后端，确保 refresh_token 被持久化，避免 access_token
/// 过期后无法静默刷新。保存失败仅记录警告，不阻断登录成功返回。
fn save_account_to_store(account: &crate::managers::auth_flow::MicrosoftAccount) {
    let stored = StoredAccount {
        username: account.username.clone(),
        uuid: account.uuid.clone(),
        access_token: account.access_token.clone(),
        refresh_token: account.refresh_token.clone(),
        xbox_user_hash: account.xbox_user_hash.clone(),
        skin_url: account.skin_url.clone(),
        cape_url: account.cape_url.clone(),
        // is_selected 和 created_at 由 token_store::save_account 的字段级合并保留旧值 (Bug A-06 修复)
        is_selected: false,
        created_at: account.created_at.clone(),
        last_login_at: Some(chrono::Utc::now().to_rfc3339()),
    };
    if let Err(e) = token_store::save_account(stored) {
        warn!("[命令] 保存账号到 token_store 失败: {}", e);
    }
}
