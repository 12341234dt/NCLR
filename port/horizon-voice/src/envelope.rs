//! UDP 数据报的两种信封。方向不同，布局也不同（都在 jar 的字节码里确认过）：
//!
//! 客户端 → 服务端（`NetworkMessage.write` + `readPacketServer`）：
//! `0xFF | 发送者 UUID(16) | VarInt 长度 | 加密体`
//!
//! 服务端 → 客户端（`NetworkMessage.writeServer`）：
//! `0xFF | VarInt 长度 | 加密体`
//!
//! 加密体都是 `IV(12) || 密文 || tag(16)`，解密后首字节是包类型。

use crate::crypto::Secret;

/// 数据报魔数。
pub const MAGIC: u8 = 0xFF;
/// 加密体上限（`readByteArray(2048)`）。
pub const MAX_BODY: usize = 2048;

/// 解析结果。
pub struct Parsed<'a> {
    /// 只有客户端→服务端的数据报带发送者 UUID。
    pub sender: Option<u128>,
    pub body: &'a [u8],
}

/// 客户端→服务端：带发送者 UUID。
pub fn datagram(sender: u128, encrypted_body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 16 + 3 + encrypted_body.len());
    out.push(MAGIC);
    out.extend_from_slice(&sender.to_be_bytes());
    write_varint(encrypted_body.len() as u32, &mut out);
    out.extend_from_slice(encrypted_body);
    out
}

/// 服务端→客户端：不带 UUID。
pub fn clientbound_datagram(encrypted_body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 3 + encrypted_body.len());
    out.push(MAGIC);
    write_varint(encrypted_body.len() as u32, &mut out);
    out.extend_from_slice(encrypted_body);
    out
}

/// 解客户端→服务端的数据报。
pub fn parse(bytes: &[u8]) -> Option<Parsed<'_>> {
    if bytes.first().copied()? != MAGIC || bytes.len() < 1 + 16 + 1 {
        return None;
    }
    let mut sender = [0u8; 16];
    sender.copy_from_slice(&bytes[1..17]);
    let body = body_after(bytes, 17)?;
    Some(Parsed { sender: Some(u128::from_be_bytes(sender)), body })
}

/// 解服务端→客户端的数据报。
pub fn parse_clientbound(bytes: &[u8]) -> Option<Parsed<'_>> {
    if bytes.first().copied()? != MAGIC {
        return None;
    }
    let body = body_after(bytes, 1)?;
    Some(Parsed { sender: None, body })
}

/// 读出 `VarInt 长度 + 内容`。
fn body_after(bytes: &[u8], start: usize) -> Option<&[u8]> {
    let (length, used) = read_varint(bytes.get(start..)?)?;
    let length = usize::try_from(length).ok()?;
    if length > MAX_BODY {
        return None;
    }
    let begin = start.checked_add(used)?;
    let end = begin.checked_add(length)?;
    (end <= bytes.len()).then(|| &bytes[begin..end])
}

/// 组包 + 加密（客户端→服务端）。
pub fn sealed_datagram(sender: u128, secret: &Secret, plaintext: &[u8]) -> Vec<u8> {
    datagram(sender, &secret.encrypt(plaintext))
}

/// 组包 + 加密（服务端→客户端）。
pub fn sealed_clientbound(secret: &Secret, plaintext: &[u8]) -> Vec<u8> {
    clientbound_datagram(&secret.encrypt(plaintext))
}

/// 解包 + 解密（客户端→服务端）。
pub fn open_datagram(secret: &Secret, bytes: &[u8]) -> Option<(u128, Vec<u8>)> {
    let parsed = parse(bytes)?;
    let plaintext = secret.decrypt(parsed.body)?;
    Some((parsed.sender?, plaintext))
}

/// 解包 + 解密（服务端→客户端）。
pub fn open_clientbound(secret: &Secret, bytes: &[u8]) -> Option<Vec<u8>> {
    let parsed = parse_clientbound(bytes)?;
    secret.decrypt(parsed.body)
}

