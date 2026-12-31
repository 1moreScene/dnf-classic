//! 男机械师通过实际输入、使用、出手、消息和属性入口验证技能表消费者。
use super::robots::Model;
use crate::{
    attack::AttackInfo,
    character::{StateRequest, movement::MovementDirection, state::CharacterState},
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
    skill::learning::{load, steal_limit, teacher_limit},
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, SET_STATE, SetStatePacket, SkillEffectPacket, SkillTargetPacket,
};
use dnf_pvf::Archive;

/// 每次需改动列值的测试使用独立技能管理器，共享只读 PVF。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 两端共用真实的快捷栏和技能安装流程，等级按测试输入变更。
fn gunner(
    a: &Archive,
    id: i32,
    level: u8,
    growth: u8,
    remote: bool,
    right: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, [500., 300., 0.], 0, 0, 60, growth)?;
    let identity = [0x111, 11];
    p.runtime.network_identity = Some(identity);
    p.skill_environment.network_identity = Some(identity);
    p.runtime.controlling = !remote;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.objects.install_scene(identity, remote, [].into());
    let mut skills = vec![[27, 5], [id as u8, level]];
    if id == 27 {
        skills.remove(0);
    }
    p.install_skills(a, &skills)?;
    p.runtime.skill_input.entries[0] = Some(id);
    if !remote {
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 9,
                ..Default::default()
            });
    }
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 两席独立推进。19h 不影响观察端的 MP，05h 和 1Ah 严格沿发出的次序读取。
pub(in crate::jobs) fn replay(
    p: &mut PlayerCharacter,
    peer: &mut PlayerCharacter,
    id: i32,
    hold: i32,
) -> Result<Vec<Vec<u8>>> {
    let mut keys = BindingInputContext::default();
    let mut payloads = Vec::new();
    for t in (1..=3201).step_by(20) {
        let b = &mut p.skill_environment.bindings;
        keys.primary.set_key(b.shortcuts[0], t <= hold);
        let held = b.sample(&mut keys, &mut p.runtime, true);
        p.update(t, &held, None)?;
        peer.update(t, &Default::default(), None)?;
        let mut packets = Vec::new();
        p.apply_notifications(Some(&mut packets))?;
        for packet in packets {
            if packet.opcode == SET_STATE {
                let a = SetStatePacket::decode_body(&packet.body)?;
                peer.receive_state(&StateRequest {
                    state: CharacterState::from_native(a.state.into()),
                    arguments: a.arguments,
                    priority: 1,
                    sent: true,
                })?;
            } else if packet.opcode == CHANGE_SKILL_EFFECT
                && packet.body.get(4) == Some(&(id as u8))
            {
                match id {
                    28 => {
                        let a = SkillEffectPacket::<2>::decode_body(&packet.body)?;
                        assert!(peer.receive_ez8_charge(a.clone())?);
                        assert!(!peer.receive_ez8_charge(a)?);
                    }
                    50 => {
                        let (a, point) = SkillTargetPacket::decode_detonation(&packet.body)?;
                        assert!(peer.receive_robot_command(a.clone(), Some(point)));
                        assert!(!peer.receive_robot_command(a, Some(point)));
                    }
                    43 => assert!(peer.receive_robot_command(
                        SkillTargetPacket::decode_body(&packet.body)?,
                        None
                    )),
                    _ => anyhow::bail!("unexpected mechanic notification"),
                }
                payloads.push(packet.body);
            }
        }
        if id == 28 && t == 1201 && hold > t {
            assert_eq!(p.skill_hold(28).unwrap().progress, 1.);
            assert!(p.gunner_actions.ordnance.as_ref().unwrap().pending.get().is_none());
        }
    }
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    if matches!(id, 29 | 43) {
        assert_eq!(
            p.skill_environment.inventory.take_request().unwrap()[0].amount,
            1
        );
        assert!(peer.skill_environment.inventory.take_request().is_none());
    }
    Ok(payloads)
}

