//! Forge / NeoForge 原生安装器 (processors) 实现.
//!
//! 不再调用官方 installer.jar 的 `--installClient`:
//! - 自行解析 install_profile.json 的 data / processors / libraries
//! - 复用启动器下载器 (BMCLAPI 镜像、全局限速、取消、进度)
//! - 按顺序执行 processor, 并校验 outputs 里的 SHA1
//! - 产物写入 libraries 目录, 与官方 installer 的结果一致
//!
//! 仅处理客户端 (side=client), 服务端安装不在启动器范围内.
//! 旧版 Forge (无 processors) 走 legacy 分支, 直接释放 installer 内置的 universal jar.

mod artifact;
mod processor;
mod profile;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sha1::{Digest, Sha1};
use tracing::info;

use crate::managers::minecraft_downloader::MinecraftDownloader;

use artifact::{is_sha1, ArtifactResolver, Coordinate};
use profile::InstallProfile;

/// 安装进度回调: (0.0~1.0, 面向用户的描述)
pub type ProgressCallback = Arc<dyn Fn(f64, String) + Send + Sync>;

/// 原版客户端映射文件 (client_mappings) 的下载信息.
///
/// Forge/NeoForge installer 中有一个 `DOWNLOAD_MOJMAPS` processor, 它会直接访问
/// launchermeta.mojang.com 下载映射. 国内网络下这个直连经常超时, 导致整个安装失败.
/// 启动器先通过镜像下载同一份映射文件, 再跳过该 processor.
pub struct MappingsSource {
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<i64>,
}

/// 单次原生安装的输入
pub struct InstallerRequest<'a> {
    /// 加载器显示名, 仅用于日志/错误信息 (如 "Forge")
    pub loader_name: &'a str,
    /// 加载器版本 (如 "47.4.10" / "21.1.80")
    pub loader_version: &'a str,
    /// 目标 Minecraft 版本 (如 "1.20.1")
    pub mc_version: &'a str,
    /// 游戏根目录 (`{ROOT}`)
    pub game_dir: &'a Path,
    /// libraries 目录
    pub libraries_dir: &'a Path,
    /// 已下载好的 installer.jar
    pub installer_path: &'a Path,
    /// 原版客户端 jar (`{MINECRAFT_JAR}`)
    pub mc_jar: &'a Path,
    /// 原版 client_mappings 的落盘路径 (可选)
    pub mappings_path: Option<&'a Path>,
    /// 原版 client_mappings 下载信息 (可选). 提供时启动器会用镜像预下载并跳过
    /// installer 的 DOWNLOAD_MOJMAPS processor, 避免直连 Mojang 失败.
    pub mappings_source: Option<MappingsSource>,
    /// 用于执行 processor 的 Java 可执行文件 (优先控制台版 java)
    pub java_path: &'a Path,
    /// 安装期缓存目录 (installer 内部 data 文件的释放位置、processor 日志)
    pub cache_dir: &'a Path,
    pub downloader: &'a MinecraftDownloader,
    pub cancel: Option<Arc<AtomicBool>>,
    pub progress: Option<ProgressCallback>,
}

/// 安装结果
pub struct InstallOutcome {
    /// 生成的打补丁客户端 jar
    pub client_jar: Option<PathBuf>,
    /// install_profile 声明的加载器版本 ID (用于清理残留版本目录)
    pub profile_version: Option<String>,
}

