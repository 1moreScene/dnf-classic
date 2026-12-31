//! 用两席、两种朝向和改动过的 SKL 贯穿快捷栏、职业状态、物件和召唤工厂。
use super::*;
use crate::character::{
    StateRequest, equipment_effects::AuraActor, movement::MovementDirection, state::CharacterState,
};
use crate::input::BindingInputContext;
use crate::jobs::{
    BasicJob,
    gunner::{
        GunnerState,
        mechanic::awakening::{PUNCH, ROBOT, SPIRIT},
    },
};
use dnf_protocol::peer::{APC_NETWORK, GAEBOLG_PUNCH};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, SUMMON_MONSTER, StationaryObjectPacket};

/// 复用真实 CHR、背包与技能表，只有技能的所有者能按下快捷键。
fn mechanic(
    a: &Archive,
    source: u16,
    position: [i32; 3],
    level: u8,
    right: bool,
    remote: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(
        a,
        BasicJob::Gunner.native_code(),
        position.map(|v| v as f32),
        0,
        0,
        60,
        3,
    )?;
    p.runtime.network_identity = Some([APC_NETWORK, source]);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.skill_environment.controlling = !remote;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.objects
        .install_scene([APC_NETWORK, source], remote, Arc::from([]));
    p.install_skills(a, &[[63, 5], [PUNCH as u8, level], [SPIRIT as u8, level]])?;
    p.runtime.skill_input.entries[0] = Some(PUNCH);
    p.update(0, &Default::default(), None)?;
    p.runtime.damage.clock = || 0;
    Ok(p)
}

/// 从正式快捷栏取按键并处理本机 05 和 19 通知。
fn frame(p: &mut PlayerCharacter, t: i32, press: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], press);
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}

/// 仅 13h 觉醒有普通学习上限。183 是机械组装被动，不会创建动作。
#[test]
fn mechanic_awakening_teacher() -> Result<()> {
    use crate::skill::learning::{load, teacher_limit};
    let a = &crate::test_archive()?;
    for (id, limit) in [(PUNCH as u8, 20), (SPIRIT as u8, 10)] {
        let s = load(a, BasicJob::Gunner.native_code(), id)?;
        assert_eq!(teacher_limit(&s, 3), None);
        assert_eq!(teacher_limit(&s, 0x13), Some(limit));
        assert_eq!(teacher_limit(&s, 0x12), Some(0));
    }
    let s = load(a, BasicJob::Gunner.native_code(), 183)?;
    assert_eq!(s.skill_class, Some(4));
    assert_eq!(teacher_limit(&s, 3), Some(5));
    assert!(s.static_data.is_empty() && s.level_info.is_empty());
    Ok(())
}

