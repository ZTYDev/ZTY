use crate::managers::java_scanner::{JavaScanResult, JavaScanner, JavaVersion};
use tauri::command;
use tracing::{error, info};

/// 扫描系统 Java。
///
/// 扫描会遍历多个安装目录并逐个执行 `java -version`，属于阻塞型 IO/进程操作。
/// 必须放到阻塞线程池执行，否则会占用 Tauri 异步运行时线程，表现为界面「未响应」。
#[command]
pub async fn scan_java_versions() -> Result<JavaScanResult, String> {
    info!("正在扫描系统 Java 版本...");

    let result = tokio::task::spawn_blocking(|| {
        let mut scanner = JavaScanner::new();
        scanner.scan_system_java()
    })
    .await
    .map_err(|e| format!("Java 扫描任务失败: {}", e))?;

    if result.found_javas.is_empty() {
        info!("未找到任何 Java 版本");
    } else {
        info!("扫描完成，找到 {} 个 Java 版本", result.found_javas.len());

        if let Some(ref recommended) = result.recommended_java {
            info!(
                "推荐的 Java: 版本 {} at {} (架构: {})",
                recommended.version, recommended.path, recommended.arch
            );
        }
    }

    Ok(result)
}

#[command]
pub async fn validate_java(java_path: String) -> Result<Option<JavaVersion>, String> {
    info!("验证 Java: {}", java_path);

    let path = std::path::PathBuf::from(&java_path);
    if !path.exists() {
        error!("Java 路径不存在: {}", java_path);
        return Ok(None);
    }

    let result = tokio::task::spawn_blocking(move || {
        let scanner = JavaScanner::new();
        scanner
            .get_java_version_info(&path)
            .map(|(version, arch)| JavaVersion {
                path: java_path.clone(),
                version,
                arch,
                valid: true,
            })
    })
    .await
    .map_err(|e| format!("Java 校验任务失败: {}", e))?;

    match &result {
        Some(java) => info!("Java 验证成功: 版本 {} (架构: {})", java.version, java.arch),
        None => error!("无法获取 Java 版本信息"),
    }

    Ok(result)
}

#[command]
pub async fn get_java_versions() -> Result<Vec<JavaVersion>, String> {
    tokio::task::spawn_blocking(|| {
        let mut scanner = JavaScanner::new();
        scanner.scan_system_java().found_javas
    })
    .await
    .map_err(|e| format!("Java 扫描任务失败: {}", e))
}

#[command]
pub async fn get_recommended_java() -> Result<Option<JavaVersion>, String> {
    tokio::task::spawn_blocking(|| {
        let mut scanner = JavaScanner::new();
        scanner.scan_system_java().recommended_java
    })
    .await
    .map_err(|e| format!("Java 扫描任务失败: {}", e))
}
