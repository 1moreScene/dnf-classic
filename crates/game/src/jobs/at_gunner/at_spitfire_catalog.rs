//! 原始 CHR、技能列表和职业适用条件与实际学习、属性及取消入口交叉检查。
use super::CNAtGunner;
use crate::{
    character::{equipment::EquipmentRules, state::CharacterState},
    jobs::player::PlayerCharacter,
    skill::learning,
};
use anyhow::Result;
use dnf_protocol::{Character, player::EquippedItem, skill::SkillInfo};
use dnf_pvf::{Archive, character::Document, equipment::Catalog};
use serde_json::Value;

/// 与原始归档逐文件核对过的本地宽屏版本及独立 Python 读取结果。
fn source() -> Result<(Archive, Value)> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let matrix = serde_json::from_slice(include_bytes!(
        "../../../../../docs/pvf-script/evidence/at_spitfire_catalog.json"
    ))?;
    Ok((pvf, matrix))
}

/// 验证原第 5 组成长和第一次觉醒赠送，凯丽与阿尔伯特分别判断上限、等级、前置和 SP。
#[test]
fn at_spitfire_catalog_learning() -> Result<()> {
    let (pvf, matrix) = source()?;
    let (_, doc) = Document::for_job(&pvf, 5)?;
    let career = &doc.growtypes[&5];
    for (key, rows) in [
        ("initial", &doc.initial.as_ref().unwrap().skills),
        ("career", &career.attributes.skills),
        ("awakening", &career.awakenings[&1].awakening_skills),
    ] {
        let list = rows
            .as_ref()
            .unwrap()
            .iter()
            .map(|s| [s.skill, s.level])
            .collect::<Vec<_>>();
        assert_eq!(matrix["grants"][key], serde_json::to_value(list)?);
    }
    let mut actor = Character {
        slot: 0,
        name: String::new(),
        job: 5,
        growth: 4,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    for row in matrix["skills"].as_array().unwrap() {
        let id = row["id"].as_u64().unwrap() as u8;
        let table = learning::load(&pvf, actor.job, id)?;
        let normal = row["cap"].as_i64().unwrap() as i32;
        let awake = row["awake"].as_i64().unwrap() as i32;
        let stolen = row["group"] == "偷学";
        assert_eq!(
            learning::teacher_limit(&table, 4).unwrap_or(0),
            if stolen { 0 } else { normal },
            "id={id}"
        );
        assert_eq!(
            learning::teacher_limit(&table, 0x14).unwrap_or(0),
            if stolen { 0 } else { normal.max(awake) },
            "id={id}"
        );
        assert_eq!(
            learning::steal_limit(&table, 4),
            stolen.then_some(normal),
            "id={id}"
        );
        if row["group"] == "公共" {
            continue;
        }
        if stolen {
            assert!(learning::steal_offered(&pvf, actor.job, id)?);
        }
        if awake > 0 {
            for growth in [0, 1, 2, 3, 4, 0x11, 0x12, 0x13, 0x24] {
                actor.growth = growth;
                assert_eq!(learning::maximum(&table, id, &actor), Ok(0));
                assert_eq!(
                    learning::prepare(&table, id, &actor, &SkillInfo::default()),
                    Err(1250)
                );
            }
        }
        actor.growth = if awake > 0 { 0x14 } else { 4 };
        let cap = normal.max(awake);
        assert_eq!(learning::maximum(&table, id, &actor), Ok(cap));
        let mut info = SkillInfo {
            sp: 1000,
            ..Default::default()
        };
        let prereqs: Vec<[u8; 2]> = serde_json::from_value(row["prerequisites"].clone())?;
        assert_eq!(
            row["prerequisites"],
            serde_json::to_value(&table.learning.pre_required_skill)?
        );
        for (slot, [skill, level]) in prereqs.into_iter().enumerate() {
            info.skills.push([slot as u8, skill, level]);
        }
        let mut need = row["required"][0].as_u64().unwrap() as u8;
        let mut cost = row["price"][0].as_u64().unwrap() as u16;
        if let Some(percent) = row["discount"][4].as_u64() {
            cost = cost * (100 - percent as u16) / 100;
        }
        if stolen {
            need += row["steal"][3].as_u64().unwrap() as u8;
            // 91D180 的 x87 乘法读取单精度 0.01，最后再截断费用。
            cost =
                (f64::from(cost) * row["steal"][2].as_f64().unwrap() * f64::from(0.01f32)) as u16;
        }
        if need > 0 {
            actor.level = need - 1;
            assert_eq!(
                learning::prepare(&table, id, &actor, &info),
                Err(1250),
                "id={id}"
            );
        }
        actor.level = need.max(1);
        for n in 0..info.skills.len() {
            info.skills[n][2] -= 1;
            assert_eq!(
                learning::prepare(&table, id, &actor, &info),
                Err(13060),
                "id={id} prerequisite={n}"
            );
            info.skills[n][2] += 1;
        }
        if cost > 0 {
            info.sp = cost - 1;
            assert_eq!(
                learning::prepare(&table, id, &actor, &info),
                Err(770),
                "id={id}"
            );
        }
        info.sp = cost;
        let learned = learning::prepare(&table, id, &actor, &info).unwrap();
        assert_eq!((learned.sp, learned.id, learned.level), (0, id, 1));
        info.skills.push([learned.slot, learned.id, learned.level]);
        info.sp = 1000;
        if cap > 1 {
            let interval = row["interval"][0].as_u64().unwrap() as u8;
            actor.level = need + interval - 1;
            assert_eq!(learning::prepare(&table, id, &actor, &info), Err(1250));
            actor.level += 1;
            assert_eq!(
                learning::prepare(&table, id, &actor, &info).unwrap().level,
                2
            );
        }
        actor.level = 60;
        info.skills.last_mut().unwrap()[2] = cap as u8;
        assert_eq!(learning::prepare(&table, id, &actor, &info), Err(1250));
    }
    Ok(())
}

/// 正式 EQU 采集需要与背包槽一致的当前耐久。
fn worn(id: u32, slot: u8, durability: u16) -> EquippedItem {
    EquippedItem {
        slot,
        id,
        durability,
        look: id,
        additional: 0,
        attribute: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    }
}

/// 皮甲专精优先于 185，变更 SKL 仅影响其对应属性，重发技能和损坏防具不保留旧值。
#[test]
fn at_spitfire_catalog_mastery() -> Result<()> {
    let (pvf, _) = source()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let mut p = PlayerCharacter::load_job(&pvf, 5, [300., 300., 0.], 0, 0, 60, 4)?;
    for durability in [33, 0] {
        let mut gear = rules.collect(&pvf, &catalog, 5, &[worn(10465, 11, durability)])?;
        let mut stats = |passive: bool, change: i32| -> Result<[i32; 3]> {
            p.install_skills(
                &pvf,
                if passive {
                    &[[185, 1], [61, 1]]
                } else {
                    &[[185, 1]]
                },
            )?;
            if passive {
                p.runtime
                    .skills
                    .skills
                    .get_mut(&61)
                    .unwrap()
                    .data
                    .static_data[4] += change;
            }
            gear.refresh_mastery(&mut p)?;
            let mut attr = p.runtime.attributes.clone();
            gear.apply(&mut attr)?;
            Ok([
                attr.integer("[physical attack]")?,
                attr.integer("[magical attack]")?,
                attr.integer("[cast speed]")?,
            ])
        };
        let base = stats(false, 0)?;
        let full = stats(true, 0)?;
        let changed = stats(true, 100)?;
        if durability > 0 {
            assert_eq!([full[0] - base[0], full[1] - base[1]], [25, 25]);
            assert!(full[2] > base[2]);
            assert_eq!(changed, [full[0] + 30, full[1], full[2]]);
        } else {
            assert_eq!(full, base);
            assert_eq!(changed, base);
        }
        assert_eq!(stats(true, -100)?, full);
        assert_eq!(stats(false, 0)?, base);
    }
    Ok(())
}

/// 将原 EQU 穿脱后按本职表重算，有效等级带入真实 SKL，未学的其他觉醒不随装备自动掌握。
#[test]
fn at_spitfire_catalog_gear() -> Result<()> {
    let (pvf, matrix) = source()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let mut p = PlayerCharacter::load_job(&pvf, 5, [300., 300., 0.], 0, 0, 60, 4)?;
    let skills = [
        [31, 1],
        [38, 1],
        [53, 1],
        [57, 1],
        [58, 1],
        [98, 1],
        [99, 1],
    ];
    for item in matrix["equipment"].as_array().unwrap() {
        let levels: Vec<[u8; 2]> = serde_json::from_value(item["levels"].clone())?;
        if levels.is_empty() {
            continue;
        }
        let id = item["id"].as_u64().unwrap() as u32;
        let gear = rules.collect(&pvf, &catalog, 5, &[worn(id, 9, 1)])?;
        for adjustments in [&gear.common.skills[..], &[]] {
            p.install_skills_with_equipment(&pvf, &skills, adjustments)?;
            for [index, rank] in skills {
                let extra = levels
                    .iter()
                    .find(|row| row[0] == index)
                    .filter(|_| !adjustments.is_empty())
                    .map_or(0, |v| v[1]);
                let skill = &p.runtime.skills.skills[&i32::from(index)];
                assert_eq!(
                    skill.level,
                    i32::from(rank + extra),
                    "EQU {id}, skill {index}"
                );
                if extra > 0 {
                    assert_ne!(
                        crate::global::skill::GetLevelData(skill, 0, skill.level, None),
                        crate::global::skill::GetLevelData(skill, 0, 1, None),
                        "EQU {id}, skill {index}"
                    );
                }
            }
            for index in [96, 97, 100] {
                assert!(
                    p.runtime
                        .skills
                        .skills
                        .get(&index)
                        .is_none_or(|s| s.level == 0)
                );
            }
        }
    }
    Ok(())
}

/// 每次只安装一个强制被动，将全部候选技能的真实允许标记和原程序调用表逐项核对。
#[test]
fn at_spitfire_catalog_cancel() -> Result<()> {
    let (pvf, matrix) = source()?;
    let mut p = PlayerCharacter::load_job(&pvf, 5, [300., 300., 0.], 0, 0, 60, 4)?;
    let cancel = matrix["cancel"].as_object().unwrap();
    let active: Vec<i32> = cancel
        .values()
        .flat_map(|v| v.as_array().unwrap())
        .map(|v| v.as_i64().unwrap() as i32)
        .collect();
    for (id, actual) in cancel {
        let mut learned: Vec<[u8; 2]> = active.iter().map(|&i| [i as u8, 5]).collect();
        if id != "0" {
            learned.push([id.parse()?, 1]);
        }
        p.install_skills(&pvf, &learned)?;
        p.runtime.action.state = CharacterState::NormalAttack;
        p.runtime.refresh_availability(&CNAtGunner)?;
        let enabled: Vec<i32> = serde_json::from_value(actual.clone())?;
        for &index in &active {
            let skill = &p.runtime.skills.skills[&index];
            let expected = enabled.contains(&index);
            assert_eq!(
                skill.enabled_for_state, expected,
                "passive={id}, active={index}"
            );
            for &handle in &skill.command_bindings.commands {
                assert_eq!(p.runtime.checker.commands[handle].enabled, expected);
            }
        }
    }
    Ok(())
}

/// 在角色实际面板槽切换 82。被动没有普通指令，不应改动指令锁定标记。
fn toggle_support(p: &mut PlayerCharacter) -> Result<bool> {
    let slot = p
        .runtime
        .skill_input
        .entries
        .iter()
        .position(|v| *v == Some(82))
        .unwrap();
    let sealed = p
        .runtime
        .toggle_skill_command(slot.try_into()?, 82)?
        .unwrap();
    assert!(!p.runtime.skills.skills[&82].command_blocked);
    Ok(sealed)
}

/// 发送端读取原快捷栏按下沿，观察端仅接收实际发出的 05h 正文。
fn prepare_ammo(p: &mut PlayerCharacter, id: i32) -> Result<Vec<i32>> {
    use crate::input::BindingInputContext;
    use dnf_protocol::peer::{SET_STATE, SetStatePacket};
    let slot = p
        .runtime
        .skill_input
        .entries
        .iter()
        .position(|v| *v == Some(id))
        .unwrap();
    p.runtime.skill_input.entries.swap(0, slot);
    let mut input = BindingInputContext::default();
    input
        .primary
        .set_key(p.skill_environment.bindings.shortcuts[0], true);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut input, &mut p.runtime, true);
    p.update(1, &held, None)?;
    let mut messages = Vec::new();
    p.apply_notifications(Some(&mut messages))?;
    let mut states = messages.iter().filter(|msg| msg.opcode == SET_STATE);
    let state =
        SetStatePacket::decode_body(&states.next().expect("missing ammunition state").body)?;
    assert!(states.next().is_none());
    assert_eq!(state.state, 10);
    assert_eq!(state.arguments[2], id);
    Ok(state.arguments)
}

