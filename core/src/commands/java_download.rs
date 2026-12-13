
use crate::managers::java_downloader::{
    JavaDownloader, JavaDistribution, JavaDownloadProgress, JavaManifest, JavaPlatform,
    JavaSpeedMeter,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use parking_lot::Mutex;
use tracing::{info, warn};

pub struct JavaDownloadState {
    pub base_path: std::path::PathBuf,
}

impl JavaDownloadState {
    pub fn new(base_path: std::path::PathBuf) -> Self {
        Self {
            base_path,
        }
    }
}

/// 全局 Java 下载管理器（防止并发下载 + 支持取消）
pub struct GlobalJavaDownloadManager {
    inner: Mutex<GlobalJavaDownloadInner>,
}

struct GlobalJavaDownloadInner {
    is_downloading: bool,
    current_version: Option<u32>,
    current_distribution: Option<String>,
    cancel_flag: Option<Arc<AtomicBool>>,
}

impl GlobalJavaDownloadManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(GlobalJavaDownloadInner {
                is_downloading: false,
                current_version: None,
                current_distribution: None,
                cancel_flag: None,
            }),
        }
    }

    /// 尝试开始下载，返回取消标志（已在下载则返回 None）
    pub fn try_start(&self, version: u32, distribution: String) -> Option<Arc<AtomicBool>> {
        let mut inner = self.inner.lock();
        if inner.is_downloading {
            warn!("Java 下载已在进行中，拒绝重复启动");
            return None;
        }
        let cancel_flag = Arc::new(AtomicBool::new(false));
        inner.is_downloading = true;
        inner.current_version = Some(version);
        inner.current_distribution = Some(distribution);
        inner.cancel_flag = Some(cancel_flag.clone());
        Some(cancel_flag)
    }

    /// 请求取消下载
    pub fn request_cancel(&self) -> bool {
        let inner = self.inner.lock();
        if !inner.is_downloading {
            return false;
        }
        if let Some(ref flag) = inner.cancel_flag {
            flag.store(true, Ordering::SeqCst);
            info!("已设置 Java 下载取消标志");
            true
        } else {
            false
        }
    }

    /// 标记下载完成
    pub fn mark_done(&self) {
        let mut inner = self.inner.lock();
        inner.is_downloading = false;
        inner.current_version = None;
        inner.current_distribution = None;
        inner.cancel_flag = None;
    }

    /// 获取当前下载状态
    pub fn get_status(&self) -> JavaDownloadStatus {
        let inner = self.inner.lock();
        JavaDownloadStatus {
            is_downloading: inner.is_downloading,
            current_version: inner.current_version,
            current_distribution: inner.current_distribution.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaDownloadStatus {
    pub is_downloading: bool,
    pub current_version: Option<u32>,
    pub current_distribution: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JavaVersionInfo {
    pub version: u32,
    pub distribution: String,
    pub download_url: String,
    pub file_name: String,
    pub file_size: i64,
    pub platform: JavaPlatform,
}

#[tauri::command]
pub fn get_supported_distributions(state: State<'_, JavaDownloadState>) -> Vec<String> {
    let dl = JavaDownloader::new(state.base_path.clone());
    dl.get_supported_distributions()
}

#[tauri::command]
pub fn get_supported_java_versions(state: State<'_, JavaDownloadState>) -> Vec<u32> {
    let dl = JavaDownloader::new(state.base_path.clone());
    dl.get_supported_versions()
}

#[tauri::command]
pub fn get_current_platform(state: State<'_, JavaDownloadState>) -> JavaPlatform {
    let dl = JavaDownloader::new(state.base_path.clone());
    dl.get_current_platform()
}

#[tauri::command]
pub async fn get_java_download_info(
    state: State<'_, JavaDownloadState>,
    distribution: String,
    version: u32,
) -> Result<JavaVersionInfo, String> {
    info!("获取 Java 下载信息: distribution={}, version={}", distribution, version);

    let dist = match distribution.to_lowercase().as_str() {
        "mojang" => JavaDistribution::Mojang,
        "temurin" => JavaDistribution::Temurin,
        "liberica" => JavaDistribution::Liberica,
        "zulu" => JavaDistribution::Zulu,
        "corretto" => JavaDistribution::Corretto,
        _ => return Err(format!("不支持的发行版: {}", distribution)),
    };

    let dl = JavaDownloader::new(state.base_path.clone());
    let platform = dl.get_current_platform();
    let download_info = dl.get_download_info(version, &dist).await?;

    Ok(JavaVersionInfo {
        version,
        distribution: distribution.clone(),
        download_url: download_info.download_url,
        file_name: download_info.file_name,
        file_size: download_info.file_size,
        platform,
    })
}

#[tauri::command]
pub async fn download_java(
    app: AppHandle,
    state: State<'_, JavaDownloadState>,
    global_mgr: State<'_, Arc<GlobalJavaDownloadManager>>,
    distribution: String,
    version: u32,
) -> Result<JavaManifest, String> {
    info!("开始下载 Java: distribution={}, version={}", distribution, version);

    // 并发控制：检查是否已有下载在进行
    let cancel_flag = match global_mgr.try_start(version, distribution.clone()) {
        Some(flag) => flag,
        None => return Err("已有 Java 下载正在进行中，请等待当前下载完成".to_string()),
    };

    let result = do_download_java(
        app,
        state.base_path.clone(),
        distribution.clone(),
        version,
        Some(cancel_flag),
    ).await;

    global_mgr.mark_done();

    match &result {
        Ok(_) => info!("Java 下载安装成功: version={}", version),
        Err(e) => warn!("Java 下载失败: {}", e),
    }

    result
}

async fn do_download_java(
    app: AppHandle,
    base_path: std::path::PathBuf,
    distribution: String,
    version: u32,
    cancel_flag: Option<Arc<AtomicBool>>,
) -> Result<JavaManifest, String> {
    let dist = match distribution.to_lowercase().as_str() {
        "mojang" => JavaDistribution::Mojang,
        "temurin" => JavaDistribution::Temurin,
        "liberica" => JavaDistribution::Liberica,
        "zulu" => JavaDistribution::Zulu,
        "corretto" => JavaDistribution::Corretto,
        _ => return Err(format!("不支持的发行版: {}", distribution)),
    };

    let mut dl = JavaDownloader::new(base_path);
    // Bug JD-31 修复: 加载用户自定义镜像 URL (java.txt), 供 get_download_info 优先使用.
    let _ = dl.load_mirror_urls();
    let platform = dl.get_current_platform();
    let download_info = dl.get_download_info(version, &dist).await?;

    let dist_str = distribution.clone();
    let app_for_progress = app.clone();
    let speed_meter = Arc::new(Mutex::new(JavaSpeedMeter::new()));
    let speed_meter_for_cb = speed_meter.clone();
    let file_path = dl.download_java(
        version,
        &dist,
        &download_info.download_url,
        &download_info.file_name,
        download_info.file_size,
        download_info.sha256.as_deref(),
        Box::new(move |percentage, downloaded, total| {
            let (speed, eta) = speed_meter_for_cb.lock().update(downloaded, total);
            // Bug-006 修复: 将进度发送到前端, 而非仅日志打印
            let progress = JavaDownloadProgress {
                version: version.to_string(),
                distribution: dist_str.clone(),
                percentage,
                downloaded,
                total,
                speed,
                eta,
            };
            let _ = app_for_progress.emit("java-download-progress", &progress);
            info!("下载进度: {:.1}% ({}/{})", percentage, downloaded, total);
        }),
        cancel_flag,
    ).await?;

    let target_install_dir = dl.get_install_dir(version, &dist);
    // Bug JD-02 修复: 旧 Java 安装目录先备份为 .bak, 验证通过后才删除,
    // 验证失败时从 .bak 恢复, 避免用户丢失之前可用的 Java 安装.
    let bak_dir = target_install_dir.with_extension("bak");
    let had_old = target_install_dir.exists();
    if had_old {
        // 先删除可能残留的旧 .bak
        let _ = std::fs::remove_dir_all(&bak_dir);
        if let Err(e) = std::fs::rename(&target_install_dir, &bak_dir) {
            warn!("[Java] 备份旧安装目录失败: {}, 直接删除", e);
            let _ = std::fs::remove_dir_all(&target_install_dir);
        }
    }

    let install_dir = match dl.extract_java(&file_path, &target_install_dir) {
        Ok(dir) => dir,
        Err(e) => {
            // 解压失败: 恢复旧目录
            if had_old && bak_dir.exists() {
                let _ = std::fs::rename(&bak_dir, &target_install_dir);
            }
            return Err(e);
        }
    };

    // Bug D-07 修复(方案B): 解压成功后删除下载的归档文件, 避免残留 100-200MB
    let _ = std::fs::remove_file(&file_path);

    // 验证: 失败时恢复旧目录
    match dl.validate_java(&install_dir) {
        Ok(true) => {
            info!("[Java] Java 安装验证通过");
            // 验证通过后才安全删除旧目录备份
            if had_old {
                let _ = std::fs::remove_dir_all(&bak_dir);
            }
        }
        Ok(false) => {
            let _ = std::fs::remove_dir_all(&target_install_dir);
            if had_old {
                let _ = std::fs::rename(&bak_dir, &target_install_dir);
            }
            return Err("Java 安装验证失败: java -version 执行失败或可执行文件不存在".to_string());
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&target_install_dir);
            if had_old {
                let _ = std::fs::rename(&bak_dir, &target_install_dir);
            }
            return Err(format!("Java 安装验证出错: {}", e));
        }
    }

    let executable = dl.get_java_executable(&install_dir);

    // Bug JD-33 修复: distribution 字段使用枚举的 Display (始终小写 "temurin"),
    // 而非原始用户输入 (可能为 "Temurin"/"TEMURIN" 等), 保证与目录名匹配.
    let manifest = JavaManifest {
        version: version.to_string(),
        distribution: dist.to_string(),
        platform: platform.os,
        architecture: platform.arch,
        install_path: install_dir.to_string_lossy().into_owned(),
        install_date: chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        executable: executable.to_string_lossy().into_owned(),
    };

    // Bug JD-18 修复: manifest 写入失败不应阻断流程, Java 本体已成功安装.
    // 改为 warn 并继续, 下次启动时 get_installed_versions 会重新扫描补全.
    if let Err(e) = dl.save_manifest(&manifest) {
        warn!("[Java] 保存清单文件失败（Java 已成功安装，可继续使用）: {}", e);
    }

    Ok(manifest)
}

#[tauri::command]
pub fn cancel_java_download(
    global_mgr: State<'_, Arc<GlobalJavaDownloadManager>>,
) -> Result<bool, String> {
    info!("请求取消 Java 下载");
    let cancelled = global_mgr.request_cancel();
    Ok(cancelled)
}

#[tauri::command]
pub fn get_java_download_status(
    global_mgr: State<'_, Arc<GlobalJavaDownloadManager>>,
) -> JavaDownloadStatus {
    global_mgr.get_status()
}

#[tauri::command]
pub fn get_installed_javas(state: State<'_, JavaDownloadState>) -> Vec<JavaManifest> {
    let dl = JavaDownloader::new(state.base_path.clone());
    dl.get_installed_versions()
}

#[tauri::command]
pub fn validate_java_install(
    state: State<'_, JavaDownloadState>,
    install_path: String,
) -> Result<bool, String> {
    let dl = JavaDownloader::new(state.base_path.clone());
    let path = std::path::PathBuf::from(install_path);
    dl.validate_java(&path)
}
