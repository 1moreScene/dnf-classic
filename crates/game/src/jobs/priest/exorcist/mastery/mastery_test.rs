//! 原版真实技能、角色和物件，覆盖控制端、接收端及切换武器。
use super::*;
use crate::{
    action::Key,
    character::StateRequest,
    combat::{character_hit::HitCharacter, hit_receive::HitCallback},
    jobs::priest::CNPriest,
    skill::{SkillDataSource, SkillModification},
};
use dnf_pvf::character::Document;

const OWNER: [u16; 2] = [0x111, 7];
const TARGET: [u16; 2] = [0x112, 19];

/// 只读当前项目已同步的 Citris-60 脚本。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 角色控制与观察席共享同一技能表，实际攻击、动作和定点创建均使用正式路径。
fn actor(a: &Archive, kind: usize, remote: bool, skills: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [300., 300., 0.], kind, 0, 60, 3)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.objects.install_scene(OWNER, remote, [].into());
    p.install_skills(a, skills)?;
    p.runtime.resources.facing = MovementDirection::Right;
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(p)
}

/// 真实 05 状态路径切入三段驱魔震慑和终止状态。
fn state(p: &mut PlayerCharacter, state: CharacterState, arguments: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: arguments.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 六对强制技能逐项核对，不用相邻编号推导。
#[test]
fn cancellations() {
    for (id, passive) in [(11, 12), (38, 94), (41, 72), (49, 71), (85, 95), (99, 102)] {
        assert_eq!(CNPriest::cancel_passive(id), Some(passive));
    }
}

/// 五种 CHR 武器列、离手、切换和决斗场 S1…3，霸体时限随攻击速度变化。
#[test]
fn force_motion_and_armor() -> Result<()> {
    let a = archive()?;
    let (_, chr) = Document::for_job(&a, 4)?;
    let mut p = actor(&a, 0, false, &[[67, 1]])?;
    assert_eq!(force_table().combo.0, &[7, 6]);
    for kind in 0..5 {
        p.change_weapon(&a, &chr, kind)?;
        p.runtime.resources.motions.setCarryWeapon(false);
        assert!(!force_active(&p.runtime));
        p.runtime.resources.motions.setCarryWeapon(true);
        assert!(force_active(&p.runtime));
        for i in 0..3 {
            state(&mut p, CharacterState::NormalAttack, &[i])?;
            let r = &mut p.runtime;
            assert_eq!(p.priest_actions.exorcist_mastery.stage, Some(i as usize));
            let (motion, _) = r.resources.motions.getCurrentAnimation().context("驱魔震慑动作缺失")?;
            assert_eq!(motion.action, ActionMotion::Extra);
            assert_eq!(motion.index, 45 + i as usize);
            let atk = &r.resources.motions.attack;
            assert!(atk.weapon_damage_apply);
            assert_eq!(atk.hit_attack_type, i32::from(kind >= 3));
            let duration = r.skills.skills[&FORCE].static_data(i + 1, None) * 1000
                / r.resources.attributes.attack_speed;
            assert_eq!(p.priest_actions.exorcist_mastery.armor_until, Some(duration));
            r.resources.now_ms = r.resources.state_started_ms + duration;
            p.priest_actions.exorcist_mastery.update(r)?;
            assert_eq!(r.resources.motions.object_damage_type(), Some(1));
            r.resources.now_ms += 1;
            p.priest_actions.exorcist_mastery.update(r)?;
            assert_eq!(r.resources.motions.object_damage_type(), None);
            state(&mut p, CharacterState::Standing, &[])?;
            assert_eq!(p.priest_actions.exorcist_mastery.stage, None);
        }
    }
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    p.install_pvp_skills(&a, &table, &[])?;
    state(&mut p, CharacterState::NormalAttack, &[0])?;
    assert_eq!(p.priest_actions.exorcist_mastery.armor_until, None);
    p.priest_actions.exorcist_mastery.update(&mut p.runtime)?;
    assert_eq!(p.runtime.resources.motions.object_damage_type(), None);
    Ok(())
}

/// 斗志只在霸体填充，无敌时衰减。附加仅由控制席下发一次，观察席复核身份与当前有效等级。
#[test]
fn fighting_aura_clocks_and_peer() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 3, false, &[[89, 3]])?;
    let mut remote = actor(&a, 3, true, &[[89, 3]])?;
    for person in [&mut p, &mut remote] {
        person.skill_environment.modifier.slots[9]
            .equipment
            .push(SkillModification {
                job: 4,
                skill: 89,
                index: 0,
                operation: 0,
                amount: 4,
                source: SkillDataSource::LevelInfo,
                mode: 3,
            });
        for (now, damage, progress) in [(1000, 1, 20), (2000, 2, 18), (2500, 0, 17), (7000, 1, 100)]
        {
            person.runtime.resources.now_ms = now;
            person
                .runtime
                .resources
                .motions
                .set_damage_type_override(Some(damage), now)?;
            person.advance_fighting_aura();
            let gauge = person
                .counted_gauges()
                .find(|g| g.icon == 0x1a)
                .context("斗志表盘缺失")?;
            assert_eq!(gauge.elapsed, FULL - progress);
        }
    }
    assert!(remote.take_fighting_aura().is_none());
    assert!(!remote.runtime.common_skills.active(AURA));
    let mut out = vec![];
    p.apply_notifications(Some(&mut out))?;
    p.apply_notifications(Some(&mut out))?;
    let mut notices = out
        .iter()
        .filter_map(|msg| SkillEffectPacket::<0>::decode_body(&msg.body).ok())
        .filter(|packet| i32::from(packet.skill) == AURA);
    let packet = notices.next().context("斗志没有通知")?;
    assert!(notices.next().is_none());
    assert!(p.take_fighting_aura().is_none());
    assert!(!p.receive_fighting_aura(packet));
    assert!(!remote.receive_fighting_aura(SkillEffectPacket {
        identity: TARGET,
        ..packet
    }));
    assert!(remote.receive_fighting_aura(packet));
    assert!(!remote.receive_fighting_aura(packet));
    for person in [&mut p, &mut remote] {
        let s = &person.runtime.skills.skills[&AURA];
        let until = 7000 + s.static_data(2, None);
        let (_, remaining, changes) = person
            .runtime
            .common_skills
            .timed_statuses(7010)
            .find(|v| v.0 == AURA)
            .context("斗志附加缺失")?;
        assert_eq!(remaining, until - 7010);
        assert_eq!(changes.len(), 2);
        let icons = person
            .runtime
            .status_changes(7010)
            .filter(|(_, _, s)| *s == Some(AURA))
            .map(|(c, left, _)| (c.kind, left))
            .collect::<Vec<_>>();
        assert_eq!(icons, [(0, Some(remaining)), (1, Some(remaining))]);
        for (i, c) in changes.iter().enumerate() {
            assert_eq!(c.kind, i as i32);
            assert_eq!(
                c.value as i32,
                s.level_data(i as i32, s.level, None) + if i == 0 { 4 } else { 0 }
            );
        }
        person.leave_room_objects(7010)?;
        assert!(person.runtime.common_skills.active(AURA));
        person
            .runtime
            .resources
            .motions
            .set_damage_type_override(None, 7010)?;
        person.update(until + 1, &Default::default(), None)?;
        person.update(until + 2, &Default::default(), None)?;
        assert!(!person.runtime.common_skills.active(AURA));
        assert_eq!(person.fighting_aura_gauge().unwrap().elapsed, FULL);
    }
    Ok(())
}

