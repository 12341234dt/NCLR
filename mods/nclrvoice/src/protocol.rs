//! 语音线协议 v1 的编解码，规范见 `voice/docs/protocol.md`。
//!
//! 固定 32 字节包头 + 严格长度校验：任何不一致都整包丢弃，不做部分接受。
//! 这个文件不依赖 `mod_api`，`rustc --test src/protocol.rs` 可以单独跑。

/// 包头长度，字节。
pub const HEADER_LEN: usize = 36;
/// magic：`NCV1`。
pub const MAGIC: [u8; 4] = *b"NCV1";
/// 协议版本。
pub const VERSION: u8 = 1;
/// 单包最大字节数：包头 + 960 个 16 位采样。
pub const MAX_PACKET: usize = HEADER_LEN + MAX_PAYLOAD;
/// payload 最大字节数。
pub const MAX_PAYLOAD: usize = 1920;
/// 单帧最多采样点数（48 kHz 下 20 ms）。
pub const MAX_FRAMES: u16 = 960;
/// v1 只有单声道。
pub const CHANNELS: u8 = 1;

/// 包类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 一帧音频。
    Audio,
    /// 握手。
    Hello,
    /// 离开。
    Bye,
}

impl Kind {
    fn code(self) -> u8 {
        match self {
            Kind::Audio => 1,
            Kind::Hello => 2,
            Kind::Bye => 3,
        }
    }

    fn from_code(code: u8) -> Result<Self, DecodeError> {
        match code {
            1 => Ok(Kind::Audio),
            2 => Ok(Kind::Hello),
            3 => Ok(Kind::Bye),
            other => Err(DecodeError::UnknownKind(other)),
        }
    }
}

/// 采样格式。`3`（Opus）留给后续版本。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    /// 16 位有符号小端。
    PcmS16Le,
    /// 32 位浮点小端。
    PcmF32Le,
}

impl Codec {
    fn code(self) -> u8 {
        match self {
            Codec::PcmS16Le => 1,
            Codec::PcmF32Le => 2,
        }
    }

    fn from_code(code: u8) -> Result<Self, DecodeError> {
        match code {
            1 => Ok(Codec::PcmS16Le),
            2 => Ok(Codec::PcmF32Le),
            other => Err(DecodeError::UnknownCodec(other)),
        }
    }

    /// 每个采样点占多少字节。
    pub fn bytes_per_sample(self) -> usize {
        match self {
            Codec::PcmS16Le => 2,
            Codec::PcmF32Le => 4,
        }
    }
}

/// 一个包，`payload` 借自输入缓冲区。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame<'a> {
    pub kind: Kind,
    pub speaker: u16,
    pub sequence: u32,
    pub sample_rate: u32,
    pub codec: Codec,
    pub frame_count: u16,
    /// 握手时服务端发的会话令牌。
    pub token: u32,
    pub position: [f32; 3],
    pub payload: &'a [u8],
}

/// 解码失败的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    BadMagic,
    UnsupportedVersion(u8),
    UnknownKind(u8),
    UnknownCodec(u8),
    TooShort,
    TooLarge,
    BadChannels(u8),
    BadFrameCount(u16),
    BadPayloadLength { expected: usize, actual: usize },
    BadSampleRate(u32),
    NonAudioPayload { kind: Kind },
    NotFinitePosition,
}

