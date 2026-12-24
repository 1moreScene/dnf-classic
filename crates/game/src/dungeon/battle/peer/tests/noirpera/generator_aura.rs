//! 30503 的真实 World/Battle 范围扫描与角色、APC、怪物公共异常消费者。
use super::*;
use crate::{
    character::active_status::{ActiveStatus, ActiveStatusSource},
    passive_object::{ObjectDefinition, ObjectSpawn},
};
use dnf_protocol::peer::{ActiveStatusPacket, passive_network};

/// 正式诺伊佩拉地图、CNAdor来源、原Patlabor APC与友方民兵共同参与实际场景库存。
pub(super) fn aura_fixture() -> Result<(Archive, Room, Battle, PlayerCharacter)> {
    let (pvf, room, mut battle, group) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut mobs = Vec::new();
    for (index, uid, position, hostile) in [
        (610, 10000, [500, 300, 0], true),
        (61003, 10001, [550, 300, 0], false),
    ] {
        let info = MapMonster {
            monster_index: index,
            monster_unique_id: uid,
            ..battle.monsters[0].info.clone()
        };
        let data = Arc::new(Template::load(
            &pvf,
            &Doc::paths(&pvf)?,
            &info,
            &maps.monster_tables,
            &maps.monster_resources,
            Origin::Map(room.monster_difficulty, 0),
        )?);
        // 43E3E0允许活动怪物切队伍；spawn(false)表示地图装饰，不能冒充可受击的友方怪物。
        let mut m = Monster::spawn(data, info, position, true, 0)?;
        if !hostile {
            m.team = 0;
        }
        m.next_attack = i32::MAX;
        m.set_master(Some(11), 0);
        m.hp = 100000;
        mobs.push(m);
    }
    battle.monsters = mobs;
    battle.apcs.clear();
    battle.install_control(11, Some(group), 0);
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let scripts = Arc::new(crate::ai_character::Scripts::load(
        &pvf,
        &values,
        "aicharacter/_weresist/fighter/patlabor/body.aic",
        0,
    )?);
    let info = MapMonster {
        monster_index: 5609,
        monster_unique_id: 10002,
        monster_level: scripts.character.profile.identity.level,
        monster_type: 5,
        prefix: 0,
        list_index: 0,
        is_box_monster: 0,
        box_index: 0,
    };
    let mut apc = crate::dungeon::battle::apc::Apc::from_scripts(
        &pvf,
        &dnf_pvf::equipment::Catalog::load_runtime(&pvf)?,
        &crate::character::equipment::EquipmentRules::load(&pvf)?,
        scripts,
        info,
        [600, 300, 0],
        0,
        0,
    )?;
    apc.control(11, 11);
    apc.player.runtime.hp.value = 100000;
    battle.apcs.push(apc);
    let mut player = actor(&pvf, 11, [650, 300, 0])?;
    player.runtime.hp.value = 100000;
    player.update(0, &Default::default(), Some(&room.collision))?;
    let owner = battle.monsters[0].identity();
    let stats = battle.monsters[0].attack_values();
    let master = battle.monsters[0].instance_candidate().key;
    let world = &mut battle.monsters[0].objects;
    world.stationary_with_binding(
        ObjectSpawn {
            definition: Arc::new(ObjectDefinition::load(&pvf, 30503)?),
            level: 0,
            master: Some(master),
        },
        [500, 300, 0],
        true,
        0,
        Some((passive_network(0), Some(40))),
    )?;
    let object = world.instances.last_mut().unwrap();
    object.inherit_monster(&stats);
    object.set_monster_creator(owner);
    Ok((pvf, room, battle, player))
}

