//! Litematica `.litematic` 解析
//!
//! 文件结构: `Regions.<name>.{ Position, Size, BlockStatePalette, BlockStates }`
//! Position / Size 是包含 x、y、z 三个整数标签的复合标签 (部分第三方工具会写成
//! 整型数组, 这里一并兼容). BlockStates 为按位打包的长整型数组, 索引顺序为
//! x 最快, 其次 z, 最后 y, 且始终从区域最小角开始.

use super::nbt::Nbt;
use super::{state_name, BlueprintBuilder};
use std::collections::HashMap;

/// 读取坐标三元组, 兼容复合标签 {x,y,z}、整型数组与整型列表
fn read_vec3(value: &Nbt) -> Option<[i32; 3]> {
    if let Nbt::Compound(map) = value {
        let x = map.get("x")?.as_i32()?;
        let y = map.get("y")?.as_i32()?;
        let z = map.get("z")?.as_i32()?;
        return Some([x, y, z]);
    }
    if let Some(array) = value.as_int_array() {
        if array.len() >= 3 {
            return Some([array[0], array[1], array[2]]);
        }
    }
    if let Some(list) = value.as_list() {
        if list.len() >= 3 {
            return Some([list[0].as_i32()?, list[1].as_i32()?, list[2].as_i32()?]);
        }
    }
    None
}

fn read_packed_index(data: &[i64], bits: usize, index: usize) -> u32 {
    let bit_pos = index * bits;
    let word = bit_pos / 64;
    if word >= data.len() {
        return 0;
    }
    let offset = bit_pos % 64;
    let mut value = (data[word] as u64) >> offset;
    if offset + bits > 64 && word + 1 < data.len() {
        value |= (data[word + 1] as u64) << (64 - offset);
    }
    let mask = if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    };
    (value & mask) as u32
}

/// 根据起始角与带符号尺寸计算区域最小角
/// (与 Axolotl / Litematica 的 signed_region_bounds 一致)
fn region_min(origin: [i32; 3], size: [i32; 3]) -> [i32; 3] {
    let mut min = [0; 3];
    for axis in 0..3 {
        let end = origin[axis] + size[axis] - size[axis].signum();
        min[axis] = origin[axis].min(end);
    }
    min
}

pub fn parse(root: &Nbt) -> Result<(String, BlueprintBuilder), String> {
    let regions: &HashMap<String, Nbt> = match root.get("Regions") {
        Some(Nbt::Compound(map)) => map,
        _ => return Err("litematic 缺少 Regions".to_string()),
    };

    let mut builder = BlueprintBuilder::new();

    for (region_name, region) in regions {
        if !region.is_compound() {
            continue;
        }
        let position = region
            .get("Position")
            .and_then(read_vec3)
            .ok_or_else(|| format!("区域 {} 缺少 Position", region_name))?;
        let size = region
            .get("Size")
            .and_then(read_vec3)
            .ok_or_else(|| format!("区域 {} 缺少 Size", region_name))?;

        let dims = [
            size[0].unsigned_abs() as usize,
            size[1].unsigned_abs() as usize,
            size[2].unsigned_abs() as usize,
        ];
        if dims.contains(&0) {
            continue;
        }

        let palette_nodes = match region.get("BlockStatePalette").and_then(|v| v.as_list()) {
            Some(list) => list,
            None => continue,
        };
        if palette_nodes.is_empty() {
            continue;
        }
        let palette: Vec<String> = palette_nodes.iter().map(state_name).collect();

        let states = match region.get("BlockStates").and_then(|v| v.as_long_array()) {
            Some(arr) => arr,
            None => continue,
        };

        let raw_bits = if palette.len() <= 1 {
            2
        } else {
            (usize::BITS - (palette.len() - 1).leading_zeros()) as usize
        };
        let bits = raw_bits.max(2);

        let total = dims[0] * dims[1] * dims[2];
        let min = region_min(position, size);

        for index in 0..total {
            let x = index % dims[0];
            let z = (index / dims[0]) % dims[2];
            let y = index / (dims[0] * dims[2]);
            let palette_index = read_packed_index(states, bits, index) as usize;
            let Some(state) = palette.get(palette_index) else {
                continue;
            };
            builder.add_block(
                min[0] + x as i32,
                min[1] + y as i32,
                min[2] + z as i32,
                state,
            );
        }
    }

    if builder.is_empty() {
        return Err("蓝图内没有可显示的方块".to_string());
    }

    Ok(("Litematic".to_string(), builder))
}
