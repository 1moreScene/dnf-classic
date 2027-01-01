//! 沿已装入真实资料的角色入口驱动职业状态，测试输入和收包共同结果。
use super::*;
#[path = "charge_test.rs"]
mod charge_tests;
#[path="continuation_test.rs"]
mod continuation_tests;

#[path="../berserker/berserker_test.rs"]
mod berserker_tests;
#[path="../asura/asura_test.rs"]
mod asura_tests;
#[path="../asura/asura_runtime_test.rs"]
mod asura_runtime_tests;
#[path="../common/tau_captain_test.rs"]
mod tau_captain_tests;
#[path="../asura/wave_area_test.rs"]
mod wave_area_tests;
#[path="../asura/stand_alone_wave_test.rs"]
mod stand_alone_wave_tests;
#[path="../asura/wave_eye_test.rs"]
mod wave_eye_tests;
#[path="../soul_bender/ghost_test.rs"]
mod ghost_tests;
use crate::jobs::player::PlayerCharacter;

/// 检查角色和被动对象最终交给场景的同名请求数，实例重复刷新时不能再次出声。
fn check_sound(p: &PlayerCharacter, name: &str, expected: usize) {
    use crate::character::runtime_resources::ActionOutput;
    let body = p.runtime.resources.outputs.iter().filter(|e| matches!(e,
        ActionOutput::SoundResource(tag) | ActionOutput::StatusLoop(tag, _) if tag == name
    )).count();
    let objects = p.objects.outputs.iter().filter(|(_,_,_,c)|
        matches!(c, crate::action::Command::Sound(tag) if tag == name)
    ).count();
    assert_eq!(body + objects, expected, "{name} local={}", p.runtime.controlling);
}

/// 78DCFD 的施法序列、阵内成员的 100 毫秒扫描、同名场地择强和消失。
#[test]
fn swordman_khazan() -> Result<()> {
    use crate::character::equipment_effects::AuraActor;
    use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;
    let a = crate::test_archive()?;
    let mut fields = crate::character::equipment_effects::AuraChanges::default();
    for level in [2, 1] {
        let make = || -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 0)?;
            p.runtime.network_identity = Some([0x111, 22]);
            p.install_skills(&a, &[[25, level]])?;
            Ok(p)
        };
        let mut p = make()?;
        let mut peer = make()?;
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries
            .iter()
            .position(|s| *s == Some(25))
            .context("missing khazan")?;
        entries.swap(slot, 0);
        let mut devices = crate::input::BindingInputContext::default();
        devices
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], true);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        p.update(10, &keys, None)?;
        let args = p
            .runtime
            .pending_request()
            .context("missing khazan request")?
            .arguments
            .clone();
        assert_eq!(args, [0, 0, 25, 300, 500, 0, 4, 0]);
        p.apply_local_notifications()?;
        assert!(p.objects.instances.is_empty());
        enter(&mut peer, Action::Casting, &args)?;
        enter(&mut peer, Action::Standing, &[])?;
        assert!(peer.objects.instances.is_empty());
        enter(&mut peer, Action::Casting, &args)?;
        enter(&mut peer, Action::Casting, &[1])?;
        p.update(510, &BTreeSet::new(), None)?;
        p.apply_local_notifications()?;
        let mut out = vec![];
        p.objects.publish_creations(1, &mut out)?;
        let msg = out
            .iter()
            .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .context("missing khazan 15")?;
        assert!(peer.receive_mastery_object(&msg.body, 1, 510)?);
        assert!(!peer.receive_mastery_object(&msg.body, 1, 510)?);
        let center = peer.objects.instances[0].position();
        let mut actors = [
            AuraActor {
                identity: [0x111, 22],
                position: center,
                team: 0,
                excluded: false,
            },
            AuraActor {
                identity: [0x111, 23],
                position: center,
                team: 1,
                excluded: false,
            },
        ];
        let w = &mut peer.objects;
        fields.begin(&actors);
        w.scan_object_auras(510, 0, &actors, &mut fields);
        let mut best = vec![];
        fields.append_to(&mut best);
        assert_eq!(best.len(), 2);
        assert_eq!(
            best.iter().map(|(id, c)| (*id, c.kind, c.value)).collect::<Vec<_>>(),
            [([0x111, 22], 0, 30.), ([0x111, 22], 1, 30.)]
        );
        actors[0].position[0] += 251;
        let mut separate = crate::character::equipment_effects::AuraChanges::default();
        w.scan_object_auras(609, 0, &actors, &mut separate);
        assert_eq!(w.object_auras().next().unwrap().members.len(), 1);
        w.scan_object_auras(610, 0, &actors, &mut separate);
        assert!(w.object_auras().next().unwrap().members.is_empty());
        w.advance_on_map(20510, [0; 3], true, None)?;
        assert!(w.object_auras().next().is_none());
    }
    Ok(())
}

/// 波动剑的对象按等级恢复 ATK，充能崩山击按被动分支产生血气。
#[test]
fn swordman_wave_hop() -> Result<()> {
    use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;
    let a = crate::test_archive()?;
    for (skill, passive, power) in [
        (20, false, 0),
        (65, false, 0),
        (65, true, 0),
        (65, true, 100),
    ] {
        let make = || -> Result<PlayerCharacter> {
            let mut p =
                PlayerCharacter::load_job(&a, 0, [0.; 3], 3, 0, 60, if passive { 3 } else { 0 })?;
            p.runtime.network_identity = Some([0x111, 22]);
            let mut skills = vec![[skill, 1]];
            if passive {
                skills.push([63, 1]);
            }
            p.install_skills(&a, &skills)?;
            Ok(p)
        };
        let (mut p, mut peer) = (make()?, make()?);
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        for actor in [&mut p, &mut peer] {
            if skill == 20 {
                assert_eq!(enter(actor, Action::for_job(State::Wave), &[20])?, 9);
                assert_eq!(actor.runtime.casting_gauge_width(), Some(0));
            } else {
                assert_eq!(enter(actor, Action::for_job(State::HopSmash), &[0])?, 26);
                assert_eq!(
                    enter(actor, Action::for_job(State::HopSmash), &[1, power])?,
                    27
                );
            }
        }
        let mut created = 0;
        let mut peak = 0;
        for now in (10..1500).step_by(10) {
            p.update(now, &BTreeSet::new(), None)?;
            peer.update(now, &BTreeSet::new(), None)?;
            let mut out = vec![];
            p.objects.publish_creations(1, &mut out)?;
            for msg in out.iter().filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
                assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
                let o = peer.objects.instances.last().unwrap();
                let atk = o.attack.as_ref().unwrap();
                if skill == 20 {
                    assert_eq!(
                        (o.definition.index, atk.damage, atk.damage_bonus),
                        (20001, 67., -5)
                    );
                } else {
                    assert_eq!(
                        (o.definition.index, atk.damage, atk.active_status[0].status),
                        (20050, 132., 11)
                    );
                    assert!(o.body_scale() > 0.);
                }
                created += 1;
            }
            peak = peak.max(p.runtime.position()[2]);
            p.apply_local_notifications()?;
        }
        assert_eq!(
            created,
            i32::from(skill == 20 || passive),
            "skill {skill} power {power}"
        );
        assert_eq!(p.runtime.action.state, Action::Standing);
        if skill == 65 {
            assert!(peak > 0 && peak <= if power == 100 { 120 } else { 50 });
            assert_eq!(p.runtime.position()[2], 0);
        }
    }
    Ok(())
}

/// 走实际快捷键，校验 HP 下限、血气旺盛、剑气变速及联机附加数据。
#[test]
fn swordman_gore() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket};
    let a = crate::test_archive()?;
    for (passive, hp) in [(false, 17), (true, 17), (true, 18)] {
        let make = || -> Result<PlayerCharacter> {
            let mut p =
                PlayerCharacter::load_job(&a, 0, [0.; 3], 1, 0, 60, if passive { 3 } else { 0 })?;
            p.runtime.network_identity = Some([0x111, 22]);
            let mut skills = vec![[64, 1]];
            if passive {
                skills.push([63, 1]);
            }
            p.install_skills(&a, &skills)?;
            p.runtime.assign_hp(hp, true);
            Ok(p)
        };
        let mut p = make()?;
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries
            .iter()
            .position(|s| *s == Some(64))
            .context("missing gore cross")?;
        entries.swap(slot, 0);
        assert_eq!(p.shortcut_status(64, 0).reason.is_none(), !passive || hp > 17);
        let mut devices = crate::input::BindingInputContext::default();
        devices
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], true);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        let before = p.usage.mp.value;
        p.update(10, &keys, None)?;
        p.apply_local_notifications()?;
        if passive && hp == 17 {
            assert_eq!((p.runtime.hp.value, p.usage.mp.value), (hp, before));
            assert_eq!(p.runtime.action.state, Action::Standing);
            continue;
        }
        let state = Action::for_job(State::GoreCross);
        assert_eq!(p.runtime.action.state, state);
        assert_eq!(p.runtime.hp.value, if passive { 1 } else { 17 });
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus, -40);
        let mut peer = make()?;
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        enter(&mut peer, state, &[])?;
        let mut out = vec![];
        for now in (20..1500).step_by(10) {
            p.update(now, &BTreeSet::new(), None)?;
            p.objects.publish_creations(1, &mut out)?;
            p.apply_local_notifications()?;
        }
        let packets = out
            .iter()
            .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .collect::<Vec<_>>();
        assert_eq!(packets.len(), 1);
        let body = &packets[0].body;
        let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(body)?;
        assert_eq!(
            (
                packet.index,
                packet.parameter,
                packet.motion.changing_term,
                packet.data.len()
            ),
            (20028, 20, 280, 18)
        );
        assert!(peer.receive_mastery_object(body, 1, 1000)?);
        assert!(!peer.receive_mastery_object(body, 1, 1000)?);
        let atk = peer
            .objects
            .instances
            .last()
            .unwrap()
            .attack
            .as_ref()
            .unwrap();
        assert_eq!(atk.damage, 20.);
        let bleed = &atk.active_status[0];
        assert_eq!(
            (bleed.status, bleed.level, bleed.duration, bleed.probability),
            (11, 11, 10000, if passive { 50. } else { 10. })
        );
    }
    Ok(())
}

/// 643E59 的落地按 ANI 第 1 帧计时，643EBA 的斩击从收包后的首次有效更新起算。
#[test]
fn swordman_hundred_clock() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = player(&a, LightSword, 7)?;
    p.runtime.network_identity = Some([0x111, 23]);
    p.install_skills(&a, &[[86, 1]])?;
    enter(&mut p, Action::for_job(State::HundredSwordReady), &[1])?;
    p.runtime.resources.motions.seek_frame(18, 360)?;
    p.update(360, &BTreeSet::new(), None)?;
    for now in [459, 460, 509, 510] {
        p.objects.advance(now, p.runtime.position(), true)?;
        let field = &p.objects.instances[0];
        assert_eq!(field.attack_enabled, now < 510, "落地 t={now}");
        if now < 510 {
            assert_eq!(field.attack_boxes().len(), if now < 460 { 0 } else { 3 });
        }
    }
    for now in [600, 700] {
        p.runtime.resources.now_ms = now;
        enter(&mut p, Action::for_job(State::HundredSwordMove), &[])?;
        assert_eq!(p.objects.instances[0].attack_enabled, now == 700);
    }
    // 状态与对象更新相隔超过 50 毫秒，收包本身不能耗掉斩击。
    for now in [800, 849, 850] {
        p.objects.advance(now, p.runtime.position(), true)?;
        let field = &p.objects.instances[0];
        assert_eq!(field.attack_enabled, now < 850, "连斩 t={now}");
    }
    Ok(())
}

