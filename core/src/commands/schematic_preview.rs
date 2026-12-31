//! 蓝图工坊原生后端。
//!
//! 复用现有蓝图解析器（litematic / schem v2 v3 / schematic / nbt），
//! 为 Axolotl 蓝图工坊页面提供会话化的读取、分块、编辑、变换与导出能力。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::{command, State};

use crate::commands::config::AppState;
use crate::managers::blueprint;
use crate::utils::{get_app_base_dir, instances_root};

const CHUNK: i32 = 16;
const CHUNK_VOLUME: usize = 4096;
const MAX_VOLUME: usize = 64_000_000;

/* --------------------------------------------------------------- 数据模型 */

#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum SchematicSource {
    Remote { file_name: String },
    Shimu { file_name: String },
    External { path: String },
    Instance {
        instance_id: String,
        relative_path: String,
    },
    InstanceFile {
        instance_id: String,
        relative_path: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockState {
    pub name: String,
    pub properties: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkDescriptor {
    pub position: [i32; 3],
    pub non_air_blocks: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    pub id: String,
    pub name: String,
    pub origin: [i32; 3],
    pub size: [i32; 3],
    pub min: [i32; 3],
    pub max: [i32; 3],
    pub block_count: u64,
    pub chunks: Vec<ChunkDescriptor>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub name: String,
    pub count: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub session_id: String,
    pub file_name: String,
    pub source_path: String,
    pub source_instance_id: Option<String>,
    pub format: String,
    pub format_version: i32,
    pub data_version: Option<i32>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub author: Option<String>,
    pub created_at: Option<i64>,
    pub modified_at: Option<i64>,
    pub min: [i32; 3],
    pub max: [i32; 3],
    pub size: [i32; 3],
    pub block_count: u64,
    pub entity_count: u64,
    pub block_entity_count: u64,
    pub palette: Vec<BlockState>,
    pub materials: Vec<Material>,
    pub regions: Vec<Region>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockEdit {
    pub region_id: String,
    pub position: [i32; 3],
    pub palette_index: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedChunk {
    pub region_id: String,
    pub position: [i32; 3],
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditResult {
    pub manifest: Manifest,
    pub changed_chunks: Vec<ChangedChunk>,
    pub applied_palette_indices: Vec<u32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceSchematicFile {
    pub relative_path: String,
    pub file_name: String,
    pub format: String,
    pub size: u64,
    pub modified_at: Option<u64>,
}

struct Session {
    session_id: String,
    file_name: String,
    source_path: String,
    source_instance_id: Option<String>,
    format: String,
    format_version: i32,
    origin: [i32; 3],
    size: [i32; 3],
    palette: Vec<BlockState>,
    /// 扁平方块数组，索引顺序 x 最快、其次 z、最后 y；0 表示空气。
    blocks: Vec<u32>,
    name: String,
    warnings: Vec<String>,
}

static SESSIONS: OnceLock<Mutex<HashMap<String, Session>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<String, Session>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/* ------------------------------------------------------------- 状态字符串 */

fn parse_state(state: &str) -> BlockState {
    let (name, props) = match state.split_once('[') {
        Some((name, rest)) => (name.trim(), rest.trim_end_matches(']')),
        None => (state.trim(), ""),
    };
    let mut properties = BTreeMap::new();
    if !props.is_empty() {
        for pair in props.split(',') {
            if let Some((key, value)) = pair.split_once('=') {
                properties.insert(key.trim().to_string(), value.trim().to_string());
            }
        }
    }
    BlockState {
        name: if name.is_empty() {
            "minecraft:air".to_string()
        } else {
            name.to_string()
        },
        properties,
    }
}

fn state_to_key(state: &BlockState) -> String {
    if state.properties.is_empty() {
        return state.name.clone();
    }
    let props = state
        .properties
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("{}[{}]", state.name, props)
}

fn is_air_name(name: &str) -> bool {
    let base = name.split('[').next().unwrap_or(name);
    let base = base.strip_prefix("minecraft:").unwrap_or(base).trim();
    base.ends_with("air") || base == "structure_void" || base == "light"
}

fn block_index(size: [i32; 3], x: i32, y: i32, z: i32) -> Option<usize> {
    if x < 0 || y < 0 || z < 0 || x >= size[0] || y >= size[1] || z >= size[2] {
        return None;
    }
    Some((x + z * size[0] + y * size[0] * size[2]) as usize)
}

/* --------------------------------------------------------------- 会话构建 */

fn resolve_instance_dir(state: &State<'_, AppState>, instance_id: &str) -> PathBuf {
    let direct = instances_root().join(instance_id);
    if direct.is_dir() {
        return direct;
    }
    if let Ok(config) = state.config_manager.get_config() {
        let game = PathBuf::from(&config.game.game_directory);
        let game = if game.is_absolute() {
            game
        } else {
            get_app_base_dir().join(game)
        };
        return game;
    }
    direct
}

fn resolve_source(state: &State<'_, AppState>, source: &SchematicSource) -> Result<(PathBuf, Option<String>), String> {
    match source {
        SchematicSource::External { path } => Ok((PathBuf::from(path), None)),
        SchematicSource::Instance {
            instance_id,
            relative_path,
        }
        | SchematicSource::InstanceFile {
            instance_id,
            relative_path,
        } => {
            crate::utils::validate_instance_id(instance_id)?;
            let rel = Path::new(relative_path);
            if rel.is_absolute()
                || rel.components().any(|c| {
                    matches!(
                        c,
                        std::path::Component::ParentDir
                            | std::path::Component::RootDir
                            | std::path::Component::Prefix(_)
                    )
                })
            {
                return Err("蓝图路径不合法".to_string());
            }
            let dir = resolve_instance_dir(state, instance_id);
            Ok((dir.join(rel), Some(instance_id.clone())))
        }
        SchematicSource::Remote { .. } | SchematicSource::Shimu { .. } => {
            Err("在线蓝图源尚未接入，请从本地或实例打开蓝图。".to_string())
        }
    }
}

fn build_session(
    blueprint_data: blueprint::BlueprintData,
    path: &Path,
    source_instance_id: Option<String>,
) -> Result<Session, String> {
    let size = blueprint_data.size;
    if size.iter().any(|value| *value <= 0) {
        return Err("蓝图尺寸为空，无法预览。".to_string());
    }
    let volume = (size[0] as usize)
        .saturating_mul(size[1] as usize)
        .saturating_mul(size[2] as usize);
    if volume == 0 {
        return Err("蓝图尺寸为空，无法预览。".to_string());
    }
    if volume > MAX_VOLUME {
        return Err(format!(
            "蓝图体积过大（{} 个方块），超出预览上限。",
            volume
        ));
    }

    let mut palette: Vec<BlockState> = Vec::with_capacity(blueprint_data.palette.len() + 1);
    palette.push(BlockState {
        name: "minecraft:air".to_string(),
        properties: BTreeMap::new(),
    });
    for state in &blueprint_data.palette {
        palette.push(parse_state(state));
    }

    let mut blocks = vec![0u32; volume];
    let raw = base64::engine::general_purpose::STANDARD
        .decode(blueprint_data.blocks_base64.as_bytes())
        .map_err(|error| format!("蓝图块数据损坏: {error}"))?;
    for entry in raw.chunks_exact(16) {
        let x = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) as i32;
        let y = u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]) as i32;
        let z = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as i32;
        let index = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]);
        if let Some(slot) = block_index(size, x, y, z) {
            blocks[slot] = index.saturating_add(1);
        }
    }

    let format_lower = blueprint_data.format.to_ascii_lowercase();
    let (format, format_version) = if format_lower.contains("litematic") {
        ("litematic".to_string(), 6)
    } else if format_lower.contains("v3") {
        ("schem_v3".to_string(), 3)
    } else {
        ("schem_v2".to_string(), 2)
    };

    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "schematic".to_string());

    let session_id = uuid::Uuid::new_v4().to_string();
    Ok(Session {
        session_id,
        file_name,
        source_path: path.display().to_string(),
        source_instance_id,
        format,
        format_version,
        origin: blueprint_data.offset,
        size,
        palette,
        blocks,
        name: blueprint_data.name,
        warnings: if blueprint_data.truncated {
            vec!["蓝图方块数量过多，已截断显示。".to_string()]
        } else {
            Vec::new()
        },
    })
}

