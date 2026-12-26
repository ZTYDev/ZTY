use std::fs::File;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use tracing::{info, warn};

const NAME_SEPARATOR: &str = "__";
const TS_FORMAT: &str = "%Y%m%d_%H%M%S";
const STATE_FILE_NAME: &str = ".backup-state.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldBackupEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub created_at: String,
    pub world_name: String,
    pub instance_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct BackupState {
    #[serde(default)]
    worlds: std::collections::HashMap<String, WorldBackupState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WorldBackupState {
    fingerprint: String,
    #[serde(default)]
    archive: Option<String>,
    #[serde(default)]
    attempted_on: Option<String>,
}

struct SourceFile {
    relative: PathBuf,
    absolute: PathBuf,
    size: u64,
    modified_nanos: i64,
}

struct WorldSnapshot {
    files: Vec<SourceFile>,
    fingerprint: String,
}

pub struct BackupRun {
    pub entries: Vec<WorldBackupEntry>,
    pub successful_worlds: usize,
    pub cancelled: bool,
}

fn data_dir() -> PathBuf {
    crate::utils::get_app_base_dir()
}

pub fn saves_dir_for(instance_id: &str, isolated: bool, game_dir: &Path) -> PathBuf {
    if isolated {
        crate::utils::ensure_instance_data_dir(instance_id).join("saves")
    } else {
        game_dir.join("saves")
    }
}

pub fn backup_root_for(instance_id: &str) -> PathBuf {
    data_dir().join("world_backups").join(instance_id)
}

pub fn world_name_from_file(file_name: &str) -> String {
    let stem = file_name.trim_end_matches(".zip");
    match stem.rsplit_once(NAME_SEPARATOR) {
        Some((world, _)) => world.to_string(),
        None => stem.to_string(),
    }
}

fn created_at_of(path: &Path) -> String {
    path.metadata()
        .and_then(|metadata| metadata.modified())
        .ok()
        .map(|time| chrono::DateTime::<chrono::Local>::from(time).to_rfc3339())
        .unwrap_or_else(|| chrono::Local::now().to_rfc3339())
}

fn modified_nanos(metadata: &std::fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64 * 1_000_000_000 + duration.subsec_nanos() as i64)
        .unwrap_or(0)
}

fn snapshot_world(root: &Path) -> Result<WorldSnapshot, String> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir)
            .map_err(|error| format!("读取目录 {:?} 失败: {}", dir, error))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let metadata = path
                .metadata()
                .map_err(|error| format!("读取文件状态 {:?} 失败: {}", path, error))?;
            if metadata.is_dir() {
                stack.push(path);
            } else if metadata.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|_| "计算相对路径失败".to_string())?
                    .to_path_buf();
                if path.file_name().and_then(|name| name.to_str()) != Some("session.lock") {
                    files.push(SourceFile {
                        relative,
                        absolute: path,
                        size: metadata.len(),
                        modified_nanos: modified_nanos(&metadata),
                    });
                }
            }
        }
    }

    let mut hasher = Sha1::new();
    for file in &files {
        let relative = file.relative.to_string_lossy().replace('\\', "/");
        hasher.update((relative.len() as u64).to_le_bytes());
        hasher.update(relative.as_bytes());
        hasher.update(file.size.to_le_bytes());
        hasher.update(file.modified_nanos.to_le_bytes());
    }
    Ok(WorldSnapshot {
        files,
        fingerprint: hex::encode(hasher.finalize()),
    })
}

fn zip_options() -> zip::write::SimpleFileOptions {
    zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
}

