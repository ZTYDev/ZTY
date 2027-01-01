use std::path::PathBuf;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing::{error, info, warn};

pub mod schema_migrations;
pub mod secret;

/// 启动历史记录的 id 类型, 用于精准更新
pub type LaunchHistoryId = i64;

#[derive(Error, Debug)]
pub enum DatabaseError {
    #[error("数据库连接失败: {0}")]
    ConnectionFailed(String),
    #[error("SQL执行失败: {0}")]
    QueryFailed(#[from] rusqlite::Error),
    #[error("数据库未初始化")]
    NotInitialized,
    #[error("记录不存在")]
    NotFound,
    #[error("数据序列化失败: {0}")]
    SerializationFailed(#[from] serde_json::Error),
    // MOD-08 修复: 文件系统错误独立分类, 不再滥用 ConnectionFailed
    #[error("IO error: {0}")]
    IoError(String),
    #[error("Permission denied: {0}")]
    PermissionDenied(String),
    #[error("Path traversal blocked: {0}")]
    PathTraversal(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseStats {
    pub total_versions: usize,
    pub total_accounts: usize,
    pub total_mods: usize,
    pub total_resource_packs: usize,
    pub total_launch_history: usize,
    pub file_size: u64,
}

pub struct DatabaseManager {
    conn: Option<Connection>,
    db_path: PathBuf,
}

impl DatabaseManager {
    pub fn new(base_path: PathBuf) -> Self {
        let db_path = base_path.join("zty_launcher.db");
        DatabaseManager {
            conn: None,
            db_path,
        }
    }

    /// 获取数据库文件路径
    pub fn get_db_path(&self) -> &PathBuf {
        &self.db_path
    }

    pub fn initialize(&mut self) -> Result<(), DatabaseError> {
        let db_dir = self.db_path.parent().ok_or_else(|| {
            DatabaseError::ConnectionFailed(format!(
                "无法获取数据库路径的父目录: {:?}",
                self.db_path
            ))
        })?;
        if !db_dir.exists() {
            std::fs::create_dir_all(db_dir)
                .map_err(|e| DatabaseError::ConnectionFailed(e.to_string()))?;
        }

        let mut conn = Connection::open(&self.db_path)
            .map_err(|e| DatabaseError::ConnectionFailed(e.to_string()))?;

        // PRAGMA 必须在事务外执行才能生效 (DB-14 修复)
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=on; PRAGMA busy_timeout=5000;",
        )
        .map_err(|e| DatabaseError::ConnectionFailed(e.to_string()))?;

        // 唯一入口: schema_migrations 内部负责建元表 + 跑所有迁移 (DB-04/DB-05/DB-29 修复)
        schema_migrations::initialize_database(&mut conn)
            .map_err(|e| DatabaseError::ConnectionFailed(e))?;

        // 历史明文 token 一次性加密迁移 (DB-06 修复)
        if let Err(e) = secret::migrate_encrypt_tokens(&conn) {
            warn!("历史 token 加密迁移失败 (非致命): {}", e);
        }

        self.conn = Some(conn);

        info!("数据库初始化完成: {:?}", self.db_path);

        Ok(())
    }

    pub fn is_initialized(&self) -> bool {
        self.conn.is_some()
    }

    pub fn get_connection(&self) -> Result<&Connection, DatabaseError> {
        self.conn.as_ref().ok_or(DatabaseError::NotInitialized)
    }

    // Version management
    pub fn save_version(&self, version: &serde_json::Value) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().to_rfc3339();

        // DB-38 修复: 关键字段缺失时返回错误, 而非静默默认值
        let version_id = version["version_id"].as_str().ok_or_else(|| {
            DatabaseError::ConnectionFailed("version.version_id 缺失或非字符串".to_string())
        })?;
        if version_id.is_empty() {
            return Err(DatabaseError::ConnectionFailed(
                "version_id 不能为空字符串".to_string(),
            ));
        }
        let version_type = version["version_type"].as_str().ok_or_else(|| {
            DatabaseError::ConnectionFailed("version.version_type 缺失或非字符串".to_string())
        })?;

        // dependency_only 为可选字段:
        // - Some(true)  → 标记为自动下载的前置版本 (版本列表隐藏)
        // - Some(false) → 显式下载, 确保显示
        // - None        → 保留数据库中的原值 (重复下载加载器时不会误改已有状态)
        let dependency_only: Option<bool> =
            version.get("dependency_only").and_then(|v| v.as_bool());

        // DB-01 修复: 使用 ON CONFLICT DO UPDATE 替代 INSERT OR REPLACE,
        // 避免删除原记录导致 downloads_count / last_played / play_time / created_at 被重置.
        conn.execute(
            "INSERT INTO versions
            (version_id, version_type, release_time, time, main_class, assets,
             java_version, server_jar, isolated, is_custom, dependency_only,
             mod_loader, mod_loader_version, inherits_from, display_name, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
            ON CONFLICT(version_id) DO UPDATE SET
                version_type = excluded.version_type,
                release_time = excluded.release_time,
                time = excluded.time,
                main_class = excluded.main_class,
                assets = excluded.assets,
                java_version = excluded.java_version,
                server_jar = excluded.server_jar,
                isolated = excluded.isolated,
                is_custom = excluded.is_custom,
                dependency_only = COALESCE(excluded.dependency_only, versions.dependency_only),
                mod_loader = COALESCE(excluded.mod_loader, versions.mod_loader),
                mod_loader_version = COALESCE(excluded.mod_loader_version, versions.mod_loader_version),
                inherits_from = COALESCE(excluded.inherits_from, versions.inherits_from),
                display_name = COALESCE(excluded.display_name, versions.display_name),
                updated_at = excluded.updated_at
                -- 注意: 不更新 downloads_count / last_played / play_time / created_at
            ",
            rusqlite::params![
                version_id,
                version_type,
                version["release_time"].as_str().unwrap_or(""),
                version["time"].as_str().unwrap_or(""),
                version["main_class"].as_str(),
                version["assets"].as_str().unwrap_or(""),
                version["java_version"].as_str(),
                version["server_jar"].as_bool().unwrap_or(false),
                version["isolated"].as_bool().unwrap_or(false),
                version["is_custom"].as_bool().unwrap_or(false),
                dependency_only,
                version["mod_loader"].as_str(),
                version["mod_loader_version"].as_str(),
                version["inherits_from"].as_str(),
                version["display_name"].as_str(),
                now,
                now,
            ],
        ).map_err(|e| DatabaseError::QueryFailed(e))?;

        Ok(())
    }

    /// DB-01 修复: 单独提供统计字段更新入口, 与元数据写入解耦.
    pub fn increment_version_downloads(&self, version_id: &str) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        conn.execute(
            "UPDATE versions SET downloads_count = downloads_count + 1, updated_at = ?2
             WHERE version_id = ?1",
            rusqlite::params![version_id, chrono::Utc::now().to_rfc3339()],
        )
        .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }

    /// DB-01 修复: 更新游玩统计 (累计游玩时长, 刷新最后游玩时间).
    pub fn update_version_play_stats(
        &self,
        version_id: &str,
        play_time_delta_secs: i64,
    ) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE versions SET
                play_time = play_time + ?2,
                last_played = ?3,
                updated_at = ?3
             WHERE version_id = ?1",
            rusqlite::params![version_id, play_time_delta_secs, now],
        )
        .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }

