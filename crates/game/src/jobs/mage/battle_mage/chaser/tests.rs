//! 使用正式角色、PVF、物件发布和接收入口核对炫纹。
use super::*;
use crate::character::StateRequest;
use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;

/// 本地原 PVF 必须可以加载技能和其全部原生 ANI、PTL。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}
/// 所有武器共用同一套真实的技能表和控制席身份。
fn actor(a: &Archive, weapon: usize, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [400., 230., 0.], weapon, 0, 60, 3)?;
    p.install_skills(
        a,
        &[
            [1, 1],
            [5, 9],
            [6, 1],
            [7, 1],
            [8, 1],
            [9, 1],
            [10, 1],
            [39, 1],
            [40, 1],
        ],
    )?;
    p.runtime.network_identity = Some([0x111, 7]);
    p.runtime.controlling = !remote;
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.runtime.resources.facing = if weapon % 2 == 0 {
        MovementDirection::Left
    } else {
        MovementDirection::Right
    };
    p.objects.install_scene([0x111, 7], remote, [].into());
    Ok(p)
}
/// 普攻第三段触发，不在两个目标间重复生成。
fn normal(p: &mut PlayerCharacter) -> Result<()> {
    p.runtime.action.state = CharacterState::NormalAttack;
    p.runtime.action.attack_index = 2;
    p.chaser_hit([0x112, 1], false, 3)?;
    p.chaser_hit([0x112, 2], false, 4)?;
    assert_eq!(ordered(&p.objects, &[2]).len(), 1);
    Ok(())
}
/// 计数、背击、状态判定、五属性、五武器和观察席的 15h 验证。
#[test]
fn battle_mage_chaser_groups() -> Result<()> {
    let a = archive()?;
    for weapon in 0..5 {
        let mut p = actor(&a, weapon, false)?;
        let mut peer = actor(&a, weapon, true)?;
        let m = &mut p.skill_environment.modifier;
        for (group, combo, back, expected) in [
            (4, 19, false, 100),
            (4, 20, true, 170),
            (4, 50, true, 220),
            (0, 19, true, 170),
            (1, 49, false, 200),
        ] {
            assert_eq!(ratio(&p.runtime, m, group, back, combo), expected);
        }
        normal(&mut p)?;
        assert_eq!(p.objects.instances[0].definition.index, 23002);
        assert_eq!(
            p.objects.instances[0].position()[0],
            if weapon % 2 == 0 { 430 } else { 370 }
        );
        for g in 0..4 {
            p.mage.as_mut().unwrap().chaser.create(
                &mut p.runtime,
                &mut p.skill_environment.modifier,
                &mut p.objects,
                g,
                g == 1,
                100,
            )?;
        }
        let mut messages = vec![];
        p.objects.publish_creations(1, &mut messages)?;
        for m in messages
            .iter()
            .filter(|v| v.opcode == CREATE_PASSIVE_OBJECT)
        {
            assert!(peer.receive_mage_stationary_body(&m.body, 1, 0)?);
            assert!(!peer.receive_mage_stationary_body(&m.body, 1, 0)?);
        }
        assert_eq!(peer.objects.instances.len(), 5);
        for (l, r) in p.objects.instances.iter().zip(&peer.objects.instances) {
            assert_eq!(l.definition.index, r.definition.index);
            assert_eq!(l.position(), r.position());
            assert_eq!(l.body_scale(), r.body_scale());
            assert_eq!(
                l.attack.as_ref().unwrap().damage,
                r.attack.as_ref().unwrap().damage
            );
            assert!(l.native_contact_only());
        }
        let water = &p.objects.instances[2];
        assert_eq!(water.body_scale(), 1.7);
        assert!(water.attack.as_ref().unwrap().active_status[0].probability > 0.);
    }
    Ok(())
}

/// 7341DD 按五种类别各保留当前一层，+52 为零，普通驱散不提前删除。
#[test]
fn skill_status_chasers() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 0, false)?;
    for group in [0, 1, 2, 3, 4, 0] {
        p.mage.as_ref().unwrap().chaser.apply(
            &mut p.runtime,
            &mut p.skill_environment.modifier,
            group,
            false,
        );
    }
    p.runtime.common_skills.disenchant();
    let rows = p.runtime.common_skills.status_changes(0)
        .map(|(change, remaining, skill)| {
            assert!(remaining.is_some_and(|ms| ms > 0));
            (change.kind, skill.unwrap())
        })
        .collect::<Vec<_>>();
    assert_eq!(rows, [(5, 7), (15, 8), (10, 9), (11, 5), (0, 6)]);
    Ok(())
}

