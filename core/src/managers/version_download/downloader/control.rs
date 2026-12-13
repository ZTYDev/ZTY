//! 下载暂停 / 恢复 / 取消控制。
//!
//! 由 `download_version` 任务创建, 通过轮询 `VersionDownloadManager` 中记录的
//! 任务状态来驱动; 底层下载循环在每个数据块写入前调用
//! [`DownloadControl::wait_while_paused`], 暂停时挂起而不丢数据, 恢复后继续。

use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Notify;

#[derive(Debug, Default)]
pub struct DownloadControl {
    cancelled: AtomicBool,
    paused: AtomicBool,
    notify: Notify,
}

impl DownloadControl {
    pub fn new() -> Self {
        Self::default()
    }

    /// 标记取消, 并唤醒所有等待中的任务
    pub fn cancel(&self) {
        if !self.cancelled.swap(true, Ordering::SeqCst) {
            self.notify.notify_waiters();
        }
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
    }

    /// 解除暂停, 唤醒等待中的任务
    pub fn resume(&self) {
        if self.paused.swap(false, Ordering::SeqCst) {
            self.notify.notify_waiters();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    /// 暂停时挂起等待; 取消时返回错误
    pub async fn wait_while_paused(&self) -> Result<(), String> {
        loop {
            // 先注册通知再检查状态, 避免 resume 发生在检查与等待之间导致永久挂起
            let notified = self.notify.notified();
            if self.is_cancelled() {
                return Err("下载已取消".to_string());
            }
            if !self.is_paused() {
                return Ok(());
            }
            notified.await;
        }
    }
}
