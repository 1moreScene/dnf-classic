//! 洛兰一只真实怪物，发射者为 22，目标控制者为 11，13、14 与 05 各自按原正文重放。
use super::*;
use crate::{character::StateRequest, collision::CollisionBox, jobs::gunner::GunnerState};

/// 在状态入口安装一次觉醒。66 改成确定触发，用来验证两套角色的命中判定与 HP 请求独立。
fn gunner(a: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, [180., 60., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some([0x111, 22]);
    p.runtime.controlling = !remote;
    p.objects.install_scene([0x111, 22], remote, [].into());
    p.install_skills(a, &[[64, 1], [66, 1]])?;
    let d = &mut p
        .runtime
        .skills
        .skills
        .get_mut(&66)
        .unwrap()
        .data
        .level_info;
    d[0][0] = 1_000_000;
    d[7][0] = 1000;
    p.update(0, &Default::default(), None)?;
    for (state, arg) in [(GunnerState::Desperado, 0), (GunnerState::WalkShoot, 64)] {
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(state),
            arguments: vec![arg],
            sent: true,
            priority: 0,
        })?;
    }
    p.update(10, &Default::default(), None)?;
    Ok(p)
}

/// 435152 只有末位领主的 127 才提前解除本轮目标，05 仍由受体控制席提交，重复 127 不触发两次爆裂。
#[test]
fn gunner_ranger_awakening_boss_checked() -> Result<()> {
    let (a, _, mut room, group) = fixture()?;
    let mut p = gunner(&a, true)?;
    room.monsters[0].info.monster_type = 3;
    room.install_control(11, Some(group), 0);
    let m = &mut room.monsters[0];
    let uid = m.identity()[1];
    let bullet = [0x21, 1];
    m.note_desperado(p.gunner_actions.desperado.as_ref().unwrap().targets().unwrap(), bullet);
    m.hp = 0;
    m.record_lethal_hit(Some(22));
    assert!(m.hold_desperado(bullet, 10)?);
    assert!(m.needs_boss_check() && !m.death_ready());
    m.dummy_boss = true;
    assert_eq!(
        m.receive_desperado(4, &[4, 0, 0, 300, 100], 20)?,
        Some(false)
    );
    m.dummy_boss = false;
    room.boss_checked(uid, false)?;
    room.monsters[0].update_desperado(true, 20)?;
    assert_eq!(room.monsters[0].state, State::Held);
    room.boss_checked(uid, true)?;
    room.boss_checked(uid, true)?;
    p.update(30, &Default::default(), None)?;
    let m = &mut room.monsters[0];
    m.update_desperado(false, 30)?;
    assert_eq!(m.state, State::Held);
    m.update_desperado(true, 30)?;
    if m.data.down.is_some() && !m.data.has_last_action {
        assert_eq!(m.state, State::Damage);
        assert_eq!(m.state_packet().arguments, [4, 0, 0, 300, 100]);
    } else {
        assert_eq!(m.state, State::Down);
        assert_eq!(m.state_packet().arguments, [2]);
    }
    assert_eq!(m.killer, Some(22));
    assert_eq!(
        p.objects
            .effects
            .iter()
            .filter(|e| e.path.ends_with("/burst.ani"))
            .count(),
        1
    );
    Ok(())
}

