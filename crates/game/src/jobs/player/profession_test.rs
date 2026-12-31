//! 用真实职业表核对角色主体、公共动作表、技能环境和起手技能。
use super::*;
use crate::jobs::constants::job;

/// 两种枪手共享动作实现，职业号仍分别保留。鬼剑士的上挑由自己的连段状态提供。
#[test]
fn phase11_profession_owns_one_body() -> Result<()> {
    let archive = crate::test_archive()?;
    for (id, table, launch) in [
        (job::SWORDMAN, None, 46),
        (job::FIGHTER, Some(BasicJob::Fighter), 5),
        (job::GUNNER, Some(BasicJob::Gunner), 4),
        (job::MAGE, Some(BasicJob::Mage), 12),
        (job::PRIEST, Some(BasicJob::Priest), 1),
        (job::AT_GUNNER, Some(BasicJob::AtGunner), 4),
    ] {
        let mut actor = PlayerCharacter::load_job(&archive, id.try_into()?, [300., 220., 0.], 0, 0, 60, 0)?;
        let body = &actor.profession;
        assert_eq!(body.native_code(), id);
        assert_eq!(body.basic_job(), table);
        assert_eq!(body.gunner_job(), table.filter(|job| job.gunner()));
        assert_eq!(matches!(body, Profession::Swordman(_)), id == job::SWORDMAN);
        assert_eq!(body.fighter().is_some(), id == job::FIGHTER);
        assert_eq!(body.gunner().is_some(), matches!(id, job::GUNNER | job::AT_GUNNER));
        assert_eq!(body.mage().is_some(), id == job::MAGE);
        assert_eq!(actor.is_priest(), id == job::PRIEST);
        assert_eq!(actor.skill_environment.job, id);
        assert_eq!(actor.skill_environment.modifier.job, id);
        assert_eq!(actor.z_skill(), launch);
        actor.update(0, &Default::default(), None)?;
        actor.update(16, &Default::default(), None)?;
        assert_eq!(actor.profession.native_code(), id);
        assert_eq!(actor.z_skill(), launch);
    }
    Ok(())
}