/// 05 先于 15，远端没有再次消费，改写 S0、S1、S2、L0 后检查创建与碰撞消费者。
#[test]
fn mechanic_awakening_punch() -> Result<()> {
    let (a, maps) = antberr_archive();
    let (room, _, _) = placement_with_maps(a, maps, 10002, 4, 62)?;
    for (seat, source, right, level, damage, lift, push, count) in [
        (0, 11, true, 1, 3924, 120, 700, 8),
        (1, 22, false, 3, 5312, 91, 453, 4),
    ] {
        let mut local = mechanic(a, source, [450, 260, 0], level, right, false)?;
        // 05 不带角色位置，观察端尚未收到最新的 04 也须按 15h 创建。
        let mut mirror = mechanic(a, source, [447, 262, 0], level, right, true)?;
        if level == 3 {
            for p in [&mut local, &mut mirror] {
                let s = p.runtime.skills.skills.get_mut(&PUNCH).unwrap();
                s.data.static_data = [lift, push, count].to_vec();
                s.data.level_info[0][2] = damage;
            }
        }
        assert_eq!(local.shortcut_status(PUNCH, 0).reason, Some("materials"));
        local
            .skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 5,
                ..Default::default()
            });
        let mp = local.usage.mp.value;
        let mut input = BindingInputContext::default();
        input
            .primary
            .set_key(local.skill_environment.bindings.shortcuts[0], true);
        let held = local
            .skill_environment
            .bindings
            .sample(&mut input, &mut local.runtime, true);
        local.update(1, &held, None)?;
        let mut launch = Vec::new();
        local.apply_notifications(Some(&mut launch))?;
        assert_eq!(
            local.runtime.action.state,
            CharacterState::for_job(GunnerState::GaebolgPunch)
        );
        assert!(local.usage.mp.value < mp);
        assert_eq!(
            local.skill_environment.inventory.take_request().unwrap()[0].amount,
            5
        );
        for msg in transfer(seat, launch)? {
            if matches!(
                msg.opcode,
                dnf_protocol::peer::USE_SKILL | dnf_protocol::peer::SET_STATE
            ) {
                let obj =
                    ObjectMessage::decode(&msg, [0; 2], [APC_NETWORK, source], |_| None)?.unwrap();
                assert!(mirror.receive_object(obj, seat, &room.collision, &mut None)?);
            }
        }
        assert_eq!(mirror.runtime.action.state, local.runtime.action.state);
        let mut birth = None;
        let mut contact = None;
        let mut retract = false;
        let mut zoom = false;
        let mut observed = false;
        let mut checked = 0;
        for t in (11..=9501).step_by(10) {
            frame(&mut local, t, false)?;
            mirror.update(t, &Default::default(), None)?;
            let mut out = vec![];
            local.objects.publish_creations(seat, &mut out)?;
            if !out.is_empty() {
                for msg in transfer(seat, out)? {
                    assert_eq!(msg.opcode, CREATE_PASSIVE_OBJECT);
                    let pkt = StationaryObjectPacket::<5>::decode_body(&msg.body)?;
                    assert_eq!(pkt.index, GAEBOLG_PUNCH);
                    assert_eq!(pkt.parameter, damage);
                    assert_eq!(pkt.position, [if right { 370 } else { 530 }, 259, 0]);
                    assert_eq!(
                        pkt.data,
                        [lift as u8, 0, push as u8, (push >> 8) as u8, count as u8]
                    );
                    let mut bad = pkt.clone();
                    bad.data[4] ^= 1;
                    assert!(!mirror.receive_skill_object(bad, seat, t)?);
                    assert!(mirror.receive_skill_object(pkt.clone(), seat, t)?);
                    assert_eq!(
                        mirror.objects.instances[0].position(),
                        pkt.position.map(i32::from)
                    );
                    assert!(!mirror.receive_skill_object(pkt, seat, t)?);
                    assert!(birth.replace(t).is_none());
                }
            }
            zoom |= local.effects.zoom_frame(t).is_some();
            let checks = std::cell::Cell::new(checked);
            mirror
                .effects
                .receive_gaebolg_zoom(&mut mirror.objects, t, |_| {
                    checks.set(checks.get() + 1);
                    right
                });
            checked = checks.get();
            observed |= mirror.effects.zoom_frame(t).is_some();
            let Some(o) = local.objects.instances.first() else {
                if birth.is_some() {
                    break;
                }
                continue;
            };
            assert_eq!(local.objects.instances.len(), 1);
            assert_eq!(o.attack.as_ref().unwrap().damage, damage as f32);
            assert_eq!(
                o.gaebolg_launch(right as i32, 1).unwrap(),
                [right as i32, 0, 0, push, lift - 1]
            );
            assert_eq!(o.gaebolg_launch(right as i32, lift).unwrap()[4], 30);
            if o.attack_enabled {
                contact.get_or_insert(t);
                assert!(!o.attack_boxes().is_empty());
            } else if contact.is_some() {
                retract = true;
            }
        }
        let mut removals = Vec::new();
        local.objects.publish_removals(&mut removals)?;
        let mut destroyed = false;
        for msg in transfer(seat, removals)? {
            let obj =
                ObjectMessage::decode(&msg, [0; 2], [APC_NETWORK, source], |_| None)?.unwrap();
            assert!(mirror.receive_object(obj, seat, &room.collision, &mut None)?);
            destroyed = true;
        }
        assert!(destroyed);
        assert_eq!((checked, observed), (1, right));
        assert!(local.runtime.skills.skills[&PUNCH].isInCoolTime(9501));
        assert!(
            birth.is_some()
                && contact.is_some()
                && retract
                && zoom
                && local.objects.instances.is_empty(),
            "birth={birth:?} contact={contact:?} retract={retract} zoom={zoom} left={}",
            local.objects.instances.len()
        );
    }
    Ok(())
}

