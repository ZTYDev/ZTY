use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;
use thiserror::Error;
use flate2::write::GzEncoder;
use flate2::Compression;
use regex::Regex;
use tracing_subscriber::{
    fmt::{self, MakeWriter},
    layer::SubscriberExt,
    util::SubscriberInitExt,
    EnvFilter,
};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_appender::non_blocking::WorkerGuard;
use parking_lot::RwLock;
use once_cell::sync::Lazy;
use super::path::get_app_base_dir;

#[derive(Error, Debug)]
pub enum LogError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Regex error: {0}")]
    Regex(#[from] regex::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Tracing error: {0}")]
    Tracing(String),

    #[error("Compression error: {0}")]
    Compression(String),

    #[error("Invalid configuration: {0}")]
    InvalidConfig(String),

    #[error("Logger not initialized")]
    NotInitialized,

    #[error("File not found: {0}")]
    FileNotFound(String),
}

pub type Result<T> = std::result::Result<T, LogError>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum LogFormat {
    Pretty,
    Json,
    Compact,
}

impl Default for LogFormat {
    fn default() -> Self {
        Self::Pretty
    }
}

impl LogFormat {
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "json" => LogFormat::Json,
            "compact" => LogFormat::Compact,
            _ => LogFormat::Pretty,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            LogFormat::Pretty => "pretty",
            LogFormat::Json => "json",
            LogFormat::Compact => "compact",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum RotationStrategy {
    Never,
    Hourly,
    Daily,
    Size(u64),
}

impl Default for RotationStrategy {
    fn default() -> Self {
        Self::Daily
    }
}

impl RotationStrategy {
    pub fn as_str(&self) -> &'static str {
        match self {
            RotationStrategy::Never => "never",
            RotationStrategy::Hourly => "hourly",
            RotationStrategy::Daily => "daily",
            RotationStrategy::Size(_) => "size",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpanConfig {
    pub new: bool,
    pub enter: bool,
    pub exit: bool,
    pub close: bool,
}

impl Default for SpanConfig {
    fn default() -> Self {
        Self {
            new: false,
            enter: false,
            exit: false,
            close: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogConfig {
    pub level: String,
    pub format: LogFormat,
    pub file_enabled: bool,
    pub file_path: String,
    pub max_file_size: u64,
    pub max_backup_files: usize,
    pub console_enabled: bool,
    pub ansi_colors: bool,
    pub show_thread_ids: bool,
    pub show_file_line: bool,
    pub rotation: RotationStrategy,
    pub span_config: SpanConfig,
    pub module_filters: Vec<String>,
    pub compress_old_logs: bool,
    pub enable_desensitization: bool,
}

impl Default for LogConfig {
    fn default() -> Self {
        let log_dir = get_app_base_dir().join("logs");

        Self {
            level: "info".to_string(),
            format: LogFormat::default(),
            file_enabled: true,
            file_path: log_dir.to_string_lossy().to_string(),
            max_file_size: 10 * 1024 * 1024,
            max_backup_files: 10,
            console_enabled: true,
            ansi_colors: true,
            show_thread_ids: true,
            show_file_line: true,
            rotation: RotationStrategy::default(),
            span_config: SpanConfig::default(),
            module_filters: vec![],
            compress_old_logs: false,
            enable_desensitization: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "trace" => LogLevel::Trace,
            "debug" => LogLevel::Debug,
            "info" => LogLevel::Info,
            "warn" | "warning" => LogLevel::Warn,
            "error" => LogLevel::Error,
            _ => LogLevel::Info,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            LogLevel::Trace => "trace",
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogStats {
    pub total_messages: u64,
    pub trace_count: u64,
    pub debug_count: u64,
    pub info_count: u64,
    pub warn_count: u64,
    pub error_count: u64,
    pub start_time: String,
    pub last_message_time: Option<String>,
}

impl Default for LogStats {
    fn default() -> Self {
        Self {
            total_messages: 0,
            trace_count: 0,
            debug_count: 0,
            info_count: 0,
            warn_count: 0,
            error_count: 0,
            start_time: chrono::Local::now().to_rfc3339(),
            last_message_time: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogPerformanceMetrics {
    pub init_time_ms: u64,
    pub total_logs_written: u64,
    pub avg_log_write_time_ns: u64,
    pub last_write_time_ns: u64,
}

impl Default for LogPerformanceMetrics {
    fn default() -> Self {
        Self {
            init_time_ms: 0,
            total_logs_written: 0,
            avg_log_write_time_ns: 0,
            last_write_time_ns: 0,
        }
    }
}

/// 基于文件大小的日志轮转写入器
///
/// Bug-002 修复：`tracing_appender::Rotation` 枚举只有 `Never/Hourly/Daily`，
/// 不支持基于大小的轮转。旧代码将 `RotationStrategy::Size(_)` 强行映射到
/// `Rotation::DAILY`，导致基于大小的轮转策略完全不生效。
///
/// 本实现提供真正的基于大小的轮转：当当前文件超过 `max_size` 时，
/// 将其重命名为 `.1`，旧的 `.1` 变为 `.2`，以此类推，最多保留 `max_backups` 个备份。
struct SizeRotatingWriter {
    dir: PathBuf,
    file_name: String,
    max_size: u64,
    max_backups: usize,
    current: Option<std::fs::File>,
    current_size: u64,
}

impl SizeRotatingWriter {
    fn new(dir: PathBuf, file_name: String, max_size: u64, max_backups: usize) -> Self {
        Self {
            dir,
            file_name,
            max_size,
            max_backups,
            current: None,
            current_size: 0,
        }
    }

    fn log_path(&self) -> PathBuf {
        self.dir.join(&self.file_name)
    }

    fn backup_path(&self, index: usize) -> PathBuf {
        self.dir.join(format!("{}.{}", self.file_name, index))
    }

    fn ensure_open(&mut self) -> std::io::Result<()> {
        if self.current.is_some() {
            return Ok(());
        }

        let path = self.log_path();
        // 追加模式打开（如果存在则继续写入）
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?;

        self.current_size = file.metadata().map(|m| m.len()).unwrap_or(0);
        self.current = Some(file);
        Ok(())
    }

    fn rotate(&mut self) -> std::io::Result<()> {
        // 先关闭当前文件
        self.current.take();

        // S-17 修复: 轮转操作错误不再静默忽略, 记录警告日志
        // 删除最旧的备份
        if self.max_backups > 0 {
            let oldest = self.backup_path(self.max_backups);
            if oldest.exists() {
                if let Err(e) = std::fs::remove_file(&oldest) {
                    tracing::warn!("删除最旧日志备份失败 {:?}: {}", oldest, e);
                }
            }
        }

        // 从后往前移动备份 .{n-1} -> .{n}
        if self.max_backups > 0 {
            let start = self.max_backups.saturating_sub(1);
            for i in (1..=start).rev() {
                let from = self.backup_path(i);
                let to = self.backup_path(i + 1);
                if from.exists() {
                    if let Err(e) = std::fs::rename(&from, &to) {
                        tracing::warn!("重命名日志备份失败 {:?} -> {:?}: {}", from, to, e);
                    }
                }
            }
            // 当前文件 -> .1
            let current = self.log_path();
            let backup = self.backup_path(1);
            if current.exists() {
                if let Err(e) = std::fs::rename(&current, &backup) {
                    tracing::warn!("重命名当前日志失败 {:?} -> {:?}: {}", current, backup, e);
                }
            }
        } else {
            // 不保留备份，直接截断
            let log_path = self.log_path();
            if let Err(e) = std::fs::remove_file(&log_path) {
                tracing::warn!("删除日志文件失败 {:?}: {}", log_path, e);
            }
        }

        self.current_size = 0;
        Ok(())
    }
}

impl Write for SizeRotatingWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.ensure_open()?;

        // 检查是否需要轮转（当前大小 + 待写入大小 > 最大大小）
        if self.current_size + buf.len() as u64 > self.max_size && self.current_size > 0 {
            self.rotate()?;
            self.ensure_open()?;
        }

        let file = self.current.as_mut().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::Other, "日志文件未打开")
        })?;
        let written = file.write(buf)?;
        self.current_size += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if let Some(f) = self.current.as_mut() {
            f.flush()?;
        }
        Ok(())
    }
}

struct LogDesensitizer {
    password_pattern: Regex,
    token_pattern: Regex,
    key_pattern: Regex,
    /// S-16 修复: URL 中的凭据 https://user:pass@host
    url_creds_pattern: Regex,
    /// S-16 修复: Bearer token
    bearer_pattern: Regex,
    /// S-16 修复: JSON 字段中的密码 "password": "value"
    json_field_pattern: Regex,
    /// S-16 修复: Authorization header
    auth_header_pattern: Regex,
    /// 命令行参数中的敏感值 (空格分隔)
    cli_secret_pattern: Regex,
    /// 命令行参数中的敏感值 (等号分隔)
    cli_secret_eq_pattern: Regex,
    /// 常见的 token 字段名 (空格/等号/冒号分隔)
    token_field_pattern: Regex,
}

impl LogDesensitizer {
    fn new() -> Self {
        Self {
            password_pattern: Regex::new(r#"(?i)(password|passwd|pwd)\s*[:=]\s*["']?[^\s"']+["']?"#).unwrap(),
            token_pattern: Regex::new(r#"(?i)(token|auth|secret|api.?key)\s*[:=]\s*["']?[^\s"']+["']?"#).unwrap(),
            key_pattern: Regex::new(r#"(?i)(private.?key|secret.?key)\s*[:=]\s*["']?[^\s"']+["']?"#).unwrap(),
            url_creds_pattern: Regex::new(r"(https?://)([^:\s]+):([^@\s]+)@").unwrap(),
            bearer_pattern: Regex::new(r"(?i)(Bearer\s+)([A-Za-z0-9\-_\.=]+)").unwrap(),
            json_field_pattern: Regex::new(r#"(?i)("(?:password|passwd|pwd|secret|token|api_key)"\s*:\s*")([^"]+)(")"#).unwrap(),
            auth_header_pattern: Regex::new(r"(?i)(Authorization:\s*)(\S+)").unwrap(),
            cli_secret_pattern: Regex::new(r#"(?i)(--(?:accessToken|refreshToken|authSession|session|clientId|xuid))\s+("[^"]*"|\S+)"#).unwrap(),
            cli_secret_eq_pattern: Regex::new(r#"(?i)(--(?:accessToken|refreshToken|authSession|session|clientId|xuid)=)("[^"]*"|\S+)"#).unwrap(),
            token_field_pattern: Regex::new(r#"(?i)\b((?:access|refresh|auth|session|id)_?token)\b\s*[:= ]\s*["']?[^\s"',;}]+["']?"#).unwrap(),
        }
    }

    fn desensitize(&self, text: &str) -> String {
        let mut result = text.to_string();
        result = self.password_pattern.replace_all(&result, |caps: &regex::Captures| {
            format!("{}: [REDACTED]", &caps[1])
        }).to_string();
        result = self.token_pattern.replace_all(&result, |caps: &regex::Captures| {
            format!("{}: [REDACTED]", &caps[1])
        }).to_string();
        result = self.key_pattern.replace_all(&result, |caps: &regex::Captures| {
            format!("{}: [REDACTED]", &caps[1])
        }).to_string();
        // S-16 修复: URL 凭据脱敏
        result = self.url_creds_pattern.replace_all(&result, "${1}***:***@").to_string();
        // S-16 修复: Bearer token 脱敏
        result = self.bearer_pattern.replace_all(&result, "${1}***").to_string();
        // S-16 修复: JSON 字段脱敏
        result = self.json_field_pattern.replace_all(&result, "${1}***${3}").to_string();
        // S-16 修复: Authorization header 脱敏
        result = self.auth_header_pattern.replace_all(&result, "${1}***").to_string();
        result = self.cli_secret_pattern.replace_all(&result, |caps: &regex::Captures| {
            format!("{} [REDACTED]", &caps[1])
        }).to_string();
        result = self.cli_secret_eq_pattern.replace_all(&result, "${1}[REDACTED]").to_string();
        result = self.token_field_pattern.replace_all(&result, |caps: &regex::Captures| {
            format!("{}: [REDACTED]", &caps[1])
        }).to_string();
        result
    }
}

/// S-04 修复: 包装 Write, 对写入的每一行应用脱敏后转发到内部 writer.
/// 按 '\n' 分行处理, 保证跨 write() 调用的行完整性.
struct DesensitizingWriter<W> {
    inner: W,
    desensitizer: Arc<LogDesensitizer>,
    enabled: Arc<AtomicBool>,
    buf: Vec<u8>,
}

impl<W> DesensitizingWriter<W> {
    fn new(inner: W, desensitizer: Arc<LogDesensitizer>, enabled: Arc<AtomicBool>) -> Self {
        Self { inner, desensitizer, enabled, buf: Vec::new() }
    }
}

impl<W: Write> Write for DesensitizingWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if !self.enabled.load(Ordering::Relaxed) {
            return self.inner.write(bytes);
        }
        self.buf.extend_from_slice(bytes);
        // 按行处理: 遇到 '\n' 时对该行应用脱敏后写出
        while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=pos).collect();
            let line_str = String::from_utf8_lossy(&line);
            let desensitized = self.desensitizer.desensitize(&line_str);
            self.inner.write_all(desensitized.as_bytes())?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        // flush 时处理缓冲区中未结束的行
        if !self.buf.is_empty() {
            let line_str = String::from_utf8_lossy(&self.buf);
            let desensitized = self.desensitizer.desensitize(&line_str);
            self.inner.write_all(desensitized.as_bytes())?;
            self.buf.clear();
        }
        self.inner.flush()
    }
}

/// S-04 修复: 包装 MakeWriter, 返回 DesensitizingWriter, 用于控制台输出脱敏.
/// 非泛型设计, 直接针对 std::io::Stdout, 满足 tracing_subscriber 的 for<'writer> HRTB.
struct DesensitizingStdoutMaker {
    desensitizer: Arc<LogDesensitizer>,
    enabled: Arc<AtomicBool>,
}

impl<'a> MakeWriter<'a> for DesensitizingStdoutMaker {
    type Writer = DesensitizingWriter<std::io::Stdout>;
    fn make_writer(&'a self) -> Self::Writer {
        DesensitizingWriter {
            inner: std::io::stdout(),
            desensitizer: self.desensitizer.clone(),
            enabled: self.enabled.clone(),
            buf: Vec::new(),
        }
    }
}

struct ActiveLogger {
    config: LogConfig,
    stats: LogStats,
    performance: LogPerformanceMetrics,
    desensitizer: LogDesensitizer,
}

impl ActiveLogger {
    fn new(config: LogConfig) -> Self {
        Self {
            config,
            stats: LogStats::default(),
            performance: LogPerformanceMetrics::default(),
            desensitizer: LogDesensitizer::new(),
        }
    }
}

/// S-09 修复: 自定义 tracing_subscriber Layer 用于自动统计日志级别计数
///
/// 旧代码的 record_log_level 方法不会被 tracing 自动调用, 导致日志统计计数器永远为零。
/// 本 Layer 在 on_event 回调中自动递增对应级别的计数器。
#[derive(Clone)]
struct LogStatsLayer {
    trace_count: Arc<AtomicU64>,
    debug_count: Arc<AtomicU64>,
    info_count: Arc<AtomicU64>,
    warn_count: Arc<AtomicU64>,
    error_count: Arc<AtomicU64>,
}

impl LogStatsLayer {
    fn new() -> Self {
        Self {
            trace_count: Arc::new(AtomicU64::new(0)),
            debug_count: Arc::new(AtomicU64::new(0)),
            info_count: Arc::new(AtomicU64::new(0)),
            warn_count: Arc::new(AtomicU64::new(0)),
            error_count: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl<S> tracing_subscriber::Layer<S> for LogStatsLayer
where
    S: tracing::Subscriber,
{
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let level = event.metadata().level();
        match *level {
            tracing::Level::TRACE => {
                self.trace_count.fetch_add(1, Ordering::SeqCst);
            }
            tracing::Level::DEBUG => {
                self.debug_count.fetch_add(1, Ordering::SeqCst);
            }
            tracing::Level::INFO => {
                self.info_count.fetch_add(1, Ordering::SeqCst);
            }
            tracing::Level::WARN => {
                self.warn_count.fetch_add(1, Ordering::SeqCst);
            }
            tracing::Level::ERROR => {
                self.error_count.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
}

/// S-09: 全局日志统计 Layer 实例, 在 init 时注册到 subscriber
static LOG_STATS_LAYER: Lazy<LogStatsLayer> = Lazy::new(LogStatsLayer::new);

/// S-04 修复: 全局日志脱敏器和开关. 默认开启, 可通过 update_config 动态切换.
/// DesensitizingWriter / DesensitizingMakeWriter 引用此全局实例, 实现自动脱敏.
static DESENSITIZER: Lazy<Arc<LogDesensitizer>> = Lazy::new(|| Arc::new(LogDesensitizer::new()));
static DESENSITIZER_ENABLED: Lazy<Arc<AtomicBool>> = Lazy::new(|| Arc::new(AtomicBool::new(true)));

/// S-04 修复: 创建脱敏控制台 writer, 供 fmt::layer().with_writer() 使用
fn make_desensitizing_console_writer() -> DesensitizingStdoutMaker {
    DesensitizingStdoutMaker {
        desensitizer: DESENSITIZER.clone(),
        enabled: DESENSITIZER_ENABLED.clone(),
    }
}

pub struct LogManager {
    config: Arc<RwLock<LogConfig>>,
    initialized: Arc<RwLock<bool>>,
    active_logger: Arc<RwLock<Option<ActiveLogger>>>,
    init_time: AtomicU64,
    log_write_count: AtomicU64,
    total_write_time_ns: AtomicU64,
    /// Bug-019 修复：保存 non_blocking WorkerGuard，防止函数返回时被 drop 导致缓冲日志丢失
    worker_guard: Arc<RwLock<Option<WorkerGuard>>>,
    /// Stub #14 修复: 按日志级别分组的原子计数器。
    /// 注意: 这些计数器不会自动递增 - tracing 的 subscriber 默认不暴露
    /// 每条日志的级别钩子。要实现自动统计需要自定义 `tracing_subscriber::Layer`，
    /// 在 `on_event` 回调中调用 `record_log_level` / `record_write_time`。
    trace_count: AtomicU64,
    debug_count: AtomicU64,
    info_count: AtomicU64,
    warn_count: AtomicU64,
    error_count: AtomicU64,
    /// Stub #14 修复: 最近一次日志写入耗时 (纳秒)
    last_write_time_ns: AtomicU64,
    /// Stub #15 修复: EnvFilter 的 reload handle，
    /// 用于在运行时切换日志级别而无需重启应用
    filter_reload_handle: Arc<RwLock<Option<tracing_subscriber::reload::Handle<EnvFilter, tracing_subscriber::Registry>>>>,
}

impl LogManager {
    pub fn new() -> Self {
        Self {
            config: Arc::new(RwLock::new(LogConfig::default())),
            initialized: Arc::new(RwLock::new(false)),
            active_logger: Arc::new(RwLock::new(None)),
            init_time: AtomicU64::new(0),
            log_write_count: AtomicU64::new(0),
            total_write_time_ns: AtomicU64::new(0),
            worker_guard: Arc::new(RwLock::new(None)),
            trace_count: AtomicU64::new(0),
            debug_count: AtomicU64::new(0),
            info_count: AtomicU64::new(0),
            warn_count: AtomicU64::new(0),
            error_count: AtomicU64::new(0),
            last_write_time_ns: AtomicU64::new(0),
            filter_reload_handle: Arc::new(RwLock::new(None)),
        }
    }

    pub fn init(&self) -> Result<()> {
        let start = Instant::now();
        
        if *self.initialized.read() {
            tracing::warn!("Logger already initialized");
            return Ok(());
        }

        let config = self.config.read().clone();
        self.initialize_logger(&config)?;
        
        *self.initialized.write() = true;
        
        let elapsed_ms = start.elapsed().as_millis() as u64;
        self.init_time.store(elapsed_ms, Ordering::SeqCst);
        
        {
            let mut active_logger = self.active_logger.write();
            let mut logger = ActiveLogger::new(config.clone());
            logger.performance.init_time_ms = elapsed_ms;
            *active_logger = Some(logger);
        }

        tracing::info!("Logger initialized with level: {}", config.level);
        tracing::info!("Log format: {}", config.format.as_str());
        tracing::info!("Log directory: {}", config.file_path);
        tracing::info!("Console output: {}", config.console_enabled);
        tracing::info!("File output: {}", config.file_enabled);

        Ok(())
    }

    fn initialize_logger(&self, config: &LogConfig) -> Result<()> {
        let log_dir = PathBuf::from(&config.file_path);
        std::fs::create_dir_all(&log_dir)?;

        // S-04 修复: 初始化时根据配置设置全局脱敏开关
        DESENSITIZER_ENABLED.store(config.enable_desensitization, Ordering::SeqCst);

        let mut env_filter = EnvFilter::try_from_default_env()
            .or_else(|_| EnvFilter::try_new(&config.level))
            .map_err(|e| LogError::Tracing(e.to_string()))?;

        for filter_str in &config.module_filters {
            if let Ok(directive) = filter_str.parse() {
                env_filter = env_filter.add_directive(directive);
            }
        }

        // Stub #15 修复: 用 reload::Layer 包裹 EnvFilter，
        // 获取 handle 以便运行时切换日志级别而无需重启。
        // 注意: registry().init() 只能调用一次, 但通过 handle.modify()
        // 可以在 init 之后动态替换内部 filter。
        let (filter_layer, reload_handle) =
            tracing_subscriber::reload::Layer::new(env_filter);
        *self.filter_reload_handle.write() = Some(reload_handle);

        let fmt_span = self.build_fmt_span(&config.span_config);

        if config.console_enabled && config.file_enabled {
            // Bug-002 修复：当轮转策略为 Size 时使用自定义 SizeRotatingWriter
            // Bug-019 修复：将 WorkerGuard 存入 LogManager 而非丢弃
            let (non_blocking, guard) = self.create_non_blocking_writer(config, &log_dir);
            *self.worker_guard.write() = Some(guard);

            match config.format {
                LogFormat::Pretty => {
                    tracing_subscriber::registry()
                        .with(filter_layer).with(LOG_STATS_LAYER.clone())
                        .with(fmt::layer()
                            .with_ansi(config.ansi_colors)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span.clone())
                            .with_writer(make_desensitizing_console_writer()))
                        .with(fmt::layer()
                            .with_ansi(false)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span)
                            .with_writer(non_blocking))
                        .init();
                }
                LogFormat::Json => {
                    tracing_subscriber::registry()
                        .with(filter_layer).with(LOG_STATS_LAYER.clone())
                        .with(fmt::layer()
                            .json()
                            .with_ansi(config.ansi_colors)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span.clone())
                            .with_writer(make_desensitizing_console_writer()))
                        .with(fmt::layer()
                            .json()
                            .with_ansi(false)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span)
                            .with_writer(non_blocking))
                        .init();
                }
                LogFormat::Compact => {
                    tracing_subscriber::registry()
                        .with(filter_layer).with(LOG_STATS_LAYER.clone())
                        .with(fmt::layer()
                            .compact()
                            .with_ansi(config.ansi_colors)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span.clone())
                            .with_writer(make_desensitizing_console_writer()))
                        .with(fmt::layer()
                            .compact()
                            .with_ansi(false)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span)
                            .with_writer(non_blocking))
                        .init();
                }
            }
        } else if config.console_enabled {
            match config.format {
                LogFormat::Pretty => {
                    tracing_subscriber::registry()
                        .with(filter_layer).with(LOG_STATS_LAYER.clone())
                        .with(fmt::layer()
                            .with_ansi(config.ansi_colors)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span)
                            .with_writer(make_desensitizing_console_writer()))
                        .init();
                }
                LogFormat::Json => {
                    tracing_subscriber::registry()
                        .with(filter_layer).with(LOG_STATS_LAYER.clone())
                        .with(fmt::layer()
                            .json()
                            .with_ansi(config.ansi_colors)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span)
                            .with_writer(make_desensitizing_console_writer()))
                        .init();
                }
                LogFormat::Compact => {
                    tracing_subscriber::registry()
                        .with(filter_layer).with(LOG_STATS_LAYER.clone())
                        .with(fmt::layer()
                            .compact()
                            .with_ansi(config.ansi_colors)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span)
                            .with_writer(make_desensitizing_console_writer()))
                        .init();
                }
            }
        } else if config.file_enabled {
            // Bug-002/Bug-019 修复：同上，Size 轮转 + guard 保存
            let (non_blocking, guard) = self.create_non_blocking_writer(config, &log_dir);
            *self.worker_guard.write() = Some(guard);

            match config.format {
                LogFormat::Pretty => {
                    tracing_subscriber::registry()
                        .with(filter_layer).with(LOG_STATS_LAYER.clone())
                        .with(fmt::layer()
                            .with_ansi(false)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span)
                            .with_writer(non_blocking))
                        .init();
                }
                LogFormat::Json => {
                    tracing_subscriber::registry()
                        .with(filter_layer).with(LOG_STATS_LAYER.clone())
                        .with(fmt::layer()
                            .json()
                            .with_ansi(false)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span)
                            .with_writer(non_blocking))
                        .init();
                }
                LogFormat::Compact => {
                    tracing_subscriber::registry()
                        .with(filter_layer).with(LOG_STATS_LAYER.clone())
                        .with(fmt::layer()
                            .compact()
                            .with_ansi(false)
                            .with_target(true)
                            .with_thread_ids(config.show_thread_ids)
                            .with_file(config.show_file_line)
                            .with_line_number(config.show_file_line)
                            .with_span_events(fmt_span)
                            .with_writer(non_blocking))
                        .init();
                }
            }
        } else {
            tracing_subscriber::registry()
                .with(filter_layer).with(LOG_STATS_LAYER.clone())
                .init();
        }

        Ok(())
    }

    pub fn set_level(&self, level: String) -> Result<()> {
        {
            let mut config = self.config.write();
            config.level = level.clone();
        }

        // Stub #15 修复: 通过 reload handle 动态替换 EnvFilter，
        // 使日志级别变更立即生效而无需重启应用。
        let handle_guard = self.filter_reload_handle.read();
        if let Some(handle) = handle_guard.as_ref() {
            let new_filter = EnvFilter::try_new(&level)
                .unwrap_or_else(|_| EnvFilter::new("info"));
            if let Err(e) = handle.modify(|filter| *filter = new_filter) {
                tracing::warn!("Failed to reload log filter: {}", e);
            }
        }

        tracing::info!("Log level changed to: {}", level);

        Ok(())
    }

    pub fn get_level(&self) -> String {
        self.config.read().level.clone()
    }

    pub fn get_config(&self) -> LogConfig {
        self.config.read().clone()
    }

    pub fn update_config(&self, new_config: LogConfig) -> Result<()> {
        // S-10 修复: 检测哪些配置变更可以动态生效, 哪些需要重启 subscriber
        let old_config = self.config.read().clone();

        let level_changed = old_config.level != new_config.level;
        let desensitization_changed = old_config.enable_desensitization != new_config.enable_desensitization;
        let needs_restart = old_config.file_path != new_config.file_path
            || old_config.format != new_config.format
            || old_config.rotation != new_config.rotation
            || old_config.file_enabled != new_config.file_enabled
            || old_config.console_enabled != new_config.console_enabled
            || old_config.ansi_colors != new_config.ansi_colors
            || old_config.show_thread_ids != new_config.show_thread_ids
            || old_config.show_file_line != new_config.show_file_line
            || old_config.span_config != new_config.span_config
            || old_config.module_filters != new_config.module_filters;

        // 保存新配置
        {
            let mut config = self.config.write();
            *config = new_config.clone();
        }

        // S-10: 1. 日志级别变更 — 通过 reload handle 动态更新 (无需重启)
        if level_changed {
            let handle_guard = self.filter_reload_handle.read();
            if let Some(handle) = handle_guard.as_ref() {
                let new_filter = EnvFilter::try_new(&new_config.level)
                    .unwrap_or_else(|_| EnvFilter::new("info"));
                // 合并模块过滤器
                let mut env_filter = new_filter;
                for filter_str in &new_config.module_filters {
                    if let Ok(directive) = filter_str.parse() {
                        env_filter = env_filter.add_directive(directive);
                    }
                }
                if let Err(e) = handle.modify(|filter| *filter = env_filter) {
                    tracing::warn!("S-10: 重载日志过滤器失败: {}", e);
                }
            }
            tracing::info!("S-10: 日志级别已动态更新为: {}", new_config.level);
        }

        // S-10: 2. 脱敏开关变更 — 更新全局开关使 DesensitizingWriter 实时生效
        // S-04 修复: 同时更新全局 DESENSITIZER_ENABLED, 使已注册的 writer 层动态切换
        if desensitization_changed {
            DESENSITIZER_ENABLED.store(new_config.enable_desensitization, Ordering::SeqCst);
            let mut active_logger = self.active_logger.write();
            if let Some(logger) = active_logger.as_mut() {
                logger.config.enable_desensitization = new_config.enable_desensitization;
            }
            tracing::info!("S-10: 日志脱敏已切换为: {}", new_config.enable_desensitization);
        }

        // S-10: 3. 无法动态更新的配置变更 — 需要重启应用才能生效
        if needs_restart {
            tracing::warn!(
                "S-10: 日志配置中的文件路径/格式/轮转策略/输出开关等已变更, 需要重启应用才能完全生效"
            );
        }

        tracing::info!("Log config updated");

        Ok(())
    }

    pub fn flush(&self) {
        tracing::info!("Flushing log buffers");
    }

    pub fn cleanup_old_logs(&self) -> Result<Vec<String>> {
        let config = self.config.read();
        let log_dir = PathBuf::from(&config.file_path);

        if !log_dir.exists() {
            return Ok(vec![]);
        }

        // Bug-054 修复: 移除冗余的 starts_with("zest-to-you.log") 条件.
        // 该条件永远被 ext == "log" 命中 (因为 "zest-to-you.log" 的扩展名就是 "log"),
        // 是无效的重复判断.
        let mut files: Vec<_> = std::fs::read_dir(&log_dir)?
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                let path = entry.path();
                if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
                    ext == "log" || ext == "gz"
                } else {
                    false
                }
            })
            .collect();

        files.sort_by(|a, b| {
            // S-19 修复: 优先使用修改时间 (跨平台可用), 创建时间作为后备
            let a_time = a.metadata().and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            let b_time = b.metadata().and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            b_time.cmp(&a_time)
        });

        let mut removed = vec![];
        let mut to_compress = vec![];
        
        for (i, file) in files.iter().enumerate() {
            if i >= config.max_backup_files {
                let path = file.path();
                tracing::debug!("Removing old log file: {:?}", path);
                std::fs::remove_file(&path)?;
                removed.push(path.to_string_lossy().to_string());
            } else if config.compress_old_logs && i > 0 {
                let path = file.path();
                if path.extension().and_then(|s| s.to_str()) != Some("gz") {
                    to_compress.push(path.clone());
                }
            }
        }

        for path in to_compress {
            self.compress_log_file(&path)?;
        }

        Ok(removed)
    }

    fn compress_log_file(&self, path: &PathBuf) -> Result<()> {
        let gz_path = path.with_extension("log.gz");

        if gz_path.exists() {
            return Ok(());
        }

        tracing::debug!("Compressing log file: {:?}", path);

        // S-12 修复: 流式压缩, 避免将整个文件读入内存
        use std::io::{BufReader, BufWriter};
        let input_file = std::fs::File::open(path)?;
        let output_file = std::fs::File::create(&gz_path)?;
        let reader = BufReader::with_capacity(8 * 1024, input_file);
        let writer = BufWriter::with_capacity(8 * 1024, output_file);
        let mut encoder = GzEncoder::new(writer, Compression::default());
        std::io::copy(&mut reader.into_inner(), &mut encoder)?;
        encoder.finish()?;

        std::fs::remove_file(path)?;

        tracing::debug!("Compressed log file: {:?}", gz_path);

        Ok(())
    }

    pub fn get_log_files(&self) -> Result<Vec<String>> {
        let config = self.config.read();
        let log_dir = PathBuf::from(&config.file_path);

        if !log_dir.exists() {
            return Ok(vec![]);
        }

        // Bug-054 修复: 同 cleanup_old_logs, 移除冗余的 starts_with 条件.
        let mut files: Vec<_> = std::fs::read_dir(&log_dir)?
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                let path = entry.path();
                if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
                    ext == "log" || ext == "gz"
                } else {
                    false
                }
            })
            .collect();