/// 正式 28 动作从准备、汇聚、下砸到空中收招，实际提交的强压主体验证伤害。
#[test]
fn battle_mage_chaser_press() -> Result<()> {
    let a = archive()?;
    for weapon in [0, 1] {
        let mut p = actor(&a, weapon, false)?;
        normal(&mut p)?;
        let expected = p.objects.instances[0].attack.as_ref().unwrap().damage as i32 * 75 / 100;
        p.runtime.action.state = CharacterState::Standing;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(MageState::ChasersExplosion),
            arguments: vec![0],
            priority: 1,
            sent: true,
        })?;
        let mut got = false;
        for now in (10..=3500).step_by(10) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            if let Some(o) = p
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 23030)
            {
                assert_eq!(o.attack.as_ref().unwrap().damage as i32, expected);
                assert!((o.body_scale() - 0.56).abs() < 0.0001);
                got = true;
                break;
            }
        }
        assert!(got, "强压没有生成 23030");
    }
    Ok(())
}

/// 通过真实 05 输入指定单段技能或恢复站立。
fn state(p: &mut PlayerCharacter, state: CharacterState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    })
}
/// 取当前快捷栏绑定走设备采样与 19h 使用，避免直接修改冷却值。
fn shortcut(p: &mut PlayerCharacter, id: i32, now: i32) -> Result<()> {
    let slots = &mut p.runtime.skill_input.entries;
    let i = slots
        .iter()
        .position(|v| *v == Some(id))
        .context("缺少技能快捷键")?;
    slots.swap(0, i);
    let mut device = crate::input::BindingInputContext::default();
    device
        .primary
        .set_key(p.skill_environment.bindings.shortcuts[0], true);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut device, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()
}
/// 使用当前活动表的实际目标标识和高度；运动到达后不能再插入普通判交。
fn move_target(p: &mut PlayerCharacter, x: i32) {
    use crate::action::{Candidate, Key, Kind};
    let id = [0x112, 2];
    let c = Candidate {
        key: Key::Monster(id),
        network: Some(id),
        kind: Kind::Monster(1),
        team: Some(1),
        position: [x, 230, 0],
        right: false,
        level: 60,
        hp: Some(100),
        max: Some(100),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    p.objects
        .install_scene([0x111, 7], !p.runtime.controlling, Arc::from([c]));
    p.objects
        .install_native_targets(Arc::from([crate::passive_object::NativeTarget {
            candidate: c,
            state: 0,
            height: 80,
            sleeping: false,
            grabbable: true,
        }]));
}
/// 真实快捷栏发射，命中排队一次；等额 MP 允许发射但不会爆炸，超额时扣除一次。
#[test]
fn battle_mage_chaser_launch() -> Result<()> {
    let a = archive()?;
    for extra in [0, 1] {
        let mut p = actor(&a, 0, false)?;
        normal(&mut p)?;
        state(&mut p, CharacterState::Standing, vec![])?;
        move_target(&mut p, 300);
        let cost =
            p.runtime.skills.skills[&5].mp_cost(9, Some(&mut p.skill_environment.owner()))?;
        p.usage.mp.value = cost + extra;
        shortcut(&mut p, 39, 10)?;
        assert_eq!(ordered(&p.objects, &[3]), vec![0]);
        assert_eq!(p.usage.mp.value, cost + extra);
        let target = crate::action::Key::Monster([0x112, 2]);
        let mut last = 0;
        for now in (20..=410).step_by(10) {
            if now == 220 {
                move_target(&mut p, 340);
            }
            p.update(now, &Default::default(), None)?;
            if now == 100 {
                last = p.objects.instances[0].position()[0];
            }
            if now < 410 {
                assert!(!p.objects.instances[0].has_native_contact_for(target));
            }
        }
        assert_eq!(last, 430);
        // 追踪期间会自然回蓝。按 68B93F 的第二次查询时刻分别置成等额和多一点。
        let live = &p.runtime.skills.skills[&5];
        let cost = live.mp_cost(live.level.max(1), Some(&mut p.skill_environment.owner()))?;
        p.usage.mp.value = cost + extra;
        let o = &mut p.objects.instances[0];
        let (hit, flags) = o
            .take_native_contact_for(target)
            .context("未提交炫纹指定目标命中")?;
        assert_eq!(hit.origin, [340., 230., 40.]);
        assert_eq!(flags, [1, 1]);
        assert!(o.take_native_contact_for(target).is_none());
        o.complete_hit(false, false)?;
        p.process_chasers()?;
        assert_eq!(p.usage.mp.value, if extra == 0 { cost } else { 1 });
        let o = &p.objects.instances[0];
        assert_eq!(o.native_contact_only(), extra == 0);
        assert_eq!(
            o.mage_chaser.as_ref().unwrap().phase,
            if extra == 0 { 2 } else { 4 }
        );
    }
    Ok(())
}
/// 命中窗口到期后不再接受发射，自动炫纹复用最后组别，封印不影响已存在的物件。
#[test]
fn battle_mage_chaser_auto() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1, false)?;
    normal(&mut p)?;
    state(&mut p, CharacterState::Standing, vec![])?;
    move_target(&mut p, 300);
    shortcut(&mut p, 39, 500)?;
    assert_eq!(ordered(&p.objects, &[2]).len(), 1);
    state(&mut p, CharacterState::Buff, vec![40])?;
    state(&mut p, CharacterState::Standing, vec![])?;
    p.update(510, &Default::default(), None)?;
    assert_eq!(ordered(&p.objects, &[2]).len(), 2);
    let slot = p
        .runtime
        .skill_input
        .entries
        .iter()
        .position(|v| *v == Some(5))
        .context("未装入无属性炫纹")?;
    assert_eq!(
        p.runtime.toggle_skill_command(slot.try_into()?, 5)?,
        Some(true)
    );
    assert!(p.runtime.skills.skills[&5].sealed);
    assert!(!p.runtime.skills.skills[&5].command_blocked);
    p.update(12510, &Default::default(), None)?;
    assert_eq!(ordered(&p.objects, &[2]).len(), 2);
    Ok(())
}
/// 对照固定版本原函数结果，覆盖所有属性、背击和两个连击阈值两侧。
#[test]
fn battle_mage_chaser_reference() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1, false)?;
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/battle-mage-chaser-exe.json"
    ))?)?;
    for row in data["ratios"].as_array().unwrap() {
        let g = row["group"].as_u64().unwrap() as usize;
        let back = row["back"].as_bool().unwrap();
        let combo = row["combo"].as_i64().unwrap() as i32;
        assert_eq!(
            ratio(
                &p.runtime,
                &mut p.skill_environment.modifier,
                g,
                back,
                combo
            ),
            row["ratio"].as_i64().unwrap() as i32
        );
    }
    for row in data["offsets"].as_array().unwrap() {
        let get = |k: &str| row[k].as_i64().unwrap() as i32;
        assert_eq!(CNChaser::bob(get("time"))?, [get("x"), 0, get("z")]);
    }
    for bellatrix in [false, true] {
        if bellatrix {
            p.objects.instances.clear();
            p.install_skills(&a, &[[5, 9], [83, 1]])?;
            p.mage.as_mut().unwrap().chaser.bellatrix = true;
        }
        for row in data["positions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["bellatrix"] == bellatrix)
        {
            p.mage.as_mut().unwrap().chaser.create(
                &mut p.runtime,
                &mut p.skill_environment.modifier,
                &mut p.objects,
                4,
                false,
                100,
            )?;
            let o = p.objects.instances.last().unwrap();
            let expected = std::array::from_fn(|i| {
                p.runtime.position()[i] + row["offset"][i].as_i64().unwrap() as i32
            });
            assert_eq!(o.position(), expected);
        }
    }
    Ok(())
}

