//! 魔道施法向量、物件附加区、原工厂和人偶召唤回放。
use super::*;
use crate::character::{StateRequest, movement::MovementDirection};
use dnf_protocol::peer::{
    ObjectDirection, ParticleMovement, PassiveObjectPacket, StationaryObjectPacket,
};

/// 使用职业四、原 CHR 与实际技能装入流程，观察席只接收 05。
fn witch(pvf: &Archive, weapon: usize, right: bool, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 3, [400., 230., 0.], weapon, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.runtime.controlling = !remote;
    p.objects.install_scene([0x111, 11], remote, [].into());
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.install_skills(
        pvf,
        &[
            [43, 5],
            [87, 1],
            [88, 1],
            [89, 3],
            [93, 3],
            [99, 1],
            [101, 1],
        ],
    )?;
    Ok(p)
}

/// 实验档位来自第一次施法，释放向量不追加抽签。
fn cast(p: &mut PlayerCharacter, id: i32, grade: i32) -> Result<()> {
    for arguments in [
        vec![
            0,
            0,
            id,
            600,
            600,
            if id == 99 { 2 } else { 0 },
            4,
            4,
            1000,
            1000,
            -1,
            0,
            0,
            grade,
        ],
        vec![1, 0],
    ] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}

/// 五个武器种类走实际快捷栏，核对准备帧、消耗和携带的唯一一次抽签。
#[test]
fn witch_potion_keyboard() -> Result<()> {
    let (a, _, _, _) = placement_fixture(7106, 0, 60)?;
    for weapon in 0..=4 {
        for id in [43, 99, 101] {
            let mut p = witch(&a, weapon, true, false)?;
            let input = &mut p.runtime.skill_input;
            let n = input
                .entries
                .iter()
                .position(|v| *v == Some(id))
                .context("missing skill entry")?;
            input.entries.swap(0, n);
            let mp = p.usage.mp.value;
            let mut devices = crate::input::BindingInputContext::default();
            devices
                .primary
                .set_key(p.skill_environment.bindings.shortcuts[0], true);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut devices, &mut p.runtime, true);
            p.update(10, &held, None)?;
            let req = p
                .runtime
                .pending_request()
                .with_context(|| format!("missing {id} request on {weapon}"))?;
            assert_eq!(req.state, CharacterState::Casting);
            assert_eq!(&req.arguments[..3], &[0, 0, id]);
            assert_eq!(req.arguments[5], if id == 99 { 2 } else { 0 });
            assert_eq!(&req.arguments[6..13], &[4, 4, 1000, 1000, -1, 0, 0]);
            assert_eq!(req.arguments.len(), 14);
            assert!((0..=2).contains(&req.arguments[13]));
            assert!(p.usage.mp.value < mp);
        }
    }
    Ok(())
}

