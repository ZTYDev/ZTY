//! processor 执行: 读取主类并以独立 JVM 运行.
//!
//! Forge/NeoForge 的每一条 processor 都是一次 `java -cp ... <MainClass> <args...>` 调用.
//! 这里负责:
//! - 从 processor jar 的 MANIFEST 中读取 Main-Class
//! - 带取消与超时地等待进程结束
//! - 把 stdout/stderr 落到日志文件, 失败时回传尾部内容

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 从 processor jar 读取主类
pub fn main_class_from_jar(jar_path: &Path) -> Result<String, String> {
    let file = File::open(jar_path)
        .map_err(|e| format!("打开 processor jar 失败 ({:?}): {}", jar_path, e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("processor jar 不是有效 zip ({:?}): {}", jar_path, e))?;
    let mut entry = archive
        .by_name("META-INF/MANIFEST.MF")
        .map_err(|e| format!("processor jar 缺少 MANIFEST.MF ({:?}): {}", jar_path, e))?;

    let mut content = String::new();
    entry
        .read_to_string(&mut content)
        .map_err(|e| format!("读取 processor MANIFEST.MF 失败: {}", e))?;

    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("Main-Class:") {
            let main_class = rest.trim().to_string();
            if !main_class.is_empty() {
                return Ok(main_class);
            }
        }
    }

    Err(format!("processor jar 未声明 Main-Class: {:?}", jar_path))
}

/// 执行一次 processor.
///
/// `log_path` 用于收集 stdout/stderr, 失败时把尾部写进错误信息.
pub fn run(
    java_path: &Path,
    classpath: &[PathBuf],
    main_class: &str,
    args: &[String],
    work_dir: &Path,
    log_path: &Path,
    cancel: Option<Arc<AtomicBool>>,
    timeout: Duration,
) -> Result<(), String> {
    let separator = if cfg!(windows) { ";" } else { ":" };
    let classpath_value = classpath
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(separator);

    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let stdout_file = File::create(log_path)
        .map_err(|e| format!("创建 processor 日志失败 ({:?}): {}", log_path, e))?;
    let stderr_file = stdout_file
        .try_clone()
        .map_err(|e| format!("创建 processor 日志句柄失败: {}", e))?;

    let mut command = Command::new(java_path);
    command
        .arg("-Xmx1G")
        .arg("-cp")
        .arg(classpath_value)
        .arg(main_class)
        .args(args)
        .current_dir(work_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file));

    // processor 使用 java.exe (控制台版), 必须隐藏控制台窗口,
    // 否则安装模组加载器时每执行一条 processor 都会闪出黑色 java.exe 窗口
    crate::utils::hide_console_window(&mut command);

    let mut child = command
        .spawn()
        .map_err(|e| format!("启动 processor JVM 失败 ({:?}): {}", java_path, e))?;

    let started = Instant::now();
    loop {
        if cancel
            .as_ref()
            .map(|flag| flag.load(Ordering::SeqCst))
            .unwrap_or(false)
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err("已取消".to_string());
        }

        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                let tail = read_log_tail(log_path, 4096);
                return Err(format!(
                    "processor {} 执行失败 (退出码 {:?}): {}",
                    main_class,
                    status.code(),
                    tail
                ));
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "processor {} 执行超时 ({}s)",
                        main_class,
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("等待 processor 结束时出错: {}", e));
            }
        }
    }
}

/// 读取文件尾部用于错误信息
fn read_log_tail(path: &Path, max_bytes: usize) -> String {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return String::new(),
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(max_bytes as u64);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut buffer = Vec::new();
    if file.read_to_end(&mut buffer).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&buffer).trim().to_string()
}
