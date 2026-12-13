//! 数据库 Schema 迁移系统
//!
//! 实现 DB-04 / DB-05 / DB-13 / DB-14 / DB-18 / DB-21 / DB-23 / DB-25 / DB-26 /
//! DB-27 / DB-28 / DB-29 / DB-33 / DB-34 / DB-37 等迁移相关 bug 的修复.
//!
//! 设计要点:
//! - `create_tables` 仅创建 `schema_version` 元表, 业务表全部由迁移脚本管理 (DB-04/DB-05)
//! - PRAGMA foreign_keys 在连接初始化时事务外执行 (DB-14)
//! - 降级场景拒绝运行 (DB-23)
//! - 迁移前自动备份 (毫秒级时间戳 DB-27)
//! - ALTER TABLE 幂等化 (按分号分割 DB-25, 解析支持引号 DB-33, 白名单校验 DB-26)
//! - 外键约束显式声明 (DB-13)
//! - 双向冲突规范化 (DB-08), 时间格式统一 RFC3339 (DB-21)
//! - 唯一约束 (DB-18), 索引补建 (DB-34)
//! - 旧备份按修改时间清理 (DB-37)

use rusqlite::Connection;
use std::path::Path;
use tracing::{error, info, warn};

/// 当前代码支持的 schema 版本
pub const CURRENT_SCHEMA_VERSION: i64 = 16;

/// 保留的迁移备份数量上限
const MAX_MIGRATION_BACKUPS: usize = 10;

/// 迁移脚本定义
struct MigrationScript {
    version: i64,
    description: &'static str,
    sql: &'static str,
}

/// 获取所有迁移脚本 (按版本升序)
fn get_migration_scripts() -> Vec<MigrationScript> {
    vec![
        MigrationScript {
            version: 1,
            description: "初始表结构 (v1_init_tables)",
            sql: V1_INIT_TABLES,
        },
        MigrationScript {
            version: 2,
            description: "修正 mod_dependencies 引号并补齐 resourcepacks/worlds (v2)",
            sql: V2_FIX_QUOTING_AND_TABLES,
        },
        MigrationScript {
            version: 3,
            description: "mods 唯一索引 / mod_conflicts 规范化 / launch_history 索引 (v3)",
            sql: V3_CONSTRAINTS_AND_INDEXES,
        },
        MigrationScript {
            version: 4,
            description: "mods 表添加 platform/project_id/version_id 字段 (v4)",
            sql: V4_ADD_PLATFORM_FIELDS,
        },
        MigrationScript {
            version: 5,
            description: "mods 表添加 mod_loader 字段 (v5)",
            sql: V5_ADD_MOD_LOADER_FIELD,
        },
        MigrationScript {
            version: 6,
            description: "mods 表添加 internal_mod_id 字段用于依赖匹配 (v6)",
            sql: V6_ADD_INTERNAL_MOD_ID,
        },
        MigrationScript {
            version: 7,
            description: "mods 表添加 source_path 字段保存 JAR 文件路径 (v7)",
            sql: V7_ADD_SOURCE_PATH,
        },
        MigrationScript {
            version: 8,
            description: "新增 mod_presets 表用于保存模组预设 (v8)",
            sql: V8_MOD_PRESETS,
        },
        MigrationScript {
            version: 9,
            description: "mods 添加 logo_url; mod_presets 添加 mod_loader (v9)",
            sql: V9_LOGO_URL_AND_PRESET_LOADER,
        },
        MigrationScript {
            version: 10,
            description: "versions 添加 isolated 字段用于版本隔离 (v10)",
            sql: V10_ADD_VERSION_ISOLATION,
        },
        MigrationScript {
            version: 11,
            description: "versions 添加 dependency_only 字段用于隐藏自动下载的前置版本 (v11)",
            sql: V11_ADD_VERSION_DEPENDENCY_ONLY,
        },
        MigrationScript {
            version: 12,
            description: "versions 添加 mod_loader / mod_loader_version / inherits_from 字段 (v12)",
            sql: V12_ADD_VERSION_LOADER_FIELDS,
        },
        MigrationScript {
            version: 13,
            description: "versions 添加逐版本启动配置字段 (Java / 内存 / JVM / 窗口) (v13)",
            sql: V13_ADD_VERSION_LAUNCH_CONFIG,
        },
        MigrationScript {
            version: 14,
            description: "versions 添加收藏 / 自动进服 / 启动前命令字段 (v14)",
            sql: V14_ADD_VERSION_CONVENIENCE_FIELDS,
        },
        MigrationScript {
            version: 15,
            description: "回声洞留言表 (v15)",
            sql: V15_CREATE_ECHOES,
        },
        MigrationScript {
            version: 16,
            description: "versions 添加 display_name 字段用于自定义实例名称 (v16)",
            sql: V16_ADD_VERSION_DISPLAY_NAME,
        },
    ]
}