/// 通过技能修正槽固定 L2 使分支可重复，L0、L3 及其余攻击资料来自原包。
fn mastery_attack(p: &mut PlayerCharacter) {
    for id in [82, 83] {
        p.skill_environment.modifier.slots[9]
            .appendage
            .push(SkillModification {
                job: 4,
                skill: id,
                index: 2,
                operation: 0,
                amount: 1000,
                source: SkillDataSource::LevelInfo,
                mode: 3,
            });
    }
    let a = &mut p.runtime.resources.motions.attack;
    a.weapon_damage_apply = true;
    a.hit_attack_type = 1;
    a.push_aside = -213;
    a.lift_up = 155;
    a.knuck_back = 19;
}

/// 按 15h 完整长度重新解码，错误席位、伪造参数以及重复创建均不得安装。
fn accept<const N: usize>(p: &mut PlayerCharacter, body: &[u8]) -> Result<()> {
    let packet = StationaryObjectPacket::<N>::decode_body(body)?;
    assert!(!p.receive_skill_object(packet.clone(), 2, 1)?);
    assert!(!p.receive_skill_object(
        StationaryObjectPacket {
            parameter: packet.parameter + 1,
            ..packet.clone()
        },
        1,
        1
    )?);
    let mut altered = packet.clone();
    altered.data[N - 1] ^= 1;
    assert!(!p.receive_skill_object(altered, 1, 1)?);
    assert!(p.receive_skill_object(packet.clone(), 1, 1)?);
    assert!(!p.receive_skill_object(packet, 1, 1)?);
    Ok(())
}

