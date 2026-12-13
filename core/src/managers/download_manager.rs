use std::collections::HashMap;
use std::fs::{create_dir_all, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use reqwest::Client;
use reqwest::header::RANGE;
use serde::{Deserialize, Serialize};
use tokio::time::{sleep, Duration};

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadStatus {
    Pending,
    Downloading,
    Paused,
    Completed,
    Failed,
    Cancelled,
    Retrying,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct DownloadTask {
    pub id: String,
    pub url: String,
    pub file_path: PathBuf,
    pub size: u64,
    pub downloaded: u64,
    pub status: DownloadStatus,
    pub progress: f64,
    pub speed: f64,
    pub error: Option<String>,
    pub checksum: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
pub struct DownloadProgress {
    pub task_id: String,
    pub file_name: String,
    pub progress: f64,
    pub speed: f64,
    pub status: DownloadStatus,
}

type ProgressCallback = Box<dyn Fn(DownloadProgress) + Send + Sync>;

#[allow(dead_code)]
pub struct DownloadManager {
    tasks: Arc<Mutex<HashMap<String, DownloadTask>>>,
    max_workers: usize,
    client: Client,
    /// Bug-040 修复: 信号量限制并发下载数量 (原 max_workers 字段未使用)
    semaphore: Arc<tokio::sync::Semaphore>,
}

impl DownloadManager {
    pub fn new(max_workers: usize) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .expect("Failed to build reqwest client");

        let max_workers = if max_workers == 0 { 4 } else { max_workers };
        tracing::info!("DownloadManager initialized with max_workers={}", max_workers);

        Self {
            tasks: Arc::new(Mutex::new(HashMap::new())),
            max_workers,
            client,
            semaphore: Arc::new(tokio::sync::Semaphore::new(max_workers)),
        }
    }

    pub fn add_task(
        &self,
        url: String,
        file_path: PathBuf,
        checksum: Option<String>,
    ) -> String {
        let task_id = format!("task_{}", uuid());

        let file_name = file_path
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| url.clone());

        let task = DownloadTask {
            id: task_id.clone(),
            url: url.clone(),
            file_path: file_path.clone(),
            size: 0,
            downloaded: 0,
            status: DownloadStatus::Pending,
            progress: 0.0,
            speed: 0.0,
            error: None,
            checksum: checksum.clone(),
        };

        {
            let mut tasks = self.tasks.lock().unwrap();
            tasks.insert(task_id.clone(), task);
        }

        tracing::info!(
            "Task added: id={}, url={}, file={:?}, checksum={}",
            task_id,
            url,
            file_name,
            checksum.is_some()
        );

        task_id
    }

    pub fn cancel_task(&self, task_id: &str) {
        let mut tasks = self.tasks.lock().unwrap();
        if let Some(task) = tasks.get_mut(task_id) {
            if task.status != DownloadStatus::Completed
                && task.status != DownloadStatus::Failed
                && task.status != DownloadStatus::Cancelled
            {
                task.status = DownloadStatus::Cancelled;
                tracing::info!("Task cancelled: id={}", task_id);
            }
        }
    }

    /// Stub #16 修复: 暂停下载任务 - 将状态设为 Paused。
    /// run_download 中的下载循环会检测到 Paused 状态并进入等待循环，
    /// 直到调用 resume_task 恢复或 cancel_task 取消。
    pub fn pause_task(&self, task_id: &str) {
        let mut tasks = self.tasks.lock().unwrap();
        if let Some(task) = tasks.get_mut(task_id) {
            if task.status == DownloadStatus::Downloading
                || task.status == DownloadStatus::Retrying
                || task.status == DownloadStatus::Pending
            {
                task.status = DownloadStatus::Paused;
                tracing::info!("Task paused: id={}", task_id);
            }
        }
    }

    /// Stub #16 修复: 恢复下载任务 - 将状态从 Paused 设回 Pending。
    /// 注意: 这不会自动重启下载循环。如果下载任务已经在 run_download
    /// 中等待 (处于 is_paused 循环)，状态切回 Pending 后等待循环会退出，
    /// 下载继续。如果任务已结束，调用方需重新调用 download_with_progress。
    pub fn resume_task(&self, task_id: &str) {
        let mut tasks = self.tasks.lock().unwrap();
        if let Some(task) = tasks.get_mut(task_id) {
            if task.status == DownloadStatus::Paused {
                task.status = DownloadStatus::Pending;
                tracing::info!("Task resumed: id={}", task_id);
            }
        }
    }

    pub fn get_task_status(&self, task_id: &str) -> Option<DownloadStatus> {
        let tasks = self.tasks.lock().unwrap();
        tasks.get(task_id).map(|t| t.status)
    }

    pub fn download_with_progress<F>(&self, task_id: &str, callback: F) -> Result<(), String>
    where
        F: Fn(DownloadProgress) + Send + Sync + 'static,
    {
        let (url, file_path, checksum) = {
            let tasks = self.tasks.lock().unwrap();
            let task = tasks
                .get(task_id)
                .ok_or_else(|| format!("Task not found: {}", task_id))?;

            if task.status == DownloadStatus::Downloading
                || task.status == DownloadStatus::Completed
            {
                return Err(format!(
                    "Task already {}: {}",
                    format_status(task.status),
                    task_id
                ));
            }

            (task.url.clone(), task.file_path.clone(), task.checksum.clone())
        };

        let callback_arc: Arc<ProgressCallback> = Arc::new(Box::new(callback));
        let client = self.client.clone();
        let tasks_arc = Arc::clone(&self.tasks);
        let task_id_owned = task_id.to_string();
        // Bug-040 修复: 获取信号量许可, 限制并发下载数量
        let semaphore = self.semaphore.clone();

        tokio::spawn(async move {
            // Bug-040 修复: 获取信号量许可, 超过 max_workers 的任务会在此等待
            let _permit = match semaphore.acquire().await {
                Ok(permit) => permit,
                Err(e) => {
                    tracing::error!("获取下载信号量失败: {}", e);
                    let mut tasks = tasks_arc.lock().unwrap();
                    if let Some(task) = tasks.get_mut(&task_id_owned) {
                        task.status = DownloadStatus::Failed;
                        task.error = Some(format!("信号量获取失败: {}", e));
                    }
                    return;
                }
            };

            let result = run_download(
                client,
                tasks_arc.clone(),
                task_id_owned.clone(),
                url,
                file_path,
                checksum,
                callback_arc,
            )
            .await;

            // _permit 在此处 drop, 释放并发槽位
            let mut tasks = tasks_arc.lock().unwrap();
            if let Some(task) = tasks.get_mut(&task_id_owned) {
                match result {
                    Ok(()) => {
                        if task.status != DownloadStatus::Cancelled {
                            task.status = DownloadStatus::Completed;
                            task.progress = 100.0;
                            task.speed = 0.0;
                            tracing::info!("Task completed: id={}", task_id_owned);
                        }
                    }
                    Err(err) => {
                        if task.status == DownloadStatus::Cancelled {
                            tracing::warn!("Task ended as cancelled: id={}", task_id_owned);
                        } else {
                            task.status = DownloadStatus::Failed;
                            task.error = Some(err.clone());
                            tracing::error!("Task failed: id={}, error={}", task_id_owned, err);
                        }
                    }
                }
            }
        });

        Ok(())
    }
}

fn format_status(status: DownloadStatus) -> &'static str {
    match status {
        DownloadStatus::Pending => "pending",
        DownloadStatus::Downloading => "downloading",
        DownloadStatus::Paused => "paused",
        DownloadStatus::Completed => "completed",
        DownloadStatus::Failed => "failed",
        DownloadStatus::Cancelled => "cancelled",
        DownloadStatus::Retrying => "retrying",
    }
}