fn zip_snapshot(
    snapshot: &WorldSnapshot,
    zip_path: &Path,
    world_name: &str,
    cancel: Option<&AtomicBool>,
) -> Result<u64, String> {
    if let Some(parent) = zip_path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("创建备份目录失败: {}", error))?;
    }

    let file = File::create(zip_path).map_err(|error| format!("创建备份文件失败: {}", error))?;
    let mut writer = zip::ZipWriter::new(file);
    if snapshot.files.is_empty() {
        drop(writer);
        let _ = std::fs::remove_file(zip_path);
        return Err(format!("世界 {} 目录为空, 已跳过备份", world_name));
    }

    for (index, source) in snapshot.files.iter().enumerate() {
        if index % 64 == 0 && backup_cancelled(cancel) {
            drop(writer);
            let _ = std::fs::remove_file(zip_path);
            return Err("启动已取消".to_string());
        }
        let name = source
            .relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(value) => Some(value.to_string_lossy().to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/");
        if name.is_empty() {
            continue;
        }
        let mut input = File::open(&source.absolute)
            .map_err(|error| format!("读取 {:?} 失败: {}", source.absolute, error))?;
        writer
            .start_file(name, zip_options())
            .map_err(|error| format!("写入 zip 条目失败: {}", error))?;
        std::io::copy(&mut input, &mut writer)
            .map_err(|error| format!("写入备份内容失败: {}", error))?;
    }

    writer.finish().map_err(|error| format!("完成备份失败: {}", error))?;
    Ok(std::fs::metadata(zip_path).map(|metadata| metadata.len()).unwrap_or(0))
}

pub fn list_backups(instance_id: &str) -> Vec<WorldBackupEntry> {
    list_backups_at(&backup_root_for(instance_id), instance_id)
}

fn list_backups_at(root: &Path, instance_id: &str) -> Vec<WorldBackupEntry> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut backups: Vec<WorldBackupEntry> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let file_name = path.file_name()?.to_string_lossy().to_string();
            if !file_name.to_lowercase().ends_with(".zip") {
                return None;
            }
            Some(WorldBackupEntry {
                world_name: world_name_from_file(&file_name),
                created_at: created_at_of(&path),
                name: file_name,
                size: path.metadata().map(|metadata| metadata.len()).unwrap_or(0),
                path: path.to_string_lossy().to_string(),
                instance_id: instance_id.to_string(),
            })
        })
        .collect();
    backups.sort_by(|left, right| right.created_at.cmp(&left.created_at));
    backups
}

fn prune_backups(root: &Path, instance_id: &str, limit: u32) {
    if limit == 0 {
        return;
    }
    let mut seen = std::collections::HashMap::<String, u32>::new();
    for backup in list_backups_at(root, instance_id) {
        let count = seen.entry(backup.world_name.clone()).or_insert(0);
        *count += 1;
        if *count > limit {
            if let Err(error) = std::fs::remove_file(&backup.path) {
                warn!("清理旧存档备份 {:?} 失败: {}", backup.path, error);
            }
        }
    }
}

fn load_state(root: &Path) -> BackupState {
    std::fs::read_to_string(root.join(STATE_FILE_NAME))
        .ok()
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default()
}

fn save_state(root: &Path, state: &BackupState) {
    let state_path = root.join(STATE_FILE_NAME);
    let temp_path = root.join(format!("{}.tmp", STATE_FILE_NAME));
    let Ok(bytes) = serde_json::to_vec(state) else {
        return;
    };
    if let Err(error) = std::fs::write(&temp_path, bytes) {
        warn!("写入存档备份状态失败: {}", error);
        return;
    }
    if std::fs::rename(&temp_path, &state_path).is_err() {
        let _ = std::fs::remove_file(&state_path);
        if let Err(error) = std::fs::rename(&temp_path, &state_path) {
            warn!("替换存档备份状态失败: {}", error);
            let _ = std::fs::remove_file(&temp_path);
        }
    }
}

fn archive_is_readable(path: &Path) -> bool {
    File::open(path)
        .ok()
        .and_then(|file| zip::ZipArchive::new(file).ok())
        .is_some()
}

pub fn backup_instance(
    instance_id: &str,
    isolated: bool,
    game_dir: &Path,
    limit: u32,
    cancel: Option<&AtomicBool>,
    on_progress: &mut dyn FnMut(usize, usize, &str),
    automatic: bool,
) -> Result<BackupRun, String> {
    backup_instance_at(
        &data_dir(),
        instance_id,
        isolated,
        game_dir,
        limit,
        cancel,
        on_progress,
        automatic,
    )
}