/// 队伍判交暂借整张物件表时，战斧精通新建的 24028 必须保留在旧物件之后且只发布一次。
#[test]
fn battle_axe_hit_restores_created_objects() -> Result<()> {
    let a = archive()?;
    let (_, chr) = Document::for_job(&a, 4)?;
    let mut p = actor(&a, 0, false, &[[83, 5]])?;
    p.change_weapon(&a, &chr, 4)?;
    mastery_attack(&mut p);
    let mut expected = Vec::new();
    let mut sent = Vec::new();
    for _ in 0..2 {
        let previous = std::mem::take(&mut p.objects.instances);
        p.body_hit_callback(
            HitCallback::Attacker,
            TARGET,
            [410, 300, 0],
            CollisionBox::from_bounds([400, 298, 20, 20, 4, 50]),
            false,
            None,
            true,
        )?;
        assert_eq!(p.objects.instances.len(), 1);
        let created = &p.objects.instances[0];
        assert_eq!(created.definition.index, 24028);
        assert!(!expected.contains(&created.id));
        expected.push(created.id);
        p.objects.restore_hit_instances(previous);
        assert_eq!(p.objects.instances.iter().map(|o| o.id).collect::<Vec<_>>(), expected);
        p.objects.publish_creations(1, &mut sent)?;
        assert_eq!(sent.len(), expected.len());
    }
    p.objects.publish_creations(1, &mut sent)?;
    assert_eq!(sent.len(), 2);
    Ok(())
}

