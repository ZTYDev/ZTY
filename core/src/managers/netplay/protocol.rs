//! 二进制帧协议 + 压缩模块
//! 定义云中继和隧道使用的二进制帧编解码
//! 支持 zstd 压缩 + AES-256-GCM 加密

use std::io::{Read, Write};

use super::{CryptoCtx, encode_encrypted_frame, decode_encrypted_frame};

// ======================== 云中继帧类型 ========================

/// 帧类型标识
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FrameType {
    /// 房主注册: room_code_len(1) + room_code(var) + mc_port(2) + name_len(1) + name
    HelloHost = 0x01,
    /// 加入者注册: room_code_len(1) + room_code(var) + name_len(1) + name
    HelloGuest = 0x02,
    /// 注册成功: room_code(var)
    Ok = 0x03,
    /// 配对成功: peer_name_len(1) + peer_name + peer_count(1)
    Paired = 0x04,
    /// 数据帧: encrypted_payload (变长)
    Data = 0x05,
    /// 心跳 Ping
    Ping = 0x06,
    /// 心跳 Pong
    Pong = 0x07,
    /// 错误: code(1) + msg_len(2) + msg
    Error = 0x08,
    /// 断开: reason_len(1) + reason
    Disconnect = 0x09,
}

impl TryFrom<u8> for FrameType {
    type Error = anyhow::Error;
    fn try_from(value: u8) -> Result<Self, anyhow::Error> {
        match value {
            0x01 => Ok(FrameType::HelloHost),
            0x02 => Ok(FrameType::HelloGuest),
            0x03 => Ok(FrameType::Ok),
            0x04 => Ok(FrameType::Paired),
            0x05 => Ok(FrameType::Data),
            0x06 => Ok(FrameType::Ping),
            0x07 => Ok(FrameType::Pong),
            0x08 => Ok(FrameType::Error),
            0x09 => Ok(FrameType::Disconnect),
            _ => Err(anyhow::anyhow!("未知帧类型: 0x{:02X}", value)),
        }
    }
}

// ======================== 中继帧定义 ========================

/// 云中继二进制帧
/// 线上格式: [2字节 payload长度 big-endian][1字节 类型][payload]
#[derive(Debug, Clone)]
pub struct RelayFrame {
    pub frame_type: FrameType,
    pub payload: Vec<u8>,
}

impl RelayFrame {
    /// 创建新帧
    pub fn new(frame_type: FrameType, payload: Vec<u8>) -> Self {
        Self { frame_type, payload }
    }

    /// 创建 HelloHost 帧
    pub fn hello_host(room_code: &str, mc_port: u16, name: &str) -> anyhow::Result<Self> {
        let room_bytes = room_code.as_bytes();
        if room_bytes.len() > 32 {
            return Err(anyhow::anyhow!("房间码最长 32 字节"));
        }
        let name_bytes = name.as_bytes();
        if name_bytes.len() > 64 {
            return Err(anyhow::anyhow!("名称最长 64 字节"));
        }

        let mut payload = Vec::with_capacity(room_bytes.len() + 2 + 1 + name_bytes.len());
        payload.push(room_bytes.len() as u8);
        payload.extend_from_slice(room_bytes);
        payload.extend_from_slice(&mc_port.to_be_bytes());
        payload.push(name_bytes.len() as u8);
        payload.extend_from_slice(name_bytes);

        Ok(Self::new(FrameType::HelloHost, payload))
    }

    /// 创建 HelloGuest 帧
    pub fn hello_guest(room_code: &str, name: &str) -> anyhow::Result<Self> {
        let room_bytes = room_code.as_bytes();
        if room_bytes.len() > 32 {
            return Err(anyhow::anyhow!("房间码最长 32 字节"));
        }
        let name_bytes = name.as_bytes();
        if name_bytes.len() > 64 {
            return Err(anyhow::anyhow!("名称最长 64 字节"));
        }

        let mut payload = Vec::with_capacity(1 + room_bytes.len() + 1 + name_bytes.len());
        payload.push(room_bytes.len() as u8);
        payload.extend_from_slice(room_bytes);
        payload.push(name_bytes.len() as u8);
        payload.extend_from_slice(name_bytes);

        Ok(Self::new(FrameType::HelloGuest, payload))
    }

