//! 以两端真实 PlayerCharacter、角色时钟、被动对象工厂和 PTL 场景验证原始出手链。
use super::*;
#[path = "tests/nen_test.rs"]
mod nen;
use crate::{
    character::{StateRequest, movement::MovementDirection, state::CharacterState},
    collision::CollisionBox,
    passive_object::ContactTarget,
};
use dnf_protocol::peer::SetStatePacket;
use dnf_pvf::Archive;

/// 构造本地或观察席位，分配真实被动对象身份，保留物件控制方向。
fn actor(pvf: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 1, [300., 220., 0.], 0, 0, 60, 0)?;
    p.runtime.network_identity = Some([0x111, 7]);
    p.runtime.controlling = !remote;
    p.objects.remote = remote;
    p.install_skills(pvf, &[[12, 1], [13, 1]])?;
    p.runtime.resources.attributes.attack_speed = 1000;
    p.runtime.resources.attributes.cast_speed = 1000;
    Ok(p)
}

/// 统一从状态边界提交施法与打断。
fn cast(p: &mut PlayerCharacter, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state: if args.is_empty() {
            CharacterState::Standing
        } else {
            CharacterState::Casting
        },
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 原版三十级创建参数及抛沙安全数值，比较 Rust 同一等级修正链的实际输出。
#[test]
fn fighter_projectiles_original_parameters() -> Result<()> {
    let a = crate::test_archive()?;
    let evidence: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../../docs/pvf-script/evidence/fighter-projectiles.json"
    ))?;
    let mut p = actor(&a, false)?;
    let mut count = 0;
    for row in evidence["rows"].as_array().unwrap() {
        let id = row["skill"].as_u64().unwrap();
        let rank = row["rank"].as_u64().unwrap() as u8;
        p.install_skills(&a, &[[id as u8, rank]])?;
        let projectiles = &p.profession.fighter().unwrap().projectiles;
        let modifier = &mut p.skill_environment.modifier;
        if id == 12 {
            let (_, packet) = projectiles.energy_packet(&p.runtime, modifier, [93, 0, 63], true)?;
            assert_eq!(packet.index, row["obj"]);
            assert_eq!(packet.parameter, row["parameter"]);
            assert_eq!(packet.motion.life, row["life"]);
            assert_eq!(serde_json::json!(packet.motion.first[0]), row["speed"]);
            assert_eq!(serde_json::json!(packet.data), row["bytes"]);
        } else {
            let mut w = crate::passive_object::ObjectWorld::default();
            assert!(projectiles.spawn_sand(
                &p.runtime,
                &mut w,
                modifier,
                StationaryObjectPacket {
                    owner: p.runtime.network_identity,
                    identity: [u16::MAX, 0],
                    index: THROW_SAND,
                    position: [365, 220, 50],
                    direction: true.into(),
                    parameter: i32::from(rank),
                    data: []
                },
                false
            )?);
            let atk = w.instances[0].attack.as_ref().unwrap();
            let s = &atk.active_status[0];
            let expected = &row["attack"];
            assert_eq!(atk.damage_bonus, expected["bonus"]);
            assert_eq!(atk.damage, expected["fixed"].as_f64().unwrap() as f32);
            assert_eq!(
                s.probability,
                expected["probability"].as_f64().unwrap() as f32
            );
            assert_eq!(s.level, expected["level"]);
            assert_eq!(s.duration, expected["duration"]);
            assert_eq!(serde_json::json!(s.parameters), expected["parameters"]);
        }
        count += 1;
    }
    assert_eq!(count, 60);
    Ok(())
}

