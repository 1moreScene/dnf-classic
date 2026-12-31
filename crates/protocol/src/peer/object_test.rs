use super::*;
/// 复用同一控制者的两个对象不能共用运动基准。旧房、换主、无基准的增量均须忽略。
#[test]
fn motion_ownership() -> Result<()> {
    let owner = [0x111, 11];
    let mut m = MotionPacket {
        object: [0x211, 10000],
        owner,
        room: [1, 2],
        position: [0.; 3],
        velocity: [0.; 3],
        acceleration: [0; 3],
        remaining: [0; 3],
        direction: 1,
    };
    let mut baseline = None;
    let mut out = vec![];
    m.collect(&mut baseline, 0, &mut out);
    let previous = m;
    m.collect(&mut baseline, 1, &mut out);
    m.position[0] = 40.;
    m.collect(&mut baseline, 2, &mut out);
    assert_eq!(out.len(), 2);
    let delta = &out[1];
    assert_eq!(
        ObjectMessage::decode(delta, m.room, owner, |_| Some(previous))?,
        Some(ObjectMessage::Motion(m))
    );
    for wrong in [
        None,
        Some(MotionPacket {
            object: owner,
            ..previous
        }),
        Some(MotionPacket {
            owner: [0x111, 21],
            ..previous
        }),
    ] {
        assert!(ObjectMessage::decode(delta, m.room, owner, |_| wrong)?.is_none());
    }
    assert!(ObjectMessage::decode(delta, [0; 2], owner, |_| Some(previous))?.is_none());
    assert!(ObjectMessage::decode(delta, m.room, [0x111, 12], |_| Some(previous))?.is_none());
    Ok(())
}

/// 455B50 连读三个短整数。最后一个值是角色对象号，不能填入队伍座位。
#[test]
fn master_packet() -> Result<()> {
    let packet = ObjectMessage::SetMaster {
        object: [0x211, 10000],
        actor: 0x1234,
    };
    let mut m = packet.message()?;
    assert_eq!(
        (m.kind, m.opcode, m.body.as_slice()),
        (2, 6, &[0x11, 2, 0x10, 0x27, 0x34, 0x12][..])
    );
    assert_eq!(
        ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None)?,
        Some(packet)
    );
    m.body.pop();
    assert!(ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None).is_err());
    m.body.extend([0, 0]);
    assert!(ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None).is_err());
    Ok(())
}

/// 4A5E05、9459A1 的注销正文严格为两个小端字。
#[test]
fn remove_only_one_object() -> Result<()> {
    let p = ObjectMessage::Destroy([passive_network(2), 0x1234]);
    let mut m = p.message()?;
    assert_eq!(
        (m.kind, m.opcode, m.body.as_slice()),
        (2, 0x17, &[2, 0xf0, 0x34, 0x12][..])
    );
    assert_eq!(
        ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None)?,
        Some(p)
    );
    m.body.push(0);
    assert!(ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None).is_err());
    m.body.truncate(3);
    assert!(ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None).is_err());
    Ok(())
}
