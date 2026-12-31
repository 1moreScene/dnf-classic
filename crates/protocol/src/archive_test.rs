/// 校验两种认证应答的时限，并覆盖同号通知与其他所有频道命令。
#[test]
fn only_login_and_register_replies_use_pre_auth_timeout() {
    assert_eq!(response_timeout(1, LOGIN), Duration::from_secs(10));
    assert_eq!(response_timeout(1, account::REGISTER), Duration::from_secs(10));
    for opcode in 0..=u16::MAX {
        assert_eq!(response_timeout(0, opcode), Duration::from_secs(5));
        if opcode != LOGIN && opcode != account::REGISTER {
            assert_eq!(response_timeout(1, opcode), Duration::from_secs(5));
        }
    }
}