    /// 创建 OK 帧
    pub fn ok(room_code: &str) -> anyhow::Result<Self> {
        let room_bytes = room_code.as_bytes();
        if room_bytes.len() > 32 {
            return Err(anyhow::anyhow!("房间码最长 32 字节"));
        }
        Ok(Self::new(FrameType::Ok, room_bytes.to_vec()))
    }

    /// 创建 Paired 帧
    pub fn paired(peer_name: &str, peer_count: u8) -> anyhow::Result<Self> {
        let name_bytes = peer_name.as_bytes();
        if name_bytes.len() > 64 {
            return Err(anyhow::anyhow!("对端名称最长 64 字节"));
        }

        let mut payload = Vec::with_capacity(1 + name_bytes.len() + 1);
        payload.push(name_bytes.len() as u8);
        payload.extend_from_slice(name_bytes);
        payload.push(peer_count);

        Ok(Self::new(FrameType::Paired, payload))
    }

    /// 创建 Data 帧
    pub fn data(encrypted_payload: Vec<u8>) -> Self {
        Self::new(FrameType::Data, encrypted_payload)
    }

    /// 创建 Ping 帧
    pub fn ping() -> Self {
        Self::new(FrameType::Ping, Vec::new())
    }

    /// 创建 Pong 帧
    pub fn pong() -> Self {
        Self::new(FrameType::Pong, Vec::new())
    }

    /// 创建 Error 帧
    pub fn error(code: u8, msg: &str) -> Self {
        let msg_bytes = msg.as_bytes();
        let msg_len = msg_bytes.len().min(65535) as u16;
        let mut payload = Vec::with_capacity(1 + 2 + msg_len as usize);
        payload.push(code);
        payload.extend_from_slice(&msg_len.to_be_bytes());
        payload.extend_from_slice(&msg_bytes[..msg_len as usize]);
        Self::new(FrameType::Error, payload)
    }

    /// 创建 Disconnect 帧
    pub fn disconnect(reason: &str) -> Self {
        let reason_bytes = reason.as_bytes();
        let len = reason_bytes.len().min(255) as u8;
        let mut payload = Vec::with_capacity(1 + len as usize);
        payload.push(len);
        payload.extend_from_slice(&reason_bytes[..len as usize]);
        Self::new(FrameType::Disconnect, payload)
    }

    /// 解析 OK 帧的房间码
    pub fn parse_ok(&self) -> anyhow::Result<String> {
        if self.frame_type != FrameType::Ok {
            return Err(anyhow::anyhow!("不是 OK 帧"));
        }
        if self.payload.is_empty() || self.payload.len() > 32 {
            return Err(anyhow::anyhow!("OK 帧载荷长度错误 (1-32 字节)"));
        }
        Ok(String::from_utf8(self.payload.clone())?)
    }

    /// 解析 Paired 帧
    pub fn parse_paired(&self) -> anyhow::Result<(String, u8)> {
        if self.frame_type != FrameType::Paired {
            return Err(anyhow::anyhow!("不是 Paired 帧"));
        }
        if self.payload.is_empty() {
            return Err(anyhow::anyhow!("Paired 帧载荷为空"));
        }
        let name_len = self.payload[0] as usize;
        if self.payload.len() < 1 + name_len + 1 {
            return Err(anyhow::anyhow!("Paired 帧载荷不完整"));
        }
        let peer_name = String::from_utf8(self.payload[1..1 + name_len].to_vec())?;
        let peer_count = self.payload[1 + name_len];
        Ok((peer_name, peer_count))
    }

    /// 解析 Error 帧
    pub fn parse_error(&self) -> anyhow::Result<(u8, String)> {
        if self.frame_type != FrameType::Error {
            return Err(anyhow::anyhow!("不是 Error 帧"));
        }
        if self.payload.len() < 3 {
            return Err(anyhow::anyhow!("Error 帧载荷太短"));
        }
        let code = self.payload[0];
        let msg_len = u16::from_be_bytes([self.payload[1], self.payload[2]]) as usize;
        if self.payload.len() < 3 + msg_len {
            return Err(anyhow::anyhow!("Error 帧载荷不完整"));
        }
        let msg = String::from_utf8(self.payload[3..3 + msg_len].to_vec())?;
        Ok((code, msg))
    }

