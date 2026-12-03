//! 麦克风采集：App 拥有 `AVAudioEngine`，这里只是它的 C 入口的安全包装。
//!
//! 放在这个 crate 而不是 `horizon-client`，因为引擎 gameplay crate 有
//! `#![forbid(unsafe_code)]`，`extern "C"` 只能写在这里。

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn nclr_voice_mic_start(sample_rate: i32) -> i32;
    fn nclr_voice_mic_read(out: *mut f32, max_frames: i32, rate: *mut i32) -> i32;
    fn nclr_voice_mic_stop();
    fn nclr_voice_audio_session(active: i32);
}

/// 切到录音音频会话（`playAndRecord` + `voiceChat`）；非 iOS 什么都不做。
pub fn audio_session(active: bool) {
    #[cfg(target_os = "ios")]
    unsafe {
        nclr_voice_audio_session(i32::from(active));
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = active;
    }
}

/// 开始采集；没有设备或 App 拒绝时返回 false。
pub fn start(sample_rate: i32) -> bool {
    #[cfg(target_os = "ios")]
    {
        unsafe { nclr_voice_mic_start(sample_rate) != 0 }
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = sample_rate;
        false
    }
}

/// 读出实际写入的采样数；没有数据时返回 `None`。
pub fn read(out: &mut [f32]) -> Option<usize> {
    #[cfg(target_os = "ios")]
    {
        let mut rate = 0i32;
        let frames = unsafe { nclr_voice_mic_read(out.as_mut_ptr(), out.len() as i32, &mut rate) };
        usize::try_from(frames).ok().filter(|frames| *frames > 0)
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = out;
        None
    }
}

/// 停止采集。
pub fn stop() {
    #[cfg(target_os = "ios")]
    unsafe {
        nclr_voice_mic_stop();
    }
}
