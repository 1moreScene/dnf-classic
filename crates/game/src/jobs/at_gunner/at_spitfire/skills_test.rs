//! 真实技能读取、快捷键、指令、双方 05h/15h 与附着物件的消耗边界。
use super::*;
use crate::{
    character::{StateRequest, active_status::ActiveStatuses, input::LogicalKey},
    input::BindingInputContext,
};
use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;

const OWNER: [u16; 2] = [0x111, 11];

/// 运行目录中的原版 PVF。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 按照同一份选人数据初始化控制角色和观察席。
fn actor(a: &Archive, rank: u8, remote: bool, right: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [400., 230., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.objects.install_scene(OWNER, remote, [].into());
    p.install_skills(a, &[[98, rank], [99, 1], [57, 5]])?;
    p.runtime.skill_input.entries[0] = Some(EMP);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    Ok(p)
}

/// 依次经过物理按键采样、状态队列和本机通知。
fn step(
    p: &mut PlayerCharacter,
    d: &mut BindingInputContext,
    t: i32,
    key: Option<i32>,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    for &k in b.keys.values().map(|v| &v.key).chain([&b.shortcuts[0]]) {
        d.primary.set_key(k, key == Some(k));
    }
    let held = b.sample(d, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}

/// 05h 准备取实际施法时间，出手另由控制席的通知队列投递。
fn prepare(p: &mut PlayerCharacter) -> Result<()> {
    let args = arguments(&p.runtime.skills.skills[&EMP], &mut p.skill_environment).to_vec();
    p.receive_state(&StateRequest {
        state: CharacterState::Casting,
        arguments: args,
        priority: 1,
        sent: true,
    })
}

/// 从输入到实际定点物件，准备时打断不得创建，持续按住也不能重复扣除或重投。
#[test]
fn at_spitfire_emp_input() -> Result<()> {
    let a = archive()?;
    for (command, interrupt) in [(false, false), (true, false), (false, true)] {
        let mut p = actor(&a, 1, false, true)?;
        let b = &p.skill_environment.bindings;
        let key = |k: LogicalKey| b.keys[&(k as i32)].key;
        let keys = if command {
            vec![
                key(LogicalKey::Up),
                key(LogicalKey::Up),
                key(LogicalKey::Down),
                key(LogicalKey::Down),
                key(LogicalKey::Skill),
            ]
        } else {
            vec![b.shortcuts[0]]
        };
        let mut d = BindingInputContext::default();
        step(&mut p, &mut d, 0, None)?;
        let before = p.usage.mp.value;
        for (i, k) in keys.into_iter().enumerate() {
            let t = i as i32 * 40 + 10;
            step(&mut p, &mut d, t, Some(k))?;
            step(&mut p, &mut d, t + 20, None)?;
        }
        assert_eq!(
            p.runtime.casting.map(|c| c.skill),
            Some(EMP),
            "command={command} {:?}",
            p.runtime.action.state
        );
        assert!(p.objects.instances.is_empty());
        assert!(p.runtime.skills.skills[&EMP].isInCoolTime(200));
        assert!(p.usage.mp.value < before);
        let debit = p
            .skill_environment
            .inventory
            .take_request()
            .context("cube request")?;
        assert_eq!((debit.len(), debit[0].id, debit[0].amount), (1, 3037, 5));
        if interrupt {
            p.leave_room_objects(200)?;
            p.place_in_scene(1234, 200, [400, 230])?;
        }
        let mut thrown = false;
        for t in (210..=2200).step_by(20) {
            let shortcut = p.skill_environment.bindings.shortcuts[0];
            step(&mut p, &mut d, t, Some(shortcut))?;
            let count = p
                .objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 22278)
                .count();
            assert!(count <= 1);
            thrown |= count == 1;
        }
        assert_eq!(thrown, !interrupt);
        assert!(p.skill_environment.inventory.take_request().is_none());
    }
    Ok(())
}

/// 两席实际接收本机序列化的数据，检查朝向、额外区、席号、先后次序、重复和出手后换级。
#[test]
fn at_spitfire_emp_packets() -> Result<()> {
    let a = archive()?;
    for (seat, right, rank) in [(0, true, 1), (3, false, 2)] {
        let mut p = actor(&a, rank, false, right)?;
        let mut q = actor(&a, rank, true, right)?;
        for x in [&mut p, &mut q] {
            prepare(x)?;
            if rank == 2 {
                let d = &mut x.runtime.skills.skills.get_mut(&EMP).unwrap().data;
                for (i, col) in d.level_info.iter_mut().enumerate() {
                    col[1] = 1771 + i as i32;
                }
                d.static_data[1..8].copy_from_slice(&[2, 101, 97, 553, 193, 2345, 9765]);
            }
        }
        // 719A1D 在状态切换内创建母弹，向同一输出队列提交时不可套用末发先于收招的次序。
        let mut out = Vec::new();
        assert!(
            p.runtime
                .queue
                .addSetStatePacket(CharacterState::Casting, vec![1], 1, true, false)
        );
        p.apply_notifications(Some(&mut out))?;
        p.objects.publish_creations(seat, &mut out)?;
        assert_eq!(out[0].opcode, dnf_protocol::peer::SET_STATE);
        let state = dnf_protocol::peer::SetStatePacket::decode_body(&out[0].body)?;
        assert_eq!(state.arguments, [1]);
        // 04h 与出手分开发送，两次方向相反的回放都让观察席的坐标落后。
        q.runtime.physics.axes[0].position -= 13.;
        q.runtime.physics.axes[1].position += 4.;
        assert_ne!(p.runtime.position(), q.runtime.position());
        q.receive_state(&StateRequest {
            state: CharacterState::from_native(state.state.into()),
            arguments: state.arguments,
            priority: 1,
            sent: true,
        })?;
        for x in [&mut p, &mut q] {
            x.runtime
                .skills
                .skills
                .get_mut(&EMP)
                .unwrap()
                .data
                .level_info[0][rank as usize - 1] += 38;
        }
        assert!(q.objects.instances.is_empty());
        let v = out
            .iter()
            .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .collect::<Vec<_>>();
        assert_eq!(v.len(), 2);
        assert!(!q.receive_emp_storm(&v[1].body, seat, 2)?);
        assert!(!q.receive_emp_storm(&v[0].body, seat ^ 1, 2)?);
        let mut bad = v[0].body.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(q.receive_emp_storm(&bad, seat, 2).is_err());
        let body = StormPacket::decode_body(&v[0].body)?;
        let mut changed = body.clone();
        changed.data[0] ^= 1;
        assert!(!q.receive_emp_storm(&changed.message().body, seat, 2)?);
        let mut changed = body.clone();
        changed.direction = (!right).into();
        assert!(!q.receive_emp_storm(&changed.message().body, seat, 2)?);
        assert_eq!(
            body.position,
            if right {
                [700, 230, 600]
            } else {
                [207, 230, 553]
            }
        );
        assert_eq!(body.direction, right.into());
        let damage: Vec<_> = body.data[..16]
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        assert_eq!(
            damage,
            if rank == 1 {
                [1766., 1177., 9418., 2354.]
            } else {
                [1771., 1772., 1773., 1774.]
            }
        );
        for m in v {
            assert!(q.receive_emp_storm(&m.body, seat, 2)?);
            assert!(!q.receive_emp_storm(&m.body, seat, 2)?);
        }
        assert!(q.objects.take_messages().is_empty());
        for x in [&mut p, &mut q] {
            let [bomb, lightning] = x.objects.instances.as_slice() else {
                panic!("EMP children")
            };
            assert_eq!(bomb.motion.spawn.position, body.position.map(f32::from));
            assert_eq!(bomb.attack.as_ref().unwrap().damage, damage[0]);
            assert_eq!(lightning.attack.as_ref().unwrap().damage, damage[1]);
            let (id, n, i, d) = bomb.emp_lightning().unwrap();
            assert_eq!(Some(id), lightning.network_identity());
            assert_eq!(
                (n, i, d),
                if rank == 1 {
                    (20, 100, 20000)
                } else {
                    (2, 101, 9765)
                }
            );
            let mut statuses = ActiveStatuses::load(&a)?;
            let target = [111, 222];
            statuses.attach_emp(bomb, target, 1000);
            statuses.attach_emp(bomb, target, 1000);
            assert_eq!(statuses.emp.len(), 1);
            let contact = || lightning.area_contact_for(target, [0; 3], 0, !x.runtime.controlling);
            let at = [500, 230, 1];
            for (index, elapsed) in [(22279, 300), (46002, 301), (22280, i as i32 - 2)] {
                statuses.emp_object_hit(index, 1000 + elapsed, at, 87);
                assert!(contact().is_none());
            }
            for tick in 1..=n {
                let time = 999 + i as i32 * tick as i32;
                statuses.emp_object_hit(22280, time, at, 87);
                assert_eq!(contact().unwrap().center(), [500, 230, 44]);
                assert!(lightning.consume_triggered_contact(target));
                assert!(!lightning.consume_triggered_contact(target));
                statuses.emp_object_hit(22281, time, at, 87);
                assert!(contact().is_none());
            }
            statuses.expire_emp(1000 + i as i32 * n as i32);
            assert!(statuses.emp.is_empty());
            statuses.attach_emp(bomb, target, 12000);
            // 远端两轮 13h 在同一帧送达时，触发所用的接触点必须保留其原始先后次序。
            statuses.emp_object_hit(22280, 12000 + i as i32, at, 87);
            statuses.emp_object_hit(22281, 12000 + 2 * i as i32, [550, 210, 2], 98);
            assert_eq!(contact().unwrap().center(), [500, 230, 44]);
            assert!(lightning.consume_triggered_contact(target));
            assert_eq!(contact().unwrap().center(), [550, 210, 51]);
            statuses.expire_emp(12000 + d as i32);
            assert!(!lightning.consume_triggered_contact(target));
            assert!(statuses.emp.is_empty());
            x.leave_room_objects(32001)?;
            x.place_in_scene(1234, 32001, [400, 230])?;
            assert!(x.objects.instances.is_empty());
        }
    }
    Ok(())
}

/// 成长上限取觉醒列，竞技场同一百分比入口不附加固定伤害的第二次攻击等级比。
#[test]
fn at_spitfire_emp_pvp() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1, false, false)?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    p.install_pvp_skills(&a, &table, &[])?;
    let s = &p.runtime.skills.skills[&EMP];
    assert_eq!(s.start_cool_time_ms(1), 90000);
    let data = packet(&p.runtime, &mut p.skill_environment).data;
    for (i, raw) in [589, 392, 3139, 785].into_iter().enumerate() {
        assert_eq!(s.level_data(i as i32, 1, None), raw);
        let actual = f32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!(
            actual,
            s.attack_percent(i as i32, Some(&mut p.skill_environment)) as f32
        );
    }
    Ok(())
}

