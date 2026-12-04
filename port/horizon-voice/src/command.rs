//! 触控面板交给引擎的命令：`Documents/config/nclrvoice-cmd.txt` 的一行文本。
//!
//! 用文件而不是进程内的 C 函数，是因为 App 和引擎各自独立：App 写完就删，
//! 引擎每秒取一次，互不依赖符号，面板出问题也不会把 IPA 链接搞坏。
//!
//! 格式（一次一条，取走后删除）：
//!
//! ```text
//! create <名字>|<密码>     建组；没有密码就写 `create <名字>`
//! join <名字>|<密码>       加入；密码可省
//! leave                    离开当前组
//! ```

/// 一条面板命令。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Create { name: String, password: Option<String> },
    Join { name: String, password: Option<String> },
    Leave,
    /// Voice chat on or off (the panel's switch).
    Toggle,
}

/// 解一行命令；空行、注释和不认识的动词都返回 `None`。
pub fn parse(text: &str) -> Option<Command> {
    let line = text.lines().next()?.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (verb, rest) = match line.split_once(char::is_whitespace) {
        Some((verb, rest)) => (verb, rest.trim()),
        None => (line, ""),
    };
    match verb.to_ascii_lowercase().as_str() {
        "leave" => Some(Command::Leave),
        "toggle" | "voice" => Some(Command::Toggle),
        "create" => {
            let (name, password) = split_credentials(rest);
            if name.is_empty() {
                return None;
            }
            Some(Command::Create { name, password })
        }
        "join" => {
            let (name, password) = split_credentials(rest);
            if name.is_empty() {
                return None;
            }
            Some(Command::Join { name, password })
        }
        _ => None,
    }
}

fn split_credentials(rest: &str) -> (String, Option<String>) {
    match rest.split_once('|') {
        Some((name, password)) => {
            let password = password.trim();
            (name.trim().to_owned(), (!password.is_empty()).then(|| password.to_owned()))
        }
        None => (rest.trim().to_owned(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_toggle() {
        assert_eq!(parse("toggle"), Some(Command::Toggle));
        assert_eq!(parse("voice"), Some(Command::Toggle));
    }

    #[test]
    fn create_with_and_without_password() {
        assert_eq!(
            parse("create squad|1234"),
            Some(Command::Create { name: "squad".into(), password: Some("1234".into()) })
        );
        assert_eq!(
            parse("  create   squad  "),
            Some(Command::Create { name: "squad".into(), password: None })
        );
        assert_eq!(
            parse("create squad|"),
            Some(Command::Create { name: "squad".into(), password: None })
        );
    }

    #[test]
    fn join_and_leave() {
        assert_eq!(
            parse("join squad|pw"),
            Some(Command::Join { name: "squad".into(), password: Some("pw".into()) })
        );
        assert_eq!(parse("leave"), Some(Command::Leave));
        assert_eq!(parse("LEAVE\nextra"), Some(Command::Leave));
    }

    #[test]
    fn junk_is_ignored() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("# comment"), None);
        assert_eq!(parse("explode squad"), None);
        assert_eq!(parse("create |pw"), None, "a create without a name");
        assert_eq!(parse("join"), None);
    }
}