fn backup_instance_at(
    data_dir: &Path,
    instance_id: &str,
    isolated: bool,
    game_dir: &Path,
    limit: u32,
    cancel: Option<&AtomicBool>,
    on_progress: &mut dyn FnMut(usize, usize, &str),
    automatic: bool,
) -> Result<BackupRun, String> {
    let saves_dir = saves_dir_for(instance_id, isolated, game_dir);
    if !saves_dir.is_dir() {
        return Ok(BackupRun {
            entries: Vec::new(),
            successful_worlds: 0,
            cancelled: false,
        });
    }

    let root = data_dir.join("world_backups").join(instance_id);
    std::fs::create_dir_all(&root).map_err(|error| format!("创建备份根目录失败: {}", error))?;
    let entries = std::fs::read_dir(&saves_dir)
        .map_err(|error| format!("读取存档目录失败: {}", error))?;
    let now = chrono::Local::now().format(TS_FORMAT).to_string();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut state = load_state(&root);
    let previous_states = state.worlds.clone();
    let mut backed_up = Vec::new();
    let mut successful_worlds = 0usize;
    let world_dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    let total = world_dirs.len();

    for (index, world_dir) in world_dirs.iter().enumerate() {
        let Some(world_name) = world_dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if backup_cancelled(cancel) {
            if automatic {
                if let Some(previous) = previous_states.get(world_name) {
                    state.worlds.insert(world_name.to_string(), previous.clone());
                } else {
                    state.worlds.remove(world_name);
                }
                save_state(&root, &state);
            }
            return Ok(cancelled_run(backed_up, successful_worlds));
        }
        on_progress(index + 1, total, world_name);
        let previous = state.worlds.get(world_name).cloned();

        if automatic
            && previous.as_ref().is_some_and(|saved| {
                saved.fingerprint.is_empty() && saved.attempted_on.as_deref() == Some(today.as_str())
            })
        {
            continue;
        }

        let snapshot = match snapshot_world(world_dir) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                warn!("扫描世界 {} 失败: {}", world_name, error);
                if automatic {
                    state.worlds.insert(
                        world_name.to_string(),
                        WorldBackupState {
                            fingerprint: String::new(),
                            archive: None,
                            attempted_on: Some(today.clone()),
                        },
                    );
                    save_state(&root, &state);
                }
                continue;
            }
        };

        if automatic {
            if let Some(saved) = previous
                .as_ref()
                .filter(|saved| saved.fingerprint == snapshot.fingerprint)
            {
                if let Some(archive_name) = saved.archive.as_ref() {
                    let archive_path = root.join(archive_name);
                    if archive_path.is_file() && archive_is_readable(&archive_path) {
                        successful_worlds += 1;
                        continue;
                    }
                } else if saved.attempted_on.as_deref() == Some(today.as_str()) {
                    continue;
                }
            }
        }

        if automatic {
            state.worlds.insert(
                world_name.to_string(),
                WorldBackupState {
                    fingerprint: snapshot.fingerprint.clone(),
                    archive: None,
                    attempted_on: Some(today.clone()),
                },
            );
            save_state(&root, &state);
        }

        let safe_name: String = world_name
            .chars()
            .map(|character| if "/\\:*?\"<>|".contains(character) { '_' } else { character })
            .collect();
        let mut file_name = format!("{}{}{}.zip", safe_name, NAME_SEPARATOR, now);
        let mut zip_path = root.join(&file_name);
        let mut suffix = 2u32;
        while zip_path.exists() {
            file_name = format!("{}{}{}_{}.zip", safe_name, NAME_SEPARATOR, now, suffix);
            zip_path = root.join(&file_name);
            suffix += 1;
        }

        match zip_snapshot(&snapshot, &zip_path, world_name, cancel) {
            Ok(size) => {
                state.worlds.insert(
                    world_name.to_string(),
                    WorldBackupState {
                        fingerprint: snapshot.fingerprint,
                        archive: Some(file_name.clone()),
                        attempted_on: None,
                    },
                );
                save_state(&root, &state);
                successful_worlds += 1;
                backed_up.push(WorldBackupEntry {
                    world_name: world_name.to_string(),
                    created_at: created_at_of(&zip_path),
                    name: file_name,
                    path: zip_path.to_string_lossy().to_string(),
                    size,
                    instance_id: instance_id.to_string(),
                });
            }
            Err(error) => {
                if backup_cancelled(cancel) {
                    if automatic {
                        if let Some(previous) = previous_states.get(world_name) {
                            state.worlds.insert(world_name.to_string(), previous.clone());
                        } else {
                            state.worlds.remove(world_name);
                        }
                        save_state(&root, &state);
                    }
                    return Ok(cancelled_run(backed_up, successful_worlds));
                }
                warn!("备份世界 {} 失败: {}", world_name, error);
                if automatic {
                    state.worlds.insert(
                        world_name.to_string(),
                        WorldBackupState {
                            fingerprint: snapshot.fingerprint,
                            archive: None,
                            attempted_on: Some(today.clone()),
                        },
                    );
                    save_state(&root, &state);
                }
            }
        }
    }

    prune_backups(&root, instance_id, limit);
    let available_archives: std::collections::HashSet<String> = list_backups_at(&root, instance_id)
        .into_iter()
        .map(|backup| backup.name)
        .collect();
    let mut state_changed = false;
    for saved in state.worlds.values_mut() {
        if saved.archive.as_ref().is_some_and(|name| !available_archives.contains(name)) {
            saved.archive = None;
            state_changed = true;
        }
    }
    if state_changed {
        save_state(&root, &state);
    }
    Ok(BackupRun {
        entries: backed_up,
        successful_worlds,
        cancelled: false,
    })
}