/// 495018 按 0x111 生成 APC。真实两席重放 15、13、05、14，死亡后必须先受拘束，退出再通往落地。
#[test]
fn gunner_ranger_awakening_apc_death() -> Result<()> {
    use crate::{
        ai_character::Scripts, character::equipment::EquipmentRules,
        combat::character_hit::receive_attack_hit,
    };
    let (pvf, maps) = antberr_archive();
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(pvf)?;
    let rules = EquipmentRules::load(pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
    let scripts = Arc::new(Scripts::load(
        pvf,
        &values,
        "aicharacter/gunner/tmh_signalman/tmhsignalman.aic",
        0,
    )?);
    let (room, mut host, party) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
    let (_, mut peer, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
    let [x, y, _] = host.monsters[0].position();
    for b in [&mut host, &mut peer] {
        b.monsters.clear();
        b.apcs.clear();
        b.apcs.push(Apc::from_scripts(
            pvf,
            &catalog,
            &rules,
            scripts.clone(),
            MapMonster {
                prefix: 0,
                list_index: 0,
                monster_unique_id: 10000,
                monster_index: 10607,
                monster_level: 58,
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            },
            [x, y, 0],
            100,
            0,
        )?);
        b.apcs[0].player.update(0, &Default::default(), None)?;
        b.apcs[0].player.runtime.assign_hp(1, true);
    }
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    assert!(host.apcs[0].player.runtime.controlling);
    assert!(!peer.apcs[0].player.runtime.controlling);
    let (mut local, mut remote) = (gunner(pvf, false)?, gunner(pvf, true)?);
    let mut wire = Vec::new();
    local.objects.publish_creations(1, &mut wire)?;
    let msg = wire
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .unwrap();
    let packet = PassiveObjectPacket::decode_body(&msg.body)?;
    let bullet = packet.identity;
    remote.receive_passive(packet)?;
    let target = host.apcs[0].identity();
    let bounds = CollisionBox::from_bounds([x, y, 0, 1, 1, 1]);
    let hit =
        crate::global::network::SendHitObjectPacketWithNoStuck(&mut local, bullet, target, bounds);
    let hit = HitPacket::decode_body(&hit.encode_body())?;
    let mut report = None;
    for (battle, source) in [(&mut peer, &mut local), (&mut host, &mut remote)] {
        let i = source
            .objects
            .instances
            .iter()
            .position(|o| o.local_identity() == bullet)
            .unwrap();
        let mut o = source.objects.instances.remove(i);
        let victim = &mut battle.apcs[0].player;
        let result = receive_attack_hit(&hit, source, victim, &battle.rules, Some(&mut o))?;
        assert!(result.received);
        if victim.runtime.controlling {
            assert!(victim.runtime.held_desperado_actor());
            assert!(
                !receive_attack_hit(&hit, source, victim, &battle.rules, Some(&mut o))?.received
            );
            assert_eq!(victim.runtime.hp.value, 0);
            report = result.report;
        } else {
            assert!(result.report.is_none());
            assert_eq!(victim.runtime.hp.value, 1);
        }
    }
    let report = HpDamagePacket::decode_body(&report.unwrap().message().body)?;
    assert_eq!((report.hp, report.applied), (0, 1));
    let transfer_state =
        |host: &mut Battle, peer: &mut Battle, state: u8, args: &[i32]| -> Result<()> {
            assert_eq!(
                host.apcs[0].player.runtime.queue.unsent().unwrap().priority,
                3
            );
            let mut messages = Vec::new();
            host.apcs[0]
                .player
                .apply_state_notification(Some(&mut messages))?;
            assert_eq!(messages.len(), 1);
            let m = ObjectMessage::decode(&messages[0], [0; 2], [0x111, 11], |id| peer.motion(id))?
                .unwrap();
            let ObjectMessage::State(s) = &m else {
                panic!("missing APC 05")
            };
            assert_eq!((s.state, s.arguments.as_slice()), (state, args));
            assert!(peer.receive_object(11, m, &room.collision)?);
            Ok(())
        };
    transfer_state(&mut host, &mut peer, 9, &[0, 0, 1])?;
    assert!(!peer.receive_damage(22, report, &room.collision)?);
    assert!(peer.receive_damage(11, report, &room.collision)?);
    for scene in [&mut host, &mut peer] {
        let a = &mut scene.apcs[0];
        let r = &mut a.player.runtime;
        assert!(r.hp.dead && r.held_desperado_actor() && !r.damage_box_enabled);
        assert_eq!(r.action.state, CharacterState::Down);
        r.release_dead_hold();
        assert!(r.queue.pending.is_none());
        assert!(!a.death_finished(2000)?);
    }
    for source in [&mut local, &mut remote] {
        source.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            sent: true,
            priority: 0,
        })?;
        assert_eq!(
            source
                .objects
                .effects
                .iter()
                .filter(|e| e.path.ends_with("/burst.ani"))
                .count(),
            1
        );
    }
    for scene in [&mut host, &mut peer] {
        scene.apcs[0]
            .player
            .update(30, &Default::default(), Some(&room.collision))?;
    }
    assert!(peer.apcs[0].player.runtime.queue.pending.is_none());
    transfer_state(&mut host, &mut peer, 4, &[4, 0, 0, 300, 100])?;
    for scene in [&mut host, &mut peer] {
        let r = &scene.apcs[0].player.runtime;
        assert!(!r.held_desperado_actor() && r.hp.dead);
        assert_eq!(r.action.state, CharacterState::Damage);
    }
    Ok(())
}

