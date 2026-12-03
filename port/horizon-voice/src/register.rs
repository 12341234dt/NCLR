//! Fabric 的通道注册：客户端必须声明能收哪些自定义包，服务端才会发。
//!
//! 1.20.5 之后 `minecraft:register` 换成了 `fabric-networking-api-v1:register`，
//! 负载是 ASCII 通道名用 `0x00` 连接（`RegistrationPayload.write`）。
//! SVC 的 `ServerPlayNetworking.send` 只发给声明过的连接——没声明就收不到 `secret`。

/// 注册用的通道名。
pub const REGISTER_CHANNEL: &str = "fabric-networking-api-v1:register";

/// 我们要收的 `voicechat:*` 通道（服务端下发的那几个）。
pub const VOICE_CHANNELS: &[&str] = &[
    "voicechat:secret",
    "voicechat:joined_group",
    "voicechat:add_group",
    "voicechat:remove_group",
    "voicechat:player_states",
    "voicechat:remove_player_state",
    "voicechat:add_category",
    "voicechat:remove_category",
    "voicechat:update_state",
];

/// `0x00` 连接的 ASCII 通道名。
pub fn registration_payload() -> Vec<u8> {
    VOICE_CHANNELS.join("\u{0}").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_payload_is_nul_separated_ascii() {
        let payload = registration_payload();
        let text = String::from_utf8(payload.clone()).expect("ascii");
        let channels: Vec<&str> = text.split('\u{0}').collect();
        assert_eq!(channels, VOICE_CHANNELS);
        assert!(channels.iter().all(|channel| channel.starts_with("voicechat:")));
        assert!(!payload.contains(&b'\n'));
    }

    #[test]
    fn the_register_channel_matches_fabric() {
        assert_eq!(REGISTER_CHANNEL, "fabric-networking-api-v1:register");
    }
}
