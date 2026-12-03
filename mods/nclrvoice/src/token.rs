//! 由玩家 UUID 推出语音令牌，和服务端 Java 的 `nclr.voice.Token` 完全一致。
//!
//! 两边各自算同一个值，所以不需要握手包把令牌发给客户端：
//! ```text
//! token = (FNV1a32(UUID 的 16 个字节，高位在前) & 0x7FFFFFFF) or 1
//! ```
//! 规范见 `voice/docs/protocol.md`。不依赖 `mod_api`，可单独测试。

const OFFSET_BASIS: u32 = 0x811C_9DC5;
const PRIME: u32 = 0x0100_0193;

/// UUID（大端表示，即高位在前）对应的令牌；永远不为 0。
pub fn token(uuid: u128) -> u32 {
    let mut hash = OFFSET_BASIS;
    for octet in uuid.to_be_bytes() {
        hash ^= u32::from(octet);
        hash = hash.wrapping_mul(PRIME);
    }
    finish(hash)
}

/// 玩家名（UTF-8 字节）对应的令牌；v1 客户端用这个，只需要知道自己叫什么。
pub fn of_name(name: &str) -> u32 {
    let mut hash = OFFSET_BASIS;
    for octet in name.as_bytes() {
        hash ^= u32::from(*octet);
        hash = hash.wrapping_mul(PRIME);
    }
    finish(hash)
}

fn finish(hash: u32) -> u32 {
    let token = hash & 0x7FFF_FFFF;
    if token == 0 {
        1
    } else {
        token
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 这三个值和 Java 实现（`RelayMain --token`）以及 Python 独立实现算出来的一样。
    #[test]
    fn matches_the_java_and_python_implementations() {
        assert_eq!(token(0x0000_0000_0000_0000_0000_0000_0000_0001), 1_751_717_746);
        assert_eq!(token(0x123e_4567_e89b_12d3_a456_4266_1417_4000), 1_166_414_080);
        assert_eq!(token(u128::MAX), 906_459_637);
    }

    #[test]
    fn never_returns_zero() {
        for uuid in [0u128, 1, u128::MAX, 0x8000_0000_0000_0000_0000_0000_0000_0000] {
            assert_ne!(token(uuid), 0, "{uuid:#x}");
        }
        assert_ne!(of_name(""), 0);
    }

    /// 玩家名令牌：和 Java `Token.ofName` / Python 的同一算法对上。
    #[test]
    fn names_match_the_java_and_python_implementations() {
        assert_eq!(of_name("Steve"), 1_046_932_484);
        assert_eq!(of_name("Alex"), 1_708_213_605);
        assert_eq!(of_name("ZRXMAXLNX"), 184_725_327);
        assert_eq!(of_name("玩家一"), 773_959_470);
    }

    #[test]
    fn the_same_player_always_gets_the_same_token() {
        let uuid = 0x123e_4567_e89b_12d3_a456_4266_1417_4000;
        assert_eq!(token(uuid), token(uuid));
    }
}
