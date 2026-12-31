//! 上勾拳经真实角色入口和原始 CHR/SKL 对照状态重入、命中停顿与武器声音。
use crate::{
    character::{
        StateRequest, movement::MovementDirection, runtime_resources::ActionOutput,
        state::CharacterState,
    },
    jobs::{fighter::FighterState, player::PlayerCharacter},
};
use anyhow::Result;
use dnf_pvf::Archive;

/// 观察者与控制者用同一个动作，只切换控制权，不给观察者补一次发动键。
fn actor(pvf: &Archive, local: bool, facing: MovementDirection) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 1, [300., 200., 0.], 0, 0, 60, 0)?;
    p.install_skills(pvf, &[[5, 5], [46, 1]])?;
    p.runtime.resources.facing = facing;
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    p.skill_environment.controlling = local;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 05h 同号动作和不同动作均使用原始状态号确认。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 只计对象声音，武器挥动声和出手语音应分别交付。
fn sounds(p: &PlayerCharacter, expected: &str) -> usize {
    p.runtime
        .resources
        .outputs
        .iter()
        .filter(|v| matches!(v,ActionOutput::SoundResource(s) if s==expected))
        .count()
}

/// 6E833C…6E83B6 在状态计时达到 200 毫秒的首帧启动，暂停不计入前冲等待。
#[test]
fn fighter_lift_upper_wait_and_pause() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let state = CharacterState::for_job(FighterState::LiftUpper);
    for local in [false, true] {
        for facing in [MovementDirection::Left, MovementDirection::Right] {
            let mut p = actor(&a, local, facing)?;
            let mp = p.usage.mp.value;
            enter(&mut p, state, &[])?;
            assert_eq!(sounds(&p, "FT_UPPER_READY"), 1);
            let r = &p.runtime.resources;
            assert_eq!(r.motions.attack.hit_wav, r.weapon_sound(3));
            assert_eq!(r.motions.attack.hit_integer, 110);
            assert_eq!(
                p.effects.animations.iter().filter(|e| e.attached).count(),
                1
            );
            p.update(100, &Default::default(), None)?;
            p.runtime.pause_for_hit(80)?;
            for t in [150, 180, 279] {
                p.update(t, &Default::default(), None)?;
                assert_eq!(sounds(&p, "FT_UPPER_SWING"), 0);
                assert_eq!(p.runtime.movement.axes[0].parameters.straight_speed, 0);
            }
            assert_eq!(p.runtime.resources.GetStateTimer(), 199);
            p.update(280, &Default::default(), None)?;
            assert_eq!(p.runtime.resources.GetStateTimer(), 200);
            // 4C8C80 非强制方向请求只对控制端生效。
            assert_eq!(
                p.runtime.movement.directions[0],
                if local {
                    facing
                } else {
                    MovementDirection::Stopped
                }
            );
            let axis = p.runtime.movement.axes[0].parameters;
            assert_eq!((axis.straight_speed, axis.acceleration), (800, -4000));
            p.update(300, &Default::default(), None)?;
            assert_eq!(sounds(&p, "FT_UPPER_SWING"), 1);
            assert_eq!(sounds(&p, "SWING_UPPER"), 1);
            assert_eq!(p.usage.mp.value, mp);
            assert!(p.runtime.queue.pending.is_none());
        }
    }
    Ok(())
}

/// 6F02CB 动作参数为空。记录原程序路径中的错误重入清层与合法重入重启行为。
#[test]
fn fighter_lift_upper_reentry_and_interrupt() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let state = CharacterState::for_job(FighterState::LiftUpper);
    for local in [false, true] {
        let mut p = actor(&a, local, MovementDirection::Right)?;
        let mp = p.usage.mp.value;
        assert!(enter(&mut p, state, &[5]).is_err());
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        enter(&mut p, state, &[])?;
        p.update(100, &Default::default(), None)?;
        p.runtime.pause_for_hit(80)?;
        p.update(120, &Default::default(), None)?;
        assert!(p.runtime.hit_pause.is_some());
        enter(&mut p, state, &[])?;
        assert_eq!(p.runtime.resources.GetStateTimer(), 0);
        assert!(p.runtime.hit_pause.is_none());
        p.update(319, &Default::default(), None)?;
        assert_eq!(sounds(&p, "FT_UPPER_SWING"), 0);
        assert!(enter(&mut p, state, &[0]).is_err());
        assert_eq!(p.runtime.action.state, state);
        assert!(p.effects.animations.iter().all(|e| !e.attached));
        p.update(350, &Default::default(), None)?;
        assert_eq!(sounds(&p, "FT_UPPER_SWING"), 0);
        enter(&mut p, state, &[])?;
        p.update(549, &Default::default(), None)?;
        enter(&mut p, CharacterState::Standing, &[])?;
        p.update(600, &Default::default(), None)?;
        assert_eq!(sounds(&p, "FT_UPPER_SWING"), 0);
        assert_eq!(p.usage.mp.value, mp);
        assert!(p.effects.animations.iter().all(|e| !e.attached));
    }
    Ok(())
}