fn chunk_position(world: [i32; 3]) -> [i32; 3] {
    [
        world[0].div_euclid(CHUNK),
        world[1].div_euclid(CHUNK),
        world[2].div_euclid(CHUNK),
    ]
}

fn build_manifest(session: &Session) -> Manifest {
    let size = session.size;
    let origin = session.origin;
    let mut counts: HashMap<[i32; 3], u64> = HashMap::new();
    let mut materials: HashMap<String, u64> = HashMap::new();
    let mut block_count = 0u64;

    for (index, palette_index) in session.blocks.iter().enumerate() {
        if *palette_index == 0 {
            continue;
        }
        block_count += 1;
        let x = (index % size[0] as usize) as i32;
        let z = ((index / size[0] as usize) % size[2] as usize) as i32;
        let y = (index / (size[0] as usize * size[2] as usize)) as i32;
        let world = [origin[0] + x, origin[1] + y, origin[2] + z];
        *counts.entry(chunk_position(world)).or_insert(0) += 1;
        if let Some(state) = session.palette.get(*palette_index as usize) {
            *materials.entry(state.name.clone()).or_insert(0) += 1;
        }
    }

    let mut chunks: Vec<ChunkDescriptor> = counts
        .into_iter()
        .map(|(position, non_air_blocks)| ChunkDescriptor {
            position,
            non_air_blocks,
        })
        .collect();
    chunks.sort_by_key(|chunk| (chunk.position[2], chunk.position[1], chunk.position[0]));

    let mut materials: Vec<Material> = materials
        .into_iter()
        .map(|(name, count)| Material { name, count })
        .collect();
    materials.sort_by(|left, right| right.count.cmp(&left.count).then(left.name.cmp(&right.name)));

    let max = [
        origin[0] + size[0] - 1,
        origin[1] + size[1] - 1,
        origin[2] + size[2] - 1,
    ];

    Manifest {
        session_id: session.session_id.clone(),
        file_name: session.file_name.clone(),
        source_path: session.source_path.clone(),
        source_instance_id: session.source_instance_id.clone(),
        format: session.format.clone(),
        format_version: session.format_version,
        data_version: None,
        name: Some(session.name.clone()),
        description: None,
        author: None,
        created_at: None,
        modified_at: None,
        min: origin,
        max,
        size,
        block_count,
        entity_count: 0,
        block_entity_count: 0,
        palette: session.palette.clone(),
        materials,
        regions: vec![Region {
            id: "main".to_string(),
            name: session.name.clone(),
            origin,
            size,
            min: origin,
            max,
            block_count,
            chunks,
        }],
        warnings: session.warnings.clone(),
    }
}