/// 低血量触发冷却，16h 只接受一次。两席在相同半径内收取相同的两项能力，离开后按扫描间隔撤销。
#[test]
fn mechanic_awakening_spirit() -> Result<()> {
    let (a, maps) = antberr_archive();
    for (seat, source, other, level, robot_level, duration, diameter, strength, intelligence) in [
        (0, 11, 22, 1, 45, 20000, 640, 30, 30),
        (1, 22, 11, 3, 53, 1250, 456, 47, 52),
    ] {
        let (room, mut b, party) = placement_with_maps(a, maps, 10002, 4, 62)?;
        let (_, mut guest, _) = placement_with_maps(a, maps, 10002, 4, 62)?;
        b.install_control(source, Some(party), 0);
        guest.install_control(other, Some(party), 0);
        let [x, y, _] = b.monsters[0].position();
        let pos = [x + 120, y, 0];
        let mut p = mechanic(a, source, pos, level, true, false)?;
        let mut peer = mechanic(a, source, [x + 118, y + 1, 0], level, true, true)?;
        if level == 3 {
            for c in [&mut p, &mut peer] {
                let s = c.runtime.skills.skills.get_mut(&SPIRIT).unwrap();
                s.data.static_data[0] = 40;
                for (i, value) in [robot_level, duration, diameter, strength, intelligence]
                    .into_iter()
                    .enumerate()
                {
                    s.data.level_info[i][2] = value;
                }
            }
        }
        let max = p.runtime.attributes.integer("[hp max]")?;
        p.runtime.assign_hp(max / 2, true);
        frame(&mut p, 51, false)?;
        assert!(!p.runtime.skills.skills[&SPIRIT].isInCoolTime(51));
        p.runtime
            .assign_hp(max * if level == 1 { 25 } else { 40 } / 100, true);
        p.update(102, &Default::default(), None)?;
        let mut uses = Vec::new();
        p.apply_notifications(Some(&mut uses))?;
        let uses = transfer(seat, uses)?;
        assert!(p.runtime.skills.skills[&SPIRIT].isInCoolTime(102));
        let mut scene = crate::particle_scene::ParticleScene::default();
        b.resolve_monster_summons(a, &room.collision, &mut p, &mut scene, 102)?;
        let mut out = vec![];
        b.collect_peer([APC_NETWORK, source], [0; 2], 102, &mut out)?;
        for msg in transfer(seat, out)?
            .into_iter()
            .filter(|m| m.opcode == SUMMON_MONSTER)
        {
            let packet = SummonPacket::decode_body(&msg.body)?;
            let row = &packet.monsters[0];
            assert_eq!(
                (row.index, row.level, row.action, row.data.len()),
                (ROBOT, robot_level as u8, 1, 8)
            );
            assert!(!guest.receive_summon(a, &room.collision, &peer, packet.clone(), 102)?);
            let skill = uses
                .iter()
                .find(|m| m.opcode == dnf_protocol::peer::USE_SKILL)
                .context("missing 19h")?;
            let obj =
                ObjectMessage::decode(skill, [0; 2], [APC_NETWORK, source], |_| None)?.unwrap();
            assert!(peer.receive_object(obj, seat, &room.collision, &mut None)?);
            let mut bad = packet.clone();
            bad.monsters[0].data[7] = 1;
            assert!(!guest.receive_summon(a, &room.collision, &peer, bad, 102)?);
            assert!(guest.receive_summon(a, &room.collision, &peer, packet.clone(), 102)?);
            assert_eq!(
                guest.monsters[1].summon.as_ref().unwrap().row.position,
                row.position
            );
            assert!(!guest.receive_summon(a, &room.collision, &peer, packet, 102)?);
        }
        // 16h 的创建人没有自动取得 AI。先拒绝无主的 17h，再由房主选出本轮唯一候选人。
        let id = guest.monsters[1].identity();
        assert!(!guest.receive_object(source, ObjectMessage::Destroy(id), &room.collision)?);
        let (host, replica) = if b.is_host() {
            (&mut b, &mut guest)
        } else {
            (&mut guest, &mut b)
        };
        host.distribute(&p, &[], 103);
        let mut assignments = Vec::new();
        host.publish_masters(&mut assignments)?;
        let owner = host.host_actor();
        for packet in assignments {
            if let Some(change @ ObjectMessage::SetMaster { object, .. }) =
                ObjectMessage::decode(&packet, [0; 2], [APC_NETWORK, owner], |_| None)?
                && object == id
            {
                assert!(replica.receive_object(owner, change, &room.collision)?);
            }
        }
        for (battle, actor) in [(&mut b, &mut p), (&mut guest, &mut peer)] {
            assert_eq!(battle.monsters.len(), 2);
            assert_eq!(battle.monsters[1].master(), Some(source));
            let robot = &battle.monsters[1];
            assert_eq!(robot.source(), Some([APC_NETWORK, source]));
            let [x, y, z] = robot.position();
            let team = robot.team();
            let mut targets = [
                AuraActor {
                    identity: [APC_NETWORK, source],
                    team,
                    position: [x + diameter / 2 - 1, y, z],
                    excluded: false,
                },
                AuraActor {
                    identity: battle.monsters[0].identity(),
                    team,
                    position: [x, y, z],
                    excluded: false,
                },
            ];
            let bonuses = battle.object_aura_changes(102, &targets, std::iter::once(&mut *actor));
            assert_eq!(bonuses.len(), 2);
            assert_eq!(bonuses[0].0, [APC_NETWORK, source]);
            assert_eq!(
                (bonuses[0].1.kind, bonuses[0].1.value),
                (0, strength as f32)
            );
            assert_eq!(
                (bonuses[1].1.kind, bonuses[1].1.value),
                (1, intelligence as f32)
            );
            targets[0].position[0] += 2;
            assert_eq!(
                battle
                    .object_aura_changes(351, &targets, std::iter::once(&mut *actor))
                    .len(),
                2
            );
            assert!(
                battle
                    .object_aura_changes(352, &targets, std::iter::once(&mut *actor))
                    .is_empty()
            );
            let robot = &mut battle.monsters[1];
            robot.check_fighting_spirit_lifetime(101 + duration)?;
            assert!(robot.hp > 0);
            robot.check_fighting_spirit_lifetime(102 + duration)?;
            assert_eq!(robot.state, State::Down);
            assert!(robot.object_particles.is_some() && robot.objects.instances.is_empty());
        }
        // 观察席只因有效的 17h 恢复倍率，重复报文不能影响下一台。
        assert!(guest.take_fighting_spirit_audio().is_empty());
        assert!(guest.receive_object(source, ObjectMessage::Destroy(id), &room.collision)?);
        assert!(!guest.receive_object(source, ObjectMessage::Destroy(id), &room.collision)?);
        assert_eq!(
            guest.take_fighting_spirit_audio(),
            [crate::dungeon::battle::FightingSpiritAudio::Release { last: true }]
        );
    }
    Ok(())
}

