//! 10、26、51 按女枪手实际图层、射击位置与技能表复核两席执行，和男女通用三轮回收测试互补。
use super::*;

/// 把实际 05、19、15 按队友视图顺序接收。只核对女枪特有的入口差异。
#[test]
fn at_ranger_sonic_hawk_offsets() -> Result<()> {
    let (a, map) = source()?;
    for id in [10, 26, 51] {
        for right in [false, true] {
            let mut local = actor(&a, 5, id, 3, false)?;
            let mut eye = actor(&a, 5, id, 3, true)?;
            for p in [&mut local, &mut eye] {
                if id == 26 {
                    knockback(p)?;
                    if p.runtime.controlling {
                        assert!(p.runtime.skills.skills[&26].IsCommandEnable());
                    }
                }
                p.runtime.resources.facing = if right {
                    MovementDirection::Right
                } else {
                    MovementDirection::Left
                };
                p.particles
                    .set_effect_rate(if id == 51 && right { 3 } else { 2 });
            }
            let mut seen = false;
            let mut shots = 0;
            let mut sent = 0;
            for now in (1..=1201).step_by(10) {
                // 26 与职业起手 4 共用 Z。左向走快捷栏，右向核验实际允许位后的指令仲裁。
                let command = id == 26 && right;
                step(
                    &mut local,
                    now,
                    now == 1 && !command,
                    now == 1 && command,
                    false,
                )?;
                eye.update(now, &Default::default(), None)?;
                let mut wire = vec![];
                local.apply_notifications(Some(&mut wire))?;
                if now == 1 {
                    assert_eq!(
                        local.runtime.action.state.native_code(),
                        match id {
                            10 => 25,
                            26 => 40,
                            _ => 41,
                        },
                        "id={id} right={right} uses={}",
                        local.usage.counted_skill_uses
                    );
                }
                local.objects.publish_creations(2, &mut wire)?;
                for msg in wire {
                    if msg.opcode == CREATE_PASSIVE_OBJECT {
                        let packet = StationaryObjectPacket::<20>::decode_body(&msg.body)?;
                        let [x, y, z] = local.runtime.position();
                        assert_eq!(
                            packet.position.map(i32::from),
                            [
                                x + if right { 70 } else { -70 },
                                y + if sent == 0 { -10 } else { 10 },
                                z + 88
                            ]
                        );
                        assert!(eye.receive_skill_object(packet.clone(), 2, now)?);
                        assert!(!eye.receive_skill_object(packet, 2, now)?);
                        sent += 1;
                    } else if let Some(packet) =
                        ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)?
                    {
                        assert!(eye.receive_object(packet, 2, &map, &mut None)?);
                    }
                }
                assert_eq!(local.runtime.action.state, eye.runtime.action.state);
                for p in [&local, &eye] {
                    let attached = |suffix: &str| {
                        p.effects
                            .animations
                            .iter()
                            .filter(|e| e.attached && e.path.ends_with(suffix))
                            .map(|e| e.offset)
                            .collect::<Vec<_>>()
                    };
                    if id == 10 && now == 1 {
                        assert_eq!(attached("/bulletguardat.ani"), [[0, 0]]);
                        assert!(attached("/bulletguard.ani").is_empty());
                        seen = true;
                    }
                    if id == 26 {
                        let hands = attached("countershoot/hand.ani");
                        if !hands.is_empty() {
                            assert_eq!(hands, [[52, -87], [-38, -84]]);
                            seen = true;
                        }
                        let pair = p
                            .objects
                            .effects
                            .iter()
                            .filter(|e| e.path.ends_with("countershoot/shoot.ani"))
                            .collect::<Vec<_>>();
                        if pair.len() == 2 {
                            let [x, y, z] = p.runtime.position();
                            let sign = if p.runtime.resources.facing == MovementDirection::Right {
                                1
                            } else {
                                -1
                            };
                            assert_eq!(pair[0].position, [x + sign * 78, y, z + 87]);
                            assert_eq!(pair[1].position, [x - sign * 57, y, z + 87]);
                            assert_ne!(pair[0].right, pair[1].right);
                            assert!(
                                pair.iter()
                                    .all(|e| e.independent && e.follow_offset.is_none())
                            );
                            assert!(pair.iter().all(|e| e.animation.rotation == 0.));
                            shots += 1;
                        }
                    }
                    if id == 51 && now == 1 {
                        assert_eq!(attached("doublegunhawk/gun.ani"), [[7, -70], [-25, -93]]);
                        assert_eq!(attached("doublegunhawk/throw.ani"), [[-10, 22]]);
                        seen = true;
                    }
                }
                if seen && (id == 10 || id == 26 && shots >= 2 || id == 51 && sent == 2) {
                    break;
                }
            }
            assert!(seen, "id={id} right={right} shots={shots} sent={sent}");
            if id == 26 {
                assert!(shots >= 2);
            }
            if id == 51 {
                assert_eq!(sent, 2);
            }
            assert_eq!(local.usage.counted_skill_uses, 1);
            if id != 51 {
                for p in [&mut local, &mut eye] {
                    // 70975A 与 71FB93 均为独立图形，技能调用发生后由对象世界推进和回收。
                    let (path, count) = if id == 10 {
                        let attack = AttackInfo {
                            damage: 10.,
                            ..Default::default()
                        };
                        p.before_defense(DefenseHit {
                            attack: &attack,
                            direction: MovementDirection::Left,
                            contact: CollisionBox::from_bounds([100, 110, 35, 10, 20, 30]),
                            stuck: false,
                            seed: Some(1),
                            attacker_flags: 0,
                        })?;
                        p.finish_guard();
                        ("bulletguardeffect.ani", 1)
                    } else {
                        ("countershoot/shoot.ani", 2)
                    };
                    let now = p.runtime.resources.now_ms;
                    let effects = p
                        .objects
                        .effects
                        .iter()
                        .filter(|fx| fx.path.ends_with(path))
                        .collect::<Vec<_>>();
                    assert_eq!(effects.len(), count);
                    assert!(
                        effects
                            .iter()
                            .all(|fx| fx.independent && fx.follow_offset.is_none())
                    );
                    let duration = effects[0].animation.clip.duration_ms();
                    p.objects
                        .advance(now + duration, p.runtime.position(), true)?;
                    assert!(!p.objects.effects.iter().any(|fx| fx.path.ends_with(path)));
                    assert!(
                        !p.effects
                            .stationary
                            .iter()
                            .any(|fx| fx.path.ends_with(path))
                    );
                }
            }
            local.leave_room_objects(1201)?;
            eye.leave_room_objects(1201)?;
            for p in [&local, &eye] {
                assert_eq!(p.runtime.action.state, CharacterState::Standing);
            }
        }
    }
    Ok(())
}
