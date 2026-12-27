//! 元素师的原施法向量、真实快捷键和指令、移动蓄力、换装及清理。
use crate::{
    character::{
        StateRequest,
        equipment::{ArmorChange, EquipmentRules},
        equipment_effects::StatusProjection,
        input::LogicalKey,
        state::{CastingPhase, CharacterState},
    },
    combat::character_hit::HitCharacter,
    jobs::player::PlayerCharacter,
};
use anyhow::{Context, Result};
use dnf_protocol::player::EquippedItem;
use dnf_pvf::Archive;

/// 使用同版本原归档，避免给测试施法者手填速度和技能表。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}
/// 角色保持真实元素师成长类型，技能点表由各用例指定。
fn actor(a: &Archive, levels: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [300., 230., 0.], 2, 0, 60, 1)?;
    p.install_skills(a, levels)?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    p.runtime.network_identity = Some([0x111, 7]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    Ok(p)
}
/// 从正式 05 接收入口重放，接收方与本地调用相同派生处理。
fn enter(p: &mut PlayerCharacter, state: CharacterState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    })
}
/// 将学习的目标技能移入快捷栏首格。
fn shortcut(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    let entries = &mut p.runtime.skill_input.entries;
    let slot = entries
        .iter()
        .position(|s| *s == Some(id))
        .context("missing learned skill")?;
    entries.swap(0, slot);
    Ok(())
}
/// 对照执行入口只向原 EXE 提供同版的等级表、控制权和按键状态。
fn evidence() -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(include_bytes!(
        "../../../../../docs/pvf-script/evidence/elementalist-exe.json"
    ))?)
}

/// 每个主动技能使用真实按键产生向量，和相同技能的原 7407DD 输出逐项比较，准备时间由角色本次表提供。
#[test]
fn elementalist_cast_vectors() -> Result<()> {
    let a = archive()?;
    let evidence = evidence()?;
    let mut tested = 0;
    for row in evidence["casts"].as_array().unwrap() {
        if row["level"] != 1 || row["prepare"] != 431 {
            continue;
        }
        let id = row["skill"].as_i64().unwrap() as i32;
        let mut p = actor(&a, &[[id as u8, 1]])?;
        shortcut(&mut p, id)?;
        let mut device = crate::input::BindingInputContext::default();
        device
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], true);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut device, &mut p.runtime, true);
        p.update(10, &held, None)?;
        let request = p
            .runtime
            .pending_request()
            .with_context(|| format!("no skill {id}"))?;
        let mut expected: Vec<i32> = serde_json::from_value(row["output"]["arguments"].clone())?;
        expected[3] = p.runtime.skills.skills[&id].casting_time(&mut p.skill_environment);
        assert_eq!(request.state, CharacterState::Casting);
        assert_eq!(request.arguments, expected, "skill {id}");
        p.apply_local_notifications()
            .with_context(|| format!("cast {id}"))?;
        assert_eq!(p.runtime.casting.unwrap().skill, id);
        if expected.len() == 12 {
            assert!(!p.runtime.skills.skills[&id].is_in_cool_time(10));
            enter(&mut p, CharacterState::Knockback, vec![4, 100, 0, 0, 1000])?;
            assert!(
                p.runtime.skills.skills[&id].is_in_cool_time(10),
                "interrupt {id}"
            );
        }
        p.leave_room_objects(10)?;
        assert!(p.runtime.casting.is_none());
        assert!(p.runtime.cursor_effects().next().is_none());
        assert!(!p.effects.animations.iter().any(|e| e.attached));
        tested += 1;
    }
    assert_eq!(tested, 9);
    Ok(())
}

