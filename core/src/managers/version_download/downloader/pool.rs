//! 全局连接池 (移植自 oaoi downloader/pool.rs)。
//!
//! 每个文件流、每个文件分片都必须先从这里拿连接许可, 所以整个下载器
//! 会被同一个全局连接上限约束住。这与 tokio::sync::Semaphore 不同:
//! ConnectionPool 的 permit 在 Drop 时无条件释放, 即使分片 panic 也不会泄漏。
//!
//! 这里使用 std::sync::Condvar 而不是 tokio::sync::Semaphore, 因为分片下载
//! 跑在独立下载 runtime 的 worker 线程上, 阻塞等待许可更直观。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Debug)]
pub struct ConnectionPool {
    max: usize,
    active: Mutex<usize>,
    wake: Condvar,
}

impl ConnectionPool {
    pub fn new(max: usize) -> Self {
        Self {
            max: max.max(1),
            active: Mutex::new(0),
            wake: Condvar::new(),
        }
    }

    pub fn limit(&self) -> usize {
        self.max
    }

    pub fn active(&self) -> usize {
        *self.active.lock().unwrap()
    }

    pub fn wake_all(&self) {
        self.wake.notify_all();
    }

    /// 阻塞获取一个连接许可, 直到取消信号置位或拿到许可。
    ///
    /// 每 200ms 检查一次取消信号, 避免永久阻塞。
    pub fn acquire(
        self: &Arc<Self>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<ConnectionPermit, String> {
        let mut active = self.active.lock().unwrap();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".to_string());
            }
            if *active < self.max {
                *active += 1;
                return Ok(ConnectionPermit {
                    pool: self.clone(),
                });
            }
            let (next, _) = self
                .wake
                .wait_timeout(active, Duration::from_millis(200))
                .unwrap();
            active = next;
        }
    }

    /// 非阻塞尝试获取许可, 失败返回 None。
    pub fn try_acquire(self: &Arc<Self>) -> Option<ConnectionPermit> {
        let mut active = self.active.lock().ok()?;
        if *active >= self.max {
            return None;
        }
        *active += 1;
        Some(ConnectionPermit {
            pool: self.clone(),
        })
    }

    fn release(&self) {
        let mut active = self.active.lock().unwrap();
        *active = active.saturating_sub(1);
        self.wake.notify_one();
    }
}

#[derive(Debug)]
pub struct ConnectionPermit {
    pool: Arc<ConnectionPool>,
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        self.pool.release();
    }
}

static GLOBAL_POOL: once_cell::sync::OnceCell<Arc<ConnectionPool>> = once_cell::sync::OnceCell::new();

/// 全进程共享的连接池: 上限取 DownloadEngineOptions 的 max_global_connections (64)。
///
/// 每个文件流、每个分片都要先拿到许可, 所以并发总量由这里兜底, 不再依赖各调用点
/// 自己 new 一个 Semaphore。
pub fn global_connection_pool() -> Arc<ConnectionPool> {
    GLOBAL_POOL
        .get_or_init(|| {
            Arc::new(ConnectionPool::new(
                super::options::DownloadEngineOptions::default_global_connection_limit(),
            ))
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acquire_and_release_respects_limit() {
        let pool = Arc::new(ConnectionPool::new(2));
        let cancel = Arc::new(AtomicBool::new(false));

        let p1 = pool.acquire(&cancel).unwrap();
        let p2 = pool.acquire(&cancel).unwrap();
        assert_eq!(pool.active(), 2);

        // 第三个 acquire 应该阻塞, 不会立即成功 (除非释放)
        assert!(pool.try_acquire().is_none());

        drop(p1);
        assert_eq!(pool.active(), 1);

        let p3 = pool.try_acquire().unwrap();
        assert_eq!(pool.active(), 2);

        drop(p2);
        drop(p3);
        assert_eq!(pool.active(), 0);
    }

    #[test]
    fn cancel_aborts_acquire() {
        let pool = Arc::new(ConnectionPool::new(1));
        let cancel = Arc::new(AtomicBool::new(false));

        let _guard = pool.acquire(&cancel).unwrap();
        // 第二次 acquire 会阻塞, 因为已经达到上限
        // 但取消信号置位后应该能跳出
        cancel.store(true, Ordering::Relaxed);

        // 此时 acquire 应当立即返回 Err
        let result = pool.acquire(&cancel);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "cancelled");
    }
}
