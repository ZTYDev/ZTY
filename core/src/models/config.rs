use super::errors::ConfigError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub enum ConfigPreset {
    #[default]
    Balanced,
    HighPerformance,
    PowerSaving,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(default = "AppConfig::default_version")]
    pub version: String,
    pub game: GameConfig,
    pub java: JavaConfig,
    pub download: DownloadConfig,
    pub ui: UiConfig,
    pub skin: SkinConfig,
    pub current_preset: ConfigPreset,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SkinConfig {
    /// 全局皮肤站互通皮肤开关, 关闭则不加载 authlib-injector 代理
    #[serde(rename = "authlibInjectorEnabled", alias = "authlib_injector_enabled")]
    pub authlib_injector_enabled: bool,
    /// 离线账号默认使用的皮肤站地址（用于离线账号注入 authlib-injector）
    #[serde(rename = "offlineSkinServerUrl", alias = "offline_skin_server_url")]
    pub offline_skin_server_url: String,
    /// 离线账号本地皮肤路径（相对于 app base dir）
    #[serde(rename = "offlineSkinDir", alias = "offline_skin_dir")]
    pub offline_skin_dir: String,
    /// LittleSkin OAuth 应用 Client ID (留空使用内置默认)
    #[serde(rename = "littleskinClientId", alias = "littleskin_client_id")]
    pub littleskin_client_id: String,
    /// LittleSkin OAuth 应用 Client Secret (留空使用内置默认)
    #[serde(rename = "littleskinClientSecret", alias = "littleskin_client_secret")]
    pub littleskin_client_secret: String,
    /// LittleSkin OAuth 回调地址 (需与 LittleSkin 应用登记的回调地址完全一致)
    #[serde(rename = "littleskinRedirectUri", alias = "littleskin_redirect_uri")]
    pub littleskin_redirect_uri: String,
}

impl Default for SkinConfig {
    fn default() -> Self {
        Self {
            authlib_injector_enabled: true,
            offline_skin_server_url: "https://littleskin.cn".to_string(),
            offline_skin_dir: "offline_skins".to_string(),
            littleskin_client_id: "1475".to_string(),
            littleskin_client_secret: "7fOyrHefszv3MNLjSjqCFsfqHX7CNOrGpdWT1Dx6".to_string(),
            littleskin_redirect_uri: "http://127.0.0.1/callback".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GameConfig {
    /// 游戏（.minecraft）根目录，相对路径基于 ZTY 数据目录，也支持绝对路径
    /// 前端使用 camelCase "gameDirectory" 发送
    #[serde(rename = "gameDirectory", alias = "game_directory")]
    pub game_directory: String,
    pub versions_dir: String,
    pub natives_dir: String,
    pub libraries_dir: String,
    pub resourcepacks_dir: String,
    pub saves_dir: String,
    pub mods_dir: String,
    pub screenshots_dir: String,
    pub selected_version: Option<String>,
    /// 启动器启动时是否直接最小化主窗口
    #[serde(rename = "startMinimized", alias = "start_minimized")]
    pub start_minimized: bool,
    /// 启动游戏前是否校验并自动修复游戏文件完整性 (默认开启)
    #[serde(
        rename = "verifyIntegrityOnLaunch",
        alias = "verify_integrity_on_launch"
    )]
    pub verify_integrity_on_launch: bool,
    /// 启动游戏前是否自动备份世界存档 (默认开启)
    #[serde(rename = "autoBackupWorlds", alias = "auto_backup_worlds")]
    pub auto_backup_worlds: bool,
    /// 每个世界最多保留多少份自动备份 (超过后按时间清理最旧的)
    #[serde(rename = "worldBackupLimit", alias = "world_backup_limit")]
    pub world_backup_limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct JavaConfig {
    /// 前端使用 camelCase "path" 发送；TOML 旧文件用 "java_path"
    #[serde(rename = "path", alias = "java_path")]
    pub java_path: Option<String>,
    #[serde(rename = "autoDetect", alias = "auto_detect")]
    pub auto_detect: bool,
    #[serde(rename = "minMemory", alias = "memory_min")]
    pub memory_min: u32,
    #[serde(rename = "maxMemory", alias = "memory_max")]
    pub memory_max: u32,
    #[serde(rename = "extraArgs", alias = "jvm_args")]
    pub jvm_args: String,
    /// 按 Java 大版本预配置的可执行文件路径, key 形如 "8"/"17"/"21"/"25"
    /// 启动时按版本所需 Java 大版本直接取用, 避免每次都扫描系统
    #[serde(rename = "paths", default)]
    pub paths: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadConfig {
    #[serde(rename = "downloadDir", alias = "download_dir")]
    pub download_dir: String,
    #[serde(rename = "speedLimit", alias = "max_speed")]
    pub max_speed: u32,
    #[serde(rename = "threads", alias = "thread_count")]
    pub thread_count: u32,
    pub source: String,
    pub mirrors: Vec<String>,
    /// CurseForge 官方 API Key; 为空表示不启用 CurseForge 源
    #[serde(rename = "curseforgeApiKey", alias = "curseforge_api_key")]
    pub curseforge_api_key: String,
    /// 下载新版本时是否默认开启版本隔离
    #[serde(rename = "defaultIsolateVersion", alias = "default_isolate_version")]
    pub default_isolate_version: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub theme: String,
    pub language: String,
    #[serde(rename = "showNews", alias = "show_news")]
    pub show_news: bool,
    #[serde(rename = "windowWidth", alias = "window_width")]
    pub window_width: u32,
    #[serde(rename = "windowHeight", alias = "window_height")]
    pub window_height: u32,
    /// 启动器更新源 (GitHub owner/repo); 为空表示不检查更新
    #[serde(rename = "updateRepo", alias = "update_repo")]
    pub update_repo: String,
    /// 回声洞发布到 GitHub Issues 所用的 Token; 为空时仅保存到本机
    #[serde(rename = "githubToken", alias = "github_token")]
    pub github_token: String,
    /// 正版（微软）/ 皮肤站账号的登录有效期（天）。0 表示永不过期。
    ///
    /// 到期后不会自动静默续期，启动游戏时会要求重新登录，避免账号被他人盗用。
    #[serde(
        rename = "accountSessionDays",
        alias = "account_session_days",
        default = "UiConfig::default_account_session_days"
    )]
    pub account_session_days: u32,
    /// 界面布局: axolotl（美西螈）/ zty / pcl
    ///
    /// 前端选用哪套外壳由这里决定, 首次启动时用户选择后写入本字段,
    /// 之后每次启动都从这里恢复, 不再依赖浏览器的 localStorage。
    #[serde(rename = "layout", alias = "ui_layout", default = "UiConfig::default_layout")]
    pub layout: String,
    /// PCL 布局是否使用「自动配置」内存（对应 PCL 启动设置里的内存选项）
    #[serde(
        rename = "pclMemoryAuto",
        alias = "pcl_memory_auto",
        default = "UiConfig::default_pcl_memory_auto"
    )]
    pub pcl_memory_auto: bool,
    /// PCL 布局的内存档位: auto / custom
    ///
    /// 与 `pcl_memory_auto` 互为冗余, 但保留字符串档位便于后续新增
    /// 「跟随全局配置」等选项时不必再改一次数据结构。
    #[serde(
        rename = "pclMemoryMode",
        alias = "pcl_memory_mode",
        default = "UiConfig::default_pcl_memory_mode"
    )]
    pub pcl_memory_mode: String,
    /// PCL 布局在「自定义」模式下用户最后选择的内存上限（MB）
    ///
    /// 仅记录用户意图, 自动模式下不写回 java.max_memory, 避免与全局配置互相覆盖。
    #[serde(
        rename = "pclLastMemory",
        alias = "pcl_last_memory",
        default = "UiConfig::default_pcl_last_memory"
    )]
    pub pcl_last_memory: u32,
    /// 「自动配置」内存时允许使用的最大值（MB）, 由前端按物理内存探测后提供
    ///
    /// PCL 原版的自动内存是按物理内存推导的; 引擎这边无法可靠拿到物理内存
    /// （sysinfo 只能给出"当时可用"而不是装机容量）, 因此由前端探测后写入本字段,
    /// 后端据此按游戏版本推导实际分配的堆大小。
    /// 0 表示尚未探测, 此时自动模式不会改动全局内存配置。
    #[serde(
        rename = "pclAutoMemoryCap",
        alias = "pcl_auto_memory_cap",
        default = "UiConfig::default_pcl_auto_memory_cap"
    )]
    pub pcl_auto_memory_cap: u32,
}

