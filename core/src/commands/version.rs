use crate::managers::version_download::{
    DownloadError, DownloadProgress, DownloadStatus, VersionDownloadManager,
};
use crate::managers::version_download::downloader::DownloadControl;
use crate::managers::minecraft_downloader::{MinecraftDownloader, should_include_library};
use crate::managers::mod_loader_manager::{LoaderInstallRequest, ModLoaderManager, ModLoaderType};
use crate::commands::database::DatabaseAppState;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
// Bug-023 修复: 使用 parking_lot::Mutex 替代 std::sync::Mutex，
// parking_lot::Mutex 不会中毒（poisoning），lock() 直接返回 guard 而非 Result，
// 避免持有锁期间线程 panic 导致后续 .lock().unwrap() 永久 panic 的问题。
use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, State};
use tracing::{info, error, warn};

/// 模组加载器安装规格 (传递给 download_version 命令的可选参数)
///
/// 启动器在下载原版 Minecraft 后, 若指定了 loader, 则自动调用
/// ModLoaderManager 安装对应加载器 profile JSON, 生成独立的版本目录
/// (如 "1.20.1-fabric"), 该版本通过 inheritsFrom 引用原版版本。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModLoaderSpec {
    /// 加载器类型
    pub loader: ModLoaderType,
    /// 加载器版本号 (来自 LoaderVersion.version)
    pub loader_version: String,
}

/// 下载速度跟踪器
///
/// 基于指数移动平均（EMA）平滑瞬时速度，避免数值剧烈抖动。
/// 每次 update 传入当前累计已下载字节数，返回平滑后的速度（字节/秒）。
struct SpeedTracker {
    last_update: Instant,
    last_bytes: u64,
    speed_bps: f64,
}

impl SpeedTracker {
    fn new() -> Self {
        Self {
            last_update: Instant::now(),
            last_bytes: 0,
            speed_bps: 0.0,
        }
    }

    /// 更新当前已下载字节数，返回平滑后的速度（字节/秒）。
    /// 两次 update 间隔过短（<50ms）时不更新，避免除零和噪声。
    fn update(&mut self, current_bytes: u64) -> f64 {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_update).as_secs_f64();
        if elapsed < 0.05 {
            return self.speed_bps;
        }
        let delta = current_bytes.saturating_sub(self.last_bytes);
        let instant_speed = delta as f64 / elapsed;
        // EMA: 平滑系数 0.3, 兼顾响应性和稳定性
        self.speed_bps = self.speed_bps * 0.7 + instant_speed * 0.3;
        self.last_update = now;
        self.last_bytes = current_bytes;
        self.speed_bps
    }

    /// 根据 total/done 和当前速度估算剩余秒数
    fn eta(&self, total: u64, done: u64) -> u64 {
        if self.speed_bps <= 0.0 || done >= total {
            return 0;
        }
        ((total - done) as f64 / self.speed_bps) as u64
    }
}

/// 作用域结束时自动中止关联任务 (用于清理轮询任务)
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub struct DownloadState {
    pub manager: Arc<Mutex<Option<VersionDownloadManager>>>,
}

impl DownloadState {
    pub fn new(base_path: PathBuf) -> Self {
        let manager = VersionDownloadManager::new(base_path);
        Self {
            manager: Arc::new(Mutex::new(Some(manager))),
        }
    }