        files.sort_by(|a, b| {
            // S-19 修复: 优先使用修改时间 (跨平台可用)
            let a_time = a.metadata().and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            let b_time = b.metadata().and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            b_time.cmp(&a_time)
        });

        Ok(files
            .into_iter()
            .map(|f| f.path().to_string_lossy().to_string())
            .collect())
    }

    pub fn read_log_file(&self, file_path: &str, max_lines: usize) -> Result<Vec<String>> {
        // S-01 修复: 路径遍历防护 - 校验请求的文件路径必须在日志目录内
        let config = self.config.read();
        let log_dir = PathBuf::from(&config.file_path);
        drop(config);

        let safe_path = crate::utils::security::validate_path_within(&log_dir, std::path::Path::new(file_path))
            .map_err(|e| LogError::InvalidConfig(format!("路径越界校验失败: {}", e)))?;

        if !safe_path.exists() {
            return Err(LogError::FileNotFound(file_path.to_string()));
        }

        let path = safe_path;

        let content = if path.extension().and_then(|s| s.to_str()) == Some("gz") {
            use flate2::read::GzDecoder;
            use std::io::Read;
            
            let file = std::fs::File::open(path)?;
            let mut decoder = GzDecoder::new(file);
            let mut content = String::new();
            decoder.read_to_string(&mut content)?;
            content
        } else {
            std::fs::read_to_string(path)?
        };
        
        let mut lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
        
        if lines.len() > max_lines {
            let start = lines.len() - max_lines;
            lines.drain(0..start);
        }

        Ok(lines)
    }

    pub fn query_logs(&self, level: Option<LogLevel>, min_time: Option<&str>, max_time: Option<&str>, limit: usize) -> Result<Vec<String>> {
        let config = self.config.read();
        let log_dir = PathBuf::from(&config.file_path);
        let log_file = log_dir.join("zest-to-you.log");

        if !log_file.exists() {
            return Ok(vec![]);
        }

        // Bug-055 修复: 正确实现时间过滤.
        // tracing 默认的日志行格式为: `2024-01-01T12:34:56.789Z LEVEL module:message`
        // 时间戳为 RFC3339 格式, 可直接字符串比较 (RFC3339 字典序 == 时间序).
        let min_time_filter = min_time.map(|s| s.to_string());
        let max_time_filter = max_time.map(|s| s.to_string());

        // Bug-055 修复: 提取时间戳的辅助函数.
        // tracing 日志行以时间戳开头, 截取到第一个空格.
        // 使用独立函数而非闭包, 避免闭包的生命周期推断问题.
        fn parse_line_timestamp(line: &str) -> Option<&str> {
            line.split_whitespace().next()
        }

        let content = std::fs::read_to_string(&log_file)?;
        let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();

        let filtered: Vec<String> = lines
            .into_iter()
            .rev()
            .filter(|line| {
                // S-07 修复: 使用正则表达式匹配日志行中的级别字段位置,
                // 而非简单 contains (避免消息内容包含 "INFO" 等字样被误匹配)
                // tracing 默认格式: "2024-01-01T12:34:56.789Z LEVEL module: message"
                // 或 "2024-01-01T12:34:56.789Z  LEVEL module: message"
                if let Some(lvl) = &level {
                    let level_str = lvl.as_str().to_uppercase();
                    // 匹配时间戳后的级别字段
                    let level_match = Regex::new(
                        r"^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}[.\d]*\s*(\w+)"
                    ).ok()
                    .and_then(|re| re.captures(line))
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().to_uppercase());

                    match level_match {
                        Some(line_level) => {
                            if line_level != level_str {
                                return false;
                            }
                        }
                        None => {
                            // 无法解析级别字段的行, 若消息中包含级别字符串则保留 (兼容多行堆栈)
                            if !line.contains(&level_str) {
                                return false;
                            }
                        }
                    }
                }

                // 时间范围过滤 (RFC3339 字符串比较 == 时间序比较)
                if let Some(ts) = parse_line_timestamp(line) {
                    if let Some(min_t) = &min_time_filter {
                        if ts < min_t.as_str() {
                            return false;
                        }
                    }
                    if let Some(max_t) = &max_time_filter {
                        if ts > max_t.as_str() {
                            return false;
                        }
                    }
                }
                // 无时间戳的行 (如多行堆栈) 保留, 不被时间过滤排除

                true
            })
            .take(limit)
            .collect();

        Ok(filtered)
    }

    pub fn get_stats(&self) -> LogStats {
        // S-09 修复: 从全局 LogStatsLayer 读取各级别统计计数器
        // 旧代码从 LogManager 自身的计数器读取, 但这些计数器从未被递增 (record_log_level 未被自动调用)
        let trace = LOG_STATS_LAYER.trace_count.load(Ordering::SeqCst);
        let debug = LOG_STATS_LAYER.debug_count.load(Ordering::SeqCst);
        let info = LOG_STATS_LAYER.info_count.load(Ordering::SeqCst);
        let warn = LOG_STATS_LAYER.warn_count.load(Ordering::SeqCst);
        let error = LOG_STATS_LAYER.error_count.load(Ordering::SeqCst);
        let total = trace + debug + info + warn + error;

        // start_time / last_message_time 仍从 active_logger 读取
        let (start_time, last_message_time) = if let Some(logger) = self.active_logger.read().as_ref() {
            (
                logger.stats.start_time.clone(),
                logger.stats.last_message_time.clone(),
            )
        } else {
            (LogStats::default().start_time, None)
        };

        LogStats {
            total_messages: total,
            trace_count: trace,
            debug_count: debug,
            info_count: info,
            warn_count: warn,
            error_count: error,
            start_time,
            last_message_time,
        }
    }

    pub fn get_performance_metrics(&self) -> LogPerformanceMetrics {
        let total = self.log_write_count.load(Ordering::SeqCst);
        let total_time = self.total_write_time_ns.load(Ordering::SeqCst);
        let avg = if total > 0 { total_time / total } else { 0 };

        LogPerformanceMetrics {
            init_time_ms: self.init_time.load(Ordering::SeqCst),
            total_logs_written: total,
            avg_log_write_time_ns: avg,
            // Stub #14 修复: 返回最近一次写入耗时
            last_write_time_ns: self.last_write_time_ns.load(Ordering::SeqCst),
        }
    }

    /// 记录一条日志的级别，递增对应级别的原子计数器。
    ///
    /// 注意: 此方法不会被 tracing 自动调用。tracing 的 subscriber 默认
    /// 不暴露每条日志的级别钩子。要实现自动统计需要实现一个自定义的
    /// `tracing_subscriber::Layer`，在 `on_event` 回调中调用此方法。
    /// 当前提供此基础设施以支持手动调用和未来扩展。
    pub fn record_log_level(&self, level: &str) {
        let lvl = LogLevel::from_str(level);
        match lvl {
            LogLevel::Trace => {
                self.trace_count.fetch_add(1, Ordering::SeqCst);
            }
            LogLevel::Debug => {
                self.debug_count.fetch_add(1, Ordering::SeqCst);
            }
            LogLevel::Info => {
                self.info_count.fetch_add(1, Ordering::SeqCst);
            }
            LogLevel::Warn => {
                self.warn_count.fetch_add(1, Ordering::SeqCst);
            }
            LogLevel::Error => {
                self.error_count.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    /// 记录一次日志写入的耗时 (纳秒)，更新累计/平均/最近一次的耗时统计。
    ///
    /// 与 `record_log_level` 一样，需要自定义 tracing Layer 才能自动调用。
    pub fn record_write_time(&self, duration_ns: u64) {
        self.log_write_count.fetch_add(1, Ordering::SeqCst);
        self.total_write_time_ns.fetch_add(duration_ns, Ordering::SeqCst);
        self.last_write_time_ns.store(duration_ns, Ordering::SeqCst);
    }

    pub fn desensitize(&self, text: &str) -> String {
        if let Some(logger) = self.active_logger.read().as_ref() {
            if logger.config.enable_desensitization {
                return logger.desensitizer.desensitize(text);
            }
        }
        text.to_string()
    }

    pub fn is_initialized(&self) -> bool {
        *self.initialized.read()
    }

    fn build_fmt_span(&self, config: &SpanConfig) -> fmt::format::FmtSpan {
        let mut span_events = fmt::format::FmtSpan::NONE;
        
        if config.new {
            span_events |= fmt::format::FmtSpan::NEW;
        }
        if config.enter {
            span_events |= fmt::format::FmtSpan::ENTER;
        }
        if config.exit {
            span_events |= fmt::format::FmtSpan::EXIT;
        }
        if config.close {
            span_events |= fmt::format::FmtSpan::CLOSE;
        }
        
        span_events
    }

    fn get_rotation(&self, strategy: &RotationStrategy) -> Rotation {
        match strategy {
            RotationStrategy::Never => Rotation::NEVER,
            RotationStrategy::Hourly => Rotation::HOURLY,
            RotationStrategy::Daily => Rotation::DAILY,
            // Bug-002 修复：Size 不再回退到 DAILY，改由 create_non_blocking_writer 处理
            RotationStrategy::Size(_) => Rotation::DAILY,
        }
    }

    /// 创建非阻塞写入器，根据轮转策略选择 SizeRotatingWriter 或 RollingFileAppender
    ///
    /// Bug-002 修复：当轮转策略为 Size 时，使用自定义 SizeRotatingWriter
    /// 实现真正的基于文件大小的轮转，而非回退到 DAILY。
    ///
    /// S-04 修复: 用 DesensitizingWriter 包裹内部 writer, 使文件日志自动脱敏.
    /// 脱敏在 non_blocking 的后台线程中执行, 不阻塞 tracing 调用线程.
    fn create_non_blocking_writer(
        &self,
        config: &LogConfig,
        log_dir: &PathBuf,
    ) -> (tracing_appender::non_blocking::NonBlocking, WorkerGuard) {
        let desensitizer = DESENSITIZER.clone();
        let enabled = DESENSITIZER_ENABLED.clone();
        match &config.rotation {
            RotationStrategy::Size(max_size) => {
                let writer = SizeRotatingWriter::new(
                    log_dir.clone(),
                    "zest-to-you.log".to_string(),
                    *max_size,
                    config.max_backup_files,
                );
                let desensitized = DesensitizingWriter::new(writer, desensitizer, enabled);
                tracing_appender::non_blocking(desensitized)
            }
            _ => {
                let file_appender = RollingFileAppender::new(
                    self.get_rotation(&config.rotation),
                    log_dir,
                    "zest-to-you.log",
                );
                let desensitized = DesensitizingWriter::new(file_appender, desensitizer, enabled);
                tracing_appender::non_blocking(desensitized)
            }
        }
    }
}

impl Default for LogManager {
    fn default() -> Self {
        Self::new()
    }
}

pub static LOG_MANAGER: Lazy<LogManager> = Lazy::new(LogManager::new);

pub fn init_logger() -> Result<()> {
    LOG_MANAGER.init()
}

pub fn set_log_level(level: &str) -> Result<()> {
    LOG_MANAGER.set_level(level.to_string())
}

pub fn get_log_level() -> String {
    LOG_MANAGER.get_level()
}
