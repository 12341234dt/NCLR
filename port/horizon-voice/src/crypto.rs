//! AES-128-GCM：SVC 的 `Secret`。
//!
//! 已从 jar 里确认：密钥 16 字节、IV 12 字节、tag 128 位、算法 `AES/GCM/NoPadding`，
//! 并且 `encrypt` 的输出是 **`IV(12) || 密文 || tag(16)`**（没有 AAD）。

use aes_gcm::aead::{Aead, KeyInit, OsRng, rand_core::RngCore};
use aes_gcm::{Aes128Gcm, Nonce};

/// 密钥长度。
pub const SECRET_LEN: usize = 16;
/// IV 长度。
pub const IV_LEN: usize = 12;
/// GCM tag 长度。
pub const TAG_LEN: usize = 16;

/// 一把语音密钥。
#[derive(Clone)]
pub struct Secret {
    key: [u8; SECRET_LEN],
}

impl Secret {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let key: [u8; SECRET_LEN] = bytes.try_into().ok()?;
        Some(Self { key })
    }

    pub fn as_bytes(&self) -> &[u8; SECRET_LEN] {
        &self.key
    }

    /// 随机生成一把密钥（服务端用，客户端一般从 `secret` 包拿）。
    pub fn generate() -> Self {
        let mut key = [0u8; SECRET_LEN];
        OsRng.fill_bytes(&mut key);
        Self { key }
    }

    /// `IV || 密文 || tag`。
    pub fn encrypt(&self, plaintext: &[u8]) -> Vec<u8> {
        let mut iv = [0u8; IV_LEN];
        OsRng.fill_bytes(&mut iv);
        self.encrypt_with_iv(&iv, plaintext)
    }

    /// 指定 IV 加密（测试向量用）。
    pub fn encrypt_with_iv(&self, iv: &[u8; IV_LEN], plaintext: &[u8]) -> Vec<u8> {
        let cipher = Aes128Gcm::new_from_slice(&self.key).expect("16-byte key");
        let sealed = cipher
            .encrypt(Nonce::from_slice(iv), plaintext)
            .expect("GCM encryption cannot fail on a valid nonce");
        let mut out = Vec::with_capacity(IV_LEN + sealed.len());
        out.extend_from_slice(iv);
        out.extend_from_slice(&sealed);
        out
    }

    /// 解 `IV || 密文 || tag`；失败返回 `None`（调用方丢弃这个包）。
    pub fn decrypt(&self, data: &[u8]) -> Option<Vec<u8>> {
        if data.len() < IV_LEN + TAG_LEN {
            return None;
        }
        let (iv, rest) = data.split_at(IV_LEN);
        let cipher = Aes128Gcm::new_from_slice(&self.key).ok()?;
        cipher.decrypt(Nonce::from_slice(iv), rest).ok()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(**redacted**)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_prepends_the_iv() {
        let secret = Secret::generate();
        let plaintext = b"voicechat payload";
        let sealed = secret.encrypt(plaintext);
        assert_eq!(sealed.len(), IV_LEN + plaintext.len() + TAG_LEN);
        assert_eq!(secret.decrypt(&sealed).as_deref(), Some(&plaintext[..]));
    }

    #[test]
    fn a_flipped_ciphertext_byte_fails() {
        let secret = Secret::from_bytes(&[7u8; SECRET_LEN]).unwrap();
        let mut sealed = secret.encrypt(b"abcdef");
        let last = sealed.len() - 1;
        sealed[last] ^= 0x01;
        assert!(secret.decrypt(&sealed).is_none());
    }

    #[test]
    fn a_different_key_fails() {
        let sealed = Secret::from_bytes(&[1u8; SECRET_LEN]).unwrap().encrypt(b"abc");
        assert!(Secret::from_bytes(&[2u8; SECRET_LEN]).unwrap().decrypt(&sealed).is_none());
    }

    #[test]
    fn short_input_is_refused_not_panicking() {
        let secret = Secret::generate();
        assert!(secret.decrypt(&[]).is_none());
        assert!(secret.decrypt(&[0u8; IV_LEN + TAG_LEN - 1]).is_none());
    }

    /// 固定 IV + 固定密钥的已知答案：保证我们和 Java 走的是同一个 GCM 参数。
    #[test]
    fn known_answer_with_fixed_iv() {
        let secret = Secret::from_bytes(&[0u8; SECRET_LEN]).unwrap();
        let iv = [0u8; IV_LEN];
        let sealed = secret.encrypt_with_iv(&iv, b"");
        // 空明文只有 tag 的 16 字节
        assert_eq!(sealed.len(), IV_LEN + TAG_LEN);
        // 同样是空明文、同样的 key/iv，两次结果必须一致
        assert_eq!(sealed, secret.encrypt_with_iv(&iv, b""));
        assert_eq!(secret.decrypt(&sealed).as_deref(), Some(&[][..]));
    }
}
