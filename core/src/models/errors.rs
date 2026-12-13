
use std::io;
use serde::{Serialize, Deserialize};
use thiserror::Error;
use serde::ser::SerializeStruct;

#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    
    #[error("TOML parse error: {0}")]
    TomlParse(#[from] toml::de::Error),
    
    #[error("TOML serialize error: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
    
    #[error("JSON parse error: {0}")]
    JsonParse(#[from] serde_json::Error),
    
    #[error("Validation error: {field}: {message}")]
    Validation {
        field: String,
        message: String,
    },
    
    #[error("Migration error: from {from_version} to {to_version}: {message}")]
    Migration {
        from_version: String,
        to_version: String,
        message: String,
    },
    
    #[error("Backup error: {0}")]
    Backup(String),
    
    #[error("Export error: {0}")]
    Export(String),
    
    #[error("Import error: {0}")]
    Import(String),
    
    #[error("Lock error: {0}")]
    Lock(String),
}

impl ConfigError {
    pub fn validation(field: impl Into<String>, message: impl Into<String>) -> Self {
        ConfigError::Validation {
            field: field.into(),
            message: message.into(),
        }
    }
    
    pub fn migration(from: impl Into<String>, to: impl Into<String>, msg: impl Into<String>) -> Self {
        ConfigError::Migration {
            from_version: from.into(),
            to_version: to.into(),
            message: msg.into(),
        }
    }
}

#[derive(Error, Debug)]
pub enum ProcessError {
    #[error("Process already running")]
    AlreadyRunning,
    
    #[error("Process not found")]
    NotFound,
    
    #[error("Process spawn failed: {0}")]
    SpawnFailed(String),
    
    #[error("Process kill failed: {0}")]
    KillFailed(String),
    
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    
    #[error("Invalid Java path: {0}")]
    InvalidJavaPath(String),
    
    #[error("Invalid version: {0}")]
    InvalidVersion(String),
    
    #[error("Invalid account: {0}")]
    InvalidAccount(String),
    
    #[error("Timeout")]
    Timeout,
    
    #[error("Process manager not initialized")]
    NotInitialized,
}

#[derive(Error, Debug)]
pub enum ApiError {
    #[error("Database error: {0}")]
    Database(String),
    
    #[error("Process error: {0}")]
    Process(#[from] ProcessError),
    
    #[error("Config error: {0}")]
    Config(#[from] ConfigError),
    
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    
    #[error("Validation error: {0}")]
    Validation(String),
    
    #[error("Not found: {0}")]
    NotFound(String),
    
    #[error("Unauthorized: {0}")]
    Unauthorized(String),
    
    #[error("Internal error: {0}")]
    Internal(String),
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    pub data: Option<T>,
    pub error: Option<String>,
    pub message: Option<String>,
}

impl<T> ApiResponse<T> {
    pub fn success(data: T) -> Self {
        Self {
            success: true,
            data: Some(data),
            error: None,
            message: None,
        }
    }
    
    pub fn success_with_message(data: T, message: String) -> Self {
        Self {
            success: true,
            data: Some(data),
            error: None,
            message: Some(message),
        }
    }
    
    pub fn error(message: String) -> Self {
        Self {
            success: false,
            data: None,
            error: Some(message),
            message: None,
        }
    }
    
    pub fn error_with_details(error: String, message: String) -> Self {
        Self {
            success: false,
            data: None,
            error: Some(error),
            message: Some(message),
        }
    }
}

impl<T: Serialize> Serialize for ApiResponse<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut state = serializer.serialize_struct("ApiResponse", 4)?;
        state.serialize_field("success", &self.success)?;
        state.serialize_field("data", &self.data)?;
        state.serialize_field("error", &self.error)?;
        state.serialize_field("message", &self.message)?;
        state.end()
    }
}
