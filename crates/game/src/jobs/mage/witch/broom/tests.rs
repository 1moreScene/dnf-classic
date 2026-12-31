//! 玩家输入、双席状态和原归档资料验证。只在本地试验控制席消费随机数。
use super::*;
use crate::{
    character::{StateRequest, equipment_effects::summon::Summons},
    combat::{character_hit::HitCharacter, hit_receive::HitCallback},
    input::BindingInputContext,
};
use dnf_protocol::peer::{SummonActorPacket, SummonCircleData};

/// 本版原归档，避免从导出的临时副本获取脚本。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}

/// 选用真实职业、武器、学习入口和物件所有权。
fn player(a: &Archive, weapon: usize, local: bool, skills: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [300., 230., 0.], weapon, 0, 60, 4)?;
    p.install_skills(a, skills)?;
    p.runtime.network_identity = Some([0x111, 7]);
    p.runtime.controlling = local;
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.objects.install_scene([0x111, 7], !local, [].into());
    Ok(p)
}

/// 通过角色的 05 入口切换动作。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 真实快捷键必须先扣一次 MP 后提交 05。
fn press(p: &mut PlayerCharacter, id: i32, now: i32) -> Result<StateRequest> {
    let i = p
        .runtime
        .skill_input
        .entries
        .iter()
        .position(|v| *v == Some(id))
        .context("shortcut")?;
    p.runtime.skill_input.entries.swap(0, i);
    let mut input = BindingInputContext::default();
    let key = p.skill_environment.bindings.shortcuts[0];
    input.primary.set_key(key, true);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut input, &mut p.runtime, true);
    let before = p.usage.mp.value;
    p.update(now, &held, None)?;
    let req = p
        .runtime
        .pending_request()
        .cloned()
        .with_context(|| format!("missing request {id}"))?;
    p.apply_local_notifications()?;
    assert!(p.usage.mp.value < before, "skill {id}");
    assert!(p.runtime.skills.skills[&id].isInCoolTime(now));
    Ok(req)
}

/// 五类武器和两种粉末，仅实际装备扫把时改变主体并叠加异常。
#[test]
fn witch_broom_powder() -> Result<()> {
    let a = archive()?;
    for weapon in 0..5 {
        let mut p = player(&a, weapon, true, &[[89, 5], [90, 5], [91, 1], [85, 1]])?;
        for skill in [89, 90] {
            enter(&mut p, CharacterState::Buff, &[skill])?;
            enter(&mut p, CharacterState::Standing, &[])?;
            enter(&mut p, CharacterState::NormalAttack, &[0])?;
            let r = &p.runtime;
            let atk = &r.resources.motions.attack;
            let path = if skill == 89 {
                "chillingpowder"
            } else {
                "deathpowder"
            };
            let count = p
                .effects
                .animations
                .iter()
                .filter(|e| e.attached && e.path.contains(path))
                .count();
            assert_eq!(count, if weapon == 4 { 3 } else { 0 });
            if weapon == 4 {
                assert_eq!(atk.attack_type, 1);
                assert!(atk.active_status.iter().any(|s| s.status == skill - 88));
                assert_eq!(
                    r.resources.motions.getCurrentAnimation().unwrap().0,
                    r.resources
                        .motions
                        .body_motion(ActionMotion::Extra, 22)
                        .unwrap()
                );
            }
            enter(&mut p, CharacterState::Standing, &[])?;
        }
    }
    Ok(())
}

