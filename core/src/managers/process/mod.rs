
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub mod manager;
pub use manager::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessStatus {
    Starting,
    Running,
    Stopping,
    Stopped,
    Crashed,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameProcess {
    pub pid: u32,
    pub version: String,
    pub username: String,
    pub start_time: DateTime<Utc>,
    pub end_time: Option<DateTime<Utc>>,
    pub status: ProcessStatus,
    pub last_heartbeat: DateTime<Utc>,
    pub log_file: String,
    pub exit_code: Option<i32>,
    pub error_message: Option<String>,
    pub notes: Vec<String>,
    pub restart_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessResourceStats {
    pub pid: u32,
    pub timestamp: DateTime<Utc>,
    pub cpu_usage: f32,
    pub memory_usage: u64,
    pub disk_io_read: u64,
    pub disk_io_write: u64,
    pub network_io_read: u64,
    pub network_io_write: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessStats {
    pub total: usize,
    pub running: usize,
    pub stopping: usize,
    pub stopped: usize,
    pub crashed: usize,
    pub error: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrashReport {
    pub pid: u32,
    pub timestamp: DateTime<Utc>,
    pub exit_code: i32,
    pub error_message: String,
    pub log_tail: Vec<String>,
    pub last_cpu_usage: Option<f32>,
    pub last_memory_usage: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoRestartConfig {
    pub enabled: bool,
    pub max_restarts: u32,
    pub restart_delay_seconds: u64,
    pub reset_window_seconds: u64,
}

impl Default for AutoRestartConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_restarts: 5,
            restart_delay_seconds: 5,
            reset_window_seconds: 60,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManagerPerformanceMetrics {
    pub total_starts: u64,
    pub total_stops: u64,
    pub total_crashes: u64,
    pub total_restarts: u64,
    pub avg_startup_time_ms: f64,
    pub peak_memory_usage: u64,
    pub total_log_writes: u64,
    pub last_updated: DateTime<Utc>,
}

impl Default for ManagerPerformanceMetrics {
    fn default() -> Self {
        Self {
            total_starts: 0,
            total_stops: 0,
            total_crashes: 0,
            total_restarts: 0,
            avg_startup_time_ms: 0.0,
            peak_memory_usage: 0,
            total_log_writes: 0,
            last_updated: Utc::now(),
        }
    }
}

#[derive(Debug)]
pub enum ProcessManagerEvent {
    ProcessStarted(GameProcess),
    ProcessStopped(u32, Option<i32>),
    ProcessCrashed(u32, CrashReport),
    ProcessRestarted(u32),
}