/// 15h 的首对象和所有子对象按生产顺序进入观察席。错误宽度、错席和重复创建均拒绝。
#[test]
fn witch_potion_field_peers() -> Result<()> {
    let (a, _, mut b, party) = placement_fixture(7106, 0, 60)?;
    b.install_control(11, Some(party), 0);
    for id in [99, 101] {
        for grade in 0..=2 {
            for right in [true, false] {
                let mut actor = witch(&a, 4, right, false)?;
                let mut peer = witch(&a, 4, right, true)?;
                let x = if right { 500 } else { 300 };
                let m = &mut b.monsters[0];
                m.position = [x as f32, 230., 0.];
                m.team = 0;
                let mut victim = m.instance_candidate();
                victim.team = Some(0);
                let owner = crate::action::Candidate {
                    key: crate::action::Key::Character([0x111, 11]),
                    network: Some([0x111, 11]),
                    team: Some(100),
                    kind: crate::action::Kind::Character(3),
                    position: actor.runtime.position(),
                    ..victim
                };
                for p in [&mut actor, &mut peer] {
                    p.objects.install_scene(
                        [0x111, 11],
                        !p.runtime.controlling,
                        [owner, victim].into(),
                    );
                    cast(p, id, grade)?;
                }
                assert!(peer.objects.instances.is_empty());
                let mut msgs = Vec::new();
                actor.objects.publish_creations(0, &mut msgs)?;
                let body = &msgs[0].body;
                if id == 99 {
                    let msg = StationaryObjectPacket::<23>::decode_body(body)?;
                    assert_eq!(msg.position, [x, 230, 200]);
                    assert_eq!(msg.index, 23041);
                    assert_eq!(msg.data[14], grade as u8);
                    let w = |i: usize| u16::from_le_bytes(msg.data[i..i + 2].try_into().unwrap());
                    assert_eq!(
                        [w(0), w(2), w(4), w(6), w(8), w(10), w(12)],
                        [
                            8200,
                            280,
                            330,
                            100,
                            1300,
                            [210, 234, 257][grade as usize],
                            650
                        ]
                    );
                    assert_eq!([w(15), w(17), w(19), w(21)], [10000, 10, 504, 5]);
                } else {
                    let msg = StationaryObjectPacket::<3>::decode_body(body)?;
                    assert_eq!(msg.index, 23046);
                    assert_eq!(msg.data[2], grade as u8);
                    assert_eq!(u16::from_le_bytes(msg.data[..2].try_into()?), 1767);
                }
                assert!(!peer.receive_mage_stationary_body(body, 1, 0)?);
                let mut damaged = body.clone();
                let n = damaged.len() - 4;
                damaged[n] ^= 1;
                assert!(!peer.receive_mage_stationary_body(&damaged, 0, 0)?);
                assert!(peer.receive_mage_stationary_body(body, 0, 0)?);
                assert!(!peer.receive_mage_stationary_body(body, 0, 0)?);
                let mut replay = body.clone();
                replay[19] ^= 1;
                assert!(!peer.receive_mage_stationary_body(&replay, 0, 0)?);
                let mut children = vec![];
                let mut visible = false;
                let mut hits = false;
                for t in (10..=10000).step_by(20) {
                    for p in [&mut actor, &mut peer] {
                        p.update(t, &Default::default(), None)?;
                    }
                    let mut pending = vec![];
                    actor.objects.publish_creations(0, &mut pending)?;
                    pending.extend(actor.objects.take_messages());
                    actor.objects.publish_removals(&mut pending)?;
                    for msg in pending {
                        if msg.opcode == CREATE_PASSIVE_OBJECT {
                            let h = dnf_protocol::peer::PassiveObjectHeader::decode(&msg.body)?;
                            children.push(h.index);
                            assert!(!peer.receive_mage_stationary_body(&msg.body, 1, t)?);
                            assert!(
                                peer.receive_mage_stationary_body(&msg.body, 0, t)?,
                                "failed child {} grade {grade}",
                                h.index
                            );
                            assert!(!peer.receive_mage_stationary_body(&msg.body, 0, t)?);
                        } else if msg.opcode == DESTROY_OBJECT {
                            peer.objects
                                .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?;
                        }
                    }
                    for o in &peer.objects.instances {
                        if o.dead {
                            continue;
                        }
                        hits |= o.attack_enabled && !o.attack_boxes().is_empty();
                        match o.definition.index {
                            23041 => {
                                assert_eq!(o.acid_changes().is_some(), grade != 0);
                                visible |=
                                    o.motion_emitters.len() == if grade == 0 { 2 } else { 3 };
                            }
                            23044 => {
                                let atk = o.attack.as_ref().unwrap();
                                assert_eq!(atk.damage, 321.);
                                if grade == 2 {
                                    assert_eq!(atk.active_status[0].level, 33);
                                    assert_eq!(atk.active_status[0].parameters, [64, 13, 1, 1000]);
                                }
                                visible |= o.attached.iter().any(|l| l.layer < 0);
                            }
                            23045 => visible = true,
                            _ => {}
                        }
                    }
                }
                assert!(
                    visible && hits,
                    "id={id} grade={grade} visible={visible} hits={hits}"
                );
                match (id, grade) {
                    (101, 0) => assert_eq!(children, [23045, 23045]),
                    (101, _) => assert_eq!(children, [23044]),
                    (99, 2) => {
                        assert!(!children.is_empty() && children.iter().all(|v| *v == 23042))
                    }
                    _ => assert!(children.is_empty()),
                }
                assert!(actor.objects.instances.iter().all(|o| o.dead));
            }
        }
    }
    Ok(())
}

