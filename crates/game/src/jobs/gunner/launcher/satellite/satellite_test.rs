//! 真实 SKL、双方 05 与 15、逐帧父对象和范围附加测试。
use super::*;
use crate::passive_object::StationaryCreation;
use crate::{character::StateRequest, input::BindingInputContext, jobs::player::PlayerCharacter};

/// 两席独立装配同一份 CHR 和 SKL，接收方没有背包或主动施法资格。
fn actor(a: &Archive, level: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, [300., 300., 0.], 0, 0, 60, 2)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.runtime.controlling = !remote;
    p.objects
        .install_scene([0x111, 10000], remote, Arc::from([]));
    p.install_skills(a, &[[4, 5], [39, 5], [45, 5], [54, level], [65, level]])?;
    p.runtime.skill_input.entries[0] = Some(LASER);
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 原快捷栏按键驱动 19 和 05，不绕过无色小晶块检查。
fn frame(p: &mut PlayerCharacter, t: i32, key: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], key);
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}

/// 两段 05 同步进度，第二段才能开放 15。
fn cast(p: &mut PlayerCharacter, release: bool) -> Result<()> {
    let args = if release {
        vec![1]
    } else {
        arguments(&p.runtime.skills.skills[&LASER], &mut p.skill_environment)
    };
    p.receive_state(&StateRequest {
        state: CharacterState::Casting,
        arguments: args,
        priority: 1,
        sent: true,
    })?;
    Ok(())
}

/// 改动原列后从施放入口跟到预警、第一击、光柱数、持续攻击和注销。
#[test]
fn gunner_launcher_satellite_lifecycle() -> Result<()> {
    let a = crate::test_archive()?;
    for (level, first, second, count, life) in [(1, 2071, 828, 5, 6000), (3, 2701, 748, 3, 3300)] {
        let mut p = actor(&a, level, false)?;
        if level == 3 {
            let s = p.runtime.skills.skills.get_mut(&LASER).unwrap();
            s.data.static_data[3] = count;
            for (col, value) in [first, second, life].into_iter().enumerate() {
                s.data.level_info[col][2] = value;
            }
        }
        assert_eq!(p.shortcut_status(LASER, 0).reason, Some("materials"));
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 5,
                ..Default::default()
            });
        let mp = p.usage.mp.value;
        frame(&mut p, 1, true)?;
        assert!(casting(&p.runtime));
        assert!(p.usage.mp.value < mp);
        assert_eq!(
            p.skill_environment.inventory.take_request().unwrap()[0].amount,
            5
        );
        assert_eq!(p.runtime.cursor_position(), Some([300, 300]));
        let mut impact = None;
        let mut sustain = false;
        let mut orbit = false;
        for t in (11..9000).step_by(10) {
            frame(&mut p, t, false)?;
            let Some(o) = p.objects.instances.first() else {
                if let Some(start) = impact {
                    assert!((life..=life + 10).contains(&(t - start)), "{t} {start}");
                    break;
                }
                continue;
            };
            assert_eq!(p.objects.instances.len(), 1);
            if !o.attack_enabled {
                assert!(impact.is_none());
                continue;
            }
            assert_eq!(o.scene_effects.len(), count as usize);
            assert!(o.scene_effects[0].attached.len() > 1);
            let damage = o.attack.as_ref().unwrap().damage;
            if impact.is_none() {
                impact = Some(t);
                assert_eq!(damage, first as f32);
                assert!(!o.attack_boxes().is_empty());
            }
            if damage == second as f32 {
                sustain = true;
                orbit |= o.scene_effects[0].position != o.scene_effects[1].position;
            }
        }
        assert!(impact.is_some() && sustain && orbit);
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 中断不创建物件，远端要等正确长度、身份和数据的 15，并拒绝重放。
#[test]
fn gunner_launcher_satellite_peer() -> Result<()> {
    let a = crate::test_archive()?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let mut p = actor(&a, 2, false)?;
        let mut remote = actor(&a, 2, true)?;
        p.runtime.resources.facing = facing;
        cast(&mut p, false)?;
        assert!(p.runtime.cursor_position().is_some());
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        assert!(p.objects.instances.is_empty());
        assert!(p.runtime.cursor_position().is_none());
        cast(&mut p, false)?;
        cast(&mut p, true)?;
        cast(&mut remote, false)?;
        assert!(remote.runtime.cursor_position().is_none());
        let Some(StationaryCreation::Additional(pkt, data)) =
            p.objects.instances[0].stationary_creation.as_deref()
        else {
            panic!("缺少 15")
        };
        assert_eq!(data.len(), 17);
        let mut packet = pkt.clone();
        packet.identity = [passive_network(2), 7];
        assert_eq!(packet.direction, ObjectDirection::Neutral);
        let body = packet.message_with_additional_data(data).body;
        assert!(!remote.receive_satellite(&body, 2)?);
        cast(&mut remote, true)?;
        assert!(remote.objects.instances.is_empty());
        assert!(!remote.receive_satellite(&body, 3)?);
        assert!(
            !remote.receive_satellite(&packet.message_with_additional_data(&data[1..]).body, 2)?
        );
        assert!(remote.receive_satellite(&body, 2)?);
        assert!(!remote.receive_satellite(&body, 2)?);
        assert_eq!(
            remote.objects.instances[0].network_identity(),
            Some(packet.identity)
        );
        assert!(remote.objects.instances[0].stationary_creation.is_none());
        // 客户端先退出旧房动作，再由 party::place → place_in_scene 按随行表清理物件。
        for actor in [&mut p, &mut remote] {
            actor.leave_room_objects(10)?;
            assert_eq!(actor.runtime.action.state, CharacterState::Standing);
            assert!(actor.runtime.cursor_position().is_none());
            actor.place_in_scene(9, 10, [420, 340])?;
            assert_eq!(actor.runtime.position(), [420, 340, 0]);
            assert!(actor.objects.instances.is_empty());
        }
        assert!(!remote.receive_satellite(&body, 2)?);
        // 15 在出手后尚未送达即过图，也不能把上一房间的待建物件带入新房。
        remote.update(10, &Default::default(), None)?;
        cast(&mut remote, false)?;
        cast(&mut remote, true)?;
        remote.leave_room_objects(20)?;
        remote.place_in_scene(10, 20, [320, 300])?;
        assert!(!remote.receive_satellite(&body, 2)?);
        assert!(remote.objects.instances.is_empty());
    }
    Ok(())
}