impl AppConfig {
    /// 当前配置版本（单一来源，禁止在 preset 中重复硬编码）
    pub const CURRENT_VERSION: &'static str = "0.1.0";

    fn default_version() -> String {
        "0.0.0".to_string()
    }

    pub fn preset_balanced() -> Self {
        Self {
            version: Self::CURRENT_VERSION.to_string(),
            game: GameConfig::default(),
            java: JavaConfig {
                memory_min: 2048,
                memory_max: 4096,
                jvm_args: JavaConfig::DEFAULT_JVM_ARGS.to_string(),
                ..Default::default()
            },
            download: DownloadConfig {
                thread_count: 4,
                source: "bmclapi".to_string(),
                ..Default::default()
            },
            ui: UiConfig::default(),
            skin: SkinConfig::default(),
            current_preset: ConfigPreset::Balanced,
        }
    }

    pub fn preset_high_performance() -> Self {
        Self {
            version: Self::CURRENT_VERSION.to_string(),
            game: GameConfig::default(),
            java: JavaConfig {
                memory_min: 4096,
                memory_max: 8192,
                jvm_args: "-XX:+UseG1GC -XX:MaxGCPauseMillis=100 -XX:+ParallelRefProcEnabled -XX:+AggressiveOpts".to_string(),
                ..Default::default()
            },
            download: DownloadConfig {
                thread_count: 8,
                source: "bmclapi".to_string(),
                ..Default::default()
            },
            ui: UiConfig::default(),
            skin: SkinConfig::default(),
            current_preset: ConfigPreset::HighPerformance,
        }
    }

    pub fn preset_power_saving() -> Self {
        Self {
            version: Self::CURRENT_VERSION.to_string(),
            game: GameConfig::default(),
            java: JavaConfig {
                memory_min: 1024,
                memory_max: 2048,
                jvm_args: "-XX:+UseSerialGC -XX:MaxHeapFreeRatio=30".to_string(),
                ..Default::default()
            },
            download: DownloadConfig {
                thread_count: 2,
                source: "bmclapi".to_string(),
                ..Default::default()
            },
            ui: UiConfig {
                theme: "dark".to_string(),
                ..Default::default()
            },
            skin: SkinConfig::default(),
            current_preset: ConfigPreset::PowerSaving,
        }
    }

    pub fn get_preset_list() -> Vec<String> {
        vec![
            "Balanced".to_string(),
            "HighPerformance".to_string(),
            "PowerSaving".to_string(),
            "Custom".to_string(),
        ]
    }

