use crate::models::{
    AppConfig, ConfigError,
    ConfigPreset, ConfigStats,
    GameConfigUpdate, JavaConfigUpdate, DownloadConfigUpdate, SkinConfigUpdate, UiConfig,
    UiConfigUpdate,
};
use crate::utils::get_app_base_dir;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::Arc;
use std::sync::RwLock;
use std::collections::HashMap;
use tauri::{AppHandle, Emitter};
use chrono::Local;

pub type ConfigObserverFn = Arc<dyn Fn(&AppConfig) + Send + Sync>;

#[derive(Clone)]
pub struct ConfigManager {
    config: Arc<Mutex<AppConfig>>,
    stats: Arc<Mutex<ConfigStats>>,
    observers: Arc<RwLock<HashMap<String, ConfigObserverFn>>>,
    config_path: PathBuf,
    backup_dir: PathBuf,
    stats_path: PathBuf,
    max_backups: usize,
}

impl ConfigManager {
    pub fn new() -> Self {
        tracing::debug!("Initializing ConfigManager");
        
        let config_dir = get_app_base_dir().join("config");
        fs::create_dir_all(&config_dir).ok();
        
        let backup_dir = config_dir.join("backups");
        fs::create_dir_all(&backup_dir).ok();
        
        let config_path = config_dir.join("config.toml");
        let stats_path = config_dir.join("config-stats.json");
        
        let config = if config_path.exists() {
            match Self::load_from_file(&config_path) {
                Ok(c) => c,
                Err(e) => {
                    tracing::error!("Failed to load config, using defaults: {}", e);
                    let default_config = AppConfig::default();
                    let _ = Self::save_to_file(&config_path, &default_config);
                    default_config
                }
            }
        } else {
            let default_config = AppConfig::default();
            if let Err(e) = Self::save_to_file(&config_path, &default_config) {
                tracing::error!("Failed to save default config: {}", e);
            }
            default_config
        };
        
        let stats = if stats_path.exists() {
            match Self::load_stats_from_file(&stats_path) {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!("Failed to load stats, using defaults: {}", e);
                    ConfigStats::default()
                }
            }
        } else {
            ConfigStats::default()
        };
        