/// 75B280、75E7C0 从实际攻击分派到 4FA3A0 与 4FAF50，两端都要加载相同原版动作。
#[test]
fn scythe_and_axe_callbacks() -> Result<()> {
    let a = archive()?;
    let (_, chr) = Document::for_job(&a, 4)?;
    let skills = [[82, 4], [83, 5]];
    let mut p = actor(&a, 0, false, &skills)?;
    let mut peer = actor(&a, 0, true, &skills)?;
    let pos = [410, 300, 0];
    let bounds = CollisionBox::from_bounds([400, 298, 20, 20, 4, 50]);
    let event = HpDamagePacket {
        attacker: OWNER,
        target: TARGET,
        contact_x_bits: 400f32.to_bits(),
        contact_remaining: [298, 20, 20, 4, 50],
        damage: 200,
        applied: 200,
        hp: 800,
        critical: true,
        additional: 0,
        response: 0,
    };
    for kind in 0..5 {
        for person in [&mut p, &mut peer] {
            person.change_weapon(&a, &chr, kind)?;
            mastery_attack(person);
            person.body_hit_callback(
                HitCallback::Attacker,
                TARGET,
                pos,
                bounds,
                true,
                None,
                true,
            )?;
            person.body_critical_report(
                &HpDamagePacket {
                    critical: false,
                    ..event
                },
                pos,
            )?;
            person.body_critical_report(
                &HpDamagePacket {
                    attacker: [7, 7],
                    ..event
                },
                pos,
            )?;
            assert!(person.objects.instances.is_empty());
            person.runtime.resources.motions.attack.hit_attack_type = 0;
            person.body_hit_callback(
                HitCallback::Attacker,
                TARGET,
                pos,
                bounds,
                false,
                None,
                true,
            )?;
            person.body_critical_report(&event, pos)?;
            assert!(person.objects.instances.is_empty());
            person.runtime.resources.motions.attack.hit_attack_type = 1;
            person.body_hit_callback(
                HitCallback::Attacker,
                TARGET,
                pos,
                bounds,
                false,
                None,
                true,
            )?;
            assert_eq!(
                person.objects.instances.len(),
                usize::from(kind == 4 && person.runtime.controlling)
            );
            person.body_critical_report(&event, pos)?;
        }
        assert!(peer.objects.instances.is_empty());
        if kind < 3 {
            assert!(p.objects.instances.is_empty());
            continue;
        }
        let mut sent = Vec::new();
        p.objects.publish_creations(1, &mut sent)?;
        assert_eq!(sent.len(), 1);
        p.objects.publish_creations(1, &mut sent)?;
        assert_eq!(sent.len(), 1);
        if kind == 3 {
            accept::<14>(&mut peer, &sent[0].body)?;
        } else {
            accept::<6>(&mut peer, &sent[0].body)?;
        }
        for person in [&mut p, &mut peer] {
            let skill = &person.runtime.skills.skills[&if kind == 3 { 82 } else { 83 }];
            let obj = &mut person.objects.instances[0];
            assert_eq!(obj.position(), bounds.center());
            assert_eq!(obj.definition.index, if kind == 3 { 24027 } else { 24028 });
            assert!(obj.attack_enabled);
            assert!(obj.native_contact_only());
            assert!(obj.accepts_native_contact(Key::Monster(TARGET)));
            assert!(!obj.accepts_native_contact(Key::Monster(OWNER)));
            assert!(obj.attack_boxes().is_empty());
            let atk = obj.attack.as_ref().unwrap();
            assert_eq!(
                atk.hit_scale,
                skill.level_data(0, skill.level, None) as f32 * 0.01
            );
            assert_eq!(
                (atk.push_aside, atk.lift_up, atk.knuck_back),
                (-213, 155, 19)
            );
            if kind == 3 {
                assert_eq!(atk.active_status[0].status, 11);
                assert_eq!(
                    atk.active_status[0].level,
                    skill.level_data(3, skill.level, None)
                );
                assert_eq!(
                    atk.active_status[0].duration,
                    skill.level_data(4, skill.level, None)
                );
                assert_eq!(
                    atk.active_status[0].parameters,
                    [skill.level_data(5, skill.level, None)]
                );
                assert_eq!(
                    obj.attached[0].clock.rotation,
                    obj.animation.as_ref().unwrap().rotation
                );
            } else {
                assert_eq!(atk.damage_bonus, skill.attack_percent(3, None) - 100);
            }
            let key = Key::Monster(TARGET);
            assert!(obj.take_native_contact_for(Key::Monster(OWNER)).is_none());
            assert_eq!(obj.has_native_contact_for(key), person.runtime.controlling);
            if person.runtime.controlling {
                let (contact, flags) = obj.take_native_contact_for(key).unwrap();
                assert_eq!(flags, [0, 1]);
                assert_eq!(contact.center(), bounds.center());
                assert!(obj.take_native_contact_for(key).is_none());
                obj.finish_native_contact_attempt()?;
            } else {
                let (contact_x_bits, contact_remaining) =
                    crate::combat::hit_dispatch::quantize_hit_contact(CollisionBox {
                        origin: bounds.center().map(|v| v as f32),
                        size: [0.; 3],
                    });
                let packet = dnf_protocol::peer::HitPacket {
                    attacker: obj.local_identity(),
                    target: TARGET,
                    contact_x_bits,
                    contact_remaining,
                    random_seed: 123,
                    stuck: false,
                };
                let mut altered = packet.clone();
                altered.contact_remaining[4] = 1;
                assert!(!obj.accept_character_contact(&altered));
                assert!(obj.accept_character_contact(&packet));
                assert!(!obj.accept_character_contact(&packet));
            }
            assert!(!obj.dead);
            let end = obj.animation.as_ref().unwrap().clip.duration_ms() + 2;
            obj.update(1, person.runtime.position(), true)?;
            obj.update(end, person.runtime.position(), true)?;
            assert!(
                obj.dead || obj.stopping() || obj.animation.as_ref().is_some_and(|a| a.finished)
            );
            person.leave_room_objects(end)?;
            person.objects.reset_with_followers(OWNER, [300, 300]);
            person
                .objects
                .install_scene(OWNER, !person.runtime.controlling, [].into());
            assert!(person.objects.instances.is_empty());
        }
    }
    Ok(())
}

