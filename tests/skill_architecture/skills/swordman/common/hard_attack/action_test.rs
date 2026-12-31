//! 鬼剑士普通鬼斩，未学习技能 6。
use super::*;
use dnf_game::jobs::swordman::state::SwordmanState;

/// 78C38D、7944C6 与 794C6C。确认普通阶段、双层刀光及武器分支。
#[test]
fn hard_attack_replay() -> Result<()> {
    run(Skill::HardAttack, include_str!("input.json"), |c, rows| {
        ensure!(c.job == 0);
        let cast = melee::check(
            c,
            rows,
            CharacterState::for_job(SwordmanState::HardAttack),
            &[0, 0],
            "character/swordman/animation/hardattack.ani",
            &[
                "character/swordman/effect/animation/hardattack1.ani",
                "character/swordman/effect/animation/hardattack2.ani",
            ],
            "R_SM_GUE",
        )?;
        ensure!(
            cast["melee"]["layers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|e| e[1] == json!([40, 0]))
        );
        Ok(())
    })
}