/// 7911C3 对单个长期存在的剑阵执行 24 次取剑、收尾和中途退出。
#[test]
fn swordman_hundred() -> Result<()> {
    use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;
    let a = crate::test_archive()?;
    for facing in [0, 1] {
        let mut p = player(&a, LightSword, 7)?;
        let mut peer = player(&a, ShortSword, 7)?;
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        for actor in [&mut p, &mut peer] {
            actor.runtime.network_identity = Some([0x111, 23]);
            actor.install_skills(&a, &[[86, 1]])?;
            actor.particles.quality = if actor.runtime.controlling {
                facing as usize * 2
            } else {
                1
            };
            assert_eq!(
                enter(actor, Action::for_job(State::HundredSwordReady), &[facing])?,
                75
            );
            for frame in [4, 11, 18] {
                actor
                    .runtime
                    .resources
                    .motions
                    .seek_frame(frame, frame * 20)?;
                actor.update(frame * 20, &BTreeSet::new(), None)?;
                assert!(!actor.effects.stationary.is_empty(), "frame {frame}");
                let quality = actor.particles.quality;
                if frame == 4 {
                    assert_eq!(actor.effects.tails.len(), if quality > 0 { 8 } else { 0 });
                } else {
                    assert!(actor.effects.tails.is_empty());
                }
                if frame == 18 {
                    let glow = actor
                        .effects
                        .stationary
                        .iter()
                        .filter(|e| {
                            e.path.ends_with("swordairglow.ani")
                                || e.path.ends_with("swordlandglow2.ani")
                        })
                        .count();
                    assert_eq!(glow, if quality == 2 { 24 } else { 0 });
                }
            }
        }
        let mut out = vec![];
        p.objects.publish_creations(1, &mut out)?;
        let msg = out
            .iter()
            .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .context("missing sword field")?;
        assert!(peer.receive_mastery_object(&msg.body, 1, 360)?);
        assert!(!peer.receive_mastery_object(&msg.body, 1, 360)?);
        for actor in [&mut p, &mut peer] {
            assert_eq!(actor.objects.instances.len(), 1);
            let field = &actor.objects.instances[0];
            assert_eq!(
                field.position(),
                [if facing == 1 { 150 } else { -150 }, 0, 0]
            );
            assert_eq!(field.attack.as_ref().unwrap().damage, 1525.);
        }
        let mut visited = BTreeSet::new();
        for step in 0..24 {
            for actor in [&mut p, &mut peer] {
                let body = enter(actor, Action::for_job(State::HundredSwordMove), &[])?;
                assert!((76..=80).contains(&body));
                let rotation = actor.runtime.resources.current_motion().unwrap().1.rotation;
                let weapons = actor.effects.animations.iter().filter(|effect| {
                    effect.attached && effect.path.contains("hundredsword/weaponready")
                });
                assert_eq!(weapons.clone().count(), if body == 80 { 4 } else { 2 });
                for layer in weapons {
                    assert_eq!(layer.animation.rotation, rotation);
                }
                let field = &mut actor.objects.instances[0];
                if step > 0 {
                    let trace = actor.effects.afterimages.last().unwrap();
                    assert!((81..=85).contains(&trace.motion.index));
                    assert_eq!(trace.color(360), Some([0, 150, 255, 255]));
                    assert_eq!(trace.color(460), Some([0, 150, 255, 229]));
                    assert_eq!(trace.color(860), Some([0, 150, 255, 127]));
                    assert_eq!(trace.color(1360), None);
                    assert!(trace.clock.rotation.is_finite());
                    assert!(field.attack_enabled && field.history.objects.is_empty());
                    assert_eq!(field.attack.as_ref().unwrap().damage, 1017.);
                }
                field.history.objects.insert(10);
            }
            assert_eq!(p.runtime.position(), peer.runtime.position());
            assert!(visited.insert(p.runtime.position()));
        }
        for actor in [&mut p, &mut peer] {
            if facing == 1 {
                assert_eq!(
                    enter(actor, Action::for_job(State::HundredSwordFinish), &[])?,
                    86
                );
                assert_eq!(actor.runtime.position(), [0; 3]);
                assert_eq!(actor.runtime.resources.motions.attack.damage, 6102.);
                assert!(actor.objects.instances[0].history.objects.is_empty());
                actor.runtime.resources.motions.seek_frame(2, 380)?;
            } else {
                enter(actor, Action::Standing, &[])?;
            }
            actor.update(380, &BTreeSet::new(), None)?;
            assert_eq!(
                actor.effects.tails.len(),
                if facing == 1 && actor.particles.quality == 2 {
                    7
                } else {
                    0
                }
            );
            assert!(actor.effects.stationary.is_empty());
            assert!(!actor.objects.instances[0].attack_enabled);
            actor.objects.advance_on_map(3000, [0; 3], true, None)?;
            assert!(
                !actor
                    .objects
                    .instances
                    .iter()
                    .any(|o| !o.dead && o.definition.index == 20051)
            );
        }
    }
    Ok(())
}

/// 五种武器不连按的下限、1A 与 15 分开回放、收尾两段和波的命中间隔。
#[test]
fn swordman_illusion() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, PassiveObjectPacket, SkillEffectPacket};
    let a = crate::test_archive()?;
    let state = Action::for_job(State::IllusionSlash);
    for kind in [ShortSword, Katana, Blunt, GreatSword, LightSword] {
        let make = || -> Result<PlayerCharacter> {
            let mut p = player(&a, kind, 7)?;
            p.runtime.network_identity = Some([0x111, 23]);
            p.install_skills(&a, &[[73, 1]])?;
            Ok(p)
        };
        let (mut p, mut peer) = (make()?, make()?);
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        let limit = p.runtime.skills.skills[&73].static_data(kind.index() as i32 * 2 + 1, None);
        for actor in [&mut p, &mut peer] {
            assert_eq!(enter(actor, state, &[0])?, 51);
        }
        let mut now = 1;
        let mut total = 0;
        for i in 0..limit {
            let mut out = vec![];
            p.objects.publish_creations(1, &mut out)?;
            let msg = out
                .iter()
                .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
                .context("melee not created")?;
            let melee = p
                .objects
                .instances
                .iter_mut()
                .rev()
                .find(|o| o.illusion_contact())
                .unwrap();
            let sound = melee.attack.as_ref().unwrap().hit_wav.clone();
            for roll in 0..6 {
                melee.before_contact(|| roll);
                let info = melee.attack.as_ref().unwrap();
                assert_eq!(info.attack_direction, (roll % 3) as i32);
                assert_eq!(info.hit_wav, sound);
            }
            assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
            assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
            let obj = peer.objects.instances.last().unwrap();
            assert_eq!(obj.attack.as_ref().unwrap().damage_bonus, 10);
            assert_eq!(
                obj.definition.index as usize,
                0x4e0e + p.runtime.resources.current_motion().unwrap().0.index
            );
            total += 1;
            now += 80;
            p.runtime.resources.motions.seek_frame(3, now)?;
            p.update(now, &BTreeSet::new(), None)?;
            if i + 1 < limit {
                let effect = p.take_swordman_effect().context("missing 1A")?.message();
                let effect = SkillEffectPacket::decode_body(&effect.body)?;
                assert!(peer.receive_skill_effect(effect)?);
                assert!(!peer.receive_skill_effect(effect)?);
                assert_eq!(
                    peer.runtime.resources.current_motion().unwrap().0,
                    p.runtime.resources.current_motion().unwrap().0
                );
            }
        }
        assert_eq!(total, limit);
        assert_eq!(p.runtime.pending_request().unwrap().arguments, [1, 0]);
        p.apply_local_notifications()?;
        enter(&mut peer, state, &[1, 0])?;
        now += 10;
        p.runtime.resources.motions.seek_frame(6, now)?;
        p.update(now, &BTreeSet::new(), None)?;
        let mut out = vec![];
        p.objects.publish_creations(1, &mut out)?;
        let wave = out
            .iter()
            .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .context("missing wave")?;
        let packet = PassiveObjectPacket::decode_body(&wave.body)?;
        assert_eq!(
            (packet.index, packet.parameter, packet.motion.life),
            (20037, 120, 500)
        );
        assert_eq!(packet.data, [4, 4]);
        assert!(peer.receive_mastery_object(&wave.body, 1, now)?);
        for actor in [&mut p, &mut peer] {
            actor.objects.collect_outputs();
            let distances = actor
                .objects
                .outputs
                .iter()
                .filter_map(|(_, _, _, command)| match command {
                    crate::action::Command::FollowingParticle(path, [x, y, z])
                        if path.ends_with("illusionslash.ptl") =>
                    {
                        Some([x.abs(), *y, *z])
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(distances, [[50, -30, 0], [50, 30, 0]]);
            let wave = actor.objects.instances.last_mut().unwrap();
            assert_eq!(wave.attack.as_ref().unwrap().damage_bonus, 120);
            assert_eq!(wave.attached.len(), 1);
            wave.contact_effect(
                crate::collision::CollisionBox::from_bounds([10, 20, 30, 20, 10, 14]),
                crate::passive_object::ContactTarget{position:[0,25,0],height:0,identity:None},
                now,
            )?;
            wave.history.objects.insert(10);
            actor.objects.advance_on_map(now + 1, [0; 3], true, None)?;
            let fx = actor
                .objects
                .effects
                .last()
                .context("missing wave contact")?;
            assert_eq!(fx.position, [20, 25, 37]);
            assert!((-0.8..=0.8).contains(&fx.animation.rotation));
            actor
                .objects
                .advance_on_map(now + 124, [0; 3], true, None)?;
            assert!(
                actor
                    .objects
                    .instances
                    .last()
                    .unwrap()
                    .history
                    .objects
                    .contains(&10)
            );
            actor
                .objects
                .advance_on_map(now + 125, [0; 3], true, None)?;
            assert!(
                actor
                    .objects
                    .instances
                    .last()
                    .unwrap()
                    .history
                    .objects
                    .is_empty()
            );
            actor
                .objects
                .advance_on_map(now + 501, [0; 3], true, None)?;
            // 4AAEDA 只有控制席在 PTL 到期时提出注销，观察席先停图形并保留迟到命中的身份。
            assert_eq!(
                actor.objects.instances.iter().any(|o| o.definition.index == 20037 && !o.dead),
                actor.objects.remote
            );
        }
        let removed = deliver_removals(&mut p, &mut peer)?;
        assert_eq!(removed.iter().filter(|&&id| id == packet.identity).count(), 1);
        assert_eq!(removed.iter().collect::<std::collections::BTreeSet<_>>().len(), removed.len());
        assert!(deliver_removals(&mut p, &mut peer)?.is_empty());
        for actor in [&p, &peer] {
            assert!(
                !actor
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 20037 && !o.dead)
            );
        }
    }
    Ok(())
}

/// 快捷栏施放觉醒，逐帧自然推进二十四次移动和最后一击，不注入中间状态。
#[test]
fn swordman_hundred_input() -> Result<()> {
    let a = crate::test_archive()?;
    for amount in [4, 5] {
        // ActiveCharacter::load 传入低四位转职，觉醒由角色技能记录提供。
        let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], LightSword.index(), 0, 60, 1)?;
        p.runtime.network_identity = Some([0x111, 23]);
        p.install_skills(&a, &[[86, 1]])?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: amount,
                ..Default::default()
            });
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries.iter().position(|e| *e == Some(86)).unwrap();
        entries.swap(0, slot);
        let mut dev = crate::input::BindingInputContext::default();
        let key = p.skill_environment.bindings.shortcuts[0];
        let mut phases = Vec::new();
        for now in (10..20000).step_by(10) {
            dev.primary.set_key(key, now == 10);
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            if let Some(q) = p.runtime.pending_request() {
                phases.push(q.state.native_code());
            }
            p.apply_local_notifications()?;
            if p.runtime.action.state == Action::Standing {
                break;
            }
        }
        if amount < 5 {
            assert!(phases.is_empty());
            continue;
        }
        assert_eq!(
            phases,
            [
                vec![47],
                vec![48; 24],
                vec![49, Action::Standing.native_code()]
            ]
            .concat()
        );
        assert!(p.effects.stationary.is_empty());
        assert!(
            !p.objects
                .instances
                .iter()
                .any(|o| o.attack_enabled && !o.dead)
        );
    }
    Ok(())
}

