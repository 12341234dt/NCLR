//! NCLR Voice —— 客户端语音包（「语音测试」分支）。
//!
//! 阶段：
//!   C0 骨架：能被按 `[native]` 钉住的构建加载、钩子能被调用。
//!   C1a：把一段 PCM 经引擎的 `Audio::push_voice` 推出去，验证距离衰减与声像。
//!   C1b：麦克风回环——App 采到的帧直接推回去，听自己。
//!   C2a：协议 v1、每说话者抖动缓冲、UDP 包入口。
//!   C2b（当前）：客户端 UDP 链路——`hello`、发送线程（麦克风帧编码上传）、接收线程
//!       把包喂给混音器；服务端那半已完成并在真服验过。
//!
//! 引擎相关的东西全在 `src/mixins/voice_tick.rs`（mixin helper，编进游戏 crate）
//! 和清单的 bridge/mixin 里；这个 crate 只放和引擎无关的逻辑，可用
//! `rustc --test devtest/main.rs` 单独测试。

mod config;
mod mic;
mod mix;
mod protocol;
mod speaker;
mod tone;
mod token;
mod udp;

use mod_api::{self, Hooks, PlayerLoggedInEvent, ServerHost, Text};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

pub use mix::Audio;

static MIXER: OnceLock<Mutex<mix::Mixer>> = OnceLock::new();
static MIC: OnceLock<Mutex<mic::AppMic>> = OnceLock::new();
static VOICE: OnceLock<Mutex<Option<Voice>>> = OnceLock::new();
static VOICE_TRIED: AtomicBool = AtomicBool::new(false);

/// 一条已建立的语音链路：发送侧 + 接收线程。
struct Voice {
    link: udp::Link,
    _receiver: udp::Receiver,
}

impl Drop for Voice {
    fn drop(&mut self) {
        // 正常退出时告诉服务端立刻把自己从混音里去掉（被系统杀掉时靠 2 秒超时兜底）
        let _ = self.link.bye();
    }
}

fn mixer() -> &'static Mutex<mix::Mixer> {
    MIXER.get_or_init(|| Mutex::new(mix::Mixer::new()))
}

fn microphone() -> &'static Mutex<mic::AppMic> {
    MIC.get_or_init(|| Mutex::new(mic::AppMic::load()))
}

fn voice() -> &'static Mutex<Option<Voice>> {
    VOICE.get_or_init(|| Mutex::new(None))
}

/// 第一次 tick 时按 `config/nclrvoice.txt` 连服务器。连不上就只做本机回环。
///
/// 只尝试一次：地址改了要重启游戏（和「配置在启动时读」的取舍一致）。
fn ensure_voice() {
    if VOICE_TRIED.swap(true, Ordering::Relaxed) {
        return;
    }
    let config = config::Config::load_game_dir();
    let Some(endpoint) = config.endpoint() else {
        return;
    };
    let token = token::of_name(&config.name);
    let Ok(mut link) = udp::Link::bind(endpoint, token) else {
        return;
    };
    if link.hello().is_err() {
        return;
    }
    let Ok(socket) = link.try_clone_socket() else {
        return;
    };
    let Ok(receiver) = udp::Receiver::spawn(socket, |bytes| {
        let _ = packet(bytes);
    }) else {
        return;
    };
    if let Ok(mut guard) = voice().lock() {
        *guard = Some(Voice { link, _receiver: receiver });
    }
}

/// 网络接收线程收到一个 UDP 包时调用；`false` 表示这个包被丢弃。
pub fn packet(bytes: &[u8]) -> bool {
    match mixer().lock() {
        Ok(mut mixer) => mixer.packet(bytes),
        Err(_) => false,
    }
}

/// 说话者离开（bye、断线、超时）。
pub fn leave(id: u16) -> bool {
    match mixer().lock() {
        Ok(mut mixer) => mixer.remove(id),
        Err(_) => false,
    }
}

/// 每 tick 由 mixin helper 调用一次。
///
/// 远端说话者优先（按各自坐标，引擎做距离衰减）；没人说话时麦克风帧**同时**回环播放并
/// 上传（如果有链路）；再没有就试音。
pub fn tick<F>(listener: [f64; 3], mut push: F)
where
    F: FnMut(&[f32], u32, Option<[f64; 3]>) -> bool,
{
    ensure_voice();
    let Ok(mut mixer) = mixer().lock() else { return };
    let mut mic = microphone().lock().ok();
    let source = mic.as_mut().map(|guard| &mut **guard as &mut dyn mic::Source);
    let mut send = |samples: &[f32], rate: u32| {
        if let Ok(mut guard) = voice().lock() {
            if let Some(voice) = guard.as_mut() {
                let _ = voice.link.send_audio(samples, rate);
            }
        }
    };
    mixer.tick(source, listener, &mut push, &mut send);
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// 进入世界时打一行招呼：确认模组被加载、钩子确实在跑。
    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        if let Some(player) = host.player(event.player) {
            let line = format!("NCLR Voice {} loaded", env!("CARGO_PKG_VERSION"));
            let _ = player.tell(host, Text::literal(line));
        }
    }
}
