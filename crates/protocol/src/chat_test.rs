use super::*;

/// 与 test_chat_exe 的原指令样本逐项核对，避免依赖真实网络耗时或线程调度。
#[test]
fn chat_rate_boundaries() {
    let start = Instant::now();
    for samples in [
        [
            (0, "甲", true),
            (99, "乙", false),
            (100, "乙", false),
            (200, "乙", true),
            (300, "甲", true),
        ],
        [
            (0, "Ab", true),
            (100, "Ab", false),
            (900, "Ab", false),
            (1000, "Ab", true),
            (1100, "ab", true),
        ],
    ] {
        let mut rate = ChatRate::default();
        for (ms, text, allowed) in samples {
            assert_eq!(
                rate.permit(text, start + Duration::from_millis(ms)),
                allowed,
                "{ms}ms {text}"
            );
        }
    }
    let mut rate = ChatRate::default();
    assert!(rate.permit("123", start));
    assert!(!rate.permit("123", start + Duration::from_millis(999)));
}

/// 韩文表情词的 CP949 字节也能完整解成 GBK，必须由回送正文确定唯一的文字。
#[test]
fn equipment_title_chat_encoding() -> Result<()> {
    let chinese = Channel::Nearby.command(6, "你好")?;
    assert_eq!(ChatCommand::parse(&chinese)?.bytes, b"\xc4\xe3\xba\xc3");
    for channel in [
        Channel::Nearby,
        Channel::Party,
        Channel::PvpRoom,
        Channel::PvpTeam,
    ] {
        let packet = channel.command(6, "/서현")?;
        let message = ChatCommand::parse(&packet)?;
        assert!(message.bytes.starts_with(b"\xef\xbb\xbf"));
        assert_eq!(message.text, "/서현");
        let chat = Chat::parse(&message.notification(9))?;
        assert_eq!((chat.actor_id, chat.text.as_str()), (9, "/서현"));
    }
    assert_eq!(
        ChatCommand::parse(&Channel::Party.command(1, &"서".repeat(84))?)?
            .bytes
            .len(),
        255
    );
    assert!(Channel::Party.command(1, &"서".repeat(85)).is_err());
    assert!(Channel::Party.command(1, "서현\0").is_err());
    assert!(Chat::system_body("서현").is_err());
    Ok(())
}

/// A63478 和 427594：私聊在正文后追加姓名，成功回送改为发件人，类型 7 按 1 下发。
#[test]
fn whisper_wire_and_reply() -> Result<()> {
    let mut packet = Whisper::command(u16::MAX, "甲", "你好")?;
    assert_eq!(packet, b"\x01\xff\xff\0\0\0\0\x04\0\0\0\xc4\xe3\xba\xc3\x02\0\0\0\xbc\xd7");
    assert!(ChatCommand::parse(&packet).is_err());
    for n in 0..packet.len() {
        assert!(Whisper::parse(&packet[..n]).is_err());
    }
    packet[0] = 7;
    packet.resize(32, 0);
    let command = Whisper::parse(&packet)?;
    assert_eq!((command.actor, command.name.as_str(), command.text.as_ref()), (u16::MAX, "甲", "你好"));
    for (error, expected_name) in [(0, "乙"), (1, "甲"), (77, "甲")] {
        let body = command.notification(error, expected_name)?;
        assert!(Chat::guild(&body).is_err());
        for n in 0..body.len() {
            assert!(Chat::whisper(&body[..n]).is_err());
        }
        let (status, name, chat) = Chat::whisper(&body)?;
        assert_eq!((status, name.as_str(), chat.text.as_str(), chat.kind), (error, expected_name, "你好", 1));
    }
    packet[31] = 1;
    assert!(Whisper::parse(&packet).is_err());
    packet[31] = 0;
    packet[19] = 0;
    assert!(Whisper::parse(&packet).is_err());
    assert!(Whisper::command(12, "甲", "  ").is_err());
    assert!(Whisper::command(12, "", "正文").is_err());
    Ok(())
}

/// 长度已经对齐时不消费额外区域字节。空姓名仍需四字节长度，33 不进入悄悄话。
#[test]
fn whisper_aligned_and_uid_only() -> Result<()> {
    let mut packet = Whisper::command(42, "甲", &"a".repeat(15))?;
    assert_eq!(packet.len(), 32);
    assert_eq!(Whisper::parse(&packet)?.actor, 42);
    packet[0] = 33;
    let notice = Whisper::parse(&packet)?.notification(0, "乙")?;
    assert_eq!(notice[0], 33);
    assert!(Chat::whisper(&notice).is_err());
    packet[0] = 1;
    packet.truncate(26);
    assert!(Whisper::parse(&packet).is_err());
    packet.extend(0u32.to_le_bytes());
    let cmd = Whisper::parse(&packet)?;
    assert_eq!((cmd.actor, cmd.name.as_str()), (42, ""));
    assert_eq!(Chat::whisper(&cmd.notification(1, "")?)?.0, 1);
    Ok(())
}