/// 连打时五种武器应分别使用自己的上限。收尾读取此刻的纵轴输入。
#[test]
fn swordman_illusion_input() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, PassiveObjectPacket};
    let a = crate::test_archive()?;
    for kind in [ShortSword, Katana, Blunt, GreatSword, LightSword] {
        let mut p = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        p.install_skills(&a, &[[73, 1]])?;
        let state = Action::for_job(State::IllusionSlash);
        enter(&mut p, state, &[0])?;
        let limit = p.runtime.skills.skills[&73].static_data(kind.index() as i32 * 2 + 2, None);
        let mut now = 0;
        for i in 0..limit {
            now += 20;
            p.update(now, &BTreeSet::new(), None)?;
            now += 50;
            p.runtime.resources.motions.seek_frame(3, now)?;
            p.update(now, &BTreeSet::from([LogicalKey::Attack as i32]), None)?;
            assert_eq!(p.runtime.pending_request().is_some(), i + 1 == limit);
        }
        assert_eq!(p.runtime.pending_request().unwrap().arguments, [1, 100]);
        p.apply_local_notifications()?;
        let mut messages = vec![];
        p.objects.publish_creations(1, &mut messages)?;
        messages.clear();
        let up = kind.index() % 2 == 0;
        let key = if up { LogicalKey::Up } else { LogicalKey::Down };
        now += 10;
        p.runtime.resources.motions.seek_frame(6, now)?;
        p.update(now, &BTreeSet::from([key as i32]), None)?;
        p.objects.publish_creations(1, &mut messages)?;
        let msg = messages
            .iter()
            .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .context("missing wave")?;
        let packet = PassiveObjectPacket::decode_body(&msg.body)?;
        assert_eq!(
            (packet.parameter, packet.motion.life, packet.motion.yaw),
            (175, 800, if up { -30 } else { 30 })
        );
        assert_eq!(packet.data, [if up { 2 } else { 3 }, 5]);
        p.objects.collect_outputs();
        let offsets = p
            .objects
            .outputs
            .iter()
            .filter_map(|(_, _, _, cmd)| match cmd {
                crate::action::Command::FollowingParticle(path, offset)
                    if path.ends_with("illusionslash.ptl") =>
                {
                    Some(*offset)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let sign = if packet.motion.right { 1 } else { -1 };
        let [a1, a2] = if up { [20, 70] } else { [70, 20] };
        assert_eq!(offsets, [[a1 * sign, -30, 0], [a2 * sign, 30, 0]]);
        p.particles.quality = 2;
        p.particles.advance(&a, &mut p.objects, now)?;
        for t in (20..=300).step_by(20) {
            p.objects.advance_on_map(now + t, [0; 3], true, None)?;
            p.particles.advance(&a, &mut p.objects, now + t)?;
        }
        assert!(
            p.particles
                .particles
                .iter()
                .any(|p| p.document.life == Some(300))
        );
        for t in (320..=1200).step_by(20) {
            p.objects.advance_on_map(now + t, [0; 3], true, None)?;
            p.particles.advance(&a, &mut p.objects, now + t)?;
        }
        assert!(
            !p.particles
                .particles
                .iter()
                .any(|p| p.document.life == Some(300))
        );
    }
    Ok(())
}

/// 普攻强制表只允许学过对应取消被动的技能。落空的裂波斩不能留下无敌或剑气。
#[test]
fn swordman_cancel_input() -> Result<()> {
    let a = crate::test_archive()?;
    for (id, cancel) in [(58, 59), (8, 26), (1, 45), (46, 48), (5, 28), (68, 69)] {
        for learned in [false, true] {
            let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 1, 0, 60, u8::from(id == 68))?;
            p.runtime.network_identity = Some([0x111, 23]);
            let mut skills = vec![[id, 1]];
            if learned {
                skills.push([cancel, 1])
            }
            p.install_skills(&a, &skills)?;
            enter(&mut p, Action::NormalAttack, &[0])?;
            assert_eq!(
                p.runtime.skills.skills[&i32::from(id)].enabled_for_state,
                learned,
                "id={id}"
            );
            if id != 58 {
                continue;
            }
            let entries = &mut p.runtime.skill_input.entries;
            let index = entries.iter().position(|e| *e == Some(58)).unwrap();
            entries.swap(0, index);
            let mut dev = crate::input::BindingInputContext::default();
            dev.primary
                .set_key(p.skill_environment.bindings.shortcuts[0], true);
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(10, &keys, None)?;
            p.apply_local_notifications()?;
            assert_eq!(
                p.runtime.action.state == Action::for_job(State::VaneSlash),
                learned
            );
            for now in (20..1500).step_by(10) {
                p.update(now, &BTreeSet::new(), None)?;
                p.apply_local_notifications()?;
            }
            assert_eq!(p.runtime.action.state, Action::Standing);
            assert!(
                p.objects.instances.is_empty() && p.runtime.hit_enabled && p.runtime.attack_enabled
            );
        }
    }
    Ok(())
}

/// 使用真实学习记录。27 的被动加一级，不直接覆盖技能当前值。
fn player(a: &Archive, kind: SwordmanWeapon, level: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [0.; 3], kind.index(), 0, 60, 1)?;
    let id = crate::character::mastery::sword_skill(kind).unwrap();
    p.install_skills(
        a,
        &[
            [27, 1],
            [1, 1],
            [id as u8, level],
            [46, 1],
            [8, 1],
            [9, 1],
            [11, 1],
            [16, 1],
            [17, 1],
            [72, 1],
            [67, 1],
            [68, 1],
            [49, 1],
            [77, 1],
        ],
    )?;
    Ok(p)
}

/// 经过接收、清理、主体选择和攻击安装过程。
fn enter(p: &mut PlayerCharacter, state: Action, args: &[i32]) -> Result<usize> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })?;
    Ok(p.runtime.resources.current_motion().unwrap().0.index)
}

/// 78FDC8 和 4EDEC2 分别续接自己的段号。按实际帧输入，控制者和收包角色必须选择相同主体。
#[test]
fn mastery_actions_alternate() -> Result<()> {
    let a = crate::test_archive()?;
    for kind in [LightSword, ShortSword, Blunt, Katana, GreatSword] {
        for first_skill in [true, false] {
            let mut p = player(&a, kind, 7)?;
            let mut peer = player(&a, kind, 7)?;
            peer.runtime.controlling = false;
            let entries = &mut p.runtime.skill_input.entries;
            let slot = entries.iter().position(|e| *e == Some(67)).unwrap();
            entries.swap(0, slot);
            let mut dev = crate::input::BindingInputContext::default();
            let attack = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
            let skill = p.skill_environment.bindings.shortcuts[0];
            let mut now = 0;
            let mut stages = [0usize; 2];
            let mut use_skill = first_skill;
            loop {
                let n = stages[usize::from(use_skill)];
                let expected = if use_skill { vec![n as i32, 67] } else { vec![n as i32] };
                let mut press = stages == [0, 0];
                let mut pause = stages == [1, 0] || stages == [0, 1];
                for _ in 0..150 {
                    // 第一次衔接时在已到达开放帧的情况下模拟命中停顿，先尝试一次无效输入。
                    if press && pause {
                        p.runtime.pause_for_hit(25)?;
                        pause = false;
                    }
                    now += 10;
                    dev.primary.set_key(skill, press && use_skill);
                    dev.primary.set_key(attack, press && !use_skill);
                    let held = p.skill_environment.bindings.sample(&mut dev, &mut p.runtime, true);
                    p.update(now, &held, None)?;
                    if p.runtime.hit_pause.is_some() {
                        assert!(p.runtime.pending_request().is_none());
                        assert!(!p.runtime.skills.skills[&67].enabled_for_state);
                        press = false;
                        continue;
                    }
                    if press {
                        break;
                    }
                    assert_eq!(p.runtime.action.state, Action::NormalAttack);
                    let frame = p.runtime.command_context(None).animation_frame;
                    let start = if use_skill {
                        [5, 4][stages[0] - 1]
                    } else {
                        let row = match kind {
                            LightSword => &[3, 3][..],
                            ShortSword => &[4, 5],
                            Blunt => &[4, 5, 5],
                            Katana => &[3, 4, 4],
                            GreatSword => &[5],
                            _ => unreachable!(),
                        };
                        row[stages[1] - 1]
                    };
                    press = frame >= start;
                    assert_eq!(p.runtime.skills.skills[&67].enabled_for_state, press);
                }
                let request = p.runtime.pending_request().context("missing alternating attack")?.clone();
                assert_eq!(request.state, Action::NormalAttack);
                assert_eq!(request.arguments, expected, "{kind:?} {first_skill} {stages:?}");
                p.apply_local_notifications()?;
                p.advance_particles(&a)?;
                assert!(p.effects.body.cancel_frame(now).is_none(), "{kind:?} {stages:?}");
                peer.receive_state(&request)?;
                if std::env::var_os("DNF_MASTERY_COMPARE").is_some() {
                    println!("alternate {:?}", [
                        kind.index() as i32, i32::from(first_skill), p.attack_state_code(),
                        p.runtime.action.attack_index, p.runtime.next_attack_override,
                    ]);
                }
                for actor in [&mut p, &mut peer] {
                    assert_eq!(actor.runtime.next_attack_override, if use_skill { stages[0] as i32 } else { -1 });
                    let motion = actor.runtime.resources.current_motion().unwrap().0;
                    assert_eq!(actor.runtime.action.attack_index, n as i32);
                    assert_eq!(actor.attack_state_code(), if use_skill { 67 } else { -1 });
                    if use_skill {
                        assert_eq!(motion.index, COMBO[kind.index()][n].0);
                    } else {
                        assert_eq!(motion.action, ActionMotion::NormalAttack);
                        assert_eq!(motion.index, n);
                        if kind == LightSword {
                            let contact = crate::collision::CollisionBox::from_bounds([1; 6]);
                            actor.dual_contact([0x222, 1], [0; 3], contact)?;
                            assert!(actor.objects.instances.is_empty());
                        }
                    }
                }
                stages[usize::from(use_skill)] += 1;
                if stages[0] == 3 || stages[1] == COMBO[kind.index()].len() {
                    break;
                }
                use_skill = !use_skill;
            }
            // 末段不能再接另一套起手。离开状态 8 后才重新从首击开始。
            now += 10;
            dev.primary.set_key(skill, !use_skill);
            dev.primary.set_key(attack, use_skill);
            let held = p.skill_environment.bindings.sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, None)?;
            assert!(p.runtime.pending_request().is_none());
            assert!(!p.runtime.skills.skills[&67].enabled_for_state);
            for actor in [&mut p, &mut peer] {
                enter(actor, Action::Standing, &[])?;
                assert_eq!(actor.runtime.next_attack_override, -1);
                enter(actor, Action::NormalAttack, &[0, 67])?;
                assert_eq!(actor.runtime.next_attack_override, 0);
            }
        }
    }
    Ok(())
}

/// 77DAE9 即使不在状态八也会撤下先前的取消帧。下一次强制沿用 +2F90 的绘制起点。
#[test]
fn mastery_actions_cancel_reentry() -> Result<()> {
    use crate::character::skill_use::SkillUseNotification;
    let archive = crate::test_archive()?;
    let mut p = player(&archive, LightSword, 7)?;
    let receive = |p: &mut PlayerCharacter, skill: i32| -> Result<()> {
        p.receive_skill_use(&SkillUseNotification {
            skill: skill as u8,
            level: 1,
            remaining_mp: p.usage.mp.value,
            run_skill_hooks: false,
        })?;
        p.advance_particles(&archive)
    };
    p.update(10, &BTreeSet::new(), None)?;
    enter(&mut p, Action::NormalAttack, &[0])?;
    receive(&mut p, UPPER_SLASH)?;
    assert_eq!(p.effects.body.cancel_frame(10).unwrap().alpha, 255);
    enter(&mut p, Action::Standing, &[])?;
    p.update(50, &BTreeSet::new(), None)?;
    receive(&mut p, skill_id::WEAPON_COMBO)?;
    assert!(p.effects.body.cancel_frame(50).is_none());
    enter(&mut p, Action::NormalAttack, &[0, skill_id::WEAPON_COMBO])?;
    p.update(160, &BTreeSet::new(), None)?;
    let motion = p.runtime.resources.current_motion().unwrap().0;
    receive(&mut p, UPPER_SLASH)?;
    let frame = p.effects.body.cancel_frame(160).unwrap();
    assert_eq!((frame.motion, frame.alpha), (motion, 170));
    Ok(())
}