    pub fn apply_preset(&mut self, preset: ConfigPreset) {
        let new_config = match preset {
            ConfigPreset::Balanced => Self::preset_balanced(),
            ConfigPreset::HighPerformance => Self::preset_high_performance(),
            ConfigPreset::PowerSaving => Self::preset_power_saving(),
            ConfigPreset::Custom => return,
        };

        self.java = new_config.java;
        self.download = new_config.download;
        self.ui = new_config.ui;
        // Bug-007 修复：应用预设后应保留对应的预设名，而非统一覆盖为 Custom。
        // 旧逻辑在三个分支后统一执行 self.current_preset = ConfigPreset::Custom，
        // 导致 UI 显示的"当前预设"永远是 Custom。
        self.current_preset = preset;
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self::preset_balanced()
    }
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            game_directory: ".minecraft".to_string(),
            versions_dir: ".minecraft/versions".to_string(),
            natives_dir: ".minecraft/natives".to_string(),
            libraries_dir: ".minecraft/libraries".to_string(),
            resourcepacks_dir: ".minecraft/resourcepacks".to_string(),
            saves_dir: ".minecraft/saves".to_string(),
            mods_dir: ".minecraft/mods".to_string(),
            screenshots_dir: ".minecraft/screenshots".to_string(),
            selected_version: None,
            start_minimized: false,
            verify_integrity_on_launch: true,
            auto_backup_worlds: true,
            world_backup_limit: 5,
        }
    }
}

impl Default for JavaConfig {
    fn default() -> Self {
        Self {
            java_path: None,
            auto_detect: true,
            memory_min: 1024,
            memory_max: 4096,
            jvm_args: Self::DEFAULT_JVM_ARGS.to_string(),
            paths: std::collections::HashMap::new(),
        }
    }
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self {
            download_dir: "downloads".to_string(),
            max_speed: 0,
            thread_count: 4,
            source: "bmclapi".to_string(),
            mirrors: vec![],
            curseforge_api_key: String::new(),
            // 默认开启版本隔离: 新下载的版本拥有独立 instances/<id> 目录,
            // 模组/存档/配置互不干扰, 避免全局模组与版本模组混淆.
            default_isolate_version: true,
        }
    }
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: "light".to_string(),
            language: "zh_CN".to_string(),
            show_news: true,
            window_width: 1280,
            window_height: 720,
            update_repo: "ZTYDev/ZTY".to_string(),
            github_token: String::new(),
            account_session_days: Self::default_account_session_days(),
            layout: Self::default_layout(),
            pcl_memory_auto: Self::default_pcl_memory_auto(),
            pcl_memory_mode: Self::default_pcl_memory_mode(),
            pcl_last_memory: Self::default_pcl_last_memory(),
            pcl_auto_memory_cap: Self::default_pcl_auto_memory_cap(),
        }
    }
}

impl AppConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.version.is_empty() {
            return Err(ConfigError::validation("version", "cannot be empty"));
        }

        self.game.validate()?;
        self.java.validate()?;
        self.download.validate()?;
        self.ui.validate()?;

        Ok(())
    }

    pub fn migrate(&mut self, from_version: &str) -> Result<(), ConfigError> {
        tracing::info!(
            "Migrating config from version {} to {}",
            from_version,
            Self::CURRENT_VERSION
        );

        if from_version == Self::CURRENT_VERSION {
            return Ok(());
        }

        match from_version {
            "0.0.0" => {
                self.migrate_0_0_0_to_0_1_0()?;
            }
            _ => tracing::warn!("Unknown config version {}, using defaults", from_version),
        }

        // S-05 修复: 迁移完成后必须更新 version 字段,
        // 否则每次加载配置都会因 version 仍为旧值而重复执行迁移逻辑
        self.version = Self::CURRENT_VERSION.to_string();
        tracing::info!(
            "Config migration complete, version updated to {}",
            self.version
        );

        Ok(())
    }

    /// 0.0.0 -> 0.1.0 迁移:
    /// - 添加 game_directory 字段（若为空）
    /// - 添加 screenshots_dir 字段（若为空）
    /// - 为 DownloadConfig 设置默认镜像
    /// - 设置默认语言为 zh_CN（若为空）
    fn migrate_0_0_0_to_0_1_0(&mut self) -> Result<(), ConfigError> {
        tracing::info!("Migrating config 0.0.0 -> 0.1.0");

        // game_directory 为空时设默认值（旧配置无此字段）
        if self.game.game_directory.is_empty() {
            self.game.game_directory = ".minecraft".to_string();
        }

        // screenshots_dir 为空时设默认值
        if self.game.screenshots_dir.is_empty() {
            self.game.screenshots_dir = ".minecraft/screenshots".to_string();
        }

        // DownloadConfig mirrors 为空时设置默认镜像
        if self.download.mirrors.is_empty() {
            self.download.mirrors = vec![
                "https://bmclapi2.bangbang93.com".to_string(),
                "https://download.mcbbs.net".to_string(),
            ];
        }

        // 默认语言为 zh_CN（若为空）
        if self.ui.language.is_empty() {
            self.ui.language = "zh_CN".to_string();
        }

        Ok(())
    }
}

impl GameConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.game_directory.is_empty() {
            return Err(ConfigError::validation(
                "game.game_directory",
                "cannot be empty",
            ));
        }
        if self.versions_dir.is_empty() {
            return Err(ConfigError::validation(
                "game.versions_dir",
                "cannot be empty",
            ));
        }
        if self.mods_dir.is_empty() {
            return Err(ConfigError::validation("game.mods_dir", "cannot be empty"));
        }
        if self.saves_dir.is_empty() {
            return Err(ConfigError::validation("game.saves_dir", "cannot be empty"));
        }
        Ok(())
    }
}

