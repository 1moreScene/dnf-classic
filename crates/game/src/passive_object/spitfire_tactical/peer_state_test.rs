//! 05h 在接收攻击、重复通知及对象退场时只认领命中后登记的同一实例。
use super::*;
use dnf_protocol::peer::{
    APC_NETWORK, ObjectDirection, ObjectMessage, SetStatePacket, SpitfireObject, passive_network,
};

/// 与 c4_character_direct_then_area 使用相同的源对象和受体数据，经过实际按席分派入口。
#[test]
fn c4_peer_state_must_match_attached_instance() -> Result<()> {
    let pvf = crate::test_archive()?;
    let index = SpitfireObject::C4Remote as u16;
    let def = Arc::new(ObjectDefinition::load(&pvf, index.into())?);
    let owner = [APC_NETWORK, 11];
    let target = [APC_NETWORK, 22];
    let id = [passive_network(1), 7];
    let mut peer = ObjectWorld::default();
    peer.install_scene(owner, true, [].into());
    let header = StationaryObjectPacket {
        index,
        identity: id,
        owner: Some(owner),
        parameter: 543,
        position: [333, 301, 68],
        direction: ObjectDirection::Left,
        data: [],
    };
    let data = [target[1], target[0], 127, 52, 31].map(u16::to_le_bytes).concat();
    peer.spawn_skill_stationary(def, header, data, 15, false)?;
    peer.instances[0].attach_c4(Key::Character(target), [333, 300, 0])?;
    let message = |state, arguments| {
        ObjectMessage::State(SetStatePacket {
            network_id: id[0],
            object_id: id[1],
            state,
            arguments,
        })
    };
    // 扔掉错席、空参、负延迟、其他类型的定点参数及普通动作，不能据此解除减速。
    assert!(!peer.receive_instance(0, message(3, vec![0]), 31, None)?);
    for invalid in [
        message(3, vec![]),
        message(3, vec![-1]),
        message(3, vec![333, 301, 68]),
        message(0, vec![]),
    ] {
        assert!(!peer.receive_instance(1, invalid, 31, None)?);
        assert_eq!(peer.instances[0].c4_target(), Some(target));
        assert!(peer.has_attached_slow());
    }
    assert!(peer.receive_instance(1, message(3, vec![0]), 31, None)?);
    assert!(!peer.has_attached_slow());
    assert!(!peer.receive_instance(1, message(3, vec![0]), 31, None)?);
    assert!(peer.receive_instance(1, ObjectMessage::Destroy(id), 32, None)?);
    assert!(!peer.receive_instance(1, message(3, vec![0]), 33, None)?);
    assert!(peer.take_messages().is_empty());
    Ok(())
}
