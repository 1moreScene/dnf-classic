//! 一级技能分别进入真实 05、15h、命中与回收管线。原 x86 期待值见 test_elementalist_dark.py。
use super::*;
use crate::{
    character::{
        StateRequest, active_status::ActiveStatus, equipment_effects::AuraActor, pull::PullActor,
        state::CharacterState,
    },
    combat::target_kind::TargetKind,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, ParticleMovement,
    PassiveObjectPacket, SET_STATE, SetStatePacket, StationaryObjectPacket,
};

const OWNER: Identity = [0x111, 7];
const SEAT: u8 = 1;

/// 控制席与观察席共用首段和出手向量。故意让攻速、施放速度不同，58 的出手仍取原固定时间。
fn cast(a: &Archive, id: i32, weapon: usize, full: bool, peer: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [400., 230., 0.], weapon, 0, 60, 1)?;
    p.install_skills(a, &[[id as u8, 1]])?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.resources.facing = MovementDirection::Right;
    p.runtime.resources.attributes.attack_speed = 750;
    p.runtime.resources.attributes.cast_speed = 1250;
    p.runtime.controlling = !peer;
    p.objects.install_scene(OWNER, peer, [].into());
    let (prepare, release, motion, rate, limit) = match id {
        26 => (800, 700, 1, 4, 1000),
        31 => (200, 10000, 3, 4, 500),
        58 => (1200, 800, 1, 0, 1500),
        _ => unreachable!(),
    };
    for arguments in [
        vec![
            0, 0, id, prepare, release, motion, 4, rate, 1000, 1000, -1, limit,
        ],
        vec![1, if full { limit } else { 0 }],
    ] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 对象表原样发布创建、状态和销毁，包括同一长帧内的连续动作。
fn packets(p: &mut PlayerCharacter) -> Result<Vec<dnf_protocol::nudp::PeerMessage>> {
    let mut messages = Vec::new();
    p.objects.publish_creations(SEAT, &mut messages)?;
    messages.extend(p.objects.take_messages());
    p.objects.publish_removals(&mut messages)?;
    Ok(messages)
}

/// 五种武器、零蓄和满蓄：比较伤害、包内固定宽度、附层和跨端身份校验。
#[test]
fn mage_elementalist_dark_weapons_and_peer() -> Result<()> {
    let (a, _) = resources()?;
    for weapon in 0..=4 {
        for (id, index, initial, charged) in [
            (26, 23012, -50, 0),
            (31, 23015, 100, 300),
            (58, 23025, -70, -25),
        ] {
            for full in [false, true] {
                let mut local = cast(&a, id, weapon, full, false)?;
                let mut peer = cast(&a, id, weapon, full, true)?;
                assert!(peer.objects.instances.is_empty());
                let msg = packets(&mut local)?
                    .into_iter()
                    .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
                    .context("missing 15h")?;
                // 4FA410 与 4FA680 的 APC 创建限制必须让整条 15h 校验失败，不能静默成功。
                peer.objects
                    .install_creation_limits(Key::Character(OWNER), &[index as i32]);
                if id == 26 {
                    let packet =
                        PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                    assert!(!peer.receive_mage_moving(packet, SEAT, 0)?);
                } else {
                    assert!(!peer.receive_mage_stationary_body(&msg.body, SEAT, 0)?);
                }
                assert!(peer.objects.instances.is_empty());
                peer.objects
                    .install_creation_limits(Key::Character(OWNER), &[]);
                match id {
                    26 => {
                        let packet =
                            PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                        assert_eq!(packet.motion.life, if full { 7800 } else { 5300 });
                        assert_eq!(packet.data.len(), 4);
                        let mut invalid = packet.clone();
                        invalid.motion.life += 1;
                        assert!(!peer.receive_mage_moving(invalid, SEAT, 0)?);
                        assert!(peer.receive_mage_moving(packet.clone(), SEAT, 0)?);
                        assert!(!peer.receive_mage_moving(packet, SEAT, 0)?);
                    }
                    31 => {
                        let p =
                            StationaryObjectPacket::<2>::decode_with_secondary(&msg.body, OWNER)?;
                        assert_eq!(u16::from_le_bytes(p.data), if full { 1000 } else { 0 });
                        assert!(!peer.receive_mage_stationary_body(&p.message().body, SEAT, 0)?);
                        assert!(peer.receive_mage_stationary_body(&msg.body, SEAT, 0)?);
                    }
                    58 => {
                        let mut p = StationaryObjectPacket::<18>::decode_body(&msg.body)?;
                        let fields = p
                            .data
                            .chunks_exact(2)
                            .map(|v| u16::from_le_bytes([v[0], v[1]]))
                            .collect::<Vec<_>>();
                        assert_eq!(
                            fields,
                            if full {
                                [800, 400, 450, 180, 120, 60, 4000, 0, 300]
                            } else {
                                [800, 400, 450, 180, 80, 40, 3000, 0, 100]
                            }
                        );
                        p.data[2] ^= 1;
                        assert!(!peer.receive_mage_stationary_body(&p.message().body, SEAT, 0)?);
                        assert!(peer.receive_mage_stationary_body(&msg.body, SEAT, 0)?);
                    }
                    _ => unreachable!(),
                }
                for p in [&local, &peer] {
                    let o = &p.objects.instances[0];
                    assert_eq!(o.definition.index, index);
                    assert_eq!(
                        o.attack.as_ref().unwrap().damage_bonus,
                        if full { charged } else { initial }
                    );
                    if id == 31 {
                        let floor = p
                            .objects
                            .effects
                            .iter()
                            .find(|e| e.path.ends_with("sunburstfloor2.ani"))
                            .unwrap();
                        assert!(floor.independent && floor.ground && floor.follow_offset.is_none());
                        assert_eq!(floor.position, [400, 230, 0]);
                        assert_eq!(o.scene_effects.len(), 2);
                        assert_eq!(o.scene_effects[0].attached.len(), 1);
                        assert_eq!(o.scene_effects[1].attached.len(), 2);
                        assert_eq!(o.scene_effects[0].scale, o.body_scale());
                        for node in &o.scene_effects {
                            assert!(
                                node.attached
                                    .iter()
                                    .all(|l| node.scale * l.scale == o.body_scale())
                            );
                        }
                        assert!(
                            o.scene_effects[0].reference.unwrap().before
                                && !o.scene_effects[1].reference.unwrap().before
                        );
                    } else if id == 58 {
                        assert_eq!(o.position(), [600, 230, 80]);
                        assert!(!o.attack_enabled && o.animation.is_none());
                        assert_eq!(o.attached[0].clock.speed_percent, 125.);
                    } else {
                        assert_eq!(o.position(), [438, 230, 62]);
                        assert_eq!(o.layer_scale(1), o.body_scale());
                    }
                }
            }
        }
    }
    Ok(())
}

