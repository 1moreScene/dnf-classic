//! 女神枪手刺踢，使用本职业 ATFastKnee。
use super::*;

/// 同为状态 23，主体和附层各自使用女神枪手资源。
#[test]
fn at_fast_knee_replay() -> Result<()> {
    run(Skill::FastKnee, include_str!("input.json"), |c, rows| {
        ensure!(c.job == 5);
        melee::check(
            c,
            rows,
            CharacterState::for_job(GunnerState::FastKnee),
            &[],
            "character/gunner/atanimation/fastknee.ani",
            &["character/gunner/effect/animation/atfastknee.ani"],
            "MACH_SWING",
        )?;
        Ok(())
    })
}
