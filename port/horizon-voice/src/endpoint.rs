//! 服务器地址解析：连接界面记下的地址可能是主机名、`host:port`、IPv4、IPv6 字面量。

/// 把「服务器地址」拆成主机与端口，保留 `default_port` 供不带端口的写法用。
///
/// 规则：
/// - `1.2.3.4:25565` → (`1.2.3.4`, 25565)
/// - `[::1]:25565` → (`::1`, 25565)
/// - `2001:db8::13` → 原样当 IPv6 字面量，端口用默认值
/// - `play.example.com` → 原样，端口用默认值
pub fn split_host_port(address: &str, default_port: u16) -> (String, u16) {
    let trimmed = address.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        // [ipv6]:port 或 [ipv6]
        if let Some((host, tail)) = rest.split_once(']') {
            let port = tail
                .strip_prefix(':')
                .and_then(|port| port.parse::<u16>().ok())
                .unwrap_or(default_port);
            return (host.to_owned(), port);
        }
        return (trimmed.to_owned(), default_port);
    }
    // 裸 IPv6（有多个冒号）不加端口
    if trimmed.matches(':').count() > 1 {
        return (trimmed.to_owned(), default_port);
    }
    if let Some((host, port)) = trimmed.rsplit_once(':') {
        if let Ok(port) = port.parse::<u16>() {
            if !host.is_empty() {
                return (host.to_owned(), port);
            }
        }
    }
    (trimmed.to_owned(), default_port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_and_port_forms() {
        assert_eq!(split_host_port("1.2.3.4:25565", 24454), ("1.2.3.4".into(), 25565));
        assert_eq!(split_host_port("play.example.com", 24454), ("play.example.com".into(), 24454));
        assert_eq!(split_host_port("[::1]:25565", 24454), ("::1".into(), 25565));
        assert_eq!(split_host_port("[::1]", 24454), ("::1".into(), 24454));
    }

    #[test]
    fn a_bare_ipv6_literal_keeps_the_default_port() {
        assert_eq!(split_host_port("2001:db8::13", 24454), ("2001:db8::13".into(), 24454));
    }

    #[test]
    fn whitespace_is_trimmed() {
        assert_eq!(split_host_port("  example.com  ", 24454), ("example.com".into(), 24454));
    }
}