fn cancelled_run(entries: Vec<WorldBackupEntry>, successful_worlds: usize) -> BackupRun {
    BackupRun {
        entries,
        successful_worlds,
        cancelled: true,
    }
}

pub fn ensure_backup_path(instance_id: &str, backup_path: &str) -> Result<PathBuf, String> {
    let root = backup_root_for(instance_id);
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("备份目录不可用: {}", error))?;
    let target = PathBuf::from(backup_path);
    let canonical = target
        .canonicalize()
        .map_err(|error| format!("备份文件不存在或不可访问: {}", error))?;
    if !canonical.starts_with(&canonical_root) {
        return Err("非法的备份路径: 不在该版本的备份目录内".to_string());
    }
    Ok(canonical)
}

pub fn auto_backup_before_launch(
    instance_id: &str,
    isolated: bool,
    game_dir: &Path,
    limit: u32,
    cancel: Option<&AtomicBool>,
    on_progress: impl FnMut(usize, usize, &str),
) {
    auto_backup_before_launch_at(
        &data_dir(),
        instance_id,
        isolated,
        game_dir,
        limit,
        cancel,
        on_progress,
    );
}

fn auto_backup_before_launch_at(
    data_dir: &Path,
    instance_id: &str,
    isolated: bool,
    game_dir: &Path,
    limit: u32,
    cancel: Option<&AtomicBool>,
    mut on_progress: impl FnMut(usize, usize, &str),
) {
    let root = data_dir.join("world_backups").join(instance_id);
    let marker = root.join(".last_auto_backup");
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    if std::fs::read_to_string(&marker)
        .map(|previous| previous.trim() == today)
        .unwrap_or(false)
    {
        return;
    }

    match backup_instance_at(
        data_dir,
        instance_id,
        isolated,
        game_dir,
        limit,
        cancel,
        &mut on_progress,
        true,
    ) {
        Ok(run) if run.cancelled || backup_cancelled(cancel) => {}
        Ok(run) => {
            if let Err(error) = std::fs::create_dir_all(&root) {
                warn!("创建备份目录失败: {}", error);
            } else if let Err(error) = std::fs::write(&marker, &today) {
                warn!("写入自动备份标记失败: {}", error);
            }
            info!(
                "启动前自动备份检查完成: {} 个世界, 新生成 {} 份备份",
                run.successful_worlds,
                run.entries.len()
            );
        }
        Err(error) => warn!("启动前自动备份存档失败 (不影响启动): {}", error),
    }
}

