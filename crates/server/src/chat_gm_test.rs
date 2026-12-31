/// 回环、同机私网、其他设备和部署监听分别核验，测试不实际开放外部端口。
#[test]
fn gm_local_only() {
    use std::net::{Ipv4Addr, Ipv6Addr};
    let local = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let remote = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
    let v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
    assert!(permitted(listener(local, None, None), local));
    assert!(permitted(listener(v6, None, None), v6));
    assert!(!permitted(listener(local, None, None), remote));
    assert!(!permitted(listener(local, Some(remote), None), local));
    let lan = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2));
    let other = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 3));
    let enabled = |ip: IpAddr, mapped| listener(ip, mapped, Some(&ip.to_string()));
    assert!(permitted(enabled(lan, None), lan));
    assert!(!permitted(enabled(lan, None), other));
    assert!(!permitted(enabled(lan, Some(remote)), lan));
    assert!(!permitted(listener(lan, None, None), lan));
    assert!(!permitted(listener(lan, None, Some(&other.to_string())), lan));
    for ip in [remote, Ipv4Addr::UNSPECIFIED.into(), Ipv6Addr::UNSPECIFIED.into()] {
        assert!(enabled(ip, None).is_none());
    }
}