/// 所有 WeaponCombo 段必须能加载，站立后没有残留的叠层。
#[test]
fn mastery_actions_motion_tables() -> Result<()> {
    let a = crate::test_archive()?;
    for kind in [ShortSword, Katana, Blunt, GreatSword, LightSword] {
        let mut p = player(&a, kind, if kind == LightSword { 7 } else { 6 })?;
        for (n, &(motion, _)) in COMBO[kind.index()].iter().enumerate() {
            assert_eq!(
                enter(&mut p, Action::NormalAttack, &[n as i32, 67])?,
                motion
            );
            if std::env::var_os("DNF_MASTERY_COMPARE").is_some() {
                println!(
                    "combo {:?}",
                    [kind.index(), n, motion, COMBO[kind.index()][n].1]
                );
            }
            assert_eq!(p.runtime.action.current_attack_skill, 67);
            assert_eq!(p.runtime.action.attack_index, n as i32);
        }
        assert!(p.effects.animations.iter().any(|a| a.attached));
        enter(&mut p, Action::Standing, &[])?;
        assert!(!p.effects.animations.iter().any(|a| a.attached));
        let triple = Action::for_job(State::TripleSlash);
        let limit = if matches!(kind, Katana | LightSword) {
            5
        } else {
            3
        };
        for n in 0..limit {
            assert_eq!(enter(&mut p, triple, &[n, 1])?, n as usize + 3);
            if std::env::var_os("DNF_MASTERY_COMPARE").is_some() {
                let atk = &p.runtime.resources.motions.attack;
                println!(
                    "triple {:?}",
                    [
                        i32::from(kind),
                        n,
                        atk.damage_bonus,
                        atk.damage as i32,
                        atk.lift_up
                    ]
                );
            }
        }
        let slash = Action::for_job(State::MomentarySlash);
        assert_eq!(enter(&mut p, slash, &[])?, 8);
        if matches!(kind, Katana | LightSword) {
            assert_eq!(enter(&mut p, slash, &[1])?, 8);
            let atk = &p.runtime.resources.motions.attack;
            assert_eq!(
                atk.active_status[0].status,
                if kind == Katana { 11 } else { 6 }
            );
            assert!(atk.active_status[0].probability > 0.);
        }
        if kind == ShortSword {
            enter(&mut p, Action::for_job(State::NormalAttackSkill), &[2, 46])?;
            assert_eq!(
                enter(&mut p, Action::for_job(State::UpperSlashAfter), &[])?,
                16
            );
            assert_eq!(p.runtime.resources.motions.attack.lift_up, 300);
        }
        if matches!(kind, Blunt | GreatSword) {
            let charge = Action::for_job(State::ChargeCrash);
            for (args, motion) in [
                (&[0, 0][..], 43),
                (&[1, 0][..], 44),
                (&[2][..], 45),
                (&[3, 600][..], 45),
            ] {
                assert_eq!(enter(&mut p, charge, args)?, motion);
            }
            assert!(p.runtime.resources.motions.attack.damage_bonus > 0);
        }
        if kind == Katana {
            for n in 0..2 {
                assert_eq!(
                    enter(&mut p, Action::JumpAttack, &[17, n])?,
                    23 + n as usize
                );
            }
        }
        enter(&mut p, Action::Standing, &[])?;
        assert!(!p.effects.animations.iter().any(|a| a.attached));
    }
    Ok(())
}

/// 78FE38..78FF63 按真实 Z 起手，到 SD 指定帧再按攻击、上挑指令或快捷键。
#[test]
fn mastery_actions_upper_input() -> Result<()> {
    let a = crate::test_archive()?;
    let start = dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?
        .int("upper slash start frame")?;
    for (follow, locked, direction) in [
        ("attack", false, None),
        ("slot", false, Some(LogicalKey::Left)),
        ("skill", false, Some(LogicalKey::Right)),
        ("attack", true, None),
        ("slot", true, None),
        ("skill", true, None),
    ] {
        // 武器奥义补到短剑精通的实际门槛，指令用例包含不上快捷栏的上挑。
        let mut p = player(&a, ShortSword, 2)?;
        assert_eq!(p.runtime.skills.skills[&12].level, 3);
        let slot = if !locked && follow == "skill" {
            crate::skill::slots::allocate_panel_slot(
                46,
                &p.runtime.skills.skills[&46].data,
                &[false; dnf_protocol::skill::SKILL_SLOT_COUNT],
            )?
        } else {
            0
        };
        let entries = &mut p.runtime.skill_input.entries;
        let position = entries.iter().position(|e| *e == Some(46)).unwrap();
        entries.swap(usize::from(slot), position);
        if locked {
            assert_eq!(p.runtime.toggle_skill_command(slot, 46)?, Some(true));
        }
        let bindings = &p.skill_environment.bindings;
        let z = bindings.keys[&(LogicalKey::Skill as i32)].key;
        let shortcut = bindings.shortcuts[0];
        let first = if locked { shortcut } else { z };
        let key = match follow {
            "attack" => bindings.keys[&(LogicalKey::Attack as i32)].key,
            "slot" => shortcut,
            _ => z,
        };
        let horizontal = direction.map(|d| bindings.keys[&(d as i32)].key);
        let mut device = crate::input::BindingInputContext::default();
        let mut press = false;
        let mut second = false;
        let mut attempted = false;
        let mut effect = false;
        let mut mp = 0;
        let allowed = !locked || follow != "skill";
        for now in (10..1600).step_by(10) {
            device.primary.set_key(first, now == 10);
            if key != first || now > 10 {
                device.primary.set_key(key, press);
            }
            if let Some(dir) = horizontal {
                device.primary.set_key(dir, press);
            }
            let held = p.skill_environment.bindings.sample(&mut device, &mut p.runtime, true);
            p.update(now, &held, None)?;
            if press {
                attempted = true;
            }
            if press && allowed {
                let q = p.runtime.pending_request().context("missing short sword upper followup")?;
                assert_eq!(q.state, Action::for_job(State::UpperSlashAfter), "{follow} {now}");
                assert!(q.arguments.is_empty());
                second = true;
            }
            p.apply_local_notifications()?;
            if now == 10 {
                assert_eq!(p.attack_state_code(), 46);
                mp = p.usage.mp.value;
            }
            if press {
                if allowed {
                    assert_eq!(p.runtime.resources.current_motion().unwrap().0.index, 16);
                    let movement = p.runtime.movement.axes[0].parameters;
                    let expected = match direction {
                        None => [100, -250],
                        Some(LogicalKey::Right) => [200, -300],
                        _ => [0, 0],
                    };
                    assert_eq!([movement.straight_speed, movement.acceleration], expected);
                    let attack = &p.runtime.resources.motions.attack;
                    assert_eq!((attack.damage_bonus, attack.lift_up), (11, 300));
                } else {
                    assert_eq!(p.attack_state_code(), 46);
                }
                assert_eq!(p.usage.mp.value, mp);
            }
            if p.runtime.action.state == Action::Standing {
                break;
            }
            if second {
                effect |= p.effects.animations[1].attached;
            }
            let frame = p.runtime.command_context(None).animation_frame;
            press = !attempted && frame >= start;
            if p.attack_state_code() == 46 {
                let skill = &p.runtime.skills.skills[&46];
                assert_eq!(skill.enabled_for_state, frame >= start);
                let cmd = &p.runtime.checker.commands[skill.command_bindings.commands[0]];
                assert_eq!(cmd.enabled, frame >= start && !locked);
            }
        }
        assert!(attempted);
        assert_eq!(second, allowed);
        assert_eq!(effect, allowed);
        assert_eq!(p.runtime.action.state, Action::Standing);
        assert!(!p.effects.animations[1].attached);
    }
    Ok(())
}

/// 武器、武器奥义、装备加级和起始帧都参与短剑上挑的允许判定。
#[test]
fn mastery_actions_upper_gate() -> Result<()> {
    use crate::character::character_entry::SkillLevelAdjustment;
    let a = crate::test_archive()?;
    for (kind, passive, level, equipment, allowed) in [
        (ShortSword, false, 7, 0, false),
        (ShortSword, true, 1, 0, false),
        (ShortSword, true, 1, 1, true),
        (GreatSword, true, 7, 0, false),
    ] {
        let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], kind.index(), 0, 60, 1)?;
        let mut levels = vec![[12, level], [46, 1]];
        if passive {
            levels.push([27, 1]);
        }
        p.install_skills_with_equipment(&a, &levels, &[SkillLevelAdjustment {
            job: 0, skill: 12, amount: equipment,
        }])?;
        enter(&mut p, Action::for_job(State::NormalAttackSkill), &[2, 46])?;
        for (frame, now) in [(2, 10), (3, 30)] {
            p.runtime.resources.motions.seek_frame(frame, now)?;
            p.update(now, &BTreeSet::from([LogicalKey::Attack as i32]), None)?;
            assert_eq!(p.runtime.pending_request().map(|q| q.state),
                (allowed && frame == 3).then_some(Action::for_job(State::UpperSlashAfter)));
            if frame == 2 {
                p.update(20, &BTreeSet::new(), None)?;
            }
        }
    }
    Ok(())
}

/// 78C7C9..78C982 巨剑长按、点按、再次按技能或 X 均不增加拔刀斩阶段或改变首段伤害。
#[test]
fn mastery_actions_great_sword_draw() -> Result<()> {
    let a = crate::test_archive()?;
    let mut reference = None;
    for mode in ["tap", "hold", "again", "attack"] {
        let mut p = player(&a, GreatSword, 7)?;
        p.skill_environment.inventory.observe(&dnf_protocol::inventory::Item {
            slot: 169, id: 3037, additional: 1, ..Default::default()
        });
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries.iter().position(|e| *e == Some(9)).unwrap();
        entries.swap(slot, 0);
        let key = p.skill_environment.bindings.shortcuts[0];
        let attack = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
        let mut device = crate::input::BindingInputContext::default();
        let mut timeline = vec![];
        let mut follow = false;
        for now in (10..3000).step_by(10) {
            device.primary.set_key(key, now == 10 || mode == "hold" || mode == "again" && follow);
            device.primary.set_key(attack, mode == "attack" && follow);
            let held = p.skill_environment.bindings.sample(&mut device, &mut p.runtime, true);
            p.update(now, &held, None)?;
            if let Some(q) = p.runtime.pending_request() {
                assert!(q.arguments.is_empty());
                assert_eq!(q.state, if now == 10 { Action::for_job(State::MomentarySlash) } else { Action::Standing });
            }
            p.apply_local_notifications()?;
            if p.runtime.action.state == Action::Standing {
                break;
            }
            let frame = p.runtime.command_context(None).animation_frame;
            follow = frame >= 8;
            timeline.push((frame, p.runtime.resources.motions.attack.damage_bonus));
        }
        assert!(follow);
        assert_eq!(p.runtime.action.state, Action::Standing);
        assert!(timeline.iter().all(|&(_, bonus)| bonus == 400));
        assert_eq!(reference.get_or_insert_with(|| timeline.clone()), &timeline, "{mode}");
    }
    Ok(())
}

