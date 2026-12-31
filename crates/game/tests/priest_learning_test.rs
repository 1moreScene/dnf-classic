//! 用真实 CHR、NPC 和 SKL 穷举三转职及觉醒的学习入口。Python 对照原档独立计算。
use anyhow::{Context, Result};
use dnf_game::skill::{SkillType, learning, slots::allocate_slot};
use dnf_protocol::{
    Character,
    skill::{SKILL_SLOT_COUNT, SkillInfo},
};
use dnf_pvf::{Archive, appearance::numbered_paths, character::Document, npc::Npc, quest::Quest};
use std::collections::{BTreeMap, BTreeSet};

/// 取初始、转职、觉醒三组赠送，同一技能更新等级并保留位置。
fn gifts(a: &Archive, d: &Document, growth: u8) -> Result<SkillInfo> {
    let mut info = SkillInfo {
        sp: u16::MAX,
        ..Default::default()
    };
    let mut occupied = [false; SKILL_SLOT_COUNT];
    let class = &d.growtypes[&(1 + (growth & 15))];
    let first = d.initial.as_ref().context("CHR initial")?.skills.as_deref();
    let second = class.attributes.skills.as_deref();
    let awaken = class
        .awakenings
        .get(&(growth >> 4))
        .and_then(|g| g.awakening_skills.as_deref());
    for s in [first, second, awaken].into_iter().flatten().flatten() {
        let id = u8::try_from(s.skill)?;
        let level = u8::try_from(s.level)?;
        if let Some(prev) = info.skills.iter_mut().find(|v| v[1] == id) {
            prev[2] = prev[2].max(level);
        } else {
            let slot = allocate_slot(id, &learning::load(a, 4, id)?, &occupied)?;
            occupied[usize::from(slot)] = true;
            info.skills.push([slot, id, level]);
        }
    }
    Ok(info)
}

