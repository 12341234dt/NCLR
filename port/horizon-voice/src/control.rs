//! 控制面：Minecraft 插件消息（`voicechat:*`）的负载编解码。
//!
//! 字段顺序与类型全部来自 jar 里各 `toBytes` 的字节码：
//! - `request_secret`：`int compatibilityVersion`
//! - `secret`：`bytes[16]`、`int port`、`UUID`、`byte codec`、`int mtu`、`double distance`、
//!   `int keepAlive`、`bool groups`、`String voiceHost`、`bool allowRecording`
//! - `create_group`：`String name(≤24)`、`bool hasPassword`、[`String password(≤24)`]、`short type`
//! - `set_group`：`UUID group`、`bool hasPassword`、[`String password(≤512)`]
//! - `joined_group`：`bool hasGroup`、[`UUID group`]、`bool wrongPassword`
//! - `remove_group`：`UUID group`
//!
//! 所有多字节整数都是大端（Netty 默认）。

/// 通道名。
pub mod channel {
    pub const REQUEST_SECRET: &str = "voicechat:request_secret";
    pub const SECRET: &str = "voicechat:secret";
    pub const CREATE_GROUP: &str = "voicechat:create_group";
    pub const SET_GROUP: &str = "voicechat:set_group";
    pub const JOINED_GROUP: &str = "voicechat:joined_group";
    pub const LEAVE_GROUP: &str = "voicechat:leave_group";
    pub const ADD_GROUP: &str = "voicechat:add_group";
    pub const REMOVE_GROUP: &str = "voicechat:remove_group";
    pub const UPDATE_STATE: &str = "voicechat:update_state";
}

/// 建组时的组类型（`GroupImpl$TypeImpl.toInt` 的顺序：普通/开放/隔离）。
pub const GROUP_TYPE_NORMAL: i16 = 0;
pub const GROUP_TYPE_OPEN: i16 = 1;
pub const GROUP_TYPE_ISOLATED: i16 = 2;

/// 编解码错误。
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Short,
    BadString,
    TooLong { max: usize, got: usize },
}

type Result<T> = std::result::Result<T, Error>;

struct Writer {
    out: Vec<u8>,
}

#[allow(dead_code)]
impl Writer {
    fn new(capacity: usize) -> Self {
        Self { out: Vec::with_capacity(capacity) }
    }

    fn i16(&mut self, value: i16) {
        self.out.extend_from_slice(&value.to_be_bytes());
    }

    fn i32(&mut self, value: i32) {
        self.out.extend_from_slice(&value.to_be_bytes());
    }

    fn f64(&mut self, value: f64) {
        self.out.extend_from_slice(&value.to_be_bytes());
    }

    fn boolean(&mut self, value: bool) {
        self.out.push(u8::from(value));
    }

    fn uuid(&mut self, value: u128) {
        self.out.extend_from_slice(&value.to_be_bytes());
    }

    fn bytes(&mut self, value: &[u8]) {
        self.out.extend_from_slice(value);
    }

    /// `FriendlyByteBuf.writeUtf`：VarInt 长度 + UTF-8。
    fn string(&mut self, value: &str, max: usize) -> Result<()> {
        let bytes = value.as_bytes();
        if bytes.len() > max {
            return Err(Error::TooLong { max, got: bytes.len() });
        }
        crate::envelope::write_varint(bytes.len() as u32, &mut self.out);
        self.out.extend_from_slice(bytes);
        Ok(())
    }
}

struct Reader<'a> {
    at: usize,
    data: &'a [u8],
}

#[allow(dead_code)]
impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { at: 0, data }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(count).ok_or(Error::Short)?;
        if end > self.data.len() {
            return Err(Error::Short);
        }
        let slice = &self.data[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn i16(&mut self) -> Result<i16> {
        Ok(i16::from_be_bytes(self.take(2)?.try_into().expect("2 bytes")))
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().expect("4 bytes")))
    }

    #[allow(dead_code)]
    fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_be_bytes(self.take(8)?.try_into().expect("8 bytes")))
    }

    fn boolean(&mut self) -> Result<bool> {
        Ok(self.take(1)?[0] != 0)
    }

    fn uuid(&mut self) -> Result<u128> {
        Ok(u128::from_be_bytes(self.take(16)?.try_into().expect("16 bytes")))
    }

    #[allow(dead_code)]
    fn bytes(&mut self, count: usize) -> Result<&'a [u8]> {
        self.take(count)
    }

    fn string(&mut self, max: usize) -> Result<String> {
        let (length, used) = crate::envelope::read_varint(&self.data[self.at..]).ok_or(Error::Short)?;
        self.at += used;
        let length = usize::try_from(length).map_err(|_| Error::BadString)?;
        if length > max {
            return Err(Error::TooLong { max, got: length });
        }
        let slice = self.take(length)?;
        String::from_utf8(slice.to_vec()).map_err(|_| Error::BadString)
    }
}