/// 23017 着地后，真实 60010 同时接收档位和 88 的持续增量。1A 再按、到期、受击死亡共享爆炸。
#[test]
fn witch_potion_doll_peers() -> Result<()> {
    let (a, room, _, party) = placement_fixture(7106, 0, 60)?;
    let maps = MapCatalog::load(&a)?;
    for grade in 0..=2 {
        let mut host = Battle::load(&a, &maps, &room, false, 0)?;
        let mut replica = Battle::load(&a, &maps, &room, false, 0)?;
        host.install_control(11, Some(party), 0);
        replica.install_control(22, Some(party), 0);
        let mut actor = witch(&a, 4, true, false)?;
        let mut peer = witch(&a, 4, true, true)?;
        for p in [&mut actor, &mut peer] {
            cast(p, 43, grade)?;
        }
        host.install_native_targets(&mut actor, &[])?;
        replica.install_native_targets(&mut peer, &[])?;
        let mut msgs = vec![];
        actor.objects.publish_creations(0, &mut msgs)?;
        let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msgs[0].body)?;
        assert_eq!(p.data, [grade as u8]);
        assert_eq!((p.index, p.parameter), (23017, 25));
        assert!(peer.receive_mage_moving(p, 0, 0)?);
        msgs.clear();
        for now in (1..2000).step_by(10) {
            actor.update(now, &Default::default(), Some(&room.collision))?;
            host.deliver_player_dolls(&a, &room.collision, &mut actor, now, &mut msgs)?;
            if msgs.iter().any(|m| m.opcode == SUMMON_MONSTER) {
                break;
            }
        }
        let p = SummonPacket::decode_body(
            &msgs
                .iter()
                .find(|m| m.opcode == SUMMON_MONSTER)
                .context("missing improved doll")?
                .body,
        )?;
        assert_eq!(p.monsters[0].factory_argument, grade as u32);
        assert!(replica.receive_summon(&a, &room.collision, &peer, p, 1000)?);
        host.distribute(&actor, &[], 1000);
        let mut assignments = vec![];
        host.publish_masters(&mut assignments)?;
        for assignment in assignments {
            if let Some(msg @ ObjectMessage::SetMaster { .. }) =
                ObjectMessage::decode(&assignment, [0; 2], [0x111, 11], |_| None)?
            {
                assert!(replica.receive_object(11, msg, &room.collision)?);
            }
        }
        let m = host
            .monsters
            .iter_mut()
            .find(|m| m.info.monster_index == 60010)
            .unwrap();
        assert_eq!(m.master(), Some(11));
        assert_eq!(m.doll_parameters(), Some([10250, 216, 1096]));
        assert!(
            m.attack_body()
                .body
                .contains(["failed1", "normal1", "great1"][grade as usize])
        );
        assert_eq!(m.display().categories.contains(&24), grade == 0);
        // 正式客户端 40 毫秒离屏采样。两个符号先结束，区域槽必须保留到自己的循环切换。
        for elapsed in (0..=4200).step_by(40) {
            m.advance_native_appendage_layers(m.created + elapsed)?;
            assert_eq!(m.doll_layers().take(3).count(), 3);
        }
        let loops = m
            .doll_layers()
            .take(3)
            .map(|(a, _)| a.path.as_str())
            .collect::<Vec<_>>();
        assert!(loops.iter().all(|p| p.contains("loop")), "{loops:?}");
        m.advance_doll_motion(&room.collision, 20, true)?;
        assert_eq!(m.attack_motion.axes.is_some(), grade != 0);
        if grade != 0 {
            let mut packets = vec![];
            m.collect([0x111, 11], [0; 2], m.created + 20, &mut packets)?;
            let mut received = false;
            for msg in packets {
                if let Some(ObjectMessage::Motion(p)) =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| replica.motion(id))?
                {
                    assert!(replica.receive_object(
                        11,
                        ObjectMessage::Motion(p),
                        &room.collision
                    )?);
                    received = true;
                }
            }
            assert!(received);
            let remote = replica
                .monsters
                .iter_mut()
                .find(|x| x.identity() == m.identity())
                .unwrap();
            assert_eq!(remote.state, State::Waiting);
            let axes = remote.attack_motion.axes.context("missing observer axes")?;
            assert_eq!(axes[0].velocity, m.attack_motion.axes.unwrap()[0].velocity);
            remote.advance_doll_motion(&room.collision, 40, false)?;
            m.advance_doll_motion(&room.collision, 40, true)?;
            assert_eq!(remote.position(), m.position());
        }
        if grade == 1 {
            let input = &mut actor.runtime.skill_input;
            let n = input.entries.iter().position(|v| *v == Some(43)).unwrap();
            input.entries.swap(0, n);
            input.shortcuts_pressed[0] = true;
            let mp = actor.usage.mp.value;
            let recall = m
                .recall_doll(&mut actor)?
                .context("missing original recall")?;
            assert_eq!(actor.usage.mp.value, mp);
            assert!(replica.receive_doll_recall(11, recall));
            m.advance_doll(true, true, m.created + 4300)?;
        } else if grade == 2 {
            m.assign_act_hp(0, m.created + 4300)?;
        } else {
            m.advance_doll(true, true, m.created + 10250)?;
        }
        assert_eq!(m.hp, 0);
        for now in [11000, 11001] {
            host.advance_doll_auras(&mut actor, &[], &room.collision, now)?;
        }
        msgs.clear();
        actor.objects.publish_creations(0, &mut msgs)?;
        if grade == 0 {
            assert!(msgs.is_empty());
            continue;
        }
        assert_eq!(msgs.len(), 1);
        let explosion = StationaryObjectPacket::<2>::decode_body(&msgs[0].body)?;
        assert_eq!(explosion.direction, ObjectDirection::Neutral);
        assert_eq!(
            (
                explosion.index,
                explosion.parameter,
                u16::from_le_bytes(explosion.data)
            ),
            if grade == 1 {
                (23039, 1883, 150)
            } else {
                (23038, 2637, 200)
            }
        );
        assert!(peer.receive_mage_stationary_body(&msgs[0].body, 0, 11000)?);
        assert!(!peer.receive_mage_stationary_body(&msgs[0].body, 0, 11000)?);
    }
    Ok(())
}

