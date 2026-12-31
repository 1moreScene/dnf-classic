//! 已有 SKL 的数据消费者、等级快照和未学习实例。
use crate::{
    character::character_entry::SkillLevelAdjustment,
    global::skill::{GetCustomIntDataSize, GetIntData, GetSkillLevel},
    jobs::{basic, player::PlayerCharacter},
    skill::{CNRDSkill, SkillCollection, SkillModifierChain, learning},
};
use anyhow::Result;
use std::collections::BTreeMap;

/// 两版共用的男神枪手职业号，取自 skill/skilllist.lst。
const GUNNER: u8 = 2;
/// 两版共用的女神枪手职业号，取自 skill/skilllist.lst。
const AT_GUNNER: u8 = 5;

/// 读取重火器精通的目标列，按真实职业表装载。穿戴和临时等级要分开保存。
#[test]
fn gunner_temporary_and_mastery_reentry() -> Result<()> {
    const MASTERY: u8 = 21;
    let a = crate::test_archive()?;
    for job in [GUNNER, AT_GUNNER] {
        let master = i32::from(MASTERY);
        let mut passive = CNRDSkill::new(master, learning::load(&a, job, MASTERY)?);
        passive.set_learned_level(1);
        let mut skills = SkillCollection::default();
        let mut max = BTreeMap::from([(master, passive.data.maximum_level)]);
        let mut modifier = SkillModifierChain {
            job: job.into(),
            mode: 3,
            slots: Default::default(),
            ai: None,
        };
        for col in 0..GetCustomIntDataSize(&passive) {
            let index = GetIntData(&passive, col as i32, Some(&mut modifier));
            let mut target = CNRDSkill::new(index, learning::load(&a, job, index.try_into()?)?);
            target.set_learned_level(1);
            max.insert(index, target.data.maximum_level);
            skills.skills.insert(index, target);
        }
        skills.skills.insert(master, passive);
        let bonus = SkillLevelAdjustment {
            job: job.into(),
            skill: master,
            amount: 1,
        };
        let mut previous = None;
        for _ in 0..2 {
            skills.recalculate_levels(
                job.into(),
                &max,
                std::slice::from_ref(&bonus),
                std::slice::from_ref(&bonus),
                &mut modifier,
            );
            assert_eq!(GetSkillLevel(&skills, master), 3);
            skills.clear_temporary_levels();
            assert_eq!(GetSkillLevel(&skills, master), 2);
            let rates: Vec<_> = skills
                .skills
                .values()
                .map(|s| s.mp_cost_rate.to_bits())
                .collect();
            assert!(rates.iter().any(|r| *r != 1f32.to_bits()));
            if let Some(old) = previous.replace(rates.clone()) {
                assert_eq!(old, rates);
            }
        }
        let target = skills
            .skills
            .values_mut()
            .find(|s| s.mp_cost_rate != 1.)
            .unwrap();
        let index = target.index;
        target.mp_cost_rate = 0.75;
        skills.skills.get_mut(&master).unwrap().set_learned_level(0);
        skills.recalculate_levels(job.into(), &max, &[], &[], &mut modifier);
        assert_eq!(skills.skills[&index].mp_cost_rate, 0.75);
        assert!(
            skills
                .skills
                .values()
                .filter(|s| s.index != index)
                .all(|s| s.mp_cost_rate == 1.)
        );
    }
    Ok(())
}

/// 首次装载失败不能泄露实例或指令。重学复用现有指令槽。
#[test]
fn initial_and_returning_skill_commands() -> Result<()> {
    let a = crate::test_archive()?;
    const C4: u8 = 77;
    let mut p =
        PlayerCharacter::load_job(&a, GUNNER, [0.; 3], 0, 0, 60, 4)?;
    let id = i32::from(C4);
    let before = p.runtime.skills.skills.contains_key(&id);
    assert!(p.install_skills(&a, &[[C4, 1], [C4, 2]]).is_err());
    assert_eq!(p.runtime.skills.skills.contains_key(&id), before);
    p.install_skills(&a, &[[C4, 1]])?;
    let keys = p.runtime.skills.skills[&id]
        .command_bindings
        .commands
        .clone();
    assert!(!keys.is_empty());
    p.install_skills(&a, &[])?;
    assert_eq!(GetSkillLevel(&p.runtime.skills, id), 0);
    p.install_skills(&a, &[[C4, 1]])?;
    assert_eq!(p.runtime.skills.skills[&id].command_bindings.commands, keys);
    Ok(())
}

/// 保持先按有符号整数归一化、最后再收窄，非法除数必须拒绝。
#[test]
fn damage_rounding_and_failure() {
    assert_eq!(basic::skill_damage_parts(133, 101).unwrap(), (33, 75));
    assert_eq!(basic::skill_damage_parts(33, -7).unwrap(), (-67, -21));
    assert!(basic::skill_damage_parts(0, 1).is_err());
}