/// 指令末键、快捷键在准备期结束前松开与满蓄后松开，并覆盖跨状态的实际停顿。
#[test]
fn elementalist_mobile_charge_inputs() -> Result<()> {
    let a = archive()?;
    for command in [true, false] {
        for early in [true, false] {
            let mut p = actor(&a, &[[19, 10], [26, 1], [38, 1]])?;
            shortcut(&mut p, 26)?;
            let b = &p.skill_environment.bindings;
            let right = b.keys[&(LogicalKey::Right as i32)].key;
            let down = b.keys[&(LogicalKey::Down as i32)].key;
            let key = if command {
                b.keys[&(LogicalKey::Skill as i32)].key
            } else {
                b.shortcuts[0]
            };
            let mut dev = crate::input::BindingInputContext::default();
            let mut mobile = false;
            let mut full = false;
            let mut released = false;
            let mut started = 0;
            for now in (10..=3000).step_by(10) {
                dev.primary.set_key(
                    right,
                    command && matches!(now, 10 | 50) || !early && now >= 900,
                );
                dev.primary.set_key(down, command && now == 30);
                dev.primary
                    .set_key(key, now >= 70 && now < if early { 80 } else { 2150 });
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut dev, &mut p.runtime, true);
                p.update(now, &held, None)?;
                if let Some(q) = p.runtime.pending_request()
                    && q.state == CharacterState::Casting
                {
                    if q.arguments[0] == 0 {
                        started = now;
                    } else {
                        if early {
                            assert!((0..10).contains(&q.arguments[1]));
                        } else {
                            assert_eq!(q.arguments[1], now - started - 800 - 100);
                        }
                        released = true;
                    }
                }
                p.apply_local_notifications()?;
                if now == 70 {
                    assert_eq!(
                        p.runtime.casting.context("no Void")?.skill,
                        26,
                        "command {command}"
                    );
                }
                if released {
                    break;
                }
                if !early && now == 1000 {
                    p.runtime.pause_for_hit(100)?;
                }
                if !early && now >= 1000 && p.runtime.action.state == CharacterState::Standing {
                    mobile = true;
                    assert_eq!(p.runtime.movement.rate_multipliers[0], 0.2);
                    assert_eq!(p.modify_damage_percent(79), 126);
                    assert!(!p.runtime.skills.skills[&26].enabled_for_state);
                    if p.skill_hold(26).unwrap().progress >= 1. {
                        full = true;
                    }
                }
            }
            assert!(released, "{early} {command}");
            assert_eq!((mobile, full), (!early, !early));
            assert_eq!(p.runtime.casting.unwrap().phase, CastingPhase::Casting);
            assert_eq!(p.modify_damage_percent(79), 79);
            assert!(p.runtime.skills.skills[&26].is_in_cool_time(p.runtime.resources.now_ms));
            assert_eq!(
                p.objects
                    .instances
                    .iter()
                    .filter(|o| o.definition.index == 23012)
                    .count(),
                1
            );
            assert!(!p.effects.animations.iter().any(|e| e.attached));
        }
    }
    Ok(())
}

/// 接收端跨越站立和跑步不丢失额外蓄力，也不自行创建发射物。换房清理不留下前房光标或附层。
#[test]
fn elementalist_peer_charge_and_room() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, &[[26, 1], [38, 2]])?;
    p.runtime.controlling = false;
    for release in [true, false] {
        let start = p.runtime.resources.now_ms;
        enter(
            &mut p,
            CharacterState::Casting,
            vec![0, 0, 26, 800, 700, 1, 4, 4, 1000, 1000, -1, 1000],
        )?;
        for (dt, state) in [
            (800, CharacterState::Standing),
            (1100, CharacterState::Running),
            (1500, CharacterState::Standing),
        ] {
            p.update(start + dt, &Default::default(), None)?;
            enter(&mut p, state, vec![])?;
            assert_eq!(p.modify_damage_percent(79), 123);
            assert!((p.skill_hold(26).unwrap().progress - (dt - 800) as f32 / 1000.).abs() < 0.001);
        }
        p.update(start + 1900, &Default::default(), None)?;
        assert!(p.skill_hold(26).unwrap().progress >= 1.);
        if release {
            enter(&mut p, CharacterState::Casting, vec![1, 1100])?;
        }
        p.leave_room_objects(start + 1900)?;
        assert!(p.runtime.casting.is_none());
        assert!(p.objects.instances.is_empty());
        assert!(!p.effects.animations.iter().any(|e| e.attached));
    }
    Ok(())
}