fn backup_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel
        .map(|flag| flag.load(Ordering::SeqCst))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct TestContext {
        root: PathBuf,
    }

    impl TestContext {
        fn new() -> Self {
            let sequence = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!(
                "zty-world-backup-{}-{}",
                std::process::id(),
                sequence
            ));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn backup_root(&self, instance_id: &str) -> PathBuf {
            self.root.join("world_backups").join(instance_id)
        }

        fn game_dir(&self) -> PathBuf {
            self.root.join(".minecraft")
        }

        fn world_dir(&self) -> PathBuf {
            self.game_dir().join("saves").join("TestWorld")
        }

        fn create_world(&self) {
            std::fs::create_dir_all(self.world_dir()).unwrap();
            std::fs::write(self.world_dir().join("level.dat"), b"level-data").unwrap();
            std::fs::create_dir_all(self.world_dir().join("region")).unwrap();
            std::fs::write(
                self.world_dir().join("region").join("r.0.0.mca"),
                b"region-data",
            )
            .unwrap();
        }
    }

    impl Drop for TestContext {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn unchanged_world_is_not_backed_up_again_without_daily_marker() {
        let ctx = TestContext::new();
        ctx.create_world();
        let instance_id = "unchanged-world";
        let mut on_progress = |_: usize, _: usize, _: &str| {};

        auto_backup_before_launch_at(
            &ctx.root,
            instance_id,
            false,
            &ctx.game_dir(),
            5,
            None,
            &mut on_progress,
        );
        let zip_path = std::fs::read_dir(ctx.backup_root(instance_id))
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.extension().and_then(|ext| ext.to_str()) == Some("zip"))
            .unwrap();
        let fixed_time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1);
        File::options()
            .write(true)
            .open(&zip_path)
            .unwrap()
            .set_modified(fixed_time)
            .unwrap();
        std::fs::remove_file(ctx.backup_root(instance_id).join(".last_auto_backup")).unwrap();

        auto_backup_before_launch_at(
            &ctx.root,
            instance_id,
            false,
            &ctx.game_dir(),
            5,
            None,
            &mut on_progress,
        );

        assert_eq!(
            std::fs::metadata(zip_path).unwrap().modified().unwrap(),
            fixed_time
        );
    }

    #[test]
    fn changed_world_is_backed_up_again_without_daily_marker() {
        let ctx = TestContext::new();
        ctx.create_world();
        let instance_id = "changed-world";
        let mut on_progress = |_: usize, _: usize, _: &str| {};

        auto_backup_before_launch_at(
            &ctx.root,
            instance_id,
            false,
            &ctx.game_dir(),
            5,
            None,
            &mut on_progress,
        );
        std::fs::remove_file(ctx.backup_root(instance_id).join(".last_auto_backup")).unwrap();
        std::fs::write(ctx.world_dir().join("level.dat"), b"changed-level-data").unwrap();

        auto_backup_before_launch_at(
            &ctx.root,
            instance_id,
            false,
            &ctx.game_dir(),
            5,
            None,
            &mut on_progress,
        );

        let zip_count = std::fs::read_dir(ctx.backup_root(instance_id))
            .unwrap()
            .flatten()
            .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("zip"))
            .count();
        assert_eq!(zip_count, 2);
    }

    #[test]
    fn world_archive_uses_stored_compression() {
        let ctx = TestContext::new();
        ctx.create_world();
        let zip_path = ctx.root.join("world.zip");
        let snapshot = snapshot_world(&ctx.world_dir()).unwrap();

        zip_snapshot(&snapshot, &zip_path, "TestWorld", None).unwrap();

        let file = File::open(&zip_path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let entry = archive.by_index(0).unwrap();
        assert_eq!(entry.compression(), zip::CompressionMethod::Stored);
    }
}