/// 两端使用相同的技能修正输入，故意令观察席的本地封印与施放者相反。
#[test]
fn at_spitfire_catalog_supply() -> Result<()> {
    use crate::character::StateRequest;
    let (pvf, _) = source()?;
    let receive = |p: &mut PlayerCharacter, args: Vec<i32>| {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: args,
            priority: 1,
            sent: true,
        })
    };
    for job in [5, 2] {
        for id in [1, 2, 30, 31, 38] {
            for sealed in [false, true] {
                let actor = |controlled: bool| -> Result<PlayerCharacter> {
                    let mut p =
                        PlayerCharacter::load_job(&pvf, job, [300., 300., 0.], 0, 0, 60, 4)?;
                    p.runtime.network_identity = Some([0x111, 7]);
                    p.runtime.controlling = controlled;
                    p.runtime.physics.locally_controlled = controlled;
                    p.install_skills(&pvf, &[[id as u8, 1], [49, 1], [82, 1]])?;
                    let skill = p.runtime.skills.skills.get_mut(&id).unwrap();
                    skill.data.static_data[1] += 7;
                    p.set_party_members([
                        ([0x111, 7], [300, 300, 0], i32::from(job)),
                        ([0x113, 9], [310, 300, 0], 3),
                        ([0x112, 8], [350, 300, 0], if job == 5 { 2 } else { 5 }),
                    ]);
                    p.update(0, &Default::default(), None)?;
                    if sealed == controlled {
                        assert!(toggle_support(&mut p)?);
                    }
                    Ok(p)
                };
                let mut host = actor(true)?;
                let mut peer = actor(false)?;
                let args = prepare_ammo(&mut host, id)?;
                let expected =
                    (!sealed).then(|| crate::global::skill::GetIntData(&host.runtime.skills.skills[&id], 1, None) / 2);
                assert_eq!(args.get(10).copied(), expected);
                assert_eq!(args.len(), if sealed { 10 } else { 11 });
                let mut bad = args.clone();
                if sealed {
                    bad.push(-1);
                } else {
                    bad[10] += 1;
                }
                assert!(receive(&mut peer, bad).is_err());
                receive(&mut peer, args)?;
                for p in [&mut host, &mut peer] {
                    assert_eq!(p.runtime.casting.unwrap().target_range, expected);
                    // 施放中改变封印只影响下一次准备。
                    toggle_support(p)?;
                    if sealed {
                        receive(p, vec![1])?;
                        assert!(p.runtime.common_skills.active(id));
                    } else {
                        receive(p, vec![2])?;
                        let selection = p.runtime.personal_cast().unwrap();
                        assert_eq!(selection.range, expected.unwrap());
                        assert_eq!(selection.targets[1], Some(([0x112, 8], 50)));
                        assert_eq!(selection.targets.iter().flatten().count(), 2);
                        if !p.runtime.controlling {
                            // 原 05h 已在距离内确认。观察席收包时受援者恰好移到 4ED814 的边界。
                            p.set_party_members([
                                ([0x111, 7], [300, 300, 0], i32::from(job)),
                                ([0x112, 8], [300 + selection.range, 300, 0], if job == 5 { 2 } else { 5 }),
                            ]);
                            assert_eq!(
                                p.runtime.personal_cast().unwrap().targets[1],
                                Some(([0x112, 8], selection.range))
                            );
                        }
                        receive(p, vec![1, 8])?;
                        assert!(!p.runtime.common_skills.active(id));
                        let gift = p.runtime.take_party_effect().unwrap();
                        assert_eq!(gift.target, [0x112, 8]);
                        assert_eq!(gift.skill, id);
                    }
                    assert!(p.runtime.take_party_effect().is_none());
                }
                let mut outgoing = Vec::new();
                peer.apply_notifications(Some(&mut outgoing))?;
                assert!(outgoing.is_empty());
            }
        }
    }
    Ok(())
}

