//! 第一、第二脊椎的真实普通 MAP 行和目标控制命中入口。
use super::*;

/// 先按普通攻击体判交，同帧应消费触发器，无论概率抽取是否成功。
#[test]
fn spine_trigger_rooms() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (dungeon, map, id, expected) in [
        (25, 3805, 1032, 2),
        (26, 4009, 1027, 7),
        (26, 4019, 1027, 5),
    ] {
        let (mut scene, mut active) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (4, dungeon))?;
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        let now = active.player.runtime.resources.now_ms;
        scene
            .world
            .advance_traps(&assets.pvf, now, [].into(), false, None)?;
        let world = &scene
            .world
            .traps
            .as_ref()
            .context("missing MAP devices")?
            .world;
        let objects: Vec<_> = world
            .instances
            .iter()
            .filter(|o| o.definition.index == id)
            .collect();
        assert_eq!(objects.len(), expected);
        let o = objects[0];
        assert!(o.device_attack() && o.target_controlled_field());
        let key = o.local_identity();
        let r = &mut active.player.runtime;
        r.controlling = true;
        for (axis, value) in r.physics.axes.iter_mut().zip(o.position()) {
            axis.position = value as f32;
        }
        assert!(o.character_contact(r).is_some());
        scene.attack_dungeon_fields(&mut active)?;
        scene.finish_device_contacts(&mut active, &assets.pvf)?;
        let world = &scene.world.traps.as_ref().unwrap().world;
        assert!(
            !world
                .instances
                .iter()
                .any(|o| o.local_identity() == key && !o.dead),
            "MAP {map}"
        );
    }
    Ok(())
}

/// 4004 的角色物件和怪物复制物从不同席位经过同一个场景接收入口。晚到的 15h 不依赖光球仍在场。
#[test]
fn spine_wisp_scene() -> Result<()> {
    use crate::dungeon::equipment::tests::{party_room, transfer};
    use dnf_game::{
        character::{StateRequest, state::CharacterState},
        jobs::player::PlayerCharacter,
    };
    use dnf_protocol::{
        party::Party,
        peer::{CREATE_PASSIVE_OBJECT, PassiveObjectHeader},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
    let group = Party {
        id: 1,
        title: 0,
        capacity: 2,
        members: [Some(9), Some(10), None, None],
        leader: 0,
    };
    let now = local.player.runtime.resources.now_ms;
    for (scene, actor) in [(&mut host, 9), (&mut peer, 10)] {
        let (source, _) = expeller_test::setup(&mut assets, &maps, 4004, 0, 603)?;
        scene.world = source.world;
        scene.combat = source.combat;
        scene
            .combat
            .battle
            .install_control(actor, Some(group.clone()), 0);
    }
    let [x, y, _] = host.combat.battle.monsters[0].position();
    for (a, observer) in [(&mut other, false), (&mut host.others[0].active, true)] {
        a.player = PlayerCharacter::load_job(
            &assets.pvf,
            3,
            [(x - 90) as f32, y as f32, 0.],
            4,
            0,
            60,
            1,
        )?;
        let p = &mut a.player;
        p.runtime.network_identity = Some([0x111, 10]);
        p.runtime.controlling = !observer;
        p.install_skills(&assets.pvf, &[[17, 1]])?;
        p.objects
            .install_scene([0x111, 10], observer, std::sync::Arc::from([]));
        p.runtime.resources.now_ms = now;
    }
    for args in [
        vec![0, 0, 17, 0, 600, 2, 4, 4, 1000, 1000, -1, 800],
        vec![1, 800],
    ] {
        other.player.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: args,
            priority: 1,
            sent: true,
        })?;
    }
    let mut out = vec![];
    other.player.objects.publish_creations(1, &mut out)?;
    for m in transfer(1, out)? {
        use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
        let mut packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&m.body)?;
        assert_eq!(packet.data.len(), 2);
        packet.data = u16::MAX.to_le_bytes().to_vec();
        let mut bad = m.clone();
        bad.body = packet.encode_particle()?;
        assert!(!host.receive(10, bad, &mut local, &assets.pvf)?);
        assert!(host.receive(10, m.clone(), &mut local, &assets.pvf)?);
        assert!(!host.receive(10, m, &mut local, &assets.pvf)?);
    }
    assert_eq!(host.others[0].active.player.objects.instances.len(), 3);
    host.combat.battle.update(
        &mut local.player,
        host.world.collision_map(),
        now,
        &[&host.others[0].active.player],
    )?;
    let mut out = vec![];
    host.combat
        .battle
        .collect_peer([0x111, 9], host.combat.position, now, &mut out)?;
    other.player.objects.instances.clear();
    let mut accepted = 0;
    for m in transfer(0, out)? {
        if m.opcode != CREATE_PASSIVE_OBJECT {
            continue;
        }
        let header = PassiveObjectHeader::decode(&m.body)?;
        assert_eq!(header.index, 23010);
        assert_eq!(
            header.owner,
            Some(host.combat.battle.monsters[0].identity())
        );
        assert!(peer.receive(9, m.clone(), &mut other, &assets.pvf)?);
        assert!(!peer.receive(9, m, &mut other, &assets.pvf)?);
        let received = &peer.combat.battle.monsters[0].objects.instances;
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].network_identity(), Some(header.identity));
        assert!(!received[0].isMyControlObject());
        accepted += 1;
    }
    assert_eq!(accepted, 1);
    Ok(())
}