/// 站立切走会卸掉开关，打断前未生成物件。第二次以左右两种朝向穿过洛兰怪物受击框。
#[test]
fn mechanic_awakening_collision() -> Result<()> {
    let (a, maps) = antberr_archive();
    for right in [true, false] {
        let (room, mut b, _) = placement_with_maps(a, maps, 3, 0, 1)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        let [x, y, _] = m.position();
        let hp = m.hp;
        m.next_think = 10000;
        let mut p = mechanic(
            a,
            11,
            [x + if right { -65 } else { 65 }, y, 0],
            1,
            right,
            false,
        )?;
        let request = |state| StateRequest {
            state,
            arguments: vec![],
            priority: 1,
            sent: true,
        };
        p.receive_state(&request(CharacterState::for_job(GunnerState::GaebolgPunch)))?;
        frame(&mut p, 80, false)?;
        p.receive_state(&request(CharacterState::Standing))?;
        frame(&mut p, 1000, false)?;
        assert!(p.objects.instances.is_empty());
        assert!(!p.effects.animations.iter().any(|l| l.layer == 0x867));
        p.receive_state(&request(CharacterState::for_job(GunnerState::GaebolgPunch)))?;
        let mut contact = false;
        for t in (1010..8500).step_by(10) {
            frame(&mut p, t, false)?;
            b.update(&mut p, &room.collision, t, &[])?;
            contact |= p.objects.instances.iter().any(|o| {
                o.definition.index == u32::from(GAEBOLG_PUNCH) && !o.history.objects.is_empty()
            });
            if contact && b.monsters[0].hp < hp {
                break;
            }
            b.finish_solo_frame()?;
        }
        assert!(
            contact && b.monsters[0].hp < hp,
            "right={right} hp={hp}->{}",
            b.monsters[0].hp
        );
    }
    Ok(())
}