/// 执行一次完整的客户端原生安装
pub async fn install_client(req: &InstallerRequest<'_>) -> Result<InstallOutcome, String> {
    let profile = InstallProfile::read_from_jar(req.installer_path)?;

    // 旧版 Forge: 没有 processors, 只有 install.filePath
    if profile.is_legacy() {
        info!(
            "[{} {}] install_profile 无 processors, 走旧版释放流程",
            req.loader_name, req.loader_version
        );
        return legacy_install(req, &profile).await;
    }

    let resolver = ArtifactResolver {
        profile: &profile,
        libraries_dir: req.libraries_dir,
        mc_jar: req.mc_jar,
        mappings_path: req.mappings_path,
    };

    // 1. 建立 data 变量表
    let mut vars: HashMap<String, String> = HashMap::new();
    vars.insert("SIDE".to_string(), "client".to_string());
    vars.insert(
        "MINECRAFT_JAR".to_string(),
        req.mc_jar.to_string_lossy().into_owned(),
    );
    vars.insert("MINECRAFT_VERSION".to_string(), req.mc_version.to_string());
    vars.insert(
        "ROOT".to_string(),
        req.game_dir.to_string_lossy().into_owned(),
    );
    vars.insert(
        "INSTALLER".to_string(),
        req.installer_path.to_string_lossy().into_owned(),
    );
    vars.insert(
        "LIBRARY_DIR".to_string(),
        req.libraries_dir.to_string_lossy().into_owned(),
    );

    for (key, raw) in profile.client_data() {
        let value = resolve_data_value(&raw, &vars, &resolver, req.installer_path, req.cache_dir)?;
        vars.insert(key, value);
    }

    // 2. 下载 install_profile.libraries
    let client_processors: Vec<&profile::ProcessorProfile> =
        profile.processors.iter().filter(|p| is_client_processor(p)).collect();
    // 统计实际需要下载的库数量 (按目标路径去重, 跳过无下载信息的条目)
    let mut count_seen: HashSet<PathBuf> = HashSet::new();
    let lib_total = profile
        .libraries
        .iter()
        .filter_map(|lib| lib.downloads.as_ref().and_then(|d| d.artifact.as_ref()))
        .filter(|artifact| count_seen.insert(req.libraries_dir.join(&artifact.path)))
        .count()
        .max(1);
    let mut lib_done = 0usize;

    let mut downloaded: HashSet<PathBuf> = HashSet::new();
    for lib in &profile.libraries {
        check_cancelled(&req.cancel)?;

        let Some(artifact) = lib.downloads.as_ref().and_then(|d| d.artifact.as_ref()) else {
            continue;
        };
        let target = req.libraries_dir.join(&artifact.path);
        if !downloaded.insert(target.clone()) {
            continue;
        }

        if let Some(cb) = &req.progress {
            let fraction = 0.60 * (lib_done as f64 / lib_total as f64);
            cb(
                fraction,
                format!(
                    "正在下载 {} 依赖 {}/{}",
                    req.loader_name,
                    lib_done + 1,
                    lib_total
                ),
            );
        }

        let urls = artifact::url_candidates(&artifact.url, &artifact.path);
        req.downloader
            .download_url_to(
                &urls,
                &target,
                artifact.size,
                artifact.sha1.as_deref(),
                req.cancel.clone(),
            )
            .await
            .map_err(|e| format!("下载 {} 失败: {}", lib.name, e))?;

        lib_done += 1;
    }

    // 2.5 预下载原版客户端映射 (通过启动器镜像), 并跳过 installer 的 DOWNLOAD_MOJMAPS processor.
    //
    // installer 的 DOWNLOAD_MOJMAPS processor 会直接访问 launchermeta.mojang.com,
    // 国内网络下经常超时, 导致整个补丁安装失败. 这里先下载同一份文件, 再跳过该 processor.
    let mut skip_mojmaps_index: Option<usize> = None;
    if let Some(source) = &req.mappings_source {
        if let Some((index, proc)) = client_processors
            .iter()
            .enumerate()
            .find(|(_, proc)| proc.args.iter().any(|arg| arg == "DOWNLOAD_MOJMAPS"))
        {
            let mut args: Vec<String> = Vec::with_capacity(proc.args.len());
            for arg in &proc.args {
                args.push(substitute(arg, &vars, &resolver)?);
            }
            if let Some(out_pos) = args.iter().position(|arg| arg == "--output") {
                if let Some(out_value) = args.get(out_pos + 1) {
                    let output_path = PathBuf::from(out_value);
                    if let Some(parent) = output_path.parent() {
                        std::fs::create_dir_all(parent).ok();
                    }

                    if let Some(cb) = &req.progress {
                        cb(0.60, format!("正在下载 {} 原版映射...", req.loader_name));
                    }

                    let mirror = req.downloader.sources.replace_version_url(&source.url);
                    let mut urls = vec![mirror];
                    if !urls.iter().any(|url| url == &source.url) {
                        urls.push(source.url.clone());
                    }
                    info!(
                        "[{}] 预下载原版映射: {:?} (跳过 DOWNLOAD_MOJMAPS processor)",
                        req.loader_name, output_path
                    );
                    req.downloader
                        .download_url_to(
                            &urls,
                            &output_path,
                            source.size,
                            source.sha1.as_deref(),
                            req.cancel.clone(),
                        )
                        .await
                        .map_err(|e| {
                            format!("下载 {} 原版映射失败: {}", req.loader_name, e)
                        })?;
                    skip_mojmaps_index = Some(index);
                }
            }
        }
    }

    // 3. 确保 processor 的 jar 与 classpath 均已就位
    for proc in &client_processors {
        check_cancelled(&req.cancel)?;
        for coord in std::iter::once(&proc.jar).chain(proc.classpath.iter()) {
            let resolved = resolver.resolve(coord)?;
            if resolved.path.exists() {
                continue;
            }
            if resolved.urls.is_empty() {
                return Err(format!(
                    "{} 缺少 processor 依赖: {} ({:?})",
                    req.loader_name, coord, resolved.path
                ));
            }
            info!(
                "[{}] 补下载 processor 依赖: {}",
                req.loader_name, coord
            );
            req.downloader
                .download_url_to(
                    &resolved.urls,
                    &resolved.path,
                    resolved.size,
                    resolved.sha1.as_deref(),
                    req.cancel.clone(),
                )
                .await
                .map_err(|e| format!("下载 processor 依赖 {} 失败: {}", coord, e))?;
        }
    }

    // 4. 依次执行 processors
    let logs_dir = req.cache_dir.join("processor-logs");
    std::fs::create_dir_all(&logs_dir).ok();
    let processor_total = client_processors.len().max(1);

    for (processor_index, proc) in client_processors.iter().enumerate() {
        check_cancelled(&req.cancel)?;

        // 映射文件已由启动器通过镜像预下载, 跳过 installer 的直连下载 processor
        if skip_mojmaps_index == Some(processor_index) {
            info!(
                "[{}] 跳过 processor {} (原版映射已预下载)",
                req.loader_name,
                processor_index + 1
            );
            continue;
        }

        let jar_artifact = resolver.resolve(&proc.jar)?;
        if !jar_artifact.path.exists() {
            return Err(format!(
                "{} 的 processor jar 不存在: {:?}",
                req.loader_name, jar_artifact.path
            ));
        }

        let mut classpath: Vec<PathBuf> = Vec::with_capacity(proc.classpath.len() + 1);
        classpath.push(jar_artifact.path.clone());
        for coord in &proc.classpath {
            let resolved = resolver.resolve(coord)?;
            if !resolved.path.exists() {
                return Err(format!(
                    "{} 的 processor classpath 缺失: {} ({:?})",
                    req.loader_name, coord, resolved.path
                ));
            }
            if !classpath.iter().any(|p| p == &resolved.path) {
                classpath.push(resolved.path);
            }
        }

        let main_class = processor::main_class_from_jar(&jar_artifact.path)?;

        let mut args: Vec<String> = Vec::with_capacity(proc.args.len());
        for arg in &proc.args {
            args.push(substitute(arg, &vars, &resolver)?);
        }

        if let Some(cb) = &req.progress {
            let fraction = 0.60 + 0.35 * (processor_index as f64 / processor_total as f64);
            cb(
                fraction,
                format!(
                    "正在应用 {} 补丁 {}/{}: {}",
                    req.loader_name,
                    processor_index + 1,
                    client_processors.len(),
                    main_class
                ),
            );
        }

        let log_path = logs_dir.join(format!("processor-{}.log", processor_index));
        let java_path = req.java_path.to_path_buf();
        let work_dir = req.game_dir.to_path_buf();
        let cancel = req.cancel.clone();
        info!(
            "[{}] 执行 processor: {} (args={:?})",
            req.loader_name, main_class, args
        );

        tokio::task::spawn_blocking(move || {
            processor::run(
                &java_path,
                &classpath,
                &main_class,
                &args,
                &work_dir,
                &log_path,
                cancel,
                Duration::from_secs(900),
            )
        })
        .await
        .map_err(|e| format!("processor 任务调度失败: {}", e))??;

        validate_outputs(req, &profile, proc, &vars, &resolver).await?;
    }

    // 5. 校验最终产物
    let client_jar = match vars.get("PATCHED") {
        Some(path) => {
            let path = PathBuf::from(path);
            verify_patched_jar(&path)?;
            Some(path)
        }
        None => None,
    };

    if let Some(cb) = &req.progress {
        cb(1.0, format!("{} 补丁安装完成", req.loader_name));
    }

    Ok(InstallOutcome {
        client_jar,
        profile_version: profile.version.clone(),
    })
}