/// 第一席接收第二席的真实 15、13，再由第一席回送 14。酸雨命中重置后仍只保留三层 A6。
#[test]
fn witch_potion_monster_hits() -> Result<()> {
    let (a, room, mut host, party) = map_fixture(3, 60)?;
    let mut guest = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    for b in [&mut host, &mut guest] {
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.position = [500., 230., 0.];
        m.next_think = i32::MAX;
        m.animation.advance(0)?;
    }
    let mut actor = witch(&a, 3, true, false)?;
    let mut peer = witch(&a, 3, true, true)?;
    for p in [&mut actor, &mut peer] {
        p.runtime.network_identity = Some([0x111, 22]);
        p.objects
            .install_scene([0x111, 22], !p.runtime.controlling, [].into());
        p.runtime.damage.clock = || 0;
        p.runtime.attributes.weapon_attack[1].base = 100;
        p.refresh_attributes()?;
        cast(p, 99, 1)?;
    }
    let mut messages = vec![];
    actor.objects.publish_creations(1, &mut messages)?;
    assert!(peer.receive_mage_stationary_body(&messages[0].body, 1, 0)?);
    let mut hits = 0;
    for now in (10..4500).step_by(20) {
        for p in [&mut actor, &mut peer] {
            p.update(now, &Default::default(), None)?;
        }
        let o = &peer.objects.instances[0];
        let m = &host.monsters[0];
        if !o.attack_enabled {
            continue;
        }
        let Some(bounds) = intersect_animation_boxes(
            &o.attack_boxes(),
            o.position(),
            o.motion.right,
            &m.animation.current_frame().unwrap().damage_boxes,
            m.position(),
            m.right,
        ) else {
            continue;
        };
        let attacker = o.peer_id.unwrap();
        let target = m.identity();
        let p = crate::global::network::SendHitObjectPacketWithNoStuck(
            &mut peer, attacker, target, bounds,
        );
        let p = HitPacket::decode_body(&p.encode_body())?;
        if !host.receive_hit(&mut peer, p.clone())? {
            continue;
        }
        assert!(!host.receive_hit(&mut peer, p)?);
        let reports = host.monsters[0].take_damage_reports();
        assert_eq!(reports.len(), 1);
        let report = HpDamagePacket::decode_body(&reports[0].message().body)?;
        assert!(report.damage > 0 && report.applied > 0);
        assert!(guest.receive_damage(11, report, &room.collision)?);
        assert_eq!(host.monsters[0].hp, guest.monsters[0].hp);
        hits += 1;
        assert_eq!(host.monsters[0].changes.len(), hits.min(3));
        if hits == 4 {
            break;
        }
    }
    assert_eq!(hits, 4);
    Ok(())
}

/// 69BEF0 地面条件、入口注册、三项同源覆盖、250 毫秒退出和 220 半径边界。
#[test]
fn witch_potion_lava_aura() -> Result<()> {
    use crate::character::equipment_effects::{AuraActor, AuraChanges};
    let (a, _, _, _) = map_fixture(3, 60)?;
    let mut p = witch(&a, 2, true, false)?;
    cast(&mut p, 101, 1)?;
    for now in (10..2000).step_by(20) {
        p.update(now, &Default::default(), None)?;
    }
    assert!(p.has_auras());
    let mut targets = [(220, 0, 1), (221, 0, 1), (0, 1, 1), (0, 0, 0)]
        .into_iter()
        .enumerate()
        .map(|(i, (x, z, team))| AuraActor {
            identity: [9, i as u16],
            position: [560 + x, 245, z],
            team,
            excluded: false,
        })
        .collect::<Vec<_>>();
    let mut changes = AuraChanges::default();
    for now in [2000, 2249, 2250] {
        changes.begin(&targets);
        p.objects.scan_object_auras(now, 0, &targets, &mut changes);
        let mut result = vec![];
        changes.append_to(&mut result);
        if now < 2250 {
            assert_eq!(
                result
                    .iter()
                    .map(|(id, c)| (*id, c.kind, c.value))
                    .collect::<Vec<_>>(),
                [([9, 0], 11, -250.), ([9, 0], 8, -100.), ([9, 0], 20, -5.)]
            );
        } else {
            assert!(result.is_empty());
        }
        targets[0].position[2] = 1;
    }
    Ok(())
}
