//! 正式副本内的油迹地火和爆炸由受体判交。每个终端只发送自己控制的受体。
use super::*;
use crate::dungeon::{equipment::tests::party_room, throw_item_test::kuran};
use dnf_game::passive_object::ObjectDefinition;
use dnf_protocol::{
    party::Party,
    peer::{HIT, ObjectDirection, StationaryObjectPacket, passive_network},
};

/// 两端都从 50750 的真实子对象接收入口指定同一种抽样结果，随后恢复各自的对象控制权。
fn install(
    room: &mut DungeonScene,
    local: &mut ActiveCharacter,
    assets: &Assets,
    apc: bool,
    index: u16,
) -> Result<[u16; 2]> {
    let now = local.player.runtime.resources.now_ms;
    let [x, y, _] = room.combat.battle.monsters[0].position();
    room.world.traps = None;
    let battle = &mut room.combat.battle;
    battle.apcs.push(kuran(assets, local, [x, y])?);
    battle.install_control(
        local.actor_id,
        Some(Party {
            id: 1,
            title: 0,
            capacity: 2,
            members: [Some(9), Some(10), None, None],
            leader: 0,
        }),
        now,
    );
    let ku = &mut battle.apcs[0];
    for player in [
        &mut local.player,
        &mut room.others[0].active.player,
        &mut ku.player,
    ] {
        // 从实际入场动作开始，包含新建 APC 在内的三个受体都先推进首帧。
        player.place_in_room(room.entry.room().unwrap(), now, [x, y])?;
        let r = &mut player.runtime;
        r.resources.now_ms = now;
        r.damage.clock = || 0;
        r.attributes.set_base("[stuck resistance]", -100000)?;
    }
    battle.monsters[0].animation.advance(now)?;
    let source = if apc {
        &mut ku.player
    } else if local.actor_id == 10 {
        &mut local.player
    } else {
        &mut room.others[0].active.player
    };
    let owner = source.runtime.network_identity.unwrap();
    let network = passive_network(u8::from(!apc));
    let world = &mut source.objects;
    world.install_scene(owner, true, [].into());
    world.create_stationary(
        ObjectDefinition::load(&assets.pvf, 50750)?.into(),
        [x, y, 0],
        true,
        0,
        now,
        (network, Some(201)),
    )?;
    let packet = StationaryObjectPacket {
        owner: Some([network, 201]),
        identity: [network, 202],
        index,
        parameter: if index == 40002 { 50 } else { 5 },
        position: [x as i16, y as i16, 0],
        direction: ObjectDirection::Right,
        data: [],
    };
    assert!(world.receive_child(&assets.pvf, &packet, now)?);
    world.receive_destroy(packet.owner.unwrap())?;
    world.install_scene(owner, !source.runtime.controlling, [].into());
    world.advance(now, source.runtime.position(), true)?;
    let child = world.instances.last().unwrap();
    assert!(child.target_controlled_field() && child.device_attack());
    assert_eq!(child.candidate().team, Some(201));
    assert!(
        child.character_contact(&source.runtime).is_some(),
        "{index} {owner:?}"
    );
    room.outgoing.clear();
    Ok(packet.identity)
}

/// 同帧重复判交不再发包。怪物和 APC 由房主控制，非房主角色单独报告自身接触。
fn contacts(scene: &mut DungeonScene, active: &mut ActiveCharacter) -> Result<Vec<HitPacket>> {
    for _ in 0..2 {
        scene.attack_dungeon_fields(active)?;
    }
    let mut hits = std::mem::take(&mut scene.combat.battle.hits);
    for msg in std::mem::take(&mut scene.outgoing) {
        if msg.opcode == HIT {
            hits.push(HitPacket::decode_body(&msg.body)?);
        }
    }
    Ok(hits)
}

/// 受体既包括投手自己，也包括同位置的怪物、另一角色和 APC。旁观端拒收错误控制者和重复命中。
#[test]
fn throw_oil_field_contacts() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for (apc, index) in [(true, 40003), (false, 40006), (true, 40002)] {
        let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
        let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
        let id = install(&mut host, &mut local, &assets, apc, index)?;
        assert_eq!(id, install(&mut peer, &mut other, &assets, apc, index)?);
        let monster_hp = host.combat.battle.monsters[0].hp;
        let initial = [
            &local.player,
            &other.player,
            &host.combat.battle.apcs[0].player,
        ]
        .map(|p| p.runtime.hp.value);
        let from_host = contacts(&mut host, &mut local)?;
        let from_peer = contacts(&mut peer, &mut other)?;
        assert_eq!(from_host.len(), 3, "{index} {from_host:?}");
        assert_eq!(from_peer.len(), 1, "{index} {from_peer:?}");
        assert!(from_host.iter().chain(&from_peer).all(|hit| !hit.stuck));
        for target in [
            local.player.runtime.network_identity.unwrap(),
            host.combat.battle.monsters[0].identity(),
            host.combat.battle.apcs[0].identity(),
        ] {
            assert!(
                from_host
                    .iter()
                    .any(|h| h.attacker == id && h.target == target)
            );
        }
        assert_eq!(from_peer[0].attacker, id);
        assert_eq!(
            from_peer[0].target,
            other.player.runtime.network_identity.unwrap()
        );
        for (scene, actor, sender, hits) in [
            (&mut peer, &mut other, 9, from_host),
            (&mut host, &mut local, 10, from_peer),
        ] {
            for hit in hits {
                let mut wrong = hit.clone();
                wrong.target = actor.player.runtime.network_identity.unwrap();
                assert!(!scene.receive(
                    sender,
                    ObjectMessage::Hit(wrong).message()?,
                    actor,
                    &assets.pvf
                )?);
                let msg = ObjectMessage::Hit(hit.clone()).message()?;
                assert!(
                    scene.receive(sender, msg.clone(), actor, &assets.pvf)?,
                    "{index} {hit:?}"
                );
                assert!(!scene.receive(sender, msg, actor, &assets.pvf)?);
            }
        }
        for (p, hp) in [
            &mut local.player,
            &mut other.player,
            &mut host.combat.battle.apcs[0].player,
        ]
        .into_iter()
        .zip(initial)
        {
            // [burn] 交付后先保留当帧 HP，经过原一秒计时才完成扣血。爆炸是直接扣血。
            if index != 40002 {
                assert_eq!(p.runtime.hp.value, hp);
                p.update(p.runtime.resources.now_ms + 1000, &Default::default(), None)?;
            }
            assert!(
                p.runtime.hp.value < hp,
                "{index} {:?} {hp}",
                p.runtime.network_identity
            );
        }
        // 怪物由房主的战斗更新交付累计伤害，旁观端仅回放 13h。
        if index != 40002 {
            assert_eq!(host.combat.battle.monsters[0].hp, monster_hp);
            let now = local.player.runtime.resources.now_ms;
            host.combat.battle.update(
                &mut local.player,
                host.world.collision_map(),
                now,
                &[&host.others[0].active.player],
            )?;
        }
        assert!(host.combat.battle.monsters[0].hp < monster_hp, "{index}");
        assert_eq!(peer.combat.battle.monsters[0].hp, monster_hp);
    }
    Ok(())
}