fn is_cancelled(tasks: &Mutex<HashMap<String, DownloadTask>>, task_id: &str) -> bool {
    let guard = tasks.lock().unwrap();
    guard
        .get(task_id)
        .map(|t| t.status == DownloadStatus::Cancelled)
        .unwrap_or(false)
}

/// Stub #16 修复: 检测任务是否处于 Paused 状态。
/// run_download 中的下载循环会据此进入 100ms 轮询等待，
/// 直到任务被 resume_task (回 Pending) 或 cancel_task (回 Cancelled)。
fn is_paused(tasks: &Mutex<HashMap<String, DownloadTask>>, task_id: &str) -> bool {
    let guard = tasks.lock().unwrap();
    guard
        .get(task_id)
        .map(|t| t.status == DownloadStatus::Paused)
        .unwrap_or(false)
}

fn uuid() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let mut buf = [0u8; 8];
    let v = nanos as u64;
    buf.copy_from_slice(&v.to_le_bytes());

    let extra = ((nanos >> 32) as u32).wrapping_mul(0x9e3779b9);
    buf[0] ^= (extra & 0xFF) as u8;
    buf[1] ^= ((extra >> 8) & 0xFF) as u8;
    buf[2] ^= ((extra >> 16) & 0xFF) as u8;
    buf[3] ^= ((extra >> 24) & 0xFF) as u8;

    let rnd = u64::from_le_bytes(buf);
    format!("{:x}{:x}", nanos, rnd)
}

