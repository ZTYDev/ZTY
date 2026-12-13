//! MCEdit 旧版 `.schematic` 解析
//!
//! 旧格式只保存数字方块 ID: `Blocks` (byte[]) + 可选 `AddBlocks` (nibble 高位).
//! 这里通过内置的常用 ID 表还原名称, 未收录的 ID 会显示为 `legacy:<id>`.

use super::nbt::Nbt;
use super::BlueprintBuilder;

fn legacy_name(id: u16) -> String {
    let name = match id {
        0 => "air",
        1 => "stone",
        2 => "grass_block",
        3 => "dirt",
        4 => "cobblestone",
        5 => "oak_planks",
        7 => "bedrock",
        8 => "water",
        9 => "water",
        10 => "lava",
        11 => "lava",
        12 => "sand",
        13 => "gravel",
        14 => "gold_ore",
        15 => "iron_ore",
        16 => "coal_ore",
        17 => "oak_log",
        18 => "oak_leaves",
        19 => "sponge",
        20 => "glass",
        21 => "lapis_ore",
        22 => "lapis_block",
        23 => "dispenser",
        24 => "sandstone",
        25 => "note_block",
        26 => "red_bed",
        27 => "powered_rail",
        28 => "detector_rail",
        29 => "sticky_piston",
        30 => "web",
        31 => "short_grass",
        32 => "dead_bush",
        33 => "piston",
        35 => "white_wool",
        37 => "dandelion",
        38 => "poppy",
        39 => "brown_mushroom",
        40 => "red_mushroom",
        41 => "gold_block",
        42 => "iron_block",
        43 => "smooth_stone_slab",
        44 => "stone_slab",
        45 => "bricks",
        46 => "tnt",
        47 => "bookshelf",
        48 => "mossy_cobblestone",
        49 => "obsidian",
        50 => "torch",
        51 => "fire",
        52 => "spawner",
        53 => "oak_stairs",
        54 => "chest",
        55 => "redstone_wire",
        56 => "diamond_ore",
        57 => "diamond_block",
        58 => "crafting_table",
        59 => "wheat",
        60 => "farmland",
        61 => "furnace",
        62 => "furnace",
        63 => "oak_sign",
        64 => "oak_door",
        65 => "ladder",
        66 => "rail",
        67 => "cobblestone_stairs",
        68 => "oak_wall_sign",
        69 => "lever",
        70 => "stone_pressure_plate",
        71 => "iron_door",
        72 => "oak_pressure_plate",
        73 => "redstone_ore",
        74 => "redstone_ore",
        75 => "redstone_torch",
        76 => "redstone_torch",
        77 => "stone_button",
        78 => "snow",
        79 => "ice",
        80 => "snow_block",
        81 => "cactus",
        82 => "clay",
        83 => "sugar_cane",
        84 => "jukebox",
        85 => "oak_fence",
        86 => "pumpkin",
        87 => "netherrack",
        88 => "soul_sand",
        89 => "glowstone",
        90 => "nether_portal",
        91 => "jack_o_lantern",
        92 => "cake",
        93 => "repeater",
        94 => "repeater",
        95 => "white_stained_glass",
        96 => "oak_trapdoor",
        97 => "infested_stone",
        98 => "stone_bricks",
        99 => "brown_mushroom_block",
        100 => "red_mushroom_block",
        101 => "iron_bars",
        102 => "glass_pane",
        103 => "melon",
        106 => "vine",
        107 => "oak_fence_gate",
        108 => "brick_stairs",
        109 => "stone_brick_stairs",
        110 => "mycelium",
        111 => "lily_pad",
        112 => "nether_bricks",
        113 => "nether_brick_fence",
        114 => "nether_brick_stairs",
        115 => "nether_wart",
        116 => "enchanting_table",
        117 => "brewing_stand",
        118 => "cauldron",
        119 => "end_portal",
        120 => "end_portal_frame",
        121 => "end_stone",
        123 => "redstone_lamp",
        124 => "redstone_lamp",
        125 => "oak_planks",
        126 => "oak_slab",
        128 => "sandstone_stairs",
        129 => "emerald_ore",
        130 => "ender_chest",
        131 => "tripwire_hook",
        132 => "tripwire",
        133 => "emerald_block",
        134 => "spruce_stairs",
        135 => "birch_stairs",
        136 => "jungle_stairs",
        137 => "command_block",
        138 => "beacon",
        139 => "cobblestone_wall",
        140 => "flower_pot",
        141 => "carrots",
        142 => "potatoes",
        143 => "oak_button",
        145 => "anvil",
        146 => "trapped_chest",
        147 => "light_weighted_pressure_plate",
        148 => "heavy_weighted_pressure_plate",
        149 => "comparator",
        150 => "comparator",
        151 => "daylight_detector",
        152 => "redstone_block",
        153 => "nether_quartz_ore",
        154 => "hopper",
        155 => "quartz_block",
        156 => "quartz_stairs",
        157 => "activator_rail",
        158 => "dropper",
        159 => "white_terracotta",
        160 => "white_stained_glass_pane",
        161 => "acacia_leaves",
        162 => "acacia_log",
        163 => "acacia_stairs",
        164 => "dark_oak_stairs",
        165 => "slime_block",
        166 => "barrier",
        167 => "iron_trapdoor",
        168 => "prismarine",
        169 => "sea_lantern",
        170 => "hay_block",
        171 => "white_carpet",
        172 => "terracotta",
        173 => "coal_block",
        174 => "packed_ice",
        175 => "large_fern",
        179 => "red_sandstone",
        180 => "red_sandstone_stairs",
        181 => "red_sandstone_slab",
        182 => "red_sandstone_slab",
        183 => "spruce_fence_gate",
        184 => "birch_fence_gate",
        185 => "jungle_fence_gate",
        186 => "dark_oak_fence_gate",
        187 => "acacia_fence_gate",
        188 => "spruce_fence",
        189 => "birch_fence",
        190 => "jungle_fence",
        191 => "dark_oak_fence",
        192 => "acacia_fence",
        193 => "spruce_door",
        194 => "birch_door",
        195 => "jungle_door",
        196 => "acacia_door",
        197 => "dark_oak_door",
        198 => "end_rod",
        199 => "chorus_plant",
        200 => "chorus_flower",
        201 => "purpur_block",
        202 => "purpur_pillar",
        203 => "purpur_stairs",
        204 => "purpur_slab",
        205 => "purpur_slab",
        206 => "end_stone_bricks",
        207 => "beetroots",
        208 => "dirt_path",
        209 => "end_gateway",
        210 => "repeating_command_block",
        211 => "chain_command_block",
        212 => "frosted_ice",
        213 => "magma_block",
        214 => "nether_wart_block",
        215 => "red_nether_bricks",
        216 => "bone_block",
        217 => "structure_void",
        218 => "observer",
        219 => "white_shulker_box",
        220 => "white_glazed_terracotta",
        251 => "white_concrete",
        252 => "white_concrete_powder",
        _ => return format!("legacy:{}", id),
    };
    format!("minecraft:{}", name)
}