/// v1: 初始表结构
///
/// - accounts.uuid UNIQUE
/// - launch_history.account_id REFERENCES accounts(id) (DB-13)
/// - mod_conflicts: UNIQUE(mod1_id, mod2_id) + CHECK(mod1_id <= mod2_id) (DB-08)
/// - mod_conflicts: created_at 与 detected_at 均 TEXT, 由 Rust 端写入 RFC3339 (DB-21)
/// - settings: UNIQUE(key)
/// - mod_versions: UNIQUE(mod_id, version)
/// - mod_dependencies: UNIQUE(mod_id, required_mod_id)
const V1_INIT_TABLES: &str = r#"
-- 账号表
CREATE TABLE IF NOT EXISTS accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_type TEXT NOT NULL,
    username TEXT NOT NULL,
    uuid TEXT NOT NULL UNIQUE,
    access_token TEXT,
    refresh_token TEXT,
    profile_id TEXT,
    profile_name TEXT,
    skin_url TEXT,
    is_selected BOOLEAN DEFAULT FALSE,
    last_login TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- 版本表
CREATE TABLE IF NOT EXISTS versions (
    version_id TEXT PRIMARY KEY,
    version_type TEXT NOT NULL,
    release_time TEXT NOT NULL,
    time TEXT NOT NULL,
    main_class TEXT,
    assets TEXT NOT NULL,
    java_version TEXT,
    server_jar BOOLEAN DEFAULT FALSE,
    is_custom BOOLEAN DEFAULT FALSE,
    downloads_count INTEGER DEFAULT 0,
    last_played TEXT,
    play_time INTEGER DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- 模组表 (不含 UNIQUE 约束, v3 中补建)
CREATE TABLE IF NOT EXISTS mods (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    instance_id TEXT NOT NULL DEFAULT 'global',
    mod_id TEXT NOT NULL,
    file_name TEXT NOT NULL,
    display_name TEXT,
    version TEXT,
    authors TEXT,
    description TEXT,
    file_size INTEGER DEFAULT 0,
    enabled BOOLEAN DEFAULT TRUE,
    mod_loader TEXT,
    platform TEXT,
    project_id TEXT,
    version_id TEXT,
    installed_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_mods_instance ON mods(instance_id);
CREATE INDEX IF NOT EXISTS idx_mods_mod_id ON mods(mod_id);

-- 模组冲突表
-- DB-08: UNIQUE(mod1_id, mod2_id) + CHECK(mod1_id <= mod2_id) 规范化双向冲突
-- DB-21: created_at / detected_at 均 TEXT, 由 Rust 端写入 RFC3339
CREATE TABLE IF NOT EXISTS mod_conflicts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    mod1_id TEXT NOT NULL,
    mod2_id TEXT NOT NULL,
    conflict_type TEXT NOT NULL,
    description TEXT,
    detected_at TEXT NOT NULL,
    resolved BOOLEAN DEFAULT FALSE,
    created_at TEXT NOT NULL,
    CHECK(mod1_id <= mod2_id),
    UNIQUE(mod1_id, mod2_id)
);
CREATE INDEX IF NOT EXISTS idx_mod_conflicts_resolved ON mod_conflicts(resolved);
CREATE INDEX IF NOT EXISTS idx_mod_conflicts_detected ON mod_conflicts(detected_at DESC);

-- 模组依赖表 (DB-28: 字符串字面量使用单引号)
CREATE TABLE IF NOT EXISTS mod_dependencies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    mod_id TEXT NOT NULL,
    required_mod_id TEXT NOT NULL,
    required_version TEXT,
    version_match_mode TEXT NOT NULL DEFAULT 'any',
    is_optional BOOLEAN DEFAULT FALSE,
    is_satisfied BOOLEAN DEFAULT FALSE,
    checked_at TEXT NOT NULL,
    installed_at TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(mod_id, required_mod_id)
);
CREATE INDEX IF NOT EXISTS idx_mod_dependencies_mod_id ON mod_dependencies(mod_id);
CREATE INDEX IF NOT EXISTS idx_mod_dependencies_required_id ON mod_dependencies(required_mod_id);

