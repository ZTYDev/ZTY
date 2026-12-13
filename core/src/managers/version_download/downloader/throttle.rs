//! 整个下载引擎共享的限速器。
//!
//! 移植自 oaoi 启动器。限速值可以运行时修改，后面业务层要做限速时不需要改下载线程。

use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct GlobalThrottle {
    bytes_per_sec: AtomicU64,
    state: Mutex<ThrottleState>,
}

#[derive(Debug)]
struct ThrottleState {
    window_start: Instant,
    used: u64,
}

impl GlobalThrottle {
    pub fn new(limit: Option<u64>) -> Self {
        Self {
            bytes_per_sec: AtomicU64::new(limit.unwrap_or(0)),
            state: Mutex::new(ThrottleState {
                window_start: Instant::now(),
                used: 0,
            }),
        }
    }

    pub fn set_limit(&self, limit: Option<u64>) {
        self.bytes_per_sec
            .store(limit.unwrap_or(0), Ordering::Relaxed);
    }

    pub fn limit(&self) -> Option<u64> {
        match self.bytes_per_sec.load(Ordering::Relaxed) {
            0 => None,
            value => Some(value),
        }
    }

    /// 异步版本: 供 tokio 下载循环使用, 不阻塞运行时线程.
    pub async fn wait_for_async(
        &self,
        bytes: usize,
        cancel: Option<&AtomicBool>,
    ) -> Result<(), String> {
        let limit = self.bytes_per_sec.load(Ordering::Relaxed);
        if limit == 0 || bytes == 0 {
            return Ok(());
        }

        let mut remaining = bytes as u64;
        while remaining > 0 {
            if cancel.map(|flag| flag.load(Ordering::Relaxed)).unwrap_or(false) {
                return Err("cancelled".to_string());
            }

            // 锁只在计算额度时持有, await 前必须释放 (parking_lot guard 不是 Send)
            let wait_ms: u64 = {
                let mut state = self.state.lock();
                let elapsed = state.window_start.elapsed();
                if elapsed >= Duration::from_secs(1) {
                    state.window_start = Instant::now();
                    state.used = 0;
                }

                let chunk = remaining.min(limit);
                if state.used + chunk <= limit {
                    state.used += chunk;
                    remaining -= chunk;
                    0
                } else {
                    let sleep_for = Duration::from_secs(1).saturating_sub(elapsed);
                    sleep_for
                        .min(Duration::from_millis(100))
                        .as_millis()
                        .max(1) as u64
                }
            };

            if wait_ms > 0 {
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            }
        }

        Ok(())
    }

    pub fn wait_for(&self, bytes: usize, cancel: &AtomicBool) -> Result<(), String> {
        let limit = self.bytes_per_sec.load(Ordering::Relaxed);
        if limit == 0 || bytes == 0 {
            return Ok(());
        }

        // 单次 read 可能大于限速值，所以按桶额度分批扣。
        let mut remaining = bytes as u64;
        while remaining > 0 {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".to_string());
            }

            let mut state = self.state.lock();
            let elapsed = state.window_start.elapsed();
            if elapsed >= Duration::from_secs(1) {
                state.window_start = Instant::now();
                state.used = 0;
            }

            let chunk = remaining.min(limit);
            if state.used + chunk <= limit {
                state.used += chunk;
                remaining -= chunk;
                continue;
            }

            let sleep_for = Duration::from_secs(1).saturating_sub(elapsed);
            drop(state);
            thread::sleep(sleep_for.min(Duration::from_millis(100)));
        }

        Ok(())
    }
}

/// 全局共享限速器: 版本、模组、资源包等下载共用同一个额度.
static GLOBAL_THROTTLE: OnceLock<GlobalThrottle> = OnceLock::new();

pub fn global_throttle() -> &'static GlobalThrottle {
    GLOBAL_THROTTLE.get_or_init(|| GlobalThrottle::new(None))
}

/// 设置全局下载限速 (字节/秒); None 或 0 表示不限制.
pub fn set_global_speed_limit(limit: Option<u64>) {
    global_throttle().set_limit(limit);
}

/// 从设置页的 KB/s 值设置全局限速.
pub fn set_global_speed_limit_kb(kb: u32) {
    if kb == 0 {
        set_global_speed_limit(None);
    } else {
        set_global_speed_limit(Some(kb as u64 * 1024));
    }
}