fn read_nibble(data: &[u8], index: usize) -> u8 {
    let byte = match data.get(index / 2) {
        Some(byte) => *byte,
        None => return 0,
    };
    if index % 2 == 0 {
        byte & 0x0f
    } else {
        (byte >> 4) & 0x0f
    }
}

pub fn parse(root: &Nbt) -> Result<(String, BlueprintBuilder), String> {
    let width = root
        .get("Width")
        .and_then(|v| v.as_i32())
        .ok_or_else(|| "schematic 缺少 Width".to_string())?;
    let height = root
        .get("Height")
        .and_then(|v| v.as_i32())
        .ok_or_else(|| "schematic 缺少 Height".to_string())?;
    let length = root
        .get("Length")
        .and_then(|v| v.as_i32())
        .ok_or_else(|| "schematic 缺少 Length".to_string())?;
    if width <= 0 || height <= 0 || length <= 0 {
        return Err("schematic 尺寸非法".to_string());
    }

    let blocks = root
        .get("Blocks")
        .and_then(|v| v.as_byte_array())
        .ok_or_else(|| "schematic 缺少 Blocks".to_string())?;
    let add_blocks = root.get("AddBlocks").and_then(|v| v.as_byte_array());

    let w = width as usize;
    let l = length as usize;
    let total = w * height as usize * l;
    if blocks.len() < total {
        return Err("schematic 方块数据不完整".to_string());
    }

    let mut builder = BlueprintBuilder::new();
    for index in 0..total {
        let low = blocks[index] as u16;
        let high = add_blocks
            .map(|data| read_nibble(data, index) as u16)
            .unwrap_or(0);
        let id = (high << 8) | low;
        if id == 0 {
            builder.add_block(0, 0, 0, "minecraft:air");
            continue;
        }
        let x = (index % w) as i32;
        let z = ((index / w) % l) as i32;
        let y = (index / (w * l)) as i32;
        builder.add_block(x, y, z, &legacy_name(id));
    }

    if builder.is_empty() {
        return Err("蓝图内没有可显示的方块".to_string());
    }

    Ok(("Legacy Schematic".to_string(), builder))
}