/// 检查左右出手、重复帧、控制端状态三、远端拒收篡改及 17h，沙粒允许晚于主体结束。
#[test]
fn fighter_projectiles_party_and_retirement() -> Result<()> {
    let a = crate::test_archive()?;
    for right in [false, true] {
        for skill in [12, 13] {
            let mut p = actor(&a, false)?;
            let mut q = actor(&a, true)?;
            let prepare = if skill == 12 {
                [0, 0, 12, 250, 500, 1, 4, 0]
            } else {
                [0, 0, 13, 150, 500, 0, 2, 2]
            };
            for actor in [&mut p, &mut q] {
                actor.runtime.resources.facing = if right {
                    MovementDirection::Right
                } else {
                    MovementDirection::Left
                };
                cast(actor, &prepare)?;
                cast(actor, &[1])?;
                actor.update(0, &Default::default(), None)?;
                assert!(actor.objects.instances.is_empty());
                actor.update(200, &Default::default(), None)?;
                actor.update(201, &Default::default(), None)?;
            }
            assert!(q.objects.instances.is_empty());
            assert_eq!(p.objects.instances.len(), 1, "skill {skill}");
            let mut sent = vec![];
            p.objects.publish_creations(0, &mut sent)?;
            assert_eq!(sent.len(), 1);
            let id;
            if skill == 12 {
                let packet =
                    PassiveObjectPacket::<ParticleMovement>::decode_particle(&sent[0].body)?;
                id = packet.identity;
                assert_eq!(
                    packet.motion.position,
                    [if right { 393 } else { 207 }, 220, 63]
                );
                let mut bad = packet.clone();
                bad.data.pop();
                assert!(!q.receive_fighter_moving(bad, 0)?);
                assert!(!q.receive_fighter_moving(packet.clone(), 1)?);
                assert!(q.receive_fighter_moving(packet.clone(), 0)?);
                assert!(!q.receive_fighter_moving(packet, 0)?);
                let o = &mut p.objects.instances[0];
                assert_eq!(o.received_state, Some(2));
                assert!(!o.attack_boxes().is_empty());
                o.complete_hit(true, false)?;
                assert_eq!(o.received_state, Some(2));
                o.history.objects.insert(123);
                o.contact_effect(
                    CollisionBox::from_bounds([360, 215, 50, 10, 10, 20]),
                    ContactTarget {
                        position: [365, 220, 0],
                        height: 100,
                        identity: None,
                    },
                    201,
                )?;
                assert!(o.history.objects.is_empty());
                assert!(o.particle.is_none());
                let commands = p.objects.take_messages();
                let state = SetStatePacket::decode_body(&commands[0].body)?;
                assert_eq!(state.arguments, [365, 220, 60]);
                // 左向故意延迟状态 3 到观察席已耗完 PTL 的时刻，检查物件身份和动画均可继续。
                if !right {
                    q.objects.advance(802, q.runtime.position(), true)?;
                    assert_eq!(q.objects.instances.len(), 1);
                }
                use dnf_protocol::peer::ObjectMessage;
                let now = if right { 201 } else { 802 };
                // 空参数不能把飞行中的 21002 改回站立，也不能抢先消耗唯一的有效爆炸。
                for phase in [0, 2, 3, 4] {
                    let mut invalid = state.clone();
                    invalid.state = phase;
                    invalid.arguments.clear();
                    assert!(!q.objects.receive_instance(0, ObjectMessage::State(invalid), now, None)?);
                    assert_eq!(q.objects.instances[0].received_state, Some(2));
                }
                let burst = || ObjectMessage::State(state.clone());
                assert!(!q.objects.receive_instance(1, burst(), now, None)?);
                assert!(q.objects.receive_instance(0, burst(), now, None)?);
                assert!(!q.objects.receive_instance(0, burst(), now, None)?);
                for actor in [&mut p, &mut q] {
                    let o = &actor.objects.instances[0];
                    assert_eq!(o.received_state, Some(3));
                    assert_eq!(o.position(), [365, 220, 60]);
                    let a = o.attack.as_ref().unwrap();
                    assert_eq!((a.damage_bonus, a.damage), (50, 20.));
                    assert_eq!(a.active_status[0].status, 6);
                    assert_eq!(a.active_status[0].parameters, [23]);
                }
            } else {
                let packet = StationaryObjectPacket::<0>::decode_body(&sent[0].body)?;
                id = packet.identity;
                assert_eq!(packet.position, [if right { 365 } else { 235 }, 220, 50]);
                assert!(!q.receive_fighter_stationary(packet.clone(), 1)?);
                assert!(q.receive_fighter_stationary(packet.clone(), 0)?);
                assert!(!q.receive_fighter_stationary(packet, 0)?);
                for actor in [&mut p, &mut q] {
                    actor.objects.advance(201, actor.runtime.position(), true)?;
                    actor.advance_particles(&a)?;
                    assert!(!actor.particles.particles.is_empty());
                    // 656C60 用当前 OBJ 三轴值覆盖 PTL 的 [creation pos]，只有生成区的偏移仍保留。
                    let center = [if right { 365. } else { 235. }, 220., 50.];
                    for grain in &actor.particles.particles {
                        for (axis, limit) in [30., 20., 10.].into_iter().enumerate() {
                            assert!(
                                (grain.motion.spawn.position[axis] - center[axis]).abs() <= limit
                            );
                        }
                    }
                    let count = actor.particles.particles.len();
                    actor.advance_particles(&a)?;
                    assert_eq!(actor.particles.particles.len(), count);
                }
            }
            let end = if skill == 12 && !right { 1202 } else { 601 };
            for actor in [&mut p, &mut q] {
                actor.objects.advance(end, actor.runtime.position(), true)?;
                actor.runtime.resources.now_ms = end;
                actor.advance_particles(&a)?;
                if skill == 13 {
                    assert!(!actor.particles.particles.is_empty());
                }
            }
            assert!(p.objects.instances.is_empty());
            assert_eq!(q.objects.instances.len(), 1);
            sent.clear();
            p.objects.publish_removals(&mut sent)?;
            assert_eq!(sent.len(), 1);
            q.objects.receive_destroy(id)?;
            for actor in [&mut p, &mut q] {
                actor
                    .objects
                    .advance(2200, actor.runtime.position(), true)?;
                actor.runtime.resources.now_ms = 2200;
                actor.advance_particles(&a)?;
                assert!(actor.objects.instances.is_empty());
                assert!(actor.particles.particles.is_empty());
            }
        }
    }
    Ok(())
}