/// 91 的 05 首跳、浮空 1A 和二段动作，保留真实粒子与追击上限。
#[test]
fn witch_broom_flight() -> Result<()> {
    let a = archive()?;
    for right in [false, true] {
        let mut p = player(&a, 4, false, &[[91, 1], [85, 1]])?;
        p.runtime.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        p.runtime.physics.axes[2].position = 70.;
        enter(&mut p, CharacterState::Jump, &[1, 0, 0, 3])?;
        assert_eq!(p.runtime.action.jump_attack_limit, 6);
        assert!((p.runtime.physics.axes[2].velocity - 250.).abs() < 0.01);
        assert_eq!(p.runtime.movement.axes[0].parameters.straight_speed, 433);
        assert_eq!(p.runtime.movement.movement_rate, 800);
        assert_eq!(
            p.runtime.physics.axes[0].velocity as i32,
            if right { 346 } else { -346 }
        );
        let identity = [0x111, 7];
        assert!(p.receive_skill_effect(SkillEffectPacket {
            identity,
            skill: 91,
            data: [0]
        })?);
        assert!(p.receive_mage_effect(SkillEffectPacket {
            identity,
            skill: 91,
            data: [1, 1]
        })?);
        assert_eq!(p.runtime.physics.axes[2].velocity, -50.);
        assert!(p.receive_skill_effect(SkillEffectPacket {
            identity,
            skill: 91,
            data: [2]
        })?);
        assert_eq!(p.runtime.movement.axes[0].parameters.straight_speed, 500);
        assert_eq!(
            p.runtime.physics.axes[0].velocity as i32,
            if right { 400 } else { -400 }
        );
        enter(&mut p, CharacterState::JumpAttack, &[1])?;
        assert_eq!(p.runtime.action.attack_index, 1);
        assert!(p.objects.effects.iter().any(|e| e.path == air::DOUBLE));
        assert_eq!(p.runtime.action.jump_attack_count, 1);
        enter(&mut p, CharacterState::Standing, &[])?;
        assert!(!p.receive_skill_effect(SkillEffectPacket {
            identity,
            skill: 91,
            data: [2]
        })?);
    }
    Ok(())
}

/// 实际按键产生状态 35 和 36，观察席消费同一组参数，不重抽实验结果。
#[test]
fn witch_broom_dark_inputs() -> Result<()> {
    let a = archive()?;
    for weapon in 0..5 {
        for skill in [92, 95] {
            let levels = [[85, 1], [92, 3], [95, 1], [94, 1], [96, 1]];
            let mut p = player(&a, weapon, true, &levels)?;
            let mut q = player(&a, weapon, false, &levels)?;
            let req = press(&mut p, skill, 10)?;
            q.receive_state(&req)?;
            assert_eq!(req.state.native_code(), if skill == 92 { 35 } else { 36 });
            assert_eq!(req.arguments.len(), usize::from(skill == 95));
            let atk = &p.runtime.resources.motions.attack;
            assert_eq!(
                atk.damage_bonus,
                q.runtime.resources.motions.attack.damage_bonus
            );
            if skill == 95 {
                assert_eq!(atk.active_status[0].parameters, vec![5; 4]);
                assert_eq!(atk.active_status[0].probability, 15.);
            }
        }
    }
    Ok(())
}

/// 真实时钟穿过放出、收紧和直击帧。重复命中不能二次发送身份或创建直击。
#[test]
fn witch_broom_mantle() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, 4, true, &[[92, 1], [85, 1]])?;
    enter(&mut p, CharacterState::for_job(MageState::BlackMantle), &[])?;
    let target = [0x110, 51];
    let mut captured = false;
    let mut strikes = 0;
    for now in (1..2000).step_by(10) {
        p.update(now, &Default::default(), None)?;
        if p.mage.as_ref().unwrap().broom.collecting() && !captured {
            for _ in 0..2 {
                p.grab_contact_with_state(
                    target,
                    crate::collision::CollisionBox::from_bounds([457, 270, 0, 1, 1, 1]),
                    false,
                    0,
                    [457, 270, 0],
                    MovementDirection::Left,
                    None,
                )?;
            }
            assert!(p.body_hold(target).flatten().is_some());
            assert_eq!(p.take_broom_effects().len(), 1);
            captured = true;
        }
        if p.runtime.common_skills.delayed_hits.striking {
            strikes += 1;
            assert!(
                p.runtime
                    .ghost_slash_contact(target, [400, 230, 0], 60)
                    .is_some()
            );
            assert!(p.body_hold(target).is_none());
            assert_eq!(
                p.runtime.resources.motions.attack.active_status[0].probability,
                12.
            );
        }
        p.apply_local_notifications()?;
        if p.runtime.action.state == CharacterState::Standing {
            break;
        }
    }
    assert!(captured);
    assert_eq!(strikes, 1);
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(!p.runtime.has_delayed_hits());
    Ok(())
}

