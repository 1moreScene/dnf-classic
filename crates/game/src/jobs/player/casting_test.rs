//! 同一职业装载、技能环境和按需实例的一致性。
use super::*;
use crate::jobs::constants::job;
use crate::character::state::CastingPhase;

/// 用相同的 05h 角色入口提交准备或出手，不在测试中直接改写施法阶段。
fn request(p: &mut PlayerCharacter, arguments: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::Casting,
        arguments: arguments.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 81 在两种枪手上是 G-3，在圣职者上是正义审判。跨职业环境、缺资源和零级均在提交前拒绝。
#[test]
fn casting_profession_installation() -> Result<()> {
    /// G-3 和正义审判在不同职业表中的相同编号。
    const SKILL: i32 = 81;
    let a = crate::test_archive()?;
    for job in [job::PRIEST, job::GUNNER, job::AT_GUNNER] {
        let grow = if job == job::PRIEST { 1 } else { 3 };
        let mut p = PlayerCharacter::load_job(&a, job.try_into()?, [300., 300., 0.], 0, 0, 60, grow)?;
        let levels = [[SKILL as u8, 1]];
        let before = p.runtime.skills.skills.len();
        let wrong = if job == job::PRIEST { job::GUNNER } else { job::PRIEST };
        p.skill_environment.job = wrong;
        assert!(p.install_skills(&a, &levels).is_err());
        p.skill_environment.job = job;
        p.skill_environment.modifier.job = wrong;
        assert!(p.install_skills(&a, &levels).is_err());
        assert_eq!(p.runtime.skills.skills.len(), before);
        assert!(p.priest_actions.crusader_attacks.is_none() && p.gunner_actions.gseries.is_none());
        p.skill_environment.modifier.job = job;
        p.install_skills(&a, &levels)?;
        assert_eq!(p.priest_actions.crusader_attacks.is_some(), job == job::PRIEST);
        assert_eq!(p.gunner_actions.gseries.is_some(), matches!(job, job::GUNNER | job::AT_GUNNER));

        let s = &p.runtime.skills.skills[&SKILL];
        let m = &mut p.skill_environment.modifier;
        let time = s.casting_time(m);
        let judgement = Casting::arguments(SKILL, time, -1, 2);
        let raptor = Casting::arguments(SKILL, time, s.static_data(0, Some(m)), 1);
        let (valid, other) = if job == job::PRIEST {
            (judgement, raptor)
        } else {
            (raptor, judgement)
        };
        assert!(request(&mut p, &other).is_err());
        let priest = p.priest_actions.crusader_attacks.take();
        let gunner = p.gunner_actions.gseries.take();
        assert!(request(&mut p, &valid).is_err());
        p.priest_actions.crusader_attacks = priest;
        p.gunner_actions.gseries = gunner;
        p.install_skills(&a, &[])?;
        assert_eq!(p.runtime.skills.skills[&SKILL].level, 0);
        assert!(request(&mut p, &valid).is_err());
        assert!(p.runtime.casting.is_none());
        p.install_skills_with_equipment(&a, &levels, &[])?;
        request(&mut p, &valid)?;
        assert_eq!(p.runtime.casting.unwrap().phase, CastingPhase::Preparing);
        assert!(request(&mut p, &other).is_err());
        assert_eq!(p.runtime.casting.unwrap().phase, CastingPhase::Preparing);
    }
    Ok(())
}
