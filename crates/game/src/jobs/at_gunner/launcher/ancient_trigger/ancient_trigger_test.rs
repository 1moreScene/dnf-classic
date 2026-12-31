//! 女枪 44 [0/1] 与 22270 的原技能栏、指令和双席对象通知。
use super::*;
use crate::{
    character::{StateRequest, input::LogicalKey},
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, SET_STATE,
    SetStatePacket,
};

/// 两席独立安装原表与场景。接收角色只从对方 15h 取得等级、次数与修正后的伤害。
fn actor(a: &Archive, seat: u8, right: bool, peer: bool, rank: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [640., 320., 0.], 0, 0, 60, 2)?;
    p.install_skills(a, &[[97, rank]])?;
    let owner = [0x111, 10000 + u16::from(seat)];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = !peer;
    p.objects.install_scene(owner, peer, [].into());
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.runtime.skill_input.entries[0] = Some(SKILL);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 从真实的按键绑定生成上上、下下、技能或快捷键，登炮后按一下、松一下。
fn input(
    p: &mut PlayerCharacter,
    keys: &mut BindingInputContext,
    now: i32,
    command: bool,
    press: bool,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    for (k, v) in [
        (LogicalKey::Up, command && matches!(now, 10 | 30)),
        (LogicalKey::Down, command && matches!(now, 50 | 70)),
        (LogicalKey::Skill, command && now == 90),
        (LogicalKey::Attack, command && press),
    ] {
        keys.primary.set_key(b.keys[&(k as i32)].key, v);
    }
    keys.primary
        .set_key(b.shortcuts[0], !command && (now == 10 || press));
    let held = b.sample(keys, &mut p.runtime, true);
    p.update(now, &held, None)
}

/// 用可变 SKL 输入覆盖上限、间隔、伤害与目标倍率，复核 05、15h、1Ah、17h 先后顺序。
#[test]
fn seats_and_skill_columns() -> Result<()> {
    let a = crate::test_archive()?;
    for (seat, command) in [(0, false), (1, true)] {
        let mut local = actor(&a, seat, !command, false, if command { 7 } else { 1 })?;
        let mut peer = actor(&a, seat, !command, true, 2)?;
        if command {
            local
                .runtime
                .skills
                .skills
                .get_mut(&SKILL)
                .unwrap()
                .data
                .static_data[..4]
                .copy_from_slice(&[1897, 7, 9, 172]);
        }
        let expected =
            AncientTrigger::parameters(&local.runtime, &mut local.skill_environment.modifier)?;
        let mut keys = BindingInputContext::default();
        let (mut phases, mut effects, mut states) = (vec![], vec![], vec![]);
        let (mut created, mut retired, mut rounds, mut presses) = (0, 0, 0, 0);
        let mut main = None;
        let mut full = false;
        for t in (10..=10000).step_by(10) {
            let press = main.is_some_and(|start| t > start && (t - start) % 40 == 0)
                && presses < expected.presses;
            if press {
                presses += 1;
            }
            input(&mut local, &mut keys, t, command, press)?;
            peer.update(t, &Default::default(), None)?;
            let mut wire = Vec::new();
            local.apply_notifications(Some(&mut wire))?;
            local.objects.publish_creations(seat, &mut wire)?;
            wire.extend(local.objects.take_messages());
            local.objects.publish_removals(&mut wire)?;
            for m in wire {
                match m.opcode {
                    SET_STATE => {
                        let p = SetStatePacket::decode_body(&m.body)?;
                        if Some([p.network_id, p.object_id]) == peer.runtime.network_identity {
                            if p.state == 44 {
                                phases.push(p.arguments.clone());
                            }
                            peer.receive_state(&StateRequest {
                                state: CharacterState::from_native(p.state.into()),
                                arguments: p.arguments,
                                priority: 0,
                                sent: true,
                            })?;
                        } else {
                            assert_eq!(p.network_id, passive_network(seat));
                            states.push(p.state);
                            peer.objects.receive_object_state(&p, t)?;
                        }
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let (p, b) = StationaryObjectPacket::decode_stationary_data(&m.body)?;
                        assert_eq!(p.index, OBJECT);
                        assert_eq!(p.position, [if command { 690 } else { 590 }, 320, 0]);
                        assert_eq!(Parameters::decode(p.parameter, b)?, expected);
                        assert!(!peer.receive_ancient_trigger(&m.body, 1 - seat)?);
                        assert!(peer.receive_ancient_trigger(&m.body, seat)?);
                        assert!(!peer.receive_ancient_trigger(&m.body, seat)?);
                        created += 1;
                    }
                    CHANGE_SKILL_EFFECT => {
                        let p = SkillEffectPacket::<0>::decode_body(&m.body)?;
                        effects.push(p.skill);
                        assert_eq!(p.identity[0], passive_network(seat));
                        assert!(!peer.receive_ancient_effect(SkillEffectPacket {
                            identity: [passive_network(1 - seat), p.identity[1]],
                            ..p
                        })?);
                        assert!(peer.receive_ancient_effect(p)?);
                        assert!(!peer.receive_ancient_effect(p)?);
                    }
                    DESTROY_OBJECT => {
                        peer.objects
                            .receive_destroy(DestroyObjectPacket::decode_body(&m.body)?.0)?;
                        retired += 1;
                    }
                    _ => {}
                }
            }
            for o in local.objects.instances.iter_mut().filter(|o| !o.dead) {
                let target = peer
                    .objects
                    .instances
                    .iter()
                    .find(|v| v.network_identity() == o.network_identity())
                    .context("missing remote cannon")?;
                assert_eq!(
                    (
                        target.position(),
                        target.motion.right,
                        target.received_state
                    ),
                    (o.position(), !command, o.received_state)
                );
                if o.received_state == Some(5) && o.attack_enabled && !o.attack_boxes().is_empty() {
                    main.get_or_insert(t);
                    assert!(
                        local.runtime.skill_effects.ungrabbable
                            && peer.runtime.skill_effects.ungrabbable
                    );
                    assert_eq!(local.runtime.position(), peer.runtime.position());
                    if o.history.objects.insert(8) {
                        rounds += 1;
                    }
                    let normal = o.attack.as_ref().unwrap().damage;
                    full |= normal == expected.damage[2] as f32;
                    assert_eq!(normal, expected.damage[if full { 2 } else { 1 }] as f32);
                    o.ancient_dragon(true, true);
                    assert_eq!(o.attack.as_ref().unwrap().damage, normal * expected.dragon);
                    o.ancient_dragon(true, false);
                    assert_eq!(o.attack.as_ref().unwrap().damage, normal);
                }
            }
            assert!(peer.objects.take_messages().is_empty());
        }
        assert_eq!(
            (created, retired),
            (1, 1),
            "command={command} phases={phases:?} states={states:?} effects={effects:?} state={:?}",
            local.runtime.action.state
        );
        assert_eq!(phases, [vec![0], vec![1]]);
        assert_eq!(states, [3, 4, 5, 6]);
        assert_eq!(effects, [1, 2, 3, 0]);
        assert!(full);
        assert_eq!(rounds, expected.count);
        for p in [&local, &peer] {
            assert!(p.objects.instances.is_empty() && !p.runtime.skill_effects.ungrabbable);
            assert_ne!(p.runtime.action.state, state());
        }
    }
    Ok(())
}