async fn run_download(
    client: Client,
    tasks: Arc<Mutex<HashMap<String, DownloadTask>>>,
    task_id: String,
    url: String,
    file_path: PathBuf,
    checksum: Option<String>,
    callback: Arc<ProgressCallback>,
) -> Result<(), String> {
    const MAX_RETRIES: u32 = 3;
    const INITIAL_BACKOFF_SECS: u64 = 5;
    const MAX_BACKOFF_SECS: u64 = 30;
    const CHUNK_THRESHOLD: usize = 32 * 1024;
    const TIME_THRESHOLD_MS: u128 = 500;

    let file_name = file_path
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| url.clone());

    {
        let mut guard = tasks.lock().unwrap();
        if let Some(task) = guard.get_mut(&task_id) {
            // Bug D-09 修复(方案B): 任务调度状态机 - 仅当 Pending 或 Retrying 时才转为 Downloading.
            // Paused 状态的任务不被自动启动, 必须由 resume_task 转为 Pending 后才能被调度.
            match task.status {
                DownloadStatus::Pending | DownloadStatus::Retrying => {
                    task.status = DownloadStatus::Downloading;
                }
                DownloadStatus::Paused => {
                    tracing::info!("任务处于暂停状态, 跳过自动启动: id={}", task_id);
                    return Err("Task is paused, cannot start".to_string());
                }
                DownloadStatus::Cancelled => {
                    return Err("Cancelled".to_string());
                }
                DownloadStatus::Completed => {
                    return Ok(());
                }
                DownloadStatus::Failed => {
                    return Err("Task previously failed".to_string());
                }
                DownloadStatus::Downloading => {
                    return Ok(());
                }
            }
        }
    }

    if let Some(parent) = file_path.parent() {
        if !parent.as_os_str().is_empty() {
            create_dir_all(parent).map_err(|e| format!("Create dir failed: {}", e))?;
        }
    }

    let mut backoff_secs = INITIAL_BACKOFF_SECS;

    for attempt in 0..=MAX_RETRIES {
        if is_cancelled(&tasks, &task_id) {
            tracing::warn!("Task cancelled before attempt: id={}", task_id);
            // Bug D-01 修复(方案B): 清理残留文件
            let _ = std::fs::remove_file(&file_path);
            return Err("Cancelled".to_string());
        }

        // Stub #16 修复: 每次重试尝试前检查暂停状态，
        // 若被暂停则等待直到恢复或被取消
        while is_paused(&tasks, &task_id) {
            if is_cancelled(&tasks, &task_id) {
                // Bug D-01 修复(方案B): 清理残留文件
                let _ = std::fs::remove_file(&file_path);
                return Err("Cancelled".to_string());
            }
            sleep(Duration::from_millis(100)).await;
        }

        if attempt > 0 {
            {
                let mut guard = tasks.lock().unwrap();
                if let Some(task) = guard.get_mut(&task_id) {
                    task.status = DownloadStatus::Retrying;
                }
            }

            let emit = DownloadProgress {
                task_id: task_id.clone(),
                file_name: file_name.clone(),
                progress: current_progress(&tasks, &task_id),
                speed: 0.0,
                status: DownloadStatus::Retrying,
            };
            callback(emit);

            tracing::warn!(
                "Retrying download (attempt {}/{}): id={}, backoff={}s",
                attempt,
                MAX_RETRIES,
                task_id,
                backoff_secs
            );

            sleep(Duration::from_secs(backoff_secs)).await;
            backoff_secs = std::cmp::min(backoff_secs * 2, MAX_BACKOFF_SECS);

            {
                let mut guard = tasks.lock().unwrap();
                if let Some(task) = guard.get_mut(&task_id) {
                    task.status = DownloadStatus::Downloading;
                }
            }
        }

        let downloaded = match file_path.metadata() {
            Ok(meta) => meta.len(),
            Err(_) => 0,
        };

        let mut request = client.get(&url);
        if downloaded > 0 {
            request = request.header(RANGE, format!("bytes={}-", downloaded));
        }

        let response = request
            .send()
            .await
            .map_err(|e| format!("HTTP request failed: {}", e))?;

        // Bug-039 修复: 区分 206 (断点续传) 和 200 (服务器忽略 Range, 返回完整内容)
        // 原实现在任何情况下都用 append(true), 如果服务器返回 200 而非 206,
        // 会导致文件前半部分保留旧数据 + 后半部分追加完整新数据 = 文件损坏.
        let is_resume = response.status().as_u16() == 206;
        let is_full_content = response.status().is_success();

        if !is_full_content && !is_resume {
            return Err(format!(
                "HTTP status {} for url={}",
                response.status(),
                url
            ));
        }

        // Bug-039: 如果请求了断点续传但服务器返回 200 (不支持 Range),
        // 必须截断文件从头开始写, 否则 append 模式会导致数据拼接损坏
        let (mut file, effective_downloaded) = if downloaded > 0 && !is_resume {
            tracing::warn!(
                "服务器不支持断点续传 (返回 200 而非 206), 截断已下载 {} 字节并从头开始",
                downloaded
            );
            // 截断文件到 0 字节, 从头写入
            let file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&file_path)
                .map_err(|e| format!("Truncate file failed: {}", e))?;

            // 重置任务已下载字节数
            {
                let mut guard = tasks.lock().unwrap();
                if let Some(task) = guard.get_mut(&task_id) {
                    task.downloaded = 0;
                    task.progress = 0.0;
                }
            }
            (file, 0u64)
        } else if is_resume {
            // 206: 断点续传成功, 追加写入
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&file_path)
                .map_err(|e| format!("Open file failed: {}", e))?;
            (file, downloaded)
        } else {
            // 200: 首次下载 (downloaded == 0)
            let file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&file_path)
                .map_err(|e| format!("Open file failed: {}", e))?;
            (file, 0u64)
        };

        let content_length = response.content_length().unwrap_or(0);
        let total = if effective_downloaded > 0 && content_length > 0 {
            effective_downloaded + content_length
        } else {
            content_length
        };

        {
            let mut guard = tasks.lock().unwrap();
            if let Some(task) = guard.get_mut(&task_id) {
                task.size = total;
                // Bug-039 修复: 使用 effective_downloaded (可能为 0 如果服务器不支持 Range)
                if task.downloaded < effective_downloaded {
                    task.downloaded = effective_downloaded;
                }
                task.progress = if total > 0 {
                    (task.downloaded as f64 / total as f64) * 100.0
                } else {
                    0.0
                };
            }
        }

        if is_cancelled(&tasks, &task_id) {
            // Bug D-01 修复(方案B): 清理残留文件
            let _ = std::fs::remove_file(&file_path);
            return Err("Cancelled".to_string());
        }

        use futures::stream::StreamExt;
        let mut bytes_stream = response.bytes_stream();
        let mut accumulated: usize = 0;
        let mut downloaded_in_attempt: u64 = 0;
        let start = Instant::now();
        let mut last_cb = Instant::now();

        loop {
            // Stub #16 修复: 在下载循环开始处检查暂停状态
            // Bug D-02 修复(方案B): 暂停时跳出流读取循环, 关闭 HTTP 连接,
            // 恢复后通过外层重试机制使用 Range 头重新建立连接实现断点续传.
            // 避免暂停期间 HTTP 流未被消费导致 60 秒超时.
            if is_paused(&tasks, &task_id) {
                tracing::info!("下载暂停, 关闭 HTTP 连接以避免超时: id={}", task_id);
                // 丢弃 stream 以关闭连接
                drop(bytes_stream);
                // 等待恢复或取消
                while is_paused(&tasks, &task_id) {
                    if is_cancelled(&tasks, &task_id) {
                        // Bug D-01 修复(方案B): 清理残留文件
                        let _ = std::fs::remove_file(&file_path);
                        return Err("Cancelled".to_string());
                    }
                    sleep(Duration::from_millis(100)).await;
                }
                // 恢复后跳出内层循环, 让外层重试机制使用 Range 头续传
                tracing::info!("下载恢复, 通过 Range 头重新建立连接: id={}", task_id);
                break;
            }

            let chunk_opt = bytes_stream.next().await;
            let chunk = match chunk_opt {
                Some(Ok(c)) => c,
                Some(Err(e)) => {
                    tracing::warn!("Stream error on id={}: {}", task_id, e);
                    break;
                }
                None => break,
            };

            if is_cancelled(&tasks, &task_id) {
                // Bug D-01 修复(方案B): 清理残留文件
                let _ = std::fs::remove_file(&file_path);
                return Err("Cancelled".to_string());
            }

            file.write_all(&chunk)
                .map_err(|e| format!("Write failed: {}", e))?;

            // Stub #16 修复: 每个 chunk 写入后、emit progress 前检查暂停状态.
            // Bug D-02 修复(方案B): 暂停时跳出流读取, 避免占用 HTTP 连接.
            if is_paused(&tasks, &task_id) {
                tracing::info!("下载暂停(写入后), 关闭 HTTP 连接: id={}", task_id);
                drop(bytes_stream);
                while is_paused(&tasks, &task_id) {
                    if is_cancelled(&tasks, &task_id) {
                        // Bug D-01 修复(方案B): 清理残留文件
                        let _ = std::fs::remove_file(&file_path);
                        return Err("Cancelled".to_string());
                    }
                    sleep(Duration::from_millis(100)).await;
                }
                tracing::info!("下载恢复, 通过 Range 头重新建立连接: id={}", task_id);
                break;
            }

            let chunk_len = chunk.len();
            accumulated += chunk_len;
            downloaded_in_attempt += chunk_len as u64;

            {
                let mut guard = tasks.lock().unwrap();
                if let Some(task) = guard.get_mut(&task_id) {
                    task.downloaded += chunk_len as u64;
                    if total > 0 {
                        task.progress = (task.downloaded as f64 / total as f64) * 100.0;
                    }
                    let elapsed = start.elapsed().as_secs_f64();
                    task.speed = if elapsed > 0.0 {
                        downloaded_in_attempt as f64 / elapsed
                    } else {
                        0.0
                    };
                }
            }

            let should_emit_by_size = accumulated >= CHUNK_THRESHOLD;
            let should_emit_by_time =
                last_cb.elapsed().as_millis() >= TIME_THRESHOLD_MS && accumulated > 0;

            if should_emit_by_size || should_emit_by_time {
                let emit = DownloadProgress {
                    task_id: task_id.clone(),
                    file_name: file_name.clone(),
                    progress: current_progress(&tasks, &task_id),
                    speed: current_speed(&tasks, &task_id),
                    status: DownloadStatus::Downloading,
                };
                callback(emit);
                accumulated = 0;
                last_cb = Instant::now();
            }
        }

        // Bug D-14 修复(方案B): 完善的写入保障 - 正确处理 flush 错误
        // flush 失败(如磁盘已满)时删除不完整文件并返回错误, 避免残缺文件被当作完整文件.
        if let Err(e) = file.flush() {
            tracing::error!("flush 失败, 删除不完整文件: id={}, error={}", task_id, e);
            let _ = std::fs::remove_file(&file_path);
            return Err(format!("Flush failed: {}", e));
        }

        // Bug D-01 修复(方案B): 取消时清理残留文件.
        // 在取消检查点返回前删除已下载的部分文件, 避免残缺文件被误认为已完成.
        if is_cancelled(&tasks, &task_id) {
            tracing::info!("取消下载, 清理残留文件: {:?}", file_path);
            let _ = std::fs::remove_file(&file_path);
            return Err("Cancelled".to_string());
        }

        {
            let guard = tasks.lock().unwrap();
            let task_done = guard
                .get(&task_id)
                .map(|t| total == 0 || t.downloaded >= total)
                .unwrap_or(false);
            if !task_done && total > 0 {
                tracing::warn!(
                    "Download incomplete: id={}, got {}/{} bytes, will retry",
                    task_id,
                    guard.get(&task_id).map(|t| t.downloaded).unwrap_or(0),
                    total
                );
                continue;
            }
        }

        if let Some(expected) = checksum.as_ref() {
            tracing::info!("Verifying SHA1 checksum for id={}", task_id);
            let actual = compute_sha1(&file_path).map_err(|e| {
                format!("Checksum compute failed for {:?}: {}", file_path, e)
            })?;
            if actual.to_lowercase() != expected.to_lowercase() {
                let err = format!(
                    "Checksum mismatch: expected={}, actual={}",
                    expected, actual
                );
                tracing::error!("{} for id={}", err, task_id);
                return Err(err);
            }
            tracing::info!("Checksum OK for id={}", task_id);
        }

        let final_emit = DownloadProgress {
            task_id: task_id.clone(),
            file_name: file_name.clone(),
            progress: 100.0,
            speed: 0.0,
            status: DownloadStatus::Completed,
        };
        callback(final_emit);

        return Ok(());
    }

    Err(format!("Max retries ({}) exceeded for id={}", MAX_RETRIES, task_id))
}

fn current_progress(tasks: &Mutex<HashMap<String, DownloadTask>>, task_id: &str) -> f64 {
    tasks
        .lock()
        .unwrap()
        .get(task_id)
        .map(|t| t.progress)
        .unwrap_or(0.0)
}

fn current_speed(tasks: &Mutex<HashMap<String, DownloadTask>>, task_id: &str) -> f64 {
    tasks
        .lock()
        .unwrap()
        .get(task_id)
        .map(|t| t.speed)
        .unwrap_or(0.0)
}

fn compute_sha1(path: &Path) -> Result<String, String> {
    use sha1::{Digest, Sha1};

    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
    Ok(hex)
}