/// 念气波在准备中断或换房时不能补发，未命中按原 PTL 寿命回收。
#[test]
fn fighter_projectiles_interruption_and_timeout() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = actor(&a, false)?;
    for room in [false, true] {
        cast(&mut p, &[0, 0, 12, 250, 500, 1, 4, 0])?;
        if room {
            cast(&mut p, &[1])?;
            p.leave_room_objects(0)?;
        } else {
            cast(&mut p, &[])?;
        }
        assert!(p.runtime.casting.is_none());
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.contains("/energyball/"))
        );
    }
    cast(&mut p, &[0, 0, 12, 250, 500, 1, 4, 0])?;
    cast(&mut p, &[1])?;
    p.update(139, &Default::default(), None)?;
    assert!(p.objects.instances.is_empty());
    p.update(140, &Default::default(), None)?;
    assert_eq!(p.objects.instances.len(), 1);
    p.objects.advance(739, p.runtime.position(), true)?;
    assert_eq!(p.objects.instances.len(), 1);
    p.objects.advance(741, p.runtime.position(), true)?;
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 6E9D03、6EA0B3 接受状态 55，但仍须通过 DCEC58 对应的强制技能位。
#[test]
fn fighter_projectiles_dash_cancel() -> Result<()> {
    use crate::jobs::fighter::FighterState;
    let a = crate::test_archive()?;
    for (skill, passive) in [(12, 21), (13, 25)] {
        for learned in [false, true] {
            let mut p = actor(&a, false)?;
            p.runtime.physics.locally_controlled = true;
            p.install_skills(&a, &[[84, 1], [skill, 1], [passive, u8::from(learned)]])?;
            p.update(0, &Default::default(), None)?;
            let dash = CharacterState::for_job(FighterState::DashAfterDash);
            for (state, arguments) in [(CharacterState::DashAttack, vec![]), (dash, vec![0])] {
                p.receive_state(&StateRequest {
                    state,
                    arguments,
                    priority: 1,
                    sent: false,
                })?;
            }
            let id = i32::from(skill);
            assert_eq!(p.runtime.skills.skills[&id].enabled_for_state, learned);
            let mp = p.usage.mp.value;
            let entries = &mut p.runtime.skill_input.entries;
            let slot = entries.iter().position(|&v| v == Some(id)).unwrap();
            entries.swap(0, slot);
            let mut input = crate::input::BindingInputContext::default();
            input
                .primary
                .set_key(p.skill_environment.bindings.shortcuts[0], true);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut input, &mut p.runtime, true);
            p.update(10, &held, None)?;
            p.apply_local_notifications()?;
            assert_eq!(
                p.runtime.action.state,
                if learned {
                    CharacterState::Casting
                } else {
                    dash
                }
            );
            assert_eq!(p.runtime.casting.map(|c| c.skill), learned.then_some(id));
            assert_eq!(p.usage.mp.value < mp, learned);
        }
    }
    Ok(())
}