/// 779855 取 S0 的技能修正与 6A83B0 三类受体，共用主体的前冲、跳跃与普通攻击。
#[test]
fn force_target_categories() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 3, false, &[[67, 1], [30, 1]])?;
    p.skill_environment.modifier.slots[9]
        .appendage
        .push(SkillModification {
            job: 4,
            skill: 67,
            index: 0,
            operation: 0,
            amount: 3,
            source: SkillDataSource::StaticData,
            mode: 3,
        });
    for state in [
        CharacterState::NormalAttack,
        CharacterState::JumpAttack,
        CharacterState::DashAttack,
        CharacterState::Standing,
        CharacterState::for_job(super::super::PriestState::HolyCounter),
    ] {
        p.runtime.action.state = state;
        let rate = if state == CharacterState::Standing {
            1.
        } else if state == CharacterState::for_job(super::super::PriestState::HolyCounter) {
            p.runtime.skills.skills[&30].static_data(2, None) as f32 * 0.01
        } else {
            1.08
        };
        for (categories, bonus) in [
            (&[7][..], true),
            (&[8], true),
            (&[9], true),
            (&[7, 8, 9], true),
            (&[0, 6, 10], false),
        ] {
            let mut attack = p.runtime.resources.motions.attack.clone();
            let before = attack.damage_rate_percent;
            p.priest_category_attack(&mut attack, categories);
            assert!(
                (attack.damage_rate_percent - before * if bonus { rate } else { 1. }).abs()
                    < 0.0001
            );
            assert_eq!(
                p.runtime.resources.motions.attack.damage_rate_percent,
                before
            );
        }
    }
    Ok(())
}

/// 用已登记 EQU 验证第九槽空缺、武器损坏和换装。附加等级先重算，再按 5C11D0 安装 ATK。
#[test]
fn equipped_types_and_empty_slot() -> Result<()> {
    use crate::character::{character_entry::SkillLevelAdjustment, equipment::EquipmentRules};
    use dnf_protocol::player::EquippedItem;
    let a = archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, chr) = Document::for_job(&a, 4)?;
    let mut p = actor(&a, 0, false, &[])?;
    p.install_skills_with_equipment(
        &a,
        &[[67, 1], [82, 2], [83, 1], [89, 2]],
        &[
            SkillLevelAdjustment {
                job: 4,
                skill: 82,
                amount: 1,
            },
            SkillLevelAdjustment {
                job: 4,
                skill: 83,
                amount: 2,
            },
        ],
    )?;
    for kind in 0..5 {
        let (&id, _) = catalog
            .0
            .iter()
            .find(|(_, v)| {
                v.slot == 9
                    && v.jobs.iter().any(|s| s == "[priest]")
                    && v.max_durability.is_some_and(|n| n > 0)
                    && v.parameters.as_ref().and_then(|a| a.sub_type) == Some(kind)
            })
            .context("没有找到该圣职者武器")?;
        for durability in [1, 0] {
            let item = EquippedItem {
                slot: 9,
                id,
                additional: 0,
                attribute: 0,
                durability,
                look: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            };
            let mut bonuses = rules.collect(&a, &catalog, 4, &[item])?;
            p.change_weapon(&a, &chr, bonuses.weapon_index()?)?;
            bonuses.refresh_mastery(&mut p)?;
            bonuses.install_attacks(&mut p.runtime.resources);
            assert_eq!(p.getWeaponSubType(), kind);
            let mut attack = crate::attack::AttackInfo::default();
            let mastery = p.runtime.resources.weapon_mastery;
            mastery.install(&mut attack);
            assert_eq!((attack.critical_hit, attack.stuck), (0., 0.));
            attack.weapon_damage_apply = true;
            mastery.install(&mut attack);
            let expected = |skill: i32| {
                let s = &p.runtime.skills.skills[&skill];
                assert_eq!(s.level, 3);
                s.level_data(1, s.level, None) as f32 * 0.1
            };
            assert_eq!(
                attack.critical_hit,
                if durability > 0 && kind == 3 {
                    expected(82)
                } else {
                    0.
                }
            );
            assert_eq!(
                attack.stuck,
                if durability > 0 && kind == 4 {
                    -expected(83)
                } else {
                    0.
                }
            );
        }
    }
    let mut empty = rules.collect(&a, &catalog, 4, &[])?;
    assert_eq!(empty.weapon_id, dnf_protocol::default_weapon(4)?);
    p.change_weapon(&a, &chr, empty.weapon_index()?)?;
    empty.refresh_mastery(&mut p)?;
    empty.install_attacks(&mut p.runtime.resources);
    assert_eq!(p.weapon(), WeaponSubType::Priest(PriestWeapon::Cross));
    assert_eq!(p.runtime.resources.weapon_mastery, Default::default());
    assert!(force_active(&p.runtime));
    Ok(())
}