    /// 解析 Disconnect 帧
    pub fn parse_disconnect(&self) -> anyhow::Result<String> {
        if self.frame_type != FrameType::Disconnect {
            return Err(anyhow::anyhow!("不是 Disconnect 帧"));
        }
        if self.payload.is_empty() {
            return Ok(String::new());
        }
        let len = self.payload[0] as usize;
        if self.payload.len() < 1 + len {
            return Ok(String::new());
        }
        Ok(String::from_utf8(self.payload[1..1 + len].to_vec())?)
    }
}

// ======================== 帧编解码 ========================

/// 将帧编码为二进制
/// 格式: [2字节 payload长度 big-endian][1字节 类型][payload]
/// 校验: payload 最大 65536 字节
pub fn encode_frame(frame: &RelayFrame) -> anyhow::Result<Vec<u8>> {
    if frame.payload.len() > 65536 {
        return Err(anyhow::anyhow!("帧载荷过长: {} 字节 (最大 65536)", frame.payload.len()));
    }
    let payload_len = frame.payload.len() as u16;
    let mut buf = Vec::with_capacity(2 + 1 + frame.payload.len());
    buf.extend_from_slice(&payload_len.to_be_bytes());
    buf.push(frame.frame_type as u8);
    buf.extend_from_slice(&frame.payload);
    Ok(buf)
}

/// 从字节流读取一个帧
/// 返回 (帧, 消耗字节数)
/// 校验: payload 最大 65536 字节
pub fn decode_frame(buf: &[u8]) -> anyhow::Result<(RelayFrame, usize)> {
    if buf.len() < 3 {
        return Err(anyhow::anyhow!("缓冲区不足 3 字节"));
    }
    let payload_len = u16::from_be_bytes([buf[0], buf[1]]) as usize;
    if payload_len > 65536 {
        return Err(anyhow::anyhow!("帧载荷声明过长: {} 字节 (最大 65536)", payload_len));
    }
    let frame_type = FrameType::try_from(buf[2])?;

    let total_len = 2 + 1 + payload_len;
    if buf.len() < total_len {
        return Err(anyhow::anyhow!("帧不完整，需要 {} 字节", total_len));
    }

    let payload = buf[3..3 + payload_len].to_vec();

    // 按帧类型做防御性校验
    match frame_type {
        FrameType::HelloHost | FrameType::HelloGuest => {
            if payload.is_empty() {
                return Err(anyhow::anyhow!("{:?} 帧载荷为空", frame_type));
            }
            let room_code_len = payload[0] as usize;
            if room_code_len > 32 {
                return Err(anyhow::anyhow!("{:?} 帧房间码过长: {} 字节 (最大 32)", frame_type, room_code_len));
            }
            let name_offset = 1 + room_code_len;
            if frame_type == FrameType::HelloHost {
                // HelloHost: room_code_len(1) + room_code + mc_port(2) + name_len(1) + name
                if payload.len() < name_offset + 3 {
                    return Err(anyhow::anyhow!("HelloHost 帧载荷不完整"));
                }
                let name_len = payload[name_offset + 2] as usize;
                if name_len > 64 {
                    return Err(anyhow::anyhow!("HelloHost 帧名称过长: {} 字节 (最大 64)", name_len));
                }
            } else {
                // HelloGuest: room_code_len(1) + room_code + name_len(1) + name
                if payload.len() < name_offset + 1 {
                    return Err(anyhow::anyhow!("HelloGuest 帧载荷不完整"));
                }
                let name_len = payload[name_offset] as usize;
                if name_len > 64 {
                    return Err(anyhow::anyhow!("HelloGuest 帧名称过长: {} 字节 (最大 64)", name_len));
                }
            }
        }
        FrameType::Ok => {
            if payload.len() > 32 {
                return Err(anyhow::anyhow!("OK 帧载荷过长: {} 字节 (最大 32)", payload.len()));
            }
        }
        FrameType::Paired => {
            if payload.is_empty() {
                return Err(anyhow::anyhow!("Paired 帧载荷为空"));
            }
            let name_len = payload[0] as usize;
            if name_len > 64 {
                return Err(anyhow::anyhow!("Paired 帧名称过长: {} 字节 (最大 64)", name_len));
            }
        }
        _ => {}
    }

    Ok((RelayFrame::new(frame_type, payload), total_len))
}

