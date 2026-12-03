//! UDP 数据报：`0xFF | 发送者 UUID(16) | VarInt 长度 | 加密体`。
//!
//! 已从 `NetworkMessage.readPacketServer` / `write` 的字节码确认：
//! 先读 magic `0xFF`，再读 UUID，再读一个最多 2048 字节的 byteArray（Minecraft 的
//! `readByteArray` = VarInt 长度 + 内容），内容是 `Secret.encrypt` 的结果。

use crate::crypto::Secret;

/// 数据报魔数。
pub const MAGIC: u8 = 0xFF;
/// 加密体上限（`readByteArray(2048)`）。
pub const MAX_BODY: usize = 2048;

/// 一个解析出来的数据报（借用输入）。
pub struct Parsed<'a> {
    pub sender: u128,
    pub body: &'a [u8],
}

/// 组数据报。
pub fn datagram(sender: u128, encrypted_body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 16 + 3 + encrypted_body.len());
    out.push(MAGIC);
    out.extend_from_slice(&sender.to_be_bytes());
    write_varint(encrypted_body.len() as u32, &mut out);
    out.extend_from_slice(encrypted_body);
    out
}

/// 解数据报；长度不对、魔数不对、超长都返回 `None`。
pub fn parse(bytes: &[u8]) -> Option<Parsed<'_>> {
    if bytes.len() < 1 + 16 + 1 {
        return None;
    }
    if bytes[0] != MAGIC {
        return None;
    }
    let mut sender_bytes = [0u8; 16];
    sender_bytes.copy_from_slice(&bytes[1..17]);
    let (len, used) = read_varint(&bytes[17..])?;
    let len = usize::try_from(len).ok()?;
    if len > MAX_BODY {
        return None;
    }
    let start = 17 + used;
    let end = start.checked_add(len)?;
    if end > bytes.len() {
        return None;
    }
    Some(Parsed { sender: u128::from_be_bytes(sender_bytes), body: &bytes[start..end] })
}

/// 组包 + 加密，一步到位。
pub fn sealed_datagram(sender: u128, secret: &Secret, plaintext: &[u8]) -> Vec<u8> {
    datagram(sender, &secret.encrypt(plaintext))
}

/// 解包 + 解密；任何一步失败都返回 `None`。
pub fn open_datagram(secret: &Secret, bytes: &[u8]) -> Option<(u128, Vec<u8>)> {
    let parsed = parse(bytes)?;
    let plaintext = secret.decrypt(parsed.body)?;
    Some((parsed.sender, plaintext))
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
    fn a_datagram_round_trips() {
        let secret = Secret::generate();
        let sender = 0x1234_5678_9abc_def0_1122_3344_5566_7788u128;
        let datagram = sealed_datagram(sender, &secret, b"hello voice");
        let (who, plaintext) = open_datagram(&secret, &datagram).expect("opens");
        assert_eq!(who, sender);
        assert_eq!(plaintext, b"hello voice");
    }

    #[test]
    fn the_layout_is_magic_uuid_length_body() {
        let secret = Secret::from_bytes(&[9u8; 16]).unwrap();
        let body = secret.encrypt(&[1u8, 2, 3][..]);
        let bytes = datagram(7, &body);
        assert_eq!(bytes[0], MAGIC);
        assert_eq!(&bytes[1..17], &7u128.to_be_bytes());
        assert_eq!(bytes[17], body.len() as u8, "short bodies use a one-byte varint");
        assert_eq!(&bytes[18..], &body[..]);
    }

    #[test]
    fn bad_magic_or_short_input_is_refused() {
        let secret = Secret::generate();
        let mut bytes = sealed_datagram(1, &secret, b"x");
        assert!(open_datagram(&secret, &bytes).is_some());
        bytes[0] = 0x00;
        assert!(parse(&bytes).is_none());
        assert!(parse(&[]).is_none());
        assert!(parse(&[MAGIC; 8]).is_none());
    }

    #[test]
    fn an_oversized_body_is_refused() {
        let mut bytes = vec![MAGIC];
        bytes.extend_from_slice(&1u128.to_be_bytes());
        write_varint((MAX_BODY + 1) as u32, &mut bytes);
        assert!(parse(&bytes).is_none());
    }
}
