//! 混音决策：远端说话者优先，其次本机麦克风回环，最后退回试音。
//!
//! 距离衰减和左右声像都交给引擎（`Audio::push_voice(at)`）；这里只决定"这一 tick 推谁、
//! 按什么坐标"。不依赖 `mod_api`，由 `devtest/main.rs` 单独编译测试。

use crate::{mic, protocol, speaker, tone};

pub use crate::speaker::Audio;

/// 所有说话者的抖动缓冲 + 播放顺序。
pub struct Mixer {
    speakers: speaker::Speakers,
    probe: tone::Probe,
}

impl Default for Mixer {
    fn default() -> Self {
        Self { speakers: speaker::Speakers::new(), probe: tone::Probe::new() }
    }
}

impl Mixer {
    pub fn new() -> Self {
        Self::default()
    }

    /// 网络线程收到一帧音频时调用；重复或迟到返回 `false`。
    pub fn ingest(&mut self, id: u16, audio: Audio) -> bool {
        self.speakers.ingest(id, audio)
    }

    /// 说话者离开（bye、断线、超时）。
    pub fn remove(&mut self, id: u16) -> bool {
        self.speakers.remove(id)
    }

    /// 网络线程收到一个 UDP 包时调用：解协议、转成 f32 采样、送进抖动缓冲。
    ///
    /// 返回 `false` 表示这个包被丢弃（格式不对、不是音频、重复或迟到）。
    pub fn packet(&mut self, bytes: &[u8]) -> bool {
        let Ok(frame) = protocol::decode(bytes) else {
            return false;
        };
        if frame.kind != protocol::Kind::Audio {
            return false;
        }
        let audio = Audio {
            sequence: frame.sequence,
            sample_rate: frame.sample_rate,
            position: [
                f64::from(frame.position[0]),
                f64::from(frame.position[1]),
                f64::from(frame.position[2]),
            ],
            samples: protocol::samples(&frame),
        };
        self.speakers.ingest(frame.speaker, audio)
    }

