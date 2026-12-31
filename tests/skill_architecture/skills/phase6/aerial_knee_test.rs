//! 同一状态号的膝撞、后撩踢和 BBQ 试探动作共用职业技能表。
use crate::{
    character::{
        StateRequest, movement::MovementDirection, runtime_resources::ActionOutput,
        state::CharacterState,
    },
    jobs::{gunner::GunnerState, player::PlayerCharacter},
    skill::{SkillDataSource, SkillModification},
};
use anyhow::Result;
use dnf_pvf::Archive;

/// 每个席位分别从本职业 CHR 装配 4 和 14，冷却和消耗由正式入口维护。
fn player(archive: &Archive, job: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(archive, job, [300., 300., 0.], 0, 0, 60, 0)?;
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.skill_environment.controlling = !remote;
    p.install_skills(archive, &[[4, 5], [14, 1]])?;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 在原状态接收点按对等请求提交动作，不经过本席输入。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 70DB95、71EAFB 只采样进入时的方向。首次达到攻击帧后不得在同一帧重设速度。
#[test]
fn aerial_knee_direction_and_reentry() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let state = CharacterState::for_job(GunnerState::AerialKnee);
    for job in [2, 5] {
        for remote in [false, true] {
            let mut p = player(&archive, job, remote)?;
            let side = MovementDirection::Right;
            p.runtime.resources.facing = side;
            p.runtime.resources.input_directions[0] = side;
            enter(&mut p, state, &[4])?;
            p.runtime.resources.input_directions[0] = MovementDirection::Stopped;
            let start = p.runtime.position()[0];
            let mp = p.usage.mp.value;
            let mut moved = false;
            let mut previous = 0.;
            for t in (5..=400).step_by(5) {
                p.update(t, &Default::default(), None)?;
                let speed = p.runtime.physics.axes[0].velocity;
                if remote {
                    assert_eq!(speed, 0.);
                    assert_eq!(p.runtime.position()[0], start);
                } else if moved {
                    assert!(speed <= previous, "同一动作重复前移 {job} {t}");
                } else if speed > 0. {
                    assert_eq!(
                        p.runtime.resources.motions.motion_snapshot().unwrap().frame,
                        1
                    );
                    moved = true;
                }
                previous = speed;
            }
            assert_eq!(moved, !remote);
            assert_eq!(p.runtime.position()[0] > start, !remote);
            assert_eq!(
                p.runtime
                    .resources
                    .outputs
                    .iter()
                    .filter(
                        |v| matches!(v, ActionOutput::SoundResource(s) if s == "JACKSPIKE_SWING")
                    )
                    .count(),
                1
            );
            enter(&mut p, state, &[4])?;
            assert_eq!(
                p.effects.animations.iter().filter(|a| a.attached).count(),
                1
            );
            p.runtime.resources.input_directions[0] = side;
            for t in (405..=760).step_by(5) {
                p.update(t, &Default::default(), None)?;
                assert_eq!(p.runtime.physics.axes[0].velocity, 0.);
            }
            assert_eq!(p.usage.mp.value, mp);
            for args in [&[][..], &[4, 0], &[14, 0], &[14, 1, 2]] {
                assert!(enter(&mut p, state, args).is_err());
            }
        }
    }
    Ok(())
}

/// 70D8C0、70D975 对照武器修正后的四列。BBQ 起手读取技能 4，但不附加普通膝撞效果。
#[test]
fn aerial_knee_bbq_columns() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let state = CharacterState::for_job(GunnerState::AerialKnee);
    for job in [2, 5] {
        let mut p = player(&archive, job, false)?;
        let deltas = [(0, 11), (3, 7), (2, 40), (1, 12)];
        let skl = &p.runtime.skills.skills[&4];
        let [bonus, fixed, lift, rate] =
            deltas.map(|(i, amount)| skl.level_data(i, skl.level, None) + amount);
        p.skill_environment.modifier.slots[9]
            .equipment
            .extend(deltas.map(|(index, amount)| SkillModification {
                job: i32::from(job),
                skill: 4,
                mode: 14,
                source: SkillDataSource::LevelInfo,
                index,
                operation: 0,
                amount,
            }));
        for id in [4, 14, 4] {
            enter(&mut p, state, &[id])?;
            let attack = &p.runtime.resources.motions.attack;
            assert_eq!(attack.damage_bonus, bonus - 100);
            assert_eq!(attack.damage, (fixed * 100 / bonus) as f32);
            assert_eq!(attack.lift_up, lift);
            assert_eq!(
                p.runtime.movement.rate_multipliers,
                [1. + rate as f32 * 0.01; 2]
            );
            assert_eq!(
                p.effects.animations.iter().filter(|a| a.attached).count(),
                usize::from(id == 4),
            );
            assert_eq!(p.probing_grab(), id == 14);
        }
    }
    Ok(())
}
