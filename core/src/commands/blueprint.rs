//! 3D 蓝图预览命令

use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use tauri::{command, State};

use crate::commands::config::AppState;
use crate::managers::blueprint::{self, BlueprintData};
use crate::utils::get_app_base_dir;

/// 打开并解析蓝图文件, 返回可直接渲染的块数据
#[command]
pub async fn open_blueprint(path: String) -> Result<BlueprintData, String> {
    let path = PathBuf::from(path);
    if !path.is_file() {
        return Err("蓝图文件不存在".to_string());
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(
        ext.as_str(),
        "litematic" | "schem" | "schematic" | "nbt"
    ) {
        return Err(format!("不支持的蓝图格式: .{}", ext));
    }

    let metadata = std::fs::metadata(&path).map_err(|e| format!("读取文件信息失败: {}", e))?;
    if metadata.len() > 512 * 1024 * 1024 {
        return Err("蓝图文件过大 (超过 512MB)".to_string());
    }

    tauri::async_runtime::spawn_blocking(move || blueprint::parse_file(&path))
        .await
        .map_err(|e| format!("解析任务执行失败: {}", e))?
}

fn resolve_game_dir(game_directory: &str) -> PathBuf {
    let path = Path::new(game_directory);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        get_app_base_dir().join(game_directory)
    }
}

/// 读取版本 JSON 中的 inheritsFrom (加载器版本需要回退到父版本 JAR)
fn read_inherits_from(game_dir: &Path, version_id: &str) -> Option<String> {
    let json_path = game_dir
        .join("versions")
        .join(version_id)
        .join(format!("{}.json", version_id));
    let text = std::fs::read_to_string(json_path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value
        .get("inheritsFrom")
        .and_then(|item| item.as_str())
        .map(|item| item.to_string())
}

/// 方块名到候选纹理文件名的映射 (去掉属性与变体后缀)
fn texture_candidates(block: &str) -> Vec<String> {
    let base = block
        .split('[')
        .next()
        .unwrap_or(block)
        .trim()
        .replace("minecraft:", "")
        .replace("legacy:", "");
    let mut names: Vec<String> = Vec::new();

    // 常见变体: 台阶/楼梯/墙/栅栏/门/活板门 复用基础材质
    let mut variants = vec![base.clone()];
    for suffix in ["_stairs", "_slab", "_wall", "_fence_gate", "_fence", "_door", "_trapdoor", "_pane"] {
        if let Some(stripped) = base.strip_suffix(suffix) {
            variants.push(stripped.to_string());
        }
    }
    if base == "grass_block" || base == "grass" {
        variants.insert(0, "grass_block_top".to_string());
        variants.push("grass_block_side".to_string());
    }

    for variant in variants {
        for suffix in ["", "_side", "_top", "_front", "_still", "_bottom"] {
            let candidate = format!("assets/minecraft/textures/block/{}{}.png", variant, suffix);
            if !names.contains(&candidate) {
                names.push(candidate);
            }
        }
    }
    names
}

/// 从版本 JAR 中提取指定方块的真实纹理, 返回 方块名 -> data URL
#[command]
pub async fn read_block_textures(
    state: State<'_, AppState>,
    version_id: String,
    blocks: Vec<String>,
) -> Result<HashMap<String, String>, String> {
    use base64::Engine as _;

    let config = state
        .config_manager
        .get_config()
        .map_err(|e| format!("读取配置失败: {}", e))?;
    let game_dir = resolve_game_dir(&config.game.game_directory);
    if !game_dir.is_dir() {
        return Err(format!("游戏目录不存在: {}", game_dir.display()));
    }

    // 定位 JAR: 版本自身 -> inheritsFrom 父版本
    let mut jar_candidates = vec![game_dir
        .join("versions")
        .join(&version_id)
        .join(format!("{}.jar", version_id))];
    if let Some(parent) = read_inherits_from(&game_dir, &version_id) {
        jar_candidates.push(
            game_dir
                .join("versions")
                .join(&parent)
                .join(format!("{}.jar", parent)),
        );
    }
    let jar_path = jar_candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| format!("未找到版本 {} 的 JAR, 无法读取方块纹理", version_id))?;

    let version_id_clone = version_id.clone();
    let blocks_clone = blocks.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<HashMap<String, String>, String> {
        let file = std::fs::File::open(&jar_path)
            .map_err(|e| format!("打开 JAR 失败 ({}): {}", version_id_clone, e))?;
        let mut archive = zip::ZipArchive::new(BufReader::new(file))
            .map_err(|e| format!("解析 JAR 失败: {}", e))?;

        // 先收集 JAR 内全部 png 名称, 避免遍历时借用冲突
        let mut available: HashMap<String, usize> = HashMap::new();
        for index in 0..archive.len() {
            if let Ok(entry) = archive.by_index(index) {
                let name = entry.name().to_string();
                if name.starts_with("assets/minecraft/textures/block/") && name.ends_with(".png") {
                    available.insert(name, index);
                }
            }
        }

        let mut result: HashMap<String, String> = HashMap::new();
        for block in blocks_clone {
            for candidate in texture_candidates(&block) {
                let Some(&index) = available.get(&candidate) else {
                    continue;
                };
                let mut entry = match archive.by_index(index) {
                    Ok(entry) => entry,
                    Err(_) => continue,
                };
                let mut buffer = Vec::new();
                if entry.read_to_end(&mut buffer).is_err() || buffer.is_empty() {
                    continue;
                }
                let encoded = base64::engine::general_purpose::STANDARD.encode(&buffer);
                result.insert(block.clone(), format!("data:image/png;base64,{}", encoded));
                break;
            }
        }

        Ok(result)
    })
    .await
    .map_err(|e| format!("纹理读取任务失败: {}", e))?
}