/* --------------------------------------------------------------- 命令实现 */

#[command]
pub async fn schematic_preview_open(
    state: State<'_, AppState>,
    source: SchematicSource,
    request_id: String,
) -> Result<Manifest, String> {
    let _ = request_id;
    let (path, instance_id) = resolve_source(&state, &source)?;
    if !path.is_file() {
        return Err(format!("蓝图文件不存在: {}", path.display()));
    }
    let metadata = std::fs::metadata(&path).map_err(|error| format!("读取蓝图文件失败: {error}"))?;
    if metadata.len() > 512 * 1024 * 1024 {
        return Err("蓝图文件过大（超过 512MB）".to_string());
    }

    let path_clone = path.clone();
    let data = tauri::async_runtime::spawn_blocking(move || blueprint::parse_file(&path_clone))
        .await
        .map_err(|error| format!("蓝图解析任务失败: {error}"))??;

    let session = build_session(data, &path, instance_id)?;
    let manifest = build_manifest(&session);
    sessions()
        .lock()
        .map_err(|_| "蓝图会话状态不可用".to_string())?
        .insert(session.session_id.clone(), session);
    Ok(manifest)
}

#[command]
pub async fn schematic_preview_read_chunk(
    session_id: String,
    region_id: String,
    position: [i32; 3],
) -> Result<tauri::ipc::Response, String> {
    let _ = region_id;
    let store = sessions()
        .lock()
        .map_err(|_| "蓝图会话状态不可用".to_string())?;
    let session = store
        .get(&session_id)
        .ok_or_else(|| "蓝图会话不存在或已关闭".to_string())?;

    let mut data = vec![0u32; CHUNK_VOLUME];
    let base = [position[0] * CHUNK, position[1] * CHUNK, position[2] * CHUNK];
    for y in 0..CHUNK {
        for z in 0..CHUNK {
            for x in 0..CHUNK {
                let world = [base[0] + x, base[1] + y, base[2] + z];
                let local = [
                    world[0] - session.origin[0],
                    world[1] - session.origin[1],
                    world[2] - session.origin[2],
                ];
                if let Some(index) = block_index(session.size, local[0], local[1], local[2]) {
                    data[(y * 256 + z * 16 + x) as usize] = session.blocks[index];
                }
            }
        }
    }

    let mut bytes = Vec::with_capacity(8 + CHUNK_VOLUME * 4);
    bytes.extend_from_slice(b"SPC1");
    bytes.extend_from_slice(&(CHUNK_VOLUME as u32).to_le_bytes());
    for value in data {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    Ok(tauri::ipc::Response::new(bytes))
}

#[command]
pub async fn schematic_preview_block_info(
    session_id: String,
    region_id: String,
    position: [i32; 3],
) -> Result<Option<BlockState>, String> {
    let _ = region_id;
    let store = sessions()
        .lock()
        .map_err(|_| "蓝图会话状态不可用".to_string())?;
    let session = store
        .get(&session_id)
        .ok_or_else(|| "蓝图会话不存在或已关闭".to_string())?;
    let local = [
        position[0] - session.origin[0],
        position[1] - session.origin[1],
        position[2] - session.origin[2],
    ];
    let Some(index) = block_index(session.size, local[0], local[1], local[2]) else {
        return Ok(None);
    };
    let palette_index = session.blocks[index] as usize;
    if palette_index == 0 {
        return Ok(None);
    }
    Ok(session.palette.get(palette_index).cloned())
}

#[command]
pub async fn schematic_preview_apply_edits(
    session_id: String,
    edits: Vec<BlockEdit>,
    target_state: Option<BlockState>,
    override_source_properties: bool,
) -> Result<EditResult, String> {
    let _ = override_source_properties;
    let mut store = sessions()
        .lock()
        .map_err(|_| "蓝图会话状态不可用".to_string())?;
    let session = store
        .get_mut(&session_id)
        .ok_or_else(|| "蓝图会话不存在或已关闭".to_string())?;

    let forced_index = target_state.map(|state| {
        if let Some(existing) = session
            .palette
            .iter()
            .position(|candidate| candidate.name == state.name && candidate.properties == state.properties)
        {
            existing as u32
        } else {
            let index = session.palette.len() as u32;
            session.palette.push(state);
            index
        }
    });

    let mut changed: BTreeSet<[i32; 3]> = BTreeSet::new();
    let mut applied: BTreeSet<u32> = BTreeSet::new();
    for edit in &edits {
        let local = [
            edit.position[0] - session.origin[0],
            edit.position[1] - session.origin[1],
            edit.position[2] - session.origin[2],
        ];
        let Some(index) = block_index(session.size, local[0], local[1], local[2]) else {
            continue;
        };
        let palette_index = forced_index.unwrap_or(edit.palette_index);
        if palette_index as usize >= session.palette.len() {
            continue;
        }
        session.blocks[index] = palette_index;
        applied.insert(palette_index);
        changed.insert(chunk_position(edit.position));
    }

    let manifest = build_manifest(session);
    Ok(EditResult {
        manifest,
        changed_chunks: changed
            .into_iter()
            .map(|position| ChangedChunk {
                region_id: "main".to_string(),
                position,
            })
            .collect(),
        applied_palette_indices: applied.into_iter().collect(),
    })
}

#[command]
pub async fn schematic_preview_transform(
    session_id: String,
    transform: String,
) -> Result<Manifest, String> {
    let mut store = sessions()
        .lock()
        .map_err(|_| "蓝图会话状态不可用".to_string())?;
    let session = store
        .get_mut(&session_id)
        .ok_or_else(|| "蓝图会话不存在或已关闭".to_string())?;

    let old_size = session.size;
    let mut new_size = old_size;
    if transform.starts_with("rotate") {
        new_size = [old_size[2], old_size[1], old_size[0]];
    }
    let mut next = vec![0u32; session.blocks.len()];
    for y in 0..old_size[1] {
        for z in 0..old_size[2] {
            for x in 0..old_size[0] {
                let old_index =
                    (x + z * old_size[0] + y * old_size[0] * old_size[2]) as usize;
                let value = session.blocks[old_index];
                if value == 0 {
                    continue;
                }
                let (nx, nz) = match transform.as_str() {
                    "rotate_clockwise" => (z, old_size[0] - 1 - x),
                    "rotate_counter_clockwise" => (old_size[2] - 1 - z, x),
                    "mirror_x" => (old_size[0] - 1 - x, z),
                    "mirror_z" => (x, old_size[2] - 1 - z),
                    _ => return Err(format!("未知的蓝图变换: {transform}")),
                };
                if let Some(index) = block_index(new_size, nx, y, nz) {
                    next[index] = value;
                }
            }
        }
    }
    session.blocks = next;
    session.size = new_size;
    Ok(build_manifest(session))
}

#[command]
pub async fn schematic_preview_list_instance_files(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<InstanceSchematicFile>, String> {
    let root = resolve_instance_dir(&state, &instance_id);
    if !root.is_dir() {
        return Ok(Vec::new());
    }

    let mut files = Vec::new();
    let mut stack = vec![(root.clone(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 12 || files.len() > 5000 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                stack.push((path, depth + 1));
                continue;
            }
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !matches!(extension.as_str(), "litematic" | "schem" | "schematic" | "nbt") {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let relative = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            files.push(InstanceSchematicFile {
                relative_path: relative,
                file_name: name,
                format: extension,
                size: metadata.len(),
                modified_at: metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|duration| duration.as_secs()),
            });
        }
    }
    files.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(files)
}

#[command]
pub async fn schematic_preview_close(session_id: String) -> Result<(), String> {
    sessions()
        .lock()
        .map_err(|_| "蓝图会话状态不可用".to_string())?
        .remove(&session_id);
    Ok(())
}

#[command]
pub async fn schematic_preview_cancel(request_id: String) -> Result<(), String> {
    let _ = request_id;
    Ok(())
}

/* --------------------------------------------------------------- 导出实现 */

#[command]
pub async fn schematic_preview_export_sponge(session_id: String) -> Result<tauri::ipc::Response, String> {
    let manifest_and_blocks = {
        let store = sessions()
            .lock()
            .map_err(|_| "蓝图会话状态不可用".to_string())?;
        let session = store
            .get(&session_id)
            .ok_or_else(|| "蓝图会话不存在或已关闭".to_string())?;
        (
            session.size,
            session.origin,
            session.palette.clone(),
            session.blocks.clone(),
        )
    };
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let (size, origin, palette, blocks) = manifest_and_blocks;
        encode_sponge(size, origin, &palette, &blocks)
    })
    .await
    .map_err(|error| format!("导出任务失败: {error}"))??;
    Ok(tauri::ipc::Response::new(bytes))
}