        ConfigManager {
            config: Arc::new(Mutex::new(config)),
            stats: Arc::new(Mutex::new(stats)),
            observers: Arc::new(RwLock::new(HashMap::new())),
            config_path,
            backup_dir,
            stats_path,
            max_backups: 10,
        }
    }
    
    pub fn register_observer(&self, id: String, callback: ConfigObserverFn) {
        tracing::debug!("Registering config observer: {}", id);
        // Bug-030 修复: 锁毒化时不再 panic, 记录错误并恢复 (使用空 HashMap 重建)
        match self.observers.write() {
            Ok(mut observers) => {
                observers.insert(id, callback);
            }
            Err(poisoned) => {
                tracing::error!("observers 写锁毒化, 正在恢复: {}", poisoned);
                let mut observers = poisoned.into_inner();
                observers.insert(id, callback);
            }
        }
    }

    pub fn unregister_observer(&self, id: &str) {
        tracing::debug!("Unregistering config observer: {}", id);
        // Bug-030 修复: 锁毒化时不再 panic
        match self.observers.write() {
            Ok(mut observers) => {
                observers.remove(id);
            }
            Err(poisoned) => {
                tracing::error!("observers 写锁毒化 (unregister), 正在恢复: {}", poisoned);
                poisoned.into_inner().remove(id);
            }
        }
    }

    /// Bug-029 修复: 不再持读锁调回调.
    ///
    /// 原实现在持读锁期间调用 observer 回调, 若回调内部尝试
    /// register/unregister observer (需要写锁), 会造成死锁.
    ///
    /// 现在先在读锁保护下克隆回调列表, 释放读锁后再逐一调用,
    /// 避免回调内嵌套锁操作导致的死锁.
    /// Bug-030 修复: 锁毒化时不再 panic, 记录错误后恢复.
    fn notify_observers(&self, config: &AppConfig) {
        let callbacks: Vec<ConfigObserverFn> = match self.observers.read() {
            Ok(observers) => observers.values().cloned().collect(),
            Err(poisoned) => {
                tracing::error!("observers 读锁毒化 (notify), 正在恢复: {}", poisoned);
                poisoned.into_inner().values().cloned().collect()
            }
        };

        // 释放读锁后再调用回调, 避免回调内嵌套锁操作导致死锁
        for callback in callbacks {
            // 捕获单个回调的 panic, 防止一个 observer 异常影响其他 observer
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                callback(config);
            }));
            if let Err(e) = result {
                tracing::error!("config observer 回调 panic: {:?}", e);
            }
        }
    }
    
    fn load_from_file(path: &PathBuf) -> Result<AppConfig, ConfigError> {
        tracing::debug!("Loading config from: {:?}", path);
        let content = fs::read_to_string(path)?;
        let mut config: AppConfig = toml::from_str(&content)?;
        Self::decrypt_config_secrets(&mut config);
        // 新增：执行配置迁移
        let loaded_version = config.version.clone();
        if loaded_version != AppConfig::CURRENT_VERSION {
            config.version = AppConfig::CURRENT_VERSION.to_string();
            config.migrate(&loaded_version)?;
            tracing::info!("Config migrated from {} to {}", loaded_version, AppConfig::CURRENT_VERSION);
        }
        config.validate()?;
        Ok(config)
    }

    fn decrypt_config_secrets(config: &mut AppConfig) {
        use crate::managers::database::secret::decrypt_token_auto;
        if !config.download.curseforge_api_key.is_empty() {
            if let Ok(value) = decrypt_token_auto(&config.download.curseforge_api_key) {
                config.download.curseforge_api_key = value;
            }
        }
        if !config.ui.github_token.is_empty() {
            if let Ok(value) = decrypt_token_auto(&config.ui.github_token) {
                config.ui.github_token = value;
            }
        }
    }

    fn encrypt_config_secrets(config: &AppConfig) -> AppConfig {
        use crate::managers::database::secret::encrypt_token_auto;
        let mut out = config.clone();
        if !out.download.curseforge_api_key.trim().is_empty() {
            if let Ok(value) = encrypt_token_auto(out.download.curseforge_api_key.trim()) {
                if value.starts_with("v1:") {
                    out.download.curseforge_api_key = value;
                }
            }
        }
        if !out.ui.github_token.trim().is_empty() {
            if let Ok(value) = encrypt_token_auto(out.ui.github_token.trim()) {
                if value.starts_with("v1:") {
                    out.ui.github_token = value;
                }
            }
        }
        out
    }

    fn save_to_file(path: &PathBuf, config: &AppConfig) -> Result<(), ConfigError> {
        tracing::debug!("Saving config to: {:?}", path);
        config.validate()?;
        let stored = Self::encrypt_config_secrets(config);
        let content = toml::to_string_pretty(&stored)?;
        fs::write(path, content)?;
        Ok(())
    }
    
    fn load_stats_from_file(path: &PathBuf) -> Result<ConfigStats, ConfigError> {
        tracing::debug!("Loading stats from: {:?}", path);
        let content = fs::read_to_string(path)?;
        let stats: ConfigStats = serde_json::from_str(&content)?;
        Ok(stats)
    }
    
    fn save_stats_to_file(&self, path: &PathBuf, stats: &ConfigStats) -> Result<(), ConfigError> {
        tracing::debug!("Saving stats to: {:?}", path);
        let content = serde_json::to_string_pretty(stats)?;
        fs::write(path, content)?;
        Ok(())
    }
    
    /// 创建配置文件备份。
    ///
    /// 返回值语义：
    /// - `Ok(Some(PathBuf))`：备份成功，返回备份文件路径
    /// - `Ok(None)`：配置文件不存在，无需备份（这是正常行为，不算错误）
    /// - `Err(ConfigError)`：备份过程中发生错误
    fn create_backup(&self) -> Result<Option<PathBuf>, ConfigError> {
        if !self.config_path.exists() {
            tracing::debug!("Config file does not exist, no backup created");
            return Ok(None);
        }

        let timestamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
        let backup_path = self.backup_dir.join(format!("config_{}.toml", timestamp));

        fs::copy(&self.config_path, &backup_path)?;
        tracing::info!("Created backup at: {:?}", backup_path);

        self.cleanup_old_backups()?;

        Ok(Some(backup_path))
    }
    
    fn cleanup_old_backups(&self) -> Result<(), ConfigError> {
        let mut backups: Vec<_> = fs::read_dir(&self.backup_dir)?
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("toml"))
            .collect();
        
        backups.sort_by(|a, b| b.path().cmp(&a.path()));
        
        for (i, backup) in backups.iter().enumerate() {
            if i >= self.max_backups {
                tracing::info!("Removing old backup: {:?}", backup.path());
                fs::remove_file(backup.path())?;
            }
        }
        
        Ok(())
    }
    
    pub fn get_config(&self) -> Result<AppConfig, ConfigError> {
        let config = self.config.lock()
            .map_err(|e| ConfigError::Lock(e.to_string()))?;
        Ok(config.clone())
    }
    
    pub fn get_stats(&self) -> Result<ConfigStats, ConfigError> {
        let stats = self.stats.lock()
            .map_err(|e| ConfigError::Lock(e.to_string()))?;
        Ok(stats.clone())
    }
    
    fn update_config_internal(&self, new_config: AppConfig, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        new_config.validate()?;

        let old_config = self.get_config()?;

        // CFG-06 修复: 备份职责单一——只有 update_config_internal 负责创建备份,
        // reset()/restore_backup()/import_config() 等上层方法禁止直接调用 create_backup,
        // 避免在同一次更新中创建两次备份.
        let _backup = self.create_backup()?;

        Self::save_to_file(&self.config_path, &new_config)?;
        
        {
            let mut config = self.config.lock().map_err(|e| ConfigError::Lock(e.to_string()))?;
            *config = new_config.clone();
        }
        
        let stats_to_save = {
            let mut stats = self.stats.lock().map_err(|e| ConfigError::Lock(e.to_string()))?;
            stats.record_update();
            
            if old_config.current_preset != new_config.current_preset {
                let preset_str = format!("{:?}", new_config.current_preset);
                stats.record_preset_change(&preset_str);
            }
            
            if old_config.ui.theme != new_config.ui.theme {
                stats.record_theme_change();
            }
            
            if old_config.ui.language != new_config.ui.language {
                stats.record_language_change();
            }
            
            stats.clone()
        };
        
        self.save_stats_to_file(&self.stats_path, &stats_to_save)?;
        
        tracing::info!("Config updated successfully");
        
        self.notify_observers(&new_config);
        
        if let Some(handle) = app_handle {
            let _ = handle.emit("config-updated", &new_config);
            
            if old_config.ui.theme != new_config.ui.theme {
                let _ = handle.emit("theme-changed", &new_config.ui.theme);
            }
            
            if old_config.ui.language != new_config.ui.language {
                let _ = handle.emit("language-changed", &new_config.ui.language);
            }
            
            if old_config.game.selected_version != new_config.game.selected_version {
                let _ = handle.emit("version-changed", &new_config.game.selected_version);
            }

            // 界面布局由后端持久化, 变化时广播给前端, 让其它窗口/页面即时套用新外壳
            if old_config.ui.layout != new_config.ui.layout {
                let _ = handle.emit("ui-layout-changed", &new_config.ui.layout);
            }
        }
        
        Ok(())
    }
    
    pub fn update_config(&self, new_config: AppConfig, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        self.update_config_internal(new_config, app_handle)
    }
    
    pub fn apply_preset(&self, preset: String, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        let preset_enum = match preset.as_str() {
            "Balanced" => ConfigPreset::Balanced,
            "HighPerformance" => ConfigPreset::HighPerformance,
            "PowerSaving" => ConfigPreset::PowerSaving,
            _ => return Err(ConfigError::validation("preset", "Invalid preset name")),
        };

        let mut config = self.get_config()?;
        config.apply_preset(preset_enum);

        self.update_config(config, app_handle)
    }
    
    pub fn update_game_config(&self, patch: GameConfigUpdate, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        let mut config = self.get_config()?;
        patch.merge_into(&mut config.game);
        // PCL「自动配置内存」: 切换选中版本后堆大小要跟着版本重算,
        // 否则换了 1.20 还沿用 1.7 的小堆, 自动配置就名不副实。
        Self::apply_auto_memory(&mut config);
        self.update_config(config, app_handle)
    }
    
    pub fn update_java_config(&self, patch: JavaConfigUpdate, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        let mut config = self.get_config()?;
        patch.merge_into(&mut config.java);
        Self::apply_auto_memory(&mut config);
        self.update_config(config, app_handle)
    }

    /// PCL 布局「自动配置内存」: 按当前选中的游戏版本推导堆大小并写入 java 配置
    ///
    /// 只有在 `ui.pcl_memory_auto` 为真且前端已探测出物理内存上限时才生效;
    /// 自定义模式下完全不动 java 配置, 保证用户手填的数值不会被覆盖。
    fn apply_auto_memory(config: &mut AppConfig) {
        if !config.ui.pcl_memory_auto {
            return;
        }
        let cap = config.ui.pcl_auto_memory_cap;
        if cap == 0 {
            return;
        }
        let game_version = config
            .game
            .selected_version
            .as_deref()
            .map(str::trim)
            .filter(|version| !version.is_empty());
        let max_memory = UiConfig::auto_memory_for_version(cap, game_version);
        if max_memory < UiConfig::PCL_MEMORY_RANGE.0 {
            return;
        }
        config.java.memory_max = max_memory;
        // 起始堆按上限的一半, 但不超过 2048MB, 避免小内存机器一开服就吃满
        config.java.memory_min = (max_memory / 2).min(2048).max(512);
    }
    
    pub fn update_download_config(&self, patch: DownloadConfigUpdate, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        let mut config = self.get_config()?;
        patch.merge_into(&mut config.download);
        self.update_config(config, app_handle)
    }
    
    pub fn update_ui_config(&self, patch: UiConfigUpdate, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        let mut config = self.get_config()?;
        patch.merge_into(&mut config.ui)?;
        // 开启自动内存 / 更新探测到的上限时, 顺带把 java 内存同步成推导值
        Self::apply_auto_memory(&mut config);
        self.update_config(config, app_handle)
    }

    pub fn update_skin_config(&self, patch: SkinConfigUpdate, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        let mut config = self.get_config()?;
        patch.merge_into(&mut config.skin);
        self.update_config(config, app_handle)
    }

    /// Bug C-01 修复(方案B): 深度合并策略 - 仅更新传入的字段, 未传入字段保留原值.
    /// 前端可以安全地只传需要修改的字段 (如只传 { "theme": "dark" }),
    /// 其他 UI 配置 (show_news, window_width, window_height) 不会被重置.
    /// 使用 serde_json::Value 接收 partial config, 通过字段存在性判断是否更新.
    pub fn update_ui_config_partial(&self, partial: serde_json::Value, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        let mut config = self.get_config()?;

        if let Some(obj) = partial.as_object() {
            // 仅更新 JSON 中明确存在的字段
            if let Some(theme) = obj.get("theme").and_then(|v| v.as_str()) {
                if !theme.is_empty() {
                    config.ui.theme = theme.to_string();
                }
            }
            if let Some(language) = obj.get("language").and_then(|v| v.as_str()) {
                if !language.is_empty() {
                    config.ui.language = language.to_string();
                }
            }
            // Bug C-01 修复: show_news, window_width, window_height 现在可以安全更新
            // 仅当前端显式传入时才更新, 未传入字段保留原值
            if let Some(show_news) = obj.get("showNews").or_else(|| obj.get("show_news")).and_then(|v| v.as_bool()) {
                config.ui.show_news = show_news;
            }
            if let Some(width) = obj.get("windowWidth").or_else(|| obj.get("window_width")).and_then(|v| v.as_u64()) {
                config.ui.window_width = width as u32;
            }
            if let Some(height) = obj.get("windowHeight").or_else(|| obj.get("window_height")).and_then(|v| v.as_u64()) {
                config.ui.window_height = height as u32;
            }
        }

        self.update_config(config, app_handle)
    }
    
    pub fn reload(&self) -> Result<(), ConfigError> {
        tracing::debug!("Reloading config");
        let current = self.get_config()?;
        let timestamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
        let pre_reload_backup = self.backup_dir.join(format!("config_pre_reload_{}.toml", timestamp));
        if let Err(e) = Self::save_to_file(&pre_reload_backup, &current) {
            tracing::warn!("Failed to backup current config before reload: {}", e);
        } else {
            tracing::info!("Pre-reload backup saved: {:?}", pre_reload_backup);
            let _ = self.cleanup_old_backups();
        }
        let config = Self::load_from_file(&self.config_path)?;
        *self.config.lock().map_err(|e| ConfigError::Lock(e.to_string()))? = config.clone();
        self.notify_observers(&config);
        Ok(())
    }
    
    pub fn reset(&self, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        tracing::warn!("Resetting config to defaults");
        // CFG-06 修复: 移除显式 create_backup() 调用, 由 update_config 内部统一负责备份,
        // 避免在同一次重置中创建两次备份.
        let default_config = AppConfig::default();
        self.update_config(default_config, app_handle)
    }
    
    pub fn export_config(&self, export_path: &PathBuf) -> Result<(), ConfigError> {
        tracing::info!("Exporting config to: {:?}", export_path);
        let config = self.get_config()?;
        Self::save_to_file(export_path, &config)?;
        Ok(())
    }
    
    pub fn import_config(&self, import_path: &PathBuf, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        tracing::info!("Importing config from: {:?}", import_path);
        let config = Self::load_from_file(import_path)?;
        self.update_config(config, app_handle)
    }
    
    pub fn list_backups(&self) -> Result<Vec<String>, ConfigError> {
        let mut backups: Vec<_> = fs::read_dir(&self.backup_dir)?
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("toml"))
            .map(|entry| entry.path().to_string_lossy().to_string())
            .collect();
        
        backups.sort_by(|a, b| b.cmp(a));
        Ok(backups)
    }
    
    pub fn restore_backup(&self, backup_path: &PathBuf, app_handle: Option<&AppHandle>) -> Result<(), ConfigError> {
        tracing::info!("Restoring backup from: {:?}", backup_path);
        if !backup_path.exists() {
            return Err(ConfigError::Backup("Backup file not found".to_string()));
        }
        
        let config = Self::load_from_file(backup_path)?;
        self.update_config(config, app_handle)
    }
}

impl Default for ConfigManager {
    fn default() -> Self {
        Self::new()
    }
}