impl JavaConfig {
    /// Balanced 预设的默认 JVM 参数（单一来源）
    pub const DEFAULT_JVM_ARGS: &'static str =
        "-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=200";

    /// S-13: 危险 JVM 参数前缀 (可加载任意代码或绕过安全策略, 必须拒绝)
    const DANGEROUS_JVM_ARG_PREFIXES: &'static [&'static str] = &[
        "-agentlib:",
        "-agentpath:",
        "-javaagent:",
        "-Xdebug",
        "-Xrunjdwp:",
        "-Djava.security.manager",
    ];

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.memory_min == 0 {
            return Err(ConfigError::validation(
                "java.memory_min",
                "must be greater than 0",
            ));
        }
        if self.memory_max == 0 {
            return Err(ConfigError::validation(
                "java.memory_max",
                "must be greater than 0",
            ));
        }
        if self.memory_min > self.memory_max {
            return Err(ConfigError::validation(
                "java.memory_min",
                "cannot be greater than memory_max",
            ));
        }
        if self.memory_max > 65536 {
            return Err(ConfigError::validation(
                "java.memory_max",
                "cannot exceed 65536 MB",
            ));
        }

        // S-13 修复: JVM 参数安全验证, 拒绝危险参数
        validate_jvm_args(&self.jvm_args)?;

        // 新增：关闭自动检测时必须指定 java_path
        if !self.auto_detect {
            match &self.java_path {
                None => {
                    return Err(ConfigError::validation(
                        "java.java_path",
                        "auto_detect is false but java_path is not set",
                    ))
                }
                Some(p) if p.trim().is_empty() => {
                    return Err(ConfigError::validation(
                        "java.java_path",
                        "auto_detect is false but java_path is empty",
                    ))
                }
                Some(p) => {
                    // 可选：校验路径是否存在且可执行
                    if !std::path::Path::new(p).exists() {
                        return Err(ConfigError::validation(
                            "java.java_path",
                            format!("java_path does not exist: {}", p),
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// S-13 修复: JVM 参数安全验证
/// 拒绝可加载任意代码或绕过安全策略的危险参数 (如 -javaagent, -agentlib, -Xdebug 等)
pub fn validate_jvm_args(args: &str) -> Result<(), ConfigError> {
    if args.trim().is_empty() {
        return Ok(());
    }
    for arg in args.split_whitespace() {
        for dangerous in JavaConfig::DANGEROUS_JVM_ARG_PREFIXES {
            if arg.starts_with(dangerous) {
                return Err(ConfigError::validation(
                    "java.jvm_args",
                    format!("禁止的 JVM 参数: {} (可能加载任意代码或绕过安全策略)", arg),
                ));
            }
        }
    }
    Ok(())
}

impl DownloadConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.download_dir.is_empty() {
            return Err(ConfigError::validation(
                "download.download_dir",
                "cannot be empty",
            ));
        }

        if self.thread_count == 0 {
            return Err(ConfigError::validation(
                "download.thread_count",
                "must be greater than 0",
            ));
        }

        if self.thread_count > 16 {
            return Err(ConfigError::validation(
                "download.thread_count",
                "cannot exceed 16",
            ));
        }

        // S-14 修复: 镜像 URL 安全验证
        for mirror in &self.mirrors {
            validate_mirror_url(mirror)?;
        }

        Ok(())
    }
}

/// S-14 修复: 下载镜像 URL 安全验证
/// 验证: HTTPS 协议, 非空域名, 拒绝内网/回环地址 (防 SSRF), 检查尾部斜杠
pub fn validate_mirror_url(url_str: &str) -> Result<(), ConfigError> {
    if url_str.trim().is_empty() {
        return Err(ConfigError::validation(
            "download.mirrors",
            "镜像 URL 不能为空",
        ));
    }

    // 必须使用 HTTPS 协议 (防止下载被劫持)
    if !url_str.starts_with("https://") {
        return Err(ConfigError::validation(
            "download.mirrors",
            format!("镜像 URL 必须使用 HTTPS: {}", url_str),
        ));
    }

    // 提取 host 部分 (https:// 后到第一个 / 之前)
    let after_scheme = &url_str[8..]; // skip "https://"
    let host_end = after_scheme.find('/').unwrap_or(after_scheme.len());
    let host_with_port = &after_scheme[..host_end];

    // 去掉端口部分
    let host = host_with_port.split(':').next().unwrap_or("");
    if host.is_empty() {
        return Err(ConfigError::validation(
            "download.mirrors",
            format!("URL 缺少域名: {}", url_str),
        ));
    }

    // 拒绝本地回环/内网地址 (防止 SSRF)
    let is_internal = host == "localhost"
        || host == "127.0.0.1"
        || host == "::1"
        || host.starts_with("192.168.")
        || host.starts_with("10.")
        || host.starts_with("172.16.")
        || host.starts_with("172.17.")
        || host.starts_with("172.18.")
        || host.starts_with("172.19.")
        || host.starts_with("172.20.")
        || host.starts_with("172.21.")
        || host.starts_with("172.22.")
        || host.starts_with("172.23.")
        || host.starts_with("172.24.")
        || host.starts_with("172.25.")
        || host.starts_with("172.26.")
        || host.starts_with("172.27.")
        || host.starts_with("172.28.")
        || host.starts_with("172.29.")
        || host.starts_with("172.30.")
        || host.starts_with("172.31.")
        || host.ends_with(".local");

    if is_internal {
        return Err(ConfigError::validation(
            "download.mirrors",
            format!("镜像 URL 不能使用内网/回环地址: {}", host),
        ));
    }

    // URL 应以 / 结尾 (防止路径拼接错误, 见项目硬约束)
    if !url_str.ends_with('/') {
        tracing::warn!(
            "S-14: 镜像 URL 未以 / 结尾, 可能导致路径拼接错误: {}",
            url_str
        );
    }

    Ok(())
}

impl UiConfig {
    /// 登录有效期默认值（天）
    pub fn default_account_session_days() -> u32 {
        7
    }

    /// 允许的登录有效期天数（0 = 永不过期）
    pub const ACCOUNT_SESSION_DAYS_ALLOWED: [u32; 5] = [0, 7, 14, 30, 90];

    /// 默认界面布局（ZTY 布局是启动器原本的结构，作为主布局）
    pub fn default_layout() -> String {
        "zty".to_string()
    }

    /// 允许的界面布局标识（顺序与前端 UI_LAYOUT_OPTIONS 保持一致）
    pub const LAYOUTS_ALLOWED: [&'static str; 3] = ["zty", "axolotl", "pcl"];

    /// 老版本配置文件里可能残留前端旧命名, 这里做一次归一
    ///
    /// 旧前端曾直接往 localStorage 写 'ZTY' / 'PCL' / 'axolotl' 这类大小写混杂的值,
    /// 若被整体导入到 config.toml, 统一转成小写标识, 避免校验直接失败。
    pub fn normalize_layout(raw: &str) -> String {
        let value = raw.trim().to_ascii_lowercase();
        match value.as_str() {
            "zty" => "zty".to_string(),
            "pcl" => "pcl".to_string(),
            "axolotl" | "美西螈" => "axolotl".to_string(),
            _ => value,
        }
    }

    /// PCL 布局: 默认使用自动配置内存
    pub fn default_pcl_memory_auto() -> bool {
        true
    }

    /// PCL 布局: 默认内存档位
    pub fn default_pcl_memory_mode() -> String {
        "auto".to_string()
    }

    /// 允许的 PCL 内存档位
    pub const PCL_MEMORY_MODES: [&'static str; 2] = ["auto", "custom"];

    /// PCL 布局: 自定义内存的默认值（MB）
    pub fn default_pcl_last_memory() -> u32 {
        4096
    }

    /// 自定义内存允许的范围（MB）
    pub const PCL_MEMORY_RANGE: (u32, u32) = (1024, 32768);

    /// 自动内存上限的默认值: 0 表示前端尚未探测
    pub fn default_pcl_auto_memory_cap() -> u32 {
        0
    }

    /// 按 Minecraft 大版本推导「自动配置」应当分配的堆大小（MB）
    ///
    /// 思路对齐 PCL: 老版本模组生态轻, 给的比例低; 1.13+ 之后普遍吃内存,
    /// 按物理内存的更高比例分配, 并按 512MB 取整。`cap_mb` 由前端按物理内存探测写入。
    pub fn auto_memory_for_version(cap_mb: u32, game_version: Option<&str>) -> u32 {
        if cap_mb < 1024 {
            return 0;
        }
        let major = game_version
            .map(Self::parse_major_minor)
            .unwrap_or((1, 12));
        let ratio = match major {
            (0, _) => 0.35,
            (1, minor) if minor <= 6 => 0.40,
            (1, minor) if minor <= 12 => 0.50,
            (1, minor) if minor <= 16 => 0.60,
            (1, minor) if minor <= 19 => 0.75,
            (1, _) => 0.85,
            _ => 1.0,
        };
        let suggested = (cap_mb as f64 * ratio) as u32;
        // 按 512MB 向下取整, 同时不低于 512MB
        let rounded = (suggested / 512).max(1) * 512;
        rounded.min(cap_mb)
    }

    /// 从 "1.20.1" / "1.7.10" / "20w14a" 这类版本号里取出 (主版本, 次版本)
    fn parse_major_minor(version: &str) -> (u32, u32) {
        let version = version.trim();
        let head = version.split(['-', '+']).next().unwrap_or(version);
        let mut parts = head.split('.');
        let major = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(1);
        let minor = parts
            .next()
            .map(|p| p.trim_matches(|c: char| !c.is_ascii_digit()))
            .and_then(|p| p.parse::<u32>().ok())
            .unwrap_or(0);
        (major, minor)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let valid_themes = ["light", "dark", "auto", "system"];
        if !valid_themes.contains(&self.theme.as_str()) {
            return Err(ConfigError::validation(
                "ui.theme",
                format!("must be one of {:?}", valid_themes),
            ));
        }

        let valid_languages = ["zh_CN", "en_US", "zh_TW"];
        if !valid_languages.contains(&self.language.as_str()) {
            return Err(ConfigError::validation(
                "ui.language",
                format!("must be one of {:?}", valid_languages),
            ));
        }

        if self.window_width < 800 || self.window_width > 3840 {
            return Err(ConfigError::validation(
                "ui.window_width",
                "must be between 800 and 3840",
            ));
        }

        if self.window_height < 600 || self.window_height > 2160 {
            return Err(ConfigError::validation(
                "ui.window_height",
                "must be between 600 and 2160",
            ));
        }

        if !Self::ACCOUNT_SESSION_DAYS_ALLOWED.contains(&self.account_session_days) {
            return Err(ConfigError::validation(
                "ui.account_session_days",
                format!("must be one of {:?}", Self::ACCOUNT_SESSION_DAYS_ALLOWED),
            ));
        }

        if !Self::LAYOUTS_ALLOWED.contains(&self.layout.as_str()) {
            return Err(ConfigError::validation(
                "ui.layout",
                format!("must be one of {:?}", Self::LAYOUTS_ALLOWED),
            ));
        }

        if !Self::PCL_MEMORY_MODES.contains(&self.pcl_memory_mode.as_str()) {
            return Err(ConfigError::validation(
                "ui.pcl_memory_mode",
                format!("must be one of {:?}", Self::PCL_MEMORY_MODES),
            ));
        }

        let (mem_min, mem_max) = Self::PCL_MEMORY_RANGE;
        if self.pcl_last_memory < mem_min || self.pcl_last_memory > mem_max {
            return Err(ConfigError::validation(
                "ui.pcl_last_memory",
                format!("must be between {} and {}", mem_min, mem_max),
            ));
        }

        // 0 表示前端还没探测过, 允许; 探测过就必须落在合理区间
        if self.pcl_auto_memory_cap != 0
            && (self.pcl_auto_memory_cap < mem_min || self.pcl_auto_memory_cap > 65536)
        {
            return Err(ConfigError::validation(
                "ui.pcl_auto_memory_cap",
                format!("must be 0 or between {} and 65536", mem_min),
            ));
        }

        Ok(())
    }
}

// ==================== Patch 更新结构体 ====================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DownloadConfigUpdate {
    // 前端设置页使用 camelCase (downloadDir / speedLimit / threads), 这里统一加别名,
    // 否则 serde 会因字段名不匹配而把它们当成 None, 导致这些设置无法保存.
    #[serde(
        default,
        alias = "downloadDir",
        alias = "download_dir",
        skip_serializing_if = "Option::is_none"
    )]
    pub download_dir: Option<String>,
    #[serde(
        default,
        alias = "speedLimit",
        alias = "maxSpeed",
        alias = "max_speed",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_speed: Option<u32>,
    #[serde(
        default,
        alias = "threads",
        alias = "threadCount",
        alias = "thread_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub thread_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirrors: Option<Vec<String>>,
    #[serde(
        default,
        alias = "curseforgeApiKey",
        alias = "curseforge_api_key",
        skip_serializing_if = "Option::is_none"
    )]
    pub curseforge_api_key: Option<String>,
    /// 下载新版本时默认是否开启版本隔离
    #[serde(
        default,
        alias = "defaultIsolateVersion",
        alias = "default_isolate_version",
        skip_serializing_if = "Option::is_none"
    )]
    pub default_isolate_version: Option<bool>,
}

