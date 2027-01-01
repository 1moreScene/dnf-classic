//! 原版宠物命令、实例通知及独立的对象网络域。
use dnf_protocol::{creature::*, peer::*, player::PlayerData};

#[test]
/// 改名卡的字节限制与 GBK 解码独立于通用聊天正文。
fn command_wire() -> anyhow::Result<()> {
    for (op, command, expected) in [
        (105, Command::Hatch { slot: 139 }, vec![7, 139, 0]),
        (47, Command::UseStackable { slot: 237 }, vec![237, 0, 7, 4, 3, 2, 1]),
        (
            103,
            Command::Rename {
                slot: 189,
                name: "宠".into(),
            },
            vec![189, 0, 7, 2, 0, 0, 0, 0xb3, 0xe8],
        ),
        (
            103,
            Command::Rename {
                slot: 190,
                name: "".into(),
            },
            vec![190, 0, 7, 0, 0, 0, 0],
        ),
    ] {
        let (opcode, body) = command.packet(0x01020304)?;
        assert_eq!((opcode, &body), (op, &expected));
        assert_eq!(
            Command::parse(op, &body)?,
            (command, (op == 47).then_some(0x01020304))
        );
        for end in 0..body.len() {
            assert!(Command::parse(op, &body[..end]).is_err());
        }
    }
    for (op, body) in [
        (105, vec![7, 140, 0]),
        (105, vec![0, 1, 0]),
        (105, vec![7, 0, 0, 1]),
        (47, vec![188, 0, 7, 0, 0, 0, 0]),
        (47, vec![238, 0, 7, 0, 0, 0, 0]),
        (103, vec![189, 0, 7, 1, 0, 0, 0, 0]),
    ] {
        assert!(Command::parse(op, &body).is_err());
    }
    assert!(encoded_name("一二三四五六").is_ok());
    assert!(encoded_name("一二三四五六七").is_err());
    Ok(())
}

#[test]
/// 截断的列表不能覆盖已有数据，饱食度只变更指定实例。
fn instance_notifications() -> anyhow::Result<()> {
    let mut data = PlayerData::default();
    let row = Record {
        uid: 1,
        stomach: 0,
        experience: 171,
        level: 15,
        name: "毛".into(),
        no_charge: false,
    };
    let mut other = row.clone();
    other.uid = 2;
    other.no_charge = true;
    let body = list_body(&[row.clone(), other.clone()])?;
    assert!(list_body(&[row.clone(), row.clone()]).is_err());
    assert!(data.receive(CREATURE_ITEM_LIST, &body)?);
    for end in 0..body.len() {
        assert!(data.receive(CREATURE_ITEM_LIST, &body[..end]).is_err());
        assert_eq!(data.creatures[&1], row);
    }
    assert!(!data.creatures[&1].alive());
    assert!(data.creatures[&2].alive());
    assert!(data.receive(CREATURE_STATE, &[1, 0, 0, 0, 30, 0, 0, 0])?);
    assert_eq!(data.creatures[&1].stomach, 30);
    assert_eq!(data.creatures[&2], other);
    assert!(!data.receive(CREATURE_STATE, &[3, 0, 0, 0, 30, 0, 0, 0])?);
    assert!(data.receive(CREATURE_ITEM_LIST, &[0])?);
    assert!(data.creatures.is_empty());
    Ok(())
}

#[test]
/// 4DA03E 和 4E5255 在角色编号相同的不同网络域中登记宠物。
fn creature_control() -> anyhow::Result<()> {
    let p = SetStatePacket {
        network_id: CREATURE_NETWORK,
        object_id: 11,
        state: 4,
        arguments: vec![],
    };
    let frame = p.encode_body()?;
    assert_eq!(&frame[..5], &[0x81, 0, 11, 0, 4]);
    let mut p = SetStatePacket::decode_body(&frame)?;
    assert!(p.creature_owner(11, Some([0x111, 11])));
    assert!(!p.creature_owner(22, Some([0x111, 11])));
    assert!(!p.creature_owner(11, Some([0x111, 22])));
    assert!(!p.creature_owner(11, None));
    p.network_id = 0x111;
    assert!(!p.creature_owner(11, Some([0x111, 11])));
    Ok(())
}