-- 模组版本表
CREATE TABLE IF NOT EXISTS mod_versions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    mod_id TEXT NOT NULL,
    version TEXT NOT NULL,
    file_name TEXT NOT NULL,
    file_size INTEGER DEFAULT 0,
    install_date TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(mod_id, version)
);

-- 资源包表
CREATE TABLE IF NOT EXISTS resourcepacks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    file_name TEXT NOT NULL,
    path TEXT NOT NULL,
    size INTEGER DEFAULT 0,
    description TEXT,
    author TEXT,
    enabled BOOLEAN DEFAULT TRUE,
    install_path TEXT,
    version TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_resourcepacks_file_name ON resourcepacks(file_name);

-- 世界表
CREATE TABLE IF NOT EXISTS worlds (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    file_name TEXT NOT NULL,
    path TEXT NOT NULL,
    size INTEGER DEFAULT 0,
    last_played TEXT,
    play_count INTEGER DEFAULT 0,
    is_favorite BOOLEAN DEFAULT FALSE,
    tags TEXT,
    description TEXT,
    is_active BOOLEAN DEFAULT FALSE,
    last_imported_at TEXT,
    backup_path TEXT,
    backup_size INTEGER DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_worlds_file_name ON worlds(file_name);
CREATE INDEX IF NOT EXISTS idx_worlds_is_active ON worlds(is_active);

-- 设置表
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    value_type TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- 缓存表 (DB-10: expires_at 为 INTEGER Unix epoch)
CREATE TABLE IF NOT EXISTS cache (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_cache_expires_at ON cache(expires_at);

-- 启动历史表 (DB-13: account_id REFERENCES accounts(id) ON DELETE SET NULL)
CREATE TABLE IF NOT EXISTS launch_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    instance_id TEXT NOT NULL,
    account_id INTEGER REFERENCES accounts(id) ON DELETE SET NULL,
    java_path TEXT,
    max_memory INTEGER DEFAULT 0,
    min_memory INTEGER DEFAULT 0,
    jvm_args TEXT,
    game_args TEXT,
    status TEXT NOT NULL,
    exit_code INTEGER,
    start_time TEXT NOT NULL,
    end_time TEXT,
    created_at TEXT NOT NULL
);
"#;

/// v2: 修正 mod_dependencies 双引号为单引号 (DB-28), 并补齐 resourcepacks/worlds 索引
const V2_FIX_QUOTING_AND_TABLES: &str = r#"
-- DB-28: 重建 mod_dependencies 修正 DEFAULT 字符串引号
-- (若 v1 已使用单引号则此步骤幂等, 表结构一致)
CREATE TABLE IF NOT EXISTS mod_dependencies_v2 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    mod_id TEXT NOT NULL,
    required_mod_id TEXT NOT NULL,
    required_version TEXT,
    version_match_mode TEXT NOT NULL DEFAULT 'any',
    is_optional BOOLEAN DEFAULT FALSE,
    is_satisfied BOOLEAN DEFAULT FALSE,
    checked_at TEXT NOT NULL,
    installed_at TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(mod_id, required_mod_id)
);

-- 仅在旧表存在数据时迁移
INSERT OR IGNORE INTO mod_dependencies_v2 (id, mod_id, required_mod_id, required_version,
    version_match_mode, is_optional, is_satisfied, checked_at, installed_at, created_at)
SELECT id, mod_id, required_mod_id, required_version,
    COALESCE(version_match_mode, 'any'),
    is_optional, is_satisfied, checked_at, installed_at, created_at
FROM mod_dependencies WHERE mod_dependencies.id NOT IN (SELECT id FROM mod_dependencies_v2);

DROP TABLE IF EXISTS mod_dependencies;
ALTER TABLE mod_dependencies_v2 RENAME TO mod_dependencies;
CREATE INDEX IF NOT EXISTS idx_mod_dependencies_mod_id ON mod_dependencies(mod_id);
CREATE INDEX IF NOT EXISTS idx_mod_dependencies_required_id ON mod_dependencies(required_mod_id);
"#;