/// 5F523B 的寿命查询读取 PTL 时钟。最后 300 毫秒的主、附退场须同时推迟本次命中停顿。
#[test]
fn mage_elementalist_dark_void_pause() -> Result<()> {
    let (a, _) = resources()?;
    let mut p = cast(&a, 26, 2, true, false)?;
    let parent = [400, 230, 0];
    for now in (0..=7400).step_by(20) {
        p.objects.advance(now, parent, true)?;
        let o = &p.objects.instances[0];
        let frame = o.animation.as_ref().unwrap().frame;
        assert!(frame.is_some_and(|n| n < 7), "Void {now}ms {frame:?}");
        assert_eq!(
            frame,
            o.object_layers()
                .iter()
                .find(|v| v.layer == 1)
                .unwrap()
                .clock
                .frame
        );
    }
    let o = &mut p.objects.instances[0];
    o.complete_hit(false, false)?;
    let pause = o.hit_pause.context("missing Void hit pause")?.until_ms - 7400;
    assert!(pause > 0);
    for t in [7500, 7500 + pause - 1, 7500 + pause] {
        p.objects.advance(t, parent, true)?;
        let o = &p.objects.instances[0];
        let body = o.animation.as_ref().unwrap();
        let glow = &o
            .object_layers()
            .iter()
            .find(|v| v.layer == 1)
            .unwrap()
            .clock;
        assert_eq!(body.frame, glow.frame);
        assert_eq!(body.frame == Some(8), t >= 7500 + pause);
    }
    p.objects.advance(7801 + pause, parent, true)?;
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 5F5E1D 离开出手段撤销主体与前后节点，750F66 的底层图形仍独立播放至 400ms。
#[test]
fn mage_elementalist_dark_sunburst_interrupt() -> Result<()> {
    let (a, _) = resources()?;
    let mut p = cast(&a, 31, 2, true, false)?;
    p.objects.advance(10, [425, 236, 10], true)?;
    let o = &p.objects.instances[0];
    for effect in &o.scene_effects {
        assert_eq!(effect.position, [425, 236, 10 + p.runtime.height]);
    }
    assert_eq!(p.objects.effects[0].position, [400, 230, 0]);
    p.receive_state(&StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 1,
        sent: true,
    })?;
    for now in [20, 40, 60] {
        p.update(now, &Default::default(), None)?;
    }
    assert!(p.objects.instances.is_empty());
    assert!(
        p.objects
            .effects
            .iter()
            .any(|e| e.ground && e.path.ends_with("sunburstfloor2.ani"))
    );
    p.update(420, &Default::default(), None)?;
    assert!(p.objects.effects.is_empty());
    Ok(())
}