    fn with_manager<F, R>(&self, f: F) -> Result<R, String>
    where
        F: FnOnce(&VersionDownloadManager) -> Result<R, DownloadError>,
    {
        // Bug-023 修复: parking_lot::Mutex::lock() 直接返回 guard，无需 unwrap
        let guard = self.manager.lock();
        let manager = guard
            .as_ref()
            .ok_or_else(|| "Download manager not initialized".to_string())?;
        f(manager).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DownloadProgressResponse {
    pub version_id: String,
    pub status: String,
    pub progress: Option<u64>,
    pub total: Option<u64>,
    pub speed: f64,
    pub eta: u64,
    pub error: Option<String>,
}

impl From<DownloadProgress> for DownloadProgressResponse {
    fn from(p: DownloadProgress) -> Self {
        let (status, progress, total, error) = match p.status {
            DownloadStatus::Idle => ("idle".to_string(), None, None, None),
            DownloadStatus::Fetching => ("fetching".to_string(), None, None, None),
            DownloadStatus::Downloading { progress, total } => {
                ("downloading".to_string(), Some(progress), Some(total), None)
            }
            DownloadStatus::Verifying => ("verifying".to_string(), None, None, None),
            DownloadStatus::Extracting => ("extracting".to_string(), None, None, None),
            DownloadStatus::Paused => ("paused".to_string(), None, None, None),
            DownloadStatus::Completed => ("completed".to_string(), None, None, None),
            DownloadStatus::Failed(e) => ("failed".to_string(), None, None, Some(e)),
            DownloadStatus::Cancelled => ("cancelled".to_string(), None, None, None),
        };

        Self {
            version_id: p.version_id,
            status,
            progress,
            total,
            speed: p.speed,
            eta: p.eta,
            error,
        }
    }
}

#[tauri::command]
pub async fn fetch_version_manifest(
    download_state: State<'_, DownloadState>,
) -> Result<String, String> {
    info!("Fetching version manifest via manager");
    
    let manager = {
        // Bug-023 修复: parking_lot::Mutex::lock() 直接返回 guard，无需 unwrap
        let guard = download_state.inner().manager.lock();
        guard.as_ref().cloned()
    };
    
    let manager = match manager {
        Some(m) => m,
        None => {
            error!("Download manager not initialized");
            return Err("Download manager not initialized".to_string());
        }
    };
    
    let manifest = manager.fetch_version_manifest().await
        .map_err(|e| format!("Failed to fetch manifest: {}", e))?;
    
    Ok(serde_json::to_string(&manifest).unwrap())
}

#[tauri::command]
pub async fn download_version(
    app: AppHandle,
    version_id: String,
    download_state: State<'_, DownloadState>,
    db_state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
    mod_loaders: Option<Vec<ModLoaderSpec>>,
    isolated: Option<bool>,
    display_name: Option<String>,
) -> Result<(), String> {
    crate::utils::validate_version_id(&version_id)?;
    info!(
        "Downloading version: {} (mod_loaders: {:?}, isolated: {})",
        version_id,
        mod_loaders,
        isolated.unwrap_or(false)
    );

    // 从配置读取游戏目录（支持用户在设置中自定义路径）
    let game_directory = {
        let config = config_state.config_manager.get_config().map_err(|e| e.to_string())?;
        config.game.game_directory.clone()
    };

    // 克隆 manager 以便在异步上下文中使用
    let manager = {
        // Bug-023 修复: parking_lot::Mutex::lock() 直接返回 guard，无需 unwrap
        let guard = download_state.inner().manager.lock();
        guard.as_ref().cloned()
    };

    let manager = match manager {
        Some(m) => m,
        None => {
            error!("Download manager not initialized");
            return Err("Download manager not initialized".to_string());
        }
    };

    // 获取版本信息
    let manifest = manager.fetch_version_manifest().await
        .map_err(|e| format!("Failed to fetch manifest: {}", e))?;
    
    let version_info = manifest.versions.iter()
        .find(|v| v.id == version_id)
        .cloned()
        .ok_or_else(|| "Version not found in manifest".to_string())?;

    // 克隆 AppHandle 用于后台任务
    let app_clone = app.clone();
    let version_id_clone = version_id.clone();
    let version_info_clone = version_info.clone();
    // 克隆 manager 用于异步任务中的取消检查
    let manager_for_task = manager.clone();
    // 克隆给监控任务: 失败时把任务状态写回管理器, 供刷新后查询
    let manager_for_monitor = manager.clone();
    // 模组加载器规格列表克隆 (用于原版下载完成后依次安装每个加载器)
    let mod_loaders_for_task = mod_loaders.clone();
    // 版本隔离设置: 原版和该次下载生成的加载器版本共用同一选择
    let isolated_for_task = isolated.unwrap_or(false);
    // 自定义实例名称 (显示名称): 仅保存到数据库, 不改变版本 ID 与目录
    let display_name_for_task = display_name
        .as_deref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    // 依赖标记:
    // - 勾选加载器时, 本次下载的原版目录只是加载器的"前置", 版本管理列表中隐藏;
    // - 仅下载原版时显式标记为 false, 确保它作为独立版本显示.
    let has_mod_loaders = mod_loaders.as_ref().map(|v| !v.is_empty()).unwrap_or(false);
    // 与下载器一致地解析实际游戏目录 (相对路径基于 ZTY 数据目录)
    let data_dir = crate::utils::get_app_base_dir();
    let mc_dir = crate::utils::resolve_game_dir(&data_dir, &game_directory);
    let versions_root = mc_dir.join("versions");
    // 本次下载的版本 ID 一律带时间戳后缀, 保证重复下载同名版本不会互相覆盖.
    // 后缀只用于目录与数据库主键, 前端展示时由 utils::version_display_id 去掉.
    let timestamp_tag = chrono::Local::now().format("%Y%m%d%H%M%S%3f").to_string();
    let vanilla_unique_id = crate::utils::unique_version_id(&versions_root, &version_id, &timestamp_tag);
    // 原版下载的暂存目录 (下载器按清单 ID 写文件, 完成后整体迁移到唯一 ID 目录)
    let vanilla_version_dir = versions_root.join(&version_id);
    let version_already_exists = is_version_dir_complete(&vanilla_version_dir, &version_id);
    let dependency_only_for_task: Option<bool> = if has_mod_loaders { Some(true) } else { Some(false) };
    // 游戏目录克隆 (用于加载器安装)
    let game_directory_for_task = game_directory.clone();
    let data_dir_for_task = data_dir.clone();
    
    // 获取数据库引用
    let db_arc = db_state.inner().database.clone();

    // 启动后台下载任务 (Bug-005 修复: 捕获 JoinHandle, 失败时通知前端)
    let app_for_error = app.clone();
    let vid_for_error = version_id.clone();
    let version_dir_for_error = vanilla_version_dir.clone();
    let unique_dir_for_error = versions_root.join(&vanilla_unique_id);
    let timestamp_tag_for_task = timestamp_tag.clone();
    let vanilla_unique_id_for_task = vanilla_unique_id.clone();
    let versions_root_for_task = versions_root.clone();
    {
        let mut downloads = manager_for_task.downloads.lock().unwrap();
        let active = downloads
            .get(&version_id_clone)
            .map(|p| {
                matches!(
                    p.status,
                    crate::managers::version_download::DownloadStatus::Fetching
                        | crate::managers::version_download::DownloadStatus::Downloading { .. }
                        | crate::managers::version_download::DownloadStatus::Verifying
                        | crate::managers::version_download::DownloadStatus::Extracting
                        | crate::managers::version_download::DownloadStatus::Paused
                )
            })
            .unwrap_or(false);
        if active {
            return Err("该版本正在下载中，请等待当前任务完成或先取消".to_string());
        }
        downloads.insert(
            version_id_clone.clone(),
            crate::managers::version_download::DownloadProgress {
                version_id: version_id_clone.clone(),
                status: crate::managers::version_download::DownloadStatus::Fetching,
                speed: 0.0,
                eta: 0,
            },
        );
    }
    let join_handle = tokio::spawn(async move {
        // === 使用 MinecraftDownloader 完整下载版本 ===
        // data_dir_for_task = ZTY 数据根目录, game_directory 从配置读取（默认 ".minecraft"）
        let data_dir_for_thread = data_dir_for_task.clone();

        let app_for_thread = app_clone.clone();
        let vid_for_thread = version_id_clone.clone();
        let vi_for_thread = version_info_clone.clone();
        let db_arc_for_thread = db_arc.clone();

        // 暂停/取消控制: 由轮询任务根据 manager 中记录的状态驱动
        let control = Arc::new(DownloadControl::new());

        // 使用配置中的游戏目录创建下载器（相对路径基于 ZTY 数据目录）
        let downloader = MinecraftDownloader::with_game_directory(data_dir_for_thread.clone(), game_directory.clone())
            .with_control(control.clone());

        // 版本目录路径（用于取消时清理文件）
        let version_dir = downloader.versions_dir().join(&vid_for_thread);
        if !version_already_exists {
            let _ = std::fs::create_dir_all(&version_dir);
            let _ = std::fs::write(
                version_dir.join(".zty-incomplete"),
                chrono::Utc::now().to_rfc3339(),
            );
        }

        // 在下载管理器中注册此下载。
        //
        // Bug 修复: 原实现 `if !downloads.contains_key(...)` 保留了上一次 cancel_download
        // 写入的 `Cancelled` 状态, 导致用户取消一次后再下载同版本会被立即判定为已取消,
        // 永远无法重新下载。
        //
        // 新实现: 始终用 `Fetching` 状态覆盖, 清除任何残留的 `Cancelled` 标记。
        // - 竞态场景 (用户在任务启动前点取消): `cancel_download` 写入 `Cancelled`,
        //   随后任务启动覆盖为 `Fetching`, 用户可在任务启动后再次取消。这种罕见竞态
        //   比所有重新下载都失败的 bug 可接受得多。
        // - 正常重新下载: 残留的 `Cancelled` 被覆盖为 `Fetching`, 下载正常进行。
        {
            let mut downloads = manager_for_task.downloads.lock().unwrap();
            downloads.insert(
                vid_for_thread.clone(),
                crate::managers::version_download::DownloadProgress {
                    version_id: vid_for_thread.clone(),
                    status: crate::managers::version_download::DownloadStatus::Fetching,
                    speed: 0.0,
                    eta: 0,
                },
            );
        }

        // 取消检查宏: 检查到取消时清理已下载文件并 emit cancelled 事件
        macro_rules! check_cancel {
            () => {{
                if manager_for_task.is_cancelled(&vid_for_thread) {
                    info!("[downloader] 下载已取消，清理版本目录: {:?}", version_dir);
                    let _ = std::fs::remove_dir_all(&version_dir);
                    let _ = app_for_thread.emit("version-download-progress", DownloadProgressResponse {
                        version_id: vid_for_thread.clone(),
                        status: "cancelled".to_string(),
                        progress: None, total: None, speed: 0.0, eta: 0, error: None,
                    });
                    return Err("下载已取消".to_string());
                }
            }};
        }

        // 暂停检查宏: 暂停时挂起, 取消时按取消流程清理
        macro_rules! check_pause {
            () => {{
                if let Err(e) = control.wait_while_paused().await {
                    check_cancel!();
                    return Err(e);
                }
            }};
        }

        // 步骤1: 获取版本清单 & JSON
        info!("[downloader] Fetching version manifest...");
        let _ = app_for_thread.emit("version-download-progress", DownloadProgressResponse {
            version_id: vid_for_thread.clone(),
            status: "fetching".to_string(),
            progress: Some(0),
            total: Some(100),
            speed: 0.0, eta: 0, error: None,
        });

        check_cancel!();

        let version_json = downloader.get_version_json(&vid_for_thread).await
            .map_err(|e| format!("获取版本 JSON 失败: {}", e))?;

        check_cancel!();

        // 计算各阶段总字节大小 (用于显示真实进度)
        let jar_size = version_json.downloads.client.size.unwrap_or(0) as u64;
        let libs_size: u64 = version_json.libraries.iter()
            .filter(|lib| should_include_library(lib))
            .filter_map(|lib| lib.downloads.as_ref().and_then(|d| d.artifact.as_ref()).and_then(|a| a.size).map(|s| s as u64))
            .sum();

        // Bug D-10 修复: 使用镜像源请求 asset index, 而非直接请求官方 URL
        // 尝试从版本 JSON asset index 中获取资源总大小
        let mut asset_index_content_opt: Option<String> = None;
        for base in &downloader.sources.asset_index_base_urls {
            let index_url = if !base.is_empty() {
                format!("{}/indexes/{}.json", base.trim_end_matches('/'), version_json.asset_index.id)
            } else {
                version_json.asset_index.url.clone()
            };
            if let Ok(content) = downloader.fetch_text(&index_url).await {
                asset_index_content_opt = Some(content);
                break;
            }
        }
        let assets_size: u64 = if let Some(ref content) = asset_index_content_opt {
            match serde_json::from_str::<serde_json::Value>(content) {
                Ok(v) => v.get("objects")
                    .and_then(|o| o.as_object())
                    .map(|obj| obj.values()
                        .filter_map(|x| x.get("size").and_then(|s| s.as_u64()))
                        .sum::<u64>())
                    .unwrap_or(0),
                Err(_) => 0,
            }
        } else {
            0
        };

        // 总下载字节 = JAR + 库 + 资源
        let grand_total_bytes = jar_size.saturating_add(libs_size).saturating_add(assets_size);
        info!("[downloader] 计算总大小: jar={}, libs={}, assets={}, total={}",
            jar_size, libs_size, assets_size, grand_total_bytes);

        // 选择显示用的 total 值（仅用于前端进度百分比计算，不影响实际下载字节数）。
        //
        // Bug 修复: 当 asset index 获取失败时 (assets_size = 0), 如果 jar/lib 有值,
        // 需要给出一个合理的默认估算值, 否则前端显示的 total 仅有 JAR+库的几十 MB,
        // 用户会觉得"大小对不上"(比第一次下载时显示的几百 MB 少了很多)。
        let total_for_emission = if grand_total_bytes > 0 {
            grand_total_bytes
        } else if jar_size.saturating_add(libs_size) > 0 {
            // 资源大小未知但 JAR 和库已知 → 加上典型资源大小 (~400MB)
            warn!("[downloader] asset index 获取失败导致 assets_size=0, 使用默认资源大小估算");
            jar_size.saturating_add(libs_size).saturating_add(400 * 1024 * 1024)
        } else {
            // 所有大小都未知 → 典型 MC 客户端 (~60MB) + 库 (~20MB) + 资源 (~400MB)
            warn!("[downloader] 所有阶段大小均为 0, 使用总默认估算值");
            500 * 1024 * 1024
        };

        let max_download_progress = total_for_emission.saturating_mul(95) / 100;

        // 使用一个 Mutex 跟踪已下载字节
        // Bug-023 修复: 使用 parking_lot::Mutex（非中毒）
        let done_bytes = Arc::new(parking_lot::Mutex::new(0u64));
        // 速度跟踪器: 共享给各阶段回调, 基于累计已下载字节计算 EMA 平滑速度和 ETA
        let speed_tracker = Arc::new(parking_lot::Mutex::new(SpeedTracker::new()));

        // 为各阶段定义权重区间
        // 阶段划分：JAR (0..jar_size) + 库 (jar_size..jar_size+libs_size) + 资源 (jar_size+libs_size..grand_total)
        let libs_start = jar_size;
        let assets_start = jar_size.saturating_add(libs_size);

        // 发送初始进度事件
        let _ = app_clone.emit("version-download-progress", DownloadProgressResponse {
            version_id: version_id_clone.clone(),
            status: "downloading".to_string(),
            progress: Some(0),
            total: Some(total_for_emission),
            speed: 0.0, eta: 0, error: None,
        });

        // 小工具：按阶段累加并发射事件（含速度和 ETA 计算）
        let emit_at = |done: u64| {
            let clamped = done.min(max_download_progress);
            let (speed, eta) = {
                let mut tracker = speed_tracker.lock();
                let s = tracker.update(clamped);
                let e = tracker.eta(total_for_emission, clamped);
                (s, e)
            };
            let _ = app_for_thread.emit("version-download-progress", DownloadProgressResponse {
                version_id: vid_for_thread.clone(),
                status: "downloading".to_string(),
                progress: Some(clamped),
                total: Some(total_for_emission),
                speed, eta, error: None,
            });
        };

        // Bug D-07 修复: 创建取消标志, 通过轮询 manager 的取消状态来设置,
        // 传递给底层下载方法 (download_libraries_with_cancel / download_assets_with_cancel)
        // 实现下载过程中(而非仅阶段边界)的取消响应.
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let manager_for_poll = manager_for_task.clone();
        let vid_for_poll = vid_for_thread.clone();
        let cancel_flag_for_poll = cancel_flag.clone();
        let control_for_poll = control.clone();
        let poll_handle = tokio::spawn(async move {
            loop {
                if manager_for_poll.is_cancelled(&vid_for_poll) {
                    cancel_flag_for_poll.store(true, Ordering::SeqCst);
                    control_for_poll.cancel();
                    break;
                }
                // 同步暂停状态: 任务结束后轮询由 AbortOnDrop 中止
                if manager_for_poll.is_paused(&vid_for_poll) {
                    control_for_poll.pause();
                } else {
                    control_for_poll.resume();
                }
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        });
        let _poll_guard = AbortOnDrop(poll_handle);

        // 步骤2: 下载客户端 JAR
        info!("[downloader] Downloading client JAR (size: {})...", jar_size);
        check_cancel!();
        check_pause!();
        // Bug D-05 修复: 传递进度回调, JAR 下载期间也报告进度, 避免 UI 一直显示 0%
        let done_bytes_for_jar = done_bytes.clone();
        let app_for_jar = app_for_thread.clone();
        let vid_for_jar = vid_for_thread.clone();
        let tracker_for_jar = speed_tracker.clone();
        let jar_total_for_cb = jar_size;
        // Bug 修复: 跟踪已报告的最大进度, 确保 download_version_jar 内部重试时进度只增不减
        let max_jar_progress = Arc::new(parking_lot::Mutex::new(0u64));
        let jar_progress_cb = move |downloaded: u64, _total: u64| {
            let raw = downloaded.min(jar_total_for_cb);
            // 确保进度只增不减: 重试时 underlying 回调会从 0 重新开始,
            // 但我们用 max_jar_progress 钳位到已报告过的最大值。
            let current = {
                let mut max_val = max_jar_progress.lock();
                if raw > *max_val {
                    *max_val = raw;
                }
                *max_val
            };
            {
                let mut g = done_bytes_for_jar.lock();
                *g = current;
            }
            let emitted = current.min(max_download_progress);
            let (speed, eta) = {
                let mut tracker = tracker_for_jar.lock();
                let s = tracker.update(emitted);
                let e = tracker.eta(total_for_emission, emitted);
                (s, e)
            };
            let _ = app_for_jar.emit("version-download-progress", DownloadProgressResponse {
                version_id: vid_for_jar.clone(),
                status: "downloading".to_string(),
                progress: Some(emitted),
                total: Some(total_for_emission),
                speed, eta, error: None,
            });
        };
        let jar_result = downloader.download_version_jar(&version_json, Some(&jar_progress_cb)).await;
        match jar_result {
            Ok(_) => {},
            Err(e) => {
                // Bug 修复: 取消下载时清理版本目录 (JSON 已写入磁盘, 但 JAR 未完成)
                if cancel_flag.load(Ordering::SeqCst) {
                    check_cancel!();
                }
                return Err(format!("下载客户端 JAR 失败: {}", e));
            }
        }

        // JAR 下载完成，设置 done_bytes 到 jar_size
        {
            // Bug-023 修复: parking_lot::Mutex::lock() 直接返回 guard
            let mut g = done_bytes.lock();
            *g = libs_start;
        }
        emit_at(libs_start);

        // 步骤3: 下载库文件
        info!("[downloader] Downloading libraries (total: {})...", libs_size);
        check_cancel!();
        check_pause!();
        let done_bytes_cb = done_bytes.clone();
        let libs_total_for_cb = libs_size;
        let app_for_libs = app_for_thread.clone();
        let vid_for_libs = vid_for_thread.clone();
        let tracker_for_libs = speed_tracker.clone();
        let max_libs_progress = Arc::new(parking_lot::Mutex::new(libs_start));
        let result = downloader.download_libraries_with_cancel(&version_json, Box::new(move |pct, _msg| {
            // pct 是 0..100 的库阶段百分比，将其转换为字节
            let libs_done_bytes = if libs_total_for_cb > 0 {
                ((pct / 100.0) * libs_total_for_cb as f64) as u64
            } else {
                0
            };
            let raw = libs_start.saturating_add(libs_done_bytes);
            // 确保进度只增不减
            let current = {
                let mut max_val = max_libs_progress.lock();
                if raw > *max_val {
                    *max_val = raw;
                }
                *max_val
            };
            {
                let mut g = done_bytes_cb.lock();
                *g = current;
            }
            // 计算平滑速度和 ETA
            let emitted = current.min(max_download_progress);
            let (speed, eta) = {
                let mut tracker = tracker_for_libs.lock();
                let s = tracker.update(emitted);
                let e = tracker.eta(total_for_emission, emitted);
                (s, e)
            };
            let _ = app_for_libs.emit("version-download-progress", DownloadProgressResponse {
                version_id: vid_for_libs.clone(),
                status: "downloading".to_string(),
                progress: Some(emitted),
                total: Some(total_for_emission),
                speed, eta, error: None,
            });
        }), Some(cancel_flag.clone())).await;
        let result = match result {
            Ok(r) => r,
            Err(e) => {
                // Bug D-07 修复: 下载失败时检查是否因取消触发, 若是则走取消清理路径
                if cancel_flag.load(Ordering::SeqCst) {
                    check_cancel!();
                }
                return Err(format!("下载库文件失败: {}", e));
            }
        };
        info!("[downloader] Libraries downloaded: {}", result);

        // 阶段结束：更新为完整的 libs 大小
        {
            // Bug-023 修复: parking_lot::Mutex::lock() 直接返回 guard
            let mut g = done_bytes.lock();
            *g = assets_start;
        }
        emit_at(assets_start);

        // 步骤4: 下载资源文件
        info!("[downloader] Downloading assets (total: {})...", assets_size);
        check_cancel!();
        check_pause!();
        let done_bytes_cb = done_bytes.clone();
        let assets_total_for_cb = assets_size;
        let app_for_assets = app_for_thread.clone();
        let vid_for_assets = vid_for_thread.clone();
        let tracker_for_assets = speed_tracker.clone();
        let max_assets_progress = Arc::new(parking_lot::Mutex::new(assets_start));
        let assets_count = downloader.download_assets_with_cancel(&version_json, Box::new(move |pct, _msg| {
            let assets_done_bytes = if assets_total_for_cb > 0 {
                ((pct / 100.0) * assets_total_for_cb as f64) as u64
            } else {
                0
            };
            let raw = assets_start.saturating_add(assets_done_bytes);
            // 确保进度只增不减
            let current = {
                let mut max_val = max_assets_progress.lock();
                if raw > *max_val {
                    *max_val = raw;
                }
                *max_val
            };
            {
                let mut g = done_bytes_cb.lock();
                *g = current;
            }
            // 计算平滑速度和 ETA
            let emitted = current.min(max_download_progress);
            let (speed, eta) = {
                let mut tracker = tracker_for_assets.lock();
                let s = tracker.update(emitted);
                let e = tracker.eta(total_for_emission, emitted);
                (s, e)
            };
            let _ = app_for_assets.emit("version-download-progress", DownloadProgressResponse {
                version_id: vid_for_assets.clone(),
                status: "downloading".to_string(),
                progress: Some(emitted),
                total: Some(total_for_emission),
                speed, eta, error: None,
            });
        }), Some(cancel_flag.clone()), true).await;
        let assets_count = match assets_count {
            Ok(r) => r,
            Err(e) => {
                // Bug D-07 修复: 下载失败时检查是否因取消触发, 若是则走取消清理路径
                if cancel_flag.load(Ordering::SeqCst) {
                    check_cancel!();
                }
                return Err(format!("下载资源文件失败: {}", e));
            }
        };
        info!("[downloader] Assets downloaded: {}", assets_count);

        // 步骤5: 准备数据库记录, 但先不写入.
        // 只有确认整个流程 (含加载器安装) 结束后才落库, 避免用户中断下载/安装后
        // 数据库残留一条"幽灵版本" (文件夹不存在但启动器仍显示).
        // 下载阶段按清单 ID 写到 versions/<基础 ID>/, 这里整体迁移成唯一 ID 目录:
        // - 暂存目录是本次新建的 → 直接 rename (同盘瞬间完成)
        // - 暂存目录是用户原有的完整版本 → 保留原目录, 把文件复制/硬链接到新目录
        // 迁移后 <ID>.json / <ID>.jar 都要改名, 并把 JSON 的 id 字段改成新 ID,
        // 否则启动器按新 ID 找不到 JAR, 版本会因为"缺少客户端 JAR"而启动失败.
        let final_vanilla_id = vanilla_unique_id_for_task.clone();
        let final_version_dir = downloader.versions_dir().join(&final_vanilla_id);
        let migration_result: Result<serde_json::Value, String> = (|| {
            if final_version_dir.exists() {
                let reserved_empty = std::fs::read_dir(&final_version_dir)
                    .map(|mut it| it.next().is_none())
                    .unwrap_or(false);
                if reserved_empty {
                    std::fs::remove_dir(&final_version_dir)
                        .map_err(|e| format!("清理预留版本目录失败: {}", e))?;
                }
            }
            if !final_version_dir.exists() {
                if version_already_exists {
                    std::fs::create_dir_all(&final_version_dir)
                        .map_err(|e| format!("创建版本目录失败: {}", e))?;
                    let entries = std::fs::read_dir(&version_dir)
                        .map_err(|e| format!("读取暂存版本目录失败: {}", e))?;
                    for entry in entries {
                        let entry = entry.map_err(|e| format!("读取版本目录项失败: {}", e))?;
                        let src = entry.path();
                        let dst = final_version_dir.join(entry.file_name());
                        if src.is_dir() {
                            copy_dir_recursive(&src, &dst)?;
                        } else if src.extension().map(|e| e.eq_ignore_ascii_case("jar")).unwrap_or(false) {
                            std::fs::hard_link(&src, &dst)
                                .or_else(|_| std::fs::copy(&src, &dst).map(|_| ()))
                                .map_err(|e| format!("复制客户端 JAR 失败: {}", e))?;
                        } else {
                            std::fs::copy(&src, &dst)
                                .map_err(|e| format!("复制版本文件失败: {}", e))?;
                        }
                    }
                } else if version_dir.exists() {
                    std::fs::rename(&version_dir, &final_version_dir)
                        .map_err(|e| format!("迁移版本目录失败: {}", e))?;
                }
            }
            for ext in ["json", "jar"] {
                let old_path = final_version_dir.join(format!("{}.{}", vid_for_thread, ext));
                let new_path = final_version_dir.join(format!("{}.{}", final_vanilla_id, ext));
                if old_path.exists() && old_path != new_path {
                    std::fs::rename(&old_path, &new_path)
                        .map_err(|e| format!("重命名版本文件 {} 失败: {}", ext, e))?;
                }
            }
            let new_json = final_version_dir.join(format!("{}.json", final_vanilla_id));
            let content = std::fs::read_to_string(&new_json)
                .map_err(|e| format!("读取版本 JSON 失败: {}", e))?;
            let mut version_value: serde_json::Value = serde_json::from_str(&content)
                .map_err(|e| format!("解析版本 JSON 失败: {}", e))?;
            {
                let obj = version_value
                    .as_object_mut()
                    .ok_or_else(|| "版本 JSON 结构无效".to_string())?;
                obj.insert(
                    "id".to_string(),
                    serde_json::Value::String(final_vanilla_id.clone()),
                );
            }
            let pretty = serde_json::to_string_pretty(&version_value)
                .map_err(|e| format!("序列化版本 JSON 失败: {}", e))?;
            std::fs::write(&new_json, pretty)
                .map_err(|e| format!("写入版本 JSON 失败: {}", e))?;
            std::fs::write(
                final_version_dir.join(crate::utils::VERSION_TIMESTAMP_FILE),
                &timestamp_tag_for_task,
            )
            .map_err(|e| format!("写入版本时间戳失败: {}", e))?;
            let _ = std::fs::remove_file(final_version_dir.join(".zty-incomplete"));

            let temp_manager = VersionDownloadManager::with_game_directory(
                data_dir_for_thread.clone(),
                game_directory.clone(),
            );
            let mut db_version = temp_manager
                .extract_version_data(&final_vanilla_id, &vi_for_thread, &version_value)
                .map_err(|e| format!("解析版本数据失败: {}", e))?;
            db_version["isolated"] = serde_json::Value::Bool(isolated_for_task);
            if let Some(dependency_only) = dependency_only_for_task {
                db_version["dependency_only"] = serde_json::Value::Bool(dependency_only);
            }
            let has_loaders = mod_loaders_for_task
                .as_ref()
                .map_or(false, |list| !list.is_empty());
            if !has_loaders {
                let default_name = crate::utils::version_display_id(&final_vanilla_id);
                db_version["display_name"] = serde_json::Value::String(
                    display_name_for_task.clone().unwrap_or(default_name),
                );
            }
            Ok(db_version)
        })();

        let mut pending_db_version: Option<serde_json::Value> = match migration_result {
            Ok(db_version) => Some(db_version),
            Err(e) => {
                error!("[downloader] 版本目录迁移失败: {}", e);
                let _ = std::fs::remove_dir_all(&final_version_dir);
                return Err(format!("版本目录迁移失败: {}", e));
            }
        };
        info!("Version {} vanilla files download completed successfully", version_id_clone);

        // 步骤6 (可选): 安装模组加载器
        // 原版版本下载完毕后, 若用户指定了一个或多个 mod_loaders, 则依次调用
        // ModLoaderManager 获取加载器 profile JSON 并写入 versions/<mc_version>-<loader>/
        // 目录, 同时保存加载器版本到数据库 (is_custom=true, mod_loader/loader_version 字段)。
        // 多个加载器会生成多个独立的版本目录 (如 1.20.1-fabric, 1.20.1-forge),
        // 单个加载器失败不影响其他加载器安装。
        //
        // Bug 修复 (模组加载器下载"只下载原版"问题):
        // 之前代码在原版下载完成后立即 emit "completed", 前端收到 "completed" 后会
        // 停止事件监听并关闭进度对话框 (800ms 后). 这导致后续的 install_loader 阶段
        // (emit "extracting" 和可能的 "failed") 全部被前端忽略, 用户看到的版本列表
        // 只刷新了一次 (此时加载器版本尚未写入数据库), 误以为"只下载了原版".
        // 修复: 将 "completed" 事件延迟到 install_loader 完成之后, 并在加载器失败时
        // 改为 emit "failed" (汇总错误信息), 避免中途 emit "failed" 导致前端过早停止监听.
        let mut loader_errors: Vec<String> = Vec::new();
        if let Some(specs) = mod_loaders_for_task {
            if !specs.is_empty() {
                info!(
                    "[downloader] 开始安装 {} 个模组加载器 for MC {}",
                    specs.len(),
                    vid_for_thread
                );

                // 通知前端进入"安装加载器"阶段 (复用 extracting 状态以保持进度对话框可见)
                let _ = app_for_thread.emit("version-download-progress", DownloadProgressResponse {
                    version_id: vid_for_thread.clone(),
                    status: "installing_loader".to_string(),
                    progress: Some(max_download_progress),
                    total: Some(total_for_emission),
                    speed: 0.0, eta: 0, error: None,
                });

                // 计算游戏目录的完整路径 (与下载器/启动器使用同一套解析规则)
                let game_dir_path = crate::utils::resolve_game_dir(
                    &data_dir_for_thread,
                    &game_directory_for_task,
                );

                let loader_manager = ModLoaderManager::new(game_dir_path.clone());

                // 依次安装每个加载器 (单个失败不阻塞其他加载器, 收集错误统一上报)
                for spec in &specs {
                    info!(
                        "[downloader] 安装模组加载器 {} {} for MC {}",
                        spec.loader.display_name(),
                        spec.loader_version,
                        vid_for_thread
                    );

                    // 加载器版本同样使用带时间戳的唯一 ID, 避免覆盖上一次安装的加载器版本
                    let loader_base_id = format!("{}-{}", vid_for_thread, spec.loader.as_str());
                    let loader_unique_id = crate::utils::unique_version_id(
                        &versions_root_for_task,
                        &loader_base_id,
                        &timestamp_tag_for_task,
                    );

                    let install_request = LoaderInstallRequest {
                        minecraft_version: vid_for_thread.clone(),
                        loader: spec.loader,
                        loader_version: spec.loader_version.clone(),
                        custom_version_id: Some(loader_unique_id.clone()),
                    };

                    match loader_manager.install_loader(&install_request).await {
                        Ok(install_result) => {
                            // install_loader 写出的 inheritsFrom 是清单基础 ID, 但原版目录已被
                            // 迁移成唯一 ID, 必须把继承指向真实存在的父版本目录,
                            // 否则启动器加载父版本 JSON 失败 (只拿到加载器参数 → 启动即崩).
                            let loader_version_dir = downloader
                                .versions_dir()
                                .join(&install_result.version_id);
                            let loader_json_path = loader_version_dir
                                .join(format!("{}.json", install_result.version_id));
                            let loader_fix_result: Result<(), String> = (|| {
                                let content = std::fs::read_to_string(&loader_json_path)
                                    .map_err(|e| format!("读取加载器 JSON 失败: {}", e))?;
                                let mut value: serde_json::Value = serde_json::from_str(&content)
                                    .map_err(|e| format!("解析加载器 JSON 失败: {}", e))?;
                                {
                                    let obj = value
                                        .as_object_mut()
                                        .ok_or_else(|| "加载器 JSON 结构无效".to_string())?;
                                    obj.insert(
                                        "id".to_string(),
                                        serde_json::Value::String(install_result.version_id.clone()),
                                    );
                                    obj.insert(
                                        "inheritsFrom".to_string(),
                                        serde_json::Value::String(final_vanilla_id.clone()),
                                    );
                                }
                                let pretty = serde_json::to_string_pretty(&value)
                                    .map_err(|e| format!("序列化加载器 JSON 失败: {}", e))?;
                                std::fs::write(&loader_json_path, pretty)
                                    .map_err(|e| format!("写入加载器 JSON 失败: {}", e))?;
                                let verify = std::fs::read_to_string(&loader_json_path)
                                    .map_err(|e| format!("回读加载器 JSON 失败: {}", e))?;
                                let verify_value: serde_json::Value = serde_json::from_str(&verify)
                                    .map_err(|e| format!("回读加载器 JSON 解析失败: {}", e))?;
                                if verify_value.get("inheritsFrom").and_then(|v| v.as_str())
                                    != Some(final_vanilla_id.as_str())
                                {
                                    return Err("加载器 JSON 的 inheritsFrom 校验不一致".to_string());
                                }
                                if verify_value.get("id").and_then(|v| v.as_str())
                                    != Some(install_result.version_id.as_str())
                                {
                                    return Err("加载器 JSON 的 id 校验不一致".to_string());
                                }
                                Ok(())
                            })();
                            if let Err(e) = loader_fix_result {
                                error!(
                                    "[downloader] 模组加载器 {} JSON 改写失败: {}",
                                    install_result.version_id, e
                                );
                                let _ = std::fs::remove_dir_all(&loader_version_dir);
                                loader_errors.push(format!(
                                    "{} {}: {}",
                                    spec.loader.display_name(),
                                    spec.loader_version,
                                    e
                                ));
                                continue;
                            }
                            info!(
                                "[downloader] 模组加载器安装成功: {} (父版本: {})",
                                install_result.version_id,
                                final_vanilla_id
                            );

                            // 保存加载器版本到数据库
                            let db_loader_version = serde_json::json!({
                                "version_id": install_result.version_id,
                                "version_type": "release",
                                "release_time": chrono::Utc::now().to_rfc3339(),
                                "time": chrono::Utc::now().to_rfc3339(),
                                "main_class": install_result.main_class,
                                "assets": "",
                                "java_version": null,
                                "server_jar": false,
                                "downloads_count": 0,
                                "last_played": null,
                                "play_time": 0,
                                "isolated": isolated_for_task,
                                "is_custom": true,
                                "installed": true,
                                "mod_loader": spec.loader.as_str(),
                                "mod_loader_version": spec.loader_version,
                                "inherits_from": final_vanilla_id.clone(),
                                // 安装加载器时, 自定义名称作用于加载器版本 (用户实际启动的版本)
                                "display_name": display_name_for_task.clone(),
                            });
                            let mut loader_db_error: Option<String> = None;
                            {
                                let db_guard = db_arc_for_thread.lock();
                                if let Some(db_manager) = db_guard.as_ref() {
                                    // 隔离实例首次创建时, 从原版实例继承用户已装好的模组
                                    if isolated_for_task {
                                        let parent_mods =
                                            crate::utils::instance_data_dir(&final_vanilla_id).join("mods");
                                        let target = crate::utils::ensure_instance_data_dir(&install_result.version_id)
                                            .join("mods");
                                        let extra = crate::commands::database::copy_mod_files(&parent_mods, &target);
                                        if extra > 0 {
                                            info!(
                                                "[downloader] 已从原版实例继承 {} 个模组到 {}",
                                                extra, install_result.version_id
                                            );
                                        }
                                    }
                                    if let Err(e) = db_manager.save_version(&db_loader_version) {
                                        error!("[downloader] 保存加载器版本到数据库失败: {}", e);
                                        loader_db_error = Some(format!("写入版本记录失败: {}", e));
                                    }
                                } else {
                                    loader_db_error = Some("数据库未初始化".to_string());
                                }
                            }
                            if let Some(msg) = loader_db_error {
                                loader_errors.push(format!(
                                    "{} {}: {}",
                                    spec.loader.display_name(),
                                    spec.loader_version,
                                    msg
                                ));
                            }

                            // 加载器版本目录写入完成标记与时间戳, 供扫描时区分完整安装与半成品
                            if let Err(e) = std::fs::write(
                                loader_version_dir.join(".zty-complete"),
                                chrono::Utc::now().to_rfc3339(),
                            ) {
                                loader_errors.push(format!(
                                    "{} {}: 写入完成标记失败: {}",
                                    spec.loader.display_name(),
                                    spec.loader_version,
                                    e
                                ));
                            }
                            if let Err(e) = std::fs::write(
                                loader_version_dir.join(crate::utils::VERSION_TIMESTAMP_FILE),
                                &timestamp_tag_for_task,
                            ) {
                                loader_errors.push(format!(
                                    "{} {}: 写入时间戳标记失败: {}",
                                    spec.loader.display_name(),
                                    spec.loader_version,
                                    e
                                ));
                            }

                            // 安装 Fabric 加载器时自动安装 Fabric API (与 PCL 行为一致).
                            // 未隔离版本的游戏只读取全局 mods 目录, 因此写入 global 实例.
                            if spec.loader == ModLoaderType::Fabric {
                                let api_instance = if isolated_for_task {
                                    install_result.version_id.clone()
                                } else {
                                    "global".to_string()
                                };
                                match crate::commands::mod_platform::auto_install_fabric_api(
                                    db_arc_for_thread.clone(),
                                    &api_instance,
                                    &vid_for_thread,
                                )
                                .await
                                {
                                    Ok(msg) => info!("[downloader] Fabric API: {}", msg),
                                    Err(e) => warn!(
                                        "[downloader] Fabric API 自动安装失败 (已忽略): {}",
                                        e
                                    ),
                                }
                            }
                        }
                        Err(e) => {
                            error!(
                                "[downloader] 模组加载器 {} 安装失败: {}",
                                spec.loader.display_name(),
                                e
                            );
                            // 收集错误, 不立即 emit "failed", 避免前端过早停止监听
                            // 导致后续加载器的安装结果丢失. 所有加载器安装完毕后统一上报.
                            loader_errors.push(format!(
                                "{} {}: {}",
                                spec.loader.display_name(),
                                spec.loader_version,
                                e
                            ));
                        }
                    }
                }
            }
        }

        // 步骤7: 通知前端最终状态 (completed 或 failed)
        // - 无加载器或所有加载器均安装成功 → emit "completed", 前端关闭对话框并刷新版本列表
        // - 有加载器安装失败 → emit "failed" 携带汇总错误信息
        // 前端收到 "completed" 后会刷新版本列表 (versionStore.loadVersions),
        // 此时所有加载器版本已写入数据库, 可正确显示.
        // 依赖前置版本不落库为可见版本, 只保留它的目录; 加载器安装失败时
        // 原版版本必须可见, 否则用户看不到任何东西.

        // 步骤6.5: 全部流程结束后才落库并写入完成标记.
        // 加载器安装失败时仍保存原版版本 (否则原版因 dependency_only 被隐藏, 用户看不到任何版本),
        // 因此失败时强制 dependency_only = false.
        let mut db_version_to_save = pending_db_version.take();
        if !loader_errors.is_empty() {
            if let Some(version_data) = db_version_to_save.as_mut() {
                version_data["dependency_only"] = serde_json::Value::Bool(false);
            }
        }
        if let Some(version_data) = db_version_to_save {
            let db_guard = db_arc_for_thread.lock();
            if let Some(db_manager) = db_guard.as_ref() {
                match db_manager.save_version(&version_data) {
                    Ok(_) => info!("[downloader] Version saved to database: {}", final_vanilla_id),
                    Err(e) => {
                        error!("[downloader] Failed to save version to database: {}", e);
                        loader_errors.push(format!("写入版本记录失败: {}", e));
                    }
                }
            } else {
                loader_errors.push("写入版本记录失败: 数据库未初始化".to_string());
            }
        }

        // 完成标记: 扫描时用它区分"完整可启动"与"下载中断残留的半成品"
        if let Err(e) = std::fs::write(
            final_version_dir.join(".zty-complete"),
            chrono::Utc::now().to_rfc3339(),
        ) {
            loader_errors.push(format!("写入版本完成标记失败: {}", e));
        }
        let _ = std::fs::remove_file(final_version_dir.join(".zty-incomplete"));

        if loader_errors.is_empty() {
            info!("[downloader] 所有任务完成, 通知前端 completed");
            // 写回完成状态: 刷新页面后前端据此判断任务已结束
            manager_for_task.mark_completed(&vid_for_thread);
            let _ = app_clone.emit("version-download-progress", DownloadProgressResponse {
                version_id: version_id_clone.clone(),
                status: "completed".to_string(),
                progress: Some(total_for_emission),
                total: Some(total_for_emission),
                speed: 0.0, eta: 0, error: None,
            });
        } else {
            let combined = loader_errors.join("; ");
            error!("[downloader] 部分加载器安装失败, 通知前端 failed: {}", combined);
            manager_for_task.mark_failed(&vid_for_thread, combined.clone());
            let _ = app_clone.emit("version-download-progress", DownloadProgressResponse {
                version_id: version_id_clone.clone(),
                status: "failed".to_string(),
                progress: None,
                total: None,
                speed: 0.0, eta: 0,
                error: Some(format!("安装失败: {}", combined)),
            });
        }

        Ok::<(), String>(())
    });

    // 启动监控任务, 在下载完成后处理结果/错误, 确保 Bug-005 修复:
    // 后台任务的错误不会静默吞掉, 而是发送到前端
    tokio::spawn(async move {
        match join_handle.await {
            Ok(Ok(())) => {
                // 下载成功, 完成事件已在主任务内发送
                tracing::info!("版本 {} 后台下载任务正常完成", vid_for_error);
            }
            Ok(Err(e)) => {
                // 下载逻辑返回错误 → 通知前端
                tracing::error!("版本 {} 下载失败: {}", vid_for_error, e);
                if !version_already_exists && version_dir_for_error.exists() {
                    let _ = std::fs::remove_dir_all(&version_dir_for_error);
                }
                if unique_dir_for_error.exists()
                    && (!version_already_exists
                        || std::fs::read_dir(&unique_dir_for_error)
                            .map(|mut it| it.next().is_none())
                            .unwrap_or(false))
                {
                    let _ = std::fs::remove_dir_all(&unique_dir_for_error);
                }
                // 写回失败状态 (取消状态不会被覆盖), 供刷新页面后查询
                manager_for_monitor.mark_failed(&vid_for_error, e.clone());
                let _ = app_for_error.emit("version-download-progress", DownloadProgressResponse {
                    version_id: vid_for_error,
                    status: "failed".to_string(),
                    progress: None, total: None, speed: 0.0, eta: 0,
                    error: Some(e),
                });
            }
            Err(join_err) => {
                // JoinError: panic 或取消
                let err_msg = if join_err.is_panic() {
                    "下载任务 panic".to_string()
                } else {
                    "下载任务被取消".to_string()
                };
                tracing::error!("版本 {} 下载任务异常: {}", vid_for_error, err_msg);
                if !version_already_exists && version_dir_for_error.exists() {
                    let _ = std::fs::remove_dir_all(&version_dir_for_error);
                }
                if unique_dir_for_error.exists()
                    && (!version_already_exists
                        || std::fs::read_dir(&unique_dir_for_error)
                            .map(|mut it| it.next().is_none())
                            .unwrap_or(false))
                {
                    let _ = std::fs::remove_dir_all(&unique_dir_for_error);
                }
                manager_for_monitor.mark_failed(&vid_for_error, err_msg.clone());
                let _ = app_for_error.emit("version-download-progress", DownloadProgressResponse {
                    version_id: vid_for_error,
                    status: "failed".to_string(),
                    progress: None, total: None, speed: 0.0, eta: 0,
                    error: Some(err_msg),
                });
            }
        }
    });

    Ok(())
}

#[tauri::command]
pub fn get_download_progress(
    version_id: String,
    state: State<'_, DownloadState>,
) -> Result<Option<DownloadProgressResponse>, String> {
    state.with_manager(|manager| {
        Ok(manager.get_progress(&version_id).map(|p| p.into()))
    })
}

#[tauri::command]
pub fn get_all_download_progress(
    state: State<'_, DownloadState>,
) -> Result<Vec<DownloadProgressResponse>, String> {
    state.with_manager(|manager| {
        Ok(manager
            .get_all_progress()
            .into_iter()
            .map(|p| p.into())
            .collect())
    })
}

#[tauri::command]
pub fn cancel_download(version_id: String, state: State<'_, DownloadState>) -> Result<(), String> {
    state.with_manager(|manager| {
        manager.cancel_download(&version_id);
        Ok(())
    })
}

/// 暂停版本下载 (已下载的 .part 文件保留, 恢复后断点续传)
#[tauri::command]
pub fn pause_download(
    app: AppHandle,
    version_id: String,
    state: State<'_, DownloadState>,
) -> Result<(), String> {
    let paused = state.with_manager(|manager| Ok(manager.pause_download(&version_id)))?;
    if paused {
        let _ = app.emit("version-download-progress", DownloadProgressResponse {
            version_id,
            status: "paused".to_string(),
            progress: None, total: None, speed: 0.0, eta: 0, error: None,
        });
    }
    Ok(())
}

/// 恢复已暂停的版本下载
#[tauri::command]
pub fn resume_download(
    app: AppHandle,
    version_id: String,
    state: State<'_, DownloadState>,
) -> Result<(), String> {
    let resumed = state.with_manager(|manager| Ok(manager.resume_download(&version_id)))?;
    if resumed {
        let _ = app.emit("version-download-progress", DownloadProgressResponse {
            version_id,
            status: "downloading".to_string(),
            progress: None, total: None, speed: 0.0, eta: 0, error: None,
        });
    }
    Ok(())
}

/// 判断版本目录是否为"完整可用"的安装.
///
/// - 新下载流程会在目录内写入 `.zty-complete` 标记, 有标记即完整
/// - 兼容旧版本 / 手动导入: 原版要求客户端 JAR 存在; 加载器版本要求父版本目录存在
fn is_version_dir_complete(version_dir: &std::path::Path, version_id: &str) -> bool {
    let json_path = version_dir.join(format!("{}.json", version_id));
    if !json_path.exists() {
        return false;
    }
    if version_dir.join(".zty-incomplete").exists() {
        return false;
    }
    if version_dir.join(".zty-complete").exists() {
        return true;
    }
    let inherits_from = std::fs::read_to_string(&json_path)
        .ok()
        .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok())
        .and_then(|v| v.get("inheritsFrom").and_then(|x| x.as_str()).map(|s| s.to_string()));
    match inherits_from {
        Some(parent) => version_dir
            .parent()
            .map(|versions| versions.join(&parent).join(format!("{}.json", parent)).exists())
            .unwrap_or(false),
        None => version_dir.join(format!("{}.jar", version_id)).exists(),
    }
}

/// 根据 mainClass / 版本 ID 推断模组加载器类型
fn infer_mod_loader(main_class: Option<&str>, version_id: &str) -> Option<&'static str> {
    if let Some(mc) = main_class {
        let lower = mc.to_lowercase();
        if lower.contains("fabric") {
            return Some("fabric");
        }
        if lower.contains("quilt") {
            return Some("quilt");
        }
        if lower.contains("neoforged") || lower.contains("neoforge") {
            return Some("neoforge");
        }
        if lower.contains("fml") || lower.contains("minecraftforge") {
            return Some("forge");
        }
    }
    // Forge / NeoForge 1.17+ 使用 BootstrapLauncher, mainClass 中不含加载器名,
    // 需结合版本 ID 判断 (如 "neoforge-21.1.72" / "1.21.1-neoforge-21.1.72")
    let lower = version_id.to_lowercase();
    if lower.contains("neoforge") || lower.contains("neo-forge") {
        Some("neoforge")
    } else if lower.contains("fabric") {
        Some("fabric")
    } else if lower.contains("quilt") {
        Some("quilt")
    } else if lower.contains("forge") {
        Some("forge")
    } else {
        None
    }
}

/// 从版本 JSON 完整推断加载器: mainClass / 版本 ID / FML 启动参数
fn infer_mod_loader_from_json(vdata: &serde_json::Value, version_id: &str) -> Option<&'static str> {
    let main_class = vdata.get("mainClass").and_then(|x| x.as_str());
    if let Some(loader) = infer_mod_loader(main_class, version_id) {
        return Some(loader);
    }
    // 兜底: 读取 arguments.game 中的 FML 参数 (自定义命名的加载器版本)
    let args = vdata
        .get("arguments")
        .and_then(|a| a.get("game"))
        .and_then(|g| g.as_array());
    if let Some(args) = args {
        for i in 0..args.len().saturating_sub(1) {
            match args[i].as_str() {
                Some("--fml.neoForgeVersion") => return Some("neoforge"),
                Some("--fml.forgeVersion") => return Some("forge"),
                _ => {}
            }
        }
    }
    None
}