/// v3: 添加唯一约束 (DB-18), 规范化已有冲突数据 (DB-08), 索引补建 (DB-34)
const V3_CONSTRAINTS_AND_INDEXES: &str = r#"
-- DB-18: 清理 mods 重复并添加 (instance_id, mod_id) 唯一索引
DELETE FROM mods WHERE id NOT IN (
    SELECT MIN(id) FROM mods GROUP BY instance_id, mod_id
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_mods_instance_mod_unique
    ON mods(instance_id, mod_id);

-- DB-08: 规范化已有 mod_conflicts 数据, 保证 mod1_id <= mod2_id
-- 注意: SQLite 不支持 LEAST()/GREATEST() 函数 (MySQL/PostgreSQL 语法),
-- 改用 SQLite 标量函数 MIN(a,b)/MAX(a,b) (2+ 参数时为标量函数).
-- SQLite 保证 SET 子句中所有 RHS 表达式基于旧行值求值, 因此 swap 安全.
UPDATE mod_conflicts
SET mod1_id = MIN(mod1_id, mod2_id),
    mod2_id = MAX(mod1_id, mod2_id)
WHERE mod1_id > mod2_id;

-- 删除规范化后产生的重复记录
DELETE FROM mod_conflicts
WHERE id NOT IN (
    SELECT MIN(id) FROM mod_conflicts
    GROUP BY MIN(mod1_id, mod2_id), MAX(mod1_id, mod2_id)
);

-- DB-34: launch_history 索引补建
CREATE INDEX IF NOT EXISTS idx_launch_history_account ON launch_history(account_id);
CREATE INDEX IF NOT EXISTS idx_launch_history_status ON launch_history(status);
CREATE INDEX IF NOT EXISTS idx_launch_history_account_start
    ON launch_history(account_id, start_time DESC);
"#;

/// v4: mods 表添加 platform/project_id/version_id 字段
const V4_ADD_PLATFORM_FIELDS: &str = r#"
ALTER TABLE mods ADD COLUMN platform TEXT;
ALTER TABLE mods ADD COLUMN project_id TEXT;
ALTER TABLE mods ADD COLUMN version_id TEXT;
"#;

/// v5: mods 表添加 mod_loader 字段
const V5_ADD_MOD_LOADER_FIELD: &str = r#"
ALTER TABLE mods ADD COLUMN mod_loader TEXT;
"#;

/// v6: mods 表添加 internal_mod_id 字段用于依赖匹配
/// 问题16: 依赖 mod_id 格式不匹配 - 解析出的依赖 ID (如 fabric-api)
/// 与数据库中的 mod_id (如 global_fabric_api) 格式不一致
const V6_ADD_INTERNAL_MOD_ID: &str = r#"
ALTER TABLE mods ADD COLUMN internal_mod_id TEXT;
CREATE INDEX IF NOT EXISTS idx_mods_internal_id ON mods(internal_mod_id);
UPDATE mods
SET internal_mod_id = REPLACE(mod_id, instance_id || '_', '')
WHERE mod_id LIKE instance_id || '_%';
"#;

/// v7: mods 表添加 source_path 字段保存 JAR 文件路径
const V7_ADD_SOURCE_PATH: &str = r#"
ALTER TABLE mods ADD COLUMN source_path TEXT;
"#;

/// v8: 新增 mod_presets 表用于保存模组预设
const V8_MOD_PRESETS: &str = r#"
CREATE TABLE IF NOT EXISTS mod_presets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    instance_id TEXT NOT NULL,
    mod_ids TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(name, instance_id)
);
"#;

/// v9: mods 表添加 logo_url 字段缓存模组图标 URL; mod_presets 添加 mod_loader 字段
/// P1-7: 图标缓存避免每次进入已安装 Tab 串行请求平台 API
/// P2-24: 预设保存 mod_loader 兼容性信息, 应用预设时校验
const V9_LOGO_URL_AND_PRESET_LOADER: &str = r#"
ALTER TABLE mods ADD COLUMN logo_url TEXT;
ALTER TABLE mod_presets ADD COLUMN mod_loader TEXT;
"#;

/// v10: versions 表添加 isolated 字段 (版本隔离)
const V10_ADD_VERSION_ISOLATION: &str = r#"
ALTER TABLE versions ADD COLUMN isolated BOOLEAN DEFAULT FALSE;
"#;

/// v11: versions 表添加 dependency_only 字段
/// 用于标记"因加载器版本依赖而被自动下载的原版版本", 版本管理列表中隐藏,
/// 避免下载 NeoForge/Forge 后多出一张原版版本卡片.
const V11_ADD_VERSION_DEPENDENCY_ONLY: &str = r#"
ALTER TABLE versions ADD COLUMN dependency_only BOOLEAN DEFAULT FALSE;
"#;

/// v12: versions 表补充模组加载器信息
/// 用于在版本列表中显示加载器类型、按加载器筛选, 以及判断版本继承关系.
const V12_ADD_VERSION_LOADER_FIELDS: &str = r#"
ALTER TABLE versions ADD COLUMN mod_loader TEXT;
ALTER TABLE versions ADD COLUMN mod_loader_version TEXT;
ALTER TABLE versions ADD COLUMN inherits_from TEXT;
"#;

