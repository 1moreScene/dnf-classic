use super::*;

/// 11h 的最后一个短整数有符号，正文不接受尾随字节。
#[test]
fn attack_bonus_body() -> Result<()> {
    let packet = ChangeAttackBonusRatePacket { identity: [0xf001, 0x1234], rate: -20 };
    let message = packet.message();
    assert_eq!((message.kind, message.opcode), (2, 0x11));
    assert_eq!(message.body, [1, 0xf0, 0x34, 0x12, 0xec, 0xff]);
    assert_eq!(ChangeAttackBonusRatePacket::decode_body(&message.body)?, packet);
    assert!(ChangeAttackBonusRatePacket::decode_body(&message.body[..5]).is_err());
    assert!(ChangeAttackBonusRatePacket::decode_body(&[0; 7]).is_err());
    Ok(())
}

/// 固定字节检查读写双方不能同时把字段宽度或顺序改错。
#[test]
fn shake_body() -> Result<()> {
    let packet = InputShakePacket {
        identity: [0x111, 0x321],
    };
    let msg = packet.message();
    assert_eq!((msg.kind, msg.opcode), (2, 0x21));
    assert_eq!(msg.body, [0x11, 1, 0x21, 3]);
    assert_eq!(InputShakePacket::decode_body(&msg.body)?, packet);
    assert!(InputShakePacket::decode_body(&msg.body[..3]).is_err());
    assert!(InputShakePacket::decode_body(&[0; 5]).is_err());
    Ok(())
}
/// 逐字节核对异常状态正文和长度边界。
#[test]
fn active_status_body() -> Result<()> {
    let p = ActiveStatusPacket {
        target: [0x111, 3],
        status: 9,
        level: 5,
        source: Some([0xf002, 10]),
        parent: None,
        duration: 7000,
        parameters: vec![-1, 120, 1, 3000],
    };
    let message = p.message()?;
    assert_eq!((message.kind, message.opcode), (1, 14));
    assert_eq!(
        message.body,
        [
            17, 1, 3, 0, 9, 5, 0, 2, 240, 10, 0, 255, 255, 255, 255, 88, 27, 4, 255, 255, 120,
            0, 1, 0, 184, 11
        ]
    );
    assert_eq!(ActiveStatusPacket::decode_body(&message.body)?, p);
    for n in 0..message.body.len() {
        assert!(ActiveStatusPacket::decode_body(&message.body[..n]).is_err());
    }
    let mut extra = message.body;
    extra.push(0);
    assert!(ActiveStatusPacket::decode_body(&extra).is_err());
    extra.pop();
    extra[4] = 18;
    assert!(ActiveStatusPacket::decode_body(&extra).is_err());
    Ok(())
}

/// 三条附加通知和伤害物件的可选正文均有单独宽度。
#[test]
fn combat_bodies() -> Result<()> {
    let attack = AddAttackActiveStatusPacket {
        identity: [0x111, 1],
        status: 2,
        probability: 7500,
        level: 5,
    };
    assert_eq!(attack.encode_body(), [17, 1, 1, 0, 2, 76, 29, 5]);
    assert_eq!(
        AddAttackActiveStatusPacket::decode_body(&attack.encode_body())?,
        attack
    );
    let wear = DurabilityPacket {
        identity: [0x111, 2],
        slot: 9,
    };
    assert_eq!(wear.message().body, [17, 1, 2, 0, 9]);
    assert_eq!(DurabilityPacket::decode_body(&wear.message().body)?, wear);
    for slot in 0..=u8::MAX {
        let decoded = DurabilityPacket::decode_body(&[17, 1, 2, 0, slot]);
        assert_eq!(decoded.is_ok(), (9..=18).contains(&slot));
    }
    let damage = HpDamagePacket {
        attacker: [0xf001, 8],
        target: [0x111, 9],
        contact_x_bits: (-1.5f32).to_bits(),
        contact_remaining: [-2, 3, 4, 5, 6],
        damage: 16,
        applied: 12,
        hp: 0,
        critical: true,
        additional: 4,
        response: 1,
    };
    let m = damage.message();
    assert_eq!((m.kind, m.opcode, m.body.len()), (2, 20, 40));
    assert_eq!(HpDamagePacket::decode_body(&m.body)?, damage);
    let mut packet = StatusObjectPacket {
        keep_damage_reaction: false,
        owner: None,
        identity: damage.attacker,
        target: damage.target,
        index: 48039,
        parameter: 10,
        position: [0; 3],
        contact: [-1, -2, 3, 4, 5, 6],
    };
    let object = packet.message();
    assert_eq!((object.kind, object.opcode, object.body.len()), (2, 21, 54));
    assert!(StatusObjectPacket::stationary(&object.body));
    // 33 字节创建头后是 18 字节附加数据，末尾另有三个选项字节。
    let flag = 33 + 16;
    assert_eq!(&object.body[flag..], &[0, 0, 0, 0, 0]);
    assert_eq!(StatusObjectPacket::decode_body(&object.body)?, packet);
    packet.keep_damage_reaction = true;
    let mut body = packet.message().body;
    assert_eq!(&body[flag..], &[1, 0, 0, 0, 0]);
    assert_eq!(StatusObjectPacket::decode_body(&body)?, packet);
    body[flag] = 2;
    assert!(StatusObjectPacket::decode_body(&body).is_err());
    Ok(())
}