impl DownloadConfigUpdate {
    pub fn merge_into(&self, config: &mut DownloadConfig) {
        if let Some(ref d) = self.download_dir {
            if !d.is_empty() {
                config.download_dir = d.clone();
            }
        }
        if let Some(speed) = self.max_speed {
            config.max_speed = speed;
        }
        if let Some(t) = self.thread_count {
            if t > 0 {
                config.thread_count = t;
            }
        }
        if let Some(ref s) = self.source {
            if !s.is_empty() {
                config.source = s.clone();
            }
        }
        if let Some(ref m) = self.mirrors {
            if !m.is_empty() {
                config.mirrors = m.clone();
            }
        }
        if let Some(ref key) = self.curseforge_api_key {
            // 允许写入空字符串以清除 Key
            config.curseforge_api_key = key.trim().to_string();
        }
        if let Some(flag) = self.default_isolate_version {
            config.default_isolate_version = flag;
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GameConfigUpdate {
    #[serde(
        default,
        alias = "gameDirectory",
        alias = "game_directory",
        skip_serializing_if = "Option::is_none"
    )]
    pub game_directory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versions_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub natives_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub libraries_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resourcepacks_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saves_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mods_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshots_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_version: Option<String>,
    #[serde(
        default,
        alias = "startMinimized",
        skip_serializing_if = "Option::is_none"
    )]
    pub start_minimized: Option<bool>,
    #[serde(
        default,
        alias = "verifyIntegrityOnLaunch",
        alias = "verify_integrity_on_launch",
        skip_serializing_if = "Option::is_none"
    )]
    pub verify_integrity_on_launch: Option<bool>,
    #[serde(
        default,
        alias = "autoBackupWorlds",
        alias = "auto_backup_worlds",
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_backup_worlds: Option<bool>,
    #[serde(
        default,
        alias = "worldBackupLimit",
        alias = "world_backup_limit",
        skip_serializing_if = "Option::is_none"
    )]
    pub world_backup_limit: Option<u32>,
}