/// 与 test_missile_columns 的隔离端点相同，用真实修正链检验 05 出手、15h 接收和满蓄边界。
#[test]
fn mage_missile_modified_columns() -> Result<()> {
    use crate::skill::{
        SkillDataSource::{LevelInfo, StaticData},
        SkillModification,
    };
    use dnf_protocol::peer::PassiveObjectPacket;
    let a = archive()?;
    let mut local = actor(&a, &[[11, 1]])?;
    let mut remote = actor(&a, &[[11, 1]])?;
    remote.runtime.controlling = false;
    for p in [&mut local, &mut remote] {
        p.objects
            .install_scene([0x111, 7], !p.runtime.controlling, [].into());
        for (source, index, amount) in [
            (LevelInfo, 1, 28),
            (LevelInfo, 3, 200),
            (LevelInfo, 5, 26),
            (StaticData, 3, 1000),
            (StaticData, 5, 7),
        ] {
            p.skill_environment.modifier.slots[9]
                .equipment
                .push(SkillModification {
                    job: 3,
                    skill: 11,
                    mode: 14,
                    operation: 0,
                    source,
                    index,
                    amount,
                });
        }
    }
    for (fraction, life, bonus, fixed, pierce) in [
        (0, 700, -28, 65, 70),
        (500, 800, -14, 78, 70),
        (999, 899, -1, 90, 70),
        (1000, 900, 0, 91, 77),
    ] {
        for p in [&mut local, &mut remote] {
            enter(
                p,
                CharacterState::Casting,
                vec![0, 0, 11, 420, 300, 0, 4, 4, 1000, 1000, -1, 1000],
            )?;
            enter(p, CharacterState::Casting, vec![1, fraction])?;
        }
        let mut sent = Vec::new();
        local.objects.publish_creations(0, &mut sent)?;
        let packet =
            PassiveObjectPacket::decode_body(&sent.first().context("missing missile")?.body)?;
        assert_eq!((packet.motion.life, packet.parameter), (life, bonus));
        assert_eq!(packet.data, [fixed, 0, 0, 0, pierce]);
        let mut bad = packet.clone();
        bad.motion.life = if fraction == 0 { 900 } else { 700 };
        assert!(remote.receive_passive(bad).is_err());
        remote.receive_passive(packet.clone())?;
        assert!(remote.receive_passive(packet).is_err());
        for p in [&mut local, &mut remote] {
            enter(p, CharacterState::Standing, vec![])?;
        }
    }
    Ok(())
}

/// 跨房时卸掉仍在第七帧蓄力的落花掌。旧场景未到达的草人不能在新房间补建。
#[test]
fn mage_room_actions_and_decoy() -> Result<()> {
    use super::MageState;
    use dnf_protocol::peer::StationaryObjectPacket;
    let a = archive()?;
    let mut p = actor(&a, &[[14, 1], [3, 10]])?;
    p.runtime.controlling = false;
    enter(
        &mut p,
        CharacterState::for_job(MageState::HandStrike),
        vec![0, 14],
    )?;
    for now in (10..=950).step_by(10) {
        p.update(now, &Default::default(), None)?;
    }
    assert_eq!(p.skill_hold(14).unwrap().progress, 1.);
    p.leave_room_objects(950)?;
    p.place_in_scene(1, 950, [300, 230])?;
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(!p.skill_hold(14).unwrap().active);
    assert!(!p.effects.animations.iter().any(|e| e.attached));
    let mut owner = actor(&a, &[[3, 10]])?;
    let state = CharacterState::for_job(MageState::WarpOnDamage);
    let args = vec![3, 300, 230, 500, 550, 10];
    enter(&mut owner, state, args.clone())?;
    let mut messages = vec![];
    owner.objects.publish_creations(0, &mut messages)?;
    let packet = StationaryObjectPacket::<0>::decode_body(&messages[0].body)?;
    p.runtime.resources.facing = owner.runtime.resources.facing;
    enter(&mut p, state, args.clone())?;
    p.leave_room_objects(950)?;
    p.place_in_scene(2, 950, [300, 230])?;
    assert!(!p.receive_mage_stationary(packet.clone(), 0, 950)?);
    assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
    enter(&mut p, state, args)?;
    assert!(p.receive_mage_stationary(packet.clone(), 0, 950)?);
    assert!(!p.receive_mage_stationary(packet, 0, 950)?);
    Ok(())
}

