use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use rand::RngCore;

const MAGIC_COOKIE: u32 = 0x2112_A442;
const MAGIC_BYTES: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];
const BINDING_RESPONSE: [u8; 2] = [0x01, 0x01];
const ATTR_XOR_MAPPED: u16 = 0x0020;
const ATTR_MAPPED: u16 = 0x0001;

pub fn build_request() -> (Vec<u8>, [u8; 12]) {
    let mut txid = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut txid);
    let mut packet = Vec::with_capacity(20);
    packet.extend_from_slice(&[0x00, 0x01, 0x00, 0x00]);
    packet.extend_from_slice(&MAGIC_BYTES);
    packet.extend_from_slice(&txid);
    (packet, txid)
}

pub fn looks_like_response(data: &[u8]) -> bool {
    data.len() >= 20 && data[0..2] == BINDING_RESPONSE && data[4..8] == MAGIC_BYTES
}

pub fn parse_response(data: &[u8], txid: &[u8; 12]) -> Option<SocketAddr> {
    if !looks_like_response(data) || data.len() < 20 || data[8..20] != *txid {
        return None;
    }
    let cookie = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    let length = u16::from_be_bytes([data[2], data[3]]) as usize;
    let end = (20 + length).min(data.len());
    let mut offset = 20;
    while offset + 4 <= end {
        let attr_type = u16::from_be_bytes([data[offset], data[offset + 1]]);
        let attr_len = u16::from_be_bytes([data[offset + 2], data[offset + 3]]) as usize;
        let body_start = offset + 4;
        let body_end = body_start + attr_len;
        if body_end > end {
            return None;
        }
        let body = &data[body_start..body_end];
        if (attr_type == ATTR_XOR_MAPPED || attr_type == ATTR_MAPPED) && body.len() >= 8 {
            let family = body[1];
            let port = u16::from_be_bytes([body[2], body[3]]);
            let port = if attr_type == ATTR_XOR_MAPPED {
                port ^ (cookie >> 16) as u16
            } else {
                port
            };
            if family == 0x01 {
                let mut raw = [0u8; 4];
                raw.copy_from_slice(&body[4..8]);
                let ip = if attr_type == ATTR_XOR_MAPPED {
                    let value = u32::from_be_bytes(raw) ^ cookie;
                    Ipv4Addr::from(value)
                } else {
                    Ipv4Addr::from(raw)
                };
                return Some(SocketAddr::new(IpAddr::V4(ip), port));
            }
            if family == 0x02 && body.len() >= 20 {
                let mut raw = [0u8; 16];
                raw.copy_from_slice(&body[4..20]);
                let ip = if attr_type == ATTR_XOR_MAPPED {
                    let mut masked = [0u8; 16];
                    masked[..4].copy_from_slice(&MAGIC_BYTES);
                    masked[4..].copy_from_slice(txid);
                    let mut value = [0u8; 16];
                    for i in 0..16 {
                        value[i] = raw[i] ^ masked[i];
                    }
                    Ipv6Addr::from(value)
                } else {
                    Ipv6Addr::from(raw)
                };
                return Some(SocketAddr::new(IpAddr::V6(ip), port));
            }
        }
        offset = body_end;
    }
    None
}
