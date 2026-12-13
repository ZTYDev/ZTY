use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigStats {
    pub total_updates: u64,
    pub preset_changes: HashMap<String, u64>,
    pub last_updated: Option<String>,
    pub theme_changes: u64,
    pub language_changes: u64,
}

impl Default for ConfigStats {
    fn default() -> Self {
        Self {
            total_updates: 0,
            preset_changes: HashMap::new(),
            last_updated: None,
            theme_changes: 0,
            language_changes: 0,
        }
    }
}

impl ConfigStats {
    pub fn record_update(&mut self) {
        self.total_updates += 1;
        // Bug-053 修复: 统一使用 Utc, 与项目其他时间戳保持一致 (auth, token_store, msa_*, logger 等)
        self.last_updated = Some(chrono::Utc::now().to_rfc3339());
    }
    
    pub fn record_preset_change(&mut self, preset: &str) {
        *self.preset_changes.entry(preset.to_string()).or_insert(0) += 1;
    }
    
    pub fn record_theme_change(&mut self) {
        self.theme_changes += 1;
    }
    
    pub fn record_language_change(&mut self) {
        self.language_changes += 1;
    }
    
    pub fn get_most_used_preset(&self) -> Option<(&String, &u64)> {
        self.preset_changes.iter()
            .max_by_key(|&(_, count)| count)
    }
}