/// 五件原 EQU 验证相同施法所用的技能等级、武器 MP/CD 表、准备动作速度和四系精通去重。
#[test]
fn elementalist_weapons_mastery() -> Result<()> {
    let a = archive()?;
    let costs: Vec<[i32; 5]> = serde_json::from_value(evidence()?["costs"].clone())?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 3)?;
    let levels = [
        [19, 10],
        [26, 1],
        [27, 1],
        [31, 1],
        [55, 1],
        [56, 1],
        [57, 1],
        [58, 1],
        [59, 1],
        [61, 10],
        [62, 10],
        [63, 10],
        [64, 10],
        [74, 1],
        [107, 1],
    ];
    let mut p = actor(&a, &levels)?;
    let base = p.runtime.attributes.clone();
    for (kind, id) in [33023, 33324, 33622, 33925, 34236].into_iter().enumerate() {
        let mut b = rules.collect(
            &a,
            &catalog,
            3,
            &[EquippedItem {
                slot: 9,
                id,
                additional: 0,
                attribute: 0,
                durability: 1,
                look: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            }],
        )?;
        b.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &levels, &b.common.skills)?;
        b.refresh_mastery(&mut p)?;
        let mut attrs = base.clone();
        b.apply(&mut attrs)?;
        p.change_weapon(&a, &doc, b.weapon_index()?)?;
        b.install_attacks(&mut p.runtime.resources);
        b.install_wear(&mut p.runtime, &doc)?;
        let before = attrs.action_speed("[cast speed]")?;
        StatusProjection::default().sync(
            &mut attrs,
            p.runtime.common_skills.changes().cloned().collect(),
        )?;
        assert_eq!(attrs.action_speed("[cast speed]")?, before + 250);
        p.apply_growth_attributes(attrs)?;
        assert_eq!(p.weapon_sub_type(), kind as i32);
        for &[skill, _, command, mp, cool] in costs.iter().filter(|v| v[1] == kind as i32) {
            let s = p.runtime.skills.skills.get_mut(&skill).unwrap();
            let mut owner = p.skill_environment.owner();
            s.command_advantage = command != 0;
            assert_eq!(
                s.mp_cost(-1, Some(&mut owner))?,
                mp,
                "MP {skill} {id} {command}"
            );
            assert_eq!(
                s.cool_time(-1, Some(&mut owner))?,
                cool,
                "CD {skill} {id} {command}"
            );
            s.command_advantage = false;
        }
        enter(
            &mut p,
            CharacterState::Casting,
            vec![0, 0, 26, 800, 700, 1, 4, 4, 1000, 1000, -1, 1000],
        )?;
        assert_eq!(
            p.runtime.movement.animation_rate,
            p.runtime.attributes.action_speed("[cast speed]")?
        );
        enter(&mut p, CharacterState::Casting, vec![1, 800])?;
        let s = &p.runtime.skills.skills[&26];
        assert_eq!(
            s.cool_time_duration_ms,
            s.cool_time(-1, Some(&mut p.skill_environment.owner()))?
        );
        enter(&mut p, CharacterState::Standing, vec![])?;
    }
    p.install_skills(&a, &[[26, 1]])?;
    assert_eq!(p.runtime.skills.skills[&26].mp_cost_rate, 1.);
    assert!(
        !p.runtime
            .common_skills
            .changes()
            .any(|s| matches!(s.kind, 12 | 20..=23))
    );
    let fields = dnf_pvf::equipment::ItemFields::parse(
        &a.read("equipment/character/common/jacket/cloth/sht_ragcloth.equ")?,
    )?;
    let (selected, stats) =
        ArmorChange::for_item(&a, 3, 11, &fields, 0, |id| matches!(id, 107 | 187))?.unwrap();
    assert_eq!(selected, Some(107));
    assert!(stats.magic_critical > 0. && stats.cast > 0.);
    Ok(())
}
/// 74E3FC 和 74E4D1 在准备时按次序记录两次截断。增益结束不会改变已经记录的额外时长。
#[test]
fn elementalist_charge_limits() -> Result<()> {
    let a = archive()?;
    let rows: Vec<[i32; 4]> = serde_json::from_value(evidence()?["charge_limits"].clone())?;
    for show in [0, 1, 10] {
        for memory in [0, 1, 10] {
            let mut levels = vec![[26, 1]];
            if show > 0 {
                levels.push([2, show]);
            }
            if memory > 0 {
                levels.push([19, memory]);
            }
            let mut p = actor(&a, &levels)?;
            if show > 0 {
                enter(&mut p, CharacterState::Buff, vec![2])?;
                enter(&mut p, CharacterState::Standing, vec![])?;
            }
            for &[_, _, base, limit] in rows
                .iter()
                .filter(|v| v[0] == i32::from(show) && v[1] == i32::from(memory))
            {
                enter(
                    &mut p,
                    CharacterState::Casting,
                    vec![0, 0, 26, 800, 700, 1, 4, 4, 1000, 1000, -1, base],
                )?;
                let prep = 800000 / p.runtime.movement.animation_rate;
                let start = p.runtime.resources.now_ms;
                p.runtime.controlling = false;
                p.update(start + prep + limit - 1, &Default::default(), None)?;
                assert!(
                    p.skill_hold(26).unwrap().progress < 1.,
                    "{show} {memory} {base}"
                );
                p.update(start + prep + limit, &Default::default(), None)?;
                assert_eq!(
                    p.skill_hold(26).unwrap().progress,
                    1.,
                    "{show} {memory} {base}"
                );
                enter(&mut p, CharacterState::Standing, vec![])?;
            }
        }
    }
    Ok(())
}

