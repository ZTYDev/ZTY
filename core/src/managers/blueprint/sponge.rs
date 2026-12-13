//! Sponge Schematic (`.schem`) v2 / v3 解析
//!
//! - v2: 顶层 `Palette` + `BlockData` (varint 字节流)
//! - v3: `Blocks.Palette` + `Blocks.Data`
//! 两种版本的方块索引顺序一致: x 最快, 其次 z, 最后 y.

use super::nbt::Nbt;
use super::BlueprintBuilder;

fn read_varint(data: &[u8], pos: &mut usize) -> Option<u32> {
    let mut value = 0u32;
    let mut shift = 0u32;
    loop {
        if *pos >= data.len() {
            return None;
        }
        let byte = data[*pos];
        *pos += 1;
        value |= ((byte & 0x7f) as u32) << shift;
        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 35 {
            return None;
        }
    }
    Some(value)
}

fn build_palette(palette: &Nbt) -> Vec<String> {
    let map = match palette {
        Nbt::Compound(map) => map,
        _ => return Vec::new(),
    };
    let max_index = map
        .values()
        .filter_map(|v| v.as_i32())
        .max()
        .unwrap_or(-1);
    if max_index < 0 {
        return Vec::new();
    }
    let mut list = vec![String::from("minecraft:air"); max_index as usize + 1];
    for (name, value) in map {
        if let Some(index) = value.as_i32() {
            if index >= 0 {
                if let Some(slot) = list.get_mut(index as usize) {
                    *slot = name.clone();
                }
            }
        }
    }
    list
}

pub fn parse(root: &Nbt) -> Result<(String, BlueprintBuilder), String> {
    let width = root
        .get("Width")
        .and_then(|v| v.as_i32())
        .ok_or_else(|| "schem 缺少 Width".to_string())?;
    let height = root
        .get("Height")
        .and_then(|v| v.as_i32())
        .ok_or_else(|| "schem 缺少 Height".to_string())?;
    let length = root
        .get("Length")
        .and_then(|v| v.as_i32())
        .ok_or_else(|| "schem 缺少 Length".to_string())?;
    if width <= 0 || height <= 0 || length <= 0 {
        return Err("schem 尺寸非法".to_string());
    }

    let (version, palette_node, data) = if let Some(Nbt::Compound(blocks)) = root.get("Blocks") {
        let palette = blocks
            .get("Palette")
            .ok_or_else(|| "schem v3 缺少 Blocks.Palette".to_string())?;
        let data = blocks
            .get("Data")
            .and_then(|v| v.as_byte_array())
            .ok_or_else(|| "schem v3 缺少 Blocks.Data".to_string())?;
        (3, palette, data)
    } else {
        let palette = root
            .get("Palette")
            .ok_or_else(|| "schem 缺少 Palette".to_string())?;
        let data = root
            .get("BlockData")
            .and_then(|v| v.as_byte_array())
            .ok_or_else(|| "schem 缺少 BlockData".to_string())?;
        (
            root.get("Version").and_then(|v| v.as_i32()).unwrap_or(2),
            palette,
            data,
        )
    };

    let palette = build_palette(palette_node);
    if palette.is_empty() {
        return Err("schem 调色板为空".to_string());
    }

    let mut builder = BlueprintBuilder::new();
    let mut pos = 0usize;
    let total = (width as usize) * (height as usize) * (length as usize);
    let w = width as usize;
    let l = length as usize;

    for index in 0..total {
        let Some(palette_index) = read_varint(data, &mut pos) else {
            break;
        };
        let Some(state) = palette.get(palette_index as usize) else {
            continue;
        };
        let x = (index % w) as i32;
        let z = ((index / w) % l) as i32;
        let y = (index / (w * l)) as i32;
        builder.add_block(x, y, z, state);
    }

    if builder.is_empty() {
        return Err("蓝图内没有可显示的方块".to_string());
    }

    let format = if version >= 3 {
        "Sponge v3".to_string()
    } else {
        "Sponge v2".to_string()
    };
    Ok((format, builder))
}