/// v13: 逐版本启动配置 (版本独立 Java / 内存 / JVM 参数 / 窗口尺寸 / 全屏)
///
/// 全部字段可空: NULL 表示"跟随全局设置", 前端只在用户显式修改后才写入值.
/// 这样既能实现 PCL 的"每个版本单独配置", 又不会把全局设置的变化挡在旧版本之外.
const V13_ADD_VERSION_LAUNCH_CONFIG: &str = r#"
ALTER TABLE versions ADD COLUMN java_path TEXT;
ALTER TABLE versions ADD COLUMN min_memory INTEGER;
ALTER TABLE versions ADD COLUMN max_memory INTEGER;
ALTER TABLE versions ADD COLUMN jvm_args TEXT;
ALTER TABLE versions ADD COLUMN window_width INTEGER;
ALTER TABLE versions ADD COLUMN window_height INTEGER;
ALTER TABLE versions ADD COLUMN fullscreen INTEGER;
"#;

/// v14: 版本便捷功能字段
///
/// - favorite: 收藏/常用置顶
/// - auto_join_server / auto_join_port: 启动后直接进入指定服务器
/// - pre_launch_command: 启动前执行的自定义命令 (bat / sh)
const V14_ADD_VERSION_CONVENIENCE_FIELDS: &str = r#"
ALTER TABLE versions ADD COLUMN favorite BOOLEAN DEFAULT FALSE;
ALTER TABLE versions ADD COLUMN auto_join_server TEXT;
ALTER TABLE versions ADD COLUMN auto_join_port INTEGER;
ALTER TABLE versions ADD COLUMN pre_launch_command TEXT;
"#;

/// v15: 回声洞 (本地留言板)
///
/// 单机存储, 不依赖服务器; 后续接 GitHub 同步时可直接以 id 作为远端映射键.
const V15_CREATE_ECHOES: &str = r#"
CREATE TABLE IF NOT EXISTS echoes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    author TEXT NOT NULL,
    content TEXT NOT NULL,
    created_at TEXT NOT NULL,
    likes INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_echoes_created_at ON echoes(created_at);
"#;

/// v16: versions 表添加 display_name 字段
/// 用于保存用户自定义的实例显示名称; 为空时前端回退显示版本 ID.
const V16_ADD_VERSION_DISPLAY_NAME: &str = r#"
ALTER TABLE versions ADD COLUMN display_name TEXT;
"#;

// ==================== 公共入口 ====================

/// 初始化数据库 schema: 创建元表 + 跑所有迁移
///
/// 由 `DatabaseManager::initialize` 调用, 是 schema 升级的唯一入口 (DB-04/DB-05/DB-29).
pub fn initialize_database(conn: &mut Connection) -> Result<(), String> {
    // DB-14: 确认外键已开启 (连接初始化时已设置 PRAGMA foreign_keys=on)
    let fk_on: bool = conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap_or(false);
    if !fk_on {
        warn!("外键约束未启用, 尝试在事务外开启");
        // PRAGMA 必须在事务外执行
        conn.execute_batch("PRAGMA foreign_keys=on;")
            .map_err(|e| format!("启用外键约束失败: {}", e))?;
    }

    // 建元表 (仅 schema_version, 业务表由迁移脚本创建)
    conn.execute(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL,
            description TEXT
        )",
        [],
    )
    .map_err(|e| format!("创建 schema_version 元表失败: {}", e))?;

    // 跑迁移
    run_migrations(conn)?;

    Ok(())
}

/// 执行迁移
///
/// DB-23: 降级场景 (db 版本 > 代码版本) 拒绝运行并返回错误
pub fn run_migrations(conn: &Connection) -> Result<(), String> {
    let current_version =
        get_current_version(conn).map_err(|e| format!("获取数据库架构版本失败: {}", e))?;

    info!("当前数据库架构版本: {}", current_version);

    if current_version > CURRENT_SCHEMA_VERSION {
        // DB-23: 降级场景, 拒绝启动
        error!(
            "数据库架构版本 {} 高于当前代码支持的版本 {}. \
             可能由更高版本应用创建. 请使用迁移备份恢复 (位于 migration_backups/ 目录)",
            current_version, CURRENT_SCHEMA_VERSION
        );
        return Err(format!(
            "数据库版本不兼容 (db={}, code={}). 请从备份恢复或升级应用",
            current_version, CURRENT_SCHEMA_VERSION
        ));
    }

    if current_version == CURRENT_SCHEMA_VERSION {
        info!("数据库架构已是最新版本");
        return Ok(());
    }

    // 迁移前备份
    backup_before_migration(conn)?;

    let scripts = get_migration_scripts();
    for script in scripts {
        if script.version <= current_version {
            continue;
        }
        info!("执行迁移: v{} - {}", script.version, script.description);
        if let Err(e) = execute_migration(conn, &script) {
            error!("迁移失败: v{} - {}", script.version, e);
            return Err(format!("迁移失败: {}", e));
        }
        info!("迁移成功: v{}", script.version);
    }
    Ok(())
}

