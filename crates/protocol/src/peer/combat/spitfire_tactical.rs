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
