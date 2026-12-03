//! 客户端语音链接配置：一个扁平 `key=value` 文件，不需要 JSON 依赖。
//!
//! 默认位置 `config/nclrvoice.txt`（相对游戏工作目录）：
//! ```text
//! enabled=true
//! server=192.168.1.10
//! port=25566
//! ```
//! 不依赖 `mod_api`，可单独测试。

use std::net::{IpAddr, SocketAddr};

/// 配置文件名。
pub const FILE: &str = "config/nclrvoice.txt";
/// 服务端语音中继的默认端口，和 `server/` 的 `voicePort` 默认值一致。
pub const DEFAULT_PORT: u16 = 25566;

/// `<base>/config/nclrvoice.txt`。
pub fn path_in(base: &std::path::Path) -> std::path::PathBuf {
    base.join(FILE)
}

/// 游戏工作目录：iOS 上是 Documents（App 会设 `HORIZON_HOME`），其他平台是当前目录。
pub fn game_dir() -> std::path::PathBuf {
    match std::env::var("HORIZON_HOME") {
        Ok(home) if !home.is_empty() => std::path::PathBuf::from(home),
        _ => std::path::PathBuf::from("."),
    }
}

/// 客户端要连的语音端点。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub enabled: bool,
    pub server: String,
    pub port: u16,
    /// 自己在服务器上的玩家名；令牌由它推出来。
    pub name: String,
}

impl Config {
    /// 解析配置文本；坏行忽略，端口非法退回默认值。
    pub fn parse(text: &str) -> Self {
        let mut config = Config { enabled: false, server: String::new(), port: DEFAULT_PORT, name: String::new() };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim().to_ascii_lowercase().as_str() {
                "enabled" => {
                    config.enabled = matches!(
                        value.to_ascii_lowercase().as_str(),
                        "1" | "true" | "yes" | "on"
                    );
                }
                "server" => config.server = value.to_owned(),
                "port" => config.port = value.parse().unwrap_or(DEFAULT_PORT),
                "name" => config.name = value.to_owned(),
                _ => {}
            }
        }
        if config.port < 1024 {
            config.port = DEFAULT_PORT;
        }
        config
    }

    /// 读文件；读不到就是"关闭"。
    pub fn load(path: &str) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Config::parse(&text),
            Err(_) => Config::default(),
        }
    }

    /// 按游戏工作目录读：`<base>/config/nclrvoice.txt`。
    pub fn load_in(base: &std::path::Path) -> Self {
        match std::fs::read_to_string(path_in(base)) {
            Ok(text) => Config::parse(&text),
            Err(_) => Config::default(),
        }
    }

    /// 读游戏自己的配置文件。iOS 上 App 把 `HORIZON_HOME` 指到 Documents，
    /// 也就是玩家能在「文件」App 里看到的那个目录；桌面上是当前目录。
    pub fn load_game_dir() -> Self {
        Self::load_in(&game_dir())
    }

    /// 能不能真的连：开着、地址能解析、端口合法。
    pub fn endpoint(&self) -> Option<SocketAddr> {
        if !self.enabled {
            return None;
        }
        let address: IpAddr = self.server.parse().ok()?;
        if self.name.is_empty() {
            return None;
        }
        Some(SocketAddr::new(address, self.port))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_full_file() {
        let config = Config::parse("# voice\nenabled=true\nserver=127.0.0.1\nport=25610\nname=Steve\n");
        assert_eq!(config, Config { enabled: true, server: "127.0.0.1".into(), port: 25_610, name: "Steve".into() });
        assert_eq!(config.endpoint(), Some("127.0.0.1:25610".parse().unwrap()));
    }

    #[test]
    fn enabled_without_a_server_has_no_endpoint() {
        let config = Config::parse("enabled=true\nport=25610\n");
        assert!(config.enabled);
        assert!(config.endpoint().is_none());
    }

    #[test]
    fn disabled_has_no_endpoint() {
        assert!(Config::parse("server=127.0.0.1\n").endpoint().is_none());
        assert!(Config::default().endpoint().is_none());
    }

    #[test]
    fn a_bad_port_falls_back_to_the_default() {
        assert_eq!(Config::parse("port=abc").port, DEFAULT_PORT);
        assert_eq!(Config::parse("port=80").port, DEFAULT_PORT);
        assert_eq!(Config::parse("port=70000").port, DEFAULT_PORT);
    }

    #[test]
    fn comments_and_unknown_keys_are_ignored() {
        let config = Config::parse("# x\nwat=1\nenabled=yes\n");
        assert!(config.enabled);
        assert_eq!(config.server, "");
    }

    #[test]
    fn the_file_lives_under_the_game_dir() {
        let base = std::path::Path::new("/tmp/nclr");
        let path = path_in(base);
        assert_eq!(path, base.join(FILE));
        assert!(path.ends_with(std::path::Path::new("config").join("nclrvoice.txt")));
    }

    #[test]
    fn load_in_reads_a_real_file() {
        let dir = std::env::temp_dir().join(format!("nclrvoice-cfg-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("config")).unwrap();
        std::fs::write(path_in(&dir), "enabled=true\nserver=127.0.0.1\nport=25610\nname=Steve\n")
            .unwrap();
        let config = Config::load_in(&dir);
        assert!(config.enabled);
        assert_eq!(config.name, "Steve");
        assert_eq!(config.endpoint(), Some("127.0.0.1:25610".parse().unwrap()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