/// 不同等级、正反朝向、矩形边缘、队友、排除位、扫描间隔和被动撤销。
#[test]
fn gunner_launcher_satellite_radar() -> Result<()> {
    let a = crate::test_archive()?;
    for (level, near, far, half, rate) in [(1, 400, 1000, 15, -5.), (2, 363, 1000, 17, -10.)] {
        for (facing, sign) in [(MovementDirection::Right, 1), (MovementDirection::Left, -1)] {
            let mut p = actor(&a, level, false)?;
            p.runtime.resources.facing = facing;
            assert!(p.has_auras());
            let owner = AuraActor {
                identity: p.runtime.network_identity.unwrap(),
                position: [1200, 300, 0],
                team: 1,
                excluded: false,
            };
            let mut actors = vec![owner];
            for (x, y) in [
                (near, half),
                (far, -half),
                (near - 1, 0),
                (far + 1, 0),
                (near, half + 1),
                (-near, 0),
                (near, 0),
                (near, 0),
            ] {
                actors.push(AuraActor {
                    identity: [1, actors.len() as u16],
                    position: [1200 + x * sign, 300 + y, 500],
                    team: 2,
                    excluded: false,
                });
            }
            actors[7].team = owner.team;
            actors[8].excluded = true;
            // 把 S0 缩到小于远端 L2；减益仍取 L2，而右缘的名字按 S0 撤销。
            p.runtime
                .skills
                .skills
                .get_mut(&RADAR)
                .unwrap()
                .data
                .static_data[0] = near;
            let mut changes = AuraChanges::default();
            for now in [0, 249, 250] {
                changes.begin(&actors);
                changes.source(&p.runtime, 3);
                p.advance_skill_auras(now, owner, &actors, &mut changes);
                p.gunner_actions.satellite.as_mut().unwrap().advance_marks(now)?;
                if now == 0 {
                    assert!(
                        p.radar_contacts(1)
                            .any(|c| c.id == [1, 1] && c.label && c.mark.is_some())
                    );
                    assert!(
                        p.radar_contacts(1)
                            .any(|c| c.id == [1, 2] && !c.label && c.mark.is_some())
                    );
                    assert!(
                        p.radar_contacts(1)
                            .any(|c| c.id == [1, 3] && c.label && c.mark.is_none())
                    );
                    assert!(p.radar_contacts(2).next().is_none());
                }
                let mut out = Vec::new();
                changes.append_to(&mut out);
                assert_eq!(out.len(), if now < 250 { 2 } else { 0 }, "{out:?}");
                for (id, status) in out {
                    assert!(matches!(id, [1, 1 | 2]));
                    assert_eq!(status.value, rate);
                    assert_eq!(status.kind, 27);
                }
                actors[1].position = owner.position;
                actors[2].position = owner.position;
            }
            p.runtime.skills.skills.get_mut(&RADAR).unwrap().level = 0;
            assert!(!p.has_auras());
        }
    }
    Ok(())
}