/// 原攻击前、后回调和 48024/16 双席消费，涵盖失败时改队与三类原 MOB 创建。
#[test]
fn witch_broom_transform() -> Result<()> {
    let a = archive()?;
    for grade in 0..3 {
        for z in [0, 36] {
            let mut p = player(&a, 4, true, &[[95, 1]])?;
            let mut q = player(&a, 4, false, &[[95, 1]])?;
            let state = CharacterState::for_job(MageState::TransformFlapper);
            for t in [&mut p, &mut q] {
                enter(t, state, &[grade])?;
            }
            let mut summons = Summons::default();
            let mut remote = Summons::default();
            for id in 1..100 {
                for actor in [&mut p, &mut q] {
                    let local = actor.runtime.controlling;
                    for (call, dead) in [
                        (HitCallback::AttackerBefore, false),
                        (HitCallback::AttackerAfter, true),
                    ] {
                        actor.body_life_event(
                            call,
                            [0x110, id],
                            [360, 230, z],
                            dead,
                            false,
                            local,
                        )?;
                    }
                }
                p.create_skill_circle(&a, &mut summons, 0, 0, 10)?;
                if !summons.0.is_empty() {
                    break;
                }
            }
            assert_eq!(summons.0.len(), 1);
            assert_eq!(summons.0[0].team, if grade == 0 { 100 } else { 0 });
            assert_eq!(summons.0[0].index, [906, 61411, 61154][grade as usize]);
            let ids = [[0x111, 7]];
            if z == 0 {
                let msg = summons.publish(&mut p.objects, &ids, 10)?.remove(0);
                let (packet, data) = SummonCircleData::decode(&msg.body)?;
                assert!(q.receive_skill_circle(&a, &mut remote, &packet, data, 0, 10)?);
                summons.advance(2100, &ids)?;
            }
            let msg = summons.publish(&mut p.objects, &ids, 2100)?.remove(0);
            let packet = SummonActorPacket::decode(msg.opcode, &msg.body)?;
            if z == 0 {
                assert!(remote.receive_creation(&a, ids[0], packet, 2100)?);
            } else {
                assert!(q.receive_transform_jump(&a, &mut remote, packet, 0, 0, 2100)?);
                assert!(!q.receive_transform_jump(&a, &mut remote, packet, 0, 0, 2100)?);
            }
            assert_eq!(remote.0[0].network, summons.0[0].network);
        }
    }
    Ok(())
}

/// 73F2B1 在普通跳跃和飞行时分别从 0 和 1 起转。1A 重置命中历史，15 只交付一次。
#[test]
fn witch_broom_spin() -> Result<()> {
    let a = archive()?;
    let levels = [[91, 1], [98, 1], [86, 1]];
    for flying in [false, true] {
        let mut p = player(&a, 4, true, &levels)?;
        let mut q = player(&a, 4, false, &levels)?;
        let state = CharacterState::for_job(MageState::BroomSpin);
        for actor in [&mut p, &mut q] {
            actor.runtime.physics.axes[2].position = 140.;
            actor.runtime.resources.facing = MovementDirection::Right;
            enter(
                actor,
                CharacterState::Jump,
                if flying { &[1, 0, 0, 3] } else { &[1, 0, 0] },
            )?;
        }
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 1,
                ..Default::default()
            });
        let req = press(&mut p, 98, 10)?;
        assert_eq!(req.arguments, [i32::from(flying)]);
        q.receive_state(&req)?;
        if !flying {
            for actor in [&mut p, &mut q] {
                enter(actor, state, &[1])?;
            }
        }
        assert_eq!(
            p.runtime.physics.axes[2].velocity as i32,
            if flying { -60 } else { -303 }
        );
        let atk = &p.runtime.resources.motions.attack;
        assert!(
            atk.active_status
                .iter()
                .any(|s| s.status == ActiveStatus::Lightning as i32)
        );
        let identity = [0x111, 7];
        assert!(!q.receive_mage_effect(SkillEffectPacket {
            identity,
            skill: 98,
            data: 74u16.to_le_bytes()
        })?);
        assert!(q.receive_mage_effect(SkillEffectPacket {
            identity,
            skill: 98,
            data: 75u16.to_le_bytes()
        })?);
        p.runtime.physics.axes[2].position = 15.;
        p.update(11, &Default::default(), None)?;
        let req = p
            .runtime
            .pending_request()
            .cloned()
            .context("spin landing")?;
        assert_eq!(req.arguments, [2]);
        p.apply_local_notifications()?;
        q.receive_state(&req)?;
        let mut messages = Vec::new();
        p.objects.publish_creations(0, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let body = &messages[0].body;
        let packet = StationaryObjectPacket::<0>::decode_body(body)?;
        assert_eq!(packet.index, 23040);
        assert_eq!(packet.position[2], 0);
        assert!(q.receive_mage_stationary_body(body, 0, 11)?);
        assert!(!q.receive_mage_stationary_body(body, 0, 11)?);
        for actor in [&mut p, &mut q] {
            assert_eq!(
                actor.objects.instances[0].attack.as_ref().unwrap().damage,
                packet.parameter as f32
            );
            actor.update(21, &Default::default(), None)?;
            assert_eq!(
                actor
                    .objects
                    .effects
                    .iter()
                    .filter(|e| e.path.contains("broomspincrash"))
                    .count(),
                3
            );
        }
    }
    Ok(())
}

