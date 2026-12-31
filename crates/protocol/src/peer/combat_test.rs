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

/// 945CFC 只在原正文上取一次切片，固定宽度、截断与多余字段仍分别检查。
#[test]
fn phase11_borrowed_skill_effect() -> Result<()> {
    let packet = SkillEffectPacket { identity: [0xf001, 17], skill: 2, data: [17, 1, 11, 0, 0] };
    let mut body = packet.message().body;
    let effect = body.read_skill_effect()?;
    assert_eq!(effect.fixed::<5>(), Some(packet));
    assert!(effect.fixed::<4>().is_none());
    assert_eq!(SkillEffectPacket::<5>::decode_body(effect)?, packet);
    assert!(std::ptr::eq(effect.parts().1, &body[body.len() - packet.data.len()..]));
    assert!(body[..body.len()-1].read_skill_effect().is_err());
    body.push(0);
    assert!(body.read_skill_effect().is_err());
    Ok(())
}

/// 15h 定宽和变长规则只共享正文读取，保留方向四、方向五、第二归属和 C4 的互相核对。
#[test]
fn phase11_stationary_direction_and_secondary() -> Result<()> {
    let empty = [u16::MAX, 0];
    let mut packet = StationaryObjectPacket {
        owner: Some([0x111, 12]),
        identity: [0xf001, 17],
        index: 21017,
        parameter: 1,
        direction: ObjectDirection::Neutral,
        position: [1, 2, 3],
        data: [],
    };
    let good = packet.message_with_additional_data(&[0; 21]).body;
    let (head, data) = StationaryObjectPacket::decode_fixed_data(&good, empty)?;
    assert_eq!(head.fixed::<21>(data)?, StationaryObjectPacket::<21>::decode_body(&good)?);
    assert!(head.fixed::<20>(data).is_err());
    let short = packet.message_with_additional_data(&[0; 20]).body;
    assert!(StationaryObjectPacket::decode_fixed_data(&short, empty).is_err());
    assert!(StationaryObjectPacket::decode_stationary_data(&short).is_ok());
    packet.direction = ObjectDirection::Random;
    let random = packet.message().body;
    assert!(StationaryObjectPacket::decode_fixed_data(&random, empty).is_ok());
    assert!(StationaryObjectPacket::decode_stationary_data(&random).is_err());
    let nonempty = packet.message_with_additional_data(&[0; 1]).body;
    assert!(StationaryObjectPacket::decode_fixed_data(&nonempty, empty).is_err());
    packet.index = SpitfireObject::C4Remote as u16;
    packet.direction = ObjectDirection::Right;
    let secondary: [u16; 2] = [0x111, 17];
    let mut data = [0; C4_DATA_SIZE];
    data[..2].copy_from_slice(&secondary[1].to_le_bytes());
    data[2..4].copy_from_slice(&secondary[0].to_le_bytes());
    let body = packet.message_with_secondary_and_data(secondary, &data).body;
    assert!(StationaryObjectPacket::decode_fixed_data(&body, secondary).is_ok());
    assert!(StationaryObjectPacket::decode_fixed_data(&body, empty).is_err());
    data[0] ^= 1;
    let body = packet.message_with_secondary_and_data(secondary, &data).body;
    assert!(StationaryObjectPacket::decode_fixed_data(&body, secondary).is_err());
    Ok(())
}

/// 1Ah 同一字节可放技能号或子命令。独立比对名单阶段、内层长度和异常编号。
#[test]
fn skill_effect_numbers_and_status() -> Result<()> {
    let mut list = SkillTargetPacket {
        identity: [1, 2],
        skill: 26,
        targets: vec![[3, 4]],
    };
    for stage in [0, 1] {
        let packet = list.heal_wind_message(stage)?;
        assert_eq!(&packet.body[4..], &[26, 11, 0, 0, 0, stage, 6, 0, 0, 0, 1, 0, 3, 0, 4, 0]);
        assert_eq!(SkillTargetPacket::decode_heal_wind(&packet.body)?, (list.clone(), stage));
    }
    assert!(list.heal_wind_message(2).is_err());
    list.targets.clear();
    let end = list.heal_wind_message(2)?;
    assert_eq!(&end.body[4..], &[26, 1, 0, 0, 0, 2]);
    assert_eq!(SkillTargetPacket::decode_heal_wind(&end.body)?, (list.clone(), 2));
    assert!(list.heal_wind_message(3).is_err());
    list.skill = 50;
    let detonate = list.detonation_message([-1, 32])?;
    assert_eq!(detonate.body[4], 50);
    assert!(list.heal_wind_message(1).is_err());
    assert_eq!(SkillTargetPacket::decode_detonation(&detonate.body)?, (list, [-1, 32]));

    let hit = DualSwordHitPacket {
        identity: [1, 2],
        target: [3, 4],
        center: [10, 20, 30],
        delay: 70,
        direction: 1,
        follow_owner: false,
        bleeding: Some((0.5f32.to_bits(), 2, 300, 50)),
    };
    let mut packet = hit.message();
    assert_eq!(packet.body[4], 0);
    assert_eq!(&packet.body[22..25], &[0, 0, 11]);
    assert_eq!(DualSwordHitPacket::decode_body(&packet.body)?, hit);
    packet.body[24] = 12;
    assert!(DualSwordHitPacket::decode_body(&packet.body).is_err());
    Ok(())
}