/// 82 的功能封印仅关闭队友选择，已有三种库存各自保留女枪空中投掷资格。
#[test]
fn at_spitfire_catalog_air() -> Result<()> {
    use super::GunnerState;
    use crate::{
        character::{
            StateRequest,
            state::{JumpMode, JumpPhase},
        },
        input::BindingInputContext,
    };
    let (pvf, _) = source()?;
    for (slot, skill) in [56, 57, 58].into_iter().enumerate() {
        for sealed in [false, true] {
            let mut p = PlayerCharacter::load_job(&pvf, 5, [300., 300., 0.], 0, 0, 60, 4)?;
            p.runtime.network_identity = Some([0x111, 7]);
            p.install_skills(&pvf, &[[56, 1], [57, 1], [58, 1], [82, 1]])?;
            p.update(0, &Default::default(), None)?;
            if sealed {
                assert!(toggle_support(&mut p)?);
            }
            let enter = |p: &mut PlayerCharacter, state, arguments| {
                p.receive_state(&StateRequest {
                    state,
                    arguments,
                    priority: 1,
                    sent: true,
                })
            };
            enter(
                &mut p,
                CharacterState::for_job(GunnerState::ReloadGrenade),
                vec![skill],
            )?;
            enter(&mut p, CharacterState::Standing, vec![])?;
            let stock = crate::global::skill::GetIntData(&p.runtime.skills.skills[&skill], 0, None);
            assert_eq!(p.runtime.skill_effects.grenades[slot].getRemainLoadNumber(), stock);
            p.runtime.physics.axes[2].position = 160.;
            enter(
                &mut p,
                CharacterState::Jump,
                JumpPhase::Airborne.arguments(JumpMode::Normal, 200),
            )?;
            p.runtime.skill_input.entries[0] = Some(skill);
            let mut input = BindingInputContext::default();
            input
                .primary
                .set_key(p.skill_environment.bindings.shortcuts[0], true);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut input, &mut p.runtime, true);
            p.update(1, &held, None)?;
            p.apply_local_notifications()?;
            assert_eq!(
                p.runtime.action.state,
                CharacterState::for_job(GunnerState::GrenadeAir)
            );
            for (i, load) in p.runtime.skill_effects.grenades.iter().enumerate() {
                let left = load.getRemainLoadNumber();
                assert_eq!(left, if i == slot { stock - 1 } else { 0 });
            }
        }
    }
    Ok(())
}