impl GameConfigUpdate {
    pub fn merge_into(&self, config: &mut GameConfig) {
        if let Some(ref d) = self.game_directory {
            if !d.is_empty() {
                config.game_directory = d.clone();
            }
        }
        if let Some(ref d) = self.versions_dir {
            if !d.is_empty() {
                config.versions_dir = d.clone();
            }
        }
        if let Some(ref d) = self.natives_dir {
            if !d.is_empty() {
                config.natives_dir = d.clone();
            }
        }
        if let Some(ref d) = self.libraries_dir {
            if !d.is_empty() {
                config.libraries_dir = d.clone();
            }
        }
        if let Some(ref d) = self.resourcepacks_dir {
            if !d.is_empty() {
                config.resourcepacks_dir = d.clone();
            }
        }
        if let Some(ref d) = self.saves_dir {
            if !d.is_empty() {
                config.saves_dir = d.clone();
            }
        }
        if let Some(ref d) = self.mods_dir {
            if !d.is_empty() {
                config.mods_dir = d.clone();
            }
        }
        if let Some(ref d) = self.screenshots_dir {
            if !d.is_empty() {
                config.screenshots_dir = d.clone();
            }
        }
        if let Some(ref v) = self.selected_version {
            config.selected_version = Some(v.clone());
        }
        if let Some(v) = self.start_minimized {
            config.start_minimized = v;
        }
        if let Some(v) = self.verify_integrity_on_launch {
            config.verify_integrity_on_launch = v;
        }
        if let Some(v) = self.auto_backup_worlds {
            config.auto_backup_worlds = v;
        }
        // 保留备份数量限制在 1~50: 0 会让备份等同于关闭, 过大则占满磁盘
        if let Some(limit) = self.world_backup_limit {
            config.world_backup_limit = limit.clamp(1, 50);
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JavaConfigUpdate {
    #[serde(
        default,
        alias = "path",
        alias = "java_path",
        skip_serializing_if = "Option::is_none"
    )]
    pub java_path: Option<String>,
    #[serde(
        default,
        alias = "autoDetect",
        alias = "auto_detect",
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_detect: Option<bool>,
    #[serde(
        default,
        alias = "minMemory",
        alias = "memory_min",
        skip_serializing_if = "Option::is_none"
    )]
    pub memory_min: Option<u32>,
    #[serde(
        default,
        alias = "maxMemory",
        alias = "memory_max",
        skip_serializing_if = "Option::is_none"
    )]
    pub memory_max: Option<u32>,
    #[serde(
        default,
        alias = "extraArgs",
        alias = "jvm_args",
        skip_serializing_if = "Option::is_none"
    )]
    pub jvm_args: Option<String>,
    /// 按 Java 大版本配置的路径映射 (部分更新: 只覆盖传入的 key)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paths: Option<std::collections::HashMap<String, String>>,
}