/// 原CPU四整数参数通过正式30503和实际Battle分派进入三类受体，不生成进入0E。
#[test]
fn noirpera_generator_aura_actual_targets() -> Result<()> {
    let (pvf, room, mut battle, mut player) = aura_fixture()?;
    battle.update(&mut player, &room.collision, 1, &[])?;
    let object = battle.monsters[0]
        .objects
        .instances
        .iter()
        .find(|o| o.definition.index == 30503)
        .context("generator removed before aura scan")?;
    let source = object.peer_id;
    let mut rows = Vec::new();
    for r in [&mut player.runtime, &mut battle.apcs[0].player.runtime] {
        assert!(r.has_active_status(ActiveStatus::Burn));
        let slot = &r.resources.statuses.get(ActiveStatus::Burn).instances[0];
        assert_eq!((slot.level, slot.duration), (7, 86400000));
        assert_eq!(slot.parameters, [8640000, 1, 0, 3000]);
        assert_eq!(slot.source.identity, source);
        assert!(
            r.resources.statuses.outgoing.is_empty(),
            "+42C direct install sent 0E"
        );
        let position = r.position();
        let height = r.height;
        let mut particles = crate::particle_scene::ParticleScene::default();
        r.resources
            .statuses
            .advance_visuals(&pvf, &mut particles, position, height, 1)?;
        assert!(
            r.resources
                .statuses
                .layers()
                .any(|l| l.owner == Some(ActiveStatus::Burn))
        );
        let before = r.hp.value;
        r.resources.now_ms = 1001;
        r.update_active_statuses()?;
        assert!(
            r.hp.value < before,
            "actual character/APC Burn did not request HP"
        );
        rows.push(before - r.hp.value);
    }
    let m = &mut battle.monsters[1];
    assert!(m.statuses.as_ref().unwrap().has(ActiveStatus::Burn));
    assert!(m.statuses.as_ref().unwrap().outgoing.is_empty());
    let before = m.hp;
    m.advance_equipment(1001, true)?;
    assert!(m.hp < before, "actual monster Burn did not assign HP");
    rows.push(before - m.hp);
    assert!(rows.iter().all(|n| *n > 0));
    Ok(())
}

/// 未到250毫秒不复查距离；到期退出向受体控制席发解除0E，销毁来源立即撤销全部成员。
#[test]
fn noirpera_generator_aura_leave_and_remove() -> Result<()> {
    let (_, room, mut battle, mut player) = aura_fixture()?;
    battle.update(&mut player, &room.collision, 1, &[])?;
    player.runtime.physics.axes[0].position = 900.;
    battle.update(&mut player, &room.collision, 250, &[])?;
    assert!(player.runtime.has_active_status(ActiveStatus::Burn));
    battle.update(&mut player, &room.collision, 251, &[])?;
    assert!(!player.runtime.has_active_status(ActiveStatus::Burn));
    let p = player
        .runtime
        .resources
        .statuses
        .outgoing
        .last()
        .context("no leave 0E")?;
    assert_eq!((p.status, p.level, p.duration), (9, 0, 0));
    assert_eq!(p.source, None);
    assert_eq!(p.parent, None);
    let count = player.runtime.resources.statuses.outgoing.len();
    battle.update(&mut player, &room.collision, 252, &[])?;
    assert_eq!(player.runtime.resources.statuses.outgoing.len(), count);
    battle.apcs[0].player.runtime.hp.dead = true;
    let o = battle.monsters[0]
        .objects
        .instances
        .iter_mut()
        .find(|o| o.definition.index == 30503)
        .unwrap();
    o.destroy()?;
    battle.monsters[0]
        .objects
        .advance(253, [500, 300, 0], true)?;
    battle.resolve_native_target_commands(&mut player, &room.collision, 253)?;
    assert!(
        !battle.apcs[0]
            .player
            .runtime
            .has_active_status(ActiveStatus::Burn)
    );
    assert!(
        !battle.monsters[1]
            .statuses
            .as_ref()
            .unwrap()
            .has(ActiveStatus::Burn)
    );
    assert!(
        battle.apcs[0]
            .player
            .runtime
            .resources
            .statuses
            .outgoing
            .iter()
            .any(|p| p.status == 9 && p.level == 0)
    );
    assert!(
        battle.monsters[1]
            .statuses
            .as_ref()
            .unwrap()
            .outgoing
            .iter()
            .any(|p| p.status == 9 && p.level == 0)
    );
    Ok(())
}

