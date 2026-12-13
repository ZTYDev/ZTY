//! 原版结构文件 `.nbt` 解析
//!
//! 根标签: `size` (int[3]), `palette` (List<Compound>), `blocks` (List<Compound>)
//! 每个方块: `pos` (int[3]) + `state` (int, 调色板索引)

use super::nbt::Nbt;
use super::{state_name, BlueprintBuilder};

/// 读取整数三元组, 兼容 TAG_Int_Array 与 TAG_List<TAG_Int>
fn read_int3(value: &Nbt) -> Option<Vec<i32>> {
    if let Some(array) = value.as_int_array() {
        return Some(array.to_vec());
    }
    if let Some(list) = value.as_list() {
        let mut result = Vec::with_capacity(list.len());
        for item in list {
            result.push(item.as_i32()?);
        }
        return Some(result);
    }
    None
}

pub fn parse(root: &Nbt) -> Result<(String, BlueprintBuilder), String> {
    let palette_node = root
        .get("palette")
        .and_then(|v| v.as_list())
        .ok_or_else(|| "结构文件缺少 palette".to_string())?;
    let blocks = root
        .get("blocks")
        .and_then(|v| v.as_list())
        .ok_or_else(|| "结构文件缺少 blocks".to_string())?;

    let palette: Vec<String> = palette_node.iter().map(state_name).collect();
    if palette.is_empty() {
        return Err("结构文件调色板为空".to_string());
    }

    let mut builder = BlueprintBuilder::new();
    for block in blocks {
        let pos = match block.get("pos").and_then(read_int3) {
            Some(pos) if pos.len() >= 3 => pos,
            _ => continue,
        };
        let state_index = block
            .get("state")
            .and_then(|v| v.as_i32())
            .unwrap_or(0);
        let Some(state) = palette.get(state_index.max(0) as usize) else {
            continue;
        };
        builder.add_block(pos[0], pos[1], pos[2], state);
    }

    if builder.is_empty() {
        return Err("蓝图内没有可显示的方块".to_string());
    }

    Ok(("Structure NBT".to_string(), builder))
}