/// 决斗场重新装载等级列、均衡表和装备等级。起手后再改变装备与附加数据，出拳后不再接受机械改良。
#[test]
fn mechanic_awakening_pvp_and_modifiers() -> Result<()> {
    use crate::{
        character::character_entry::SkillLevelAdjustment,
        skill::{SkillDataSource, SkillModification},
    };
    let (a, _) = antberr_archive();
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut p = mechanic(a, 11, [420, 250, 0], 1, true, false)?;
    let equipment = [PUNCH, SPIRIT].map(|skill| SkillLevelAdjustment {
        job: i32::from(BasicJob::Gunner.native_code()),
        skill,
        amount: 2,
    });
    p.install_pvp_skills(a, &table, &equipment)?;
    p.refresh_object_source()?;
    p.pvp_start_cool_times(0)?;
    let punch = &p.runtime.skills.skills[&PUNCH];
    assert_eq!(punch.level, 3);
    assert_eq!(punch.start_cool_time_ms(-1), 90000);
    assert!(punch.isInCoolTime(89999));
    assert_eq!(punch.level_data(0, 3, None), 1656);
    let s = &p.runtime.skills.skills[&SPIRIT];
    assert_eq!((s.level, s.level_data(3, s.level, None)), (3, 50));
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(GunnerState::GaebolgPunch),
        arguments: vec![],
        priority: 1,
        sent: true,
    })?;
    let change = |source, index, amount| SkillModification {
        job: i32::from(BasicJob::Gunner.native_code()),
        skill: PUNCH,
        index,
        source,
        operation: 0,
        amount,
        mode: 4,
    };
    let slot = &mut p.skill_environment.modifier.slots[9];
    slot.equipment
        .push(change(SkillDataSource::StaticData, 0, 13));
    slot.equipment
        .push(change(SkillDataSource::LevelInfo, 0, 37));
    slot.appendage
        .push(change(SkillDataSource::StaticData, 1, 89));
    let s = &p.runtime.skills.skills[&PUNCH];
    let expected = s.fixed_damage(0, Some(&mut p.skill_environment.modifier));
    assert_ne!(expected, s.fixed_damage(0, None));
    let id = [APC_NETWORK, 11];
    let base = p.objects.owner_attack.context("missing source stats")?;
    let intelligence = base.status_source(id).intelligence;
    let mut pressed = false;
    for t in (10..4800).step_by(10) {
        frame(&mut p, t, false)?;
        let Some(o) = p.objects.instances.first_mut() else {
            continue;
        };
        assert_eq!(o.attack.as_ref().unwrap().damage, expected as f32);
        assert_eq!(o.gaebolg_launch(1, 0).unwrap(), [1, 0, 0, 789, 133]);
        let attack = o.inherited_attack.context("missing inherited stats")?;
        if !o.attack_enabled {
            assert_eq!(attack.status_source(id).intelligence, intelligence);
            o.gaebolg_robotics(Some([71, 67]), Some(base));
            continue;
        }
        o.gaebolg_robotics(Some([99, 99]), Some(base));
        assert_eq!(
            o.inherited_attack.unwrap().status_source(id).intelligence,
            intelligence + 67
        );
        assert_eq!(
            p.objects
                .owner_attack
                .unwrap()
                .status_source(id)
                .intelligence,
            intelligence
        );
        pressed = true;
        break;
    }
    assert!(pressed);
    let mut female = PlayerCharacter::load_job(a, 5, [420., 250., 0.], 0, 0, 60, 3)?;
    assert!(!female.has_mechanic_awakening());
    let previous = female.runtime.action.state;
    assert!(
        female
            .receive_state(&StateRequest {
                state: CharacterState::for_job(GunnerState::GaebolgPunch),
                arguments: vec![],
                priority: 1,
                sent: true,
            })
            .is_err()
    );
    assert_eq!(female.runtime.action.state, previous);
    Ok(())
}