/// 旧版 Forge: 释放 installer 内置的 universal jar
async fn legacy_install(
    req: &InstallerRequest<'_>,
    profile: &InstallProfile,
) -> Result<InstallOutcome, String> {
    let install = profile
        .install
        .as_ref()
        .ok_or_else(|| format!("{} installer 缺少 install 配置", req.loader_name))?;

    let file_path = install
        .file_path
        .as_deref()
        .ok_or_else(|| format!("{} installer 缺少 install.filePath", req.loader_name))?;
    let target_coord = install
        .path
        .as_deref()
        .ok_or_else(|| format!("{} installer 缺少 install.path", req.loader_name))?;

    let coord = Coordinate::parse(target_coord)?;
    let target = req.libraries_dir.join(coord.maven_path());
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).ok();
    }

    let extracted = extract_installer_entry(req.installer_path, file_path, req.cache_dir)?;
    tokio::fs::copy(&extracted, &target)
        .await
        .map_err(|e| format!("释放 {} 失败: {}", file_path, e))?;

    if let Some(cb) = &req.progress {
        cb(1.0, format!("{} 安装完成", req.loader_name));
    }

    Ok(InstallOutcome {
        client_jar: Some(target),
        profile_version: profile.version.clone(),
    })
}

/// processor 是否适用于客户端
fn is_client_processor(proc: &profile::ProcessorProfile) -> bool {
    proc.sides.is_empty() || proc.sides.iter().any(|s| s == "client")
}