/// 72CDA0 和 72D5EB 按取消技能分别开放普通攻击、跳跃攻击。原地起跳的 98 另查武器。
#[test]
fn witch_broom_cancel() -> Result<()> {
    let a = archive()?;
    for enabled in [false, true] {
        let n = u8::from(enabled);
        let skills = [[92, 5], [94, n], [95, 5], [96, n], [91, 1], [98, 1]];
        for (state, args, skill) in [
            (CharacterState::NormalAttack, &[0][..], 92),
            (CharacterState::NormalAttack, &[0][..], 95),
            (CharacterState::JumpAttack, &[0][..], 95),
        ] {
            let mut p = player(&a, 4, true, &skills)?;
            if state == CharacterState::JumpAttack {
                p.runtime.physics.axes[2].position = 100.;
                enter(&mut p, CharacterState::Jump, &[1, 0, 0])?;
            }
            enter(&mut p, state, args)?;
            assert_eq!(
                p.runtime.skills.skills[&skill].enabled_for_state, enabled,
                "{skill} {state:?}"
            );
            if enabled {
                let req = press(&mut p, skill, 15)?;
                assert_eq!(req.state.native_code(), if skill == 92 { 35 } else { 36 });
            }
        }
    }
    for weapon in 0..5 {
        let mut p = player(&a, weapon, true, &[[91, 1], [95, 1], [98, 1]])?;
        p.runtime.physics.axes[2].position = 100.;
        enter(&mut p, CharacterState::Jump, &[1, 0, 0])?;
        assert!(p.runtime.skills.skills[&95].enabled_for_state);
        assert_eq!(p.runtime.skills.skills[&98].enabled_for_state, weapon == 4);
    }
    Ok(())
}

/// 真实逻辑键在跑步中按跳，再以攻击键接二段。没有 91 和未装备扫把仍走标准跳跃。
#[test]
fn witch_broom_keys() -> Result<()> {
    use crate::character::input::LogicalKey::*;
    let a = archive()?;
    for (weapon, n) in [(4, 1), (4, 0), (0, 1)] {
        let mut p = player(&a, weapon, true, &[[91, n]])?;
        p.runtime.resources.facing = MovementDirection::Right;
        enter(&mut p, CharacterState::Running, &[])?;
        p.update(10, &[Right as i32, Jump as i32].into(), None)?;
        let req = p.runtime.pending_request().context("running jump")?;
        assert_eq!(req.state, CharacterState::Jump);
        if weapon == 4 && n == 1 {
            assert_eq!(req.arguments, [1, 0, 0, 3]);
            p.apply_local_notifications()?;
            p.update(50, &[Right as i32, Attack as i32].into(), None)?;
            let req = p.runtime.pending_request().context("flight attack")?;
            assert_eq!(req.state, CharacterState::JumpAttack);
            assert_eq!(req.arguments, [1]);
            p.apply_local_notifications()?;
            assert_eq!(p.runtime.action.attack_index, 1);
        } else {
            assert_eq!(req.arguments[0], 0);
        }
    }
    Ok(())
}

/// 原 PTL 的显示率为 0、50、100。低档不生成，而高档三种喷口均生成并自然消失。
#[test]
fn witch_broom_particle_quality() -> Result<()> {
    let a = archive()?;
    for grade in [0, 2] {
        let mut p = player(&a, 4, false, &[[91, 1]])?;
        p.particles.set_effect_rate(grade);
        p.runtime.physics.axes[2].position = 100.;
        enter(&mut p, CharacterState::Jump, &[1, 0, 0, 3])?;
        let identity = [0x111, 7];
        for t in (0..=2200).step_by(20) {
            p.update(t, &Default::default(), None)?;
            match t {
                220 => assert!(p.receive_skill_effect(SkillEffectPacket {
                    identity,
                    skill: 91,
                    data: [2]
                })?),
                580 => assert!(p.receive_skill_effect(SkillEffectPacket {
                    identity,
                    skill: 91,
                    data: [0]
                })?),
                1080 => enter(&mut p, CharacterState::JumpAttack, &[1])?,
                1480 => enter(&mut p, CharacterState::Standing, &[])?,
                _ => (),
            }
            p.advance_particles(&a)?;
            if grade == 0 || t == 2200 {
                assert!(p.particles.particles.is_empty());
            } else if matches!(t, 200 | 680 | 1120) {
                assert!(!p.particles.particles.is_empty(), "t={t}");
            }
        }
    }
    Ok(())
}

