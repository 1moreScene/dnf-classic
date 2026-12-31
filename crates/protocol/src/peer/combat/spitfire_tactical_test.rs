//! 783C05 和 70AA53 共享第二归属，其他定点物件沿用自身的原条件。
use super::*;

/// 固定两种身份与不同模板的正文，区分独立受体、同源及空第二归属。
#[test]
fn spitfire_tactical_stationary_secondary() -> Result<()> {
    let owner = [0x111, 11];
    let target = [0x212, 17];
    let foreign = [0x212, 18];
    let c4 = StationaryObjectPacket {
        owner: Some(owner),
        identity: [0xf000, 21],
        index: 22244,
        parameter: 999,
        direction: ObjectDirection::Right,
        position: [377, 301, 68],
        data: [17, 0, 0x12, 2, 130, 0, 156, 0, 87, 0],
    };
    let msg = c4.message_with_secondary(target);
    assert_eq!(msg.body[1..9], [0x11, 1, 11, 0, 0x12, 2, 17, 0]);
    let head = PassiveObjectHeader::decode(&msg.body)?;
    assert_eq!(head.secondary, target);
    assert_eq!(
        StationaryObjectPacket::<10>::decode_with_secondary(&msg.body, target)?,
        c4
    );
    assert!(StationaryObjectPacket::<10>::decode_body(&msg.body).is_err());
    assert!(StationaryObjectPacket::<10>::decode_with_secondary(&msg.body, foreign).is_err());
    for id in [foreign, owner, [u16::MAX, 0], [u16::MAX; 2]] {
        let body = c4.message_with_secondary(id).body;
        assert!(StationaryObjectPacket::<10>::decode_with_secondary(&body, id).is_err());
    }
    let mut bad = c4.clone();
    bad.owner = None;
    assert!(PassiveObjectHeader::decode(&bad.message_with_secondary(target).body).is_err());
    let mut moving = msg.body.clone();
    moving[21] = 1;
    assert!(PassiveObjectHeader::decode(&moving).is_err());
    assert!(
        StationaryObjectPacket::<10>::decode_with_secondary(
            &msg.body[..msg.body.len() - 1],
            target
        )
        .is_err()
    );

    // 20021 的额外 13 字节仍由 648350 所属的技能消费者核对。
    let shock = StationaryObjectPacket {
        owner: Some(owner),
        identity: [0xf000, 22],
        index: 20021,
        parameter: 0,
        direction: ObjectDirection::Left,
        position: [300, 300, 0],
        data: [0; 13],
    };
    let body = shock.message_with_secondary(target).body;
    assert_eq!(
        StationaryObjectPacket::<13>::decode_with_secondary(&body, target)?,
        shock
    );
    assert!(StationaryObjectPacket::<13>::decode_with_secondary(&body, foreign).is_err());
    let flame = StationaryObjectPacket {
        owner: Some(owner),
        identity: [0xf000, 23],
        index: 22201,
        parameter: 0,
        direction: ObjectDirection::Right,
        position: [461, 300, 78],
        data: [],
    };
    assert_eq!(
        StationaryObjectPacket::<0>::decode_body(&flame.message().body)?,
        flame
    );
    let body = flame.message_with_secondary(owner).body;
    assert_eq!(
        StationaryObjectPacket::<0>::decode_with_secondary(&body, owner)?,
        flame
    );
    assert!(StationaryObjectPacket::<0>::decode_body(&body).is_err());
    assert!(PassiveObjectHeader::decode(&flame.message_with_secondary(target).body).is_err());
    for index in [22242, 22243, 22245, 22246] {
        let mut unrelated = c4.clone();
        unrelated.index = index;
        assert!(
            PassiveObjectHeader::decode(&unrelated.message_with_secondary(target).body).is_err()
        );
    }
    Ok(())
}

/// 逐个检查同版 LST 的定点模板编号，未知值仍交给其他工厂。
#[test]
fn spitfire_tactical_object_numbers() {
    use SpitfireObject::*;
    for (index, kind) in [
        (22242, FlashMine),
        (22243, FlashExplosion),
        (22244, C4Remote),
        (22245, NielScope),
        (22246, NielHit),
    ] {
        assert_eq!(SpitfireObject::from_native(index), Some(kind));
        assert_eq!(kind as u16, index);
    }
    for other in [22241, 22247, u16::MAX] {
        assert_eq!(SpitfireObject::from_native(other), None);
    }
}

/// 71EE15 的固定宽度先按协议读回，再分出公共头和创建参数。高位与有符号位置不能截断。
#[test]
fn gaebolg_stationary_header() -> Result<()> {
    let punch = StationaryObjectPacket {
        owner: Some([crate::peer::APC_NETWORK, 11]),
        identity: [crate::peer::passive_network(1), 21],
        index: GAEBOLG_PUNCH,
        parameter: 999,
        direction: ObjectDirection::Left,
        position: [-123, 302, -5],
        data: [0x80, 0xff, 0x71, 0x08, 3],
    };
    let message = punch.message();
    let received = StationaryObjectPacket::<GAEBOLG_DATA_SIZE>::decode_body(&message.body)?;
    assert_eq!(received, punch);
    assert_eq!(
        received
            .header()
            .message_with_additional_data(&received.data)
            .body,
        message.body
    );
    assert!(StationaryObjectPacket::<C4_DATA_SIZE>::decode_body(&message.body).is_err());
    Ok(())
}
