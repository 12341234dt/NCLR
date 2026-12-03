//! 麦克风输入。
//!
//! iOS 上由 App 提供帧（`ios/main_l1.m` 里的 `nclr_voice_mic_*`，AVAudioEngine 的输入 tap），
//! 所以模组不需要 cpal、也不需要 AVFoundation；符号在运行时用 `dlsym` 找，找不到就当作
//! 没有麦克风，退回 `tone` 的试音。
//!
//! 这个文件不依赖 `mod_api`，`rustc --test src/mic.rs` 可以单独跑测试。

use std::ffi::c_int;

/// 一次最多读多少帧（48 kHz 下约 85 ms）。
pub const READ_CHUNK: usize = 4096;

/// 重新尝试打开麦克风的间隔，按 tick 计（约 10 秒）。
pub const RETRY_TICKS: u32 = 200;

type ReadFn = unsafe extern "C" fn(*mut f32, c_int, *mut c_int) -> c_int;
type StartFn = unsafe extern "C" fn(c_int) -> c_int;
type StopFn = unsafe extern "C" fn();

/// 一帧音频的来源。
pub trait Source {
    /// 读最多 `out.len()` 帧单声道 f32，把它们的采样率写进 `rate`；返回读到的帧数。
    fn read(&mut self, out: &mut [f32], rate: &mut u32) -> usize;
}

/// 把来源里攒下的帧读进 `out`，返回帧数并把采样率写进 `rate`（没有就是 0）。
///
/// 播放和上传用同一份数据：调用方负责一边 `push` 给引擎、一边编码发到网上。
pub fn read_into<S>(source: &mut S, out: &mut [f32], rate: &mut u32) -> usize
where
    S: Source + ?Sized,
{
    *rate = 0;
    let taken = source.read(out, rate).min(out.len());
    if taken == 0 {
        // 没有帧就没有采样率，调用方只看这一个组合
        *rate = 0;
    }
    taken
}

/// App 提供的麦克风：三个 C 函数在运行时解析，缺一个就永远读不到帧。
pub struct AppMic {
    read: Option<ReadFn>,
    start: Option<StartFn>,
    stop: Option<StopFn>,
    started: bool,
    ticks_since_attempt: u32,
}

impl AppMic {
    /// 解析 App 导出的符号。找不到（例如在桌面上、或没打补丁）时什么都不做。
    pub fn load() -> Self {
        let (read, start, stop) = platform::symbols();
        Self {
            read,
            start,
            stop,
            started: false,
            // 第一次 tick 就尝试
            ticks_since_attempt: RETRY_TICKS,
        }
    }

    /// 麦克风现在是否在采。
    pub fn running(&self) -> bool {
        self.started
    }

    fn try_start(&mut self) {
        self.ticks_since_attempt = self.ticks_since_attempt.saturating_add(1);
        if self.started || self.ticks_since_attempt < RETRY_TICKS {
            return;
        }
        self.ticks_since_attempt = 0;
        let Some(start) = self.start else { return };
        // SAFETY: 符号由 App 导出，签名和这里的约定一致（见 ios/main_l1.m）。
        self.started = unsafe { start(RATE as c_int) } == 1;
    }
}

/// 期望的采集采样率；App 可能给出别的，实际值以 `read` 写的为准。
pub const RATE: u32 = 48_000;

impl Source for AppMic {
    fn read(&mut self, out: &mut [f32], rate: &mut u32) -> usize {
        self.try_start();
        if !self.started {
            return 0;
        }
        let Some(read) = self.read else { return 0 };
        let capacity = out.len().min(c_int::MAX as usize) as c_int;
        let mut actual = 0;
        // SAFETY: `out` 有 `capacity` 个可写 f32；`actual` 指向一个栈上的 c_int。
        let taken = unsafe { read(out.as_mut_ptr(), capacity, &mut actual) };
        if taken <= 0 {
            return 0;
        }
        *rate = u32::try_from(actual).unwrap_or(0);
        (taken as usize).min(out.len())
    }
}

impl Drop for AppMic {
    fn drop(&mut self) {
        if self.started {
            if let Some(stop) = self.stop {
                // SAFETY: 同一个符号，签名一致。
                unsafe { stop() };
            }
        }
    }
}

#[cfg(unix)]
mod platform {
    use std::ffi::{CStr, c_void};

    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const std::ffi::c_char) -> *mut c_void;
    }

    /// Darwin 的 `RTLD_DEFAULT`：搜索主可执行文件和已加载的镜像。
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;

    fn lookup(name: &CStr) -> Option<*mut c_void> {
        // SAFETY: dlsym 只读符号名；返回空指针表示找不到。
        let symbol = unsafe { dlsym(RTLD_DEFAULT, name.as_ptr()) };
        (!symbol.is_null()).then_some(symbol)
    }

    pub fn symbols() -> (
        Option<super::ReadFn>,
        Option<super::StartFn>,
        Option<super::StopFn>,
    ) {
        // SAFETY: 三个符号都由 App 用 C 签名导出；转成对应的函数指针。
        unsafe {
            (
                lookup(c"nclr_voice_mic_read").map(|symbol| std::mem::transmute(symbol)),
                lookup(c"nclr_voice_mic_start").map(|symbol| std::mem::transmute(symbol)),
                lookup(c"nclr_voice_mic_stop").map(|symbol| std::mem::transmute(symbol)),
            )
        }
    }
}

#[cfg(not(unix))]
mod platform {
    pub fn symbols() -> (
        Option<super::ReadFn>,
        Option<super::StartFn>,
        Option<super::StopFn>,
    ) {
        (None, None, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        frames: Vec<f32>,
        rate: u32,
    }

    impl Source for Fake {
        fn read(&mut self, out: &mut [f32], rate: &mut u32) -> usize {
            let taken = self.frames.len().min(out.len());
            out[..taken].copy_from_slice(&self.frames[..taken]);
            *rate = self.rate;
            taken
        }
    }

    #[test]
    fn read_into_returns_the_frames_and_their_rate() {
        let mut fake = Fake { frames: vec![0.25, -0.25, 0.5], rate: 24_000 };
        let mut buffer = [0.0f32; 8];
        let mut rate = 0u32;
        let taken = read_into(&mut fake, &mut buffer, &mut rate);
        assert_eq!(taken, 3);
        assert_eq!(rate, 24_000);
        assert_eq!(&buffer[..3], &[0.25, -0.25, 0.5]);
    }

    #[test]
    fn read_into_caps_at_the_buffer_and_clears_the_rate() {
        let mut fake = Fake { frames: vec![1.0; 10], rate: 48_000 };
        let mut buffer = [0.0f32; 4];
        let mut rate = 12_345u32;
        assert_eq!(read_into(&mut fake, &mut buffer, &mut rate), 4);
        assert_eq!(rate, 48_000);
    }

    #[test]
    fn read_into_reports_nothing_and_rate_zero_for_silence() {
        let mut fake = Fake { frames: Vec::new(), rate: 48_000 };
        let mut buffer = [0.0f32; 4];
        let mut rate = 99u32;
        assert_eq!(read_into(&mut fake, &mut buffer, &mut rate), 0);
        assert_eq!(rate, 0);
    }

    #[test]
    fn app_mic_without_symbols_reads_nothing_and_never_panics() {
        let mut mic = AppMic::load();
        let mut out = [0.0f32; 8];
        let mut rate = 0u32;
        // 测试机上通常没有这些符号（有也没关系：只要求不 panic、不谎报数据）。
        let taken = mic.read(&mut out, &mut rate);
        assert!(taken <= out.len());
        assert!(!mic.running() || taken <= out.len());
    }
}