/// 原4BF9E0即使旧槽为空也发0E；非控制端接收只执行+42C，不能回发造成循环。
#[test]
fn noirpera_generator_aura_status_request_peer() -> Result<()> {
    let (pvf, _, _, mut actor) = aura_fixture()?;
    let mut copy = super::super::actor(&pvf, 11, [650, 300, 0])?;
    copy.runtime.controlling = false;
    let empty = crate::attack::AttackActiveStatus {
        status: 9,
        ..Default::default()
    };
    for _ in 0..2 {
        assert!(
            !actor
                .runtime
                .request_active_status(&empty, Default::default())?
        );
    }
    actor.runtime.hp.dead = true;
    assert!(
        !actor
            .runtime
            .request_active_status(&empty, Default::default())?
    );
    assert_eq!(actor.runtime.resources.statuses.outgoing.len(), 3);
    copy.runtime.hp.dead = true;
    for outgoing in &actor.runtime.resources.statuses.outgoing {
        let wire = transfer(0, vec![outgoing.message()?])?;
        let packet = ActiveStatusPacket::decode_body(&wire[0].body)?;
        assert!(
            !copy
                .runtime
                .receive_active_status(&packet, ActiveStatusSource::default())?
        );
        assert!(copy.runtime.resources.statuses.outgoing.is_empty());
    }
    let template = actor.runtime.resources.statuses.empty_like();
    let mut states = template.empty_like();
    for _ in 0..2 {
        assert!(!states.request_monster_status(
            [0x211, 10001],
            ActiveStatus::Burn,
            &empty,
            Default::default(),
            0
        )?);
    }
    assert_eq!(states.outgoing.len(), 2);
    Ok(())
}

/// 两席各自控制玩家并保留队友副本：进入均本地直接安装，扣血只在受体控制席，退出0E经NUDP解除副本。
#[test]
fn noirpera_generator_aura_cross_control() -> Result<()> {
    let (pvf, room, mut host, mut local) = aura_fixture()?;
    let (_, _, mut peer, _) = aura_fixture()?;
    let (_, _, _, group) = placement_fixture(7106, 0, 58)?;
    peer.install_control(22, Some(group), 0);
    for m in &mut peer.monsters {
        m.set_master(Some(11), 0);
        for o in &mut m.objects.instances {
            o.receive_projectile(o.local_identity());
        }
    }
    peer.apcs[0].control(11, 22);
    let mut remote = super::super::actor(&pvf, 22, [700, 300, 0])?;
    let mut local_copy = super::super::actor(&pvf, 11, [650, 300, 0])?;
    let mut remote_copy = super::super::actor(&pvf, 22, [700, 300, 0])?;
    for copy in [&mut local_copy, &mut remote_copy] {
        copy.runtime.controlling = false;
        copy.objects.remote = true;
    }
    for p in [&mut remote, &mut local_copy, &mut remote_copy] {
        p.update(0, &Default::default(), Some(&room.collision))?;
    }
    host.update(&mut local, &room.collision, 1, &[&remote_copy])?;
    host.apply_native_actor_commands(&mut remote_copy, &room.collision)?;
    peer.update(&mut remote, &room.collision, 1, &[&local_copy])?;
    peer.apply_native_actor_commands(&mut local_copy, &room.collision)?;
    for p in [&mut local, &mut remote, &mut local_copy, &mut remote_copy] {
        let r = &mut p.runtime;
        assert_eq!(
            r.resources.statuses.get(ActiveStatus::Burn).instances[0].duration,
            86400000
        );
        assert!(r.resources.statuses.outgoing.is_empty());
        let before = r.hp.value;
        r.resources.now_ms = 1001;
        r.update_active_statuses()?;
        assert_eq!(r.hp.value < before, r.controlling, "Burn control ownership");
        r.physics.axes[0].position = 900.;
    }
    host.update(&mut local, &room.collision, 1002, &[&remote_copy])?;
    host.apply_native_actor_commands(&mut remote_copy, &room.collision)?;
    peer.update(&mut remote, &room.collision, 1002, &[&local_copy])?;
    peer.apply_native_actor_commands(&mut local_copy, &room.collision)?;
    assert!(!local.runtime.has_active_status(ActiveStatus::Burn));
    assert!(!remote.runtime.has_active_status(ActiveStatus::Burn));
    for (seat, controlled, copy) in [
        (0, &mut local, &mut local_copy),
        (1, &mut remote, &mut remote_copy),
    ] {
        let packets = std::mem::take(&mut controlled.runtime.resources.statuses.outgoing);
        assert_eq!(packets.len(), 1);
        let messages = packets
            .into_iter()
            .map(|p| p.message())
            .collect::<Result<Vec<_>>>()?;
        for message in transfer(seat, messages)? {
            let p = ActiveStatusPacket::decode_body(&message.body)?;
            copy.runtime.receive_active_status(&p, Default::default())?;
        }
        assert!(!copy.runtime.has_active_status(ActiveStatus::Burn));
        assert!(copy.runtime.resources.statuses.outgoing.is_empty());
    }
    Ok(())
}