/// 本体连段的 76C708 跨段保留首次参数，特殊攻击不应进入 67 的加成入口。
#[test]
fn normal_skill_argument() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 4, true, &[[67, 1]])?;
    state(&mut p, CharacterState::NormalAttack, &[0, 1])?;
    assert!(!force_active(&p.runtime));
    state(&mut p, CharacterState::NormalAttack, &[1])?;
    assert!(!force_active(&p.runtime));
    let mut atk = p.runtime.resources.motions.attack.clone();
    let rate = atk.damage_rate_percent;
    p.priest_category_attack(&mut atk, &[7]);
    assert_eq!(atk.damage_rate_percent, rate);
    state(&mut p, CharacterState::Standing, &[])?;
    state(&mut p, CharacterState::NormalAttack, &[0, -1])?;
    assert!(force_active(&p.runtime));
    Ok(())
}

/// 使用同一水平输入采样，首次越过阈值帧才移步，停顿不触发，之后改变输入也不再重新取样。
#[test]
fn force_step_directions() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1, false, &[[67, 1]])?;
    use MovementDirection::{Left, Right, Stopped};
    for (input, speed, acceleration) in [(Stopped, 100, -300), (Right, 270, -900), (Left, 0, 0)] {
        p.runtime.resources.facing = Right;
        state(&mut p, CharacterState::NormalAttack, &[0])?;
        let m = &mut p.priest_actions.exorcist_mastery;
        let r = &mut p.runtime;
        let now = r.resources.now_ms;
        r.resources.input_directions[0] = input;
        r.resources.motions.seek_frame(2, now)?;
        r.resources.motions.advance(now)?;
        assert_eq!(r.resources.motions.motion_snapshot().unwrap().frame, 2);
        m.update(r)?;
        assert!(!m.stepped);
        r.resources.motions.seek_frame(3, now)?;
        r.resources.motions.advance(now)?;
        assert_eq!(r.resources.motions.motion_snapshot().unwrap().frame, 3);
        r.movement.pause_kind = PauseKind::Full;
        m.update(r)?;
        assert!(!m.stepped);
        r.movement.pause_kind = PauseKind::None;
        m.update(r)?;
        assert!(m.stepped);
        r.resources.input_directions[0] = Left;
        m.update(r)?;
        let axis = r.movement.axes[0].parameters;
        assert_eq!(
            (axis.straight_speed, axis.acceleration),
            (speed, acceleration)
        );
        assert_eq!(r.resources.motions.object_damage_type(), Some(1));
        state(&mut p, CharacterState::Standing, &[])?;
        assert_eq!(p.runtime.resources.motions.object_damage_type(), None);
    }
    Ok(())
}

/// 原始 13 的目标和接触框分别校验。普通伤害、跨房旧消息和非本体消息不能拿来触发镰刀暴击。
#[test]
fn scythe_pending_report() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 3, false, &[[67, 1], [82, 2]])?;
    state(&mut p, CharacterState::NormalAttack, &[0])?;
    mastery_attack(&mut p);
    let pos = [320, 300, 0];
    let bounds = CollisionBox::from_bounds([320, 300, 30, 2, 5, 19]);
    let (contact_x_bits, contact_remaining) =
        crate::combat::hit_dispatch::quantize_hit_contact(bounds);
    let event = HpDamagePacket {
        attacker: OWNER,
        target: TARGET,
        contact_x_bits,
        contact_remaining,
        damage: 100,
        applied: 100,
        hp: 60,
        critical: true,
        additional: 0,
        response: 0,
    };
    p.body_hit_callback(
        HitCallback::Attacker,
        TARGET,
        pos,
        bounds,
        false,
        None,
        false,
    )?;
    p.receive_priest_damage(
        &HpDamagePacket {
            contact_x_bits: 0,
            ..event
        },
        pos,
    )?;
    p.receive_priest_damage(
        &HpDamagePacket {
            target: [0x111, 3],
            ..event
        },
        pos,
    )?;
    assert_eq!(p.priest_actions.exorcist_mastery.pending.len(), 1);
    p.receive_priest_damage(
        &HpDamagePacket {
            critical: false,
            ..event
        },
        pos,
    )?;
    p.receive_priest_damage(&event, pos)?;
    assert!(p.objects.instances.is_empty());
    p.body_hit_callback(
        HitCallback::Attacker,
        TARGET,
        pos,
        bounds,
        false,
        None,
        false,
    )?;
    p.leave_room_objects(0)?;
    p.receive_priest_damage(&event, pos)?;
    assert!(p.priest_actions.exorcist_mastery.pending.is_empty() && p.objects.instances.is_empty());
    Ok(())
}