/// 获取当前 schema 版本
fn get_current_version(conn: &Connection) -> Result<i64, rusqlite::Error> {
    // schema_version 表可能尚未创建 (首次初始化)
    conn.query_row("SELECT MAX(version) FROM schema_version", [], |row| {
        row.get::<_, Option<i64>>(0)
    })
    .map(|opt| opt.unwrap_or(0))
}

/// 执行单个迁移脚本
fn execute_migration(conn: &Connection, script: &MigrationScript) -> Result<(), String> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| format!("开启事务失败: {}", e))?;

    // DB-25: 对 SQL 做幂等化处理 (跳过已存在的 ALTER TABLE ADD COLUMN)
    let idempotent_sql =
        make_migration_idempotent(&tx, script.sql).map_err(|e| format!("幂等化处理失败: {}", e))?;

    tx.execute_batch(&idempotent_sql)
        .map_err(|e| format!("执行迁移 SQL 失败: {}", e))?;

    // 记录版本
    let now = chrono::Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO schema_version (version, applied_at, description) VALUES (?1, ?2, ?3)",
        rusqlite::params![script.version, now, script.description],
    )
    .map_err(|e| format!("记录迁移版本失败: {}", e))?;

    tx.commit().map_err(|e| format!("提交事务失败: {}", e))?;
    Ok(())
}

// ==================== 迁移前备份 (DB-27) ====================

/// 迁移前备份数据库
///
/// DB-27: 使用毫秒级时间戳, 避免一秒内多次备份冲突;
/// 若仍冲突则追加数字后缀.
fn backup_before_migration(conn: &Connection) -> Result<(), String> {
    let db_path_str = match conn.path() {
        Some(p) if p != ":memory:" && !p.is_empty() => p.to_string(),
        _ => {
            info!("内存数据库, 跳过迁移前备份");
            return Ok(());
        }
    };

    let db_path = Path::new(&db_path_str);
    let backup_dir = db_path
        .parent()
        .ok_or_else(|| "无法获取数据库父目录用于迁移备份".to_string())?
        .join("migration_backups");

    std::fs::create_dir_all(&backup_dir).map_err(|e| format!("创建迁移备份目录失败: {}", e))?;

    // DB-27: 毫秒级时间戳
    let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S_%3f");
    let mut backup_path = backup_dir.join(format!("pre_migration_{}.db", timestamp));

    // 若仍冲突 (极小概率), 追加数字后缀
    let mut suffix = 1;
    while backup_path.exists() {
        backup_path = backup_dir.join(format!(
            "pre_migration_{}_{}.db",
            chrono::Utc::now().format("%Y%m%d_%H%M%S"),
            suffix
        ));
        suffix += 1;
    }

    if backup_path.exists() {
        let _ = std::fs::remove_file(&backup_path);
    }

    // 使用 VACUUM INTO 创建备份 (原子操作)
    let path_str = backup_path.to_string_lossy();
    if path_str.contains('\0') {
        return Err("备份路径包含 null 字节".to_string());
    }
    let escaped_path = path_str.replace('\'', "''");
    let sql = format!("VACUUM INTO '{}'", escaped_path);
    conn.execute_batch(&sql)
        .map_err(|e| format!("迁移前备份失败: {}", e))?;

    info!("迁移前备份已创建: {:?}", backup_path);
    cleanup_old_migration_backups(&backup_dir);
    Ok(())
}

// ==================== 旧备份清理 (DB-37) ====================