/// 逐项重放原程序允许表样本，比较三槽独立库存、零额度、男女角色和普通跳跃及跳射。
#[test]
fn at_spitfire_catalog_availability() -> Result<()> {
    use crate::{character::state::JumpPhase, jobs::gunner::CNGunner};
    let (pvf, matrix) = source()?;
    for job in [2, 5] {
        let mut p = PlayerCharacter::load_job(&pvf, job, [300., 300., 0.], 0, 0, 60, 4)?;
        for sample in matrix["supply"].as_array().unwrap() {
            let mut learned = vec![[56, 1], [57, 1], [58, 1]];
            if sample["level"] == 1 {
                learned.push([82, 1]);
            }
            p.install_skills(&pvf, &learned)?;
            if sample["level"] == 1
                && p.runtime.skills.skills[&82].sealed != sample["sealed"].as_bool().unwrap()
            {
                toggle_support(&mut p)?;
            }
            for case in sample["air"].as_array().unwrap() {
                if (case["female"] == 1) != (job == 5) {
                    continue;
                }
                let mask = case["stock_mask"].as_u64().unwrap();
                let expected: Vec<i32> = serde_json::from_value(case["enabled"].clone())?;
                let r = &mut p.runtime;
                r.skill_effects.grenade_air_remaining = case["quota"].as_i64().unwrap() as i32;
                for (n, load) in r.skill_effects.grenades.iter_mut().enumerate() {
                    load.reload(((mask >> n) & 1) as i32);
                }
                for state in [CharacterState::Jump, CharacterState::JumpAttack] {
                    r.action.state = state;
                    r.action.jump_phase = JumpPhase::Airborne;
                    if job == 5 {
                        r.refresh_availability(&CNAtGunner)?;
                    } else {
                        r.refresh_availability(&CNGunner)?;
                    }
                    for id in [56, 57, 58] {
                        let skill = &r.skills.skills[&id];
                        assert_eq!(
                            skill.enabled_for_state,
                            expected.contains(&id),
                            "job={job} id={id} case={case}"
                        );
                        for &index in &skill.command_bindings.commands {
                            assert_eq!(r.checker.commands[index].enabled, expected.contains(&id));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// 使用真实装填与 39 状态验证 +6AC 手雷和 C4 的顺序，S1、S2 在首次准备时各取一次。
#[test]
fn at_spitfire_catalog_c4_gauge() -> Result<()> {
    use super::GunnerState;
    use crate::character::StateRequest;
    let (pvf, _) = source()?;
    for job in [5, 2] {
        let mut p = PlayerCharacter::load_job(&pvf, job, [300., 300., 0.], 0, 0, 60, 4)?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.objects.install_scene([0x111, 11], false, [].into());
        p.install_skills(&pvf, &[[56, 1], [77, 1]])?;
        p.update(0, &Default::default(), None)?;
        let enter = |p: &mut PlayerCharacter, state, arguments| {
            p.receive_state(&StateRequest {
                state,
                arguments,
                priority: 1,
                sent: true,
            })
        };
        enter(
            &mut p,
            CharacterState::for_job(GunnerState::ReloadGrenade),
            vec![56],
        )?;
        enter(&mut p, CharacterState::Standing, vec![])?;
        let s = &mut p
            .runtime
            .skills
            .skills
            .get_mut(&77)
            .unwrap()
            .data
            .static_data;
        s[1] = 4521;
        s[2] = 2;
        enter(
            &mut p,
            CharacterState::for_job(GunnerState::C4Remote),
            vec![1],
        )?;
        let gauge = p.counted_gauges().nth(1).unwrap();
        assert_eq!(
            [
                gauge.slot,
                gauge.icon,
                gauge.elapsed,
                gauge.duration,
                gauge.stock,
                gauge.highlight_ms
            ],
            [1, 12, 0, 4521, 2, 10000]
        );
        let s = &mut p
            .runtime
            .skills
            .skills
            .get_mut(&77)
            .unwrap()
            .data
            .static_data;
        s[1] = 7890;
        s[2] = 6;
        let mut thrown = false;
        for now in (10..=1200).step_by(10) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            let value = p.counted_gauges().nth(1).unwrap();
            assert_eq!([value.duration, value.elapsed], [4521, now]);
            if value.stock == 1 {
                thrown = true;
            }
        }
        assert!(thrown);
        p.runtime.controlling = false;
        assert!(p.counted_gauges().next().is_none());
        p.runtime.controlling = true;
        p.update(4522, &Default::default(), None)?;
        p.apply_local_notifications()?;
        assert_eq!(p.counted_gauges().count(), 1);
        assert!(p.runtime.skills.skills[&77].isInCoolTime(4522));
    }
    Ok(())
}