/// 准备时按方向移动光标，松手坐标由 23023 独立持有。接收端不得从自身位置再创建一次。
#[test]
fn elementalist_flame_target() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, &[[57, 1], [61, 10]])?;
    let mut peer = actor(&a, &[[57, 1], [61, 10]])?;
    peer.runtime.controlling = false;
    for member in [&mut p, &mut peer] {
        enter(
            member,
            CharacterState::Casting,
            vec![0, 0, 57, 700, 600, 1, 4, 4],
        )?;
    }
    let start = p.runtime.cursor_position().unwrap();
    assert!(peer.runtime.cursor_position().is_none());
    let mut dev = crate::input::BindingInputContext::default();
    dev.primary.set_key(
        p.skill_environment.bindings.keys[&(LogicalKey::Up as i32)].key,
        true,
    );
    for now in (20..=600).step_by(20) {
        let held = p
            .skill_environment
            .bindings
            .sample(&mut dev, &mut p.runtime, true);
        p.update(now, &held, None)?;
    }
    let target = p.runtime.cursor_position().unwrap();
    assert!(target[1] < start[1]);
    for member in [&mut p, &mut peer] {
        enter(member, CharacterState::Casting, vec![1])?;
        assert!(member.runtime.cursor_position().is_none());
    }
    assert!(peer.objects.instances.is_empty());
    let o = p
        .objects
        .instances
        .iter()
        .find(|o| o.definition.index == 23023)
        .unwrap();
    assert_eq!(o.position(), [target[0], target[1], 0]);
    for now in (620..=6000).step_by(20) {
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        p.advance_particles(&a)?;
    }
    assert!(p.runtime.cursor_effects().next().is_none());
    assert!(
        p.objects.instances.is_empty()
            && p.objects.effects.is_empty()
            && p.particles.particles.is_empty()
    );
    Ok(())
}