/// 15 建立范围弹，13 的双方共用命中种子。14 才确认目标死亡，释放前不能进入 42 或把 HP 回滚。
#[test]
fn gunner_ranger_awakening_death_peer() -> Result<()> {
    let (a, room, mut host, group) = fixture()?;
    let (_, _, mut sender, other) = fixture()?;
    host.install_control(11, Some(group), 0);
    sender.install_control(22, Some(other), 0);
    let (mut local, mut remote) = (gunner(&a, false)?, gunner(&a, true)?);
    let mut wire = Vec::new();
    local.objects.publish_creations(1, &mut wire)?;
    let msg = wire
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .unwrap();
    let packet = PassiveObjectPacket::decode_body(&msg.body)?;
    let bullet = packet.identity;
    remote.receive_passive(packet)?;
    let m = &mut host.monsters[0];
    let before = m.hp;
    let target = m.identity();
    let [x, y, z] = m.position();
    let bounds = CollisionBox::from_bounds([x, y, z, 1, 1, 1]);
    let hit =
        crate::global::network::SendHitObjectPacketWithNoStuck(&mut local, bullet, target, bounds);
    let hit = HitPacket::decode_body(&hit.encode_body())?;
    let a = &mut sender.monsters[0];
    assert!(a.receive_attack(
        &mut local,
        &hit,
        false,
        &sender.rules,
        &mut sender.effects,
        None
    )?);
    // 14 之前还有另一枚 13 抵达。新接触不能抹去上一发归属，未致死的一发单独撤销。
    let other_bullet = [bullet[0], bullet[1].wrapping_add(1)];
    a.note_desperado(
        local.gunner_actions.desperado.as_ref().unwrap().targets().unwrap(),
        other_bullet,
    );
    assert!(!a.confirm_desperado(other_bullet, before, 10)?);
    assert_eq!(a.hp, before);
    assert!(a.take_damage_reports().is_empty());
    assert!(m.receive_attack(
        &mut remote,
        &hit,
        true,
        &host.rules,
        &mut host.effects,
        None
    )?);
    assert!(!m.receive_attack(
        &mut remote,
        &hit,
        true,
        &host.rules,
        &mut host.effects,
        None
    )?);
    assert_eq!((m.hp, m.killer), (0, Some(22)));
    let reports = m.take_damage_reports();
    assert_eq!(reports.len(), 1);
    let report = HpDamagePacket::decode_body(&reports[0].message().body)?;
    assert_eq!((report.hp, report.applied), (0, before));
    let state = m.state_packet();
    assert_eq!(
        (state.state, state.arguments.as_slice()),
        (9, &[0, 0, 1][..])
    );
    assert!(sender.receive_object(11, ObjectMessage::State(state), &room.collision)?);
    assert!(sender.receive_monster_damage(
        11,
        report,
        &room.collision,
        std::iter::once(&mut local),
        10
    )?);
    assert_eq!(sender.monsters[0].hp, 0);
    for actor in [&mut *m, &mut sender.monsters[0]] {
        assert!(actor.held_by_desperado() && actor.visible());
        actor.advance_death(5000, &mut vec![]);
        assert_eq!(actor.state, State::Held);
        assert!(!actor.death_ready());
        assert_eq!(actor.action_color().unwrap().0, [255, 0, 0, 100]);
    }
    remote.leave_room_objects(20)?;
    m.update_desperado(true, 20)?;
    assert_eq!(m.state, State::Down);
    let release = m.state_packet();
    assert_eq!((release.state, release.arguments.as_slice()), (5, &[2][..]));
    assert!(sender.receive_object(11, ObjectMessage::State(release), &room.collision)?);
    assert_eq!(sender.monsters[0].state, State::Down);
    assert!(!sender.monsters[0].held_by_desperado());
    assert!(sender.monsters[0].killer.is_none());
    m.advance_death(6000, &mut vec![]);
    assert!(m.death_ready());
    Ok(())
}

