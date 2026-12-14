pub const PKT_PUNCH: u8 = 0;
pub const PKT_OPEN: u8 = 1;
pub const PKT_DATA: u8 = 2;
pub const PKT_CLOSE: u8 = 3;

pub const HEADER_LEN: usize = 5;
const MAGIC: [u8; 2] = [b'M', b'C'];

pub fn pack(kind: u8, sid: u16, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(&MAGIC);
    out.push(kind);
    out.extend_from_slice(&sid.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn parse(data: &[u8]) -> Option<(u8, u16, &[u8])> {
    if data.len() < HEADER_LEN || data[0] != MAGIC[0] || data[1] != MAGIC[1] {
        return None;
    }
    Some((data[2], u16::from_be_bytes([data[3], data[4]]), &data[HEADER_LEN..]))
}

pub fn looks_like_frame(data: &[u8]) -> bool {
    data.len() >= HEADER_LEN && data[0] == MAGIC[0] && data[1] == MAGIC[1]
}
