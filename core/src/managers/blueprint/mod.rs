//! 3D 蓝图 (投影) 预览解析
//!
//! 支持常见投影格式:
//! - `.litematic` (Litematica)
//! - `.schem` (Sponge Schematic v2 / v3)
//! - `.schematic` (MCEdit 旧版方块 ID)
//! - `.nbt` (原版 structure 结构文件)
//!
//! 输出统一为紧凑的二进制块列表 (base64), 避免几十万方块以 JSON 数组传输导致卡顿.

pub mod legacy;
pub mod litematic;
pub mod nbt;
pub mod sponge;
pub mod structure;

use base64::Engine;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// 单个蓝图最多保留的非空气方块数量, 超出后截断以保护内存
const MAX_BLOCKS: usize = 2_500_000;

/// 返回给前端的蓝图数据
#[derive(Debug, Serialize)]
pub struct BlueprintData {
    pub name: String,
    pub format: String,
    pub size: [i32; 3],
    pub offset: [i32; 3],
    pub total_blocks: u64,
    pub block_count: u64,
    pub palette: Vec<String>,
    /// base64(u32 LE): 每 4 个 u32 描述一个方块 (x, y, z, paletteIndex)
    pub blocks_base64: String,
    pub truncated: bool,
}

/// 解析过程中的方块累加器
pub struct BlueprintBuilder {
    blocks: Vec<(i32, i32, i32, u32)>,
    palette: Vec<String>,
    palette_index: HashMap<String, u32>,
    pub total: u64,
    truncated: bool,
}

impl BlueprintBuilder {
    pub fn new() -> Self {
        Self {
            blocks: Vec::new(),
            palette: Vec::new(),
            palette_index: HashMap::new(),
            total: 0,
            truncated: false,
        }
    }

    /// 记录一个方块. 空气会被自动跳过, total 仍会累加.
    pub fn add_block(&mut self, x: i32, y: i32, z: i32, state: &str) {
        self.total += 1;
        if is_air(state) {
            return;
        }
        if self.blocks.len() >= MAX_BLOCKS {
            self.truncated = true;
            return;
        }
        let index = match self.palette_index.get(state) {
            Some(index) => *index,
            None => {
                let index = self.palette.len() as u32;
                self.palette.push(state.to_string());
                self.palette_index.insert(state.to_string(), index);
                index
            }
        };
        self.blocks.push((x, y, z, index));
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// 归一化坐标并生成最终数据
    pub fn finish(mut self, name: String, format: String) -> BlueprintData {
        if self.blocks.is_empty() {
            return BlueprintData {
                name,
                format,
                size: [0, 0, 0],
                offset: [0, 0, 0],
                total_blocks: self.total,
                block_count: 0,
                palette: self.palette,
                blocks_base64: String::new(),
                truncated: self.truncated,
            };
        }

        let mut min = [i32::MAX; 3];
        let mut max = [i32::MIN; 3];
        for (x, y, z, _) in &self.blocks {
            min[0] = min[0].min(*x);
            min[1] = min[1].min(*y);
            min[2] = min[2].min(*z);
            max[0] = max[0].max(*x);
            max[1] = max[1].max(*y);
            max[2] = max[2].max(*z);
        }

        let size = [
            max[0] - min[0] + 1,
            max[1] - min[1] + 1,
            max[2] - min[2] + 1,
        ];

        let mut bytes = Vec::with_capacity(self.blocks.len() * 16);
        for (x, y, z, index) in self.blocks.drain(..) {
            for value in [
                (x - min[0]) as u32,
                (y - min[1]) as u32,
                (z - min[2]) as u32,
                index,
            ] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }

        let block_count = (bytes.len() / 16) as u64;
        BlueprintData {
            name,
            format,
            size,
            offset: min,
            total_blocks: self.total,
            block_count,
            palette: self.palette,
            blocks_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
            truncated: self.truncated,
        }
    }
}

/// 把调色板中的 BlockState 标签转成可读名称 (带属性)
pub fn state_name(state: &nbt::Nbt) -> String {
    let name = state
        .get("Name")
        .and_then(|v| v.as_str())
        .unwrap_or("minecraft:air");
    let mut result = String::from(name);
    if let Some(nbt::Nbt::Compound(props)) = state.get("Properties") {
        if !props.is_empty() {
            let mut pairs: Vec<String> = props
                .iter()
                .map(|(key, value)| format!("{}={}", key, value.as_str().unwrap_or_default()))
                .collect();
            pairs.sort();
            result.push('[');
            result.push_str(&pairs.join(","));
            result.push(']');
        }
    }
    result
}

/// 是否为空气类方块
pub fn is_air(state: &str) -> bool {
    let base = state.split('[').next().unwrap_or(state);
    let base = base.strip_prefix("minecraft:").unwrap_or(base);
    base.ends_with("air") || base == "structure_void" || base == "light"
}

/// 根据文件名与内容解析蓝图
pub fn parse_file(path: &Path) -> Result<BlueprintData, String> {
    let bytes = fs::read(path).map_err(|e| format!("读取蓝图文件失败: {}", e))?;
    if bytes.is_empty() {
        return Err("蓝图文件为空".to_string());
    }

    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "blueprint".to_string());

    let root = nbt::parse(&bytes).map_err(|e| format!("解析 NBT 失败: {}", e))?;

    if root.get("Regions").is_some() {
        let (format, builder) = litematic::parse(&root)?;
        return Ok(builder.finish(name, format));
    }

    if root.get("palette").is_some() && root.get("blocks").is_some() {
        let (format, builder) = structure::parse(&root)?;
        return Ok(builder.finish(name, format));
    }

    if matches!(root.get("Blocks"), Some(nbt::Nbt::Compound(_))) {
        let (format, builder) = sponge::parse(&root)?;
        return Ok(builder.finish(name, format));
    }

    if root.get("Palette").is_some() {
        let (format, builder) = sponge::parse(&root)?;
        return Ok(builder.finish(name, format));
    }

    if matches!(root.get("Blocks"), Some(nbt::Nbt::ByteArray(_))) {
        let (format, builder) = legacy::parse(&root)?;
        return Ok(builder.finish(name, format));
    }

    Err("无法识别的蓝图格式 (支持 litematic / schem / schematic / nbt)".to_string())
}