/// 扫描本地文件系统中的版本目录，合并数据库记录与文件系统发现的版本。
///
/// 对于文件系统中存在但数据库中没有的版本，从版本 JSON 提取元数据并返回。
/// 对于数据库中有但文件系统中不存在 (或未下载完整) 的版本，视为幽灵记录并清理。
#[tauri::command]
pub async fn scan_local_versions(
    db_state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<Vec<serde_json::Value>, String> {
    // 从配置读取游戏目录
    let game_directory = {
        let config = config_state.config_manager.get_config().map_err(|e| e.to_string())?;
        config.game.game_directory.clone()
    };

    // 统一路径规则: ZTY 数据目录 + 配置中的游戏目录
    let data_dir = crate::utils::get_app_base_dir();
    let versions_dir = crate::utils::resolve_game_dir(&data_dir, &game_directory).join("versions");

    // 从数据库获取已记录的版本
    let db_versions = {
        let db_guard = db_state.inner().database.lock();
        match db_guard.as_ref() {
            Some(db) => db.get_all_versions().map_err(|e| e.to_string())?,
            None => Vec::new(),
        }
    };

    // 构建 version_id -> db_version 的映射
    let mut result_map: std::collections::HashMap<String, serde_json::Value> = std::collections::HashMap::new();
    let mut db_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for v in &db_versions {
        if let Some(vid) = v.get("version_id").and_then(|x| x.as_str()) {
            db_ids.insert(vid.to_string());
            result_map.insert(vid.to_string(), v.clone());
        }
    }
    // 记录磁盘上确认完整的版本 ID; 其余数据库记录视为幽灵并清理
    let mut complete_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    // 旧数据库记录缺少加载器字段, 扫描时从 JSON 补齐后回写
    let mut pending_updates: Vec<serde_json::Value> = Vec::new();

    // 扫描文件系统中的版本目录
    if versions_dir.exists() {
        if let Ok(entries) = std::fs::read_dir(&versions_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let version_id = match path.file_name().and_then(|n| n.to_str()) {
                    Some(s) => s.to_string(),
                    None => continue,
                };

                // 检查是否存在 <version_id>.json
                let json_path = path.join(format!("{}.json", version_id));
                if !json_path.exists() {
                    continue;
                }

                // 下载中断残留的目录 (无完成标记且缺少 JAR/父版本) 不视为已安装
                if !is_version_dir_complete(&path, &version_id) {
                    info!("版本 {} 目录不完整 (下载中断残留), 跳过扫描", version_id);
                    continue;
                }
                complete_ids.insert(version_id.clone());

                // 如果数据库中已有，标记 installed=true 并补齐缺失的加载器信息
                if db_ids.contains(&version_id) {
                    let mut needs_update = false;
                    if let Ok(content) = std::fs::read_to_string(&json_path) {
                        if let Ok(vdata) = serde_json::from_str::<serde_json::Value>(&content) {
                            let inherits = vdata
                                .get("inheritsFrom")
                                .and_then(|x| x.as_str())
                                .map(|s| s.to_string());
                            let loader = infer_mod_loader_from_json(&vdata, &version_id);
                            if let Some(v) = result_map.get_mut(&version_id) {
                                v["installed"] = serde_json::Value::Bool(true);
                                if v.get("mod_loader").map_or(true, |x| x.is_null()) {
                                    if let Some(loader) = loader {
                                        v["mod_loader"] = serde_json::json!(loader);
                                        needs_update = true;
                                    }
                                }
                                if v.get("inherits_from").map_or(true, |x| x.is_null()) {
                                    if let Some(ref inherits) = inherits {
                                        v["inherits_from"] = serde_json::json!(inherits);
                                        needs_update = true;
                                    }
                                }
                                if needs_update {
                                    pending_updates.push(v.clone());
                                }
                            }
                        }
                    }
                    if !needs_update {
                        if let Some(v) = result_map.get_mut(&version_id) {
                            v["installed"] = serde_json::Value::Bool(true);
                        }
                    }
                    continue;
                }

                // 数据库中没有，从 JSON 提取元数据
                let json_content = match std::fs::read_to_string(&json_path) {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let vdata: serde_json::Value = match serde_json::from_str(&json_content) {
                    Ok(v) => v,
                    Err(_) => continue,
                };

                let inherits_from = vdata.get("inheritsFrom").and_then(|t| t.as_str()).map(|s| s.to_string());

                // 从版本 JSON 提取关键字段
                let version_type = vdata.get("type").and_then(|t| t.as_str()).unwrap_or("unknown").to_string();
                let release_time = vdata.get("releaseTime").and_then(|t| t.as_str()).unwrap_or("").to_string();
                let time = vdata.get("time").and_then(|t| t.as_str()).unwrap_or("").to_string();
                let main_class = vdata.get("mainClass").and_then(|t| t.as_str()).map(|s| s.to_string());
                let assets = vdata.get("assets").and_then(|t| t.as_str()).unwrap_or(version_id.as_str()).to_string();
                let java_version = vdata.get("javaVersion")
                    .and_then(|jv| jv.get("majorVersion"))
                    .and_then(|m| m.as_i64())
                    .map(|m| m.to_string());

                let mod_loader = infer_mod_loader_from_json(&vdata, &version_id);

                // 本地发现的版本没有数据库 created_at, 用版本 JSON 的创建/修改时间作为下载时间
                let download_time = std::fs::metadata(&json_path)
                    .ok()
                    .and_then(|m| m.created().or_else(|_| m.modified()).ok())
                    .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339());

                let local_version = serde_json::json!({
                    "version_id": version_id,
                    "version_type": version_type,
                    "release_time": release_time,
                    "time": time,
                    "main_class": main_class,
                    "assets": assets,
                    "java_version": java_version,
                    "server_jar": false,
                    "downloads_count": 0,
                    "last_played": null,
                    "play_time": 0,
                    "isolated": false,
                    "is_custom": false,
                    "dependency_only": false,
                    "download_time": download_time,
                    "installed": true,
                    "mod_loader": mod_loader,
                    "inherits_from": inherits_from,
                });
                result_map.insert(version_id.clone(), local_version);
            }
        }
    }

    // 把扫描时从版本 JSON 推断出的加载器信息回写数据库, 供版本列表/加载器筛选使用
    if !pending_updates.is_empty() {
        let db_guard = db_state.inner().database.lock();
        if let Some(db) = db_guard.as_ref() {
            for version in &pending_updates {
                if let Err(e) = db.save_version(version) {
                    warn!("回写版本加载器信息失败: {}", e);
                } else {
                    info!(
                        "已补齐版本 {} 的加载器信息: {:?}",
                        version.get("version_id").and_then(|x| x.as_str()).unwrap_or("?"),
                        version.get("mod_loader").and_then(|x| x.as_str())
                    );
                }
            }
        }
    }

    // 清理幽灵记录: 磁盘上不存在/不完整的数据库版本直接删除,
    // 避免出现"下载已中断/目录已删除, 但启动器仍显示该版本"的情况.
    // 仅当 versions 目录本身存在时才清理, 防止游戏目录配置错误导致误删全部记录.
    let mut ghost_ids: Vec<String> = Vec::new();
    if versions_dir.exists() {
        for vid in &db_ids {
            if !complete_ids.contains(vid) {
                ghost_ids.push(vid.clone());
                result_map.remove(vid);
            }
        }
    }
    if !ghost_ids.is_empty() {
        let db_guard = db_state.inner().database.lock();
        if let Some(db) = db_guard.as_ref() {
            for vid in &ghost_ids {
                match db.delete_version(vid) {
                    Ok(_) => info!("清理幽灵版本记录: {}", vid),
                    Err(e) => warn!("清理幽灵版本记录失败: {}: {}", vid, e),
                }
            }
        }
    }

    // 版本 ID 尾部的时间戳只用于区分目录, 前端展示统一用去掉后缀的 display_id
    for value in result_map.values_mut() {
        let vid = value
            .get("version_id")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string();
        value["display_id"] = serde_json::Value::String(
            crate::utils::version_display_id(&vid),
        );
    }

    // 按 release_time 降序排序
    let mut result: Vec<serde_json::Value> = result_map.into_values().collect();
    result.sort_by(|a, b| {
        let a_time = a.get("release_time").and_then(|t| t.as_str()).unwrap_or("");
        let b_time = b.get("release_time").and_then(|t| t.as_str()).unwrap_or("");
        b_time.cmp(a_time)
    });

    Ok(result)
}

