//! 下载源冷却表。
//!
//! 移植自 oaoi 启动器。这里只记录确实表现出限流、慢速或卡死的源。冷却 key 使用 URL 的
//! scheme + host + port，避免把不同 CDN 或镜像源混在一起。

use parking_lot::Mutex;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct SourceCooldownSnapshot {
    pub key: String,
    pub remaining: Duration,
    pub reason: String,
}

#[derive(Clone, Debug)]
struct SourceCooldownEntry {
    until: Instant,
    reason: String,
}

#[derive(Debug, Default)]
pub struct SourceCooldowns {
    entries: Mutex<HashMap<String, SourceCooldownEntry>>,
    // 入口地址可能会重定向到实际 CDN，这里只把入口映射到真实冷却源。
    aliases: Mutex<HashMap<String, String>>,
}

impl SourceCooldowns {
    pub fn remaining_for_url(&self, url: &str) -> Option<SourceCooldownSnapshot> {
        let key = source_key(url);
        let alias_target = self
            .aliases
            .lock()
            .get(&key).cloned();
        let lookup_key = alias_target.clone().unwrap_or_else(|| key.clone());
        let mut entries = self.entries.lock();
        let entry = match entries.get(&lookup_key) {
            Some(entry) => entry,
            None => {
                if alias_target.is_some() {
                    self.remove_alias(&key);
                }
                return None;
            }
        };
        let now = Instant::now();
        if entry.until <= now {
            entries.remove(&lookup_key);
            if alias_target.is_some() {
                self.remove_alias(&key);
            }
            return None;
        }

        Some(SourceCooldownSnapshot {
            key: lookup_key,
            remaining: entry.until.saturating_duration_since(now),
            reason: entry.reason.clone(),
        })
    }

    pub fn mark_url(
        &self,
        url: &str,
        reason: impl Into<String>,
        duration: Duration,
    ) -> SourceCooldownSnapshot {
        let key = source_key(url);
        let reason = reason.into();
        let until = Instant::now() + duration;
        let mut entries = self.entries.lock();
        entries
            .entry(key.clone())
            .and_modify(|entry| {
                if entry.until < until {
                    entry.until = until;
                }
                entry.reason = reason.clone();
            })
            .or_insert_with(|| SourceCooldownEntry {
                until,
                reason: reason.clone(),
            });

        SourceCooldownSnapshot {
            key,
            remaining: duration,
            reason,
        }
    }

    pub fn mark_alias(&self, alias_url: &str, target_url: &str) {
        let alias_key = source_key(alias_url);
        let target_key = source_key(target_url);
        if alias_key == target_key {
            return;
        }
        let mut aliases = self.aliases.lock();
        aliases.insert(alias_key, target_key);
    }

    fn remove_alias(&self, alias_key: &str) {
        let mut aliases = self.aliases.lock();
        aliases.remove(alias_key);
    }

    pub fn clear(&self) {
        self.entries.lock().clear();
        self.aliases.lock().clear();
    }

    pub fn len(&self) -> usize {
        self.entries.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub fn source_key(url: &str) -> String {
    match url::Url::parse(url.trim()) {
        Ok(parsed) => {
            let scheme = parsed.scheme();
            let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
            match parsed.port() {
                Some(port) => format!("{scheme}://{host}:{port}"),
                None => format!("{scheme}://{host}"),
            }
        }
        Err(_) => url.trim().to_ascii_lowercase(),
    }
}

pub fn is_source_pressure_error(error: &str) -> bool {
    if let Some(code) = http_status_in(error) {
        if matches!(code, 408 | 425 | 429) || (500..=599).contains(&code) {
            return true;
        }
    }
    let lower = error.to_ascii_lowercase();
    error.contains("下载过慢")
        || error.contains("下载卡住")
        || error.contains("请求超时")
        || error.contains("超时")
        || lower.contains("too slow")
        || lower.contains("stalled")
        || lower.contains("no progress")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("deadline")
        || lower.contains("connection reset")
        || lower.contains("connection closed")
        || lower.contains("http status 408")
        || lower.contains("http status 425")
        || lower.contains("http status 429")
        || lower.contains("http status 503")
        || lower.contains("http status 522")
}

fn http_status_in(error: &str) -> Option<u16> {
    let lower = error.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(offset) = lower[cursor..].find("http") {
        let start = cursor + offset + 4;
        let tail: String = lower[start..].chars().take(6).collect();
        let mut chars = tail.chars().peekable();
        let mut skipped = 0usize;
        while let Some(c) = chars.peek() {
            if c.is_ascii_digit() || skipped >= 3 {
                break;
            }
            if c.is_ascii_whitespace() || matches!(c, ':' | '_' | '-' | '/' | '=') {
                chars.next();
                skipped += 1;
                continue;
            }
            break;
        }
        let digits: String = chars.take_while(|c| c.is_ascii_digit()).collect();
        if digits.len() == 3 {
            if let Ok(code) = digits.parse::<u16>() {
                return Some(code);
            }
        }
        cursor = start;
    }
    None
}

static GLOBAL_COOLDOWNS: once_cell::sync::OnceCell<SourceCooldowns> =
    once_cell::sync::OnceCell::new();

pub fn global_source_cooldowns() -> &'static SourceCooldowns {
    GLOBAL_COOLDOWNS.get_or_init(SourceCooldowns::default)
}

pub fn reset_global_source_cooldowns() {
    global_source_cooldowns().clear();
}

pub const DEFAULT_COOLDOWN_SECS: u64 = 15;