/// Minecraft 的 VarInt：7 位一组，低位在前，最高位是"还有后续"。
pub fn write_varint(value: u32, out: &mut Vec<u8>) {
    let mut remaining = value;
    loop {
        let byte = (remaining & 0x7F) as u8;
        remaining >>= 7;
        if remaining == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
}

/// 解 VarInt，返回（值，占用字节数）。
pub fn read_varint(bytes: &[u8]) -> Option<(u32, usize)> {
    let mut value: u32 = 0;
    for index in 0..5 {
        let byte = *bytes.get(index)?;
        value |= u32::from(byte & 0x7F) << (7 * index);
        if byte & 0x80 == 0 {
            return Some((value, index + 1));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_matches_the_minecraft_encoding() {
        for (value, bytes) in [
            (0u32, vec![0x00]),
            (1, vec![0x01]),
            (127, vec![0x7F]),
            (128, vec![0x80, 0x01]),
            (255, vec![0xFF, 0x01]),
            (2147483647, vec![0xFF, 0xFF, 0xFF, 0xFF, 0x07]),
        ] {
            let mut out = Vec::new();
            write_varint(value, &mut out);
            assert_eq!(out, bytes, "encoding {value}");
            assert_eq!(read_varint(&bytes), Some((value, bytes.len())), "decoding {value}");
        }
    }

    #[test]
    fn the_serverbound_layout_has_a_uuid() {
        let secret = Secret::from_bytes(&[9u8; 16]).unwrap();
        let body = secret.encrypt(&[1u8, 2, 3][..]);
        let bytes = datagram(7, &body);
        assert_eq!(bytes[0], MAGIC);
        assert_eq!(&bytes[1..17], &7u128.to_be_bytes());
        assert_eq!(bytes[17], body.len() as u8);
        assert_eq!(&bytes[18..], &body[..]);
        let opened = open_datagram(&secret, &bytes).expect("opens");
        assert_eq!(opened.0, 7);
        assert_eq!(opened.1, vec![1, 2, 3]);
    }

    #[test]
    fn the_clientbound_layout_has_no_uuid() {
        let secret = Secret::from_bytes(&[0x42; 16]).unwrap();
        let bytes = sealed_clientbound(&secret, b"ack");
        assert_eq!(bytes[0], MAGIC);
        // 第二个字节就是 VarInt 长度（IV 12 + 密文 3 + tag 16 = 31）
        assert_eq!(bytes[1], 31);
        assert_eq!(open_clientbound(&secret, &bytes).as_deref(), Some(&b"ack"[..]));
        assert!(parse_clientbound(&bytes).expect("parses").sender.is_none());
    }

    #[test]
    fn the_two_layouts_are_not_confused() {
        let secret = Secret::from_bytes(&[0x11; 16]).unwrap();
        let inbound = sealed_clientbound(&secret, b"x");
        // 客户端→服务端解析器会把它当成「UUID 以 0x1f 开头」，所以长度对不上就拒绝
        assert!(open_datagram(&secret, &inbound).is_none());
    }

    #[test]
    fn bad_magic_short_and_oversized_bodies_are_refused() {
        let secret = Secret::generate();
        let mut bytes = sealed_clientbound(&secret, b"y");
        assert!(open_clientbound(&secret, &bytes).is_some());
        bytes[0] = 0;
        assert!(parse_clientbound(&bytes).is_none());
        assert!(parse_clientbound(&[]).is_none());
        assert!(parse_clientbound(&[MAGIC]).is_none());

        let mut oversized = vec![MAGIC];
        write_varint((MAX_BODY + 1) as u32, &mut oversized);
        assert!(parse_clientbound(&oversized).is_none());
    }

    #[test]
    fn a_flipped_bit_fails_to_decrypt() {
        let secret = Secret::generate();
        let mut bytes = sealed_clientbound(&secret, b"hello");
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        assert!(open_clientbound(&secret, &bytes).is_none());
    }
}