/// 服务端回的 `secret`。
#[derive(Clone, Debug, PartialEq)]
pub struct SecretInfo {
    pub key: [u8; 16],
    pub port: i32,
    pub player: u128,
    pub codec: u8,
    pub mtu: i32,
    pub distance: f64,
    pub keep_alive: i32,
    pub groups: bool,
    pub voice_host: String,
    pub allow_recording: bool,
}

/// 客户端发 `request_secret`。
pub fn request_secret(compatibility_version: i32) -> Vec<u8> {
    let mut writer = Writer::new(4);
    writer.i32(compatibility_version);
    writer.out
}

/// 解服务端 `secret`。
pub fn parse_secret(payload: &[u8]) -> Result<SecretInfo> {
    let mut reader = Reader::new(payload);
    let key: [u8; 16] = reader.bytes(16)?.try_into().expect("16 bytes");
    let port = reader.i32()?;
    let player = reader.uuid()?;
    let codec = reader.bytes(1)?[0];
    let mtu = reader.i32()?;
    let distance = reader.f64()?;
    let keep_alive = reader.i32()?;
    let groups = reader.boolean()?;
    let voice_host = reader.string(32_767)?;
    let allow_recording = reader.boolean()?;
    Ok(SecretInfo { key, port, player, codec, mtu, distance, keep_alive, groups, voice_host, allow_recording })
}

/// 客户端发 `create_group`。
pub fn create_group(name: &str, password: Option<&str>, group_type: i16) -> Result<Vec<u8>> {
    let mut writer = Writer::new(64);
    writer.string(name, 24)?;
    writer.boolean(password.is_some());
    if let Some(value) = password {
        writer.string(value, 24)?;
    }
    writer.i16(group_type);
    Ok(writer.out)
}

/// 客户端发 `set_group`（加入某个组）。
pub fn join_group(group: u128, password: Option<&str>) -> Result<Vec<u8>> {
    let mut writer = Writer::new(64);
    writer.uuid(group);
    writer.boolean(password.is_some());
    if let Some(value) = password {
        writer.string(value, 512)?;
    }
    Ok(writer.out)
}

/// 解服务端 `joined_group`。
pub fn parse_joined_group(payload: &[u8]) -> Result<(Option<u128>, bool)> {
    let mut reader = Reader::new(payload);
    let has_group = reader.boolean()?;
    let group = if has_group { Some(reader.uuid()?) } else { None };
    let wrong_password = reader.boolean()?;
    Ok((group, wrong_password))
}

/// 客户端发 `leave_group`：空负载。
pub fn leave_group() -> Vec<u8> {
    Vec::new()
}

/// 客户端发 `remove_group`（管理员删组）。
pub fn remove_group(group: u128) -> Vec<u8> {
    let mut writer = Writer::new(16);
    writer.uuid(group);
    writer.out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_secret() -> Vec<u8> {
        let mut writer = Writer::new(80);
        writer.bytes(&[0xA5; 16]);
        writer.i32(24454);
        writer.uuid(0x0011_2233_4455_6677_8899_aabb_ccdd_eeff);
        writer.bytes(&[2]);
        writer.i32(1024);
        writer.f64(48.0);
        writer.i32(1000);
        writer.boolean(true);
        writer.string("play.example.net", 32_767).unwrap();
        writer.boolean(false);
        writer.out
    }

    #[test]
    fn request_secret_is_a_big_endian_int() {
        assert_eq!(request_secret(18), vec![0, 0, 0, 18]);
    }

    #[test]
    fn a_secret_packet_decodes() {
        let info = parse_secret(&sample_secret()).expect("decodes");
        assert_eq!(info.key, [0xA5; 16]);
        assert_eq!(info.port, 24454);
        assert_eq!(info.player, 0x0011_2233_4455_6677_8899_aabb_ccdd_eeff);
        assert_eq!(info.codec, 2);
        assert_eq!(info.mtu, 1024);
        assert_eq!(info.distance, 48.0);
        assert_eq!(info.keep_alive, 1000);
        assert!(info.groups);
        assert_eq!(info.voice_host, "play.example.net");
        assert!(!info.allow_recording);
    }

    #[test]
    fn a_truncated_secret_is_refused() {
        let full = sample_secret();
        for cut in 0..full.len() {
            assert!(parse_secret(&full[..cut]).is_err(), "cut at {cut}");
        }
    }

    #[test]
    fn create_group_matches_the_byte_layout() {
        let bytes = create_group("squad", None, GROUP_TYPE_OPEN).unwrap();
        assert_eq!(bytes[0], 5, "varint name length");
        assert_eq!(&bytes[1..6], b"squad");
        assert_eq!(bytes[6], 0, "no password");
        assert_eq!(&bytes[7..9], &[0, 1], "type is a big-endian short");

        let with_password = create_group("squad", Some("1234"), GROUP_TYPE_NORMAL).unwrap();
        assert_eq!(with_password[6], 1, "has password");
        assert_eq!(with_password[7], 4, "password length");
        assert_eq!(&with_password[8..12], b"1234");
        assert_eq!(&with_password[12..14], &[0, 0]);
    }

    #[test]
    fn an_overlong_group_name_is_refused() {
        let name = "x".repeat(25);
        assert_eq!(create_group(&name, None, 0), Err(Error::TooLong { max: 24, got: 25 }));
    }

    #[test]
    fn join_group_round_trips() {
        let bytes = join_group(0xDEAD_BEEF_0000_0000_0000_0000_0000_0001, Some("pw")).unwrap();
        assert_eq!(&bytes[..16], &0xDEAD_BEEF_0000_0000_0000_0000_0000_0001u128.to_be_bytes());
        assert_eq!(bytes[16], 1);
        assert_eq!(&bytes[17..], &[2, b'p', b'w']);
    }

    #[test]
    fn joined_group_decodes_both_shapes() {
        let mut with_group = Writer::new(20);
        with_group.boolean(true);
        with_group.uuid(7);
        with_group.boolean(false);
        assert_eq!(parse_joined_group(&with_group.out), Ok((Some(7), false)));

        let mut refused = Writer::new(2);
        refused.boolean(false);
        refused.boolean(true);
        assert_eq!(parse_joined_group(&refused.out), Ok((None, true)));
    }

    #[test]
    fn leave_and_remove_group_are_minimal() {
        assert!(leave_group().is_empty());
        assert_eq!(remove_group(9), 9u128.to_be_bytes().to_vec());
    }
}