/// 由快捷键发动强压，按动作、物件和技能附加数据逐包重放，拒绝篡改、重复及重复创建。
#[test]
fn battle_mage_chaser_press_replay() -> Result<()> {
    use dnf_protocol::peer::{
        CHANGE_SKILL_EFFECT, DESTROY_OBJECT, DestroyObjectPacket, SET_STATE, SetStatePacket,
    };
    let a = archive()?;
    let mut p = actor(&a, 0, false)?;
    let mut q = actor(&a, 0, true)?;
    assert_eq!(p.shortcut_status(10, 0).reason, Some("state"));
    normal(&mut p)?;
    state(&mut p, CharacterState::Standing, vec![])?;
    p.mage.as_mut().unwrap().chaser.create(
        &mut p.runtime,
        &mut p.skill_environment.modifier,
        &mut p.objects,
        2,
        true,
        100,
    )?;
    let expected: i32 = p
        .objects
        .instances
        .iter()
        .map(|o| o.attack.as_ref().unwrap().damage as i32 * 75 / 100)
        .sum();
    let mut wire = Vec::new();
    p.objects.publish_creations(1, &mut wire)?;
    for msg in wire.drain(..) {
        assert!(q.receive_mage_stationary_body(&msg.body, 1, 0)?);
    }
    p.runtime.skill_input.entries[0] = Some(10);
    assert_eq!(p.shortcut_status(10, 0).reason, Some("materials"));
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
    assert_eq!(p.shortcut_status(10, 0).reason, None);
    let mut device = crate::input::BindingInputContext::default();
    let mut phases = Vec::new();
    let mut attributes = Vec::new();
    let mut removed = 0;
    for now in (10..=3500).step_by(10) {
        device
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], now == 10);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut device, &mut p.runtime, true);
        p.update(now, &held, None)?;
        q.update(now, &Default::default(), None)?;
        p.apply_notifications(Some(&mut wire))?;
        p.objects.publish_creations(1, &mut wire)?;
        wire.extend(p.objects.take_messages());
        p.objects.publish_removals(&mut wire)?;
        for msg in wire.drain(..) {
            match msg.opcode {
                SET_STATE => {
                    let packet = SetStatePacket::decode_body(&msg.body)?;
                    if [packet.network_id, packet.object_id] == [0x111, 7] {
                        let code = CharacterState::from_native(packet.state.into());
                        if code.job::<MageState>() == Some(MageState::ChasersExplosion) {
                            phases.push(packet.arguments[0]);
                        }
                        state(&mut q, code, packet.arguments)?;
                    } else {
                        q.objects.receive_object_state(&packet, now)?;
                    }
                }
                CHANGE_SKILL_EFFECT => {
                    let effect = SkillEffectPacket::<10>::decode_body(&msg.body)?;
                    let mut invalid = effect;
                    invalid.data[4] ^= 1;
                    assert!(!q.receive_chaser_effect(invalid)?);
                    assert!(q.receive_chaser_effect(effect)?);
                    assert!(!q.receive_chaser_effect(effect)?);
                    attributes.push(effect.data[9]);
                }
                DESTROY_OBJECT => {
                    q.objects
                        .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?;
                    removed += 1;
                }
                CREATE_PASSIVE_OBJECT => {
                    assert_eq!(phases, [0, 1, 2]);
                    assert_eq!(attributes, [4, 2]);
                    assert_eq!(removed, 2);
                    assert!(q.receive_mage_stationary_body(&msg.body, 1, now)?);
                    assert!(!q.receive_mage_stationary_body(&msg.body, 1, now)?);
                    for actor in [&p, &q] {
                        let o = actor.objects.instances.last().unwrap();
                        assert_eq!(o.definition.index, 23030);
                        assert_eq!(o.attack.as_ref().unwrap().damage as i32, expected);
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
    }
    anyhow::bail!("强压没有完成，阶段 {phases:?}，属性 {attributes:?}")
}

/// 72C4F9 在清房时将 +33B8 设成技能 5。自动炫纹仍生效时下个周期恢复到无属性。
#[test]
fn battle_mage_chaser_room_reset() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 0, false)?;
    p.mage.as_mut().unwrap().chaser.create(
        &mut p.runtime,
        &mut p.skill_environment.modifier,
        &mut p.objects,
        2,
        false,
        100,
    )?;
    state(&mut p, CharacterState::Buff, vec![40])?;
    state(&mut p, CharacterState::Standing, vec![])?;
    p.update(10, &Default::default(), None)?;
    assert_eq!(p.mage.as_ref().unwrap().chaser.count(), 2);
    p.leave_room_objects(20)?;
    p.place_in_scene(1, 20, [300, 230])?;
    assert!(p.objects.instances.is_empty());
    assert!(p.mage.as_ref().unwrap().chaser.last.is_none());
    p.update(12010, &Default::default(), None)?;
    assert!(p.runtime.common_skills.active(40));
    let c = &p.mage.as_ref().unwrap().chaser;
    assert_eq!(c.count(), 1);
    assert!(c.target.is_none());
    assert_eq!(p.objects.instances[0].definition.index, 23002);
    p.clear_object_effects()?;
    assert!(p.mage.as_ref().unwrap().chaser.auto.is_none());
    Ok(())
}