/// 实际输入 ↑↑↓↓ 技能键，比较 SKL 指令优惠，开关落下前换房必须退出状态且不在新场景补发物件。
#[test]
fn mechanic_awakening_command_and_room() -> Result<()> {
    use crate::character::input::LogicalKey;
    let (a, _) = antberr_archive();
    let mut costs = vec![];
    for command in [false, true] {
        let mut actor = mechanic(a, 11, [420, 260, 0], 1, true, false)?;
        actor
            .skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 5,
                ..Default::default()
            });
        let mp = actor.usage.mp.value;
        let b = &actor.skill_environment.bindings;
        let [up, down, skill] = [LogicalKey::Up, LogicalKey::Down, LogicalKey::Skill]
            .map(|key| b.keys[&(key as i32)].key);
        let shortcut = b.shortcuts[0];
        let mut keys = BindingInputContext::default();
        for t in (10..=90).step_by(10) {
            keys.primary.set_key(up, command && matches!(t, 10 | 30));
            keys.primary.set_key(down, command && matches!(t, 50 | 70));
            keys.primary.set_key(skill, command && t == 90);
            keys.primary.set_key(shortcut, !command && t == 90);
            let held = actor
                .skill_environment
                .bindings
                .sample(&mut keys, &mut actor.runtime, true);
            actor.update(t, &held, None)?;
            actor.apply_local_notifications()?;
        }
        assert_eq!(
            actor.runtime.action.state,
            CharacterState::for_job(GunnerState::GaebolgPunch)
        );
        assert_eq!(actor.runtime.hit_damage_type(), 0);
        let s = &actor.runtime.skills.skills[&PUNCH];
        costs.push((mp - actor.usage.mp.value, s.remaining_cool_time(90)));
        actor.leave_room_objects(90)?;
        assert_eq!(actor.runtime.action.state, CharacterState::Standing);
        frame(&mut actor, 1100, false)?;
        assert!(actor.objects.instances.is_empty());
        assert!(!actor.effects.animations.iter().any(|l| l.layer == 0x867));
    }
    assert!(
        costs[0].0 > costs[1].0 && costs[0].1 > costs[1].1,
        "{costs:?}"
    );
    Ok(())
}