/// 通过玩家与随行 APC 共用的过图入口，分别在抛沙待发、沙粒存活、仅余烟尘时切房。
#[test]
fn fighter_projectiles_room_reset() -> Result<()> {
    let a = crate::test_archive()?;
    for (emit, now) in [(false, 201), (true, 201), (true, 601)] {
        let mut p = actor(&a, false)?;
        p.place_in_scene(1, 0, [300, 220])?;
        cast(&mut p, &[0, 0, 13, 150, 500, 0, 2, 2])?;
        cast(&mut p, &[1])?;
        p.update(0, &Default::default(), None)?;
        p.update(200, &Default::default(), None)?;
        p.update(201, &Default::default(), None)?;
        assert_eq!(p.objects.instances.len(), 1);
        if emit {
            p.advance_particles(&a)?;
            if now > 201 {
                p.objects.advance(now, p.runtime.position(), true)?;
                p.runtime.resources.now_ms = now;
                p.advance_particles(&a)?;
                assert!(p.objects.instances.is_empty());
            }
            assert!(!p.particles.particles.is_empty());
        }
        p.particles.set_effect_rate(2);
        p.leave_room_objects(now)?;
        p.place_in_scene(2, now, [420, 260])?;
        assert!(p.runtime.casting.is_none());
        assert!(p.objects.instances.is_empty());
        assert_eq!(p.particles.quality, 2);
        assert!(p.particles.particles.is_empty());
        p.advance_particles(&a)?;
        assert!(p.particles.particles.is_empty());
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 空栏取职业默认件。逐件装入真实 EQU 与 LAY，验证施放、消耗、声音和对象攻击快照。
#[test]
fn fighter_projectiles_equipment() -> Result<()> {
    use crate::{
        character::{
            action_entry::ActionMotion, equipment::EquipmentRules, runtime_resources::ActionOutput,
        },
        combat::{
            character_hit::InitialEnvironment,
            damage::{
                AttackerDamageProperties, DamageCalculationInput, DamageEvent, DamageRules,
                DefenderDamageProperties,
            },
        },
    };
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::equipment::Catalog;
    let a = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let damage_rules = DamageRules::load(&a)?;
    // 30200 需要技能 34。这里直接装入已有装备资料，仅核对动作消费者，不改变穿戴资格。
    for (id, kind, rates) in [
        (0, 0, [0.95f32, 0.9, 1.15, 1.05]),
        (29001, 0, [0.95, 0.9, 1.15, 1.05]),
        (29300, 1, [1.2, 1.1, 0.9, 1.]),
        (29600, 2, [1.; 4]),
        (30200, 3, [1.05, 0.9, 0.95, 1.]),
        (29900, 5, [0.95, 1., 1., 1.]),
    ] {
        let worn = (id != 0).then_some(EquippedItem {
            id,
            slot: 9,
            durability: 1,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
        let equipment = rules.collect(&a, &catalog, 1, worn.as_slice())?;
        assert_eq!(equipment.weapon_id, if id == 0 { 29000 } else { id });
        assert_eq!(equipment.weapon_index()?, kind);
        for skill in [12, 13] {
            let mut p = PlayerCharacter::load_job(&a, 1, [300., 220., 0.], kind, 0, 60, 0)?;
            p.install_skills(&a, &[[skill, 1]])?;
            let identity = [0x111, 7];
            p.runtime.network_identity = Some(identity);
            p.runtime.controlling = true;
            p.objects.install_scene(identity, false, [].into());
            equipment.install_modifiers(&mut p.skill_environment.modifier);
            equipment.install_attacks(&mut p.runtime.resources);
            equipment.install_motion_layers(&a, &catalog, &mut p.runtime.resources)?;
            equipment.apply(&mut p.runtime.attributes)?;
            p.refresh_attributes()?;
            let values = &p.runtime.skills.skills[&i32::from(skill)];
            let energy = skill == 12;
            let (mp, cool, column, motion) = if energy {
                (8., 1000., 2, 1)
            } else {
                (12., 3000., 0, 0)
            };
            let mut owner = p.skill_environment.owner();
            assert_eq!(
                values.mp_cost(1, Some(&mut owner))?,
                (mp * f64::from(rates[column])) as i32
            );
            assert_eq!(
                values.cool_time(1, Some(&mut owner))?,
                (cool * f64::from(rates[column + 1])) as i32
            );
            let speed = p.runtime.resources.attributes;
            let args = if energy {
                [0, 0, 12, 250, 500, 1, 4, 0]
            } else {
                [0, 0, 13, 150, 500, 0, 2, 2]
            };
            cast(&mut p, &args)?;
            assert_eq!(
                p.runtime.movement.animation_rate,
                if energy {
                    speed.cast_speed
                } else {
                    speed.attack_speed
                }
            );
            let motions = &p.runtime.resources.motions;
            assert_eq!(
                motions.getCurrentAnimation().map(|v| v.0),
                motions.body_motion(ActionMotion::ThrowPrepare, motion)
            );
            cast(&mut p, &[1])?;
            assert_eq!(
                p.runtime.movement.animation_rate,
                if energy { 1000 } else { speed.attack_speed }
            );
            let motions = &p.runtime.resources.motions;
            assert_eq!(
                motions.getCurrentAnimation().map(|v| v.0),
                motions.body_motion(ActionMotion::ThrowRelease, motion)
            );
            let sounds = p
                .runtime
                .resources
                .outputs
                .iter()
                .filter_map(|o| match o {
                    ActionOutput::SoundResource(tag) => Some(tag.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if energy {
                assert!(sounds.contains(&"FT_NENTAN"));
            } else {
                assert!(sounds.ends_with(&["FT_HELLTER", "HELLTER"]));
            }
            p.update(0, &Default::default(), None)?;
            p.update(200, &Default::default(), None)?;
            assert_eq!(p.objects.instances.len(), 1, "weapon={id} skill={skill}");
            let o = &mut p.objects.instances[0];
            assert!(o.inherited_attack.is_some());
            if energy {
                assert!(!o.attack.as_ref().unwrap().weapon_damage_apply);
                o.contact_effect(
                    CollisionBox::from_bounds([360, 215, 50, 10, 10, 20]),
                    ContactTarget {
                        position: [365, 220, 0],
                        height: 100,
                        identity: None,
                    },
                    200,
                )?;
            }
            let attack = o.attack.as_ref().unwrap();
            assert!(attack.weapon_damage_apply);
            assert_eq!(attack.attack_type, i32::from(energy));
            assert_eq!(attack.hit_wav, if energy { "NEN_HIT" } else { "FG_HIT_01" });
            if energy {
                assert!(
                    attack
                        .elemental_properties
                        .contains(&dnf_pvf::attack::elemental_property("[light element]"))
                );
            } else {
                assert!(attack.elemental_properties.is_empty());
            }
            let original = AttackerDamageProperties::from_attack_source(&p.runtime, None)?;
            let saved = AttackerDamageProperties::from_attack_source(&p.runtime, Some(o))?;
            assert_eq!(saved.weapon_attack, original.weapon_attack);
            // 完整 9373F0 结算只应读取相应一列。固定同一随机序列，排除浮动及暴击差异。
            let mut calculation = DamageCalculationInput {
                attack: attack.clone(),
                attacker: saved.clone(),
                defender: DefenderDamageProperties::initial_character(
                    &p.runtime.attributes,
                    p.runtime.queue.object_flags,
                    p.runtime.level,
                )?,
                event: DamageEvent::initial_character(0, 100, false, false),
                rules: damage_rules.clone(),
            };
            let result = calculation.calculate(&mut InitialEnvironment)?;
            let used = attack.attack_type as usize;
            calculation.attacker.weapon_attack[1 - used] = 0.;
            assert_eq!(calculation.calculate(&mut InitialEnvironment)?, result);
            calculation.attacker.weapon_attack[used] = 0.;
            assert!(
                calculation.calculate(&mut InitialEnvironment)?.damage < result.damage,
                "weapon={id} skill={skill} result={result:?} attack={:?}",
                saved.weapon_attack
            );
            // 主体卸下装备后，已离手物件仍应使用 4AA360 建立的快照。
            p.recalculate_attributes(&a, 60, 0)?;
            let after = AttackerDamageProperties::from_attack_source(
                &p.runtime,
                Some(&p.objects.instances[0]),
            )?;
            assert_eq!(after.weapon_attack, saved.weapon_attack);
        }
    }
    Ok(())
}

/// 念气波准备中的非法蓄力值和另一技能的错误速度都不能撤销命中停顿、附层或准备时钟。
#[test]
fn casting_fighter_rejected_charge_keeps_pause() -> Result<()> {
    let a = crate::test_archive()?;
    for remote in [false, true] {
        let mut p = actor(&a, remote)?;
        cast(&mut p, &[0, 0, 12, 250, 500, 1, 4, 0])?;
        p.runtime.resources.now_ms += 20;
        p.runtime.pause_for_hit(100)?;
        let before = p.effects.snapshot_layers();
        let timer = p.runtime.resources.GetStateTimer();
        let pause = p.runtime.hit_pause.unwrap().until_ms;
        for bad in [&[1, -1][..], &[0, 0, 13, 250, 500, 0, 4, 4], &[2]] {
            assert!(cast(&mut p, bad).is_err());
            assert_eq!(p.runtime.casting.unwrap().skill, 12);
            assert_eq!(p.effects.snapshot_layers(), before);
            assert_eq!(p.runtime.resources.GetStateTimer(), timer);
            assert_eq!(p.runtime.hit_pause.unwrap().until_ms, pause);
            assert!(p.objects.instances.is_empty());
        }
        cast(&mut p, &[1])?;
        assert_eq!(p.runtime.casting.unwrap().phase, crate::character::state::CastingPhase::Casting);
    }
    Ok(())
}