// ======================== 压缩 ========================

/// 压缩阈值：大于此字节数才压缩
const COMPRESS_THRESHOLD: usize = 256;

/// 压缩+加密帧
/// 格式: [4字节总长度][1字节标志(0=未压缩,1=压缩)][12字节nonce][密文][16字节tag][32字节HMAC]
pub fn compress_and_encrypt(crypto: &CryptoCtx, data: &[u8]) -> anyhow::Result<Vec<u8>> {
    let (compressed, is_compressed) = if data.len() > COMPRESS_THRESHOLD {
        let compressed = zstd_compress(data)?;
        if compressed.len() < data.len() {
            (compressed, true)
        } else {
            (data.to_vec(), false)
        }
    } else {
        (data.to_vec(), false)
    };

    // 加密
    let encrypted = crypto.encrypt(&compressed)?;

    // HMAC
    let hmac = crypto.compute_hmac(&encrypted);

    // 组装: [4字节总长度][1字节标志][加密数据][HMAC]
    let flag = if is_compressed { 1u8 } else { 0u8 };
    let payload_len = (1 + encrypted.len() + hmac.len()) as u32;
    let mut frame = Vec::with_capacity(4 + payload_len as usize);
    frame.extend_from_slice(&payload_len.to_be_bytes());
    frame.push(flag);
    frame.extend_from_slice(&encrypted);
    frame.extend_from_slice(&hmac);
    Ok(frame)
}

/// 解密+解压帧
pub fn decrypt_and_decompress(crypto: &CryptoCtx, buf: &[u8]) -> anyhow::Result<(Vec<u8>, usize)> {
    if buf.len() < 4 {
        return Err(anyhow::anyhow!("缓冲区不足 4 字节"));
    }
    let payload_len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    if buf.len() < 4 + payload_len {
        return Err(anyhow::anyhow!("帧不完整"));
    }

    let payload = &buf[4..4 + payload_len];
    if payload.len() < 1 + 32 {
        return Err(anyhow::anyhow!("载荷太短"));
    }

    let flag = payload[0];
    let is_compressed = flag == 1;

    let encrypted_and_hmac = &payload[1..];
    if encrypted_and_hmac.len() < 32 {
        return Err(anyhow::anyhow!("加密数据太短"));
    }

    let encrypted_len = encrypted_and_hmac.len() - 32;
    let encrypted = &encrypted_and_hmac[..encrypted_len];
    let received_hmac = &encrypted_and_hmac[encrypted_len..];

    // 验证 HMAC
    if !crypto.verify_hmac(encrypted, received_hmac) {
        let expected_mac = crypto.compute_hmac(encrypted);
        return Err(anyhow::anyhow!(
            "HMAC 验证失败: 数据可能被篡改或密钥不匹配 (expected={:?}, got={:?})",
            hex::encode(&expected_mac[..4]),
            hex::encode(&received_hmac[..4.min(received_hmac.len())])
        ));
    }

    // 解密
    let decrypted = crypto.decrypt(encrypted)?;

    // 解压
    let result = if is_compressed {
        zstd_decompress(&decrypted)?
    } else {
        decrypted
    };

    Ok((result, 4 + payload_len))
}

/// zstd 压缩
fn zstd_compress(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut encoder = zstd::Encoder::new(Vec::new(), 3)?;
    encoder.write_all(data)?;
    let compressed = encoder.finish()?;
    Ok(compressed)
}

/// zstd 解压
fn zstd_decompress(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut decoder = zstd::Decoder::new(data)?;
    let mut decompressed = Vec::new();
    decoder.read_to_end(&mut decompressed)?;
    Ok(decompressed)
}

// ======================== 流式帧读取 ========================