/// 组列表里的一条（`add_group` / `ClientGroup.toBytes`）：`UUID id`、`String name(≤512)`、
/// `bool hasPassword`、`bool persistent`、`bool hidden`、`i16 type`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientGroup {
    pub id: u128,
    pub name: String,
    pub has_password: bool,
    pub persistent: bool,
    pub hidden: bool,
    pub group_type: i16,
}

/// 解 `add_group` 的负载。
pub fn parse_client_group(payload: &[u8]) -> Result<ClientGroup> {
    let mut reader = Reader::new(payload);
    let id = reader.uuid()?;
    let name = reader.string(512)?;
    let has_password = reader.boolean()?;
    let persistent = reader.boolean()?;
    let hidden = reader.boolean()?;
    let group_type = reader.i16()?;
    Ok(ClientGroup { id, name, has_password, persistent, hidden, group_type })
}

#[cfg(test)]
mod group_tests {
    use super::*;

    #[test]
    fn a_client_group_decodes() {
        let mut writer = Writer::new(64);
        writer.uuid(0x42);
        writer.string("squad", 512).unwrap();
        writer.boolean(true);
        writer.boolean(false);
        writer.boolean(false);
        writer.i16(GROUP_TYPE_OPEN);
        let group = parse_client_group(&writer.out).expect("decodes");
        assert_eq!(group.id, 0x42);
        assert_eq!(group.name, "squad");
        assert!(group.has_password);
        assert!(!group.persistent);
        assert_eq!(group.group_type, GROUP_TYPE_OPEN);
    }

    #[test]
    fn a_truncated_group_is_refused() {
        let mut writer = Writer::new(32);
        writer.uuid(1);
        writer.string("x", 512).unwrap();
        writer.boolean(false);
        writer.boolean(false);
        writer.boolean(false);
        writer.i16(0);
        let full = writer.out;
        for cut in 0..full.len() {
            assert!(parse_client_group(&full[..cut]).is_err(), "cut at {cut}");
        }
    }
}
#[cfg(test)]
mod svc_reference_tests {
    use super::*;

    fn hex(bytes: Vec<u8>) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// 期望值由 SVC 2.6.27+26.3 自己的 `toBytes` 生成（`tools/SvcVectors.java`），
    /// 不是从我们的实现推导出来的。
    #[test]
    fn matches_simple_voice_chat_bytes() {
        assert_eq!(
            hex(create_group("squad", Some("1234"), GROUP_TYPE_OPEN).unwrap()),
            "0573717561640104313233340001"
        );
        assert_eq!(
            hex(create_group("squad", None, GROUP_TYPE_NORMAL).unwrap()),
            "057371756164000000"
        );
        assert_eq!(
            hex(join_group(0xDEADBEEF_0000_0000_0000_0000_0000_0001, Some("pw")).unwrap()),
            "deadbeef00000000000000000000000101027077"
        );
        assert_eq!(hex(leave_group()), "");
    }
}