/// 同一 23025 的两次 05 改变附层和攻击，不分裂身份。接收端不再请求状态或尾包。
#[test]
fn mage_elementalist_dark_black_hole_lifetime() -> Result<()> {
    let (a, _) = resources()?;
    let mut local = cast(&a, 58, 2, true, false)?;
    let mut peer = cast(&a, 58, 2, true, true)?;
    let msg = packets(&mut local)?
        .into_iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .unwrap();
    assert!(peer.receive_mage_stationary_body(&msg.body, SEAT, 0)?);
    let mut states = vec![];
    let mut particles = false;
    let mut removed = 0;
    for now in (0..=6000).step_by(10) {
        for p in [&mut local, &mut peer] {
            p.objects.advance(now, [400, 230, 0], true)?;
            p.particles.advance(&a, &mut p.objects, now)?;
        }
        for m in packets(&mut local)? {
            match m.opcode {
                SET_STATE => {
                    let state = SetStatePacket::decode_body(&m.body)?;
                    states.push(state.state);
                    peer.objects.receive_object_state(&state, now)?;
                }
                DESTROY_OBJECT => {
                    removed += 1;
                    peer.objects
                        .receive_destroy(DestroyObjectPacket::decode_body(&m.body)?.0)?;
                }
                _ => {}
            }
        }
        particles |= !local.particles.particles.is_empty();
        assert!(packets(&mut peer)?.is_empty());
        for p in [&local, &peer] {
            let Some(o) = p.objects.instances.first() else {
                continue;
            };
            if now == 600 {
                assert_eq!(o.received_state, Some(2));
                assert!(!o.attack_enabled);
                let ratio = o.animation.as_ref().unwrap().image_rate.unwrap()[0];
                assert!(ratio > 0.5 && ratio < 1.);
            }
            if now == 900 {
                assert!(p.objects.has_black_hole_pull());
                assert!(p.needs_pull_targets());
                assert!(o.attack_enabled && !o.attack_boxes().is_empty());
                assert_eq!(
                    o.attached
                        .iter()
                        .filter(|l| l.ground && l.clock.flip_type == Some(3))
                        .count(),
                    1
                );
            }
            if now == 4500 {
                assert!(
                    o.attached
                        .iter()
                        .any(|l| l.path.ends_with("readyexplosion.ani"))
                );
            }
            if now == 5100 {
                assert!(!p.objects.has_black_hole_pull());
                assert!(!p.needs_pull_targets());
                assert_eq!(o.attack.as_ref().unwrap().damage_bonus, 300);
                assert!(o.animation_path().ends_with("explosion2.ani"));
                assert!(!o.attack_boxes().is_empty());
            }
        }
        if now == 900 {
            let target = |identity, x, z, team, fixture| PullActor {
                point: AuraActor {
                    identity,
                    position: [x, 230, z],
                    team,
                    excluded: false,
                },
                kind: TargetKind::Normal,
                fixture,
            };
            let actors = [
                target(OWNER, 400, 0, 0, false),
                target([9, 1], 690, 0, 1, false),
                target([9, 2], 690, 0, 1, true),
                target([9, 3], 690, 181, 1, false),
                target([9, 4], 690, 0, 0, false),
                target([9, 5], 950, 0, 1, false),
            ];
            let mut shifts = vec![];
            local.collect_pulls(now, &actors, &mut shifts);
            local.collect_pulls(now + 100, &actors, &mut shifts);
            assert_eq!(shifts, vec![([9, 1], [-9, 2])]);
        }
    }
    assert_eq!(states, [3, 4]);
    assert_eq!(removed, 1);
    assert!(particles);
    for p in [&local, &peer] {
        assert!(p.objects.instances.is_empty() && p.particles.particles.is_empty());
        assert_eq!(p.particles.generator_count_with_objects(&p.objects), 0);
    }
    Ok(())
}

/// 33641 在命中时检查槽位，随机边界为 2/3，远端只允许收到过该目标 13h 的 0E。
#[test]
fn mage_elementalist_dark_void_weapon() -> Result<()> {
    let (a, _) = resources()?;
    let mut p = cast(&a, 26, 2, true, false)?;
    let o = &mut p.objects.instances[0];
    let r = &mut p.runtime;
    let target = [4, 123];
    r.damage.clock = || 0;
    for draw in [2, 3] {
        let seed = (0..)
            .find(|&seed| crate::random::SeededRandom { seed }.next_value() % 100 == draw)
            .unwrap();
        r.damage.random.borrow_mut().seed = seed;
        r.resources.worn_ids[9] = 0;
        assert!(o.void_contact(r, target, 0x211)?.is_none());
        assert_eq!(r.damage.random.borrow().seed, seed);
        r.resources.worn_ids[9] = 33641;
        let choice = o.void_contact(r, target, 0x211)?;
        assert_eq!(choice.is_some(), draw == 2);
        if let Some((origin, slot)) = choice {
            assert_eq!(origin.identity, Some(OWNER));
            assert_eq!(
                (slot.status, slot.level, slot.parameters.len()),
                (ActiveStatus::Curse as i32, 12, 4)
            );
        }
    }
    r.controlling = false;
    assert!(o.void_contact(r, target, 0x211)?.is_none());
    assert!(!o.accept_void_status([4, 122]));
    assert!(o.accept_void_status(target));
    assert!(!o.accept_void_status(target));
    Ok(())
}