/// 真实快捷栏的按下、松开和再次按下，追加拔刀不能二次使用技能。
#[test]
fn mastery_actions_keys() -> Result<()> {
    let a = crate::test_archive()?;
    for (id, kind, first, second, frame) in [
        (67, Katana, 31, 32, 3),
        (8, Katana, 3, 4, 3),
        (9, LightSword, 8, 8, 8),
        (46, ShortSword, 2, 16, 3),
        (68, GreatSword, 43, 44, 0),
        (77, Katana, 61, 62, 3),
    ] {
        let mut p = player(&a, kind, 7)?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 1,
                ..Default::default()
            });
        let entries = &mut p.runtime.skill_input.entries;
        let index = entries.iter().position(|e| *e == Some(id)).unwrap();
        entries.swap(index, 0);
        let key = p.skill_environment.bindings.shortcuts[0];
        let mut devices = crate::input::BindingInputContext::default();
        devices.primary.set_key(key, true);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        p.update(10, &keys, None)?;
        p.apply_local_notifications()?;
        assert_eq!(
            p.runtime.resources.current_motion().unwrap().0.index,
            first,
            "id={id}"
        );
        let value = p.usage.mp.value;
        let mut recovery = p.runtime.regeneration;
        devices.primary.set_key(key, false);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        p.update(15, &keys, None)?;
        p.apply_local_notifications()?;
        if id != 68 {
            p.runtime.resources.motions.seek_frame(frame, 15)?;
        }
        devices.primary.set_key(key, true);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        p.update(if id == 68 { 1100 } else { 16 }, &keys, None)?;
        p.apply_local_notifications()?;
        assert_eq!(
            p.runtime.resources.current_motion().unwrap().0.index,
            second,
            "id={id}"
        );
        if id == 68 {
            for t in [2100, 3100, 3101] {
                let keys = p
                    .skill_environment
                    .bindings
                    .sample(&mut devices, &mut p.runtime, true);
                p.update(t, &keys, None)?;
                p.apply_local_notifications()?;
            }
            assert_eq!(p.objects.instances.len(), 1);
            assert_eq!(p.objects.instances[0].definition.index, 20030);
            // 蓄力跨过多次回蓝。按同一角色时钟和起始余量独立计算，仍要求只扣一次 MP。
            let elapsed = p
                .runtime
                .regeneration
                .previous_ms
                .wrapping_sub(recovery.previous_ms);
            let rate = p.runtime.attributes.integer("[mp regen speed]")?;
            let restored = recovery
                .accumulate_mp(rate, elapsed as f32)
                .unwrap_or_default();
            assert_eq!(p.usage.mp.value, value + restored);
        }
        if id == 77 {
            assert_eq!(p.usage.mp.value, value);
            assert!(
                p.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path.ends_with("moonlightslash2.ani"))
            );
        }
        if id == 9 || id == 46 {
            assert_eq!(p.usage.mp.value, value);
            if id == 9 {
                assert_eq!(
                    p.runtime.resources.motions.attack.active_status[0].status,
                    6
                );
            }
        }
    }
    Ok(())
}

/// 原创建入口只在控制端执行，远端沿用 15 的编号和归属。基础与附加动画结束后不保留碰撞。
#[test]
fn mastery_actions_objects() -> Result<()> {
    let a = crate::test_archive()?;
    for kind in [Blunt, GreatSword, LightSword] {
        let mut p = player(&a, kind, 7)?;
        let mut peer = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        peer.runtime.network_identity = p.runtime.network_identity;
        peer.runtime.controlling = false;
        let index = if kind == LightSword {
            for actor in [&mut p, &mut peer] {
                assert_eq!(
                    enter(actor, Action::for_job(State::DashAttackMultiHit), &[])?,
                    11
                );
            }
            20020
        } else {
            let state = Action::for_job(State::ChargeCrash);
            for actor in [&mut p, &mut peer] {
                enter(actor, state, &[2])?;
                enter(actor, state, &[3, 1])?;
                actor.update(1, &BTreeSet::new(), None)?;
                assert!(actor.objects.instances.is_empty());
                enter(actor, state, &[2])?;
                enter(actor, state, &[3, 1000])?;
                actor.update(2, &BTreeSet::new(), None)?;
                actor.update(3, &BTreeSet::new(), None)?;
            }
            20030
        };
        assert_eq!(p.objects.instances.len(), 1);
        assert!(peer.objects.instances.is_empty());
        let mut messages = Vec::new();
        p.objects.publish_creations(1, &mut messages)?;
        p.objects.publish_creations(1, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let body = &messages[0].body;
        let mut bad = body.clone();
        bad[13] ^= 1;
        assert!(!peer.receive_mastery_object(&bad, 1, 3)?);
        assert!(!peer.receive_mastery_object(body, 0, 3)?);
        assert!(peer.receive_mastery_object(body, 1, 3)?);
        assert!(!peer.receive_mastery_object(body, 1, 3)?);
        if kind == LightSword {
            // 5ECCF8 → 4AAE9F，只有剑气的首次更新发声，状态通知和重复的 15 都不补播。
            for actor in [&mut p, &mut peer] {
                actor.objects.collect_outputs();
                check_sound(actor, "THRUST_BEAMS", 0);
                actor.objects.advance(3, [0; 3], true)?;
                check_sound(actor, "THRUST_BEAMS", 1);
                actor.objects.outputs.clear();
                actor.objects.advance(3, [0; 3], true)?;
                actor.objects.advance(20, [0; 3], true)?;
                check_sound(actor, "THRUST_BEAMS", 0);
            }
        }
        for actor in [&p, &peer] {
            let o = &actor.objects.instances[0];
            assert_eq!(o.definition.index, index);
            let info = o.attack.as_ref().unwrap();
            if kind == LightSword {
                assert!(info.damage_bonus < 0);
                assert_eq!(o.position(), [0, 1, 1]);
            } else {
                assert!(info.damage > 0.);
                assert_eq!(o.position()[0].abs(), 120);
                assert_eq!(o.attached.len(), 1);
            }
            assert_eq!(o.local_identity(), p.objects.instances[0].local_identity());
        }
        p.objects.advance_on_map(3000, [0; 3], true, None)?;
        assert!(p.objects.instances.iter().all(|o| o.dead));
        p.objects.publish_removals(&mut messages)?;
        assert_eq!(messages.len(), 2);
    }
    let mut p = player(&a, LightSword, 2)?;
    enter(&mut p, Action::for_job(State::DashAttackMultiHit), &[])?;
    p.objects.advance(20, [0; 3], true)?;
    assert!(p.objects.instances.is_empty());
    check_sound(&p, "THRUST_BEAMS", 0);
    check_sound(&p, "BEAMSWDB", 1);
    Ok(())
}

/// 钝器只有登记过的目标第一次满足落地判定时生成攻击，超时和原受击者均受约束。
#[test]
fn mastery_actions_landing() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = player(&a, Blunt, 7)?;
    let mut peer = player(&a, Blunt, 7)?;
    p.runtime.network_identity = Some([0x111, 23]);
    peer.runtime.network_identity = p.runtime.network_identity;
    peer.runtime.controlling = false;
    let target = [0x222, 12];
    enter(&mut p, Action::JumpAttack, &[])?;
    assert_eq!(p.runtime.resources.motions.attack.bounce, 1);
    p.jump_contact(target, true, 10);
    p.check_landing(target, [1, 2, 0], true, 10)?;
    p.check_landing(target, [1, 2, 0], false, 20)?;
    p.check_landing([0x222, 13], [1, 2, 0], true, 21)?;
    assert!(p.objects.instances.is_empty());
    p.check_landing(target, [1, 2, 0], true, 30)?;
    p.check_landing(target, [1, 2, 0], true, 31)?;
    assert_eq!(p.objects.instances.len(), 1);
    let mut messages = vec![];
    p.objects.publish_creations(1, &mut messages)?;
    assert!(peer.receive_mastery_object(&messages[0].body, 1, 30)?);
    for actor in [&p, &peer] {
        let o = &actor.objects.instances[0];
        assert_eq!(o.definition.index, 20059);
        assert!(o.excludes_target(target));
        assert_eq!(o.position(), [1, 2, 0]);
        assert_eq!(o.attached.len(), 2);
        assert!(o.attack.as_ref().unwrap().damage > 0.);
    }
    enter(&mut p, Action::JumpAttack, &[])?;
    p.jump_contact(target, false, 0);
    p.check_landing(target, [1, 2, 0], true, 2000)?;
    assert_eq!(p.objects.instances.len(), 1);
    Ok(())
}

/// 后跳斩和普通跳跃攻击的解锁列不同。检查按键、消耗和远端冲击波。
#[test]
fn mastery_actions_back_step() -> Result<()> {
    use crate::character::state::{JumpMode, JumpPhase};
    let a = crate::test_archive()?;
    let mut p = player(&a, Blunt, 2)?;
    let mut peer = player(&a, Blunt, 2)?;
    p.runtime.network_identity = Some([0x111, 23]);
    peer.runtime.network_identity = p.runtime.network_identity;
    peer.runtime.controlling = false;
    enter(&mut p, Action::JumpAttack, &[])?;
    assert_eq!(p.runtime.resources.motions.attack.bounce, 0);
    enter(&mut p, Action::Standing, &[])?;
    enter(
        &mut p,
        Action::Jump,
        &JumpPhase::Airborne.arguments(JumpMode::Alternate, 200),
    )?;
    let before = p.usage.mp.value;
    p.update(10, &BTreeSet::from([LogicalKey::Attack as i32]), None)?;
    p.apply_local_notifications()?;
    assert_eq!(p.runtime.action.current_attack_skill, 49);
    assert!(p.usage.mp.value < before);
    assert_eq!(p.runtime.resources.motions.attack.bounce, 1);
    let target = [0x222, 12];
    p.jump_contact(target, false, 0);
    p.check_landing(target, [1, 2, 0], true, 30)?;
    let mut messages = vec![];
    p.objects.publish_creations(1, &mut messages)?;
    assert_eq!(messages.len(), 1);
    assert!(peer.receive_mastery_object(&messages[0].body, 1, 30)?);
    assert!(peer.objects.instances[0].excludes_target(target));
    Ok(())
}