    /// 查询版本是否启用版本隔离 (不存在的版本按未隔离处理)
    pub fn get_version_isolation(&self, version_id: &str) -> Result<bool, DatabaseError> {
        let conn = self.get_connection()?;
        match conn.query_row(
            "SELECT isolated FROM versions WHERE version_id = ?1",
            [version_id],
            |row| row.get::<_, bool>(0),
        ) {
            Ok(isolated) => Ok(isolated),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
            Err(e) => Err(DatabaseError::QueryFailed(e)),
        }
    }

    /// 只更新版本隔离开关, 不触碰其他版本元数据.
    /// 返回 false 表示数据库中没有该版本记录.
    pub fn update_version_isolation(
        &self,
        version_id: &str,
        isolated: bool,
    ) -> Result<bool, DatabaseError> {
        let conn = self.get_connection()?;
        let affected = conn
            .execute(
                "UPDATE versions SET isolated = ?2, updated_at = ?3 WHERE version_id = ?1",
                rusqlite::params![version_id, isolated, chrono::Utc::now().to_rfc3339()],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(affected > 0)
    }

    /// 读取某个版本的独立启动配置。
    ///
    /// 返回值中每个字段都可能为 null, 表示"该字段跟随全局设置"。
    /// 数据库中没有该版本记录时返回 None。
    pub fn get_version_launch_config(
        &self,
        version_id: &str,
    ) -> Result<Option<serde_json::Value>, DatabaseError> {
        let conn = self.get_connection()?;
        match conn.query_row(
            "SELECT java_path, min_memory, max_memory, jvm_args,
                    window_width, window_height, fullscreen,
                    auto_join_server, auto_join_port, pre_launch_command, favorite
             FROM versions WHERE version_id = ?1",
            [version_id],
            |row| {
                Ok(serde_json::json!({
                    "version_id": version_id,
                    "java_path": row.get::<_, Option<String>>(0)?,
                    "min_memory": row.get::<_, Option<i64>>(1)?,
                    "max_memory": row.get::<_, Option<i64>>(2)?,
                    "jvm_args": row.get::<_, Option<String>>(3)?,
                    "window_width": row.get::<_, Option<i64>>(4)?,
                    "window_height": row.get::<_, Option<i64>>(5)?,
                    "fullscreen": row.get::<_, Option<bool>>(6)?,
                    "auto_join_server": row.get::<_, Option<String>>(7)?,
                    "auto_join_port": row.get::<_, Option<i64>>(8)?,
                    "pre_launch_command": row.get::<_, Option<String>>(9)?,
                    "favorite": row.get::<_, Option<bool>>(10)?,
                }))
            },
        ) {
            Ok(value) => Ok(Some(value)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(DatabaseError::QueryFailed(e)),
        }
    }

    /// 保存某个版本的独立启动配置。
    ///
    /// 传入 JSON 中缺失或为 null 的字段会被写成 NULL (即恢复为跟随全局设置),
    /// 因此前端可以整体提交当前表单状态, 不需要区分"未修改"和"清空"。
    /// 返回 false 表示数据库中没有该版本记录 (本地扫描发现但未入库的版本)。
    pub fn update_version_launch_config(
        &self,
        version_id: &str,
        config: &serde_json::Value,
    ) -> Result<bool, DatabaseError> {
        let conn = self.get_connection()?;

        let java_path = config
            .get("java_path")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        // 内存 / 窗口尺寸: 0 或负数视为"未设置", 避免把非法值写进数据库
        let min_memory = config
            .get("min_memory")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0);
        let max_memory = config
            .get("max_memory")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0);
        let jvm_args = config
            .get("jvm_args")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        let window_width = config
            .get("window_width")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0);
        let window_height = config
            .get("window_height")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0);
        // fullscreen 三态: true = 强制全屏, false = 强制窗口化, null = 跟随全局
        let fullscreen = config.get("fullscreen").and_then(|v| v.as_bool());
        let auto_join_server = config
            .get("auto_join_server")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        let auto_join_port = config
            .get("auto_join_port")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0 && *v <= 65535);
        let pre_launch_command = config
            .get("pre_launch_command")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());

        let affected = conn
            .execute(
                "UPDATE versions SET
                java_path = ?2,
                min_memory = ?3,
                max_memory = ?4,
                jvm_args = ?5,
                window_width = ?6,
                window_height = ?7,
                fullscreen = ?8,
                auto_join_server = ?9,
                auto_join_port = ?10,
                pre_launch_command = ?11,
                updated_at = ?12
             WHERE version_id = ?1",
                rusqlite::params![
                    version_id,
                    java_path,
                    min_memory,
                    max_memory,
                    jvm_args,
                    window_width,
                    window_height,
                    fullscreen,
                    auto_join_server,
                    auto_join_port,
                    pre_launch_command,
                    chrono::Utc::now().to_rfc3339(),
                ],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        Ok(affected > 0)
    }

    /// 只更新收藏标记, 不触碰其它启动配置。
    /// 返回 false 表示数据库中没有该版本记录。
    pub fn set_version_favorite(
        &self,
        version_id: &str,
        favorite: bool,
    ) -> Result<bool, DatabaseError> {
        let conn = self.get_connection()?;
        let affected = conn
            .execute(
                "UPDATE versions SET favorite = ?2, updated_at = ?3 WHERE version_id = ?1",
                rusqlite::params![version_id, favorite, chrono::Utc::now().to_rfc3339()],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(affected > 0)
    }

    /// 复制一条版本记录到新的 version_id (版本复制/克隆)。
    ///
    /// 保留隔离、加载器、逐版本启动配置等自定义设置, 但不继承收藏状态与游玩统计,
    /// 新版本从"刚安装"的状态开始。返回 false 表示源记录不存在或新 ID 已存在。
    pub fn copy_version_record(
        &self,
        source_version_id: &str,
        target_version_id: &str,
    ) -> Result<bool, DatabaseError> {
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().to_rfc3339();
        let existing: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM versions WHERE version_id = ?1",
                [target_version_id],
                |row| row.get(0),
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        if existing > 0 {
            return Ok(false);
        }

        let affected = conn
            .execute(
                "INSERT INTO versions (
                    version_id, version_type, release_time, time, main_class, assets, java_version,
                    server_jar, isolated, is_custom, dependency_only, mod_loader, mod_loader_version,
                    inherits_from, created_at, updated_at, java_path, min_memory, max_memory,
                    jvm_args, window_width, window_height, fullscreen, auto_join_server,
                    auto_join_port, pre_launch_command, favorite
                )
                SELECT ?2, version_type, release_time, time, main_class, assets, java_version,
                    server_jar, isolated, is_custom, dependency_only, mod_loader, mod_loader_version,
                    inherits_from, ?3, ?3, java_path, min_memory, max_memory,
                    jvm_args, window_width, window_height, fullscreen, auto_join_server,
                    auto_join_port, pre_launch_command, FALSE
                FROM versions WHERE version_id = ?1",
                rusqlite::params![source_version_id, target_version_id, now],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(affected > 0)
    }

    // ==================== 回声洞 ====================

    /// 列出留言 (新→旧, 最多 200 条)。
    pub fn list_echoes(&self) -> Result<Vec<serde_json::Value>, DatabaseError> {
        let conn = self.get_connection()?;
        let mut stmt = conn
            .prepare("SELECT id, author, content, created_at, likes FROM echoes ORDER BY id DESC LIMIT 200")
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(serde_json::json!({
                    "id": row.get::<_, i64>(0)?,
                    "author": row.get::<_, String>(1)?,
                    "content": row.get::<_, String>(2)?,
                    "created_at": row.get::<_, String>(3)?,
                    "likes": row.get::<_, i64>(4)?,
                }))
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|e| DatabaseError::QueryFailed(e))?);
        }
        Ok(result)
    }

    /// 新增留言, 返回新记录 id。
    pub fn add_echo(&self, author: &str, content: &str) -> Result<i64, DatabaseError> {
        let conn = self.get_connection()?;
        conn.execute(
            "INSERT INTO echoes (author, content, created_at, likes) VALUES (?1, ?2, ?3, 0)",
            rusqlite::params![author, content, chrono::Utc::now().to_rfc3339()],
        )
        .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(conn.last_insert_rowid())
    }

    /// 删除留言 (仅本地操作)。
    pub fn delete_echo(&self, id: i64) -> Result<bool, DatabaseError> {
        let conn = self.get_connection()?;
        let affected = conn
            .execute("DELETE FROM echoes WHERE id = ?1", [id])
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(affected > 0)
    }

    /// 点赞 / 取消点赞, 返回最新点赞数。
    pub fn like_echo(&self, id: i64, liked: bool) -> Result<i64, DatabaseError> {
        let conn = self.get_connection()?;
        conn.execute(
            "UPDATE echoes SET likes = MAX(0, likes + ?2) WHERE id = ?1",
            rusqlite::params![id, if liked { 1 } else { -1 }],
        )
        .map_err(|e| DatabaseError::QueryFailed(e))?;
        conn.query_row("SELECT likes FROM echoes WHERE id = ?1", [id], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|e| DatabaseError::QueryFailed(e))
    }

    pub fn get_all_versions(&self) -> Result<Vec<serde_json::Value>, DatabaseError> {
        let conn = self.get_connection()?;
        let mut stmt = conn
            .prepare("SELECT version_id, version_type, release_time, time, main_class, assets, java_version, server_jar, downloads_count, last_played, play_time, isolated, is_custom, created_at, updated_at, dependency_only, mod_loader, mod_loader_version, inherits_from, favorite, auto_join_server, auto_join_port, pre_launch_command, display_name FROM versions ORDER BY release_time DESC")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let versions_iter = stmt
            .query_map([], |row| {
                Ok(serde_json::json!({
                    "version_id": row.get::<_, String>(0)?,
                    "version_type": row.get::<_, String>(1)?,
                    "release_time": row.get::<_, String>(2)?,
                    "time": row.get::<_, String>(3)?,
                    "main_class": row.get::<_, Option<String>>(4)?,
                    "assets": row.get::<_, String>(5)?,
                    "java_version": row.get::<_, Option<String>>(6)?,
                    "server_jar": row.get::<_, bool>(7)?,
                    "downloads_count": row.get::<_, i64>(8)?,
                    "last_played": row.get::<_, Option<String>>(9)?,
                    "play_time": row.get::<_, i64>(10)?,
                    "isolated": row.get::<_, bool>(11)?,
                    "is_custom": row.get::<_, bool>(12)?,
                    "created_at": row.get::<_, String>(13)?,
                    "updated_at": row.get::<_, String>(14)?,
                    "dependency_only": row.get::<_, Option<bool>>(15)?.unwrap_or(false),
                    "mod_loader": row.get::<_, Option<String>>(16)?,
                    "mod_loader_version": row.get::<_, Option<String>>(17)?,
                    "inherits_from": row.get::<_, Option<String>>(18)?,
                    "favorite": row.get::<_, Option<bool>>(19)?.unwrap_or(false),
                    "auto_join_server": row.get::<_, Option<String>>(20)?,
                    "auto_join_port": row.get::<_, Option<i64>>(21)?,
                    "pre_launch_command": row.get::<_, Option<String>>(22)?,
                    "display_name": row.get::<_, Option<String>>(23)?,
                }))
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut versions = Vec::new();
        for version in versions_iter {
            versions.push(version.map_err(|e| DatabaseError::QueryFailed(e))?);
        }

        Ok(versions)
    }

    pub fn delete_version(&self, version_id: &str) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        conn.execute("DELETE FROM versions WHERE version_id = ?1", [version_id])
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }

    pub fn get_versions_inheriting(&self, parent_id: &str) -> Result<Vec<String>, DatabaseError> {
        let conn = self.get_connection()?;
        let mut stmt = conn
            .prepare("SELECT version_id FROM versions WHERE inherits_from = ?1")
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let rows = stmt
            .query_map([parent_id], |row| row.get::<_, String>(0))
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row.map_err(|e| DatabaseError::QueryFailed(e))?);
        }
        Ok(ids)
    }

    // Account management
    pub fn save_account(&self, account: &serde_json::Value) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().to_rfc3339();

        // DB-38 修复: 关键字段缺失时返回错误
        let account_type = account["account_type"].as_str().ok_or_else(|| {
            DatabaseError::ConnectionFailed("account.account_type 缺失或非字符串".to_string())
        })?;
        let username = account["username"].as_str().ok_or_else(|| {
            DatabaseError::ConnectionFailed("account.username 缺失或非字符串".to_string())
        })?;
        let uuid = account["uuid"].as_str().ok_or_else(|| {
            DatabaseError::ConnectionFailed("account.uuid 缺失或非字符串".to_string())
        })?;
        if uuid.is_empty() {
            return Err(DatabaseError::ConnectionFailed(
                "account.uuid 不能为空字符串".to_string(),
            ));
        }

        // DB-06 修复: 敏感 token 加密后再写入数据库
        let access_token_plain = account["access_token"].as_str();
        let refresh_token_plain = account["refresh_token"].as_str();
        let access_token_enc = match access_token_plain {
            Some(t) if !t.is_empty() => Some(secret::encrypt_token_auto(t).map_err(|e| {
                DatabaseError::ConnectionFailed(format!("access_token 加密失败: {}", e))
            })?),
            _ => None,
        };
        let refresh_token_enc = match refresh_token_plain {
            Some(t) if !t.is_empty() => Some(secret::encrypt_token_auto(t).map_err(|e| {
                DatabaseError::ConnectionFailed(format!("refresh_token 加密失败: {}", e))
            })?),
            _ => None,
        };

        // DB-02 修复: 使用 ON CONFLICT(uuid) DO UPDATE 替代 INSERT OR REPLACE,
        // 保留原 id 与 created_at, 避免外键引用悬空.
        conn.execute(
            "INSERT INTO accounts
            (account_type, username, uuid, access_token, refresh_token,
             profile_id, profile_name, skin_url, is_selected, last_login, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            ON CONFLICT(uuid) DO UPDATE SET
                account_type = excluded.account_type,
                username = excluded.username,
                access_token = COALESCE(excluded.access_token, accounts.access_token),
                refresh_token = COALESCE(excluded.refresh_token, accounts.refresh_token),
                profile_id = COALESCE(excluded.profile_id, accounts.profile_id),
                profile_name = COALESCE(excluded.profile_name, accounts.profile_name),
                skin_url = COALESCE(excluded.skin_url, accounts.skin_url),
                is_selected = excluded.is_selected,
                last_login = excluded.last_login,
                updated_at = excluded.updated_at
                -- id 与 created_at 保留原值
            ",
            rusqlite::params![
                account_type,
                username,
                uuid,
                access_token_enc,
                refresh_token_enc,
                account["profile_id"].as_str(),
                account["profile_name"].as_str(),
                account["skin_url"].as_str(),
                account["is_selected"].as_bool().unwrap_or(false),
                account["last_login"].as_str(),
                now,
                now,
            ],
        )
        .map_err(|e| DatabaseError::QueryFailed(e))?;

        Ok(())
    }

    pub fn get_all_accounts(&self) -> Result<Vec<serde_json::Value>, DatabaseError> {
        let conn = self.get_connection()?;
        let mut stmt = conn
            .prepare("SELECT id, account_type, username, uuid, profile_name, skin_url, is_selected, last_login, created_at FROM accounts ORDER BY created_at DESC")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let accounts_iter = stmt
            .query_map([], |row| {
                Ok(serde_json::json!({
                    "id": row.get::<_, i64>(0)?,
                    "account_type": row.get::<_, String>(1)?,
                    "username": row.get::<_, String>(2)?,
                    "uuid": row.get::<_, String>(3)?,
                    "profile_name": row.get::<_, Option<String>>(4)?,
                    "skin_url": row.get::<_, Option<String>>(5)?,
                    "is_selected": row.get::<_, bool>(6)?,
                    "last_login": row.get::<_, Option<String>>(7)?,
                    "created_at": row.get::<_, String>(8)?,
                }))
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut accounts = Vec::new();
        for account in accounts_iter {
            accounts.push(account.map_err(|e| DatabaseError::QueryFailed(e))?);
        }

        Ok(accounts)
    }

    pub fn delete_account(&self, uuid: &str) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        // UUID 大小写不敏感: 历史记录可能存的是大写形式, 用精确匹配会删不掉
        conn.execute("DELETE FROM accounts WHERE lower(uuid) = lower(?1)", [uuid])
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }

    /// 统计旧版残留在 accounts 表里的微软/摩江账号行数。
    /// 这些行没有令牌, 凭据早已搬到 ms_accounts.json, 留着只会被当成"幽灵账号"。
    pub fn count_legacy_official_accounts(&self) -> Result<usize, DatabaseError> {
        let conn = self.get_connection()?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM accounts WHERE lower(account_type) IN ('microsoft', 'mojang')",
                [],
                |row| row.get(0),
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(count.max(0) as usize)
    }

    /// 清理旧版残留的微软/摩江账号行，返回实际删除条数。
    pub fn purge_legacy_official_accounts(&self) -> Result<usize, DatabaseError> {
        let conn = self.get_connection()?;
        let deleted = conn
            .execute(
                "DELETE FROM accounts WHERE lower(account_type) IN ('microsoft', 'mojang')",
                [],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(deleted)
    }

    // Mod management
    pub fn save_mod(&self, mod_data: &serde_json::Value) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().to_rfc3339();

        // DB-38 修复: 关键字段缺失时返回错误
        let instance_id = mod_data["instance_id"].as_str().ok_or_else(|| {
            DatabaseError::ConnectionFailed("mod.instance_id 缺失或非字符串".to_string())
        })?;
        let mod_id = mod_data["mod_id"].as_str().ok_or_else(|| {
            DatabaseError::ConnectionFailed("mod.mod_id 缺失或非字符串".to_string())
        })?;
        if mod_id.is_empty() {
            return Err(DatabaseError::ConnectionFailed(
                "mod_id 不能为空字符串".to_string(),
            ));
        }
        let file_name = mod_data["file_name"].as_str().ok_or_else(|| {
            DatabaseError::ConnectionFailed("mod.file_name 缺失或非字符串".to_string())
        })?;

        // DB-03 修复: 使用 ON CONFLICT(instance_id, mod_id) DO UPDATE 替代 INSERT OR REPLACE,
        // 需配合 (instance_id, mod_id) 唯一索引 (DB-18 修复中添加).
        conn.execute(
            "INSERT INTO mods
            (instance_id, mod_id, file_name, display_name, version,
             authors, description, file_size, enabled, installed_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(instance_id, mod_id) DO UPDATE SET
                file_name = excluded.file_name,
                display_name = COALESCE(excluded.display_name, mods.display_name),
                version = COALESCE(excluded.version, mods.version),
                authors = COALESCE(excluded.authors, mods.authors),
                description = COALESCE(excluded.description, mods.description),
                file_size = excluded.file_size,
                enabled = excluded.enabled,
                updated_at = excluded.updated_at
            ",
            rusqlite::params![
                instance_id,
                mod_id,
                file_name,
                mod_data["display_name"].as_str(),
                mod_data["version"].as_str(),
                mod_data["authors"].as_str(),
                mod_data["description"].as_str(),
                mod_data["file_size"].as_i64().unwrap_or(0),
                mod_data["enabled"].as_bool().unwrap_or(true),
                now,
                now,
            ],
        )
        .map_err(|e| DatabaseError::QueryFailed(e))?;

        Ok(())
    }

    pub fn get_all_mods(&self) -> Result<Vec<serde_json::Value>, DatabaseError> {
        let conn = self.get_connection()?;
        let mut stmt = conn
            .prepare("SELECT instance_id, mod_id, file_name, display_name, version, authors, description, file_size, enabled, installed_at, updated_at, mod_loader, platform, project_id, version_id, internal_mod_id, source_path, logo_url FROM mods ORDER BY installed_at DESC")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mods_iter = stmt
            .query_map([], |row| {
                Ok(serde_json::json!({
                    "instance_id": row.get::<_, String>(0)?,
                    "mod_id": row.get::<_, String>(1)?,
                    "file_name": row.get::<_, String>(2)?,
                    "display_name": row.get::<_, Option<String>>(3)?,
                    "version": row.get::<_, Option<String>>(4)?,
                    "authors": row.get::<_, Option<String>>(5)?,
                    "description": row.get::<_, Option<String>>(6)?,
                    "file_size": row.get::<_, i64>(7)?,
                    "enabled": row.get::<_, bool>(8)?,
                    "installed_at": row.get::<_, String>(9)?,
                    "updated_at": row.get::<_, String>(10)?,
                    "mod_loader": row.get::<_, Option<String>>(11)?,
                    "platform": row.get::<_, Option<String>>(12)?,
                    "project_id": row.get::<_, Option<String>>(13)?,
                    "version_id": row.get::<_, Option<String>>(14)?,
                    "internal_mod_id": row.get::<_, Option<String>>(15)?,
                    "source_path": row.get::<_, Option<String>>(16)?,
                    "logo_url": row.get::<_, Option<String>>(17)?,
                }))
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut mods = Vec::new();
        for mod_item in mods_iter {
            mods.push(mod_item.map_err(|e| DatabaseError::QueryFailed(e))?);
        }

        Ok(mods)
    }

    /// 删除某个实例下的全部模组记录 (删除版本时调用, 避免重新安装同 ID 版本后继承旧模组)
    pub fn delete_mods_by_instance(&self, instance_id: &str) -> Result<usize, DatabaseError> {
        let conn = self.get_connection()?;
        let affected = conn
            .execute(
                "DELETE FROM mods WHERE instance_id = ?1",
                rusqlite::params![instance_id],
            )
            .map_err(DatabaseError::QueryFailed)?;
        Ok(affected)
    }

    /// 删除某个实例下的全部模组预设记录
    pub fn delete_mod_presets_by_instance(
        &self,
        instance_id: &str,
    ) -> Result<usize, DatabaseError> {
        let conn = self.get_connection()?;
        let affected = conn
            .execute(
                "DELETE FROM mod_presets WHERE instance_id = ?1",
                rusqlite::params![instance_id],
            )
            .map_err(DatabaseError::QueryFailed)?;
        Ok(affected)
    }

    pub fn delete_mod(&self, instance_id: &str, mod_id: &str) -> Result<(), DatabaseError> {
        // DB-19 修复: 必须同时限定 instance_id, 否则按 mod_id 删除会跨实例误删.
        let conn = self.get_connection()?;
        let affected = conn
            .execute(
                "DELETE FROM mods WHERE instance_id = ?1 AND mod_id = ?2",
                rusqlite::params![instance_id, mod_id],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        if affected == 0 {
            warn!(
                "未找到要删除的模组: instance={}, mod={}",
                instance_id, mod_id
            );
        }
        Ok(())
    }

    /// 兼容旧调用: 不传 instance_id 时, 按 mod_id 删除所有实例 (已废弃, 仅用于过渡)
    #[deprecated(note = "请使用 delete_mod(instance_id, mod_id)")]
    pub fn delete_mod_all_instances(&self, mod_id: &str) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        conn.execute("DELETE FROM mods WHERE mod_id = ?1", [mod_id])
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }

    pub fn update_mod_status(
        &self,
        instance_id: &str,
        mod_id: &str,
        enabled: bool,
    ) -> Result<(), DatabaseError> {
        // DB-20 修复: 必须同时限定 instance_id, 否则按 mod_id 更新会跨实例误改.
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().to_rfc3339();
        let affected = conn
            .execute(
                "UPDATE mods SET enabled = ?1, updated_at = ?2
             WHERE instance_id = ?3 AND mod_id = ?4",
                rusqlite::params![enabled, now, instance_id, mod_id],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        if affected == 0 {
            return Err(DatabaseError::NotFound);
        }
        Ok(())
    }

    /// DB-08 修复: 保存模组冲突记录时, 规范化 (mod1_id, mod2_id) 字典序,
    /// 配合 mod_conflicts 表的 UNIQUE(mod1_id, mod2_id) 约束避免重复记录.
    pub fn save_mod_conflict(
        &self,
        mod_a: &str,
        mod_b: &str,
        conflict_type: &str,
        desc: Option<&str>,
    ) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        // 规范化: 让 (mod1_id, mod2_id) 始终保持字典序
        let (mod1, mod2) = if mod_a <= mod_b {
            (mod_a, mod_b)
        } else {
            (mod_b, mod_a)
        };
        let now = chrono::Utc::now().to_rfc3339();

        conn.execute(
            "INSERT INTO mod_conflicts (mod1_id, mod2_id, conflict_type, description, detected_at, resolved, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, FALSE, ?6)
             ON CONFLICT(mod1_id, mod2_id) DO UPDATE SET
                 conflict_type = excluded.conflict_type,
                 description = COALESCE(excluded.description, mod_conflicts.description),
                 detected_at = excluded.detected_at,
                 resolved = FALSE",
            rusqlite::params![mod1, mod2, conflict_type, desc, now, now],
        ).map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }

    // Settings management
    pub fn save_setting(
        &self,
        key: &str,
        value: &str,
        value_type: &str,
    ) -> Result<(), DatabaseError> {
        // DB-12 修复: 使用 ON CONFLICT DO UPDATE, 不更新 created_at, 避免 REPLACE 重置创建时间.
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().to_rfc3339();

        conn.execute(
            "INSERT INTO settings (key, value, value_type, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(key) DO UPDATE SET
                 value = excluded.value,
                 value_type = excluded.value_type,
                 updated_at = excluded.updated_at
                 -- created_at 保留原值, 不更新
            ",
            rusqlite::params![key, value, value_type, now],
        )
        .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<(String, String)>, DatabaseError> {
        let conn = self.get_connection()?;
        let mut stmt = conn
            .prepare("SELECT value, value_type FROM settings WHERE key = ?1")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut rows = stmt
            .query([key])
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        if let Some(row) = rows.next().map_err(|e| DatabaseError::QueryFailed(e))? {
            let value: String = row.get(0).map_err(|e| DatabaseError::QueryFailed(e))?;
            let value_type: String = row.get(1).map_err(|e| DatabaseError::QueryFailed(e))?;
            Ok(Some((value, value_type)))
        } else {
            Ok(None)
        }
    }

    pub fn get_all_settings(&self) -> Result<serde_json::Value, DatabaseError> {
        // DB-15 修复: 显式解析为 i64 防止 i32 溢出, 失败时记录日志而非静默回退.
        let conn = self.get_connection()?;
        let mut stmt = conn
            .prepare("SELECT key, value, value_type FROM settings")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let settings_iter = stmt
            .query_map([], |row| {
                let key: String = row.get(0)?;
                let value: String = row.get(1)?;
                let value_type: String = row.get(2)?;
                Ok((key, value, value_type))
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut settings = serde_json::Map::new();
        for setting in settings_iter {
            let (key, value, value_type) = setting.map_err(|e| DatabaseError::QueryFailed(e))?;
            let parsed_value = match value_type.as_str() {
                "int" => {
                    let v: i64 = value.parse().unwrap_or_else(|e| {
                        warn!(
                            "设置项 {} 的整数解析失败: {} (原始值: {}), 回退为 0",
                            key, e, value
                        );
                        0
                    });
                    serde_json::Value::Number(v.into())
                }
                "float" => {
                    let v: f64 = value.parse().unwrap_or_else(|e| {
                        warn!(
                            "设置项 {} 的浮点解析失败: {} (原始值: {}), 回退为 0.0",
                            key, e, value
                        );
                        0.0
                    });
                    serde_json::Number::from_f64(v)
                        .map(serde_json::Value::Number)
                        .unwrap_or(serde_json::Value::Null)
                }
                "bool" => serde_json::Value::Bool(value == "true"),
                _ => serde_json::Value::String(value),
            };
            settings.insert(key, parsed_value);
        }

        Ok(serde_json::Value::Object(settings))
    }

    // Cache management
    pub fn set_cache(&self, key: &str, value: &str, ttl_seconds: i64) -> Result<(), DatabaseError> {
        // DB-10/DB-12 修复: 使用 INTEGER epoch 存储时间戳, 避免字符串字典序比较的时区陷阱;
        // 同时使用 ON CONFLICT DO UPDATE 保留 created_at 不被重置.
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().timestamp();
        let expires_at = now + ttl_seconds;

        conn.execute(
            "INSERT INTO cache (key, value, expires_at, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO UPDATE SET
                 value = excluded.value,
                 expires_at = excluded.expires_at,
                 created_at = excluded.created_at",
            rusqlite::params![key, value, expires_at, now],
        )
        .map_err(|e| DatabaseError::QueryFailed(e))?;
        Ok(())
    }

    pub fn get_cache(&self, key: &str) -> Result<Option<String>, DatabaseError> {
        // DB-10 修复: 使用 Unix epoch 整数比较, 避免时区问题.
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().timestamp();
        let mut stmt = conn
            .prepare("SELECT value FROM cache WHERE key = ?1 AND expires_at > ?2")
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let mut rows = stmt
            .query(rusqlite::params![key, now])
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        if let Some(row) = rows.next().map_err(|e| DatabaseError::QueryFailed(e))? {
            let value: String = row.get(0).map_err(|e| DatabaseError::QueryFailed(e))?;
            Ok(Some(value))
        } else {
            Ok(None)
        }
    }

    pub fn clear_expired_cache(&self) -> Result<usize, DatabaseError> {
        // DB-10 修复: 使用 Unix epoch 整数比较.
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().timestamp();
        let affected = conn
            .execute("DELETE FROM cache WHERE expires_at <= ?1", [now])
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        info!("清理了 {} 个过期缓存", affected);
        Ok(affected)
    }

    // Launch history
    pub fn save_launch_history(
        &self,
        history: &serde_json::Value,
    ) -> Result<LaunchHistoryId, DatabaseError> {
        // DB-17 修复: INSERT 时显式置 end_time = NULL, 返回记录 id 供后续 update 使用.
        // DB-38 修复: instance_id / status 为关键字段, 缺失时返回错误.
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().to_rfc3339();

        let instance_id = history["instance_id"].as_str().ok_or_else(|| {
            DatabaseError::ConnectionFailed("history.instance_id 缺失或非字符串".to_string())
        })?;
        let status = history["status"].as_str().ok_or_else(|| {
            DatabaseError::ConnectionFailed("history.status 缺失或非字符串".to_string())
        })?;

        conn.execute(
            "INSERT INTO launch_history
            (instance_id, account_id, java_path, max_memory, min_memory, jvm_args, game_args, status, exit_code, start_time, end_time, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, ?11)",
            rusqlite::params![
                instance_id,
                history["account_id"].as_i64(),
                history["java_path"].as_str(),
                history["max_memory"].as_i64().unwrap_or(0),
                history["min_memory"].as_i64().unwrap_or(0),
                history["jvm_args"].as_str(),
                history["game_args"].as_str(),
                status,
                history["exit_code"].as_i64(),
                history["start_time"].as_str().unwrap_or(&now),
                now,
            ],
        ).map_err(|e| DatabaseError::QueryFailed(e))?;

        Ok(conn.last_insert_rowid())
    }

    /// DB-17 修复: 按记录 id 更新 end_time / status / exit_code.
    pub fn update_launch_history_end(
        &self,
        id: LaunchHistoryId,
        status: &str,
        exit_code: Option<i64>,
    ) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().to_rfc3339();
        let affected = conn
            .execute(
                "UPDATE launch_history SET
                end_time = ?1,
                status = ?2,
                exit_code = ?3
             WHERE id = ?4",
                rusqlite::params![now, status, exit_code, id],
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        if affected == 0 {
            return Err(DatabaseError::NotFound);
        }
        Ok(())
    }

    /// DB-34 修复: 按账户查询启动历史, 走 idx_launch_history_account 索引.
    pub fn get_launch_history_by_account(
        &self,
        account_id: i64,
        limit: i64,
    ) -> Result<Vec<serde_json::Value>, DatabaseError> {
        let conn = self.get_connection()?;
        let mut stmt = conn
            .prepare("SELECT instance_id, account_id, java_path, max_memory, min_memory, status, exit_code, start_time, end_time, created_at
                      FROM launch_history
                      WHERE account_id = ?1
                      ORDER BY start_time DESC
                      LIMIT ?2")
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let history_iter = stmt
            .query_map(rusqlite::params![account_id, limit], |row| {
                Ok(serde_json::json!({
                    "instance_id": row.get::<_, String>(0)?,
                    "account_id": row.get::<_, Option<i64>>(1)?,
                    "java_path": row.get::<_, Option<String>>(2)?,
                    "max_memory": row.get::<_, i64>(3)?,
                    "min_memory": row.get::<_, i64>(4)?,
                    "status": row.get::<_, String>(5)?,
                    "exit_code": row.get::<_, Option<i64>>(6)?,
                    "start_time": row.get::<_, String>(7)?,
                    "end_time": row.get::<_, Option<String>>(8)?,
                    "created_at": row.get::<_, String>(9)?,
                }))
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let mut history = Vec::new();
        for entry in history_iter {
            history.push(entry.map_err(|e| DatabaseError::QueryFailed(e))?);
        }
        Ok(history)
    }

    pub fn get_launch_history(&self, limit: i64) -> Result<Vec<serde_json::Value>, DatabaseError> {
        let conn = self.get_connection()?;
        let mut stmt = conn
            .prepare("SELECT instance_id, account_id, java_path, max_memory, min_memory, status, exit_code, start_time, end_time, created_at FROM launch_history ORDER BY start_time DESC LIMIT ?1")
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let history_iter = stmt
            .query_map([limit], |row| {
                Ok(serde_json::json!({
                    "instance_id": row.get::<_, String>(0)?,
                    "account_id": row.get::<_, Option<i64>>(1)?,
                    "java_path": row.get::<_, Option<String>>(2)?,
                    "max_memory": row.get::<_, i64>(3)?,
                    "min_memory": row.get::<_, i64>(4)?,
                    "status": row.get::<_, String>(5)?,
                    "exit_code": row.get::<_, Option<i64>>(6)?,
                    "start_time": row.get::<_, String>(7)?,
                    "end_time": row.get::<_, Option<String>>(8)?,
                    "created_at": row.get::<_, String>(9)?,
                }))
            })
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        let mut history = Vec::new();
        for entry in history_iter {
            history.push(entry.map_err(|e| DatabaseError::QueryFailed(e))?);
        }

        Ok(history)
    }

    // Database stats
    pub fn get_stats(&self) -> Result<DatabaseStats, DatabaseError> {
        // DB-36 修复: file_size 计入 WAL/SHM 文件, query_row 返回 i64 需显式转换.
        let conn = self.get_connection()?;

        let total_versions: i64 = conn
            .query_row("SELECT COUNT(*) FROM versions", [], |row| row.get(0))
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let total_accounts: i64 = conn
            .query_row("SELECT COUNT(*) FROM accounts", [], |row| row.get(0))
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let total_mods: i64 = conn
            .query_row("SELECT COUNT(*) FROM mods", [], |row| row.get(0))
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let total_resource_packs: i64 = conn
            .query_row("SELECT COUNT(*) FROM resourcepacks", [], |row| row.get(0))
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        let total_launch_history: i64 = conn
            .query_row("SELECT COUNT(*) FROM launch_history", [], |row| row.get(0))
            .map_err(|e| DatabaseError::QueryFailed(e))?;

        // 统计主数据库 + WAL + SHM 文件总大小
        let file_size = self.compute_total_db_size();

        Ok(DatabaseStats {
            total_versions: total_versions as usize,
            total_accounts: total_accounts as usize,
            total_mods: total_mods as usize,
            total_resource_packs: total_resource_packs as usize,
            total_launch_history: total_launch_history as usize,
            file_size,
        })
    }

    /// DB-36 修复: 计算数据库相关文件总大小 (主库 + WAL + SHM).
    fn compute_total_db_size(&self) -> u64 {
        let mut total = 0u64;
        // 主数据库文件
        if let Ok(meta) = std::fs::metadata(&self.db_path) {
            total += meta.len();
        }
        // WAL 文件
        let wal_path = self.db_path.with_extension("db-wal");
        if let Ok(meta) = std::fs::metadata(&wal_path) {
            total += meta.len();
        }
        // SHM 文件
        let shm_path = self.db_path.with_extension("db-shm");
        if let Ok(meta) = std::fs::metadata(&shm_path) {
            total += meta.len();
        }
        total
    }

    // Backup
    /// DB-11/DB-22/DB-30/DB-32 修复:
    /// - 先创建父目录再 canonicalize, 避免父目录不存在导致规范化失败 (DB-11)
    /// - 严格白名单只校验文件名部分, 不允许 `:` `\\` 等危险字符 (DB-22)
    /// - file_name 用 ok_or_else 处理 None, 拒绝以 `/` 或 `..` 结尾的路径 (DB-30)
    /// - 使用 SQLite Online Backup API 步进式拷贝, 避免长期持有写锁阻塞其他命令 (DB-32)
    pub fn backup(&self, backup_path: &PathBuf) -> Result<(), DatabaseError> {
        if !self.is_initialized() {
            return Err(DatabaseError::NotInitialized);
        }

        // 前置校验: 必须有文件名 (DB-30)
        if backup_path
            .file_name()
            .map(|n| n.is_empty())
            .unwrap_or(true)
        {
            return Err(DatabaseError::ConnectionFailed(format!(
                "备份路径无有效文件名: {:?}",
                backup_path
            )));
        }

        // 1. 先确保父目录存在 (DB-11 修复: 顺序颠倒会导致 canonicalize 失败)
        if let Some(parent) = backup_path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| DatabaseError::ConnectionFailed(e.to_string()))?;
            }
        }

        // 2. 父目录存在后再 canonicalize (此时不会因父目录不存在而失败)
        let canonical = backup_path
            .canonicalize()
            .or_else(|_| {
                // 文件本身不存在时, 规范化父目录再拼接文件名
                if let Some(parent) = backup_path.parent() {
                    let canon_parent = parent.canonicalize()?;
                    Ok(canon_parent.join(backup_path.file_name().ok_or_else(|| {
                        std::io::Error::new(std::io::ErrorKind::InvalidInput, "备份路径无文件名")
                    })?))
                } else {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "备份路径无父目录",
                    ))
                }
            })
            .map_err(|e| DatabaseError::ConnectionFailed(format!("路径规范化失败: {}", e)))?;

        // 3. 严格白名单: 仅允许字母、数字、下划线、连字符、点、空格 (DB-22 修复)
        //    canonicalize 后路径分隔符与盘符由 OS 处理, 此处只校验文件名部分.
        let file_name = canonical.file_name().ok_or_else(|| {
            DatabaseError::ConnectionFailed(
                "备份路径无有效文件名 (可能以 / 或 .. 结尾)".to_string(),
            )
        })?;
        let file_name_str = file_name.to_string_lossy();
        if file_name_str.is_empty() {
            return Err(DatabaseError::ConnectionFailed(
                "备份文件名为空".to_string(),
            ));
        }
        let safe_chars =
            |c: char| c.is_alphanumeric() || c == '_' || c == '-' || c == '.' || c == ' ';
        if !file_name_str.chars().all(safe_chars) {
            return Err(DatabaseError::ConnectionFailed(format!(
                "备份文件名包含不安全字符: {:?}",
                file_name_str
            )));
        }

        // 4. 关键防注入: VACUUM INTO 不支持参数绑定, 必须严格转义单引号并拒绝 null 字节
        let path_str = canonical.to_string_lossy();
        if path_str.contains('\0') {
            return Err(DatabaseError::ConnectionFailed(
                "路径包含 null 字节".to_string(),
            ));
        }

        let conn = self.get_connection()?;

        // 如果备份文件已存在, 先删除 (VACUUM INTO 不会覆盖已存在文件)
        if canonical.exists() {
            std::fs::remove_file(&canonical)
                .map_err(|e| DatabaseError::ConnectionFailed(e.to_string()))?;
        }

        // 5. DB-32 修复: 优先使用 Online Backup API 步进式拷贝, 让出主库锁.
        //    若目标连接打开失败则回退到 VACUUM INTO.
        if let Ok(mut dst) = rusqlite::Connection::open(&canonical) {
            let backup_result = rusqlite::backup::Backup::new(conn, &mut dst).and_then(|backup| {
                let mut backup = backup;
                loop {
                    match backup.step(100) {
                        Ok(rusqlite::backup::StepResult::Done) => break,
                        Ok(rusqlite::backup::StepResult::More) => {
                            // 短暂让出, 允许其他命令访问主库
                            std::thread::sleep(std::time::Duration::from_millis(1));
                        }
                        Ok(_) => {
                            // StepResult 非穷尽, 其他状态当作 More 处理
                            std::thread::sleep(std::time::Duration::from_millis(1));
                        }
                        Err(e) => return Err(e),
                    }
                }
                Ok(())
            });
            if let Err(e) = backup_result {
                return Err(DatabaseError::ConnectionFailed(format!(
                    "备份步进失败: {}",
                    e
                )));
            }
            info!("数据库备份成功 (Online Backup): {:?}", canonical);
            return Ok(());
        }

        // 回退方案: VACUUM INTO (原子操作, 适合小型数据库)
        let escaped_path = path_str.replace('\'', "''");
        let sql = format!("VACUUM INTO '{}'", escaped_path);
        conn.execute_batch(&sql)
            .map_err(|e| DatabaseError::ConnectionFailed(format!("VACUUM INTO 失败: {}", e)))?;

        info!("数据库备份成功 (VACUUM INTO): {:?}", canonical);
        Ok(())
    }

    /// DB-35 修复: 从备份文件恢复数据库.
    /// 调用前必须确保没有其他连接在使用主数据库.
    pub fn restore_from_backup(&mut self, backup_path: &PathBuf) -> Result<(), DatabaseError> {
        if !backup_path.exists() {
            return Err(DatabaseError::ConnectionFailed(format!(
                "备份文件不存在: {:?}",
                backup_path
            )));
        }

        // 1. 关闭当前连接, 释放主数据库文件锁
        if let Some(conn) = self.conn.take() {
            if let Err((_conn, e)) = conn.close() {
                self.conn = Some(_conn);
                return Err(DatabaseError::ConnectionFailed(format!(
                    "关闭当前连接失败, 无法恢复: {}",
                    e
                )));
            }
        }

        // 2. 用备份文件覆盖主数据库 (先备份当前主库, 防止恢复失败丢数据)
        let main_path = self.db_path.clone();
        let temp_backup = main_path.with_extension("db.pre_restore");
        if main_path.exists() {
            std::fs::rename(&main_path, &temp_backup).map_err(|e| {
                DatabaseError::ConnectionFailed(format!("重命名当前数据库失败: {}", e))
            })?;
        }

        // 3. 复制备份文件到主数据库路径
        std::fs::copy(backup_path, &main_path).map_err(|e| {
            // 恢复失败, 回滚
            if temp_backup.exists() {
                let _ = std::fs::rename(&temp_backup, &main_path);
            }
            DatabaseError::ConnectionFailed(format!("恢复失败: {}", e))
        })?;

        // 4. 删除 WAL 和 SHM 文件 (避免旧 WAL 干扰)
        let wal_path = main_path.with_extension("db-wal");
        let shm_path = main_path.with_extension("db-shm");
        let _ = std::fs::remove_file(&wal_path);
        let _ = std::fs::remove_file(&shm_path);

        // 5. 清理临时备份
        if temp_backup.exists() {
            let _ = std::fs::remove_file(&temp_backup);
        }

        // 6. 重新初始化连接
        self.initialize()?;
        info!("数据库从备份恢复成功: {:?}", backup_path);
        Ok(())
    }

    // Create test data
    pub fn create_test_data(&self) -> Result<(), DatabaseError> {
        let conn = self.get_connection()?;
        let now = chrono::Utc::now().to_rfc3339();

        // Insert test versions
        let test_versions = vec![
            (
                "1.20.1",
                "release",
                "net.minecraft.client.main.Main",
                "2023-08-04T15:34:39+00:00",
                false,
                0,
                false,
            ),
            (
                "1.19.4",
                "release",
                "net.minecraft.client.main.Main",
                "2023-03-14T15:00:00+00:00",
                false,
                0,
                false,
            ),
            (
                "1.18.2",
                "release",
                "net.minecraft.client.main.Main",
                "2022-02-28T15:00:00+00:00",
                false,
                0,
                false,
            ),
            (
                "24w14a",
                "snapshot",
                "net.minecraft.client.main.Main",
                "2024-04-03T15:00:00+00:00",
                false,
                0,
                false,
            ),
        ];

        for (
            version_id,
            version_type,
            main_class,
            release_time,
            server_jar,
            downloads,
            is_custom,
        ) in test_versions
        {
            conn.execute(
                "INSERT OR IGNORE INTO versions (
                    version_id, version_type, release_time, time, 
                    main_class, assets, java_version, server_jar, 
                    downloads_count, last_played, play_time, is_custom, 
                    created_at, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                (
                    version_id,
                    version_type,
                    release_time,
                    &now,
                    Some(main_class),
                    &version_id,
                    Some("17"),
                    server_jar,
                    downloads,
                    None::<String>,
                    0,
                    is_custom,
                    &now,
                    &now,
                ),
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        }

        // Insert test accounts
        let test_accounts = vec![
            ("00000000-0000-0000-0000-000000000001", "Steve", "microsoft"),
            ("00000000-0000-0000-0000-000000000002", "Alex", "microsoft"),
        ];

        for (uuid, username, account_type) in test_accounts {
            conn.execute(
                "INSERT OR IGNORE INTO accounts (
                    uuid, username, account_type, access_token, 
                    refresh_token, profile_id, profile_name, skin_url, 
                    is_selected, last_login, created_at, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                (
                    uuid,
                    username,
                    account_type,
                    None::<String>,
                    None::<String>,
                    None::<String>,
                    None::<String>,
                    None::<String>,
                    false,
                    None::<String>,
                    &now,
                    &now,
                ),
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        }

        // Insert test mods
        let test_mods = vec![
            (
                "fabric-api-0.91.0+1.20.1.jar",
                "Fabric API",
                "0.91.0+1.20.1",
                "1.20.1",
                "fabric",
                true,
                "https://files.zestytoyou.com/fabric-api.jar",
            ),
            (
                "sodium-fabric-0.5.10+mc1.20.1.jar",
                "Sodium",
                "0.5.10+mc1.20.1",
                "1.20.1",
                "fabric",
                true,
                "https://files.zestytoyou.com/sodium.jar",
            ),
            (
                "jei-1.20.1-fabric-15.10.0.129.jar",
                "JEI",
                "15.10.0.129",
                "1.20.1",
                "fabric",
                true,
                "https://files.zestytoyou.com/jei.jar",
            ),
        ];

        for (i, (filename, name, version, _game_version, _mod_loader, enabled, _download_url)) in
            test_mods.into_iter().enumerate()
        {
            let mod_id = format!("mod_test_{}", i);
            let file_size = 1000000;
            let instance_id = "global";

            // DB-31 修复: 使用 ON CONFLICT(instance_id, mod_id) DO UPDATE 替代 INSERT OR IGNORE,
            // 配合 v3 迁移添加的 idx_mods_instance_mod_unique 唯一索引.
            conn.execute(
                "INSERT INTO mods (
                    instance_id, mod_id, file_name, display_name,
                    version, file_size, enabled, installed_at, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                ON CONFLICT(instance_id, mod_id) DO UPDATE SET
                    file_name = excluded.file_name,
                    display_name = excluded.display_name,
                    version = excluded.version,
                    file_size = excluded.file_size,
                    enabled = excluded.enabled,
                    updated_at = excluded.updated_at",
                (
                    instance_id,
                    &mod_id,
                    filename,
                    Some(name),
                    Some(version),
                    file_size,
                    enabled,
                    &now,
                    &now,
                ),
            )
            .map_err(|e| DatabaseError::QueryFailed(e))?;
        }

        info!("测试数据创建成功");
        Ok(())
    }

    // Close
    /// DB-24 修复: close() 可重入且幂等, 仅在真正关闭时打印日志.
    /// 关闭失败时把连接放回, 避免 Drop 时再次尝试导致重复日志.
    pub fn close(&mut self) {
        if let Some(conn) = self.conn.take() {
            if let Err((_conn, e)) = conn.close() {
                error!("关闭数据库连接失败: {}", e);
                // 关闭失败时, 把连接放回, 避免泄漏 (Drop 会再次尝试)
                self.conn = Some(_conn);
            } else {
                info!("数据库连接已关闭");
            }
        }
        // conn 为 None 时不打印任何日志 (幂等)
    }
}

impl Drop for DatabaseManager {
    fn drop(&mut self) {
        // DB-24 修复: Drop 时静默调用 close, 不重复打印日志
        if self.conn.is_some() {
            if let Err((_conn, e)) = self.conn.take().unwrap().close() {
                error!("Drop 时关闭数据库连接失败: {}", e);
            }
        }
    }
}

#[cfg(test)]
mod account_privacy_tests {
    use super::DatabaseManager;

    #[test]
    fn get_all_accounts_never_returns_token_columns() {
        let dir = std::env::temp_dir().join(format!(
            "zty-db-privacy-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut db = DatabaseManager::new(dir.clone());
        db.initialize().unwrap();
        {
            let conn = db.get_connection().unwrap();
            conn.execute(
                "INSERT INTO accounts (account_type, username, uuid, access_token, refresh_token, profile_name, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![
                    "microsoft",
                    "tester",
                    "00000000-0000-0000-0000-000000000001",
                    "secret-access-token",
                    "secret-refresh-token",
                    "tester",
                    "2026-01-01T00:00:00Z",
                    "2026-01-01T00:00:00Z",
                ],
            )
            .unwrap();
        }
        let accounts = db.get_all_accounts().unwrap();
        assert_eq!(accounts.len(), 1);
        let object = accounts[0].as_object().unwrap();
        assert!(!object.contains_key("access_token"));
        assert!(!object.contains_key("refresh_token"));
        let serialized = accounts[0].to_string();
        assert!(!serialized.contains("secret-access-token"));
        assert!(!serialized.contains("secret-refresh-token"));
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
