//! 种子地图命令层。
//!
//! 真正的生成逻辑在 `crate::seed_map`（cubiomes 原生引擎）。
//! 这里只负责把命令参数转交过去，并把错误转成前端可读的字符串。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::command;

use crate::seed_map;

/// 按调用方给定的请求 ID 记录矿区扫描，让取消能真正到达原生循环，
/// 也覆盖「取消先于扫描开始」的情况。
#[derive(Default)]
struct OreScans {
    running: HashMap<u64, bool>,
    early: HashMap<u64, Instant>,
}

const EARLY_ORE_SCAN_CANCEL_TTL: Duration = Duration::from_secs(30);

fn ore_scans() -> &'static Mutex<OreScans> {
    static ORE_SCANS: OnceLock<Mutex<OreScans>> = OnceLock::new();
    ORE_SCANS.get_or_init(Mutex::default)
}

struct OreScan(u64);

impl OreScan {
    fn register(id: u64) -> Self {
        if let Ok(mut scans) = ore_scans().lock() {
            let canceled = scans
                .early
                .remove(&id)
                .is_some_and(|at| at.elapsed() < EARLY_ORE_SCAN_CANCEL_TTL);
            scans.running.insert(id, canceled);
        }
        Self(id)
    }
}

impl Drop for OreScan {
    fn drop(&mut self) {
        if let Ok(mut scans) = ore_scans().lock() {
            scans.running.remove(&self.0);
        }
    }
}

extern "C" fn ore_scan_canceled(id: u64) -> i32 {
    ore_scans().lock().map_or(1, |scans| {
        i32::from(scans.running.get(&id).is_none_or(|canceled| *canceled))
    })
}

fn cancel_ore_scan(id: u64) {
    let Ok(mut scans) = ore_scans().lock() else {
        return;
    };
    if let Some(canceled) = scans.running.get_mut(&id) {
        *canceled = true;
        return;
    }
    scans
        .early
        .retain(|_, at| at.elapsed() < EARLY_ORE_SCAN_CANCEL_TTL);
    if scans.early.len() < 64 {
        scans.early.insert(id, Instant::now());
    }
}

#[command]
pub fn seed_map_profiles() -> Vec<seed_map::VersionProfile> {
    seed_map::version_profiles()
}

#[command]
pub async fn seed_map_render_tile(
    request: seed_map::TileRequest,
) -> Result<tauri::ipc::Response, String> {
    let pixels = tauri::async_runtime::spawn_blocking(move || seed_map::render_tile(request))
        .await
        .map_err(|error| format!("地图渲染任务失败: {error}"))?
        .map_err(|error| error.to_string())?;
    Ok(tauri::ipc::Response::new(pixels))
}

#[command]
pub async fn seed_map_find_features(
    query: seed_map::FeatureQuery,
) -> Result<Vec<seed_map::MapFeature>, String> {
    tauri::async_runtime::spawn_blocking(move || seed_map::find_features(query))
        .await
        .map_err(|error| format!("结构查找任务失败: {error}"))?
        .map_err(|error| error.to_string())
}

#[command]
pub async fn seed_map_spawn(
    seed: String,
    edition: seed_map::Edition,
    version: String,
) -> Result<seed_map::SpawnPoint, String> {
    tauri::async_runtime::spawn_blocking(move || seed_map::spawn(seed, edition, version))
        .await
        .map_err(|error| format!("出生点计算任务失败: {error}"))?
        .map_err(|error| error.to_string())
}

#[command]
pub async fn seed_map_biome_at(
    seed: String,
    edition: seed_map::Edition,
    version: String,
    dimension: seed_map::Dimension,
    x: i32,
    y: i32,
    z: i32,
) -> Result<i32, String> {
    tauri::async_runtime::spawn_blocking(move || {
        seed_map::biome_at(seed, edition, version, dimension, x, y, z)
    })
    .await
    .map_err(|error| format!("群系查询任务失败: {error}"))?
    .map_err(|error| error.to_string())
}

#[command]
pub async fn seed_map_scan_ores(
    request: seed_map::ores::OreScanRequest,
    request_id: Option<u64>,
) -> Result<Vec<seed_map::ores::OreChunkResult>, String> {
    let scan = request_id.map(OreScan::register);
    tauri::async_runtime::spawn_blocking(move || {
        let _scan = scan;
        match request_id {
            Some(id) => seed_map::ores::scan_ores_cancellable(request, id, ore_scan_canceled),
            None => seed_map::ores::scan_ores(request),
        }
    })
    .await
    .map_err(|error| format!("矿区扫描任务失败: {error}"))?
    .map_err(|error| error.to_string())
}

/// 在原生扫描的下一个检查点停止矿区扫描。
#[command]
pub fn seed_map_cancel_ore_scan(request_id: u64) {
    cancel_ore_scan(request_id);
}

#[command]
pub async fn seed_map_read_level_dat(path: String) -> Result<seed_map::LevelDatInfo, String> {
    tauri::async_runtime::spawn_blocking(move || seed_map::read_level_dat(path))
        .await
        .map_err(|error| format!("读取 level.dat 任务失败: {error}"))?
        .map_err(|error| error.to_string())
}

#[command]
pub async fn seed_map_structure_details(
    query: seed_map::details::StructureQuery,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        seed_map::details::structure_details(query, None)
    })
    .await
    .map_err(|error| format!("结构详情任务失败: {error}"))?
    .map_err(|error| error.to_string())
}

#[command]
pub async fn seed_map_container_loot(
    query: seed_map::details::StructureQuery,
    container: u32,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        seed_map::details::structure_details(query, Some(container))
    })
    .await
    .map_err(|error| format!("战利品生成任务失败: {error}"))?
    .map_err(|error| error.to_string())
}

#[command]
pub async fn seed_map_underground_tile(
    request: seed_map::details::UndergroundRequest,
) -> Result<tauri::ipc::Response, String> {
    let pixels =
        tauri::async_runtime::spawn_blocking(move || seed_map::details::underground_tile(request))
            .await
            .map_err(|error| format!("地下切片任务失败: {error}"))?
            .map_err(|error| error.to_string())?;
    Ok(tauri::ipc::Response::new(pixels))
}

#[command]
pub async fn seed_map_underground_volume(
    request: seed_map::underground::VolumeRequest,
) -> Result<tauri::ipc::Response, String> {
    seed_map::underground::begin(request.id);
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        seed_map::underground::generate_volume(request)
    })
    .await
    .map_err(|error| format!("地下体素任务失败: {error}"))?
    .map_err(|error| error.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[command]
pub fn seed_map_cancel_underground(id: u64) {
    seed_map::underground::cancel(id);
}