/// 真实 05 进入四个来源动作后投递两次 +268。共享 25 的强袭流星打不得生成火炫纹。
#[test]
fn battle_mage_chaser_sources() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 0, false)?;
    p.install_skills(
        &a,
        &[
            [1, 1],
            [4, 5],
            [5, 9],
            [6, 1],
            [7, 1],
            [8, 1],
            [9, 1],
            [12, 5],
            [14, 5],
            [39, 1],
            [65, 5],
            [68, 1],
        ],
    )?;
    for (action, args, expected) in [
        (MageState::HandStrike, vec![0, 68], None),
        (MageState::HandStrike, vec![0, 14], Some(23003)),
        (MageState::Thrust, vec![4], Some(23004)),
        (MageState::UpperSwing, vec![12], Some(23006)),
        (MageState::PokeThrow, vec![0], Some(23005)),
    ] {
        let state_code = CharacterState::for_job(action);
        state(&mut p, state_code, args)?;
        if action == MageState::HandStrike {
            state(&mut p, state_code, vec![1, 0])?;
        }
        let n = p.objects.instances.len();
        p.chaser_hit([0x112, 1], false, 1)?;
        p.chaser_hit([0x112, 2], false, 2)?;
        assert_eq!(
            p.objects.instances.len(),
            n + usize::from(expected.is_some())
        );
        if let Some(id) = expected {
            assert_eq!(p.objects.instances[n].definition.index, id);
        }
        state(&mut p, CharacterState::Standing, vec![])?;
    }
    Ok(())
}