fn check_cancelled(cancel: &Option<Arc<AtomicBool>>) -> Result<(), String> {
    match cancel {
        Some(flag) if flag.load(Ordering::SeqCst) => Err("启动已取消".to_string()),
        _ => Ok(()),
    }
}

/// 解析 data 变量值
fn resolve_data_value(
    raw: &str,
    vars: &HashMap<String, String>,
    resolver: &ArtifactResolver<'_>,
    installer_path: &Path,
    cache_dir: &Path,
) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }

    // 'literal' -> literal
    if raw.len() >= 2 && raw.starts_with('\'') && raw.ends_with('\'') {
        return Ok(raw[1..raw.len() - 1].to_string());
    }

    // /data/client.lzma -> 从 installer 中释放后返回绝对路径
    if let Some(relative) = raw.strip_prefix('/') {
        let extracted = extract_installer_entry(installer_path, relative, cache_dir)?;
        return Ok(extracted.to_string_lossy().into_owned());
    }

    substitute(raw, vars, resolver)
}

/// 替换字符串中的 `{VAR}` 与 `[maven:coord]`
fn substitute(
    raw: &str,
    vars: &HashMap<String, String>,
    resolver: &ArtifactResolver<'_>,
) -> Result<String, String> {
    let mut result = String::with_capacity(raw.len());
    let mut index = 0usize;

    while index < raw.len() {
        let rest = &raw[index..];
        let ch = rest.chars().next().unwrap_or('\0');

        if ch == '{' {
            if let Some(end) = rest.find('}') {
                let name = &rest[1..end];
                let value = vars
                    .get(name)
                    .ok_or_else(|| format!("install_profile 缺少变量 {{{}}}", name))?;
                result.push_str(value);
                index += end + 1;
                continue;
            }
        } else if ch == '[' {
            if let Some(end) = rest.find(']') {
                let coord = &rest[1..end];
                if coord.contains(':') {
                    let resolved = resolver.resolve(coord)?;
                    if let Some(parent) = resolved.path.parent() {
                        std::fs::create_dir_all(parent).ok();
                    }
                    result.push_str(&resolved.path.to_string_lossy());
                    index += end + 1;
                    continue;
                }
            }
        }

        result.push(ch);
        index += ch.len_utf8();
    }

    Ok(result)
}

