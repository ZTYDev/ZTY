use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaVersion {
    pub path: String,
    pub version: String,
    pub arch: String,
    pub valid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaScanResult {
    pub found_javas: Vec<JavaVersion>,
    pub recommended_java: Option<JavaVersion>,
    pub scan_paths: Vec<String>,
}

pub struct JavaScanner {
    java_versions: Vec<JavaVersion>,
}

impl JavaScanner {
    pub fn new() -> Self {
        Self {
            java_versions: Vec::new(),
        }
    }

    pub fn scan_system_java(&mut self) -> JavaScanResult {
        info!("开始扫描系统 Java 版本...");
        self.java_versions.clear();

        // 扫描 PATH 环境变量中的 Java
        self.scan_path_java();

        // 扫描常见 Java 安装目录
        self.scan_common_java_dirs();

        // 验证所有找到的 Java 版本
        self.validate_java_versions();

        // 按版本排序 (从高到低)
        self.java_versions.sort_by(|a, b| {
            let a_ver = Self::parse_version_number(&a.version);
            let b_ver = Self::parse_version_number(&b.version);
            b_ver.cmp(&a_ver)
        });

        // 推荐最合适的 Java 版本
        let recommended = self.find_recommended_java();
        let scan_paths = self.get_scan_paths();

        info!("Java 扫描完成，找到 {} 个版本", self.java_versions.len());

        JavaScanResult {
            found_javas: self.java_versions.clone(),
            recommended_java: recommended,
            scan_paths,
        }
    }

    fn scan_path_java(&mut self) {
        // PATH 只检查每项目录下直接的 java 可执行文件。
        // 原实现会递归扫描每个 PATH 目录 (深度 8), 扫描 C:\Windows 这类目录时
        // 会耗费数分钟, 表现为「点击自动检测后未响应」。
        if let Ok(path_env) = std::env::var("PATH") {
            let paths: Vec<&str> = if cfg!(windows) {
                path_env.split(';').collect()
            } else {
                path_env.split(':').collect()
            };

            #[cfg(windows)]
            let candidates = ["java.exe", "javaw.exe"];
            #[cfg(not(windows))]
            let candidates = ["java", "javaw"];

            for path in paths {
                let dir = PathBuf::from(path);
                if !dir.is_dir() {
                    continue;
                }
                for name in candidates {
                    let java_path = dir.join(name);
                    if !java_path.is_file() {
                        continue;
                    }
                    let path_str = java_path.to_string_lossy().into_owned();
                    if self.java_versions.iter().any(|j| j.path == path_str) {
                        continue;
                    }
                    if let Some((version, arch)) = self.get_java_version_info(&java_path) {
                        if !version.is_empty() {
                            info!(
                                "发现 Java(PATH): {} (版本: {}, 架构: {})",
                                java_path.display(),
                                version,
                                arch
                            );
                            self.java_versions.push(JavaVersion {
                                path: path_str,
                                version,
                                arch,
                                valid: true,
                            });
                        }
                    }
                }
            }
        }
    }

    fn scan_common_java_dirs(&mut self) {
        let common_dirs = self.get_common_java_dirs();

        for dir in common_dirs {
            if dir.exists() {
                self.scan_java_in_directory(&dir);
            }
        }
    }

    #[cfg(windows)]
    fn get_common_java_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        let program_files = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
        let program_files_x86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
        let local_appdata = std::env::var("LOCALAPPDATA").unwrap_or_default();

        // Minecraft runtime 目录
        if let Ok(app_data) = std::env::var("APPDATA") {
            dirs.push(PathBuf::from(&app_data).join(".minecraft").join("runtime").join("temurin"));
            dirs.push(PathBuf::from(&app_data).join(".minecraft").join("runtime"));
        }

        // 常见的 Java 安装位置
        dirs.push(PathBuf::from(&program_files).join("Java"));
        dirs.push(PathBuf::from(&program_files_x86).join("Java"));
        dirs.push(PathBuf::from(&program_files).join("Eclipse Adoptium"));
        dirs.push(PathBuf::from(&program_files_x86).join("Eclipse Adoptium"));
        dirs.push(PathBuf::from(&program_files).join("Eclipse Foundation"));
        dirs.push(PathBuf::from(&program_files).join("Zulu"));
        dirs.push(PathBuf::from(&program_files_x86).join("Zulu"));
        dirs.push(PathBuf::from(&program_files).join("Microsoft"));
        dirs.push(PathBuf::from(&program_files).join("Amazon Corretto"));
        dirs.push(PathBuf::from(&program_files).join("GraalVM"));
        dirs.push(PathBuf::from(&program_files).join("BellSoft"));
        dirs.push(PathBuf::from(&program_files).join("Semeru"));
        dirs.push(PathBuf::from(&program_files).join("SapMachine"));
        dirs.push(PathBuf::from(&program_files).join("RedHat"));
        dirs.push(PathBuf::from(&program_files).join("ojdkbuild"));
        dirs.push(PathBuf::from(&local_appdata).join("Programs").join("Java"));
        
        // JetBrains IDE 自带的 Java
        if let Ok(jetbrains_dirs) = glob::glob(&format!("{} JetBrains\\IntelliJ IDEA*", program_files)) {
            for dir in jetbrains_dirs.filter_map(|d| d.ok()) {
                let jbr_dir = dir.join("jbr").join("bin");
                if jbr_dir.exists() {
                    dirs.push(jbr_dir);
                }
            }
        }

        dirs
    }

    #[cfg(not(windows))]
    fn get_common_java_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        let home = dirs::home_dir().unwrap_or_default();

        // macOS
        if cfg!(target_os = "macos") {
            dirs.push(PathBuf::from("/Library/Java/JavaVirtualMachines"));
            dirs.push(PathBuf::from("/System/Library/Java/JavaVirtualMachines"));
            dirs.push(home.join(".jabba").join("jdk"));
            dirs.push(home.join(".sdkman").join("candidates").join("java"));
            dirs.push(home.join("Library").join("Java").join("JavaVirtualMachines"));
        }

        // Linux
        if cfg!(target_os = "linux") {
            dirs.push(PathBuf::from("/usr/lib/jvm"));
            dirs.push(PathBuf::from("/usr/java"));
            dirs.push(PathBuf::from("/opt/java"));
            dirs.push(PathBuf::from("/usr/local/lib/jvm"));
            dirs.push(home.join(".jabba").join("jdk"));
            dirs.push(home.join(".sdkman").join("candidates").join("java"));
        }

        dirs
    }

    fn scan_java_in_directory(&mut self, dir: &PathBuf) {
        // Bug JD-14 修复: 增加已访问集合与深度限制, 跳过符号链接目录,
        // 防止符号链接循环导致无限递归和栈溢出.
        let mut visited: HashSet<PathBuf> = HashSet::new();
        const MAX_DEPTH: u32 = 8;
        self.scan_java_in_directory_inner(dir, 0, MAX_DEPTH, &mut visited);
    }

    fn scan_java_in_directory_inner(
        &mut self,
        dir: &PathBuf,
        depth: u32,
        max_depth: u32,
        visited: &mut HashSet<PathBuf>,
    ) {
        if depth > max_depth {
            return;
        }
        if !dir.exists() || !dir.is_dir() {
            return;
        }
        // 规范化路径用于去重
        let canon = match std::fs::canonicalize(dir) {
            Ok(c) => c,
            Err(_) => return,
        };
        if !visited.insert(canon) {
            // 已访问过，跳过避免循环
            return;
        }

        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let path = entry.path();

                // 检查是否是 java 可执行文件
                if self.is_java_executable(&path) {
                    if let Some((version, arch)) = self.get_java_version_info(&path) {
                        if !version.is_empty()
                            && !self.java_versions.iter().any(|j| j.path == path.to_string_lossy())
                        {
                            // 克隆用于日志
                            let version_clone = version.clone();
                            let arch_clone = arch.clone();

                            self.java_versions.push(JavaVersion {
                                path: path.to_string_lossy().into_owned(),
                                version,
                                arch,
                                valid: true,
                            });
                            info!("发现 Java: {} (版本: {}, 架构: {})", path.display(), version_clone, arch_clone);
                        }
                    }
                }

                // 仅对真实目录递归，跳过符号链接
                if path.is_dir() && !path.is_symlink() {
                    self.scan_java_in_directory_inner(&path, depth + 1, max_depth, visited);
                }
            }
        }
    }

    fn is_java_executable(&self, path: &PathBuf) -> bool {
        let file_name = path.file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_default();

        #[cfg(windows)]
        {
            file_name == "java.exe" || file_name == "javaw.exe"
        }

        #[cfg(not(windows))]
        {
            file_name == "java" || file_name == "javaw"
        }
    }

    pub fn get_java_version_info(&self, java_path: &PathBuf) -> Option<(String, String)> {
        // Bug JD-15 修复: 原 Command::output() 无超时, 可能永久阻塞.
        // 改为 spawn + 等待线程 + 超时杀进程.
        use std::sync::mpsc;
        let mut cmd = Command::new(java_path);
        cmd.arg("-version")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        // 隐藏控制台窗口, 避免扫描 Java 时闪出黑色 java.exe 窗口
        crate::utils::hide_console_window(&mut cmd);

        let (tx, rx) = mpsc::channel();
        let child_result = cmd.spawn();
        let mut child = child_result.ok()?;

        let pid = child.id();
        let tx_clone = tx.clone();
        let wait_handle = std::thread::spawn(move || {
            let output = child.wait_with_output();
            let _ = tx_clone.send(output);
        });

        // 超时 5 秒
        match rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(Ok(output)) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stdout = String::from_utf8_lossy(&output.stdout);
                let combined = format!("{}\n{}", stdout, stderr);
                let version = self.parse_java_version(&combined)?;
                let arch = self.parse_java_arch(&combined);
                Some((version, arch))
            }
            _ => {
                // 超时或失败：尝试杀进程
                #[cfg(unix)]
                {
                    unsafe { libc::kill(pid as i32, libc::SIGKILL); }
                }
                #[cfg(windows)]
                {
                    let mut kill_cmd = Command::new("taskkill");
                    kill_cmd.args(["/PID", &pid.to_string(), "/F"]);
                    crate::utils::hide_console_window(&mut kill_cmd);
                    let _ = kill_cmd.output();
                }
                let _ = wait_handle.join();
                warn!("java -version 执行超时: {}", java_path.display());
                None
            }
        }
    }

    fn parse_java_version(&self, output: &str) -> Option<String> {
        for line in output.lines() {
            if line.contains("version") {
                // 提取版本号，例如："1.8.0_312" 或 "17.0.1"
                if let Some(start) = line.find('"') {
                    if let Some(end) = line[start+1..].find('"') {
                        let version = &line[start+1..start+1+end];
                        return Some(Self::normalize_java_version(version));
                    }
                }
            }
        }
        None
    }

    fn parse_java_arch(&self, output: &str) -> String {
        // Bug JD-22 修复: 大小写不敏感匹配, 某些 Java 发行版输出 "64-bit" 而非 "64-Bit".
        let lower = output.to_lowercase();
        if lower.contains("64-bit") {
            return "x64".to_string();
        }
        if lower.contains("32-bit") {
            return "x86".to_string();
        }

        // Bug JD-21 修复: 默认回退分支需覆盖 aarch64, 原代码仅处理 x86_64,
        // aarch64 系统会错误返回 "x86".
        if cfg!(target_arch = "x86_64") {
            "x64".to_string()
        } else if cfg!(target_arch = "aarch64") {
            "aarch64".to_string()
        } else {
            "x86".to_string()
        }
    }

    fn normalize_java_version(version: &str) -> String {
        // 处理类似 "1.8.0_312" 的格式
        if version.starts_with("1.") {
            if let Some(dot_pos) = version.find('.') {
                if let Some(dot_pos2) = version[dot_pos+1..].find('.') {
                    if let Some(underscore_pos) = version[dot_pos+dot_pos2+2..].find('_') {
                        return version[dot_pos+1..dot_pos+1+dot_pos2].to_string();
                    }
                    return version[dot_pos+1..dot_pos+1+dot_pos2].to_string();
                }
            }
        }

        // 处理类似 "17.0.1" 的格式 - 提取主版本号
        version.split('.').next().unwrap_or(version).to_string()
    }

    fn parse_version_number(version: &str) -> u32 {
        version.parse().unwrap_or(0)
    }

    fn validate_java_versions(&mut self) {
        self.java_versions.retain(|java| {
            // 检查文件是否存在
            if !PathBuf::from(&java.path).exists() {
                warn!("Java 路径不存在: {}", java.path);
                return false;
            }

            // 检查版本号是否有效
            if java.version.is_empty() {
                warn!("Java 版本号无效: {}", java.path);
                return false;
            }

            true
        });
    }

    fn find_recommended_java(&self) -> Option<JavaVersion> {
        // 推荐的 Java 版本顺序: 21, 17, 11, 8
        let preferred_versions = [21, 17, 11, 8];

        // Bug JD-10 修复: 原逻辑找到首个匹配版本后若架构非 x64 就跳到下一个 preferred,
        // 丢失同版本其他安装. 改为在同版本内优先找 x64, 再选任意架构.
        for &preferred in &preferred_versions {
            // 先找该版本的 x64 架构
            if let Some(java) = self.java_versions.iter().find(|j| {
                let ver = Self::parse_version_number(&j.version);
                ver == preferred && j.arch == "x64"
            }) {
                return Some(java.clone());
            }
            // 该版本无 x64, 则取该版本任意架构的第一个
            if let Some(java) = self.java_versions.iter().find(|j| {
                let ver = Self::parse_version_number(&j.version);
                ver == preferred
            }) {
                return Some(java.clone());
            }
        }

        // 如果没有找到推荐的版本，返回最新的版本
        self.java_versions.first().cloned()
    }

    fn get_scan_paths(&self) -> Vec<String> {
        let mut paths = Vec::new();
        
        // PATH 环境变量
        if let Ok(path_env) = std::env::var("PATH") {
            if cfg!(windows) {
                paths.extend(path_env.split(';').map(|s| s.to_string()));
            } else {
                paths.extend(path_env.split(':').map(|s| s.to_string()));
            }
        }

        // 常见目录
        paths.extend(self.get_common_java_dirs()
            .iter()
            .map(|p| p.to_string_lossy().into_owned()));

        paths
    }

    pub fn get_java_versions(&self) -> Vec<JavaVersion> {
        self.java_versions.clone()
    }
}

impl Default for JavaScanner {
    fn default() -> Self {
        Self::new()
    }
}