#[command]
pub async fn schematic_preview_export_litematic(
    session_id: String,
) -> Result<tauri::ipc::Response, String> {
    let data = {
        let store = sessions()
            .lock()
            .map_err(|_| "蓝图会话状态不可用".to_string())?;
        let session = store
            .get(&session_id)
            .ok_or_else(|| "蓝图会话不存在或已关闭".to_string())?;
        (
            session.size,
            session.origin,
            session.palette.clone(),
            session.blocks.clone(),
            session.name.clone(),
        )
    };
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let (size, origin, palette, blocks, name) = data;
        encode_litematic(size, origin, &palette, &blocks, &name)
    })
    .await
    .map_err(|error| format!("导出任务失败: {error}"))??;
    Ok(tauri::ipc::Response::new(bytes))
}

/* ------------------------------------------------------------- NBT 写入器 */

#[derive(Clone, Debug)]
enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Tag>),
    Compound(BTreeMap<String, Tag>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Tag {
    fn id(&self) -> u8 {
        match self {
            Tag::Byte(_) => 1,
            Tag::Short(_) => 2,
            Tag::Int(_) => 3,
            Tag::Long(_) => 4,
            Tag::ByteArray(_) => 7,
            Tag::String(_) => 8,
            Tag::List(_) => 9,
            Tag::Compound(_) => 10,
            Tag::IntArray(_) => 11,
            Tag::LongArray(_) => 12,
        }
    }

    fn write_payload(&self, out: &mut Vec<u8>) {
        match self {
            Tag::Byte(value) => out.push(*value as u8),
            Tag::Short(value) => out.extend_from_slice(&value.to_be_bytes()),
            Tag::Int(value) => out.extend_from_slice(&value.to_be_bytes()),
            Tag::Long(value) => out.extend_from_slice(&value.to_be_bytes()),
            Tag::ByteArray(values) => {
                out.extend_from_slice(&(values.len() as i32).to_be_bytes());
                out.extend_from_slice(values);
            }
            Tag::String(value) => {
                let bytes = value.as_bytes();
                out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
                out.extend_from_slice(bytes);
            }
            Tag::List(values) => {
                let element = values.first().map(|value| value.id()).unwrap_or(0);
                out.push(element);
                out.extend_from_slice(&(values.len() as i32).to_be_bytes());
                for value in values {
                    value.write_payload(out);
                }
            }
            Tag::Compound(values) => {
                for (key, value) in values {
                    out.push(value.id());
                    let bytes = key.as_bytes();
                    out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
                    out.extend_from_slice(bytes);
                    value.write_payload(out);
                }
                out.push(0);
            }
            Tag::IntArray(values) => {
                out.extend_from_slice(&(values.len() as i32).to_be_bytes());
                for value in values {
                    out.extend_from_slice(&value.to_be_bytes());
                }
            }
            Tag::LongArray(values) => {
                out.extend_from_slice(&(values.len() as i32).to_be_bytes());
                for value in values {
                    out.extend_from_slice(&value.to_be_bytes());
                }
            }
        }
    }
}

fn nbt_root(root: &Tag) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(10);
    out.extend_from_slice(&0u16.to_be_bytes());
    root.write_payload(&mut out);
    out
}