/// 正面、背击、失败和超时各沿职业防御入口判定，后退结束才允许冲击波。
#[test]
fn mastery_actions_guard() -> Result<()> {
    use crate::combat::character_hit::HitCharacter;
    let a = crate::test_archive()?;
    let contact = crate::collision::CollisionBox::from_bounds([0, 0, 25, 20, 10, 30]);
    let atk = crate::attack::AttackInfo {
        damage: 50.,
        attack_type: 0,
        ..Default::default()
    };
    let guard = Action::for_job(State::Guard);
    for kind in [ShortSword, GreatSword, Katana] {
        let mut p = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        assert_eq!(enter(&mut p, guard, &[0, 0, 0, 1])?, 0);
        p.before_defense(crate::combat::character_hit::DefenseHit {
            attack: &atk,
            direction: Direction::Left,
            contact,
            stuck: false,
            seed: None,
            attacker_flags: 0x211,
        })?;
        assert_ne!(p.defense_response(1)?.kind, 2);
        p.before_defense(crate::combat::character_hit::DefenseHit {
            attack: &atk,
            direction: Direction::Right,
            contact,
            stuck: true,
            seed: None,
            attacker_flags: 0x211,
        })?;
        assert_ne!(p.defense_response(1)?.kind, 2);
        p.before_defense(crate::combat::character_hit::DefenseHit {
            attack: &atk,
            direction: Direction::Right,
            contact,
            stuck: false,
            seed: None,
            attacker_flags: 0x211,
        })?;
        assert_eq!(p.defense_response(1)?.damage_percent, 60);
        p.hit_notification(crate::combat::hit_receive::HitCallback::TargetAfter, false)?;
        p.apply_local_notifications()?;
        assert!(p.objects.instances.is_empty());
        p.update(210, &BTreeSet::new(), None)?;
        if kind == Katana {
            assert!(p.objects.instances.is_empty());
        } else {
            assert_eq!(p.objects.instances.len(), 1);
            let o = &p.objects.instances[0];
            assert_eq!(o.definition.index, 20039);
            let info = o.attack.as_ref().unwrap();
            assert_eq!(info.active_status[0].status, 3);
            assert!(info.active_status[0].probability > 0.);
            let mut messages = vec![];
            p.objects.publish_creations(1, &mut messages)?;
            let mut peer = player(&a, kind, 7)?;
            peer.runtime.network_identity = p.runtime.network_identity;
            peer.runtime.controlling = false;
            assert!(peer.receive_mastery_object(&messages[0].body, 1, 210)?);
            assert_eq!(peer.objects.instances[0].definition.index, 20039);
        }
        enter(&mut p, Action::Standing, &[])?;
    }
    let mut p = player(&a, GreatSword, 7)?;
    enter(&mut p, guard, &[0, 0, 0, 1])?;
    p.update(401, &BTreeSet::new(), None)?;
    p.before_defense(crate::combat::character_hit::DefenseHit {
        attack: &atk,
        direction: Direction::Right,
        contact,
        stuck: false,
        seed: None,
        attacker_flags: 0x211,
    })?;
    p.apply_local_notifications()?;
    p.update(611, &BTreeSet::new(), None)?;
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 78585E、7858F1 记录首击时的 ATK。延迟期间换动作、目标移动、消息重放都不能破坏副本。
#[test]
fn mastery_actions_dual() -> Result<()> {
    let a = crate::test_archive()?;
    for (kind, n, direction) in [
        (LightSword, 0, 1),
        (LightSword, 1, 2),
        (LightSword, 2, 1),
        (Katana, 0, 1),
        (Katana, 1, 0),
    ] {
        let mut p = player(&a, kind, 7)?;
        let mut peer = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        peer.runtime.network_identity = p.runtime.network_identity;
        peer.runtime.controlling = false;
        let target = [0x222, 12];
        let contact = crate::collision::CollisionBox::from_bounds([10, 20, 30, 10, 12, 16]);
        for actor in [&mut p, &mut peer] {
            if kind == LightSword {
                enter(actor, Action::NormalAttack, &[n, 67])?;
            } else {
                enter(actor, Action::JumpAttack, &[17, n])?;
            }
            actor.dual_contact(target, [10, 20, 0], contact)?;
            enter(actor, Action::Standing, &[])?;
        }
        let mut messages = vec![];
        p.objects.publish_creations(1, &mut messages)?;
        p.objects.publish_creations(1, &mut messages)?;
        assert_eq!(messages.len(), 2);
        assert!(peer.receive_mastery_object(&messages[0].body, 1, 0)?);
        let packet = dnf_protocol::peer::DualSwordHitPacket::decode_body(&messages[1].body)?;
        assert_eq!(packet.direction, direction);
        assert!(peer.receive_dual_hit(packet));
        assert!(!peer.receive_dual_hit(packet));
        for actor in [&mut p, &mut peer] {
            let o = &mut actor.objects.instances[0];
            assert!(o.next_dual(49, Some).is_none());
            let (id, event) = o.next_dual(50, Some).unwrap();
            let point = event.contact([500, 0, 0], [20, 20, 10], false, 10, || {
                panic!("跟随受体的追击不应读取当前帧边界")
            })?;
            assert_eq!(target, id);
            assert_eq!(point.origin, [25., 26., 48.]);
            assert!(!o.install_dual([0x222, 13]));
            assert!(o.install_dual(target));
            assert!(!o.install_dual(target));
            let attack = o.attack.as_ref().unwrap();
            assert_eq!(attack.attack_direction, i32::from(direction));
            assert!(attack.blood && attack.attack_enemy);
        }
    }
    Ok(())
}

/// 猛龙按实际武器切换第四或第五段收招，光剑写入空异常槽并经 1A 传递追击。
#[test]
fn mastery_actions_rapid() -> Result<()> {
    let a = crate::test_archive()?;
    let state = Action::for_job(State::RapidMoveSlash);
    for kind in [ShortSword, Katana, LightSword] {
        let mut p = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        let count = if kind == ShortSword { 5 } else { 4 };
        for n in 0..count {
            let last = usize::from(n + 1 == count);
            assert_eq!(enter(&mut p, state, &[0, 1])?, 47 + last);
            assert_eq!(enter(&mut p, state, &[1, 4])?, 49 + last);
            let info = &p.runtime.resources.motions.attack;
            assert_eq!(
                info.active_status.iter().any(|a| a.status == 6),
                kind == LightSword
            );
            assert_eq!(info.damage_bonus, if last == 1 { 140 } else { 20 });
        }
        p.dual_contact(
            [0x222, 12],
            [20, 20, 0],
            crate::collision::CollisionBox::from_bounds([10, 10, 30, 10, 20, 10]),
        )?;
        let mut messages = Vec::new();
        p.objects.publish_creations(1, &mut messages)?;
        let hit = dnf_protocol::peer::DualSwordHitPacket::decode_body(&messages[1].body)?;
        assert!(hit.follow_owner);
        assert_eq!(hit.delay, 200);
        enter(&mut p, Action::Standing, &[])?;
    }
    Ok(())
}

/// 银光落刃从空中经过停顿、下落、巨剑重置和实际 Z 轴阻挡进入落地。
#[test]
fn mastery_actions_ashen() -> Result<()> {
    use crate::action::Command;
    use crate::character::runtime_resources::ActionOutput;

    // 639D40 写入对象的声音在首次更新时播放，命中声音不应随空挥发出。
    let sounds = |p: &PlayerCharacter| {
        p.objects.outputs.iter().filter_map(|(id, _, _, command)| match command {
            Command::Sound(tag) => Some((*id, tag.clone())),
            _ => None,
        }).collect::<Vec<_>>()
    };
    let a = crate::test_archive()?;
    for (kind, height) in [(GreatSword, 400.), (Katana, 400.), (GreatSword, 60.)] {
        let mut p = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        p.runtime.physics.axes[2].position = height;
        enter(&mut p, Action::for_job(State::AshenFork), &[])?;
        let res = &p.runtime.resources;
        let swing = res.weapon_sound(1);
        assert!(!swing.is_empty());
        assert_eq!(res.motions.attack.hit_wav, res.weapon_sound(3));
        let tags: Vec<_> = res.outputs.iter().filter_map(|output| match output {
            ActionOutput::SoundResource(tag) => Some(tag.as_str()),
            _ => None,
        }).collect();
        assert_eq!(tags, [swing.as_str(), "SKYRADE_SWING"]);
        p.update(190, &BTreeSet::new(), None)?;
        assert_eq!(p.runtime.physics.axes[2].velocity, 0.);
        p.update(200, &BTreeSet::new(), None)?;
        assert!(p.runtime.physics.axes[2].velocity < 0.);
        p.runtime.resources.motions.hit_history.objects.insert(7);
        p.update(310, &BTreeSet::new(), None)?;
        if height > 100. {
            assert_eq!(
                p.runtime.resources.motions.hit_history.objects.is_empty(),
                kind == GreatSword
            );
        }
        p.apply_local_notifications()?;
        p.update(850, &BTreeSet::new(), None)?;
        p.apply_local_notifications()?;
        assert_ne!(p.runtime.action.state, Action::for_job(State::AshenFork));
        if height > 100. {
            assert_eq!(p.objects.instances.len(), 1);
            let o = &p.objects.instances[0];
            assert_eq!(o.definition.index, 20016);
            assert!(o.attack.as_ref().unwrap().damage > 0.);
            assert_eq!(o.attack.as_ref().unwrap().hit_wav, "R_SHOCKWAVE_HIT");
            assert_eq!(o.attached.len(), 2);
            let mut messages = vec![];
            p.objects.publish_creations(1, &mut messages)?;
            assert_eq!(messages.len(), 1);
            let mut peer = player(&a, kind, 7)?;
            peer.runtime.network_identity = p.runtime.network_identity;
            peer.runtime.controlling = false;
            peer.objects.remote = true;
            assert!(peer.receive_mastery_object(&messages[0].body, 1, 850)?);
            assert!(!peer.receive_mastery_object(&messages[0].body, 1, 850)?);
            for actor in [&mut p, &mut peer] {
                actor.objects.advance(870, [0; 3], true)?;
                let wave = &actor.objects.instances[0];
                assert_eq!(sounds(actor), [(wave.id, "SAJAHU_SPREAD".into())]);
                actor.objects.outputs.clear();
                actor.objects.advance(890, [0; 3], true)?;
                assert!(sounds(actor).is_empty());
            }
            p.objects.advance_on_map(5000, [0; 3], true, None)?;
            assert!(p.objects.instances.iter().all(|o| o.dead));
            assert!(sounds(&p).is_empty());
        } else {
            assert!(p.objects.instances.is_empty());
            assert!(sounds(&p).is_empty());
        }
    }
    Ok(())
}

/// 79E5A7、79E78B 验证不同施法阶段、附层、阵营、对象参数和重复通知。
#[test]
fn swordman_stolen_casts() -> Result<()> {
    use crate::character::equipment_effects::AuraActor;
    let a = crate::test_archive()?;
    for (skill, args, object) in [
        (32, [0, 0, 32, 0, 600, 1, 4, 4], 20018),
        (41, [0, 0, 41, 400, 550, 0, 4, 0], 20013),
    ] {
        let make = || -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 1)?;
            p.runtime.network_identity = Some([0x111, 22]);
            p.install_skills(&a, &[[skill, 1]])?;
            Ok(p)
        };
        let mut p = make()?;
        let mut peer = make()?;
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        for actor in [&mut p, &mut peer] {
            enter(actor, Action::Casting, &args)?;
            if skill == 41 {
                assert!(actor.objects.instances.is_empty());
                enter(actor, Action::Casting, &[1])?;
            } else {
                assert_eq!(actor.runtime.casting_gauge_width(), None);
            }
        }
        let mut out = vec![];
        p.objects.publish_creations(1, &mut out)?;
        let msg = out.first().context("missing stolen cast object")?;
        assert!(peer.receive_mastery_object(&msg.body, 1, 0)?);
        assert!(!peer.receive_mastery_object(&msg.body, 1, 0)?);
        let o = &peer.objects.instances[0];
        assert_eq!(o.definition.index, object);
        if skill == 32 {
            assert_eq!(o.attack.as_ref().unwrap().damage, 552.);
            assert_eq!(o.position(), peer.runtime.position());
            for actor in [&mut p, &mut peer] {
                let layers = |p: &PlayerCharacter| {
                    p.effects.animations[p.effects.melee_end..]
                        .iter()
                        .filter(|e| e.attached)
                        .count()
                };
                assert!(actor.runtime.shows_super_armor());
                assert_eq!(layers(actor), 2);
                enter(actor, Action::Casting, &[1])?;
                assert!(actor.runtime.shows_super_armor());
                assert_eq!(layers(actor), 2);
                assert_eq!(actor.objects.instances.len(), 1);
                enter(actor, Action::Standing, &[])?;
                assert!(!actor.runtime.shows_super_armor());
                assert_eq!(layers(actor), 0);
            }
        } else {
            let point = AuraActor {
                identity: [0x111, 22],
                position: o.position(),
                team: 0,
                excluded: false,
            };
            let target = AuraActor {
                identity: [0x111, 23],
                team: 1,
                ..point
            };
            let mut fields = crate::character::equipment_effects::AuraChanges::default();
            peer.objects.scan_object_auras(0, 0, &[point, target], &mut fields);
            let mut best = vec![];
            fields.append_to(&mut best);
            assert_eq!(best.len(), 2);
            assert_eq!(
                best.iter().map(|(id, c)| (*id, c.kind, c.value)).collect::<Vec<_>>(),
                [(target.identity, 26, -3.), (target.identity, 32, -1290.)]
            );
        }
    }
    Ok(())
}