/// 流式帧读取器
/// 从 TcpStream 读取数据并解析出完整的帧
pub struct FrameReader {
    buffer: Vec<u8>,
}

impl FrameReader {
    pub fn new() -> Self {
        Self {
            buffer: Vec::with_capacity(65536),
        }
    }

    /// 向缓冲区追加数据
    pub fn feed(&mut self, data: &[u8]) {
        self.buffer.extend_from_slice(data);
    }

    /// 尝试读取一个完整的 RelayFrame
    ///
    /// Bug-035 修复: 原实现将所有 `decode_frame` 错误都视为 "帧不完整" 并返回 `Ok(None)`,
    /// 这会静默吞掉真正的错误 (如帧类型无效、载荷校验失败、声明长度过大等),
    /// 导致数据损坏或攻击无法被检测.
    ///
    /// 现在区分:
    /// - 缓冲区数据不足 (需要更多数据) → `Ok(None)`
    /// - 帧已完整但内容非法 (损坏/攻击) → `Err(...)`
    pub fn read_frame(&mut self) -> anyhow::Result<Option<RelayFrame>> {
        // 帧头最少 3 字节: [2字节长度][1字节类型]
        if self.buffer.len() < 3 {
            return Ok(None);
        }

        // 解析声明长度, 判断帧是否已完整接收
        let payload_len = u16::from_be_bytes([self.buffer[0], self.buffer[1]]) as usize;
        let total_len = 2 + 1 + payload_len;

        if self.buffer.len() < total_len {
            // 缓冲区不足, 帧尚未完整接收
            return Ok(None);
        }

        // 帧已完整, 执行完整解码 (含载荷校验)
        match decode_frame(&self.buffer) {
            Ok((frame, consumed)) => {
                self.buffer.drain(..consumed);
                Ok(Some(frame))
            }
            Err(e) => {
                // 帧已完整但解码失败 = 数据损坏或攻击, 不再静默吞掉
                Err(anyhow::anyhow!("帧解码失败 (数据损坏或篡改): {}", e))
            }
        }
    }

    /// 尝试读取一个加密帧并解密+解压
    ///
    /// Bug-035 修复: 原实现将所有 `decrypt_and_decompress` 错误都返回 `Ok(None)`,
    /// 静默吞掉 HMAC 验证失败 (篡改)、解密失败 (密钥不匹配) 等严重错误.
    ///
    /// 现在区分:
    /// - 缓冲区数据不足 (需要更多数据) → `Ok(None)`
    /// - 帧已完整但解密/HMAC 失败 (篡改/损坏) → `Err(...)`
    pub fn read_encrypted_frame(&mut self, crypto: &CryptoCtx) -> anyhow::Result<Option<Vec<u8>>> {
        // 加密帧头: [4字节总长度]
        if self.buffer.len() < 4 {
            return Ok(None);
        }

        let payload_len = u32::from_be_bytes([
            self.buffer[0],
            self.buffer[1],
            self.buffer[2],
            self.buffer[3],
        ]) as usize;

        // 防御: 声明长度过大 (上限 1MB, 超过即视为攻击)
        if payload_len > 1024 * 1024 {
            return Err(anyhow::anyhow!(
                "加密帧声明载荷过大: {} 字节 (上限 1MB), 可能是攻击或数据损坏",
                payload_len
            ));
        }

        let total_len = 4 + payload_len;
        if self.buffer.len() < total_len {
            // 缓冲区不足, 帧尚未完整接收
            return Ok(None);
        }

        // 帧已完整, 执行解密+解压 (含 HMAC 校验)
        match decrypt_and_decompress(crypto, &self.buffer) {
            Ok((plaintext, consumed)) => {
                self.buffer.drain(..consumed);
                Ok(Some(plaintext))
            }
            Err(e) => {
                // 帧已完整但解密/HMAC 失败 = 篡改或密钥不匹配, 不再静默吞掉
                Err(anyhow::anyhow!("加密帧解密失败 (篡改或密钥不匹配): {}", e))
            }
        }
    }
}

impl Default for FrameReader {
    fn default() -> Self {
        Self::new()
    }
}
