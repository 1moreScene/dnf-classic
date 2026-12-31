//! 状态读数、停顿和分轴停止使用实际角色资源。
use super::*;
use crate::jobs::player::PlayerCharacter;

/// 初始化后进入站立，以便同时检查动作与状态时钟。
fn standing_player() -> Result<PlayerCharacter> {
    let archive = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut player = PlayerCharacter::load_job(&archive, 0, [300., 300., 0.], 0, 0, 60, 0)?;
    player.update(0, &Default::default(), None)?;
    Ok(player)
}

/// 命中停顿只扣掉重叠区间，重置时以当前对象时钟为零点，跨过有符号上限仍取时间差。
#[test]
fn state_timer_freeze_restart_and_wrap() -> Result<()> {
    let mut player = standing_player()?;
    let r = &mut player.runtime;
    r.resources.ResetStateTimer();
    r.pause_for_hit(20)?;
    assert_eq!(r.hit_pause_elapsed(12)?, 0);
    r.resources.now_ms = 12;
    assert_eq!(r.resources.GetStateTimer(), 0);
    assert_eq!(r.hit_pause_elapsed(25)?, 5);
    r.resources.now_ms = 25;
    assert_eq!(r.resources.GetStateTimer(), 5);
    r.resources.now_ms = i32::MAX - 2;
    r.resources.ResetStateTimer();
    assert_eq!(r.resources.GetStateTimer(), 0);
    r.resources.now_ms = i32::MIN + 2;
    assert_eq!(r.resources.GetStateTimer(), 5);
    Ok(())
}

/// 纵轴停身不清左右速度，拾取的水平停止不改变纵轴运动。
#[test]
fn state_timer_stop_axes_are_independent() -> Result<()> {
    let mut player = standing_player()?;
    let r = &mut player.runtime;
    r.physics.assign_motion(0, 90., -10)?;
    r.physics.assign_motion(2, 210., -50)?;
    r.action.ZStop(&mut r.physics, &mut r.resources)?;
    assert_eq!(r.physics.axes[0].velocity, 90.);
    assert_eq!((r.physics.axes[2].velocity, r.physics.axes[2].acceleration), (0., 0));
    r.physics.assign_motion(2, 210., -50)?;
    CommonActionState::StopMove(&mut r.movement, &mut r.physics, &mut r.resources)?;
    assert_eq!((r.physics.axes[2].velocity, r.physics.axes[2].acceleration), (210., -50));
    assert_eq!(r.physics.axes[0].velocity, 0.);
    Ok(())
}