/// 790B29 校验偷学、蓄力一半和完全蓄力的对象编号、速度、寿命、伤害和命中间隔。
#[test]
fn swordman_grand_wave() -> Result<()> {
    use dnf_protocol::peer::PassiveObjectPacket;
    let a = crate::test_archive()?;
    let action = Action::for_job(State::GrandWave);
    for (charge, expected) in [
        (0, (20019, 424, 300, 100, 500)),
        (350, (20019, 508, 375, 110, 400)),
        (700, (20008, 593, 450, 120, 300)),
    ] {
        let make = || -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(
                &a,
                0,
                [0.; 3],
                0,
                0,
                60,
                if charge == 0 { 1 } else { 4 },
            )?;
            p.runtime.network_identity = Some([0x111, 22]);
            let mut levels = vec![[50, 1]];
            if charge > 0 {
                levels.push([51, 1]);
            }
            p.install_skills(&a, &levels)?;
            Ok(p)
        };
        let mut p = make()?;
        let mut peer = make()?;
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        for actor in [&mut p, &mut peer] {
            assert_eq!(enter(actor, action, &[0, 0])?, 1);
            if charge != 0 {
                enter(actor, action, &[1, 0])?;
            }
            enter(actor, action, &[2, charge])?;
            assert!(actor.runtime.skills.skills[&50].isInCoolTime(0));
        }
        let mut out = vec![];
        for now in (10..2000).step_by(10) {
            p.update(now, &BTreeSet::new(), None)?;
            p.apply_local_notifications()?;
            p.objects.publish_creations(1, &mut out)?;
            if let Some(msg) = out.first() {
                let packet = PassiveObjectPacket::decode_body(&msg.body)?;
                let [a, b, c, d] = packet.data[..] else {
                    anyhow::bail!("missing grand wave data")
                };
                assert_eq!(packet.motion.life, 700);
                assert_eq!(
                    (
                        packet.index,
                        packet.parameter,
                        packet.motion.speed[0],
                        u16::from_le_bytes([a, b]),
                        u16::from_le_bytes([c, d])
                    ),
                    expected
                );
                assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
                assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
                break;
            }
        }
        assert_eq!(out.len(), 1);
    }
    Ok(())
}

/// 785647、78AC16、78AE0C 覆盖试探、重复通知、吸血直击、命中后出血变化和增益到期。
#[test]
fn swordman_blood_lust() -> Result<()> {
    let a = crate::test_archive()?;
    for bleeding in [false, true] {
        let action = Action::for_job(State::BloodLust);
        let make = || -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 1)?;
            p.runtime.network_identity = Some([0x111, 22]);
            p.install_skills(&a, &[[31, 1]])?;
            Ok(p)
        };
        let mut p = make()?;
        let mut peer = make()?;
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        let target = [0x222, 19];
        let key = 0x2220013;
        for actor in [&mut p, &mut peer] {
            assert_eq!(enter(actor, action, &[0, 31])?, 10);
            assert!(enter(actor, action, &[1, 31, key]).is_err());
            actor.grab_contact(target, crate::collision::CollisionBox::from_bounds([1; 6]));
            if actor.runtime.controlling {
                assert_eq!(
                    actor.runtime.pending_request().unwrap().arguments,
                    [1, 31, key]
                );
                actor.apply_local_notifications()?;
            } else {
                enter(actor, action, &[1, 31, key])?;
            }
            assert!(enter(actor, action, &[1, 31, key]).is_err());
            assert_eq!(actor.grab_target(), Some(key as u32));
            assert_eq!(actor.runtime.resources.motions.attack.damage, 276.);
            assert_eq!(actor.grab_position(target, [0; 3], 90).unwrap()[2], 20);
            actor.update(99, &BTreeSet::new(), None)?;
            assert!(actor.direct_contact(target, 0).is_none());
            actor.update(100, &BTreeSet::new(), None)?;
            assert_eq!(
                actor.direct_contact(target, 0).is_some(),
                actor.runtime.controlling
            );
            assert!(actor.direct_contact(target, 0).is_none());
            actor.observe_grab_status(target, bleeding);
            actor.update(750, &BTreeSet::new(), None)?;
            assert_eq!(
                actor.runtime.common_skills.changes().next().unwrap().value,
                15.
            );
            assert!(actor.grab_position(target, [0; 3], 90).is_none());
        }
        let mut out = vec![];
        p.objects.publish_creations(1, &mut out)?;
        let msg = out.first().context("missing blast")?;
        assert!(peer.receive_mastery_object(&msg.body, 1, 750)?);
        assert!(!peer.receive_mastery_object(&msg.body, 1, 750)?);
        let obj = &peer.objects.instances[0];
        assert_eq!(obj.definition.index, if bleeding { 20049 } else { 20017 });
        assert!(obj.blast_target(target));
        assert_eq!(
            obj.attack.as_ref().unwrap().damage,
            if bleeding { 690. } else { 414. }
        );
        p.update(1200, &BTreeSet::new(), None)?;
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.action.state, Action::Standing);
        let expires = 750 + if bleeding { 20000 } else { 10000 };
        p.update(expires - 1, &BTreeSet::new(), None)?;
        assert!(p.runtime.common_skills.active(31));
        p.update(expires, &BTreeSet::new(), None)?;
        assert!(!p.runtime.common_skills.active(31));
    }
    Ok(())
}

/// 78AF97 满蓄力只发一次闪光，松手后着色恢复。中途受击同样触发冷却。
#[test]
fn swordman_grand_charge() -> Result<()> {
    let a = crate::test_archive()?;
    let action = Action::for_job(State::GrandWave);
    let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 4)?;
    p.install_skills(&a, &[[50, 1], [51, 1], [47, 1]])?;
    let entries = &mut p.runtime.skill_input.entries;
    let slot = entries.iter().position(|e| *e == Some(50)).unwrap();
    entries.swap(0, slot);
    let key = p.skill_environment.bindings.shortcuts[0];
    let mut device = crate::input::BindingInputContext::default();
    let mut sample = |p: &mut PlayerCharacter, now, down| -> Result<()> {
        device.primary.set_key(key, down);
        let held = p.skill_environment.bindings.sample(&mut device, &mut p.runtime, true);
        p.update(now, &held, None)
    };
    sample(&mut p, 10, true)?;
    assert_eq!(p.runtime.pending_request().unwrap().state, action);
    p.apply_local_notifications()?;
    let mut start = None;
    for now in (20..2000).step_by(10) {
        sample(&mut p, now, true)?;
        if let Some(q) = p.runtime.pending_request() {
            assert_eq!(q.arguments, [1, 0]);
            p.apply_local_notifications()?;
            start = Some(now);
            break;
        }
    }
    let start = start.context("missing charge phase")?;
    for ms in [699, 700, 701, 1000] {
        sample(&mut p, start + ms, true)?;
        assert!(p.runtime.pending_request().is_none());
        // GrandWaveFullCharge1/2 各五帧，每帧 40 毫秒，按住不重复生成。
        assert_eq!(p.objects.effects.len(), if (700..900).contains(&ms) { 2 } else { 0 }, "{ms}");
    }
    assert_eq!(p.effects.motion_color, Some([255, 220, 220, 255]));
    sample(&mut p, start + 1010, false)?;
    assert_eq!(p.runtime.pending_request().unwrap().arguments, [2, 1010]);
    p.apply_local_notifications()?;
    assert_eq!(p.effects.motion_color, None);
    assert!(p.runtime.skills.skills[&50].isInCoolTime(start + 1010));
    assert_eq!(p.runtime.common_skills.wave_mark_count(), 1);
    check_sound(&p, "WAVE_CARVING", 1);
    check_sound(&p, "WAVE_CARVING_LOOP", 1);
    check_sound(&p, "SM_SURA_JINGONG", 1);
    assert!(!p.runtime.common_skills.active(47));
    Ok(())
}

/// 87E660、87E7C0 按投影距离取样，重复绘制不增加长度，头尾绘制次序由构造参数决定。
#[test]
fn swordman_draw_tail() {
    use crate::character::action_effects::CNDrawTail;
    for forward in [false, true] {
        let mut tail = CNDrawTail::new(vec![(1, 255), (2, 170), (3, 100)], 10, forward);
        tail.advance([0, 0, 0]);
        tail.advance([0, 50, 50]);
        assert_eq!(tail.samples().count(), 1);
        tail.advance([30, 0, 0]);
        tail.advance([30, 0, 0]);
        let mut expected = vec![
            (1, 255, [30, 0, 0]),
            (2, 170, [20, 0, 0]),
            (3, 100, [10, 0, 0]),
        ];
        if !forward {
            expected.reverse();
        }
        assert_eq!(tail.samples().collect::<Vec<_>>(), expected);
    }
}

/// 双击方向后第一次攻击触发前冲，松开再按同一攻击键才能接连突刺。
#[test]
fn swordman_thrust_input() -> Result<()> {
    let a = crate::test_archive()?;
    let start = dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?
        .int("damh start frame")?;
    for (kind, growth, locked, shortcut, remap) in [
        (ShortSword, 0, false, false, false),
        (LightSword, 1, false, false, true),
        (Katana, 1, false, false, false),
        (Katana, 1, true, false, false),
        (Blunt, 1, true, true, false),
        (GreatSword, 1, false, true, false),
    ] {
        let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], kind.index(), 0, 60, growth)?;
        p.runtime.network_identity = Some([0x111, 23]);
        p.install_skills(&a, &[[11, 1]])?;
        // 攻击指令不依赖技能快捷栏，普通指令用例将连突刺放在技能面板。
        let slot_index = if shortcut {
            0
        } else {
            crate::skill::slots::allocate_panel_slot(
                11,
                &p.runtime.skills.skills[&11].data,
                &[false; dnf_protocol::skill::SKILL_SLOT_COUNT],
            )?
        };
        let entries = &mut p.runtime.skill_input.entries;
        let index = entries.iter().position(|e| *e == Some(11)).unwrap();
        entries.swap(usize::from(slot_index), index);
        if locked {
            assert_eq!(p.runtime.toggle_skill_command(slot_index, 11)?, Some(true));
        }
        let bindings = &mut p.skill_environment.bindings;
        if remap {
            let key = bindings.keys[&(LogicalKey::Skill as i32)].clone();
            let old = bindings
                .keys
                .insert(LogicalKey::Attack as i32, key)
                .unwrap();
            bindings.keys.insert(LogicalKey::Skill as i32, old);
        }
        let right = bindings.keys[&(LogicalKey::Right as i32)].key;
        let attack = bindings.keys[&(LogicalKey::Attack as i32)].key;
        let slot = bindings.shortcuts[0];
        let mut dev = crate::input::BindingInputContext::default();
        let before = p.usage.mp.value;
        let mut follow = None;
        let mut checked = false;
        for now in (10..1500).step_by(10) {
            dev.primary.set_key(right, now == 10 || now >= 30);
            let press = follow == Some(now);
            // 改键用例持续按住第一次攻击跨过窗口，其他用例在窗口前额外按一次。
            let held_attack = remap && now >= 50 && follow.is_none();
            dev.primary.set_key(
                attack,
                held_attack || matches!(now, 50 | 70) || (press && !shortcut),
            );
            dev.primary.set_key(slot, press && shortcut);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, None)?;
            p.apply_local_notifications()?;
            let state = p.runtime.action.state;
            if now == 30 {
                assert_eq!(state, Action::Running);
            }
            if now == 50 {
                assert_eq!(state, Action::DashAttack);
                check_sound(&p, "SM_THRUST", 1);
                check_sound(&p, &p.runtime.resources.weapon_sound(1), 1);
            }
            if press {
                checked = true;
                let skill = &p.runtime.skills.skills[&11];
                if locked && !shortcut {
                    assert_eq!(state, Action::DashAttack);
                    assert_eq!(p.usage.mp.value, before);
                    assert!(!skill.isInCoolTime(now));
                } else {
                    assert_eq!(
                        state,
                        Action::for_job(State::DashAttackMultiHit),
                        "{kind:?} at {now}"
                    );
                    assert!(p.usage.mp.value < before);
                    assert!(skill.isInCoolTime(now));
                    assert!(!skill.enabled_for_state);
                }
                // 前冲攻击和连突刺分别取武器槽 1。空挥只安装槽 3，不发出命中音。
                let res = &p.runtime.resources;
                let continued = !locked || shortcut;
                check_sound(&p, &res.weapon_sound(1), 1 + usize::from(continued));
                assert_eq!(res.motions.attack.hit_wav, res.weapon_sound(3));
                check_sound(&p, &res.weapon_sound(3), 0);
                check_sound(&p, "THRUST_BEAMS", 0);
                break;
            }
            if now >= 50 {
                assert_eq!(state, Action::DashAttack);
                assert_eq!(p.usage.mp.value, before);
                let open = p.runtime.command_context(None).animation_frame >= start;
                let skill = &p.runtime.skills.skills[&11];
                let record = &p.runtime.checker.commands[skill.command_bindings.commands[0]];
                assert_eq!(record.enabled, open && !locked);
                if open && follow.is_none() {
                    follow = Some(now + if remap { 20 } else { 10 });
                }
            }
        }
        assert!(checked);
    }
    Ok(())
}