impl JavaConfigUpdate {
    pub fn merge_into(&self, config: &mut JavaConfig) {
        if let Some(ref p) = self.java_path {
            config.java_path = Some(p.clone());
        }
        if let Some(a) = self.auto_detect {
            config.auto_detect = a;
        }
        if let Some(m) = self.memory_min {
            if m > 0 {
                config.memory_min = m;
            }
        }
        if let Some(m) = self.memory_max {
            if m > 0 {
                config.memory_max = m;
            }
        }
        if let Some(ref a) = self.jvm_args {
            if !a.is_empty() {
                config.jvm_args = a.clone();
            }
        }
        if let Some(paths) = &self.paths {
            for (version, path) in paths {
                if path.trim().is_empty() {
                    config.paths.remove(version);
                } else {
                    config.paths.insert(version.clone(), path.clone());
                }
            }
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UiConfigUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(
        default,
        alias = "showNews",
        alias = "show_news",
        skip_serializing_if = "Option::is_none"
    )]
    pub show_news: Option<bool>,
    #[serde(
        default,
        alias = "windowWidth",
        alias = "window_width",
        skip_serializing_if = "Option::is_none"
    )]
    pub window_width: Option<u32>,
    #[serde(
        default,
        alias = "windowHeight",
        alias = "window_height",
        skip_serializing_if = "Option::is_none"
    )]
    pub window_height: Option<u32>,
    #[serde(
        default,
        alias = "updateRepo",
        alias = "update_repo",
        skip_serializing_if = "Option::is_none"
    )]
    pub update_repo: Option<String>,
    #[serde(
        default,
        alias = "githubToken",
        alias = "github_token",
        skip_serializing_if = "Option::is_none"
    )]
    pub github_token: Option<String>,
    #[serde(
        default,
        alias = "accountSessionDays",
        alias = "account_session_days",
        skip_serializing_if = "Option::is_none"
    )]
    pub account_session_days: Option<u32>,
    /// 界面布局: axolotl / zty / pcl
    #[serde(default, alias = "layout", skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    /// PCL 布局是否自动配置内存
    #[serde(
        default,
        alias = "pclMemoryAuto",
        alias = "pcl_memory_auto",
        skip_serializing_if = "Option::is_none"
    )]
    pub pcl_memory_auto: Option<bool>,
    /// PCL 内存档位: auto / custom
    #[serde(
        default,
        alias = "pclMemoryMode",
        alias = "pcl_memory_mode",
        skip_serializing_if = "Option::is_none"
    )]
    pub pcl_memory_mode: Option<String>,
    /// PCL 自定义内存（MB）
    #[serde(
        default,
        alias = "pclLastMemory",
        alias = "pcl_last_memory",
        skip_serializing_if = "Option::is_none"
    )]
    pub pcl_last_memory: Option<u32>,
    /// 自动配置内存时允许使用的最大值（MB）, 0 = 未探测
    #[serde(
        default,
        alias = "pclAutoMemoryCap",
        alias = "pcl_auto_memory_cap",
        skip_serializing_if = "Option::is_none"
    )]
    pub pcl_auto_memory_cap: Option<u32>,
}

