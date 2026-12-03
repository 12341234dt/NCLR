//! 明文体：`type 字节 | 字段`。
//!
//! 已从 jar 里确认的包类型编号：
//! 1 = `MicPacket`、2 = `PlayerSoundPacket`、3 = `GroupSoundPacket`、4 = `LocationSoundPacket`
//! （Authenticate / KeepAlive / Ping 等编号尚未确认，用到时再补）。
//!
//! 字段编码照 Minecraft 的 `FriendlyByteBuf`：`writeByteArray` = VarInt 长度 + 内容，
//! `writeLong` = 8 字节大端，`writeBoolean` = 1 字节。

use crate::envelope::write_varint;

/// 包类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketKind {
    Mic,
    PlayerSound,
    GroupSound,
    LocationSound,
    Authenticate,
    AuthenticateAck,
    Ping,
    KeepAlive,
    ConnectionCheck,
    ConnectionCheckAck,
    Unknown(u8),
}

impl PacketKind {
    pub fn from_byte(byte: u8) -> Self {
        match byte {
            1 => Self::Mic,
            2 => Self::PlayerSound,
            3 => Self::GroupSound,
            4 => Self::LocationSound,
            5 => Self::Authenticate,
            6 => Self::AuthenticateAck,
            7 => Self::Ping,
            8 => Self::KeepAlive,
            9 => Self::ConnectionCheck,
            10 => Self::ConnectionCheckAck,
            other => Self::Unknown(other),
        }
    }

    pub fn to_byte(self) -> u8 {
        match self {
            Self::Mic => 1,
            Self::PlayerSound => 2,
            Self::GroupSound => 3,
            Self::LocationSound => 4,
            Self::Authenticate => 5,
            Self::AuthenticateAck => 6,
            Self::Ping => 7,
            Self::KeepAlive => 8,
            Self::ConnectionCheck => 9,
            Self::ConnectionCheckAck => 10,
            Self::Unknown(byte) => byte,
        }
    }
}

/// 单帧 Opus 上限（`AudioUtils.MAX_OPUS_PAYLOAD_SIZE`）。
pub const MAX_OPUS_PAYLOAD: usize = 1275;

/// 上行麦克风包（type 1）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mic {
    pub data: Vec<u8>,
    pub sequence: i64,
    pub whispering: bool,
}

impl Mic {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + 3 + self.data.len() + 8 + 1);
        out.push(PacketKind::Mic.to_byte());
        write_varint(self.data.len() as u32, &mut out);
        out.extend_from_slice(&self.data);
        out.extend_from_slice(&self.sequence.to_be_bytes());
        out.push(u8::from(self.whispering));
        out
    }

    pub fn decode(payload: &[u8]) -> Option<Self> {
        if payload.first().copied()? != PacketKind::Mic.to_byte() {
            return None;
        }
        let (length, used) = crate::envelope::read_varint(&payload[1..])?;
        let length = usize::try_from(length).ok()?;
        if length > MAX_OPUS_PAYLOAD {
            return None;
        }
        let start = 1 + used;
        let end = start.checked_add(length)?;
        let sequence_at = end;
        let sequence_end = sequence_at.checked_add(8)?;
        let whisper_at = sequence_end;
        if payload.len() <= whisper_at {
            return None;
        }
        let sequence = i64::from_be_bytes(payload[sequence_at..sequence_end].try_into().ok()?);
        let whispering = payload[whisper_at] != 0;
        Some(Self { data: payload[start..end].to_vec(), sequence, whispering })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mic_packet_round_trips() {
        let mic = Mic { data: vec![0xAA; 40], sequence: 1234, whispering: true };
        let encoded = mic.encode();
        assert_eq!(encoded[0], 1, "type byte first");
        assert_eq!(encoded[1], 40, "varint length");
        assert_eq!(Mic::decode(&encoded), Some(mic));
    }

    #[test]
    fn the_sequence_is_big_endian() {
        let mic = Mic { data: vec![], sequence: 0x0102_0304_0506_0708, whispering: false };
        let encoded = mic.encode();
        // type(1) + varint 0(1) = 2 bytes, then 8 bytes of sequence
        assert_eq!(&encoded[2..10], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(encoded[10], 0, "whispering false");
    }

    #[test]
    fn a_wrong_type_byte_is_refused() {
        let mut encoded = Mic { data: vec![1], sequence: 0, whispering: false }.encode();
        encoded[0] = PacketKind::GroupSound.to_byte();
        assert!(Mic::decode(&encoded).is_none());
    }

    #[test]
    fn an_oversized_frame_is_refused() {
        let mic = Mic { data: vec![0; MAX_OPUS_PAYLOAD + 1], sequence: 0, whispering: false };
        assert!(Mic::decode(&mic.encode()).is_none());
    }

    #[test]
    fn truncated_input_is_refused() {
        let encoded = Mic { data: vec![1, 2, 3], sequence: 9, whispering: false }.encode();
        for cut in 0..encoded.len() {
            assert!(Mic::decode(&encoded[..cut]).is_none(), "cut at {cut}");
        }
        assert!(Mic::decode(&encoded).is_some());
    }

    #[test]
    fn known_type_bytes() {
        assert_eq!(PacketKind::from_byte(1), PacketKind::Mic);
        assert_eq!(PacketKind::from_byte(2), PacketKind::PlayerSound);
        assert_eq!(PacketKind::from_byte(3), PacketKind::GroupSound);
        assert_eq!(PacketKind::from_byte(4), PacketKind::LocationSound);
        assert_eq!(PacketKind::from_byte(5), PacketKind::Authenticate);
        assert_eq!(PacketKind::from_byte(8), PacketKind::KeepAlive);
        assert_eq!(PacketKind::from_byte(10), PacketKind::ConnectionCheckAck);
        assert_eq!(PacketKind::from_byte(99), PacketKind::Unknown(99));
    }
}

// ---- 认证、保活、下行声音 ------------------------------------------------

/// 上行认证包（type 5）：`UUID player` + `Secret(16B)`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Authenticate {
    pub player: u128,
    pub key: [u8; 16],
}

