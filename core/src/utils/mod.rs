pub mod console;
pub mod logger;
pub mod path;
pub mod security;

pub use console::hide_console_window;

pub use logger::{
    LogConfig,
    LogFormat,
    LogLevel,
    LogStats,
    LogPerformanceMetrics,
    LogManager,
    LOG_MANAGER,
    init_logger,
    set_log_level,
    get_log_level,
};
pub use path::{
    get_app_base_dir,
    ensure_app_base_dir,
    resolve_game_dir,
    configured_game_dir,
    instances_root,
    instance_data_dir,
    legacy_instance_data_dir,
    ensure_instance_data_dir,
    migrate_all_legacy_instances,
    split_version_timestamp,
    version_display_id,
    unique_version_id,
    validate_version_id,
    validate_instance_id,
    validate_file_name,
    VERSION_TIMESTAMP_FILE,
};
pub use security::{
    encrypt_with_master_key,
    decrypt_with_master_key,
    needs_reencrypt,
    take_legacy_decrypt_used,
    validate_path_within,
    atomic_write,
    mask_sensitive,
    mask_token,
    FileLockGuard,
    SecurityError,
};