/// 用精通表中的上下限检查临界帧。比较模式把结果交给 Python 的同版 x86 指令。
#[test]
fn swordman_charge_timing() -> Result<()> {
    let a = crate::test_archive()?;
    for (kind, mastery, col) in [(Blunt, 15, 5), (GreatSword, 14, 8)] {
        let mut p = player(&a, kind, 7)?;
        let base = p.runtime.skills.skills[&68].static_data(3, None);
        let skill = &p.runtime.skills.skills[&mastery];
        let low = skill.level_data(col, skill.level, None);
        let high = skill.level_data(col + 1, skill.level, None);
        for speed in [800, 1000, 1327] {
            let charge = ChargeTime::by_attack_speed(base, speed)?;
            let limit = base * 1000 / speed;
            for elapsed in [0, 48, limit - 1, limit, limit + 16] {
                let res = &mut p.runtime.resources;
                res.state_started_ms = 1000;
                res.now_ms = 1000 + elapsed;
                let (damage, full) = charge.resolve(elapsed, low, high)?;
                assert_eq!(charge.release_at_limit(res, true), full.then_some(elapsed));
                assert_eq!(charge.release_at_limit(res, false), Some(elapsed));
                assert_eq!(full, elapsed >= limit);
                if std::env::var_os("DNF_SWORDMAN_COMPARE").is_some() {
                    println!("charge {:?}", [base, speed, elapsed, low, high, damage, full as i32]);
                }
            }
        }
    }
    Ok(())
}

/// 真实按键推进破军四段，跨越命中停顿时不能回拨新建立的附层或重复创建冲击波。
#[test]
fn swordman_charge_crash_input() -> Result<()> {
    let a = crate::test_archive()?;
    for (kind, pause, early, command) in [
        (Blunt, false, false, false),
        (Blunt, true, false, false),
        (Blunt, true, true, false),
        (GreatSword, true, false, false),
        (GreatSword, true, true, false),
        (Blunt, true, false, true),
        (GreatSword, true, true, true),
    ] {
        let mut p = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        let entries = &mut p.runtime.skill_input.entries;
        let index = entries.iter().position(|e| *e == Some(68)).unwrap();
        entries.swap(0, index);
        let mut dev = crate::input::BindingInputContext::default();
        let bindings = &p.skill_environment.bindings;
        let slot = bindings.shortcuts[0];
        let skill = bindings.keys[&(LogicalKey::Skill as i32)].key;
        let (key, other) = if command { (skill, slot) } else { (slot, skill) };
        // 68 的指令为左、右、右、技能。方向输入结束后仅按住最终键。
        if command {
            let left = bindings.keys[&(LogicalKey::Left as i32)].key;
            let right = bindings.keys[&(LogicalKey::Right as i32)].key;
            for now in (9904..10_000).step_by(16) {
                dev.primary.set_key(left, now == 9904);
                dev.primary.set_key(right, matches!(now, 9936 | 9968));
                let keys = p.skill_environment.bindings.sample(&mut dev, &mut p.runtime, true);
                p.update(now, &keys, None)?;
                p.apply_local_notifications()?;
            }
        }
        let mut phases = vec![];
        let mut wave = false;
        let mut release = None;
        let mut paused_once = false;
        let mut charged_at = None;
        for now in (10_000..15_000).step_by(16) {
            // 提前松开原快捷键时改按技能键，不得延长本次蓄力。
            dev.primary.set_key(other, release.is_some_and(|time| now >= time));
            dev.primary
                .set_key(key, release.is_none_or(|time| now < time));
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(now, &keys, None)
                .with_context(|| format!("{kind:?} pause={pause} update {now} {phases:?}"))?;
            if let Some(q) = p.runtime.pending_request()
                && q.state == Action::for_job(State::ChargeCrash)
            {
                phases.push(q.arguments[0]);
                if q.arguments[0] == 3 {
                    assert_eq!(q.arguments[1], now - charged_at.unwrap());
                    if early {
                        assert_eq!(q.arguments[1], 48);
                    }
                }
            }
            p.apply_local_notifications()
                .with_context(|| format!("receive {now} {phases:?}"))?;
            p.advance_particles(&a)?;
            if phases == [0, 1, 2] && charged_at.is_none() {
                charged_at = Some(now);
                let fx = p.effects.animations.iter()
                    .find(|fx| fx.attached && fx.path.ends_with("chargecrash/charge.ani")).unwrap();
                let frames = &fx.animation.clip.frames;
                let base = p.runtime.skills.skills[&68].static_data(3, None);
                assert!(frames.iter().all(|frame| frame.delay_ms == base / frames.len() as i32));
            }
            if pause && phases == [0, 1, 2, 3] && !paused_once {
                p.runtime.pause_for_hit(25)?;
                paused_once = true;
            } else if early && phases == [0, 1, 2] && release.is_none() {
                release = Some(now + 48);
            }
            wave |= p
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 20030);
            if p.runtime.action.state == Action::Standing {
                break;
            }
        }
        assert_eq!(phases, [0, 1, 2, 3]);
        assert_eq!(pause, paused_once);
        assert_eq!(wave, !early);
        assert_eq!(p.runtime.action.state, Action::Standing);
    }
    Ok(())
}

/// 79CAFD 仅太刀首击就启用刀光，其余武器从连斩开始挂接。换动作时收掉上一段。
#[test]
fn mastery_actions_jump_light() -> Result<()> {
    use crate::character::movement::MovementDirection;
    let a = crate::test_archive()?;
    for kind in [ShortSword, Katana, Blunt, GreatSword, LightSword] {
        for local in [true, false] {
            let mut p = player(&a, kind, if kind == Katana { 7 } else { 2 })?;
            p.runtime.controlling = local;
            p.runtime.resources.facing = if local { MovementDirection::Right } else { MovementDirection::Left };
            p.runtime.physics.axes[2].position = 180.;
            let lights = |p: &PlayerCharacter| {
                p.effects.animations.iter()
                    .filter(|e| e.attached && e.path.contains("jumpchainattack") && e.path.contains("_effect"))
                    .map(|e| e.layer)
                    .collect::<BTreeSet<_>>()
            };
            for args in [&[][..], &[17, 0], &[17, 1]] {
                enter(&mut p, Action::JumpAttack, args)?;
                assert!(lights(&p).is_empty());
                p.runtime.resources.motions.seek_frame(2, 0)?;
                p.update(0, &BTreeSet::new(), None)?;
                let expected = match (kind, args.is_empty()) {
                    (Katana, false) => BTreeSet::from([2, 3]),
                    (Katana, true) | (_, false) => BTreeSet::from([2]),
                    _ => BTreeSet::new(),
                };
                assert_eq!(lights(&p), expected, "{kind:?} {local} {args:?}");
            }
            enter(&mut p, Action::Standing, &[])?;
            assert!(lights(&p).is_empty());
        }
    }
    Ok(())
}

/// 7937B9 仅第二段回站立发送关闭受击框的事件，离开时换上的装备也要读到。
#[test]
fn swordman_hop_chronicle_contacts() -> Result<()> {
    let a = crate::test_archive()?;
    let rules = crate::character::equipment::EquipmentRules::load(&a)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let hop = Action::for_job(State::HopSmash);
    for (count, duration) in [(2, 500), (3, 530)] {
        let gear = rules.test_gear(&a, &catalog, 0, &[420482, 410482, 400482][..count])?;
        for remote in [false, true] {
            let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 3, 0, 60, 3)?;
            p.install_skills(&a, &[[65, 1]])?;
            p.runtime.controlling = !remote;
            enter(&mut p, hop, &[0])?;
            enter(&mut p, Action::Standing, &[])?;
            assert!(p.runtime.damage_box_active());
            enter(&mut p, hop, &[0])?;
            enter(&mut p, hop, &[1, 100])?;
            enter(&mut p, hop, &[0])?;
            assert!(p.runtime.damage_box_active());
            enter(&mut p, hop, &[1, 0])?;
            gear.install_modifiers(&mut p.skill_environment.modifier);
            enter(&mut p, Action::Standing, &[])?;
            assert!(!p.runtime.damage_box_active());
            p.runtime.resources.now_ms += duration - 1;
            p.runtime.advance_defense_events(false)?;
            assert!(!p.runtime.damage_box_active());
            p.runtime.resources.now_ms += 1;
            p.runtime.advance_defense_events(false)?;
            assert!(p.runtime.damage_box_active());
        }
    }
    Ok(())
}

/// 784F9B 魔法攻击走 L3。以两种攻击和少一件、完整六件核对苍鹰之眸。
#[test]
fn swordman_guard_chronicle_contacts() -> Result<()> {
    use crate::combat::character_hit::{DefenseHit, HitCharacter};
    let a = crate::test_archive()?;
    let rules = crate::character::equipment::EquipmentRules::load(&a)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let ids = [420481, 410481, 400481, 300089, 360089, 180089];
    for (n, physical, magical) in [(5, 60, 85), (6, 55, 80)] {
        let gear = rules.test_gear(&a, &catalog, 0, &ids[..n])?;
        for (attack_type, expected) in [(0, physical), (1, magical)] {
            let mut p = player(&a, Katana, 7)?;
            gear.install_modifiers(&mut p.skill_environment.modifier);
            enter(&mut p, Action::for_job(State::Guard), &[0, 0, 0, 1])?;
            p.before_defense(DefenseHit {
                attack: &crate::attack::AttackInfo {
                    damage: 100.,
                    attack_type,
                    ..Default::default()
                },
                direction: Direction::Right,
                contact: crate::collision::CollisionBox::from_bounds([0, 0, 25, 20, 10, 30]),
                stuck: false,
                seed: None,
                attacker_flags: 0x211,
            })?;
            assert_eq!(p.defense_response(1)?.damage_percent, expected);
        }
    }
    Ok(())
}

/// 控制席的发布表决定是否发送销毁。用同一双标识重投，确认观察席不会回送。
fn deliver_removals(p: &mut PlayerCharacter, peer: &mut PlayerCharacter) -> Result<Vec<[u16; 2]>> {
    use dnf_protocol::peer::{DESTROY_OBJECT, DestroyObjectPacket};
    let mut messages = Vec::new();
    p.objects.publish_removals(&mut messages)?;
    let mut removed = Vec::new();
    for msg in messages.iter().filter(|m| m.opcode == DESTROY_OBJECT) {
        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
        peer.objects.receive_destroy(id)?;
        peer.objects.receive_destroy(id)?;
        removed.push(id);
    }
    let mut replies = Vec::new();
    peer.objects.publish_removals(&mut replies)?;
    assert!(replies.iter().all(|m| m.opcode != DESTROY_OBJECT));
    Ok(removed)
}

#[path = "../common/upper_slash/action_test.rs"]
mod upper_slash_test;