/// 七种成长身份分别重算允许范围、角色等级阈值、前置、消耗、分配及重复购买。
#[test]
fn priest_learning() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (_, d) = Document::for_job(&a, 4)?;
    let quests = Quest::catalog(&a)?;
    let mut profiles = vec![0];
    for job in 0..6 {
        let choices = (1..=4)
            .filter(|&g| quests.values().any(|q| q.grants_growth(job, g)))
            .collect::<Vec<_>>();
        if job == 4 {
            assert_eq!(choices, [1, 2, 3]);
            for g in choices {
                profiles.extend([g, g | 0x10]);
            }
        } else {
            assert_eq!(choices, [1, 2, 3, 4]);
        }
    }
    let mut teachers = BTreeSet::new();
    for npc in [1, 2, 45, 63] {
        for (tag, ids) in Npc::load(&a, npc)?.skills {
            if tag.eq_ignore_ascii_case("[priest]") || tag.eq_ignore_ascii_case("[common]") {
                teachers.extend(ids);
            }
        }
    }
    let list = numbered_paths(&a.read("skill/priestskill.lst")?)?;
    assert_eq!(list.len(), 130);
    let mut eligible = BTreeSet::new();
    let mut unavailable = BTreeSet::new();
    for growth in profiles {
        let mut actor = Character {
            slot: 0,
            name: String::new(),
            job: 4,
            growth,
            level: 60,
            pvp_grade: 0,
            appearance: vec![],
        };
        let base = gifts(&a, &d, growth)?;
        let levels = base
            .skills
            .iter()
            .map(|&[_, k, v]| (k, v))
            .collect::<BTreeMap<_, _>>();
        for &raw in list.keys() {
            let id = u8::try_from(raw)?;
            let t = learning::load(&a, 4, id)?;
            assert_eq!(learning::steal_limit(&t, growth), None);
            if id >= 191 {
                assert_eq!(learning::maximum(&t, id, &actor), Err(1250));
                assert_eq!(learning::guild_price(&t, &actor, 0).is_some(), id >= 200);
                continue;
            }
            let cap = u8::try_from(learning::teacher_limit(&t, growth).unwrap_or_default())?;
            assert_eq!(
                learning::maximum(&t, id, &actor),
                Ok(cap.into()),
                "{growth}/{id}"
            );
            let gift = levels.get(&id).copied().unwrap_or_default();
            assert!(gift <= cap);
            let mut info = base.clone();
            actor.level = 60;
            if cap == 0 {
                assert_eq!(learning::prepare(&t, id, &actor, &info), Err(1250));
            }
            let mut level = gift;
            if id < 169 && cap > 0 {
                if gift < cap && !teachers.contains(&i32::from(id)) {
                    unavailable.insert((growth, id));
                }
                eligible.insert(id);
            }
            if teachers.contains(&i32::from(id)) && cap > gift {
                for &[other, need] in &t.learning.pre_required_skill {
                    let other = u8::try_from(other)?;
                    let need = u8::try_from(need)?;
                    let required = learning::load(&a, 4, other)?;
                    assert!(
                        learning::teacher_limit(&required, growth).unwrap_or_default()
                            >= need.into(),
                        "{growth}/{id}/{other}"
                    );
                    if let Some(row) = info.skills.iter_mut().find(|s| s[1] == other) {
                        row[2] = row[2].max(need);
                    } else {
                        let mut used = [false; SKILL_SLOT_COUNT];
                        for &[slot, _, _] in &info.skills {
                            used[usize::from(slot)] = true;
                        }
                        let slot = allocate_slot(other, &required, &used)?;
                        info.skills.push([slot, other, need]);
                    }
                }
                while level < cap {
                    let need = u8::try_from(learning::student_level(&t, growth, level).unwrap())?;
                    if need > 60 {
                        break;
                    }
                    let cost = learning::price(&t, &actor, level).unwrap();
                    if need > 0 {
                        actor.level = need - 1;
                        assert_eq!(learning::prepare(&t, id, &actor, &info), Err(1250));
                        assert!(learning::prepare_with_allowance(&t, id, &actor, &info, 1).is_ok());
                    }
                    actor.level = need;
                    for &[other, required] in &t.learning.pre_required_skill {
                        let mut missing = info.clone();
                        missing
                            .skills
                            .iter_mut()
                            .find(|r| i32::from(r[1]) == other)
                            .unwrap()[2] = u8::try_from(required)? - 1;
                        assert_eq!(learning::prepare(&t, id, &actor, &missing), Err(13060));
                    }
                    if cost > 0 {
                        let mut low = info.clone();
                        low.sp = cost - 1;
                        assert_eq!(learning::prepare(&t, id, &actor, &low), Err(770));
                    }
                    let next = learning::prepare(&t, id, &actor, &info).unwrap();
                    assert_eq!(
                        (next.sp, next.id, next.level),
                        (info.sp - cost, id, level + 1)
                    );
                    let has_quick = (0..6).any(|slot| !info.skills.iter().any(|s| s[0] == slot));
                    if level == 0 {
                        assert_eq!(
                            next.slot < 6,
                            has_quick && t.skill_type == SkillType::Active
                        );
                        assert!(!info.skills.iter().any(|s| s[0] == next.slot));
                        info.skills.push([next.slot, id, next.level]);
                    } else {
                        let row = info.skills.iter_mut().find(|s| s[1] == id).unwrap();
                        assert_eq!(row[0], next.slot);
                        row[2] = next.level;
                    }
                    info.sp = next.sp;
                    level = next.level;
                }
                actor.level = 60;
                assert_eq!(learning::prepare(&t, id, &actor, &info), Err(1250));
            }
            println!(
                "priest_purchase {growth} {id} {cap} {gift} {level} {}",
                u16::MAX - info.sp
            );
        }
    }
    assert_eq!(eligible, (1..=102).filter(|&id| id != 65).collect());
    // 46 的蓝拳列确实非零，但全版导师名单及 CHR 均未提供取得入口。
    assert_eq!(unavailable, [(2, 46), (18, 46)].into());
    Ok(())
}
