//! 男神枪手瞬踢，使用本职业 FastKnee。
use super::*;

/// 70E6B3。瞬踢只挂本技能附层，回旋踢和浮空劫击的缓存不能参与。
#[test]
fn fast_knee_replay() -> Result<()> {
    run(Skill::FastKnee, include_str!("input.json"), |c, rows| {
        ensure!(c.job == 2);
        melee::check(
            c,
            rows,
            CharacterState::for_job(GunnerState::FastKnee),
            &[],
            "character/gunner/animation/fastknee.ani",
            &["character/gunner/effect/animation/fastknee.ani"],
            "MACH_SWING",
        )?;
        Ok(())
    })
}
