//! 与引擎无关的试音逻辑：生成正弦、按 tick 节流。
//!
//! 只做"什么时候推、推什么"；播放和距离衰减由引擎的 `Audio::push_voice` 负责。
//! 状态放在 [`Probe`] 里而不是全局静态，测试才能并行、可重复。
//! 不依赖 `mod_api`，由 `devtest/main.rs` 单独编译测试。

/// 引擎 `Audio::push_voice` 的采样率：单声道 f32，-1..1。
pub const RATE: u32 = 48_000;
/// 每 ~200 tick（约 10 秒）放一次，便于反复试听。
pub const EVERY_TICKS: u32 = 200;
/// 试音放在听者右前方多少格：既能听见，又明显比贴脸小、偏向一侧。
pub const OFFSET: f64 = 24.0;

/// 一个试音器：记录走到第几 tick。
#[derive(Default)]
pub struct Probe {
    ticks: u32,
}

impl Probe {
    pub fn new() -> Self {
        Self::default()
    }

    /// 每 tick 调一次；到了周期就生成一段正弦交给 `push`，返回是否推了。
    ///
    /// 位置放在听者右前方 24 格——距离衰减和左右声像都由引擎那侧完成。
    pub fn tick<F>(&mut self, listener: [f64; 3], mut push: F) -> bool
    where
        F: FnMut(&[f32], u32, Option<[f64; 3]>) -> bool,
    {
        let ticks = self.ticks;
        self.ticks = self.ticks.wrapping_add(1);
        if ticks % EVERY_TICKS != 0 {
            return false;
        }
        let samples = tone(RATE, 1.0, 440.0);
        let at = [listener[0] + OFFSET, listener[1], listener[2] - OFFSET];
        push(&samples, RATE, Some(at))
    }
}

/// 单声道正弦，振幅 0.25（给之后的语音留 headroom）。
pub fn tone(rate: u32, seconds: f32, frequency: f32) -> Vec<f32> {
    let count = (rate as f32 * seconds).max(0.0) as usize;
    (0..count)
        .map(|index| {
            let t = index as f32 / rate as f32;
            (core::f32::consts::TAU * frequency * t).sin() * 0.25
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_has_the_requested_length_and_stays_quiet() {
        let samples = tone(48_000, 0.5, 440.0);
        assert_eq!(samples.len(), 24_000);
        assert!(samples.iter().all(|s| s.abs() <= 0.25));
        assert!(samples.iter().any(|s| s.abs() > 0.2), "the tone must actually sound");
    }

    #[test]
    fn tone_of_zero_length_is_empty() {
        assert!(tone(48_000, 0.0, 440.0).is_empty());
        assert!(tone(48_000, -1.0, 440.0).is_empty());
    }

    #[test]
    fn probe_fires_once_per_period_at_the_listener_offset() {
        let mut probe = Probe::new();
        let mut pushes = 0usize;
        for _ in 0..EVERY_TICKS * 2 {
            probe.tick([0.0, 64.0, 0.0], |samples, rate, at| {
                pushes += 1;
                assert_eq!(rate, RATE);
                assert_eq!(samples.len(), RATE as usize);
                assert_eq!(at, Some([OFFSET, 64.0, -OFFSET]));
                true
            });
        }
        assert_eq!(pushes, 2);
    }
}