fn remove_dir_all_checked(dir: &std::path::Path, label: &str) -> Result<(), String> {
    match std::fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(format!("{} 不是普通目录（可能为符号链接），拒绝删除: {:?}", label, dir));
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(format!("{} 是重解析点/联接，拒绝删除: {:?}", label, dir));
                }
            }
        }
        Err(_) => return Ok(()),
    }
    std::fs::remove_dir_all(dir).map_err(|e| format!("{}失败: {}", label, e))
}

/// 删除版本: 同时清理数据库记录、游戏版本目录与该版本的隔离数据目录。
#[tauri::command]
pub async fn delete_version(
    version_id: String,
    db_state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<(), String> {
    crate::utils::validate_version_id(&version_id)?;
    {
        let guard = db_state.inner().database.lock();
        if let Some(manager) = guard.as_ref() {
            let dependents = manager
                .get_versions_inheriting(&version_id)
                .map_err(|e| e.to_string())?;
            if !dependents.is_empty() {
                return Err(format!(
                    "无法删除：版本 {} 被 {} 个版本继承（{}），请先删除这些版本",
                    version_id,
                    dependents.len(),
                    dependents.join("、")
                ));
            }
        }
    }
    // 从配置读取游戏目录
    let game_directory = {
        let config = config_state.config_manager.get_config().map_err(|e| e.to_string())?;
        config.game.game_directory.clone()
    };

    // 统一路径规则: ZTY 数据目录 + 配置中的游戏目录
    let data_dir = crate::utils::get_app_base_dir();
    let game_dir = crate::utils::resolve_game_dir(&data_dir, &game_directory);

    // 在 spawn_blocking 中执行文件系统 + 数据库删除 (均为阻塞 I/O)
    let version_dir = game_dir.join("versions").join(&version_id);
    // 版本隔离数据目录 (存档/模组/配置), 必须与游戏版本目录一起清理,
    // 否则重新安装同 ID 版本时会"继承"旧模组.
    let instance_dir = crate::utils::instance_data_dir(&version_id);
    let db = db_state.inner().database.clone();
    tokio::task::spawn_blocking(move || {
        // 1. 删除文件系统版本目录
        if version_dir.exists() || std::fs::symlink_metadata(&version_dir).is_ok() {
            info!("删除版本目录: {:?}", version_dir);
            remove_dir_all_checked(&version_dir, "删除版本目录")?;
        }

        // 2. 删除隔离实例目录 (与版本目录重合时避免重复删除)
        if instance_dir != version_dir && (instance_dir.exists() || std::fs::symlink_metadata(&instance_dir).is_ok()) {
            info!("删除隔离实例目录: {:?}", instance_dir);
            remove_dir_all_checked(&instance_dir, "删除隔离实例目录")?;
        }

        // 2.1 旧版隔离目录 (ZTY/versions/<id>) 一并清理
        let legacy_instance_dir = crate::utils::legacy_instance_data_dir(&version_id);
        if legacy_instance_dir != version_dir
            && legacy_instance_dir != instance_dir
            && (legacy_instance_dir.exists() || std::fs::symlink_metadata(&legacy_instance_dir).is_ok())
        {
            info!("删除旧版隔离目录: {:?}", legacy_instance_dir);
            let _ = remove_dir_all_checked(&legacy_instance_dir, "删除旧版隔离目录");
        }

        // 3. 删除数据库记录 (版本 + 该实例的模组/预设)
        let guard = db.lock();
        let manager = guard.as_ref()
            .ok_or("数据库未初始化".to_string())?;
        if let Ok(count) = manager.delete_mods_by_instance(&version_id) {
            if count > 0 {
                info!("已清理实例 {} 的 {} 条模组记录", version_id, count);
            }
        }
        let _ = manager.delete_mod_presets_by_instance(&version_id);
        manager.delete_version(&version_id)
            .map_err(|e| e.to_string())?;

        info!("版本已删除: {}", version_id);
        Ok(())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}

/// 递归复制目录 (用于版本复制)。
fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("创建目录 {:?} 失败: {}", dst, e))?;
    for entry in std::fs::read_dir(src).map_err(|e| format!("读取目录 {:?} 失败: {}", src, e))? {
        let entry = entry.map_err(|e| format!("读取目录项失败: {}", e))?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else {
            std::fs::copy(&path, &target)
                .map_err(|e| format!("复制文件 {:?} 失败: {}", path, e))?;
        }
    }
    Ok(())
}

/// 复制一个版本 (克隆整个实例)。
///
/// - `new_version_id` 作为新版本目录名与 JSON 中的 id
/// - 复制 `versions/<id>` 的全部文件 (jar、json、natives 等)
/// - `copy_instance_data` 为 true 时同时复制隔离实例目录 (存档/模组/配置)
/// - 数据库记录一并复制 (收藏状态与游玩统计重置)
///
/// 目标版本已存在时直接拒绝, 不做静默改名: 版本目录名必须与 JSON 的 id 一致,
/// 否则启动时会找不到版本。
#[tauri::command]
pub async fn copy_version(
    version_id: String,
    new_version_id: String,
    copy_instance_data: bool,
    db_state: State<'_, DatabaseAppState>,
    config_state: State<'_, crate::commands::config::AppState>,
) -> Result<(), String> {
    crate::utils::validate_version_id(&version_id)?;
    let new_id = new_version_id.trim().to_string();
    crate::utils::validate_version_id(&new_id)?;
    if new_id == version_id {
        return Err("新版本名称不能与原版本相同".to_string());
    }

    let game_directory = config_state
        .config_manager
        .get_config()
        .map_err(|e| e.to_string())?
        .game
        .game_directory
        .clone();
    let data_dir = crate::utils::get_app_base_dir();
    let game_dir = crate::utils::resolve_game_dir(&data_dir, &game_directory);

    let src_version_dir = game_dir.join("versions").join(&version_id);
    let dst_version_dir = game_dir.join("versions").join(&new_id);
    let src_instance_dir = crate::utils::ensure_instance_data_dir(&version_id);
    let dst_instance_dir = crate::utils::instance_data_dir(&new_id);
    let src_id = version_id.clone();
    let dst_id = new_id.clone();
    let db = db_state.inner().database.clone();

    tokio::task::spawn_blocking(move || -> Result<(), String> {
        if !src_version_dir.is_dir() {
            return Err(format!("原版本目录不存在: {:?}", src_version_dir));
        }
        if dst_version_dir.exists() {
            return Err(format!("版本 {} 已存在", dst_id));
        }
        if copy_instance_data && dst_instance_dir.exists() {
            return Err(format!("实例目录 {} 已存在", dst_id));
        }

        info!(
            "复制版本: {} -> {} (复制实例数据: {})",
            src_id, dst_id, copy_instance_data
        );
        copy_dir_recursive(&src_version_dir, &dst_version_dir)?;

        // 版本 JSON 的 id 必须与新目录名一致, 否则启动器无法定位版本
        let old_json = dst_version_dir.join(format!("{}.json", src_id));
        if old_json.is_file() {
            let content = std::fs::read_to_string(&old_json)
                .map_err(|e| format!("读取版本 JSON 失败: {}", e))?;
            let mut data: serde_json::Value = serde_json::from_str(&content)
                .map_err(|e| format!("解析版本 JSON 失败: {}", e))?;
            if let Some(obj) = data.as_object_mut() {
                obj.insert("id".to_string(), serde_json::Value::String(dst_id.clone()));
            }
            let new_json = dst_version_dir.join(format!("{}.json", dst_id));
            std::fs::write(
                &new_json,
                serde_json::to_vec_pretty(&data)
                    .map_err(|e| format!("序列化版本 JSON 失败: {}", e))?,
            )
            .map_err(|e| format!("写入版本 JSON 失败: {}", e))?;
            let _ = std::fs::remove_file(&old_json);
        } else {
            // 没有版本 JSON 的目录本来也无法启动, 回滚掉刚复制的半成品
            let _ = std::fs::remove_dir_all(&dst_version_dir);
            return Err(format!("原版本缺少 {}.json, 无法复制", src_id));
        }

        // 隔离实例目录 (存档 / 模组 / 配置)
        if copy_instance_data && src_instance_dir.is_dir() {
            copy_dir_recursive(&src_instance_dir, &dst_instance_dir)?;
        }

        // 数据库记录: 没有记录时仍然保留文件, 下次扫描会自动补建
        let guard = db.lock();
        if let Some(manager) = guard.as_ref() {
            match manager.copy_version_record(&src_id, &dst_id) {
                Ok(true) => info!("版本记录已复制: {} -> {}", src_id, dst_id),
                Ok(false) => warn!("源版本 {} 没有数据库记录, 跳过记录复制", src_id),
                Err(e) => warn!("复制版本记录失败 (不影响文件复制): {}", e),
            }
        }

        info!("版本复制完成: {}", dst_id);
        Ok(())
    })
    .await
    .map_err(|e| format!("任务调度失败: {}", e))?
}
