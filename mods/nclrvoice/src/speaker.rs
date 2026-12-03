//! 每个说话者一个抖动缓冲：按 `sequence` 排好序再交给引擎播放，并带着说话者的世界坐标。
//!
//! 距离衰减由引擎的 `Audio::push_voice(at)` 做；这里只负责"谁、在哪、按什么顺序"。
//! 不依赖 `mod_api`，`rustc --test src/speaker.rs` 可以单独跑。

use std::collections::BTreeMap;

/// 一帧解码后的音频。
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub sequence: u32,
    pub sample_rate: u32,
    pub position: [f64; 3],
    pub samples: Vec<f32>,
}

/// 每个说话者最多攒多少帧（20 ms 一帧 ≈ 80 ms 抖动余量）。
pub const MAX_QUEUE: usize = 4;
/// 多久没收到包就把说话者移除（按 tick 计，20 tps 下 40 tick = 2 秒）。
pub const IDLE_TICKS: u32 = 40;

struct Track {
    /// 下一个该播的序号；比它小的都是迟到或重复。
    expected: u32,
    queued: BTreeMap<u32, Audio>,
    /// 距离上一次收到包过了多少 tick。
    idle: u32,
}

impl Track {
    fn new(first: u32) -> Self {
        Self { expected: first, queued: BTreeMap::new(), idle: 0 }
    }

    /// 队列太深时丢掉最旧的，把 `expected` 推到还留着的第一个序号。
    fn trim(&mut self) {
        while self.queued.len() > MAX_QUEUE {
            let Some(oldest) = self.queued.keys().next().copied() else { break };
            self.queued.remove(&oldest);
            self.expected = oldest.saturating_add(1);
        }
    }
}

/// 所有说话者的抖动缓冲。
#[derive(Default)]
pub struct Speakers {
    tracks: BTreeMap<u16, Track>,
}

impl Speakers {
    pub fn new() -> Self {
        Self::default()
    }

    /// 收一帧。重复、迟到或队列溢出被挤掉的返回 `false`。
    pub fn ingest(&mut self, speaker: u16, audio: Audio) -> bool {
        let sequence = audio.sequence;
        let track = self.tracks.entry(speaker).or_insert_with(|| Track::new(sequence));
        track.idle = 0;
        if sequence < track.expected || track.queued.contains_key(&sequence) {
            return false;
        }
        track.queued.insert(sequence, audio);
        track.trim();
        true
    }

    /// 取出每个说话者当前连续可播的帧，按说话者 id 排序。
    pub fn drain(&mut self) -> Vec<(u16, Audio)> {
        let mut out = Vec::new();
        for (&speaker, track) in self.tracks.iter_mut() {
            while let Some(audio) = track.queued.remove(&track.expected) {
                track.expected = track.expected.wrapping_add(1);
                out.push((speaker, audio));
            }
        }
        out
    }

    /// 说话者离开（`bye`、断线、超时）时把它的缓冲整段丢掉。
    pub fn remove(&mut self, speaker: u16) -> bool {
        self.tracks.remove(&speaker).is_some()
    }

    /// 每 tick 调一次：`IDLE_TICKS` 内没再收到包的说话者被移除（它已经不在附近或退出了）。
    pub fn advance(&mut self) {
        self.tracks.retain(|_, track| {
            track.idle = track.idle.saturating_add(1);
            track.idle <= IDLE_TICKS
        });
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(sequence: u32, x: f64) -> Audio {
        Audio { sequence, sample_rate: 48_000, position: [x, 64.0, 0.0], samples: vec![0.1; 960] }
    }

    #[test]
    fn in_order_frames_drain_in_order() {
        let mut speakers = Speakers::new();
        assert!(speakers.ingest(7, audio(0, 1.0)));
        assert!(speakers.ingest(7, audio(1, 2.0)));
        let drained = speakers.drain();
        assert_eq!(drained.len(), 2);
        assert_eq!(drained[0].1.sequence, 0);
        assert_eq!(drained[0].1.position[0], 1.0);
        assert_eq!(drained[1].1.sequence, 1);
    }

    #[test]
    fn a_new_speaker_starts_at_its_first_frame_and_then_waits_for_gaps() {
        let mut speakers = Speakers::new();
        // 中途加入：不等待"第一帧之前"的包，收到就播。
        assert!(speakers.ingest(7, audio(2, 2.0)));
        let first = speakers.drain();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].1.sequence, 2);
        // expected 已经是 3：再乱序到达就按序等。
        assert!(speakers.ingest(7, audio(4, 4.0)));
        assert!(speakers.drain().is_empty(), "sequence 3 is still missing");
        assert!(speakers.ingest(7, audio(3, 3.0)));
        let drained = speakers.drain();
        assert_eq!(drained.iter().map(|(_, a)| a.sequence).collect::<Vec<_>>(), vec![3, 4]);
    }

    #[test]
    fn duplicates_and_late_frames_are_dropped() {
        let mut speakers = Speakers::new();
        assert!(speakers.ingest(7, audio(0, 1.0)));
        assert!(!speakers.ingest(7, audio(0, 1.0)), "duplicate");
        let _ = speakers.drain();
        assert!(!speakers.ingest(7, audio(0, 1.0)), "late");
        assert!(speakers.ingest(7, audio(1, 2.0)));
    }

    #[test]
    fn a_deep_queue_drops_the_oldest() {
        let mut speakers = Speakers::new();
        for sequence in 0..(MAX_QUEUE as u32 + 2) {
            assert!(speakers.ingest(7, audio(sequence, sequence as f64)));
        }
        let drained = speakers.drain();
        assert_eq!(drained.len(), MAX_QUEUE);
        assert_eq!(drained[0].1.sequence, 2, "the two oldest were trimmed");
    }

    #[test]
    fn speakers_are_kept_apart_and_can_leave() {
        let mut speakers = Speakers::new();
        assert!(speakers.ingest(1, audio(0, 1.0)));
        assert!(speakers.ingest(2, audio(0, 2.0)));
        assert_eq!(speakers.len(), 2);
        let drained = speakers.drain();
        assert_eq!(drained.len(), 2);
        assert_eq!(drained[0].0, 1);
        assert_eq!(drained[1].0, 2);
        assert!(speakers.remove(2));
        assert!(!speakers.remove(2));
        assert_eq!(speakers.len(), 1);
        assert!(!speakers.is_empty());
        assert!(speakers.remove(1));
        assert!(speakers.is_empty());
    }

    #[test]
    fn a_silent_speaker_is_dropped_after_the_idle_window() {
        let mut speakers = Speakers::new();
        assert!(speakers.ingest(7, audio(0, 1.0)));
        for _ in 0..IDLE_TICKS {
            speakers.advance();
        }
        assert_eq!(speakers.len(), 1, "still inside the window");
        speakers.advance();
        assert_eq!(speakers.len(), 0, "silent for longer than the window");
    }

    #[test]
    fn a_talking_speaker_stays() {
        let mut speakers = Speakers::new();
        for sequence in 0..(IDLE_TICKS + 5) {
            speakers.advance();
            assert!(speakers.ingest(7, audio(sequence, 1.0)));
        }
        assert_eq!(speakers.len(), 1);
        assert!(!speakers.drain().is_empty());
    }
}