impl UiConfigUpdate {
    pub fn merge_into(&self, config: &mut UiConfig) -> Result<(), ConfigError> {
        if let Some(ref theme) = self.theme {
            if theme.is_empty() {
                return Err(ConfigError::validation("ui.theme", "cannot be empty"));
            }
            config.theme = theme.clone();
        }
        if let Some(ref language) = self.language {
            if language.is_empty() {
                return Err(ConfigError::validation("ui.language", "cannot be empty"));
            }
            config.language = language.clone();
        }
        if let Some(show_news) = self.show_news {
            config.show_news = show_news;
        }
        if let Some(width) = self.window_width {
            config.window_width = width;
        }
        if let Some(height) = self.window_height {
            config.window_height = height;
        }
        if let Some(ref repo) = self.update_repo {
            let repo = repo.trim();
            if !repo.is_empty() {
                if repo.contains(char::is_whitespace) || !repo.contains('/') {
                    return Err(ConfigError::validation("ui.updateRepo", "expected owner/repo"));
                }
            }
            config.update_repo = repo.to_string();
        }
        if let Some(ref token) = self.github_token {
            config.github_token = token.trim().to_string();
        }
        if let Some(days) = self.account_session_days {
            if !UiConfig::ACCOUNT_SESSION_DAYS_ALLOWED.contains(&days) {
                return Err(ConfigError::validation(
                    "ui.account_session_days",
                    format!("must be one of {:?}", UiConfig::ACCOUNT_SESSION_DAYS_ALLOWED),
                ));
            }
            config.account_session_days = days;
        }
        if let Some(ref layout) = self.layout {
            let layout = UiConfig::normalize_layout(layout);
            if !UiConfig::LAYOUTS_ALLOWED.contains(&layout.as_str()) {
                return Err(ConfigError::validation(
                    "ui.layout",
                    format!("must be one of {:?}", UiConfig::LAYOUTS_ALLOWED),
                ));
            }
            config.layout = layout;
        }
        if let Some(ref mode) = self.pcl_memory_mode {
            let mode = mode.trim().to_ascii_lowercase();
            if !UiConfig::PCL_MEMORY_MODES.contains(&mode.as_str()) {
                return Err(ConfigError::validation(
                    "ui.pcl_memory_mode",
                    format!("must be one of {:?}", UiConfig::PCL_MEMORY_MODES),
                ));
            }
            // 档位与布尔开关互为镜像, 在这里统一, 避免前端只改一个导致状态不一致
            config.pcl_memory_auto = mode == "auto";
            config.pcl_memory_mode = mode;
        } else if let Some(auto) = self.pcl_memory_auto {
            config.pcl_memory_mode = if auto { "auto".to_string() } else { "custom".to_string() };
        }
        if let Some(memory) = self.pcl_last_memory {
            let (mem_min, mem_max) = UiConfig::PCL_MEMORY_RANGE;
            if memory < mem_min || memory > mem_max {
                return Err(ConfigError::validation(
                    "ui.pcl_last_memory",
                    format!("must be between {} and {}", mem_min, mem_max),
                ));
            }
            config.pcl_last_memory = memory;
        }
        if let Some(cap) = self.pcl_auto_memory_cap {
            if cap != 0 && cap < UiConfig::PCL_MEMORY_RANGE.0 {
                return Err(ConfigError::validation(
                    "ui.pcl_auto_memory_cap",
                    format!("must be 0 or at least {} MB", UiConfig::PCL_MEMORY_RANGE.0),
                ));
            }
            config.pcl_auto_memory_cap = cap;
        }
        Ok(())
    }
}

// ==================== SkinConfig Update 结构体 ====================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SkinConfigUpdate {
    #[serde(
        default,
        alias = "authlibInjectorEnabled",
        alias = "authlib_injector_enabled",
        skip_serializing_if = "Option::is_none"
    )]
    pub authlib_injector_enabled: Option<bool>,
    #[serde(
        default,
        alias = "offlineSkinServerUrl",
        alias = "offline_skin_server_url",
        skip_serializing_if = "Option::is_none"
    )]
    pub offline_skin_server_url: Option<String>,
    #[serde(
        default,
        alias = "offlineSkinDir",
        alias = "offline_skin_dir",
        skip_serializing_if = "Option::is_none"
    )]
    pub offline_skin_dir: Option<String>,
    #[serde(
        default,
        alias = "littleskinClientId",
        alias = "littleskin_client_id",
        skip_serializing_if = "Option::is_none"
    )]
    pub littleskin_client_id: Option<String>,
    #[serde(
        default,
        alias = "littleskinClientSecret",
        alias = "littleskin_client_secret",
        skip_serializing_if = "Option::is_none"
    )]
    pub littleskin_client_secret: Option<String>,
    #[serde(
        default,
        alias = "littleskinRedirectUri",
        alias = "littleskin_redirect_uri",
        skip_serializing_if = "Option::is_none"
    )]
    pub littleskin_redirect_uri: Option<String>,
}

impl SkinConfigUpdate {
    pub fn merge_into(&self, config: &mut SkinConfig) {
        if let Some(enabled) = self.authlib_injector_enabled {
            config.authlib_injector_enabled = enabled;
        }
        if let Some(ref url) = self.offline_skin_server_url {
            if !url.is_empty() {
                config.offline_skin_server_url = url.clone();
            }
        }
        if let Some(ref dir) = self.offline_skin_dir {
            if !dir.is_empty() {
                config.offline_skin_dir = dir.clone();
            }
        }
        if let Some(ref id) = self.littleskin_client_id {
            config.littleskin_client_id = id.trim().to_string();
        }
        if let Some(ref secret) = self.littleskin_client_secret {
            config.littleskin_client_secret = secret.trim().to_string();
        }
        if let Some(ref uri) = self.littleskin_redirect_uri {
            if !uri.trim().is_empty() {
                config.littleskin_redirect_uri = uri.trim().to_string();
            }
        }
    }
}
