//! 模组管理器 - 增强版
//! 包含冲突检测、依赖校验、批量操作、资源包管理、世界存档管理

use crate::managers::database::DatabaseError;
use crate::utils::get_app_base_dir;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn, error};
use zip::{ZipArchive, ZipWriter};
use zip::write::SimpleFileOptions;

// ==================== MOD-16 修复: 事务嵌套检测 ====================
// 引入线程局部嵌套计数器, 在 unchecked_transaction 调用前检测是否已在事务内;
// debug 模式下 panic, release 模式下返回错误, 避免静默引入嵌套事务 bug.
thread_local! {
    static TX_NESTING: Cell<u32> = Cell::new(0);
}

/// RAII 守卫: 进入时 +1, 离开时 -1
struct TxDepthGuard;
impl TxDepthGuard {
    fn enter() -> Self {
        TX_NESTING.with(|c| c.set(c.get().saturating_add(1)));
        TxDepthGuard
    }
}
impl Drop for TxDepthGuard {
    fn drop(&mut self) {
        TX_NESTING.with(|c| c.set(c.get().saturating_sub(1)));
    }
}

/// 带嵌套检测的事务包装: debug 模式下断言不嵌套, release 模式下返回错误
fn checked_transaction(conn: &Connection) -> Result<rusqlite::Transaction, DatabaseError> {
    let depth = TX_NESTING.with(|c| c.get());
    if depth > 0 {
        // 嵌套检测: debug 下 panic, release 下返回错误
        #[cfg(debug_assertions)]
        panic!("检测到嵌套事务: 当前深度 {}", depth);
        #[cfg(not(debug_assertions))]
        return Err(DatabaseError::QueryFailed(rusqlite::Error::ToSqlConversionFailure(
            Box::new(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("嵌套事务检测: 已在事务内 (深度 {})", depth),
            ))
        )));
    }
    conn.unchecked_transaction().map_err(|e| DatabaseError::QueryFailed(e))
}

/// MOD-09/MOD-10 修复: 判断是否为约束冲突错误 (预期, 可跳过)
fn is_constraint_violation(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(ref err, _)
        if err.code == rusqlite::ErrorCode::ConstraintViolation)
}

/// P2-21: 判断两个 mod_loader 是否互斥
/// 互斥规则:
/// - Forge 与 Fabric / Quilt / NeoForge 互斥 (Forge 与 NeoForge 不兼容)
/// - NeoForge 与 Fabric / Quilt / Forge 互斥
/// - Fabric 与 Forge / NeoForge 互斥, 但与 Quilt 兼容
/// - Quilt 与 Forge / NeoForge 互斥, 但与 Fabric 兼容
fn loaders_conflict(a: &str, b: &str) -> bool {
    let a = a.trim_start_matches("ModLoaderType::").to_lowercase();
    let b = b.trim_start_matches("ModLoaderType::").to_lowercase();
    let a_is_forge = a.contains("forge") && !a.contains("neo");
    let a_is_neo = a.contains("neoforge") || a.contains("neo");
    let a_is_fabric = a.contains("fabric");
    let a_is_quilt = a.contains("quilt");
    let b_is_forge = b.contains("forge") && !b.contains("neo");
    let b_is_neo = b.contains("neoforge") || b.contains("neo");
    let b_is_fabric = b.contains("fabric");
    let b_is_quilt = b.contains("quilt");

    // Forge ↔ NeoForge 互斥 (1.20.1 之后分家, 不兼容)
    if (a_is_forge && b_is_neo) || (a_is_neo && b_is_forge) {
        return true;
    }
    // Forge ↔ Fabric / Quilt 互斥
    if a_is_forge && (b_is_fabric || b_is_quilt) {
        return true;
    }
    if (a_is_fabric || a_is_quilt) && b_is_forge {
        return true;
    }
    // NeoForge ↔ Fabric / Quilt 互斥
    if a_is_neo && (b_is_fabric || b_is_quilt) {
        return true;
    }
    if (a_is_fabric || a_is_quilt) && b_is_neo {
        return true;
    }
    false
}

/// 解析版本号中的数字部分 (容忍 "v1.2.3", "=1.2.3", "1.1.8-hotfix", "1.5.21.+" 等写法)
fn parse_version_parts(s: &str) -> Option<Vec<u64>> {
    let s = s.trim();
    if s.is_empty() || s.contains("${") {
        return None;
    }
    let s = s.trim_start_matches('v').trim_start_matches('=');
    // 只取开头的 数字/点 部分, 忽略 -hotfix、+ 等后缀
    let core: String = s
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let core = core.trim_matches('.');
    if core.is_empty() {
        return None;
    }
    let parts: Vec<u64> = core
        .split('.')
        .filter_map(|p| p.parse::<u64>().ok())
        .collect();
    if parts.is_empty() { None } else { Some(parts) }
}

fn compare_version_parts(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    let len = a.len().max(b.len());
    for i in 0..len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            std::cmp::Ordering::Equal => continue,
            other => return other,
        }
    }
    std::cmp::Ordering::Equal
}

/// 匹配 Maven 风格的单个版本区间, 如 "[1.2.3,2.0.0)"、"[,2.0]"、"[1.2.3]"
fn matches_version_range(installed: &str, range: &str) -> bool {
    let Some(iv) = parse_version_parts(installed) else {
        // 已安装版本无法解析 (如 ${file.jarVersion}) 时不阻塞用户
        return true;
    };
    let range = range.trim();
    if range.len() < 2 {
        return true;
    }
    let chars: Vec<char> = range.chars().collect();
    let lower_inclusive = chars[0] == '[';
    let upper_inclusive = chars[chars.len() - 1] == ']';
    let inner = &range[1..range.len() - 1];

    match inner.split_once(',') {
        None => {
            // 单版本形式 "[1.2.3]" / "(1.2.3)" 视作精确匹配
            match parse_version_parts(inner) {
                Some(v) => compare_version_parts(&iv, &v) == std::cmp::Ordering::Equal,
                None => true,
            }
        }
        Some((lower, upper)) => {
            let lower = lower.trim();
            let upper = upper.trim();
            if !lower.is_empty() {
                if let Some(lv) = parse_version_parts(lower) {
                    match compare_version_parts(&iv, &lv) {
                        std::cmp::Ordering::Less => return false,
                        std::cmp::Ordering::Equal if !lower_inclusive => return false,
                        _ => {}
                    }
                }
            }
            if !upper.is_empty() {
                if let Some(uv) = parse_version_parts(upper) {
                    match compare_version_parts(&iv, &uv) {
                        std::cmp::Ordering::Greater => return false,
                        std::cmp::Ordering::Equal if !upper_inclusive => return false,
                        _ => {}
                    }
                }
            }
            true
        }
    }
}

/// 从依赖声明中取出所有区间片段 (支持 "[1.1.8],[1.1.8-hotfix2]" 这类 OR 写法)
fn extract_ranges(spec: &str) -> Vec<&str> {
    let mut ranges = Vec::new();
    let mut start: Option<usize> = None;
    for (idx, ch) in spec.char_indices() {
        match ch {
            '[' | '(' => {
                if start.is_none() {
                    start = Some(idx);
                }
            }
            ']' | ')' => {
                if let Some(s) = start.take() {
                    ranges.push(&spec[s..=idx]);
                }
            }
            _ => {}
        }
    }
    ranges
}

/// MOD-02 修复: 版本匹配检查（支持 semver 比较与 Maven 版本区间）
fn version_matches(installed: &str, required: &str, mode: &str) -> bool {
    let required = required.trim();
    let mode = mode.trim();

    // 占位符版本 (如 ${file.jarVersion}) 无法判断, 不阻塞用户
    if required.contains("${") || installed.contains("${") {
        return true;
    }

    // 版本区间: 形如 [1.2.3,2.0.0) 或 [1.1.8],[1.1.8-hotfix2]
    let ranges = extract_ranges(required);
    if !ranges.is_empty() {
        return ranges
            .iter()
            .any(|range| matches_version_range(installed, range));
    }

    // 无版本要求 / 任意版本 → 只要已安装即满足
    if required.is_empty() || required == "*" || mode == "any" {
        return true;
    }

    let (Some(i), Some(r)) = (parse_version_parts(installed), parse_version_parts(required)) else {
        return installed.eq_ignore_ascii_case(required);
    };

    use std::cmp::Ordering;
    let cmp = compare_version_parts(&i, &r);
    match mode {
        "exact" => cmp == Ordering::Equal,
        "min" => cmp != Ordering::Less,
        "max" => cmp != Ordering::Greater,
        "compatible" => i.first() == r.first() && cmp != Ordering::Less,
        _ => cmp == Ordering::Equal,
    }
}

/// MOD-03 修复: 安全路径拼接：拒绝绝对路径、`..` 组件，并校验规范化后仍在 base 内。
fn safe_join(base: PathBuf, relative: &str) -> Result<PathBuf, DatabaseError> {
    let rel_path = Path::new(relative);
    // 拒绝绝对路径
    if rel_path.is_absolute() {
        return Err(DatabaseError::PathTraversal(format!(
            "ZIP 条目为绝对路径, 拒绝: {}", relative
        )));
    }
    // 拒绝 .. 组件
    for comp in rel_path.components() {
        if matches!(comp, std::path::Component::ParentDir) {
            return Err(DatabaseError::PathTraversal(format!(
                "ZIP 条目包含 .. 路径遍历, 拒绝: {}", relative
            )));
        }
    }
    let joined = base.join(rel_path);
    // 二次校验: 父目录规范化后必须以 base 为前缀
    if let Some(parent) = joined.parent() {
        // 父目录可能尚未创建, 先创建再 canonicalize
        std::fs::create_dir_all(parent)
            .map_err(|e| DatabaseError::IoError(format!("创建父目录失败: {}", e)))?;
        let parent_canonical = std::fs::canonicalize(parent)
            .map_err(|e| DatabaseError::IoError(format!("规范化父目录失败: {}", e)))?;
        if !parent_canonical.starts_with(&base) {
            return Err(DatabaseError::PathTraversal(format!(
                "ZIP 条目路径逃逸出导入目录, 拒绝: {}", relative
            )));
        }
    }
    Ok(joined)
}