/// 解一个包。失败时调用方必须整包丢弃。
pub fn decode(bytes: &[u8]) -> Result<Frame<'_>, DecodeError> {
    if bytes.len() < HEADER_LEN {
        return Err(DecodeError::TooShort);
    }
    if bytes.len() > MAX_PACKET {
        return Err(DecodeError::TooLarge);
    }
    if bytes[0..4] != MAGIC {
        return Err(DecodeError::BadMagic);
    }
    let version = bytes[4];
    if version != VERSION {
        return Err(DecodeError::UnsupportedVersion(version));
    }
    let kind = Kind::from_code(bytes[5])?;
    let speaker = u16::from_le_bytes([bytes[6], bytes[7]]);
    let sequence = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let sample_rate = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let codec = Codec::from_code(bytes[16])?;
    let channels = bytes[17];
    if channels != CHANNELS {
        return Err(DecodeError::BadChannels(channels));
    }
    let frame_count = u16::from_le_bytes([bytes[18], bytes[19]]);
    if frame_count > MAX_FRAMES {
        return Err(DecodeError::BadFrameCount(frame_count));
    }
    let token = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    let position = [
        f32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]),
        f32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]),
        f32::from_le_bytes([bytes[32], bytes[33], bytes[34], bytes[35]]),
    ];
    if !position.iter().all(|value| value.is_finite()) {
        return Err(DecodeError::NotFinitePosition);
    }
    let payload = &bytes[HEADER_LEN..];

    match kind {
        Kind::Audio => {
            if sample_rate == 0 {
                return Err(DecodeError::BadSampleRate(sample_rate));
            }
            let expected = frame_count as usize * codec.bytes_per_sample();
            if payload.len() != expected {
                return Err(DecodeError::BadPayloadLength { expected, actual: payload.len() });
            }
        }
        Kind::Hello | Kind::Bye => {
            if !payload.is_empty() || frame_count != 0 {
                return Err(DecodeError::NonAudioPayload { kind });
            }
        }
    }

    Ok(Frame { kind, speaker, sequence, sample_rate, codec, frame_count, token, position, payload })
}

/// 编码一个包，追加到 `out`。
pub fn encode(frame: &Frame<'_>, out: &mut Vec<u8>) {
    out.reserve(HEADER_LEN + frame.payload.len());
    out.extend_from_slice(&MAGIC);
    out.push(VERSION);
    out.push(frame.kind.code());
    out.extend_from_slice(&frame.speaker.to_le_bytes());
    out.extend_from_slice(&frame.sequence.to_le_bytes());
    out.extend_from_slice(&frame.sample_rate.to_le_bytes());
    out.push(frame.codec.code());
    out.push(CHANNELS);
    out.extend_from_slice(&frame.frame_count.to_le_bytes());
    out.extend_from_slice(&frame.token.to_le_bytes());
    for axis in frame.position {
        out.extend_from_slice(&axis.to_le_bytes());
    }
    out.extend_from_slice(frame.payload);
}

/// 把 payload 解成单声道 f32。
pub fn samples(frame: &Frame<'_>) -> Vec<f32> {
    match frame.codec {
        Codec::PcmS16Le => frame
            .payload
            .chunks_exact(2)
            .map(|pair| f32::from(i16::from_le_bytes([pair[0], pair[1]])) / 32_768.0)
            .collect(),
        Codec::PcmF32Le => frame
            .payload
            .chunks_exact(4)
            .map(|quad| f32::from_le_bytes([quad[0], quad[1], quad[2], quad[3]]))
            .collect(),
    }
}