/// 42 的本职教师与偷学互斥，其他三项偷学还要分别查本转职的列。
#[test]
fn mechanic_cross_training() -> Result<()> {
    let a = archive()?;
    let crisis = load(&a, 2, 42)?;
    for growth in [1, 2, 4, 0x11, 0x12, 0x14] {
        assert_eq!(steal_limit(&crisis, growth), Some(5));
        assert_eq!(teacher_limit(&crisis, growth), None);
    }
    assert_eq!(teacher_limit(&crisis, 3), Some(10));
    assert_eq!(steal_limit(&crisis, 3), None);
    for (id, max) in [(2, 10), (11, 5), (40, 10)] {
        assert_eq!(steal_limit(&load(&a, 2, id)?, 0x13), Some(max));
    }
    Ok(())
}

/// 70979E 从受击列取概率，72312D 独立使用设置时千分比，附带零伤害和冷却复测。
#[test]
fn mechanic_crisis() -> Result<()> {
    let a = archive()?;
    for growth in [1, 2, 3, 4] {
        let mut p = gunner(&a, 42, 1, growth, false, true)?;
        p.runtime
            .skills
            .skills
            .get_mut(&42)
            .unwrap()
            .data
            .level_info[0][0] = 100;
        p.crisis_hit(&AttackInfo::default())?;
        assert!(p.gunner_actions.ordnance.as_ref().unwrap().mechanic.crisis.get().is_none());
        let mut atk = AttackInfo::default();
        atk.damage = 101.;
        p.crisis_hit(&atk)?;
        let bot = p
            .gunner_actions.ordnance
            .as_ref()
            .unwrap()
            .mechanic
            .crisis
            .take()
            .context("missing crisis runner")?;
        p.apply_local_notifications()?;
        assert!(p.runtime.skills.skills[&42].isInCoolTime(0));
        assert!(!bot.double && super::robots::valid_launch(&bot.launch.unwrap().1));
        p.crisis_hit(&atk)?;
        assert!(p.gunner_actions.ordnance.as_ref().unwrap().mechanic.crisis.get().is_none());
    }
    Ok(())
}

/// 28 的满蓄仍需松开。29 的伤害、持续和射击时钟在创建时固定。
#[test]
fn mechanic_robot_inputs() -> Result<()> {
    let a = archive()?;
    for (id, level, right, hold) in [(28, 1, true, 1), (28, 3, false, 1401), (29, 2, true, 1)] {
        let mut p = gunner(&a, id, level, 3, false, right)?;
        let mut peer = gunner(&a, id, level, 3, true, right)?;
        for actor in [&mut p, &mut peer] {
            let s = actor.runtime.skills.skills.get_mut(&id).unwrap();
            if id == 28 && level == 3 {
                s.data.static_data[0] = 387;
                s.data.level_info[5][2] = 4311;
                s.data.level_info[3][2] = 165;
            } else if id == 29 {
                s.data.static_data[..5].copy_from_slice(&[95, 6, 170, 18, 9]);
                s.data.level_info[3][1] = 7453;
            }
        }
        let payload = replay(&mut p, &mut peer, id, hold)?;
        for actor in [&p, &peer] {
            let robot = actor
                .gunner_actions.ordnance
                .as_ref()
                .unwrap()
                .pending
                .get()
                .context("missing placed robot")?;
            assert_eq!(robot.right, right);
            if id == 28 {
                assert_eq!(payload.len(), 1);
                let charge =
                    u16::from_le_bytes(SkillEffectPacket::<2>::decode_body(&payload[0])?.data);
                // 722ED8 按动画实际结束后的帧差取值，20ms 步长可能跨过动画尾部。
                if level == 3 {
                    assert_eq!((charge, robot.lifetime), (387, 7311));
                } else {
                    assert!(charge < 20);
                    let s = &actor.runtime.skills.skills[&28];
                    let span = s.data.static_data[0];
                    let low = s.data.level_info[4][0];
                    let high = s.data.level_info[5][0];
                    assert_eq!(
                        robot.lifetime,
                        s.data.level_info[2][0] + low + i32::from(charge) * (high - low) / span
                    );
                }
                assert_eq!(robot.data[0], if level == 3 { 165 } else { 120 });
            } else {
                assert!(matches!(
                    robot.model,
                    Model::Viper {
                        interval: 95,
                        burst: 6,
                        rest: 170,
                        angles: [18, 9],
                        ..
                    }
                ));
                assert_eq!(robot.lifetime, 7453);
            }
        }
    }
    Ok(())
}