/// 882090 输入方向与角色面向相互独立。首拍安装速度，次拍读取 S7、S8 及动作倍率。
#[test]
fn gunner_launcher_satellite_cursor() -> Result<()> {
    let a = crate::test_archive()?;
    for (dir, sign) in [(MovementDirection::Left, -1), (MovementDirection::Right, 1)] {
        let mut p = actor(&a, 1, false)?;
        let s = p.runtime.skills.skills.get_mut(&LASER).unwrap();
        s.data.static_data[7] = 310;
        s.data.static_data[8] = 120;
        p.runtime.resources.facing = if sign < 0 {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        cast(&mut p, false)?;
        let [sx, sy] = [310, 120].map(|n| n * p.runtime.movement.animation_rate / 1000);
        let c = p.runtime.cursor_effects().next().unwrap();
        assert!(c.path.ends_with("/gunneraimpointmark.ani"));
        assert_eq!(c.animation.flip_type, Some(1));
        let [x, y] = p.runtime.cursor_position().unwrap();
        p.runtime.resources.input_directions = [dir, MovementDirection::Up];
        p.runtime.advance_target_cursor(0)?;
        p.runtime.advance_target_cursor(100)?;
        let [xx, yy] = p.runtime.cursor_position().unwrap();
        assert_eq!(
            xx - x,
            crate::physics::round_coordinate(sign as f32 * sx as f32 * 0.08)
        );
        assert_eq!(
            yy - y,
            crate::physics::round_coordinate(-(sy as f32) * 0.08)
        );
        cast(&mut p, true)?;
        assert_eq!(p.objects.instances[0].position(), [xx, yy, 0]);
        assert!(p.runtime.cursor_position().is_none());
    }
    Ok(())
}

/// 04 由控制端的实际 15 标识产生。近敌在右，血量权重较大的远敌在左，接收席不自行选敌。
#[test]
fn gunner_launcher_satellite_tracking() -> Result<()> {
    use crate::{
        action::{Candidate, Key, Kind},
        passive_object::HoldTarget,
    };
    use dnf_protocol::peer::ObjectMessage;
    let a = crate::test_archive()?;
    let owner = [0x111, 10000];
    for (reference, sign) in [(100, -1.), (1000, 1.)] {
        let mut p = actor(&a, 1, false)?;
        let mut peer = actor(&a, 1, true)?;
        let mut entries = vec![];
        let mut holds = vec![];
        for (uid, x, hp) in [(1, 400, 100), (2, 100, 500), (3, 200, 99999)] {
            let id = [0x211, uid];
            entries.push(Candidate {
                key: Key::Monster(id),
                network: Some(id),
                kind: Kind::Monster(1),
                team: Some(100),
                position: [x, 300, 0],
                right: true,
                level: 1,
                hp: Some(hp),
                max: Some(hp),
                mp: None,
                alive: true,
                confused: false,
                master: None,
                ai_target: None,
                attack: None,
                velocity: None,
            });
            holds.push(HoldTarget {
                key: Key::Monster(id),
                height: 80,
                hittable: uid != 3,
                grabbable: false,
                grabbable_without_flag: false,
            });
        }
        entries.push(Candidate {
            key: Key::Character(owner),
            network: Some(owner),
            kind: Kind::Character(2),
            team: Some(0),
            position: [300, 300, 0],
            ..entries[0]
        });
        p.objects.install_scene(owner, false, entries.into());
        p.objects.hold_targets = holds.into();
        p.objects.reference_hp = Some(reference);
        for player in [&mut p, &mut peer] {
            player
                .runtime
                .skills
                .skills
                .get_mut(&LASER)
                .unwrap()
                .data
                .static_data[5] = 80;
            cast(player, false)?;
            cast(player, true)?;
        }
        let mut out = vec![];
        p.objects.publish_creations(1, &mut out)?;
        assert_eq!(out.len(), 1);
        assert!(peer.receive_satellite(&out.pop().unwrap().body, 1)?);
        let mut moving = false;
        for now in (0..=3000).step_by(20) {
            p.objects.advance(now, [300, 300, 0], true)?;
            peer.objects.advance(now, [300, 300, 0], true)?;
            peer.objects
                .collect_native_motion(owner, [0, 0], 1, now, &mut out);
            assert!(out.is_empty());
            p.objects
                .collect_native_motion(owner, [0, 0], 1, now, &mut out);
            for msg in out.drain(..) {
                let Some(ObjectMessage::Motion(pkt)) =
                    ObjectMessage::decode(&msg, [0, 0], owner, |id| {
                        peer.objects.native_motion(id)
                    })?
                else {
                    panic!("缺少物件 04")
                };
                assert_eq!(
                    peer.objects.receive_native_motion(10000, 0, &pkt)?,
                    Some(false)
                );
                assert_eq!(
                    peer.objects.receive_native_motion(10000, 1, &pkt)?,
                    Some(true)
                );
                if !moving && pkt.velocity[0] != 0. {
                    moving = true;
                    assert_eq!(pkt.velocity, [80. * sign, 0., 0.]);
                }
            }
            let local = &p.objects.instances[0];
            let other = &peer.objects.instances[0];
            assert_eq!(local.motion.velocity, other.motion.velocity);
            assert!((local.motion.position[0] - other.motion.position[0]).abs() < 0.11);
            if moving {
                break;
            }
        }
        assert!(moving);
    }
    Ok(())
}

/// 4D9B00 在决斗场先作等级换算，出手而非准备时取得命中率和攻击增益。
#[test]
fn gunner_launcher_satellite_pvp_and_buff() -> Result<()> {
    let a = crate::test_archive()?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut p = actor(&a, 1, false)?;
    let mut peer = actor(&a, 1, true)?;
    for actor in [&mut p, &mut peer] {
        actor.install_pvp_skills(&a, &table, &[])?;
        let s = &actor.runtime.skills.skills[&LASER];
        assert_eq!(
            [s.level_data(0, 1, None), s.level_data(1, 1, None)],
            [1188, 238]
        );
        cast(actor, false)?;
        actor
            .runtime
            .common_skills
            .timed_projection(62, 0, 10000, vec![])
            .parameters = [23, 17];
        cast(actor, true)?;
    }
    let source = &p.runtime.skills.skills[&LASER];
    let expected = [0, 1].map(|i| {
        (f64::from(source.fixed_damage(i, Some(&mut p.skill_environment.modifier)))
            * f64::from(1.17_f32)) as i32
    });
    let mut messages = vec![];
    p.objects.publish_creations(0, &mut messages)?;
    let body = &messages[0].body;
    let (_, data) = StationaryObjectPacket::<0>::decode_stationary_data(body)?;
    assert_eq!(data.len(), 21);
    for (i, damage) in expected.into_iter().enumerate() {
        assert_eq!(
            i32::from_le_bytes(data[i * 4..i * 4 + 4].try_into()?),
            damage
        );
    }
    assert!((f32::from_le_bytes(data[17..].try_into()?) + 2.3).abs() < 0.001);
    assert!(peer.receive_satellite(body, 0)?);
    assert_eq!(
        p.objects.instances[0].attack.as_ref().unwrap().damage,
        peer.objects.instances[0].attack.as_ref().unwrap().damage
    );
    Ok(())
}

/// 5781B0 的同类比较保留被命中的旧来源。仅在扫描时才允许另一队员接管，死亡撤销。
#[test]
fn gunner_launcher_satellite_radar_party() -> Result<()> {
    let a = crate::test_archive()?;
    let mut first = actor(&a, 1, false)?;
    let mut second = actor(&a, 2, true)?;
    second.runtime.network_identity = Some([0x111, 10001]);
    for p in [&mut first, &mut second] {
        p.runtime.resources.facing = MovementDirection::Right;
    }
    let owner = AuraActor {
        identity: first.runtime.network_identity.unwrap(),
        team: 0,
        position: [300, 300, 0],
        excluded: false,
    };
    let partner = AuraActor {
        identity: second.runtime.network_identity.unwrap(),
        ..owner
    };
    let target = AuraActor {
        identity: [1, 1],
        team: 1,
        position: [800, 300, 0],
        excluded: false,
    };
    let mut scene = [owner, partner, target];
    let mut changes = AuraChanges::default();
    for (now, expected) in [
        (0, Some(-5.)),
        (249, Some(-5.)),
        (250, Some(-10.)),
        (251, None),
    ] {
        if now > 0 {
            scene[0].position[0] = 490;
        }
        if now == 251 {
            second.runtime.hp.dead = true;
        }
        changes.begin(&scene);
        for (p, source) in [(&mut first, scene[0]), (&mut second, scene[1])] {
            changes.source(&p.runtime, 3);
            p.advance_skill_auras(now, source, &scene, &mut changes);
        }
        let mut out = vec![];
        changes.append_to(&mut out);
        assert_eq!(out.len(), usize::from(expected.is_some()));
        assert_eq!(
            out.first().map(|(id, s)| (*id, s.kind, s.value)),
            expected.map(|v| (target.identity, 27, v))
        );
    }
    Ok(())
}

/// 拒收不完整或数值不符的准备时保留原施法的附层、准星和最终光柱落点。
#[test]
fn gunner_launcher_satellite_rejected_preparation_keeps_cursor() -> Result<()> {
    let a = crate::test_archive()?;
    for dir in [MovementDirection::Right, MovementDirection::Left] {
        let mut p = actor(&a, 1, false)?;
        cast(&mut p, false)?;
        p.runtime.resources.input_directions = [dir, MovementDirection::Up];
        p.runtime.advance_target_cursor(0)?;
        p.runtime.advance_target_cursor(100)?;
        let [x, y] = p.runtime.cursor_position().unwrap();
        assert_ne!([x, y], [300, 300]);
        let attached = p.effects.snapshot_layers();
        let mut wrong = arguments(&p.runtime.skills.skills[&LASER], &mut p.skill_environment);
        wrong[3] += 1;
        for arguments in [vec![0, 0, LASER], wrong, vec![2], vec![1, 0]] {
            let result = p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments,
                priority: 1,
                sent: true,
            });
            assert!(result.is_err());
            assert_eq!(p.runtime.cursor_position(), Some([x, y]));
            assert_eq!(p.effects.snapshot_layers(), attached);
            assert_eq!(p.runtime.casting.unwrap().phase, CastingPhase::Preparing);
            assert!(p.objects.instances.is_empty());
        }
        cast(&mut p, true)?;
        assert_eq!(p.objects.instances.len(), 1);
        assert_eq!(p.objects.instances[0].position(), [x, y, 0]);
        assert!(p.runtime.cursor_position().is_none());
    }
    Ok(())
}