/// 把 f32 采样编码成 `codec` 的 payload。
pub fn encode_samples(samples: &[f32], codec: Codec) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * codec.bytes_per_sample());
    match codec {
        Codec::PcmS16Le => {
            for sample in samples {
                let clamped = sample.clamp(-1.0, 1.0);
                let value = (clamped * 32_767.0).round() as i16;
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        Codec::PcmF32Le => {
            for sample in samples {
                out.extend_from_slice(&sample.to_le_bytes());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 规范里那帧 20 ms 静音：说话者 7、序号 0、令牌 42、48 kHz、位置 (1.5, 64.0, -2.5)。
    fn reference_bytes() -> Vec<u8> {
        let mut bytes = vec![
            0x4E, 0x43, 0x56, 0x31, // magic NCV1
            0x01, // version
            0x01, // kind: audio
            0x07, 0x00, // speaker 7
            0x00, 0x00, 0x00, 0x00, // sequence 0
            0x80, 0xBB, 0x00, 0x00, // sample rate 48000
            0x01, // codec: pcm s16le
            0x01, // channels
            0xE0, 0x01, // frame count 480
            0x2A, 0x00, 0x00, 0x00, // token 42
            0x00, 0x00, 0xC0, 0x3F, // x = 1.5
            0x00, 0x00, 0x80, 0x42, // y = 64.0
            0x00, 0x00, 0x20, 0xC0, // z = -2.5
        ];
        bytes.resize(HEADER_LEN + 480 * 2, 0);
        bytes
    }

    #[test]
    fn the_reference_frame_round_trips_to_the_documented_bytes() {
        let payload = vec![0u8; 480 * 2];
        let frame = Frame {
            kind: Kind::Audio,
            speaker: 7,
            sequence: 0,
            sample_rate: 48_000,
            codec: Codec::PcmS16Le,
            frame_count: 480,
            token: 42,
            position: [1.5, 64.0, -2.5],
            payload: &payload,
        };
        let mut out = Vec::new();
        encode(&frame, &mut out);
        assert_eq!(out, reference_bytes());
        assert_eq!(out.len(), 996);

        let decoded = decode(&out).expect("the reference frame decodes");
        assert_eq!(decoded, frame);
    }

    #[test]
    fn samples_and_payload_agree() {
        let input = [-1.0f32, -0.5, 0.0, 0.5, 1.0];
        let payload = encode_samples(&input, Codec::PcmS16Le);
        let frame = Frame {
            kind: Kind::Audio,
            speaker: 1,
            sequence: 3,
            sample_rate: 16_000,
            codec: Codec::PcmS16Le,
            frame_count: input.len() as u16,
            token: 0,
            position: [0.0; 3],
            payload: &payload,
        };
        let decoded = samples(&frame);
        assert_eq!(decoded.len(), input.len());
        for (got, want) in decoded.iter().zip(input) {
            assert!((got - want).abs() < 1e-3, "{got} vs {want}");
        }
    }

    fn decoded_error(bytes: &[u8]) -> DecodeError {
        decode(bytes).expect_err("must be refused")
    }

    #[test]
    fn refuses_what_the_spec_forbids() {
        let good = reference_bytes();

        let mut bad_magic = good.clone();
        bad_magic[0] = b'X';
        assert_eq!(decoded_error(&bad_magic), DecodeError::BadMagic);

        let mut future = good.clone();
        future[4] = 2;
        assert_eq!(decoded_error(&future), DecodeError::UnsupportedVersion(2));

        let mut unknown_kind = good.clone();
        unknown_kind[5] = 9;
        assert_eq!(decoded_error(&unknown_kind), DecodeError::UnknownKind(9));

        let mut unknown_codec = good.clone();
        unknown_codec[16] = 9;
        assert_eq!(decoded_error(&unknown_codec), DecodeError::UnknownCodec(9));

        let mut stereo = good.clone();
        stereo[17] = 2;
        assert_eq!(decoded_error(&stereo), DecodeError::BadChannels(2));

        assert_eq!(decoded_error(&good[..HEADER_LEN - 1]), DecodeError::TooShort);
        assert_eq!(decoded_error(&good[..good.len() - 1]),
            DecodeError::BadPayloadLength { expected: 960, actual: 959 });

        let mut too_many = good.clone();
        too_many[18] = 0xFF;
        too_many[19] = 0xFF;
        assert_eq!(decoded_error(&too_many), DecodeError::BadFrameCount(u16::MAX));

        let mut zero_rate = good.clone();
        zero_rate[12..16].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(decoded_error(&zero_rate), DecodeError::BadSampleRate(0));

        let mut infinite = good.clone();
        infinite[24..28].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert_eq!(decoded_error(&infinite), DecodeError::NotFinitePosition);

        let mut hello_with_payload = good.clone();
        hello_with_payload[5] = Kind::Hello.code();
        assert_eq!(
            decoded_error(&hello_with_payload),
            DecodeError::NonAudioPayload { kind: Kind::Hello }
        );

        let oversized = vec![0u8; MAX_PACKET + 1];
        assert_eq!(decoded_error(&oversized), DecodeError::TooLarge);
    }

    #[test]
    fn heartbeats_have_no_payload() {
        let frame = Frame {
            kind: Kind::Bye,
            speaker: 2,
            sequence: 0,
            sample_rate: 0,
            codec: Codec::PcmS16Le,
            frame_count: 0,
            token: 7,
            position: [0.0; 3],
            payload: &[],
        };
        let mut out = Vec::new();
        encode(&frame, &mut out);
        assert_eq!(out.len(), HEADER_LEN);
        assert_eq!(decode(&out).expect("bye decodes").kind, Kind::Bye);
    }
}