/// 同时学习四项战术技能和女枪觉醒，使用实发的 05、1A、15 检查共用出手和女枪差异。
#[test]
fn at_spitfire_regular_peer() -> Result<()> {
    use crate::{collision::CollisionBox, combat::target_kind::TargetKind};
    use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SET_STATE, SetStatePacket, SkillEffectPacket};
    let a = archive()?;
    use crate::jobs::gunner::spitfire::{C4, FLASH, NIEL};
    use dnf_protocol::peer::SpitfireObject;
    for (id, index) in [
        (48, 22253),
        (FLASH, SpitfireObject::FlashMine as u16),
        (C4, SpitfireObject::C4Remote as u16),
        (NIEL, SpitfireObject::NielScope as u16),
    ] {
        for right in [true, false] {
            let mut p = actor(&a, 1, false, right)?;
            let mut q = actor(&a, 1, true, right)?;
            for x in [&mut p, &mut q] {
                x.install_skills(
                    &a,
                    &[
                        [48, 1],
                        [FLASH as u8, 1],
                        [C4 as u8, 1],
                        [NIEL as u8, 1],
                        [90, 1],
                        [98, 1],
                        [99, 1],
                    ],
                )?;
                x.runtime.skill_input.entries[0] = Some(id);
                x.skill_camera_origin([0, 80]);
                x.update(0, &Default::default(), None)?;
                if id == 48 {
                    x.runtime
                        .skills
                        .skills
                        .get_mut(&48)
                        .unwrap()
                        .data
                        .level_info[0][0] = 937;
                }
            }
            let mut sent = false;
            let mut keys = BindingInputContext::default();
            for t in (10..=3200).step_by(10) {
                let mut out = vec![];
                let b = &mut p.skill_environment.bindings;
                keys.primary.set_key(b.shortcuts[0], t == 10);
                let held = b.sample(&mut keys, &mut p.runtime, true);
                p.update(t, &held, None)?;
                p.apply_notifications(Some(&mut out))?;
                q.update(t, &Default::default(), None)?;
                for msg in out.drain(..) {
                    if msg.opcode == SET_STATE {
                        let v = SetStatePacket::decode_body(&msg.body)?;
                        q.receive_state(&StateRequest {
                            state: CharacterState::from_native(v.state.into()),
                            arguments: v.arguments,
                            priority: 1,
                            sent: true,
                        })?;
                    } else if msg.opcode == CHANGE_SKILL_EFFECT && id == C4 {
                        let v = SkillEffectPacket::<0>::decode_body(&msg.body)?;
                        assert!(q.receive_empty_skill_effect(v)?);
                        assert!(!q.receive_empty_skill_effect(v)?);
                        for x in [&mut p, &mut q] {
                            assert!(
                                x.effects
                                    .animations
                                    .iter()
                                    .any(|e| e.path.ends_with("c4remote/throw.ani")
                                        && e.offset == [0, -7])
                            );
                            let hit = CollisionBox::from_bounds([445, 230, 40, 2, 2, 2]);
                            for _ in 0..2 {
                                x.gunner_body_contact(
                                    || {
                                        Some(crate::combat::target_kind::BodyTarget {
                                            key: Key::Monster([0x211, 1]),
                                            at: [445, 230, 0],
                                            height: 86,
                                            kind: TargetKind::Normal,
                                            armor: false,
                                        })
                                    },
                                    hit,
                                    false,
                                )?;
                            }
                        }
                        let gauge = p.tactical_gauge().unwrap();
                        let s = &p.runtime.skills.skills[&C4];
                        assert_eq!(
                            (gauge.stock, gauge.duration),
                            (s.static_data(2, None) - 1, s.static_data(1, None))
                        );
                        assert!(q.tactical_gauge().is_none());
                    }
                }
                p.objects.publish_creations(1, &mut out)?;
                for msg in out.iter().filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
                    let h = PassiveObjectHeader::decode(&msg.body)?;
                    assert_eq!(h.index, index);
                    assert!(!sent);
                    if id == 48 {
                        // 队友的动作帧抵达出手后，晚到的 15 仍核对这次出手，避免将临时增益重采样。
                        q.update(t + 15, &Default::default(), None)?;
                        assert!(
                            q.effects
                                .animations
                                .iter()
                                .any(|e| e.path.ends_with("crossshoot/atbody.ani"))
                        );
                        let v = StationaryObjectPacket::<7>::decode_body(&msg.body)?;
                        assert_eq!(v.parameter, 837);
                        assert_eq!(v.position, [if right { 465 } else { 335 }, 230, 94]);
                        q.runtime
                            .skills
                            .skills
                            .get_mut(&48)
                            .unwrap()
                            .data
                            .level_info[0][0] = 1054;
                        assert!(q.receive_spitfire_stationary(&msg.body, 1, t + 15)?);
                        assert!(!q.receive_spitfire_stationary(&msg.body, 1, t + 15)?);
                    } else if id == FLASH {
                        let v = StationaryObjectPacket::<18>::decode_body(&msg.body)?;
                        assert!(!q.receive_skill_object(v.clone(), 0, t)?);
                        assert!(q.receive_skill_object(v.clone(), 1, t)?);
                        assert!(!q.receive_skill_object(v, 1, t)?);
                    } else {
                        // C4 以命中受体为第二归属，准星仍为空归属。
                        let v = if id == C4 {
                            StationaryObjectPacket::<10>::decode_with_secondary(
                                &msg.body,
                                [0x211, 1],
                            )?
                        } else {
                            StationaryObjectPacket::<10>::decode_body(&msg.body)?
                        };
                        assert!(!q.receive_skill_object(v.clone(), 0, t)?);
                        assert!(q.receive_skill_object(v.clone(), 1, t)?);
                        assert!(!q.receive_skill_object(v, 1, t)?);
                    }
                    assert_eq!(p.objects.instances.len(), 1);
                    assert_eq!(q.objects.instances.len(), 1);
                    assert_eq!(
                        p.objects.instances[0].position(),
                        q.objects.instances[0].position()
                    );
                    sent = true;
                }
                if sent {
                    break;
                }
            }
            assert!(
                sent,
                "id={id} right={right} state={:?}",
                p.runtime.action.state
            );
            for x in [&mut p, &mut q] {
                x.leave_room_objects(3300)?;
                x.place_in_scene(1234, 3300, [400, 230])?;
                assert!(x.objects.instances.is_empty());
            }
        }
    }
    Ok(())
}