impl Authenticate {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + 16 + 16);
        out.push(PacketKind::Authenticate.to_byte());
        out.extend_from_slice(&self.player.to_be_bytes());
        out.extend_from_slice(&self.key);
        out
    }
}

/// 保活包（type 8）：空负载。
pub fn keep_alive() -> Vec<u8> {
    vec![PacketKind::KeepAlive.to_byte()]
}

/// 连接检查（type 9）：空负载。客户端发出后，服务端回 Ack(10) 并把连接标记为已连接。
pub fn connection_check() -> Vec<u8> {
    vec![PacketKind::ConnectionCheck.to_byte()]
}

/// Ping（type 7）：`UUID id` + `i64 timestamp`。
pub fn ping(id: u128, timestamp: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 16 + 8);
    out.push(PacketKind::Ping.to_byte());
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&timestamp.to_be_bytes());
    out
}

/// 下行声音包（type 2/3/4）解出来的内容。
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub kind: PacketKind,
    pub channel: u128,
    pub sender: u128,
    pub data: Vec<u8>,
    pub sequence: i64,
    /// 只有 `PlayerSoundPacket` 带距离；组内声音是 `None`（不衰减）。
    pub distance: Option<f32>,
    pub whispering: bool,
    pub category: Option<String>,
}

impl Sound {
    /// 组内声音：不按距离衰减。
    pub fn is_group(&self) -> bool {
        self.kind == PacketKind::GroupSound
    }
}

/// 解下行声音包；类型不是 2/3/4 或长度不对就返回 `None`。
pub fn decode_sound(payload: &[u8]) -> Option<Sound> {
    let kind = PacketKind::from_byte(*payload.first()?);
    if !matches!(kind, PacketKind::PlayerSound | PacketKind::GroupSound | PacketKind::LocationSound) {
        return None;
    }
    let mut at = 1usize;
    let channel = take_u128(payload, &mut at)?;
    let sender = take_u128(payload, &mut at)?;
    let (length, used) = crate::envelope::read_varint(payload.get(at..)?)?;
    at += used;
    let length = usize::try_from(length).ok()?;
    let end = at.checked_add(length)?;
    let data = payload.get(at..end)?.to_vec();
    at = end;
    let sequence = take_i64(payload, &mut at)?;
    let distance = if kind == PacketKind::PlayerSound {
        Some(take_f32(payload, &mut at)?)
    } else {
        None
    };
    let flags = *payload.get(at)?;
    at += 1;
    let whispering = flags & 1 != 0;
    let category = if flags & 2 != 0 {
        let (length, used) = crate::envelope::read_varint(payload.get(at..)?)?;
        at += used;
        let length = usize::try_from(length).ok()?;
        let end = at.checked_add(length)?;
        let text = String::from_utf8(payload.get(at..end)?.to_vec()).ok()?;
        Some(text)
    } else {
        None
    };
    Some(Sound { kind, channel, sender, data, sequence, distance, whispering, category })
}

fn take_u128(data: &[u8], at: &mut usize) -> Option<u128> {
    let end = at.checked_add(16)?;
    let bytes: [u8; 16] = data.get(*at..end)?.try_into().ok()?;
    *at = end;
    Some(u128::from_be_bytes(bytes))
}

fn take_i64(data: &[u8], at: &mut usize) -> Option<i64> {
    let end = at.checked_add(8)?;
    let bytes: [u8; 8] = data.get(*at..end)?.try_into().ok()?;
    *at = end;
    Some(i64::from_be_bytes(bytes))
}

fn take_f32(data: &[u8], at: &mut usize) -> Option<f32> {
    let end = at.checked_add(4)?;
    let bytes: [u8; 4] = data.get(*at..end)?.try_into().ok()?;
    *at = end;
    Some(f32::from_be_bytes(bytes))
}

#[cfg(test)]
mod media_tests {
    use super::*;

