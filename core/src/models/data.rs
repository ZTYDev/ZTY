
use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinecraftVersion {
    pub version_id: String,
    pub version_type: String,
    pub release_time: String,
    pub time: String,
    pub main_class: Option<String>,
    pub assets: String,
    pub java_version: Option<String>,
    pub server_jar: bool,
    pub downloads_count: i64,
    pub last_played: Option<String>,
    pub play_time: i64,
    pub is_custom: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl Default for MinecraftVersion {
    fn default() -> Self {
        let now = Utc::now().to_rfc3339();
        Self {
            version_id: String::new(),
            version_type: "release".to_string(),
            release_time: now.clone(),
            time: now.clone(),
            main_class: None,
            assets: String::new(),
            java_version: None,
            server_jar: false,
            downloads_count: 0,
            last_played: None,
            play_time: 0,
            is_custom: false,
            created_at: now.clone(),
            updated_at: now,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameAccount {
    pub id: i64,
    pub account_type: String,
    pub username: String,
    pub uuid: String,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub skin_url: Option<String>,
    pub is_selected: bool,
    pub last_login: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl Default for GameAccount {
    fn default() -> Self {
        let now = Utc::now().to_rfc3339();
        Self {
            id: 0,
            account_type: "offline".to_string(),
            username: String::new(),
            uuid: String::new(),
            access_token: None,
            refresh_token: None,
            profile_id: None,
            profile_name: None,
            skin_url: None,
            is_selected: false,
            last_login: None,
            created_at: now.clone(),
            updated_at: now,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mod {
    pub instance_id: String,
    pub mod_id: String,
    pub file_name: String,
    pub display_name: Option<String>,
    pub version: Option<String>,
    pub authors: Option<String>,
    pub description: Option<String>,
    pub file_size: i64,
    pub enabled: bool,
    pub installed_at: String,
    pub updated_at: String,
}

impl Default for Mod {
    fn default() -> Self {
        let now = Utc::now().to_rfc3339();
        Self {
            instance_id: "default".to_string(),
            mod_id: String::new(),
            file_name: String::new(),
            display_name: None,
            version: None,
            authors: None,
            description: None,
            file_size: 0,
            enabled: true,
            installed_at: now.clone(),
            updated_at: now,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameProcess {
    pub instance_id: String,
    pub process_id: Option<u32>,
    pub version_id: String,
    pub account_uuid: String,
    pub java_path: String,
    pub jvm_args: Vec<String>,
    pub game_args: Vec<String>,
    pub start_time: DateTime<Utc>,
    pub status: ProcessStatus,
    pub cpu_usage: f64,
    pub memory_usage: u64,
    pub last_updated: DateTime<Utc>,
}

impl Default for GameProcess {
    fn default() -> Self {
        Self {
            instance_id: String::new(),
            process_id: None,
            version_id: String::new(),
            account_uuid: String::new(),
            java_path: String::new(),
            jvm_args: Vec::new(),
            game_args: Vec::new(),
            start_time: Utc::now(),
            status: ProcessStatus::Stopped,
            cpu_usage: 0.0,
            memory_usage: 0,
            last_updated: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ProcessStatus {
    Starting,
    Running,
    Stopping,
    Stopped,
    Crashed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchHistoryEntry {
    pub id: i64,
    pub instance_id: String,
    pub account_id: Option<i64>,
    pub java_path: Option<String>,
    pub max_memory: i64,
    pub min_memory: i64,
    pub jvm_args: Option<String>,
    pub game_args: Option<String>,
    pub status: String,
    pub exit_code: Option<i64>,
    pub start_time: String,
    pub end_time: Option<String>,
    pub created_at: String,
}

impl Default for LaunchHistoryEntry {
    fn default() -> Self {
        let now = Utc::now().to_rfc3339();
        Self {
            id: 0,
            instance_id: String::new(),
            account_id: None,
            java_path: None,
            max_memory: 0,
            min_memory: 0,
            jvm_args: None,
            game_args: None,
            status: "success".to_string(),
            exit_code: None,
            start_time: now.clone(),
            end_time: None,
            created_at: now,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaVersion {
    pub id: i64,
    pub path: String,
    pub version: String,
    pub architecture: String,
    pub is_auto_detected: bool,
    pub is_valid: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl Default for JavaVersion {
    fn default() -> Self {
        let now = Utc::now().to_rfc3339();
        Self {
            id: 0,
            path: String::new(),
            version: String::new(),
            architecture: "x64".to_string(),
            is_auto_detected: false,
            is_valid: true,
            created_at: now.clone(),
            updated_at: now,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrashReport {
    pub report_id: String,
    pub instance_id: String,
    pub crash_time: DateTime<Utc>,
    pub exit_code: Option<i32>,
    pub error_message: String,
    pub stack_trace: Option<String>,
    pub crash_log_path: Option<String>,
    pub game_log_path: Option<String>,
}

impl Default for CrashReport {
    fn default() -> Self {
        Self {
            report_id: String::new(),
            instance_id: String::new(),
            crash_time: Utc::now(),
            exit_code: None,
            error_message: String::new(),
            stack_trace: None,
            crash_log_path: None,
            game_log_path: None,
        }
    }
}

