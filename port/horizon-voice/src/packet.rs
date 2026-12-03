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
    Unknown(u8),
}

impl PacketKind {
    pub fn from_byte(byte: u8) -> Self {
        match byte {
            1 => Self::Mic,
            2 => Self::PlayerSound,
            3 => Self::GroupSound,
            4 => Self::LocationSound,
            other => Self::Unknown(other),
        }
    }

    pub fn to_byte(self) -> u8 {
        match self {
            Self::Mic => 1,
            Self::PlayerSound => 2,
            Self::GroupSound => 3,
            Self::LocationSound => 4,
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
        assert_eq!(PacketKind::from_byte(9), PacketKind::Unknown(9));
    }
}