/// 赤星的一级增量跟随一个 15，未穿齐、重复或错席的包都不能挪给下一枚炫纹。
#[test]
fn equipment_chaser_level() -> Result<()> {
    use crate::character::{
        equipment_effects::specific::Specific, equipment_sets::SetAbilitySelection,
    };
    let a = archive()?;
    let mut p = actor(&a, 0, false)?;
    let mut peer = actor(&a, 0, true)?;
    let mut worn = [0; 23];
    worn[11] = 10472;
    let set = SetAbilitySelection {
        item: 10472,
        slot: 11,
        part_set: None,
        count: 0,
    };
    let bonus = Specific::new(&worn, &[set], 0, 0, 3);
    p.runtime.resources.equipment_damage.specific = bonus;
    p.runtime.damage.clock = || 0;
    p.runtime.damage.random.borrow_mut().seed = (0..200000)
        .find(|&seed| {
            let mut rng = crate::random::SeededRandom { seed };
            rng.next_value() % 100 < 2
        })
        .unwrap();
    p.mage.as_mut().unwrap().chaser.create(
        &mut p.runtime,
        &mut p.skill_environment.modifier,
        &mut p.objects,
        0,
        false,
        100,
    )?;
    assert!(p.objects.instances[0].mage_chaser.as_ref().unwrap().boosted);
    let mut messages = vec![];
    p.objects.publish_creations(1, &mut messages)?;
    let body = &messages
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .unwrap()
        .body;
    assert!(!peer.receive_mage_stationary_body(body, 1, 0)?);
    peer.runtime.resources.equipment_damage.specific = bonus;
    assert!(!peer.receive_mage_stationary_body(body, 0, 0)?);
    assert!(peer.receive_mage_stationary_body(body, 1, 0)?);
    assert!(!peer.receive_mage_stationary_body(body, 1, 0)?);
    assert_eq!(
        p.objects.instances[0].attack.as_ref().unwrap().damage,
        peer.objects.instances[0].attack.as_ref().unwrap().damage
    );
    assert_eq!(p.runtime.skills.skills[&CNChaser::SKILLS[0]].level, 1);
    p.equipment_spell(&a, 10092)?;
    assert!(p.runtime.common_skills.changes().any(|v| v.kind == 1));
    Ok(())
}