/// 73DE8E 的实际连按加速，失衡结束时只有本人施加的混乱可以启动两份恢复。
#[test]
fn witch_broom_spin_recovery() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = archive()?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for (own, duel) in [(false, false), (true, false), (true, true)] {
        let mut p = player(&a, 4, true, &[[91, 1], [98, 1]])?;
        if duel {
            p.install_pvp_skills(&a, &table, &[])?;
            p.enter_pvp(&a)?;
        }
        let state = CharacterState::for_job(MageState::BroomSpin);
        p.runtime.physics.axes[2].position = 150.;
        enter(&mut p, CharacterState::Jump, &[1, 0, 0, 3])?;
        enter(&mut p, state, &[1])?;
        let mut intervals = Vec::new();
        for t in (10..=1100).step_by(10) {
            let keys = if t % 80 == 10 {
                [LogicalKey::Attack as i32].into()
            } else {
                Default::default()
            };
            p.update(t, &keys, None)?;
            for msg in p.take_broom_effects() {
                let pkt = SkillEffectPacket::<2>::decode_body(&msg.body)?;
                assert_eq!(pkt.skill, 98);
                intervals.push(u16::from_le_bytes(pkt.data));
            }
        }
        assert!(intervals.contains(&75), "{intervals:?}");
        assert!(
            p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("broomspin/delay.ani"))
        );
        enter(&mut p, state, &[2])?;
        p.apply_local_notifications()?;
        p.runtime
            .remove_active_status(ActiveStatus::Confuse, false)?;
        let mut source = ActiveStatusSource::character(&p.runtime)?;
        if !own {
            source.identity = Some([0x111, 8]);
        }
        let params = ActiveStatus::Confuse.parameters(
            &p.runtime.resources.statuses.table,
            60,
            p.runtime.queue.object_flags,
        );
        assert!(p.runtime.set_active_status(
            ActiveStatus::Confuse,
            60,
            3000,
            &params.parameters,
            source
        )?);
        for t in [1110, 1120, 1250] {
            p.update(t, &Default::default(), None)?;
            assert_eq!(p.runtime.damage.delayed.len(), if own { 2 } else { 0 });
            if own && t == 1250 {
                // 已经交付 140 毫秒的整数。最后 360 毫秒仅交付剩余量。
                let remaining = |n: i32| n - n * 140 / 500;
                let delivered = &mut p.runtime.damage.delayed;
                assert!(delivered[0].hp && !delivered[1].hp);
                assert_eq!(
                    delivered[0].tick(1610),
                    remaining(if duel {
                        (108. * table.row(table.reference_level)[2]) as i32
                    } else {
                        108
                    })
                );
                assert_eq!(delivered[1].tick(1610), remaining(108));
            }
        }
        p.update(1610, &Default::default(), None)?;
        assert!(p.runtime.damage.delayed.is_empty());
    }
    Ok(())
}

/// 增益期间更换五类武器再装回扫把，保持同一计时，并在空中重装允许表。
#[test]
fn witch_broom_swap() -> Result<()> {
    let a = archive()?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 3)?;
    let levels = [[89, 1], [91, 1], [98, 1], [87, 1]];
    let mut p = player(&a, 4, true, &levels)?;
    enter(&mut p, CharacterState::Buff, &[89])?;
    enter(&mut p, CharacterState::Standing, &[])?;
    let start = p
        .runtime
        .resources
        .weapon_colors
        .last()
        .context("powder")?
        .start;
    for weapon in [4, 2, 1, 3, 0, 4] {
        p.change_weapon(&a, &doc, weapon)?;
        enter(&mut p, CharacterState::NormalAttack, &[0])?;
        assert_eq!(
            p.runtime.resources.weapon_colors.last().unwrap().start,
            start
        );
        assert_eq!(
            p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.contains("chillingpowder")),
            weapon == 4
        );
        enter(&mut p, CharacterState::Standing, &[])?;
    }
    p.runtime.physics.axes[2].position = 120.;
    enter(&mut p, CharacterState::Jump, &[1, 0, 0])?;
    for weapon in [4, 2, 1, 3, 0, 4] {
        p.change_weapon(&a, &doc, weapon)?;
        p.install_skills(&a, &levels)?;
        assert_eq!(p.runtime.skills.skills[&98].enabled_for_state, weapon == 4);
    }
    Ok(())
}