/// 7039E0 在已死亡受体上开放一次判交。真实 15 弹体在两席各产生一次特效，停留、伤害与贯穿都不变。
#[test]
fn gunner_ranger_awakening_display_contact() -> Result<()> {
    let (a, _, mut room, group) = fixture()?;
    room.install_control(11, Some(group), 0);
    let mut p = gunner(&a, false)?;
    let mut q = gunner(&a, true)?;
    let mut wire = Vec::new();
    p.objects.publish_creations(1, &mut wire)?;
    let msg = wire
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .unwrap();
    let packet = PassiveObjectPacket::decode_body(&msg.body)?;
    let id = packet.identity;
    q.receive_passive(packet)?;
    let m = &mut room.monsters[0];
    let hit_key = m.hit_key();
    let prev = [id[0], id[1].wrapping_sub(1)];
    m.note_desperado(p.gunner_actions.desperado.as_ref().unwrap().targets().unwrap(), prev);
    m.hp = 0;
    assert!(m.hold_desperado(prev, 10)?);
    let frame = m
        .animation
        .clip
        .frames
        .iter()
        .position(|f| !f.damage_boxes.is_empty() && matches!(f.damage_type, None | Some(0 | 1)))
        .context("no victim boxes")?;
    m.animation.seek_to_frame(frame as i32, 10)?;
    m.animation.advance(10)?;
    let target = CollisionBox::from_bounds(m.animation.current_frame().unwrap().damage_boxes[0])
        .in_world(m.position(), m.right)
        .center();
    let hits = room.hits.len();
    for player in [&mut p, &mut q] {
        let i = player
            .objects
            .instances
            .iter()
            .position(|o| o.local_identity() == id)
            .unwrap();
        let o = &mut player.objects.instances[i];
        let clock = o.animation.as_mut().context("no shot ANI")?;
        let index = clock
            .clip
            .frames
            .iter()
            .position(|f| !f.attack_boxes.is_empty())
            .context("no shot boxes")?;
        clock.seek_to_frame(index as i32, 10)?;
        clock.advance(10)?;
        let origin = CollisionBox::from_bounds(o.attack_box_slice()[0])
            .in_world([0; 3], o.motion.right)
            .center();
        o.motion.position = std::array::from_fn(|i| (target[i] - origin[i]) as f32);
        let piercing = o.piercing_power;
        let count = room.effects.len();
        room.sync_body_hits(player, true, 10)?;
        room.sync_body_hits(player, true, 11)?;
        assert_eq!(room.effects.len(), count + 1);
        let o = &player.objects.instances[i];
        assert!(o.with_collision_history(|h| h.objects.contains(&hit_key)));
        assert_eq!(o.piercing_power, piercing);
        assert!(!o.dead);
    }
    assert_eq!(room.hits.len(), hits);
    let m = &mut room.monsters[0];
    assert!(m.held_by_desperado() && m.take_damage_reports().is_empty());
    Ok(())
}
