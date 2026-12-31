use super::*;

#[test]
/// 固定 IPv4 与单标签 Bonjour 入口可用，其他域名和非法端口不能成为随包入口。
fn published_channel_addresses() {
    for value in ["127.0.0.1:18002", "192.168.1.5:18002", "Mac-Air.local:18002"] {
        assert_eq!(published_address(value).unwrap(), value);
    }
    for value in [
        "0.0.0.0:18002", "example.org:18002", ".local:1", "-mac.local:1",
        "a.b.local:1", "mac.local:0", "mac.local:65536", "mac.local:+1",
    ] {
        assert!(published_address(value).is_err(), "{value}");
    }
}