/// 从 installer.jar 中释放内部文件 (如 data/client.lzma)
fn extract_installer_entry(
    installer_path: &Path,
    entry_name: &str,
    cache_dir: &Path,
) -> Result<PathBuf, String> {
    let entry_name = entry_name.trim_start_matches('/');
    if entry_name.is_empty() || entry_name.contains("..") {
        return Err(format!("installer 内部路径非法: {}", entry_name));
    }

    let target = cache_dir.join("installer-data").join(entry_name);
    if target.exists() {
        if let Ok(meta) = std::fs::metadata(&target) {
            if meta.len() > 0 {
                return Ok(target);
            }
        }
    }

    let file = std::fs::File::open(installer_path)
        .map_err(|e| format!("打开 installer 失败 ({:?}): {}", installer_path, e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("installer 不是有效的 jar: {}", e))?;
    let mut entry = archive
        .by_name(entry_name)
        .map_err(|e| format!("installer 内缺少 {}: {}", entry_name, e))?;

    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut entry, &mut bytes)
        .map_err(|e| format!("读取 installer 内 {} 失败: {}", entry_name, e))?;

    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建缓存目录失败 ({:?}): {}", parent, e))?;
    }
    std::fs::write(&target, &bytes)
        .map_err(|e| format!("写入 {} 失败: {}", entry_name, e))?;

    Ok(target)
}

/// 校验 processor 声明的 outputs (含 SHA1)
async fn validate_outputs(
    req: &InstallerRequest<'_>,
    _profile: &InstallProfile,
    proc: &profile::ProcessorProfile,
    vars: &HashMap<String, String>,
    resolver: &ArtifactResolver<'_>,
) -> Result<(), String> {
    for (key, expected) in &proc.outputs {
        let path = PathBuf::from(substitute(key, vars, resolver)?);
        if !path.exists() {
            return Err(format!(
                "{} 补丁产物缺失: {:?}",
                req.loader_name, path
            ));
        }

        let expected_value = substitute(expected, vars, resolver)?;
        if is_sha1(&expected_value) {
            let actual = sha1_file(&path).await?;
            if !actual.eq_ignore_ascii_case(&expected_value) {
                return Err(format!(
                    "{} 补丁产物校验失败: {:?} (期望 {}, 实际 {})",
                    req.loader_name, path, expected_value, actual
                ));
            }
        }
    }
    Ok(())
}

/// 校验打补丁后的客户端 jar 是否可用
fn verify_patched_jar(path: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("补丁客户端 jar 不存在 ({:?}): {}", path, e))?;
    if meta.len() < 100_000 {
        return Err(format!(
            "补丁客户端 jar 体积异常: {:?} ({} 字节)",
            path,
            meta.len()
        ));
    }

    let file = std::fs::File::open(path)
        .map_err(|e| format!("打开补丁客户端 jar 失败: {}", e))?;
    let archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("补丁客户端 jar 不是有效 zip: {}", e))?;
    // 原版/补丁后的客户端 jar 不含 MANIFEST.MF, 只校验 zip 结构与条目数量
    if archive.len() < 100 {
        return Err(format!("补丁客户端 jar 条目异常: {:?}", path));
    }
    Ok(())
}

/// 计算文件 SHA1
pub async fn sha1_file(path: &Path) -> Result<String, String> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut file = std::fs::File::open(&path)
            .map_err(|e| format!("打开文件失败 ({:?}): {}", path, e))?;
        let mut hasher = Sha1::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = file
                .read(&mut buffer)
                .map_err(|e| format!("读取文件失败 ({:?}): {}", path, e))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        Ok(hex::encode(hasher.finalize()))
    })
    .await
    .map_err(|e| format!("SHA1 计算任务失败: {}", e))?
}