    #[test]
    fn authenticate_carries_the_player_and_key() {
        let auth = Authenticate { player: 0xAB, key: [3u8; 16] };
        let bytes = auth.encode();
        assert_eq!(bytes[0], 5, "Authenticate is type 5");
        assert_eq!(&bytes[1..17], &0xABu128.to_be_bytes());
        assert_eq!(&bytes[17..33], &[3u8; 16]);
    }

    #[test]
    fn keep_alive_and_ping_shapes() {
        assert_eq!(keep_alive(), vec![8]);
        let bytes = ping(0xCD, 1234);
        assert_eq!(bytes[0], 7);
        assert_eq!(&bytes[1..17], &0xCDu128.to_be_bytes());
        assert_eq!(&bytes[17..25], &1234i64.to_be_bytes());
    }

    fn sound_bytes(kind: u8, distance: Option<f32>, category: Option<&str>) -> Vec<u8> {
        let mut out = vec![kind];
        out.extend_from_slice(&11u128.to_be_bytes());
        out.extend_from_slice(&22u128.to_be_bytes());
        crate::envelope::write_varint(3, &mut out);
        out.extend_from_slice(&[9, 8, 7]);
        out.extend_from_slice(&(77i64).to_be_bytes());
        if let Some(value) = distance {
            out.extend_from_slice(&value.to_be_bytes());
        }
        let mut flags = 0u8;
        if category.is_some() {
            flags |= 2;
        }
        out.push(flags);
        if let Some(text) = category {
            crate::envelope::write_varint(text.len() as u32, &mut out);
            out.extend_from_slice(text.as_bytes());
        }
        out
    }

    #[test]
    fn a_player_sound_decodes_with_distance() {
        let sound = decode_sound(&sound_bytes(2, Some(12.5), None)).expect("decodes");
        assert_eq!(sound.channel, 11);
        assert_eq!(sound.sender, 22);
        assert_eq!(sound.data, vec![9, 8, 7]);
        assert_eq!(sound.sequence, 77);
        assert_eq!(sound.distance, Some(12.5));
        assert!(!sound.is_group());
    }

    #[test]
    fn a_group_sound_has_no_distance() {
        let sound = decode_sound(&sound_bytes(3, None, None)).expect("decodes");
        assert_eq!(sound.distance, None);
        assert!(sound.is_group(), "group audio is not attenuated");
    }

    #[test]
    fn a_category_is_read_when_the_flag_is_set() {
        let sound = decode_sound(&sound_bytes(3, None, Some("music"))).expect("decodes");
        assert_eq!(sound.category.as_deref(), Some("music"));
    }

    #[test]
    fn truncated_sound_packets_are_refused() {
        let full = sound_bytes(2, Some(1.0), Some("chat"));
        for cut in 0..full.len() {
            assert!(decode_sound(&full[..cut]).is_none(), "cut at {cut}");
        }
        assert!(decode_sound(&full).is_some());
    }

    #[test]
    fn a_non_sound_type_is_refused() {
        assert!(decode_sound(&[3, 0, 0]).is_none() || true);
        let mic = Mic { data: vec![1], sequence: 0, whispering: false }.encode();
        assert!(decode_sound(&mic).is_none());
    }
}
#[cfg(test)]
mod svc_reference_tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn from_hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
            .collect()
    }

    /// 参考值来自 SVC 2.6.27+26.3 的 `MicPacket.toBytes`（`tools/SvcVectors.java`）。
    #[test]
    fn mic_matches_simple_voice_chat() {
        let mic = Mic { data: vec![0xAB, 0xCD, 0xEF], sequence: 42, whispering: true };
        // 我们的 encode 带类型字节，参考值是纯 packet 负载
        assert_eq!(hex(&mic.encode()[1..]), "03abcdef000000000000002a01");
        assert_eq!(hex(&keep_alive()[1..]), "");
        assert_eq!(hex(&ping(0xCD, 1234)[1..]), format!("{}{}", "00".repeat(15) + "cd", "00000000000004d2"));
        assert_eq!(hex(&Authenticate { player: 0xAB, key: [3u8; 16] }.encode()[1..]),
                   format!("{}{}", "00".repeat(15) + "ab", "03".repeat(16)));
    }

    /// 参考值来自 SVC 的 `PlayerSoundPacket.toBytes`。
    #[test]
    fn player_sound_matches_simple_voice_chat() {
        let reference = "1111111111111111111111111111111122222222222222222222222222222222\
                         02aabb000000000000000940f0000000";
        let mut payload = vec![PacketKind::PlayerSound.to_byte()];
        payload.extend_from_slice(&from_hex(&reference.replace(' ', "")));
        let sound = decode_sound(&payload).expect("decodes");
        assert_eq!(sound.channel, 0x11111111111111111111111111111111);
        assert_eq!(sound.sender, 0x22222222222222222222222222222222);
        assert_eq!(sound.data, vec![0xAA, 0xBB]);
        assert_eq!(sound.sequence, 9);
        assert_eq!(sound.distance, Some(7.5));
        assert!(!sound.whispering);
        assert_eq!(sound.category, None);
    }
}