// ==================== 数据模型 ====================

#[derive(Debug, Clone)]
pub struct DependencyInfo {
    pub mod_id: String,
    pub required_mod_id: String,
    pub required_version: Option<String>,
    pub version_match_mode: String,
    pub is_optional: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModConflict {
    pub id: i64,
    pub mod1_id: String,
    pub mod2_id: String,
    pub conflict_type: String,
    pub description: Option<String>,
    pub resolved: bool,
    pub detected_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModDependency {
    pub id: i64,
    pub mod_id: String,
    pub required_mod_id: String,
    pub required_version: Option<String>,
    pub version_match_mode: String,
    pub is_optional: bool,
    pub checked_at: String,
    pub installed_at: String,
    pub is_satisfied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModBatchOperationResult {
    pub success_count: usize,
    pub failed_count: usize,
    pub failed_items: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModVersionInfo {
    pub id: i64,
    pub mod_id: String,
    pub version: String,
    pub file_name: String,
    pub file_size: i64,
    pub install_date: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourcePack {
    pub id: i64,
    pub name: String,
    pub file_name: String,
    pub path: String,
    pub size: i64,
    pub description: Option<String>,
    pub author: Option<String>,
    pub enabled: bool,
    pub install_path: Option<String>,
    pub version: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldInfo {
    pub id: i64,
    pub name: String,
    pub file_name: String,
    pub path: String,
    pub size: i64,
    pub last_played: Option<String>,
    pub play_count: i64,
    pub is_favorite: bool,
    pub tags: Option<String>,
    pub description: Option<String>,
    pub is_active: bool,
    pub last_imported_at: Option<String>,
    pub backup_path: Option<String>,
    pub backup_size: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModPreset {
    pub id: i64,
    pub name: String,
    pub instance_id: String,
    pub mod_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mod_loader: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

// ==================== 模组管理器 ====================

// Bug-041 修复: ModManager 不再拥有 Connection，而是借用共享 DatabaseManager 的连接，
// 避免每次操作都 Connection::open 打开新连接（新连接不会继承 WAL/foreign_keys/busy_timeout
// 等 PRAGMA 设置，且带来额外开销与潜在的锁竞争）。
pub struct ModManager<'a> {
    conn: &'a Connection,
}

impl<'a> ModManager<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        ModManager { conn }
    }

    pub fn get_mods_dir(instance_id: &str) -> PathBuf {
        // 全局模组必须放在游戏实际读取的 <gameDir>/mods;
        // 隔离版本使用自己的实例目录 (游戏以该目录作为 gameDir).
        if instance_id == "global" {
            crate::utils::configured_game_dir().join("mods")
        } else {
            crate::utils::ensure_instance_data_dir(instance_id).join("mods")
        }
    }

    /// ==================== 模组 CRUD 操作 ====================
    
    /// 批量保存模组（部分成功语义）
    /// MOD-04 修复: 移除事务包裹, 循环内捕获单个错误并累计到 failed_items, 允许部分成功
    pub fn batch_save_mods(
        &self,
        mods: Vec<serde_json::Value>,
    ) -> Result<ModBatchOperationResult, DatabaseError> {
        let mut result = ModBatchOperationResult {
            success_count: 0,
            failed_count: 0,
            failed_items: Vec::new(),
        };

        // MOD-04 修复: 移除事务包裹：允许部分成功
        // 单条 save_mod_with_conn 内部已用 &Connection, 单条操作原子
        for mod_data in mods {
            let mod_id = mod_data["mod_id"].as_str().unwrap_or("").to_string();
            match Self::save_mod_with_conn(&self.conn, &mod_id, &mod_data) {
                Ok(()) => result.success_count += 1,
                Err(e) => {
                    warn!("批量保存: mod_id={} 失败: {}", mod_id, e);
                    result.failed_count += 1;
                    result.failed_items.push((mod_id, e.to_string()));
                }
            }
        }

        info!("批量保存模组完成: 成功 {}, 失败 {}", result.success_count, result.failed_count);
        Ok(result)
    }

    /// 保存模组（带冲突检测）
    pub fn save_mod(&self, mod_id: &str, mod_data: &serde_json::Value) -> Result<(), DatabaseError> {
        Self::save_mod_with_conn(&self.conn, mod_id, mod_data)
    }

    fn save_mod_with_conn(conn: &Connection, mod_id: &str, mod_data: &serde_json::Value) -> Result<(), DatabaseError> {
        let instance_id = mod_data["instance_id"].as_str().unwrap_or("global");

        // 检查模组是否已存在 (Bug修复: 必须同时匹配 mod_id 和 instance_id, 否则不同实例间同 mod_id 会互相覆盖)
        let exists = conn
            .query_row(
                "SELECT id FROM mods WHERE mod_id = ?1 AND instance_id = ?2",
                rusqlite::params![mod_id, instance_id],
                |row| row.get::<_, i64>(0),
            )
            .ok()
            .is_some();

        let now = chrono::Utc::now().to_rfc3339();
        let internal_mod_id = mod_data["internal_mod_id"].as_str().unwrap_or("");

        if exists {
            // 更新现有模组
            conn.execute(
                "UPDATE mods
                SET file_name = ?1, display_name = ?2, version = ?3, authors = ?4,
                    description = ?5, file_size = ?6, enabled = ?7, mod_loader = ?8,
                    platform = ?9, project_id = ?10, version_id = ?11, internal_mod_id = ?12,
                    source_path = ?13, logo_url = ?14, updated_at = ?15
                WHERE mod_id = ?16 AND instance_id = ?17",
                rusqlite::params![
                    mod_data["file_name"].as_str().unwrap_or(""),
                    mod_data["display_name"].as_str(),
                    mod_data["version"].as_str(),
                    mod_data["authors"].as_str(),
                    mod_data["description"].as_str(),
                    mod_data["file_size"].as_i64().unwrap_or(0),
                    mod_data["enabled"].as_bool().unwrap_or(true),
                    mod_data["mod_loader"].as_str(),
                    mod_data["platform"].as_str(),
                    mod_data["project_id"].as_str(),
                    mod_data["version_id"].as_str(),
                    internal_mod_id,
                    mod_data["source_path"].as_str(),
                    mod_data["logo_url"].as_str(),
                    now,
                    mod_id,
                    instance_id,
                ],
            ).map_err(|e| DatabaseError::QueryFailed(e))?;
        } else {
            // 插入新模组
            conn.execute(
                "INSERT INTO mods
                (instance_id, mod_id, internal_mod_id, file_name, display_name, version, authors,
                    description, file_size, enabled, mod_loader, platform, project_id, version_id,
                    source_path, logo_url, installed_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                rusqlite::params![
                    instance_id,
                    mod_id,
                    internal_mod_id,
                    mod_data["file_name"].as_str().unwrap_or(""),
                    mod_data["display_name"].as_str(),
                    mod_data["version"].as_str(),
                    mod_data["authors"].as_str(),
                    mod_data["description"].as_str(),
                    mod_data["file_size"].as_i64().unwrap_or(0),
                    mod_data["enabled"].as_bool().unwrap_or(true),
                    mod_data["mod_loader"].as_str(),
                    mod_data["platform"].as_str(),
                    mod_data["project_id"].as_str(),
                    mod_data["version_id"].as_str(),
                    mod_data["source_path"].as_str(),
                    mod_data["logo_url"].as_str(),
                    now,
                    now,
                ],
            ).map_err(|e| DatabaseError::QueryFailed(e))?;
        }

        // 检测并记录冲突
        Self::check_and_record_conflicts_with_conn(conn, mod_id, mod_data)?;

        Ok(())
    }

    /// 获取所有模组
    pub fn get_all_mods(&self) -> Result<Vec<serde_json::Value>, DatabaseError> {
        let mut stmt = self.conn
            .prepare("SELECT id, instance_id, mod_id, internal_mod_id, file_name, display_name, version,
                     authors, description, file_size, enabled, mod_loader, platform, project_id,
                     version_id, source_path, logo_url, installed_at, updated_at
                     FROM mods ORDER BY installed_at DESC")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mods_iter = stmt
            .query_map([], |row| {
                Ok(serde_json::json!({
                    "id": row.get::<_, i64>(0)?,
                    "instance_id": row.get::<_, String>(1)?,
                    "mod_id": row.get::<_, String>(2)?,
                    "internal_mod_id": row.get::<_, Option<String>>(3)?,
                    "file_name": row.get::<_, String>(4)?,
                    "display_name": row.get::<_, Option<String>>(5)?,
                    "version": row.get::<_, Option<String>>(6)?,
                    "authors": row.get::<_, Option<String>>(7)?,
                    "description": row.get::<_, Option<String>>(8)?,
                    "file_size": row.get::<_, i64>(9)?,
                    "enabled": row.get::<_, bool>(10)?,
                    "mod_loader": row.get::<_, Option<String>>(11)?,
                    "platform": row.get::<_, Option<String>>(12)?,
                    "project_id": row.get::<_, Option<String>>(13)?,
                    "version_id": row.get::<_, Option<String>>(14)?,
                    "source_path": row.get::<_, Option<String>>(15)?,
                    "logo_url": row.get::<_, Option<String>>(16)?,
                    "installed_at": row.get::<_, String>(17)?,
                    "updated_at": row.get::<_, String>(18)?,
                }))
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut mods = Vec::new();
        for mod_item in mods_iter {
            mods.push(mod_item.map_err(|e| DatabaseError::QueryFailed(e))?);
        }

        Ok(mods)
    }

    /// 批量启用/禁用模组
    /// MOD-04 修复: 移除事务包裹, 循环内 match 累计失败, 允许部分成功
    /// P0-2: 同步修改文件后缀 (.jar ↔ .jar.disabled)
    pub fn batch_toggle_mods(
        &self,
        mod_ids: &[String],
        enabled: bool,
        instance_id: Option<&str>,
    ) -> Result<ModBatchOperationResult, DatabaseError> {
        let mut result = ModBatchOperationResult {
            success_count: 0,
            failed_count: 0,
            failed_items: Vec::new(),
        };
        let now = chrono::Utc::now().to_rfc3339();
        let instance_filter = instance_id.filter(|id| !id.trim().is_empty());
        for mod_id in mod_ids {
            // 同一 mod_id 可能存在于多个实例, 必须按实例过滤, 否则会改到其他版本的文件
            let file_info = match instance_filter {
                Some(instance) => self.conn.query_row(
                    "SELECT instance_id, file_name FROM mods WHERE mod_id = ?1 AND instance_id = ?2",
                    rusqlite::params![mod_id, instance],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                ).ok(),
                None => self.conn.query_row(
                    "SELECT instance_id, file_name FROM mods WHERE mod_id = ?1",
                    [mod_id],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                ).ok(),
            };

            if let Some((instance_id, file_name)) = file_info {
                let mods_dir = Self::get_mods_dir(&instance_id);
                let current_path = mods_dir.join(&file_name);
                
                let new_file_name = if enabled {
                    file_name.replace(".jar.disabled", ".jar")
                } else {
                    if file_name.ends_with(".jar") {
                        file_name.replace(".jar", ".jar.disabled")
                    } else {
                        file_name.clone()
                    }
                };

                if file_name != new_file_name {
                    let new_path = mods_dir.join(&new_file_name);
                    if current_path.exists() {
                        if let Err(e) = std::fs::rename(&current_path, &new_path) {
                            warn!("重命名模组文件失败: {:?} -> {:?}: {}", current_path, new_path, e);
                            result.failed_count += 1;
                            result.failed_items.push((mod_id.clone(), format!("文件重命名失败: {}", e)));
                            continue;
                        }
                    }
                }

                let updated = match instance_filter {
                    Some(instance) => self.conn.execute(
                        "UPDATE mods SET enabled = ?1, file_name = ?2, updated_at = ?3 WHERE mod_id = ?4 AND instance_id = ?5",
                        rusqlite::params![enabled, new_file_name, now, mod_id, instance],
                    ),
                    None => self.conn.execute(
                        "UPDATE mods SET enabled = ?1, file_name = ?2, updated_at = ?3 WHERE mod_id = ?4",
                        rusqlite::params![enabled, new_file_name, now, mod_id],
                    ),
                };
                match updated {
                    Ok(_) => result.success_count += 1,
                    Err(e) => {
                        result.failed_count += 1;
                        result.failed_items.push((mod_id.clone(), e.to_string()));
                    }
                }
            } else {
                result.failed_count += 1;
                result.failed_items.push((mod_id.clone(), "未找到该实例下的模组".to_string()));
            }
        }
        info!("批量切换模组状态: 成功 {}, 失败 {}", result.success_count, result.failed_count);
        Ok(result)
    }

    /// 批量删除模组
    /// MOD-04 修复: 部分成功语义, 每个模组独立事务, 单个失败不影响其他
    /// MOD-11 修复: 级联删除关联数据 (mod_conflicts, mod_dependencies, mod_versions)
    /// MOD-16 修复: 使用 checked_transaction 进行嵌套检测
    /// P0-2: 同时删除模组文件
    pub fn batch_delete_mods(
        &self,
        mod_ids: &[String],
        instance_id: Option<&str>,
    ) -> Result<ModBatchOperationResult, DatabaseError> {
        let mut result = ModBatchOperationResult {
            success_count: 0,
            failed_count: 0,
            failed_items: Vec::new(),
        };
        let instance_filter = instance_id.filter(|id| !id.trim().is_empty());

        for mod_id in mod_ids {
            // 同一 mod_id 可能存在于多个实例, 必须按实例定位记录, 避免误删其他版本
            let file_info = match instance_filter {
                Some(instance) => self.conn.query_row(
                    "SELECT instance_id, file_name FROM mods WHERE mod_id = ?1 AND instance_id = ?2",
                    rusqlite::params![mod_id, instance],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                ).ok(),
                None => self.conn.query_row(
                    "SELECT instance_id, file_name FROM mods WHERE mod_id = ?1",
                    [mod_id],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                ).ok(),
            };

            // 每个模组的级联删除用独立事务, 单个失败不影响其他
            let tx = checked_transaction(&self.conn)?;
            let _guard = TxDepthGuard::enter();
            let cascade_result = (|| {
                // 级联删除关联数据
                tx.execute(
                    "DELETE FROM mod_conflicts WHERE mod1_id = ?1 OR mod2_id = ?1",
                    [mod_id],
                )?;
                tx.execute(
                    "DELETE FROM mod_dependencies WHERE mod_id = ?1 OR required_mod_id = ?1",
                    [mod_id],
                )?;
                tx.execute(
                    "DELETE FROM mod_versions WHERE mod_id = ?1",
                    [mod_id],
                )?;
                // 最后删除主记录
                match instance_filter {
                    Some(instance) => tx.execute(
                        "DELETE FROM mods WHERE mod_id = ?1 AND instance_id = ?2",
                        rusqlite::params![mod_id, instance],
                    )?,
                    None => tx.execute("DELETE FROM mods WHERE mod_id = ?1", [mod_id])?,
                };
                Ok::<(), rusqlite::Error>(())
            })();
            match cascade_result {
                Ok(()) => {
                    tx.commit().map_err(|e| DatabaseError::QueryFailed(e))?;
                    
                    // 删除文件
                    if let Some((instance_id, file_name)) = file_info {
                        let mods_dir = Self::get_mods_dir(&instance_id);
                        let file_path = mods_dir.join(&file_name);
                        if file_path.exists() {
                            if let Err(e) = std::fs::remove_file(&file_path) {
                                warn!("删除模组文件失败: {:?}: {}", file_path, e);
                            }
                        }
                    }
                    
                    result.success_count += 1;
                }
                Err(e) => {
                    // 回滚此模组的事务, 继续处理下一个
                    let _ = tx.rollback();
                    result.failed_count += 1;
                    result.failed_items.push((mod_id.clone(), e.to_string()));
                }
            }
        }

        info!("批量删除模组完成: 成功 {}, 失败 {}", result.success_count, result.failed_count);
        Ok(result)
    }

    /// 按版本筛选模组
    pub fn filter_mods_by_version(&self, version: &str) -> Result<Vec<serde_json::Value>, DatabaseError> {
        let mut stmt = self.conn
            .prepare("SELECT id, instance_id, mod_id, internal_mod_id, file_name, display_name, version, 
                     authors, description, file_size, enabled, mod_loader, platform, project_id, 
                     version_id, installed_at, updated_at 
                     FROM mods WHERE version = ?1")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mods_iter = stmt
            .query_map([version], |row| {
                Ok(serde_json::json!({
                    "id": row.get::<_, i64>(0)?,
                    "instance_id": row.get::<_, String>(1)?,
                    "mod_id": row.get::<_, String>(2)?,
                    "internal_mod_id": row.get::<_, Option<String>>(3)?,
                    "file_name": row.get::<_, String>(4)?,
                    "display_name": row.get::<_, Option<String>>(5)?,
                    "version": row.get::<_, Option<String>>(6)?,
                    "authors": row.get::<_, Option<String>>(7)?,
                    "description": row.get::<_, Option<String>>(8)?,
                    "file_size": row.get::<_, i64>(9)?,
                    "enabled": row.get::<_, bool>(10)?,
                    "mod_loader": row.get::<_, Option<String>>(11)?,
                    "platform": row.get::<_, Option<String>>(12)?,
                    "project_id": row.get::<_, Option<String>>(13)?,
                    "version_id": row.get::<_, Option<String>>(14)?,
                    "installed_at": row.get::<_, String>(15)?,
                    "updated_at": row.get::<_, String>(16)?,
                }))
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut mods = Vec::new();
        for mod_item in mods_iter {
            mods.push(mod_item.map_err(|e| DatabaseError::QueryFailed(e))?);
        }

        Ok(mods)
    }

    /// ==================== 冲突检测 ====================

    /// 检测并记录模组冲突
    fn check_and_record_conflicts(&self, mod_id: &str, mod_data: &serde_json::Value) -> Result<(), DatabaseError> {
        Self::check_and_record_conflicts_with_conn(&self.conn, mod_id, mod_data)
    }

    fn check_and_record_conflicts_with_conn(conn: &Connection, mod_id: &str, mod_data: &serde_json::Value) -> Result<(), DatabaseError> {
        let current_version = mod_data["version"].as_str().unwrap_or("");
        let current_name = mod_data["display_name"]
            .as_str()
            .or(mod_data["file_name"].as_str())
            .unwrap_or("");
        let current_loader = mod_data["mod_loader"].as_str().unwrap_or("");

        // P2-21: 加载器冲突检测 - 同一实例安装互斥加载器 (Forge vs Fabric 等) 的模组
        // 互斥组: Forge/NeoForge 互斥; Fabric/Quilt 可兼容; Forge 与 Fabric/Quilt 互斥
        if !current_loader.is_empty() && current_loader != "Unknown" {
            let instance_id = mod_data["instance_id"].as_str().unwrap_or("global");
            let mut loader_stmt = conn.prepare(
                "SELECT mod_id, display_name, mod_loader FROM mods
                 WHERE instance_id = ?1 AND mod_id != ?2 AND mod_loader IS NOT NULL AND mod_loader != '' AND mod_loader != 'Unknown'"
            ).map_err(|e| DatabaseError::QueryFailed(e))?;
            let loader_rows = loader_stmt
                .query_map(rusqlite::params![instance_id, mod_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    ))
                })
                .map_err(|e| DatabaseError::QueryFailed(e))?;
            for row in loader_rows {
                let (other_id, other_name, other_loader) = row.map_err(|e| DatabaseError::QueryFailed(e))?;
                if loaders_conflict(&current_loader, &other_loader) {
                    let description = format!(
                        "加载器冲突: {} ({}) 与 {} ({}) 使用互斥加载器",
                        current_name, current_loader, other_name, other_loader
                    );
                    let (m1, m2) = if mod_id <= other_id.as_str() {
                        (mod_id.to_string(), other_id.clone())
                    } else {
                        (other_id.clone(), mod_id.to_string())
                    };
                    match conn.execute(
                        "INSERT OR IGNORE INTO mod_conflicts (mod1_id, mod2_id, conflict_type, description, detected_at)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        rusqlite::params![m1, m2, "加载器冲突", description, chrono::Utc::now().to_rfc3339()],
                    ) {
                        Ok(_) => {},
                        Err(e) => {
                            if !is_constraint_violation(&e) {
                                return Err(DatabaseError::QueryFailed(e));
                            }
                        }
                    }
                }
            }
        }

        // MOD-01 修复1: 检查 mods 表中现有记录的版本是否与新版本不同
        // (此时旧记录即将被覆盖, 记录版本替换冲突)
        if !current_version.is_empty() {
            let existing: Option<Option<String>> = conn.query_row(
                "SELECT version FROM mods WHERE mod_id = ?1",
                [mod_id],
                |row| row.get::<_, Option<String>>(0),
            ).ok();
            if let Some(Some(old_ver)) = existing {
                if old_ver != current_version {
                    let description = format!(
                        "版本替换: {} 旧版本 {} 将被新版本 {} 覆盖",
                        current_name, old_ver, current_version
                    );
                    // mod1_id 与 mod2_id 均为 mod_id (自冲突, 表示同 mod_id 的版本替换)
                    // MOD-10 修复: 用 match 区分约束冲突与其他错误, 不再 .ok() 静默丢弃
                    match conn.execute(
                        "INSERT OR IGNORE INTO mod_conflicts (mod1_id, mod2_id, conflict_type, description, detected_at)
                         VALUES (?1, ?1, ?2, ?3, ?4)",
                        rusqlite::params![mod_id, "版本替换", description, chrono::Utc::now().to_rfc3339()],
                    ) {
                        Ok(_) => {},
                        Err(e) => {
                            if !is_constraint_violation(&e) {
                                return Err(DatabaseError::QueryFailed(e));
                            }
                            // 约束冲突: 已存在相同记录, 视为成功跳过
                        }
                    }
                }
            }
        }

        // MOD-01 修复2: 查询 mod_versions 表中该 mod 的其他已安装版本
        let mut stmt = conn.prepare(
            "SELECT version, file_name FROM mod_versions WHERE mod_id = ?1 AND version != ?2"
        ).map_err(|e| DatabaseError::QueryFailed(e))?;
        let other_versions = stmt.query_map([mod_id, current_version], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }).map_err(|e| DatabaseError::QueryFailed(e))?;
        for v in other_versions {
            let (ver, fname) = v.map_err(|e| DatabaseError::QueryFailed(e))?;
            let description = format!(
                "版本冲突: {} 当前={} 已安装版本={} (file={})",
                current_name, current_version, ver, fname
            );
            // MOD-10 修复: 用 match 区分约束冲突与其他错误
            match conn.execute(
                "INSERT OR IGNORE INTO mod_conflicts (mod1_id, mod2_id, conflict_type, description, detected_at)
                 VALUES (?1, ?1, ?2, ?3, ?4)",
                rusqlite::params![mod_id, "版本冲突", description, chrono::Utc::now().to_rfc3339()],
            ) {
                Ok(_) => {},
                Err(e) => {
                    if !is_constraint_violation(&e) {
                        return Err(DatabaseError::QueryFailed(e));
                    }
                }
            }
        }

        // Bug-044 修复: 检测重复文件名冲突（不同 mod_id 但 file_name 相同），
        // 两个不同的模组声明同一个文件名会导致文件相互覆盖。
        let current_file_name = mod_data["file_name"].as_str().unwrap_or("");
        if !current_file_name.is_empty() {
            let mut dup_stmt = conn
                .prepare(
                    "SELECT mod_id, display_name FROM mods
                     WHERE file_name = ?1 AND mod_id != ?2",
                )
                .map_err(|e| DatabaseError::QueryFailed(e))?;

            let dup_conflicts = dup_stmt
                .query_map(rusqlite::params![current_file_name, mod_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    ))
                })
                .map_err(|e| DatabaseError::QueryFailed(e))?;

            for dup_result in dup_conflicts {
                let (dup_mod_id, dup_name) = dup_result
                    .map_err(|e| DatabaseError::QueryFailed(e))?;
                warn!("检测到文件名冲突: mod_id={} 与 mod_id={} 共享文件名 '{}'",
                    mod_id, dup_mod_id, current_file_name);
                // MOD-10 修复: 用 match 区分约束冲突与其他错误, 不再 .ok() 静默丢弃
                match conn.execute(
                    "INSERT OR IGNORE INTO mod_conflicts (mod1_id, mod2_id, conflict_type, description, detected_at)
                    VALUES (?1, ?2, ?3, ?4, ?5)",
                    rusqlite::params![
                        mod_id,
                        &dup_mod_id,
                        "文件名冲突",
                        format!("不同模组共享同一文件名 '{}': {} vs {}", current_file_name, current_name, dup_name),
                        chrono::Utc::now().to_rfc3339(),
                    ],
                ) {
                    Ok(_) => {},
                    Err(e) => {
                        if !is_constraint_violation(&e) {
                            return Err(DatabaseError::QueryFailed(e));
                        }
                    }
                }
                // 记录相互冲突
                match conn.execute(
                    "INSERT OR IGNORE INTO mod_conflicts (mod1_id, mod2_id, conflict_type, description, detected_at)
                    VALUES (?1, ?2, ?3, ?4, ?5)",
                    rusqlite::params![
                        &dup_mod_id,
                        mod_id,
                        "文件名冲突",
                        format!("不同模组共享同一文件名 '{}': {} vs {}", current_file_name, dup_name, current_name),
                        chrono::Utc::now().to_rfc3339(),
                    ],
                ) {
                    Ok(_) => {},
                    Err(e) => {
                        if !is_constraint_violation(&e) {
                            return Err(DatabaseError::QueryFailed(e));
                        }
                    }
                }
            }
        }

        Self::cleanup_invalid_conflicts(conn)?;

        Ok(())
    }

    fn cleanup_invalid_conflicts(conn: &Connection) -> Result<(), DatabaseError> {
        conn.execute(
            "DELETE FROM mod_conflicts 
             WHERE resolved = TRUE 
                OR mod1_id NOT IN (SELECT mod_id FROM mods) 
                OR mod2_id NOT IN (SELECT mod_id FROM mods)",
            [],
        ).map_err(|e| DatabaseError::QueryFailed(e))?;

        Ok(())
    }

    /// 获取所有冲突记录
    pub fn get_conflicts(&self) -> Result<Vec<ModConflict>, DatabaseError> {
        let mut stmt = self.conn
            .prepare(
                "SELECT id, mod1_id, mod2_id, conflict_type, description, detected_at, resolved 
                 FROM mod_conflicts ORDER BY detected_at DESC",
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let conflicts_iter = stmt
            .query_map([], |row| {
                Ok(ModConflict {
                    id: row.get::<_, i64>(0)?,
                    mod1_id: row.get::<_, String>(1)?,
                    mod2_id: row.get::<_, String>(2)?,
                    conflict_type: row.get::<_, String>(3)?,
                    description: row.get::<_, Option<String>>(4)?,
                    resolved: row.get::<_, bool>(5)?,
                    detected_at: row.get::<_, String>(6)?,
                })
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut conflicts = Vec::new();
        for conflict in conflicts_iter {
            conflicts.push(conflict.map_err(|e| DatabaseError::QueryFailed(e))?)
        }

        Ok(conflicts)
    }

    /// 解决冲突（标记为已解决）
    pub fn resolve_conflict(&self, conflict_id: i64) -> Result<(), DatabaseError> {
        self.conn
            .execute("UPDATE mod_conflicts SET resolved = 1 WHERE id = ?1", [conflict_id])
            .map_err(|e| DatabaseError::QueryFailed(e))
            .map(|_| ())
    }

    /// 清理已解决的冲突记录
    pub fn cleanup_resolved_conflicts(&self) -> Result<usize, DatabaseError> {
        let deleted = self.conn
            .execute("DELETE FROM mod_conflicts WHERE resolved = 1", [])
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        info!("清理已解决的冲突记录: {}", deleted);
        Ok(deleted as usize)
    }

    /// ==================== 依赖校验 ====================

    /// 添加模组依赖
    pub fn add_dependency(&self, mod_id: &str, required_mod_id: &str) -> Result<(), DatabaseError> {
        let now = chrono::Utc::now().to_rfc3339();
        self.conn
            .execute(
                "INSERT INTO mod_dependencies (mod_id, required_mod_id, checked_at, installed_at)
                VALUES (?1, ?2, ?3, ?3)",
                rusqlite::params![mod_id, required_mod_id, now],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }

    pub fn batch_add_dependencies(&self, dependencies: Vec<DependencyInfo>) -> Result<usize, DatabaseError> {
        let mut count = 0;
        let now = chrono::Utc::now().to_rfc3339();

        for dep in dependencies {
            match self.conn.execute(
                "INSERT OR REPLACE INTO mod_dependencies (mod_id, required_mod_id, required_version, version_match_mode, is_optional, checked_at, installed_at, created_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?6)",
                rusqlite::params![dep.mod_id, dep.required_mod_id, dep.required_version, dep.version_match_mode, dep.is_optional, now],
            ) {
                Ok(_) => count += 1,
                Err(e) => {
                    if !is_constraint_violation(&e) {
                        error!("batch_add_dependencies: 严重错误 mod_id={} req={}: {}",
                            dep.mod_id, dep.required_mod_id, e);
                        return Err(DatabaseError::QueryFailed(e));
                    }
                    debug!("batch_add_dependencies: 跳过已存在依赖 mod_id={} req={}",
                        dep.mod_id, dep.required_mod_id);
                }
            }
        }

        Ok(count)
    }

    /// 校验所有依赖
    /// MOD-02 修复: 实现版本匹配校验 (exact/min/max/compatible), 不再只检查存在性
    /// MOD-05 修复: 使用 LEFT JOIN 一次性获取依赖与已安装版本, 消除 N+1 查询
    /// 问题16修复: 优先匹配 internal_mod_id, 兼容原始 mod_id 格式
    pub fn validate_all_dependencies(&self) -> Result<Vec<ModDependency>, DatabaseError> {
        let mut stmt = self.conn.prepare(
            "SELECT d.id, d.mod_id, d.required_mod_id, d.required_version, d.version_match_mode,
                    d.is_optional, d.checked_at, d.installed_at,
                    m.version AS installed_version
             FROM mod_dependencies d
             LEFT JOIN mods m ON (m.internal_mod_id = d.required_mod_id OR m.mod_id = d.required_mod_id)
             ORDER BY d.mod_id, d.required_mod_id"
        ).map_err(|e| DatabaseError::QueryFailed(e))?;

        let deps_iter = stmt.query_map([], |row| {
            let required_version = row.get::<_, Option<String>>(3)?;
            let version_match_mode = row.get::<_, String>(4)?;
            let installed_version: Option<String> = row.get::<_, Option<String>>(8)?;

            // 存在性 + 版本校验
            let is_satisfied = match (&installed_version, &required_version) {
                (None, _) => false,                       // 依赖未安装
                (Some(_), None) => true,                 // 已安装, 无版本要求
                (Some(installed), Some(required)) => {
                    version_matches(installed, required, &version_match_mode)
                }
            };

            Ok(ModDependency {
                id: row.get::<_, i64>(0)?,
                mod_id: row.get::<_, String>(1)?,
                required_mod_id: row.get::<_, String>(2)?,
                required_version,
                version_match_mode,
                is_optional: row.get::<_, bool>(5)?,
                checked_at: row.get::<_, String>(6)?,
                installed_at: row.get::<_, String>(7)?,
                is_satisfied,
            })
        }).map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut dependencies = Vec::new();
        for dep in deps_iter {
            dependencies.push(dep.map_err(|e| DatabaseError::QueryFailed(e))?)
        }

        Ok(dependencies)
    }

    /// 获取未满足的依赖
    /// 按 required_mod_id 去重: 同一条缺失依赖常被多个模组同时引用, 不去重会出现
    /// "22 个模组却列出上百条依赖"的情况.
    pub fn get_unsatisfied_dependencies(&self) -> Result<Vec<ModDependency>, DatabaseError> {
        let deps = self.validate_all_dependencies()?;
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        Ok(deps
            .into_iter()
            .filter(|dep| {
                !dep.is_optional
                    && !dep.is_satisfied
                    && seen.insert(dep.required_mod_id.clone())
            })
            .collect())
    }

    /// 获取指定实例未满足的依赖
    ///
    /// 只统计该实例下模组声明的依赖, 并且只按该实例已安装的模组判断是否已满足,
    /// 最后按 required_mod_id 去重, 避免多个模组引用同一依赖时重复列出.
    pub fn get_unsatisfied_dependencies_for_instance(
        &self,
        instance_id: &str,
    ) -> Result<Vec<ModDependency>, DatabaseError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT d.id, d.mod_id, d.required_mod_id, d.required_version, d.version_match_mode,
                        d.is_optional, d.checked_at, d.installed_at,
                        (SELECT m2.version FROM mods m2
                          WHERE m2.instance_id = ?1
                            AND (m2.internal_mod_id = d.required_mod_id OR m2.mod_id = d.required_mod_id)
                          LIMIT 1) AS installed_version
                 FROM mod_dependencies d
                 WHERE d.is_optional = 0
                   AND EXISTS (
                       SELECT 1 FROM mods owner
                       WHERE owner.instance_id = ?1
                         AND (owner.mod_id = d.mod_id OR owner.internal_mod_id = d.mod_id)
                   )
                 GROUP BY d.required_mod_id
                 ORDER BY d.required_mod_id",
            )
            .map_err(DatabaseError::QueryFailed)?;

        let deps_iter = stmt
            .query_map([instance_id], |row| {
                let required_version = row.get::<_, Option<String>>(3)?;
                let version_match_mode = row.get::<_, String>(4)?;
                let installed_version: Option<String> = row.get::<_, Option<String>>(8)?;

                let is_satisfied = match (&installed_version, &required_version) {
                    (None, _) => false,
                    (Some(_), None) => true,
                    (Some(installed), Some(required)) => {
                        version_matches(installed, required, &version_match_mode)
                    }
                };

                Ok(ModDependency {
                    id: row.get::<_, i64>(0)?,
                    mod_id: row.get::<_, String>(1)?,
                    required_mod_id: row.get::<_, String>(2)?,
                    required_version,
                    version_match_mode,
                    is_optional: row.get::<_, bool>(5)?,
                    checked_at: row.get::<_, String>(6)?,
                    installed_at: row.get::<_, String>(7)?,
                    is_satisfied,
                })
            })
            .map_err(DatabaseError::QueryFailed)?;

        let mut deps = Vec::new();
        for dep in deps_iter {
            let dep = dep.map_err(DatabaseError::QueryFailed)?;
            if !dep.is_satisfied {
                deps.push(dep);
            }
        }

        Ok(deps)
    }

    /// ==================== 模组版本管理 ====================

    /// 保存模组版本信息
    pub fn save_mod_version(&self, mod_id: &str, version: &str, file_name: &str, file_size: i64) -> Result<(), DatabaseError> {
        let now = chrono::Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO mod_versions (mod_id, version, file_name, file_size, install_date, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(mod_id, version) DO UPDATE SET
                file_name = excluded.file_name,
                file_size = excluded.file_size,
                updated_at = excluded.updated_at",
            rusqlite::params![mod_id, version, file_name, file_size, now, now],
        ).map_err(|e| DatabaseError::QueryFailed(e))
        .map(|_| ())
    }

    /// 获取模组所有版本
    pub fn get_mod_versions(&self, mod_id: &str) -> Result<Vec<ModVersionInfo>, DatabaseError> {
        let mut stmt = self.conn
            .prepare(
                "SELECT id, mod_id, version, file_name, file_size, install_date, updated_at
                 FROM mod_versions WHERE mod_id = ?1 ORDER BY install_date DESC",
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let versions_iter = stmt
            .query_map([mod_id], |row| {
                Ok(ModVersionInfo {
                    id: row.get::<_, i64>(0)?,
                    mod_id: row.get::<_, String>(1)?,
                    version: row.get::<_, String>(2)?,
                    file_name: row.get::<_, String>(3)?,
                    file_size: row.get::<_, i64>(4)?,
                    install_date: row.get::<_, String>(5)?,
                    updated_at: row.get::<_, String>(6)?,
                })
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut versions = Vec::new();
        for version in versions_iter {
            versions.push(version.map_err(|e| DatabaseError::QueryFailed(e))?)
        }

        Ok(versions)
    }

    /// 获取所有模组的版本信息
    pub fn get_all_mod_versions(&self) -> Result<Vec<ModVersionInfo>, DatabaseError> {
        let mut stmt = self.conn
            .prepare(
                "SELECT id, mod_id, version, file_name, file_size, install_date, updated_at
                 FROM mod_versions ORDER BY mod_id, install_date DESC",
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let versions_iter = stmt.query_map([], |row| {
            Ok(ModVersionInfo {
                id: row.get::<_, i64>(0)?,
                mod_id: row.get::<_, String>(1)?,
                version: row.get::<_, String>(2)?,
                file_name: row.get::<_, String>(3)?,
                file_size: row.get::<_, i64>(4)?,
                install_date: row.get::<_, String>(5)?,
                updated_at: row.get::<_, String>(6)?,
            })
        })
        .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut versions = Vec::new();
        for version in versions_iter {
            versions.push(version.map_err(|e| DatabaseError::QueryFailed(e))?)
        }

        Ok(versions)
    }

    /// ==================== 资源包管理 ====================

    /// 保存资源包
    /// MOD-12 修复: 返回带正确 id 的对象, INSERT 用 last_insert_rowid, UPDATE 用原 id
    /// 问题19修复: 同时检查 file_name 和 install_path 判断重复, 避免不同作者同名资源包误判
    pub fn save_resourcepack(&self, resourcepack: &ResourcePack) -> Result<ResourcePack, DatabaseError> {
        let exists = if let Some(ref install_path) = resourcepack.install_path {
            self.conn
                .query_row("SELECT id FROM resourcepacks WHERE install_path = ?1", [install_path], |row| row.get::<_, i64>(0))
                .ok()
        } else {
            self.conn
                .query_row("SELECT id FROM resourcepacks WHERE file_name = ?1", [&resourcepack.file_name], |row| row.get::<_, i64>(0))
                .ok()
        };

        let now = chrono::Utc::now().to_rfc3339();

        let new_id = match exists {
            Some(id) => {
                self.conn.execute(
                    "UPDATE resourcepacks
                    SET name = ?1, description = ?2, author = ?3, size = ?4,
                        enabled = ?5, install_path = ?6, version = ?7, updated_at = ?8
                    WHERE file_name = ?9",
                    rusqlite::params![
                        &resourcepack.name,
                        &resourcepack.description,
                        &resourcepack.author,
                        resourcepack.size,
                        resourcepack.enabled,
                        &resourcepack.install_path,
                        &resourcepack.version,
                        now,
                        &resourcepack.file_name,
                    ],
                ).map_err(|e| DatabaseError::QueryFailed(e))?;
                id  // UPDATE 时返回原 id
            }
            None => {
                self.conn.execute(
                    "INSERT INTO resourcepacks
                    (name, file_name, path, size, description, author, enabled, install_path, version, created_at, updated_at)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    rusqlite::params![
                        &resourcepack.name,
                        &resourcepack.file_name,
                        &resourcepack.path,
                        resourcepack.size,
                        &resourcepack.description,
                        &resourcepack.author,
                        resourcepack.enabled,
                        &resourcepack.install_path,
                        &resourcepack.version,
                        now,
                        now,
                    ],
                ).map_err(|e| DatabaseError::QueryFailed(e))?;
                self.conn.last_insert_rowid()  // INSERT 时返回新 id
            }
        };
        let mut result = resourcepack.clone();
        result.id = new_id;
        Ok(result)
    }

    /// 获取所有资源包
    pub fn get_all_resourcepacks(&self) -> Result<Vec<ResourcePack>, DatabaseError> {
        let mut stmt = self.conn
            .prepare("SELECT id, name, file_name, path, size, description, author, enabled, install_path, version, created_at, updated_at FROM resourcepacks ORDER BY name")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let packs_iter = stmt
            .query_map([], |row| {
                Ok(ResourcePack {
                    id: row.get::<_, i64>(0)?,
                    name: row.get::<_, String>(1)?,
                    file_name: row.get::<_, String>(2)?,
                    path: row.get::<_, String>(3)?,
                    size: row.get::<_, i64>(4)?,
                    description: row.get::<_, Option<String>>(5)?,
                    author: row.get::<_, Option<String>>(6)?,
                    enabled: row.get::<_, bool>(7)?,
                    install_path: row.get::<_, Option<String>>(8)?,
                    version: row.get::<_, Option<String>>(9)?,
                    created_at: row.get::<_, String>(10)?,
                    updated_at: row.get::<_, String>(11)?,
                })
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut packs = Vec::new();
        for pack in packs_iter {
            packs.push(pack.map_err(|e| DatabaseError::QueryFailed(e))?)
        }

        Ok(packs)
    }

    /// 批量启用/禁用资源包
    /// MOD-14 修复: 用事务包裹批量切换, 确保原子性
    /// MOD-16 修复: 使用 checked_transaction 进行嵌套检测
    /// 问题17修复: 同步操作实际文件, 添加/移除 .disabled 后缀
    pub fn batch_toggle_resourcepacks(&self, pack_ids: &[i64], enabled: bool) -> Result<usize, DatabaseError> {
        let now = chrono::Utc::now().to_rfc3339();

        let mut paths_to_toggle = Vec::new();
        for id in pack_ids {
            let path: Option<Option<String>> = self.conn.query_row(
                "SELECT install_path FROM resourcepacks WHERE id = ?1",
                [id],
                |row| row.get::<_, Option<String>>(0),
            ).ok();
            if let Some(Some(path)) = path {
                paths_to_toggle.push(path);
            }
        }

        for path_str in &paths_to_toggle {
            let path = std::path::Path::new(path_str);
            if enabled {
                let disabled_path = path.with_extension(format!("{}.disabled", path.extension().unwrap_or_default().to_string_lossy()));
                if disabled_path.exists() {
                    let _ = std::fs::rename(&disabled_path, path);
                }
            } else {
                let disabled_path = path.with_extension(format!("{}.disabled", path.extension().unwrap_or_default().to_string_lossy()));
                if path.exists() && !disabled_path.exists() {
                    let _ = std::fs::rename(path, &disabled_path);
                }
            }
        }

        let tx = checked_transaction(&self.conn)?;
        let _guard = TxDepthGuard::enter();
        let mut count = 0usize;
        for id in pack_ids {
            count += tx.execute(
                "UPDATE resourcepacks SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
                rusqlite::params![enabled, now, id],
            ).map_err(|e| DatabaseError::QueryFailed(e))?;
        }
        tx.commit().map_err(|e| DatabaseError::QueryFailed(e))?;
        info!("批量切换资源包状态: {} 个", count);
        Ok(count)
    }

    /// 删除资源包
    /// 问题18修复: 删除数据库记录时同步删除实际文件
    pub fn delete_resourcepack(&self, file_name: &str) -> Result<(), DatabaseError> {
        let install_path: Option<Option<String>> = self.conn.query_row(
            "SELECT install_path FROM resourcepacks WHERE file_name = ?1",
            [file_name],
            |row| row.get::<_, Option<String>>(0),
        ).ok();

        if let Some(Some(path_str)) = install_path {
            let path = std::path::Path::new(&path_str);
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            let disabled_path = path.with_extension(format!("{}.disabled", path.extension().unwrap_or_default().to_string_lossy()));
            if disabled_path.exists() {
                let _ = std::fs::remove_file(&disabled_path);
            }
        }

        self.conn.execute("DELETE FROM resourcepacks WHERE file_name = ?1", [file_name])
            .map_err(|e| DatabaseError::QueryFailed(e))
            .map(|_| ())
    }

    /// 获取当前启用的资源包
    pub fn get_enabled_resourcepacks(&self) -> Result<Vec<ResourcePack>, DatabaseError> {
        let mut stmt = self.conn
            .prepare("SELECT id, name, file_name, path, size, description, author, enabled, install_path, version, created_at, updated_at FROM resourcepacks WHERE enabled = 1")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let packs_iter = stmt
            .query_map([], |row| {
                Ok(ResourcePack {
                    id: row.get::<_, i64>(0)?,
                    name: row.get::<_, String>(1)?,
                    file_name: row.get::<_, String>(2)?,
                    path: row.get::<_, String>(3)?,
                    size: row.get::<_, i64>(4)?,
                    description: row.get::<_, Option<String>>(5)?,
                    author: row.get::<_, Option<String>>(6)?,
                    enabled: row.get::<_, bool>(7)?,
                    install_path: row.get::<_, Option<String>>(8)?,
                    version: row.get::<_, Option<String>>(9)?,
                    created_at: row.get::<_, String>(10)?,
                    updated_at: row.get::<_, String>(11)?,
                })
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut packs = Vec::new();
        for pack in packs_iter {
            packs.push(pack.map_err(|e| DatabaseError::QueryFailed(e))?)
        }

        Ok(packs)
    }

    /// ==================== 世界存档管理 ====================

    /// 保存世界信息
    /// MOD-12 修复: 返回带正确 id 的对象, INSERT 用 last_insert_rowid, UPDATE 用查询回填
    /// MOD-16 修复: 使用 checked_transaction 进行嵌套检测
    pub fn save_world(&self, world: &WorldInfo) -> Result<WorldInfo, DatabaseError> {
        let exists = self.conn
            .query_row("SELECT id FROM worlds WHERE file_name = ?1", [&world.file_name], |row| row.get::<_, i64>(0))
            .ok();

        let now = chrono::Utc::now().to_rfc3339();

        let tx = checked_transaction(&self.conn)?;
        let _guard = TxDepthGuard::enter();

        let new_id = if let Some(_) = exists {
            tx.execute(
                "UPDATE worlds
                SET name = ?1, path = ?2, size = ?3, last_played = ?4, play_count = ?5,
                    is_favorite = ?6, tags = ?7, description = ?8, is_active = ?9,
                    last_imported_at = ?10, backup_path = ?11, backup_size = ?12, updated_at = ?13
                WHERE file_name = ?14",
                rusqlite::params![
                    &world.name,
                    &world.path,
                    world.size,
                    &world.last_played,
                    world.play_count,
                    world.is_favorite,
                    &world.tags,
                    &world.description,
                    world.is_active,
                    &world.last_imported_at,
                    &world.backup_path,
                    world.backup_size,
                    now,
                    &world.file_name,
                ],
            ).map_err(|e| DatabaseError::QueryFailed(e))?;
            // UPDATE 后查询 id
            tx.query_row("SELECT id FROM worlds WHERE file_name=?1", [&world.file_name], |r| r.get(0))
                .map_err(|e| DatabaseError::QueryFailed(e))?
        } else {
            tx.execute(
                "INSERT INTO worlds
                (name, file_name, path, size, last_played, play_count, is_favorite,
                    tags, description, is_active, last_imported_at, backup_path, backup_size, created_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                rusqlite::params![
                    &world.name,
                    &world.file_name,
                    &world.path,
                    world.size,
                    &world.last_played,
                    world.play_count,
                    world.is_favorite,
                    &world.tags,
                    &world.description,
                    world.is_active,
                    &world.last_imported_at,
                    &world.backup_path,
                    world.backup_size,
                    now,
                    now,
                ],
            ).map_err(|e| DatabaseError::QueryFailed(e))?;
            tx.last_insert_rowid()
        };
        tx.commit().map_err(|e| DatabaseError::QueryFailed(e))?;
        let mut result = world.clone();
        result.id = new_id;
        Ok(result)
    }

    /// 获取所有世界
    pub fn get_all_worlds(&self) -> Result<Vec<WorldInfo>, DatabaseError> {
        let mut stmt = self.conn
            .prepare("SELECT id, name, file_name, path, size, last_played, play_count, is_favorite, tags, description, is_active, last_imported_at, backup_path, backup_size, created_at, updated_at FROM worlds ORDER BY last_played DESC")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let worlds_iter = stmt
            .query_map([], |row| {
                Ok(WorldInfo {
                    id: row.get::<_, i64>(0)?,
                    name: row.get::<_, String>(1)?,
                    file_name: row.get::<_, String>(2)?,
                    path: row.get::<_, String>(3)?,
                    size: row.get::<_, i64>(4)?,
                    last_played: row.get::<_, Option<String>>(5)?,
                    play_count: row.get::<_, i64>(6)?,
                    is_favorite: row.get::<_, bool>(7)?,
                    tags: row.get::<_, Option<String>>(8)?,
                    description: row.get::<_, Option<String>>(9)?,
                    is_active: row.get::<_, bool>(10)?,
                    last_imported_at: row.get::<_, Option<String>>(11)?,
                    backup_path: row.get::<_, Option<String>>(12)?,
                    backup_size: row.get::<_, i64>(13)?,
                    created_at: row.get::<_, String>(14)?,
                    updated_at: row.get::<_, String>(15)?,
                })
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut worlds = Vec::new();
        for world in worlds_iter {
            worlds.push(world.map_err(|e| DatabaseError::QueryFailed(e))?)
        }

        Ok(worlds)
    }

    /// 获取收藏的世界
    pub fn get_favorite_worlds(&self) -> Result<Vec<WorldInfo>, DatabaseError> {
        let mut stmt = self.conn
            .prepare("SELECT id, name, file_name, path, size, last_played, play_count, is_favorite, tags, description, is_active, last_imported_at, backup_path, backup_size, created_at, updated_at FROM worlds WHERE is_favorite = 1 ORDER BY last_played DESC")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let worlds_iter = stmt.query_map([], |row| {
            Ok(WorldInfo {
                id: row.get::<_, i64>(0)?,
                name: row.get::<_, String>(1)?,
                file_name: row.get::<_, String>(2)?,
                path: row.get::<_, String>(3)?,
                size: row.get::<_, i64>(4)?,
                last_played: row.get::<_, Option<String>>(5)?,
                play_count: row.get::<_, i64>(6)?,
                is_favorite: row.get::<_, bool>(7)?,
                tags: row.get::<_, Option<String>>(8)?,
                description: row.get::<_, Option<String>>(9)?,
                is_active: row.get::<_, bool>(10)?,
                last_imported_at: row.get::<_, Option<String>>(11)?,
                backup_path: row.get::<_, Option<String>>(12)?,
                backup_size: row.get::<_, i64>(13)?,
                created_at: row.get::<_, String>(14)?,
                updated_at: row.get::<_, String>(15)?,
            })
        })
        .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut worlds = Vec::new();
        for world in worlds_iter {
            worlds.push(world.map_err(|e| DatabaseError::QueryFailed(e))?)
        }

        Ok(worlds)
    }

    /// 增加游戏次数
    pub fn increment_play_count(&self, world_id: i64) -> Result<(), DatabaseError> {
        let now = chrono::Utc::now().to_rfc3339();
        self.conn
            .execute(
                "UPDATE worlds SET play_count = play_count + 1, last_played = ?1, updated_at = ?2 WHERE id = ?3",
                rusqlite::params![now, now, world_id],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))
            .map(|_| ())
    }

    /// 导出世界
    pub fn export_world(&self, world_id: i64, export_path: &str) -> Result<String, DatabaseError> {
        let world = self.get_all_worlds()?
            .into_iter()
            .find(|w| w.id == world_id)
            .ok_or(DatabaseError::NotFound)?;

        // Phase 4 stub #8 修复: 此前仅写文本文件 "World export: {name}",
        // 现使用 zip crate 将世界目录递归压缩为真正的 ZIP 归档.
        // export_path 参数现为输出 ZIP 文件路径 (由前端通过文件对话框选择).
        let world_path = Path::new(&world.path);
        if !world_path.exists() {
            // MOD-08 修复: 文件系统错误使用 IoError 而非 ConnectionFailed
            return Err(DatabaseError::IoError(
                format!("世界目录不存在: {}", world.path)
            ));
        }

        // MOD-06 修复1: 默认备份路径放到 app 数据目录, 不在世界目录内
        // 若 export_path 为空, 使用默认备份路径
        let backup_file = if export_path.is_empty() {
            let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
            // 修复1: 默认备份路径放到 app 数据目录, 不在世界目录内
            let backup_dir = world.backup_path.clone()
                .unwrap_or_else(|| {
                    let app_dir = get_app_base_dir();
                    format!("{}/backups/worlds/{}", app_dir.display(), timestamp)
                });
            std::fs::create_dir_all(&backup_dir)
                .map_err(|e| DatabaseError::IoError(format!("创建备份目录失败: {}", e)))?;
            format!("{}/{}.zip", backup_dir, world.file_name)
        } else {
            export_path.to_string()
        };

        info!("开始导出世界: {} -> {}", world.path, backup_file);

        // MOD-08 修复: 文件系统错误使用 IoError 而非 ConnectionFailed
        let zip_file = std::fs::File::create(&backup_file)
            .map_err(|e| DatabaseError::IoError(format!("创建 ZIP 文件失败: {}", e)))?;
        let mut zip_writer = ZipWriter::new(zip_file);
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o644);

        let mut total_size: u64 = 0;
        let mut file_count: u32 = 0;

        // 递归遍历世界目录, 将每个文件添加到 ZIP
        let mut stack: Vec<PathBuf> = vec![world_path.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let entries = std::fs::read_dir(&dir)
                .map_err(|e| DatabaseError::IoError(format!("读取目录失败: {}", e)))?;

            for entry in entries {
                let entry = entry.map_err(|e| DatabaseError::IoError(format!("读取目录项失败: {}", e)))?;
                let path = entry.path();
                let metadata = entry.metadata()
                    .map_err(|e| DatabaseError::IoError(format!("读取元数据失败: {}", e)))?;

                if metadata.is_dir() {
                    // MOD-06 修复2: 跳过名为 "backups" 的子目录, 避免递归包含备份
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if name.eq_ignore_ascii_case("backups") {
                        info!("[ExportWorld] 跳过 backups 子目录: {}", path.display());
                        continue;
                    }
                    stack.push(path);
                    continue;
                }

                if metadata.is_file() {
                    // 计算 ZIP 内的相对路径
                    let relative_path = path.strip_prefix(world_path)
                        .map_err(|e| DatabaseError::IoError(format!("路径计算失败: {}", e)))?;
                    let zip_name = relative_path.to_string_lossy().replace('\\', "/");

                    zip_writer.start_file(&zip_name, options)
                        .map_err(|e| DatabaseError::IoError(format!("ZIP 写入失败: {}", e)))?;

                    let mut file = std::fs::File::open(&path)
                        .map_err(|e| DatabaseError::IoError(format!("打开文件失败: {}", e)))?;
                    let mut buf = [0u8; 65536];
                    loop {
                        let n = file.read(&mut buf)
                            .map_err(|e| DatabaseError::IoError(format!("读取文件失败: {}", e)))?;
                        if n == 0 { break; }
                        zip_writer.write_all(&buf[..n])
                            .map_err(|e| DatabaseError::IoError(format!("ZIP 写入失败: {}", e)))?;
                        total_size += n as u64;
                    }
                    file_count += 1;
                }
            }
        }

        zip_writer.finish()
            .map_err(|e| DatabaseError::IoError(format!("ZIP 关闭失败: {}", e)))?;

        info!("世界导出完成: {} 个文件, {} 字节 -> {}", file_count, total_size, backup_file);

        // MOD-15 修复: backup_path 记录文件路径而非目录, 不更新 last_imported_at
        self.conn.execute(
            "UPDATE worlds SET backup_path = ?1, backup_size = ?2, updated_at = ?3 WHERE id = ?4",
            rusqlite::params![
                backup_file,                       // 文件路径, 非 backup_dir
                total_size as i64,
                chrono::Utc::now().to_rfc3339(),
                world_id,
            ],
        ).map_err(|e| DatabaseError::QueryFailed(e))?;

        Ok(backup_file)
    }

    /// 导入世界
    /// MOD-03 修复: ZIP 解压使用 safe_join 校验路径, 防止路径遍历攻击
    /// MOD-07 修复: 移除冗余的 set_active_world 调用 (save_world 已原子设置 active)
    /// MOD-08 修复: 文件系统错误使用 IoError 而非 ConnectionFailed
    /// MOD-13 修复: 用 last_insert_rowid 替代 SELECT 查询获取新 id
    pub fn import_world(&self, import_path: &str, instance_id: &str) -> Result<WorldInfo, DatabaseError> {
        let import_path_obj = Path::new(import_path);

        // Phase 4 stub #9 修复: 此前仅创建 DB 记录且硬编码 size=1024*1024,
        // 不复制/解压任何文件. 现使用 zip crate 解压 ZIP 到目标目录,
        // 计算真实解压大小, 并创建 DB 记录.
        if !import_path_obj.exists() {
            // MOD-08 修复: 文件系统错误使用 IoError 而非 ConnectionFailed
            return Err(DatabaseError::IoError(
                format!("导入文件不存在: {}", import_path)
            ));
        }

        let world_name = import_path_obj
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("imported_world")
            .to_string();

        let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
        let import_dir_path = format!("{}/imported/{}", instance_id, timestamp);
        let import_dir_path_obj = Path::new(&import_dir_path);
        // MOD-03 修复: 预先规范化导入目录（创建后立即 canonicalize）
        std::fs::create_dir_all(import_dir_path_obj)
            .map_err(|e| DatabaseError::IoError(format!("创建导入目录失败: {}", e)))?;
        let import_dir_canonical = std::fs::canonicalize(import_dir_path_obj)
            .map_err(|e| DatabaseError::IoError(format!("规范化导入目录失败: {}", e)))?;

        // 打开 ZIP 文件并解压
        let zip_file = std::fs::File::open(import_path_obj)
            .map_err(|e| DatabaseError::IoError(format!("打开 ZIP 文件失败: {}", e)))?;
        let mut archive = ZipArchive::new(zip_file)
            .map_err(|e| DatabaseError::IoError(format!("ZIP 解析失败: {}", e)))?;

        let mut total_extracted_size: u64 = 0;
        let mut file_count: u32 = 0;

        for i in 0..archive.len() {
            let mut file = archive.by_index(i)
                .map_err(|e| DatabaseError::IoError(format!("ZIP 读取失败: {}", e)))?;

            // MOD-03 修复: 安全拼接 + 校验: 必须在导入目录内
            // 用原始 name 而非 mangled_name, 由 safe_join 做合法性校验
            let entry_name = file.name();
            let out_path = safe_join(import_dir_canonical.clone(), entry_name)?;

            if file.is_dir() {
                std::fs::create_dir_all(&out_path)
                    .map_err(|e| DatabaseError::IoError(format!("创建目录失败: {}", e)))?;
            } else {
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| DatabaseError::IoError(format!("创建父目录失败: {}", e)))?;
                }
                let mut out_file = std::fs::File::create(&out_path)
                    .map_err(|e| DatabaseError::IoError(format!("创建文件失败: {}", e)))?;
                let mut buf = [0u8; 65536];
                loop {
                    let n = file.read(&mut buf)
                        .map_err(|e| DatabaseError::IoError(format!("解压读取失败: {}", e)))?;
                    if n == 0 { break; }
                    out_file.write_all(&buf[..n])
                        .map_err(|e| DatabaseError::IoError(format!("解压写入失败: {}", e)))?;
                    total_extracted_size += n as u64;
                }
                file_count += 1;
            }
        }

        info!("世界导入完成: {} 个文件, {} 字节 <- {}", file_count, total_extracted_size, import_path);

        let world_info = WorldInfo {
            id: 0,
            name: world_name.clone(),
            file_name: format!("{}.zip", world_name),
            path: import_dir_path.clone(),
            size: total_extracted_size as i64,
            last_played: None,
            play_count: 0,
            is_favorite: false,
            tags: Some("imported".to_string()),
            description: Some("从外部导入的世界".to_string()),
            is_active: true,
            last_imported_at: Some(chrono::Utc::now().to_rfc3339()),
            backup_path: None,
            backup_size: 0,
            created_at: chrono::Utc::now().to_rfc3339(),
            updated_at: chrono::Utc::now().to_rfc3339(),
        };

        self.save_world(&world_info)?;

        // MOD-07 修复: 移除冗余的 set_active_world 调用
        // save_world 已在事务内原子设置 is_active=true 并去活其他世界

        // MOD-13 修复: 用 last_insert_rowid 替代 SELECT 查询
        let world_id: i64 = self.conn.last_insert_rowid();
        let mut world_info = world_info;
        world_info.id = world_id;

        info!("世界导入成功: {} -> {}", import_path, import_dir_path);
        Ok(world_info)
    }

    /// 设置活动世界
    pub fn set_active_world(&self, world_id: i64) -> Result<(), DatabaseError> {
        self.conn
            .execute("UPDATE worlds SET is_active = 0", [])
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        self.conn
            .execute("UPDATE worlds SET is_active = 1 WHERE id = ?1", [world_id])
            .map_err(|e| DatabaseError::QueryFailed(e))
            .map(|_| ())
    }

    /// 获取活动世界
    pub fn get_active_world(&self) -> Result<Option<WorldInfo>, DatabaseError> {
        let mut stmt = self.conn
            .prepare("SELECT id, name, file_name, path, size, last_played, play_count, is_favorite, tags, description, is_active, last_imported_at, backup_path, backup_size, created_at, updated_at FROM worlds WHERE is_active = 1")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let world_opt = stmt
            .query_row([], |row| {
                Ok(WorldInfo {
                    id: row.get::<_, i64>(0)?,
                    name: row.get::<_, String>(1)?,
                    file_name: row.get::<_, String>(2)?,
                    path: row.get::<_, String>(3)?,
                    size: row.get::<_, i64>(4)?,
                    last_played: row.get::<_, Option<String>>(5)?,
                    play_count: row.get::<_, i64>(6)?,
                    is_favorite: row.get::<_, bool>(7)?,
                    tags: row.get::<_, Option<String>>(8)?,
                    description: row.get::<_, Option<String>>(9)?,
                    is_active: row.get::<_, bool>(10)?,
                    last_imported_at: row.get::<_, Option<String>>(11)?,
                    backup_path: row.get::<_, Option<String>>(12)?,
                    backup_size: row.get::<_, i64>(13)?,
                    created_at: row.get::<_, String>(14)?,
                    updated_at: row.get::<_, String>(15)?,
                })
            })
            .ok();

        Ok(world_opt)
    }

    /// P1-12: 删除世界存档 (同时删除数据库记录和实际文件/文件夹)
    pub fn delete_world(&self, world_id: i64) -> Result<(), DatabaseError> {
        // 先查询世界路径
        let world_info: Option<(String, String)> = self.conn.query_row(
            "SELECT name, path FROM worlds WHERE id = ?1",
            [world_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        ).ok();

        if let Some((name, path_str)) = world_info {
            let path = std::path::Path::new(&path_str);
            if path.exists() {
                if path.is_dir() {
                    let _ = std::fs::remove_dir_all(path);
                } else {
                    let _ = std::fs::remove_file(path);
                }
            }
            // 尝试删除备份文件
            let backup_path_str: Option<String> = self.conn.query_row(
                "SELECT backup_path FROM worlds WHERE id = ?1",
                [world_id],
                |row| row.get::<_, Option<String>>(0),
            ).ok().flatten();
            if let Some(bp) = backup_path_str {
                let bp_path = std::path::Path::new(&bp);
                if bp_path.exists() {
                    let _ = std::fs::remove_file(bp_path);
                }
            }
            info!("已删除世界存档: {} (路径: {})", name, path_str);
        }

        self.conn.execute("DELETE FROM worlds WHERE id = ?1", [world_id])
            .map_err(|e| DatabaseError::QueryFailed(e))
            .map(|_| ())
    }

    // ==================== 模组预设管理 ====================

    /// 保存模组预设 (覆盖同名)
    /// P2-24: 同时保存 mod_loader 兼容性信息, 应用预设时校验
    pub fn save_mod_preset(
        &self,
        name: &str,
        instance_id: &str,
        mod_ids: &[String],
        mod_loader: Option<&str>,
    ) -> Result<(), DatabaseError> {
        let now = chrono::Utc::now().to_rfc3339();
        let mod_ids_json = serde_json::to_string(mod_ids)
            .unwrap_or_else(|_| "[]".to_string());

        self.conn.execute(
            "INSERT INTO mod_presets (name, instance_id, mod_ids, mod_loader, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(name, instance_id) DO UPDATE SET
                mod_ids = excluded.mod_ids,
                mod_loader = excluded.mod_loader,
                updated_at = excluded.updated_at",
            rusqlite::params![name, instance_id, mod_ids_json, mod_loader, now],
        ).map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }

    /// 加载模组预设: 启用预设内的模组, 禁用预设外的模组
    /// 返回加载的预设信息
    pub fn load_mod_preset(
        &self,
        name: &str,
        instance_id: &str,
    ) -> Result<ModPreset, DatabaseError> {
        let preset = self.get_mod_preset(name, instance_id)?;
        let preset_set: HashSet<String> = preset.mod_ids.iter().cloned().collect();
        let now = chrono::Utc::now().to_rfc3339();

        // 查询该实例下所有模组, 按是否在预设内进行启用/禁用
        let mut stmt = self.conn
            .prepare("SELECT mod_id, file_name FROM mods WHERE instance_id = ?1")
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let mods_iter = stmt
            .query_map([instance_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mods_dir = Self::get_mods_dir(instance_id);
        for mod_result in mods_iter {
            let (mod_id, file_name) = mod_result.map_err(|e| DatabaseError::QueryFailed(e))?;
            let should_enable = preset_set.contains(&mod_id);

            // 同步文件名 (.jar ↔ .jar.disabled), 与 batch_toggle_mods 保持一致
            let new_file_name = if should_enable {
                file_name.replace(".jar.disabled", ".jar")
            } else if file_name.ends_with(".jar") {
                file_name.replace(".jar", ".jar.disabled")
            } else {
                file_name.clone()
            };

            if file_name != new_file_name {
                let current_path = mods_dir.join(&file_name);
                let new_path = mods_dir.join(&new_file_name);
                if current_path.exists() {
                    if let Err(e) = std::fs::rename(&current_path, &new_path) {
                        warn!("预设加载: 重命名模组文件失败 {:?} -> {:?}: {}", current_path, new_path, e);
                    }
                }
            }

            self.conn.execute(
                "UPDATE mods SET enabled = ?1, file_name = ?2, updated_at = ?3
                 WHERE mod_id = ?4 AND instance_id = ?5",
                rusqlite::params![should_enable, new_file_name, now, mod_id, instance_id],
            ).map_err(|e| DatabaseError::QueryFailed(e))?;
        }

        Ok(preset)
    }

    /// 获取单个模组预设
    pub fn get_mod_preset(
        &self,
        name: &str,
        instance_id: &str,
    ) -> Result<ModPreset, DatabaseError> {
        self.conn
            .query_row(
                "SELECT id, name, instance_id, mod_ids, mod_loader, created_at, updated_at
                 FROM mod_presets WHERE name = ?1 AND instance_id = ?2",
                rusqlite::params![name, instance_id],
                |row| {
                    let mod_ids_str: String = row.get(3)?;
                    let mod_ids: Vec<String> =
                        serde_json::from_str(&mod_ids_str).unwrap_or_default();
                    Ok(ModPreset {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        instance_id: row.get(2)?,
                        mod_ids,
                        mod_loader: row.get(4)?,
                        created_at: row.get(5)?,
                        updated_at: row.get(6)?,
                    })
                },
            )
            .map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => DatabaseError::NotFound,
                other => DatabaseError::QueryFailed(other),
            })
    }

    /// 获取实例下所有模组预设
    pub fn get_mod_presets(&self, instance_id: &str) -> Result<Vec<ModPreset>, DatabaseError> {
        let mut stmt = self.conn
            .prepare(
                "SELECT id, name, instance_id, mod_ids, mod_loader, created_at, updated_at
                 FROM mod_presets WHERE instance_id = ?1 ORDER BY updated_at DESC",
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let presets_iter = stmt
            .query_map([instance_id], |row| {
                let mod_ids_str: String = row.get(3)?;
                let mod_ids: Vec<String> =
                    serde_json::from_str(&mod_ids_str).unwrap_or_default();
                Ok(ModPreset {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    instance_id: row.get(2)?,
                    mod_ids,
                    mod_loader: row.get(4)?,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut presets = Vec::new();
        for preset in presets_iter {
            presets.push(preset.map_err(|e| DatabaseError::QueryFailed(e))?);
        }
        Ok(presets)
    }

    /// 删除模组预设
    pub fn delete_mod_preset(
        &self,
        name: &str,
        instance_id: &str,
    ) -> Result<(), DatabaseError> {
        self.conn
            .execute(
                "DELETE FROM mod_presets WHERE name = ?1 AND instance_id = ?2",
                rusqlite::params![name, instance_id],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }
}