/// 清理旧的迁移备份
///
/// DB-37: 按文件修改时间排序 (而非文件名字符串), 更可靠
fn cleanup_old_migration_backups(backup_dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(backup_dir) {
        let mut backups: Vec<_> = entries
            .filter_map(|e| e.ok())
            .filter(|e| {
                let name = e.file_name();
                let name_str = name.to_string_lossy();
                name_str.starts_with("pre_migration_")
                    && e.path()
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .map_or(false, |ext| ext == "db")
            })
            .filter_map(|e| {
                // DB-37: 取修改时间作为排序依据
                e.metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .map(|modified| (e, modified))
            })
            .collect();

        // 按修改时间降序 (最新在前)
        backups.sort_by(|a, b| b.1.cmp(&a.1));

        for (i, (backup, _)) in backups.iter().enumerate() {
            if i >= MAX_MIGRATION_BACKUPS {
                tracing::debug!("清理旧迁移备份: {:?}", backup.path());
                let _ = std::fs::remove_file(backup.path());
            }
        }
    }
}

// ==================== 幂等化处理 (DB-25/DB-26/DB-33) ====================

/// 对迁移 SQL 做幂等化处理
///
/// DB-25: 按分号分割 (而非按行), 支持跨行语句
/// DB-26: column_exists 使用白名单校验表名, 避免 PRAGMA 拼接注入
/// DB-33: parse_alter_add_column 支持带引号或模式限定的表名
///
/// 迁移 SQL 语法错误修复: split_sql_statements 按分号分割, 但注释行内无分号,
/// 因此前导注释会和紧跟其后的 SQL 语句合并到同一个 stmt 中
/// (例如 "-- 账号表\nCREATE TABLE accounts (...)"). 旧逻辑对此类 stmt
/// 整体走"注释原样保留"分支后 continue, 未补分号, 导致 CREATE TABLE 之间
/// 缺少分号分隔, SQLite 在下一个 CREATE 处报 "near 'CREATE': syntax error".
/// 修复: 用 split_leading_comments 分离前导注释与实际 SQL, 注释原样输出,
/// SQL 部分按正常逻辑补分号.
fn make_migration_idempotent(
    tx: &rusqlite::Transaction,
    sql: &str,
) -> Result<String, rusqlite::Error> {
    let mut result = String::new();
    for stmt in split_sql_statements(sql) {
        let trimmed = stmt.trim();
        if trimmed.is_empty() {
            continue;
        }

        // 分离前导注释 (以 -- 开头的行和空行) 与实际 SQL
        let (comments, sql_part) = split_leading_comments(&stmt);
        if !comments.is_empty() {
            result.push_str(&comments);
        }
        let sql_trimmed = sql_part.trim();
        if sql_trimmed.is_empty() {
            continue;
        }

        // 检测 ALTER TABLE ... ADD COLUMN
        let upper = sql_trimmed.to_uppercase();
        if upper.starts_with("ALTER TABLE") && upper.contains("ADD COLUMN") {
            if let Some((table, column)) = parse_alter_add_column(sql_trimmed) {
                if column_exists(tx, &table, &column)? {
                    info!("列 {}.{} 已存在, 跳过 ALTER TABLE", table, column);
                    result.push_str("-- (已跳过, 列已存在) ");
                    result.push_str(sql_trimmed);
                    result.push_str(";\n");
                    continue;
                }
            }
        }
        result.push_str(sql_trimmed);
        result.push_str(";\n");
    }
    Ok(result)
}

/// 分离前导注释行 (以 -- 开头的行, 以及注释区内的空行) 与剩余 SQL 内容.
///
/// 用于配合 make_migration_idempotent: 由于 split_sql_statements 按分号分割,
/// 前导注释会和紧跟的 SQL 语句合并在同一 stmt 中, 此函数将二者分离, 使注释
/// 原样保留、SQL 部分能被正常补分号.
fn split_leading_comments(stmt: &str) -> (String, String) {
    let mut comments = String::new();
    let mut sql_part = String::new();
    let mut in_comment_section = true;

    for line in stmt.lines() {
        let line_trimmed_start = line.trim_start();
        if in_comment_section
            && (line_trimmed_start.starts_with("--") || line_trimmed_start.is_empty())
        {
            comments.push_str(line);
            comments.push('\n');
        } else {
            in_comment_section = false;
            sql_part.push_str(line);
            sql_part.push('\n');
        }
    }
    (comments, sql_part)
}