    /// 每个 tick 调一次，返回这一 tick 推出去的帧数。
    ///
    /// - 远端说话者有可播的帧：按各自坐标推（引擎做距离衰减）
    /// - 否则麦克风有数据：**同时**回环推（位置 `None`，听自己）和 `send` 上传
    /// - 都没有：`tone` 试音
    pub fn tick<S, F>(&mut self, mic: Option<&mut S>, listener: [f64; 3], mut push: F,
                      send: &mut dyn FnMut(&[f32], u32)) -> usize
    where
        S: mic::Source + ?Sized,
        F: FnMut(&[f32], u32, Option<[f64; 3]>) -> bool,
    {
        let mut pushed = 0usize;
        // 太久没出声的说话者先清掉（退出、走远、掉线）
        self.speakers.advance();
        for (_id, audio) in self.speakers.drain() {
            if push(&audio.samples, audio.sample_rate, Some(audio.position)) {
                pushed += 1;
            }
        }
        if pushed > 0 {
            return pushed;
        }
        if let Some(source) = mic {
            let mut frames = [0.0f32; mic::READ_CHUNK];
            let mut rate = 0u32;
            let read = mic::read_into(source, &mut frames, &mut rate);
            if read > 0 && rate > 0 {
                push(&frames[..read], rate, None);
                send(&frames[..read], rate);
                return read;
            }
        }
        self.probe.tick(listener, push);
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(sequence: u32, x: f64) -> Audio {
        Audio { sequence, sample_rate: 24_000, position: [x, 64.0, 0.0], samples: vec![0.25; 8] }
    }

    struct FakeMic {
        frames: usize,
    }

    impl mic::Source for FakeMic {
        fn read(&mut self, out: &mut [f32], rate: &mut u32) -> usize {
            let taken = self.frames.min(out.len());
            out[..taken].fill(0.5);
            *rate = 16_000;
            taken
        }
    }

    #[test]
    fn remote_speakers_win_over_the_local_microphone() {
        let mut mixer = Mixer::new();
        assert!(mixer.ingest(3, audio(0, 5.0)));
        let mut mic = FakeMic { frames: 8 };
        let mut pushed = Vec::new();
        let count = mixer.tick(Some(&mut mic), [0.0; 3], |samples, rate, at| {
            pushed.push((rate, at, samples.len()));
            true
        }, &mut |_, _| {});
        assert_eq!(count, 1);
        assert_eq!(pushed, vec![(24_000, Some([5.0, 64.0, 0.0]), 8)]);
    }

    #[test]
    fn the_microphone_loopback_runs_when_no_one_is_speaking() {
        let mut mixer = Mixer::new();
        let mut mic = FakeMic { frames: 4 };
        let mut pushed = Vec::new();
        let count = mixer.tick(Some(&mut mic), [1.0; 3], |_, rate, at| {
            pushed.push((rate, at));
            true
        }, &mut |_, _| {});
        assert_eq!(count, 4);
        assert_eq!(pushed, vec![(16_000, None)]);
    }

    #[test]
    fn microphone_frames_are_played_and_uploaded() {
        let mut mixer = Mixer::new();
        let mut mic = FakeMic { frames: 8 };
        let mut played = 0;
        let mut uploaded = Vec::new();
        mixer.tick(Some(&mut mic), [0.0; 3], |_, _, at| {
            assert_eq!(at, None, "loopback plays at the listener");
            played += 1;
            true
        }, &mut |samples, rate| uploaded.push((samples.len(), rate)));
        assert_eq!(played, 1);
        assert_eq!(uploaded, vec![(8, 16_000)]);
    }

    #[test]
    fn remote_audio_is_never_uploaded() {
        let mut mixer = Mixer::new();
        assert!(mixer.ingest(5, audio(0, 2.0)));
        let mut uploaded = 0;
        mixer.tick::<FakeMic, _>(None, [0.0; 3], |_, _, _| true, &mut |_, _| uploaded += 1);
        assert_eq!(uploaded, 0, "other players' audio must not be relayed back");
    }

    #[test]
    fn the_tone_is_the_last_resort() {
        let mut mixer = Mixer::new();
        let mut mic = FakeMic { frames: 0 };
        let mut pushed = 0;
        // 试音每 200 tick 才会响一次，这里多走几步确保它被调到。
        for _ in 0..tone::EVERY_TICKS {
            mixer.tick(Some(&mut mic), [0.0, 64.0, 0.0], |_, _, at| {
                assert!(at.is_some(), "the probe tone is positional");
                pushed += 1;
                true
            }, &mut |_, _| {});
        }
        assert_eq!(pushed, 1);
    }

    #[test]
    fn a_speaker_that_leaves_stops_playing() {
        let mut mixer = Mixer::new();
        assert!(mixer.ingest(9, audio(0, 1.0)));
        assert!(mixer.remove(9));
        let mut remote = 0;
        // 没有远端帧时允许退回麦克风/试音，但被移除的说话者不能再出现。
        for _ in 0..3 {
            mixer.tick::<FakeMic, _>(None, [0.0; 3], |_, _, at| {
                if at == Some([1.0, 64.0, 0.0]) {
                    remote += 1;
                }
                true
            }, &mut |_, _| {});
        }
        assert_eq!(remote, 0, "the removed speaker must not play");
    }

    #[test]
    fn a_speaker_that_goes_quiet_is_dropped() {
        let mut mixer = Mixer::new();
        assert!(mixer.ingest(11, audio(0, 3.0)));
        let mut played = 0;
        for _ in 0..(speaker::IDLE_TICKS + 5) {
            mixer.tick::<FakeMic, _>(None, [0.0; 3], |_, _, at| {
                if at == Some([3.0, 64.0, 0.0]) {
                    played += 1;
                }
                true
            }, &mut |_, _| {});
        }
        assert_eq!(played, 1, "only the frame that arrived is played");
    }

    #[test]
    fn a_udp_packet_reaches_the_mixer() {
        let samples = [0.5f32; 4];
        let payload = protocol::encode_samples(&samples, protocol::Codec::PcmS16Le);
        let frame = protocol::Frame {
            kind: protocol::Kind::Audio,
            speaker: 4,
            sequence: 0,
            sample_rate: 16_000,
            codec: protocol::Codec::PcmS16Le,
            frame_count: samples.len() as u16,
            token: 42,
            position: [8.0, 70.0, -3.0],
            payload: &payload,
        };
        let mut bytes = Vec::new();
        protocol::encode(&frame, &mut bytes);

        let mut mixer = Mixer::new();
        assert!(mixer.packet(&bytes));
        let mut heard = Vec::new();
        mixer.tick::<FakeMic, _>(None, [0.0; 3], |samples, rate, at| {
            heard.push((samples.len(), rate, at));
            true
        }, &mut |_, _| {});
        assert_eq!(heard, vec![(4, 16_000, Some([8.0, 70.0, -3.0]))]);
    }

    #[test]
    fn broken_or_non_audio_packets_are_dropped() {
        let mut mixer = Mixer::new();
        assert!(!mixer.packet(b"not a voice packet"));
        assert!(!mixer.packet(&[]));

        let bye = protocol::Frame {
            kind: protocol::Kind::Bye,
            speaker: 1,
            sequence: 0,
            sample_rate: 0,
            codec: protocol::Codec::PcmS16Le,
            frame_count: 0,
            token: 42,
            position: [0.0; 3],
            payload: &[],
        };
        let mut bytes = Vec::new();
        protocol::encode(&bye, &mut bytes);
        assert!(!mixer.packet(&bytes), "bye is a control packet, not audio");
    }
}