/// 控制席已伸拳时，接收席仍在门内。首个真实 13h 固定机械改良，后续本机出拳不重复叠加。
#[test]
fn mechanic_awakening_delayed_punch() -> Result<()> {
    use dnf_protocol::peer::{HIT, HitPacket};
    let (pvf, maps) = antberr_archive();
    let (room, mut host, party) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    let mut guest = Battle::load(pvf, maps, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let [x, y, _] = host.monsters[0].position();
    let position = [x - 65, y, 0];
    let mut caster = mechanic(pvf, 11, position, 1, true, false)?;
    let mut mirror = mechanic(pvf, 11, position, 1, true, true)?;
    for player in [&mut caster, &mut mirror] {
        player.refresh_object_source()?;
        player.receive_state(&StateRequest {
            state: CharacterState::for_job(GunnerState::GaebolgPunch),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        player.runtime.attributes.stuck_on_attack = -1000.;
    }
    for b in [&mut host, &mut guest] {
        b.monsters[0].next_think = 10000;
        b.monsters[0].set_master(Some(22), 0);
        b.monsters[0].hp = 1000000;
    }
    let mut observer =
        PlayerCharacter::load_job(pvf, 2, [(x - 200) as f32, y as f32, 0.], 0, 0, 60, 0)?;
    observer.runtime.network_identity = Some([APC_NETWORK, 22]);
    let victim = host.monsters[0].identity();
    let owner = [APC_NETWORK, 11];
    let base = mirror.objects.owner_attack.unwrap();
    let mut wire = vec![];
    for now in (10..6500).step_by(10) {
        frame(&mut caster, now, false)?;
        caster.objects.publish_creations(0, &mut wire)?;
        host.update(&mut caster, &room.collision, now, &[&observer])?;
        host.collect_peer(owner, [0; 2], now, &mut wire)?;
        for msg in wire.drain(..) {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let packet = StationaryObjectPacket::<5>::decode_body(&msg.body)?;
                assert!(mirror.receive_skill_object(packet, 0, now)?);
                mirror.objects.instances[0].gaebolg_robotics(Some([71, 67]), Some(base));
            } else if msg.opcode == HIT {
                let hit = HitPacket::decode_body(&msg.body)?;
                if hit.target != victim
                    || hit.attacker != mirror.objects.instances[0].local_identity()
                {
                    continue;
                }
                assert!(!mirror.objects.instances[0].attack_enabled);
                let hp = guest.monsters[0].hp;
                assert!(
                    guest.receive_hit(&mut mirror, hit.clone())?,
                    "出拳时刻 {now}"
                );
                assert!(!guest.receive_hit(&mut mirror, hit.clone())?);
                assert!(guest.monsters[0].hp < hp);
                assert_eq!(
                    guest.monsters[0]
                        .take_damage_reports()
                        .iter()
                        .filter(|r| r.attacker == hit.attacker && r.applied > 0)
                        .count(),
                    1
                );
                let expected = base.status_source(owner).intelligence + 67;
                let o = &mut mirror.objects.instances[0];
                assert_eq!(
                    o.inherited_attack
                        .unwrap()
                        .status_source(owner)
                        .intelligence,
                    expected
                );
                assert!(!o.attack_enabled);
                o.gaebolg_robotics(Some([99, 99]), Some(base));
                mirror.update(now, &Default::default(), None)?;
                let o = &mirror.objects.instances[0];
                assert!(o.attack_enabled);
                assert_eq!(
                    o.inherited_attack
                        .unwrap()
                        .status_source(owner)
                        .intelligence,
                    expected
                );
                assert!(!guest.receive_hit(&mut mirror, hit)?);
                return Ok(());
            }
        }
    }
    anyhow::bail!(
        "盖波加未命中目标，镜像数 {}，HP {}",
        mirror.objects.instances.len(),
        host.monsters[0].hp
    )
}

#[path = "gaebolg_switch_test.rs"]
mod gaebolg_switch_test;