/// 43、46、50 的出手、时限与目标表。按住 50 时左右准星落点不同，短按写入两个哨兵。
#[test]
fn mechanic_area_commands() -> Result<()> {
    let a = archive()?;
    for (id, hold, right) in [
        (43, 1, true),
        (46, 1, false),
        (50, 1, false),
        (50, 1001, false),
        (50, 2001, true),
    ] {
        let mut p = gunner(&a, id, 1, 3, false, right)?;
        let mut peer = gunner(&a, id, 1, 3, true, right)?;
        for actor in [&mut p, &mut peer] {
            let s = actor.runtime.skills.skills.get_mut(&id).unwrap();
            if id == 46 {
                for (c, n) in [7111, 17, 30, 41, 59].into_iter().enumerate() {
                    s.data.level_info[c][0] = n;
                }
            }
            if id == 43 {
                s.data.level_info[0][0] = 8317;
                s.data.static_data[1] = 360;
                actor
                    .objects
                    .install_scene([0x111, 11], !actor.runtime.controlling, area_scene());
            }
        }
        let payload = replay(&mut p, &mut peer, id, hold)?;
        if id == 46 {
            for actor in [&p, &peer] {
                assert_eq!(actor.robotics(3201), Some([17, 30, 41, 59]));
                assert!(actor.robotics(10000).is_none());
            }
        } else if id == 43 {
            assert_eq!(payload.len(), 1);
            let end = p
                .runtime
                .common_skills
                .camouflage_until
                .context("missing camouflage")?;
            assert!(end > 8317);
            assert_eq!(peer.runtime.common_skills.camouflage_until, Some(end));
            for actor in [&mut p, &mut peer] {
                assert_eq!(
                    actor.runtime.common_skills.camouflage_targets,
                    vec![([0x111, 22], end), ([0x111, 23], end)]
                );
                let mut visuals =
                    crate::character::equipment_effects::buff::EquipmentBuffs::default();
                for (at, state, active) in [
                    (3201, CharacterState::Standing, true),
                    (3251, CharacterState::NormalAttack, false),
                    (4201, CharacterState::Running, true),
                    (5201, CharacterState::Jump, true),
                    (end, CharacterState::Standing, false),
                ] {
                    actor.runtime.action.state = state;
                    visuals.sync(actor, &a, at)?;
                    assert_eq!(actor.effects.camouflaged, active);
                    if at == 5201 {
                        assert_eq!(visuals.alpha(at, true), Some(128));
                        assert_eq!(visuals.alpha(at, false), Some(0));
                    }
                }
            }
        } else {
            assert_eq!(payload.len(), 1);
            let (_, point) = SkillTargetPacket::decode_detonation(&payload[0])?;
            assert_eq!(
                point,
                if hold == 1 {
                    [65535; 2]
                } else if right {
                    [630, 300]
                } else {
                    [370, 300]
                }
            );
            assert!(p.runtime.cursor_position().is_none());
            assert!(
                SkillTargetPacket::decode_detonation(&payload[0][..payload[0].len() - 1]).is_err()
            );
            let mut wrong = payload[0].clone();
            wrong[9] ^= 4;
            assert!(SkillTargetPacket::decode_detonation(&wrong).is_err());
        }
    }
    Ok(())
}

/// 43 在出手同时检查职业类型、队伍、生命和修改后的静态半径。位置以场景脚底为准。
fn area_scene() -> std::sync::Arc<[crate::action::Candidate]> {
    use crate::action::{Candidate, Key, Kind};
    [
        (11, 0, 0, true),
        (22, 0, 179, true),
        (23, 0, 10, true),
        (24, 0, 181, true),
        (25, 1, 30, true),
        (26, 0, 30, false),
    ]
    .into_iter()
    .map(|(id, team, delta, alive)| {
        let owner = [0x111, id];
        Candidate {
            key: Key::Character(owner),
            network: Some(owner),
            kind: if id == 23 {
                Kind::Apc
            } else {
                Kind::Character(2)
            },
            team: Some(team),
            position: [500 + delta, 300, 0],
            right: true,
            level: 60,
            hp: Some(i32::from(alive)),
            max: None,
            mp: None,
            alive,
            confused: false,
            master: None,
            ai_target: None,
            attack: None,
            velocity: None,
        }
    })
    .collect()
}
