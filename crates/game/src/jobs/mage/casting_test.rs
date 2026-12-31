//! 法师的状态接收先解析技能和阶段，再提交动作、读条及附层。
use super::caster::spell_arguments;
use crate::{
    character::{StateRequest, casting::Casting, state::CharacterState},
    jobs::player::PlayerCharacter,
};
use anyhow::Result;

/// 已学习的龙牙不能当作施法技能。站立及已蓄力时收到错误准备、选点与出手都应保留原状态。
#[test]
fn rejected_mage_cast_keeps_current_action() -> Result<()> {
    let pvf = crate::test_archive()?;
    let mut player = PlayerCharacter::load_job(&pvf, 3, [400., 230., 0.], 0, 0, 60, 1)?;
    player.install_skills(&pvf, &[[4, 1], [11, 1]])?;
    player.update(0, &Default::default(), None)?;
    let cast = |arguments| StateRequest {
        state: CharacterState::Casting,
        arguments,
        priority: 1,
        sent: true,
    };
    let observe = |p: &PlayerCharacter| {
        let r = &p.runtime;
        (
            r.action.state,
            r.casting.map(|c| {
                (
                    c.skill,
                    c.phase,
                    c.getThrowChargeTime(),
                    c.getThrowShootTime(),
                )
            }),
            r.casting_gauge_width(),
            r.hit_pause.map(|h| (h.until_ms, h.resume_paused)),
            r.resources.GetStateTimer(),
            r.resources.outputs.len(),
            r.position(),
            p.effects
                .animations
                .iter()
                .map(|v| v.attached)
                .collect::<Vec<_>>(),
        )
    };
    for charging in [false, true] {
        if charging {
            for _ in 0..2 {
                player.receive_state(&cast(spell_arguments(11, 300, 100, 500, false)?))?;
                assert_eq!(player.runtime.casting.unwrap().skill, 11);
            }
            player.runtime.resources.now_ms += 20;
            player.runtime.pause_for_hit(100)?;
            assert!(player.runtime.hit_pause.is_some());
        }
        let expected = observe(&player);
        for args in [
            Casting::arguments(4, 100, 100, 0).to_vec(),
            Casting::arguments(11, 100, 100, 4).to_vec(),
            Casting::arguments(11, 100, 100, 3).to_vec(),
            spell_arguments(56, 100, 100, 0, false)?,
            spell_arguments(50, 100, 100, 0, false)?,
            Casting::arguments(21, 100, 100, 0).to_vec(),
            vec![2],
            vec![1, 0, 100],
        ] {
            assert!(player.receive_state(&cast(args)).is_err());
            assert_eq!(observe(&player), expected);
        }
    }
    Ok(())
}

/// 观察席可以重放零级初始星弹；召唤施法则保留原 S3 检查，错误动作不能替换旧准备。
#[test]
fn mage_remote_cast_motion_and_summon() -> Result<()> {
    use crate::global::skill::{GetIntData, GetSkillLevel};
    let pvf = crate::test_archive()?;
    let mut player = PlayerCharacter::load_job(&pvf, 3, [400., 230., 0.], 0, 0, 60, 2)?;
    player.install_skills(&pvf, &[[21, 1], [56, 1]])?;
    player.runtime.controlling = false;
    player.runtime.physics.locally_controlled = false;
    player.skill_environment.controlling = false;
    player.update(0, &Default::default(), None)?;
    let cast = |arguments| StateRequest {
        state: CharacterState::Casting,
        arguments,
        priority: 1,
        sent: true,
    };
    assert_eq!(GetSkillLevel(&player.runtime.skills, 11), 0);
    player.receive_state(&cast(spell_arguments(11, 300, 100, 0, false)?))?;
    let motion = GetIntData(
        &player.runtime.skills.skills[&21],
        3,
        Some(&mut player.skill_environment.modifier),
    );
    let wrong = if motion == 0 { 2 } else { 0 };
    for args in [
        Casting::arguments(21, 100, 100, wrong),
        Casting::arguments(11, 100, 100, 2),
    ] {
        assert!(player.receive_state(&cast(args.to_vec())).is_err());
        assert_eq!(player.runtime.casting.unwrap().skill, 11);
    }
    player.receive_state(&cast(vec![1]))?;
    player.receive_state(&cast(Casting::arguments(21, 100, 100, motion).to_vec()))?;
    assert_eq!(player.runtime.casting.unwrap().skill, 21);
    player.receive_state(&cast(vec![1]))?;
    Ok(())
}
