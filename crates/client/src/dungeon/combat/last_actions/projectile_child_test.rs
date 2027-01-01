//! 客户端 15h 按父来源和附加区分派，怪物可以与职业技能共用爆炸模板。
use super::*;
use crate::dungeon::equipment::tests::{party_room, transfer};
use dnf_game::passive_object::ObjectDefinition;
use dnf_protocol::peer::{BehaviorPacket, StationaryObjectPacket, passive_network};

/// 在观察席直接装入父弹，单独检查 33h 登记和 15h 分流。投射与实际扣血由游戏层双席回放覆盖。
#[test]
fn monster_dorian_explosion_dispatch() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut peer, mut active) = party_room(&mut assets, 10, 0)?;
    let parent = [passive_network(0), 153];
    let id = [passive_network(0), 154];
    let world = &mut peer.combat.battle.monsters[0].objects;
    world.install_map_control([].into(), true);
    world.create_stationary(
        ObjectDefinition::load(&assets.pvf, 8332)?.into(),
        [302, 257, 89],
        true,
        40,
        100,
        (parent[0], Some(parent[1])),
    )?;
    let behavior = BehaviorPacket {
        source: parent,
        action: world.instances[0].action_pair()?,
        trigger: 0,
        behavior: 0,
        targets: vec![parent],
    };
    let packet = StationaryObjectPacket {
        owner: Some(parent),
        identity: id,
        index: 22239,
        parameter: 60,
        direction: true.into(),
        position: [302, 257, 60],
        data: [],
    };
    assert!(!peer.receive(9, packet.message(), &mut active, &assets.pvf)?);
    let mut bad = packet.clone();
    bad.parameter += 1;
    for (msg, expected) in transfer(
        0,
        vec![
            behavior.message()?,
            bad.message(),
            packet.message(),
            packet.message(),
        ],
    )?
    .into_iter()
    .zip([true, false, true, false])
    {
        assert_eq!(
            peer.receive(9, msg.clone(), &mut active, &assets.pvf)?,
            expected,
            "{msg:?}"
        );
    }
    let children = peer.combat.battle.monsters[0]
        .objects
        .instances
        .iter()
        .filter(|o| o.local_identity() == id)
        .collect::<Vec<_>>();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].definition.index, 22239);
    Ok(())
}