/// 角色失去状态、死亡与换房都不能保留乘炮限制或再发动技能。
#[test]
fn interrupted_or_room_change() -> Result<()> {
    let a = crate::test_archive()?;
    for exit in 0..3 {
        let mut p = actor(&a, 0, true, false, 2)?;
        let mut keys = BindingInputContext::default();
        let mut ended = false;
        for now in (10..6000).step_by(10) {
            input(&mut p, &mut keys, now, false, false)?;
            p.apply_local_notifications()?;
            if !ended && p.runtime.skill_effects.ungrabbable {
                ended = true;
                if exit == 2 {
                    p.leave_room_objects(now)?;
                    assert_eq!(p.runtime.action.state, CharacterState::Standing);
                    p.place_in_scene(5, now, [560, 340])?;
                    assert_eq!(p.runtime.position(), [560, 340, 0]);
                    break;
                }
                p.receive_state(&StateRequest {
                    state: if exit == 0 {
                        CharacterState::Standing
                    } else {
                        CharacterState::Dead
                    },
                    arguments: if exit == 1 { vec![0] } else { vec![] },
                    priority: if exit == 1 { 3 } else { 0 },
                    sent: true,
                })?;
            }
        }
        assert!(ended && !p.runtime.skill_effects.ungrabbable);
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 拒收缺列、尾随数据、非有限倍率与无效周期，保持可选命中修正字节。
#[test]
fn additional_data() -> Result<()> {
    let p = Parameters {
        damage: [100, 200, 300],
        duration: 4242,
        count: 15,
        presses: 8,
        dragon: 1.25,
        stuck: -2.75,
    };
    let bytes = p.encode();
    assert_eq!(bytes.len(), 20);
    assert_eq!(Parameters::decode(100, &bytes)?, p);
    assert_eq!(Parameters::decode(100, &bytes[..16])?.stuck, 0.);
    for i in [0, 1, 15, 17, 19] {
        assert!(Parameters::decode(100, &bytes[..i]).is_err());
    }
    for bad in [
        Parameters { count: 0, ..p },
        Parameters {
            dragon: f32::NAN,
            ..p
        },
        Parameters { presses: 0, ..p },
    ] {
        assert!(Parameters::decode(100, &bad.encode()).is_err());
    }
    Ok(())
}

/// 直接替换当前场景的等级列，物件的三份攻击和二阶段 Y 牵引都从实跑的 44 状态取得。
#[test]
fn pvp_damage_and_sub_pull() -> Result<()> {
    let direct = pvp_sub_pull_trace(false)?;
    assert_eq!(pvp_sub_pull_trace(true)?, direct);
    Ok(())
}

/// 位移会回写时间和像素余数。各用独立角色从同一输入开始，逐帧核对物件和角色汇总的结果。
fn pvp_sub_pull_trace(through_player: bool) -> Result<Vec<(i32, Vec<([u16; 2], [i32; 2])>)>> {
    let mut trace = Vec::new();
    use crate::{
        character::{equipment_effects::AuraActor, pull::PullActor},
        combat::target_kind::TargetKind,
    };
    let a = crate::test_archive()?;
    let mut p = actor(&a, 0, true, false, 1)?;
    let dungeon = AncientTrigger::parameters(&p.runtime, &mut p.skill_environment.modifier)?;
    let pvp = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    p.install_pvp_skills(&a, &pvp, &[])?;
    let before = AncientTrigger::parameters(&p.runtime, &mut p.skill_environment.modifier)?;
    assert_ne!(dungeon.damage, before.damage);
    let original = &mut p.runtime.skills.skills.get_mut(&SKILL).unwrap().data;
    for (i, row) in original.level_info.iter_mut().enumerate() {
        for value in row {
            *value += 73 * (i + 1) as i32;
        }
    }
    let expected = AncientTrigger::parameters(&p.runtime, &mut p.skill_environment.modifier)?;
    assert!(
        before
            .damage
            .iter()
            .zip(expected.damage)
            .all(|(v, x)| *v != x)
    );
    let velocity =
        dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?.int("at y velocity")?;
    p.receive_state(&StateRequest {
        state: state(),
        arguments: vec![0],
        priority: 1,
        sent: true,
    })?;
    let mut saw_sub = false;
    let mut pulled = false;
    let mut saw_main = false;
    for t in (10..=7000).step_by(10) {
        p.update(t, &Default::default(), None)?;
        p.apply_local_notifications()?;
        let Some(o) = p.objects.instances.iter_mut().find(|o| o.attack_enabled) else {
            continue;
        };
        match o.received_state {
            Some(4) => {
                assert_eq!(o.attack.as_ref().unwrap().damage, expected.damage[0] as f32);
                let [x, y, _] = o.position();
                let target = |n| PullActor {
                    point: AuraActor {
                        identity: [3, n],
                        position: [x + 15, y + 80, 0],
                        team: 2,
                        excluded: false,
                    },
                    kind: TargetKind::Normal,
                    fixture: false,
                };
                let mut out = vec![];
                let pending = o.has_ancient_pull();
                o.ancient_pull_hit([3, 2], true, false, t);
                o.ancient_pull_hit([3, 3], false, true, t);
                assert_eq!(o.has_ancient_pull(), pending);
                o.ancient_pull_hit([3, 1], false, false, t);
                let actors = [target(1), target(2), target(3)];
                if through_player {
                    // 与房间一致，只有存在牵引来源时才调用。直接推进的对照不能被这次筛选影响。
                    if p.needs_pull_targets() {
                        p.collect_pulls(t + 10, &actors, &mut out);
                    }
                } else {
                    o.ancient_pulls(t + 10, &actors, &mut out);
                }
                if !saw_sub {
                    assert!(out.is_empty());
                }
                saw_sub = true;
                if !out.is_empty() && !pulled {
                    assert_eq!(out, vec![([3, 1], [0, -velocity / 100])]);
                    pulled = true;
                }
                trace.push((t, out));
            }
            Some(5) => {
                assert_eq!(o.attack.as_ref().unwrap().damage, expected.damage[1] as f32);
                for _ in 0..expected.presses {
                    o.press_ancient_trigger(t)?;
                }
                assert_eq!(o.attack.as_ref().unwrap().damage, expected.damage[2] as f32);
                saw_main = true;
                break;
            }
            _ => {}
        }
    }
    assert!(saw_sub && pulled && saw_main);
    assert!(p.needs_pull_targets());
    p.collect_pulls(7001, &[], &mut vec![]);
    assert!(!p.needs_pull_targets());
    Ok(trace)
}
