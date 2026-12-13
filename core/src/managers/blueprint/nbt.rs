//! 极简 NBT 解析器
//!
//! 只负责把蓝图文件里的 NBT 数据读成通用树, 不依赖外部 crate:
//! - 支持 gzip / zlib / 未压缩三种容器 (通过文件头魔数自动识别)
//! - 支持标准大端 NBT 的全部 12 种标签类型
//! - 解析深度与集合长度均有限制, 避免恶意文件导致内存耗尽

use flate2::read::{GzDecoder, ZlibDecoder};
use std::collections::HashMap;
use std::io::{Cursor, Read};

/// NBT 标签值
#[derive(Debug, Clone)]
pub enum Nbt {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Nbt>),
    Compound(HashMap<String, Nbt>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Nbt {
    pub fn get(&self, key: &str) -> Option<&Nbt> {
        match self {
            Nbt::Compound(map) => map.get(key),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Nbt::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Nbt::Byte(v) => Some(*v as i64),
            Nbt::Short(v) => Some(*v as i64),
            Nbt::Int(v) => Some(*v as i64),
            Nbt::Long(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        self.as_i64().map(|v| v as i32)
    }

    pub fn as_byte_array(&self) -> Option<&[u8]> {
        match self {
            Nbt::ByteArray(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_int_array(&self) -> Option<&[i32]> {
        match self {
            Nbt::IntArray(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_long_array(&self) -> Option<&[i64]> {
        match self {
            Nbt::LongArray(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Nbt]> {
        match self {
            Nbt::List(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn is_compound(&self) -> bool {
        matches!(self, Nbt::Compound(_))
    }
}

const MAX_DEPTH: usize = 64;
const MAX_COLLECTION: usize = 16 * 1024 * 1024;

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], String> {
        if self.remaining() < len {
            return Err("NBT 数据不完整".to_string());
        }
        let start = self.pos;
        self.pos += len;
        Ok(&self.data[start..self.pos])
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_i8(&mut self) -> Result<i8, String> {
        Ok(self.read_u8()? as i8)
    }

    fn read_i16(&mut self) -> Result<i16, String> {
        let b = self.read_bytes(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    fn read_i32(&mut self) -> Result<i32, String> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i64(&mut self) -> Result<i64, String> {
        let b = self.read_bytes(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn read_f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.read_i32()? as u32))
    }

    fn read_f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_bits(self.read_i64()? as u64))
    }

    fn read_len(&mut self) -> Result<usize, String> {
        let len = self.read_i32()?;
        if len < 0 {
            return Err("NBT 集合长度非法".to_string());
        }
        let len = len as usize;
        if len > MAX_COLLECTION {
            return Err("NBT 集合过大".to_string());
        }
        Ok(len)
    }

    fn read_string(&mut self) -> Result<String, String> {
        let len = self.read_i16()?;
        if len < 0 {
            return Err("NBT 字符串长度非法".to_string());
        }
        let bytes = self.read_bytes(len as usize)?;
        Ok(String::from_utf8_lossy(bytes).to_string())
    }

    fn read_payload(&mut self, tag: u8, depth: usize) -> Result<Nbt, String> {
        if depth > MAX_DEPTH {
            return Err("NBT 嵌套层级过深".to_string());
        }
        match tag {
            1 => Ok(Nbt::Byte(self.read_i8()?)),
            2 => Ok(Nbt::Short(self.read_i16()?)),
            3 => Ok(Nbt::Int(self.read_i32()?)),
            4 => Ok(Nbt::Long(self.read_i64()?)),
            5 => Ok(Nbt::Float(self.read_f32()?)),
            6 => Ok(Nbt::Double(self.read_f64()?)),
            7 => {
                let len = self.read_len()?;
                Ok(Nbt::ByteArray(self.read_bytes(len)?.to_vec()))
            }
            8 => Ok(Nbt::String(self.read_string()?)),
            9 => {
                let elem_type = self.read_u8()?;
                let len = self.read_len()?;
                if elem_type == 0 || len == 0 {
                    return Ok(Nbt::List(Vec::new()));
                }
                let mut list = Vec::with_capacity(len.min(1024));
                for _ in 0..len {
                    list.push(self.read_payload(elem_type, depth + 1)?);
                }
                Ok(Nbt::List(list))
            }
            10 => {
                let mut map = HashMap::new();
                loop {
                    let child_type = self.read_u8()?;
                    if child_type == 0 {
                        break;
                    }
                    let name = self.read_string()?;
                    let value = self.read_payload(child_type, depth + 1)?;
                    map.insert(name, value);
                }
                Ok(Nbt::Compound(map))
            }
            11 => {
                let len = self.read_len()?;
                let mut arr = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    arr.push(self.read_i32()?);
                }
                Ok(Nbt::IntArray(arr))
            }
            12 => {
                let len = self.read_len()?;
                let mut arr = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    arr.push(self.read_i64()?);
                }
                Ok(Nbt::LongArray(arr))
            }
            other => Err(format!("未知 NBT 标签类型: {}", other)),
        }
    }
}

/// 根据文件头自动解压 (gzip / zlib) 或按原始数据处理
fn decompress(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut out = Vec::new();
        GzDecoder::new(Cursor::new(bytes))
            .read_to_end(&mut out)
            .map_err(|e| format!("gzip 解压失败: {}", e))?;
        return Ok(out);
    }
    if bytes.len() >= 2 && bytes[0] == 0x78 {
        let mut out = Vec::new();
        ZlibDecoder::new(Cursor::new(bytes))
            .read_to_end(&mut out)
            .map_err(|e| format!("zlib 解压失败: {}", e))?;
        return Ok(out);
    }
    Ok(bytes.to_vec())
}

/// 解析完整 NBT 文件, 返回根复合标签内容
pub fn parse(bytes: &[u8]) -> Result<Nbt, String> {
    let data = decompress(bytes)?;
    if data.is_empty() {
        return Err("文件内容为空".to_string());
    }
    let mut reader = Reader::new(&data);
    let root_type = reader.read_u8()?;
    if root_type == 0 {
        return Err("NBT 根标签为空".to_string());
    }
    let _root_name = reader.read_string()?;
    reader.read_payload(root_type, 0)
}