fn compound(entries: Vec<(&str, Tag)>) -> Tag {
    let mut map = BTreeMap::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    Tag::Compound(map)
}

fn gzip(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(&bytes)
        .map_err(|error| format!("压缩蓝图失败: {error}"))?;
    encoder
        .finish()
        .map_err(|error| format!("压缩蓝图失败: {error}"))
}

fn encode_varint(mut value: u32, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn encode_sponge(
    size: [i32; 3],
    origin: [i32; 3],
    palette: &[BlockState],
    blocks: &[u32],
) -> Result<Vec<u8>, String> {
    let mut palette_map = BTreeMap::new();
    for (index, state) in palette.iter().enumerate() {
        palette_map.insert(state_to_key(state), Tag::Int(index as i32));
    }
    let mut data = Vec::new();
    for value in blocks {
        encode_varint(*value, &mut data);
    }
    let schematic = compound(vec![
        ("Version", Tag::Int(2)),
        ("DataVersion", Tag::Int(3465)),
        ("Width", Tag::Short(size[0] as i16)),
        ("Height", Tag::Short(size[1] as i16)),
        ("Length", Tag::Short(size[2] as i16)),
        (
            "Offset",
            Tag::IntArray(vec![origin[0], origin[1], origin[2]]),
        ),
        ("Palette", Tag::Compound(palette_map)),
        ("BlockData", Tag::ByteArray(data)),
        ("BlockEntities", Tag::List(Vec::new())),
        ("Entities", Tag::List(Vec::new())),
    ]);
    gzip(nbt_root(&schematic))
}

fn state_tag(state: &BlockState) -> Tag {
    let mut entries = vec![("Name", Tag::String(state.name.clone()))];
    if !state.properties.is_empty() {
        let mut props = BTreeMap::new();
        for (key, value) in &state.properties {
            props.insert(key.clone(), Tag::String(value.clone()));
        }
        entries.push(("Properties", Tag::Compound(props)));
    }
    compound(entries)
}

fn encode_litematic(
    size: [i32; 3],
    origin: [i32; 3],
    palette: &[BlockState],
    blocks: &[u32],
    name: &str,
) -> Result<Vec<u8>, String> {    let palette_tags = palette.iter().map(state_tag).collect::<Vec<_>>();
    let palette_len = palette_tags.len().max(2);
    let mut bits = 0usize;
    while (1usize << bits) < palette_len {
        bits += 1;
    }
    let bits = bits.max(2);
    let per_long = 64 / bits;
    let total = blocks.len();
    let long_count = (total + per_long - 1) / per_long;
    let mut packed = vec![0u64; long_count];
    for (index, value) in blocks.iter().enumerate() {
        let bit_offset = index * bits;
        let word = bit_offset / 64;
        let offset = bit_offset % 64;
        packed[word] |= (*value as u64 & ((1u64 << bits) - 1)) << offset;
        if offset + bits > 64 && word + 1 < packed.len() {
            packed[word + 1] |= (*value as u64) >> (64 - offset);
        }
    }
    let packed: Vec<i64> = packed.into_iter().map(|value| value as i64).collect();

    let region = compound(vec![
        ("Position", compound(vec![
            ("x", Tag::Int(origin[0])),
            ("y", Tag::Int(origin[1])),
            ("z", Tag::Int(origin[2])),
        ])),
        ("Size", compound(vec![
            ("x", Tag::Int(size[0])),
            ("y", Tag::Int(size[1])),
            ("z", Tag::Int(size[2])),
        ])),
        ("BlockStatePalette", Tag::List(palette_tags)),
        ("BlockStates", Tag::LongArray(packed)),
        ("TileEntities", Tag::List(Vec::new())),
        ("Entities", Tag::List(Vec::new())),
        ("PendingBlockTicks", Tag::List(Vec::new())),
        ("PendingFluidTicks", Tag::List(Vec::new())),
    ]);

    let mut regions = BTreeMap::new();
    regions.insert("Main".to_string(), region);

    let metadata = compound(vec![
        ("Name", Tag::String(name.to_string())),
        ("Author", Tag::String(String::new())),
        ("Description", Tag::String(String::new())),
        ("RegionCount", Tag::Int(1)),
        (
            "TotalVolume",
            Tag::Long((size[0] as i64) * (size[1] as i64) * (size[2] as i64)),
        ),
        (
            "TotalBlocks",
            Tag::Long(blocks.iter().filter(|value| **value != 0).count() as i64),
        ),
        ("TimeCreated", Tag::Long(0)),
        ("TimeModified", Tag::Long(0)),
        (
            "EnclosingSize",
            compound(vec![
                ("x", Tag::Int(size[0])),
                ("y", Tag::Int(size[1])),
                ("z", Tag::Int(size[2])),
            ]),
        ),
    ]);

    let root = compound(vec![
        ("MinecraftDataVersion", Tag::Int(3465)),
        ("Version", Tag::Int(6)),
        ("Metadata", metadata),
        ("Regions", Tag::Compound(regions)),
    ]);
    gzip(nbt_root(&root))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ([i32; 3], [i32; 3], Vec<BlockState>, Vec<u32>) {
        let palette = vec![
            BlockState {
                name: "minecraft:air".to_string(),
                properties: BTreeMap::new(),
            },
            BlockState {
                name: "minecraft:stone".to_string(),
                properties: BTreeMap::new(),
            },
            BlockState {
                name: "minecraft:oak_log".to_string(),
                properties: BTreeMap::from([("axis".to_string(), "y".to_string())]),
            },
        ];
        // 2x2x2，索引顺序 x 最快、其次 z、最后 y
        let mut blocks = vec![0u32; 8];
        blocks[0] = 1;
        blocks[1] = 1;
        blocks[2] = 2;
        blocks[4] = 2;
        ([2, 2, 2], [0, 0, 0], palette, blocks)
    }

    fn temp_path(extension: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "zty-schematic-test-{}.{}",
            uuid::Uuid::new_v4(),
            extension
        ))
    }

    #[test]
    fn sponge_export_roundtrip() {
        let (size, origin, palette, blocks) = sample();
        let bytes = encode_sponge(size, origin, &palette, &blocks).unwrap();
        let path = temp_path("schem");
        std::fs::write(&path, bytes).unwrap();
        let parsed = blueprint::parse_file(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(parsed.block_count, 4);
        assert_eq!(parsed.size, size);
        assert!(parsed.palette.iter().any(|state| state == "minecraft:stone"));
    }

    #[test]
    fn litematic_export_roundtrip() {
        let (size, origin, palette, blocks) = sample();
        let bytes = encode_litematic(size, origin, &palette, &blocks, "test").unwrap();
        let path = temp_path("litematic");
        std::fs::write(&path, bytes).unwrap();
        let parsed = blueprint::parse_file(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(parsed.block_count, 4);
        assert_eq!(parsed.size, size);
        assert!(parsed.palette.iter().any(|state| state == "minecraft:stone"));
    }

    #[test]
    fn state_string_roundtrip() {
        let state = parse_state("minecraft:oak_log[axis=y,waterlogged=false]");
        assert_eq!(state.name, "minecraft:oak_log");
        assert_eq!(state.properties.get("axis").map(String::as_str), Some("y"));
        assert_eq!(state_to_key(&state), "minecraft:oak_log[axis=y,waterlogged=false]");
    }
}
