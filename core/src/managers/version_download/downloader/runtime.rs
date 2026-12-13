//! 下载专用 tokio runtime。
//!
//! 移植自 oaoi 启动器 (manager.rs:576-583)。把下载任务跑在独立 runtime 上,
//! 避免 UI 线程抖动影响下载吞吐, 也方便后续按需调整 worker 数。
//!
//! 设计目标:
//! - 独立 worker 线程, 命名 `zty-downloader-io`, 便于排查
//! - 不阻塞 Tauri 默认 runtime
//! - 一次性创建, 全局复用 (OnceCell)

use once_cell::sync::OnceCell;
use std::sync::Arc;
use tokio::runtime::Runtime;

static DOWNLOAD_RUNTIME: OnceCell<Arc<Runtime>> = OnceCell::new();

/// 构建下载专用 runtime (2 worker 线程, 多线程调度)。
///
/// 与 oaoi build_download_runtime 一致, worker 数 = 2,
/// 在低配机器上不会与 Tauri 主 runtime 争抢 CPU。
pub fn build_download_runtime() -> Result<Runtime, std::io::Error> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(2)
        .thread_name("zty-downloader-io")
        .build()
}

/// 获取全局共享的下载 runtime (懒加载)。
///
/// 首次调用时创建, 后续复用。若创建失败说明系统资源严重不足,
/// 调用方应回退到 Tauri 默认 runtime。
pub fn shared_download_runtime() -> Option<&'static Arc<Runtime>> {
    DOWNLOAD_RUNTIME
        .get_or_try_init(|| match build_download_runtime() {
            Ok(rt) => Ok(Arc::new(rt)),
            Err(e) => {
                tracing::error!("构建下载专用 runtime 失败, 回退到默认 runtime: {}", e);
                Err(())
            }
        })
        .ok()
}

/// 在下载专用 runtime 上执行 future。
///
/// 若专用 runtime 不可用, 则回退到当前 runtime (兼容旧调用方)。
pub fn spawn_on_download<F>(future: F) -> tokio::task::JoinHandle<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    if let Some(rt) = shared_download_runtime() {
        rt.spawn(future)
    } else {
        // 回退: 在当前 runtime 上调度
        tokio::spawn(future)
    }
}
