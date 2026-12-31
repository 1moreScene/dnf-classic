//! 格斗家前踢，覆盖站立、向前和向左步行。
use super::*;
use dnf_game::jobs::fighter::FighterState;

/// 6F261A…6F26F4。由动作真正启动时的横向速度核对朝向。
#[test]
fn single_kick_replay() -> Result<()> {
    run(Skill::SingleKick, include_str!("input.json"), |c, rows| {
        ensure!(c.job == 1);
        let cast = melee::check(
            c,
            rows,
            CharacterState::for_job(FighterState::SingleKick),
            &[],
            "character/fighter/animation/singlekick.ani",
            &["character/fighter/effect/animation/singlekick.ani"],
            "FT_HAMMER_KICK",
        )?;
        let x = cast["melee"]["velocity"][0]
            .as_f64()
            .context("缺少横向速度")?;
        ensure!(if c.left { x < 0. } else { x > 0. });
        Ok(())
    })
}