/// 按 SQL 语句分割
///
/// DB-25: 按分号分割, 跳过字符串字面量与注释中的分号
fn split_sql_statements(sql: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut prev_char = '\0';

    for ch in sql.chars() {
        if in_line_comment {
            current.push(ch);
            if ch == '\n' {
                in_line_comment = false;
            }
            prev_char = ch;
            continue;
        }
        if in_block_comment {
            current.push(ch);
            if prev_char == '*' && ch == '/' {
                in_block_comment = false;
            }
            prev_char = ch;
            continue;
        }
        if in_single_quote {
            current.push(ch);
            if ch == '\'' {
                in_single_quote = false;
            }
            prev_char = ch;
            continue;
        }
        if in_double_quote {
            current.push(ch);
            if ch == '"' {
                in_double_quote = false;
            }
            prev_char = ch;
            continue;
        }
        match ch {
            '\'' => {
                in_single_quote = true;
                current.push(ch);
            }
            '"' => {
                in_double_quote = true;
                current.push(ch);
            }
            '-' if prev_char == '-' => {
                in_line_comment = true;
                current.push(ch);
            }
            '/' if prev_char == '*' => {
                in_block_comment = true;
                current.push(ch);
            }
            ';' => {
                if !current.trim().is_empty() {
                    statements.push(current.clone());
                }
                current.clear();
            }
            _ => current.push(ch),
        }
        prev_char = ch;
    }
    if !current.trim().is_empty() {
        statements.push(current);
    }
    statements
}

/// 解析 ALTER TABLE ... ADD COLUMN 语句, 提取表名和列名
///
/// DB-33: 支持带引号或模式限定的表名
fn parse_alter_add_column(sql: &str) -> Option<(String, String)> {
    let upper = sql.to_uppercase();
    if !upper.starts_with("ALTER TABLE") || !upper.contains("ADD COLUMN") {
        return None;
    }

    let after_alter = &sql["ALTER TABLE".len()..];
    let after_alter_trimmed = after_alter.trim_start();

    let (table, rest) = parse_identifier(after_alter_trimmed)?;
    let rest = rest.trim_start();

    let rest_upper = rest.to_uppercase();
    let after_add = if rest_upper.starts_with("ADD COLUMN") {
        &rest["ADD COLUMN".len()..]
    } else if rest_upper.starts_with("ADD") {
        &rest["ADD".len()..]
    } else {
        return None;
    };

    let after_add_trimmed = after_add.trim_start();
    let (column, _) = parse_identifier(after_add_trimmed)?;
    Some((table, column))
}

/// 解析 SQL 标识符, 支持双引号、反引号、方括号、裸标识符
///
/// DB-33: 用于 parse_alter_add_column
fn parse_identifier(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    let first = s.chars().next().unwrap();
    match first {
        '"' => {
            // 双引号标识符, 内部双引号转义为 ""
            let mut name = String::new();
            let mut chars = s[1..].chars().peekable();
            let mut consumed = 1;
            loop {
                match chars.next() {
                    Some('"') => {
                        if chars.peek() == Some(&'"') {
                            name.push('"');
                            chars.next();
                            consumed += 2;
                        } else {
                            consumed += 1;
                            return Some((name, &s[consumed..]));
                        }
                    }
                    Some(c) => {
                        name.push(c);
                        consumed += c.len_utf8();
                    }
                    None => return None,
                }
            }
        }
        '`' => {
            if let Some(end) = s[1..].find('`') {
                let name = s[1..1 + end].to_string();
                return Some((name, &s[1 + end + 1..]));
            }
            None
        }
        '[' => {
            if let Some(end) = s[1..].find(']') {
                let name = s[1..1 + end].to_string();
                return Some((name, &s[1 + end + 1..]));
            }
            None
        }
        _ => {
            // 裸标识符: 字母数字下划线, 可能含 schema.table 的点
            let end = s
                .find(|c: char| c.is_whitespace() || c == ',')
                .unwrap_or(s.len());
            let name = s[..end].to_string();
            Some((name, &s[end..]))
        }
    }
}

/// 检查列是否存在
///
/// DB-26: 使用白名单校验表名/列名, 避免 PRAGMA 拼接注入
fn column_exists(
    tx: &rusqlite::Transaction,
    table: &str,
    column: &str,
) -> Result<bool, rusqlite::Error> {
    // 白名单校验表名: 仅允许字母、数字、下划线
    if !table.chars().all(|c| c.is_alphanumeric() || c == '_') {
        warn!("表名包含非白名单字符, 拒绝查询: {}", table);
        return Ok(false);
    }
    if !column.chars().all(|c| c.is_alphanumeric() || c == '_') {
        warn!("列名包含非白名单字符, 拒绝查询: {}", column);
        return Ok(false);
    }

    let mut stmt = tx.prepare(&format!("PRAGMA table_info(\"{}\")", table))?;
    let columns: Vec<String> = stmt
        .query_map([], |row| {
            let name: String = row.get(1)?;
            Ok(name)
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(columns.iter().any(|c| c.eq_ignore_ascii_case(column)))
}
