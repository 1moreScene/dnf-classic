//! 洛兰真实怪物对状态九、倾斜、倒地动作与释放位置的消费。
use super::*;

/// 经背摔入口和真实的怪物同步分支推进，每段直接观察同一只怪物的主体动画。
#[test]
fn fighter_suplex_monster_holds() -> Result<()> {
    use crate::{character::StateRequest, collision::CollisionBox, jobs::fighter::FighterState};
    let (a, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut p = PlayerCharacter::load_job(&a, 1, [320., 100., 0.], 0, 0, 60, 0)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.resources.facing = MovementDirection::Right;
    p.install_skills(&a, &[[9, 1]])?;
    p.update(0, &Default::default(), None)?;
    let m = &mut battle.monsters[0];
    m.animation.advance(0)?;
    assert!(m.eligible_for_grab());
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(FighterState::TryGrab),
        arguments: vec![9],
        priority: 1,
        sent: true,
    })?;
    p.grab_contact(
        m.identity(),
        CollisionBox::from_bounds([321, 100, 10, 1, 1, 1]),
    );
    p.apply_local_notifications()?;
    assert!(p.grab_target().is_some());
    let mut tilted = false;
    let mut down = false;
    let mut released = false;
    for now in (10..=2000).step_by(10) {
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        let bound = m.sync_grab(std::iter::once(&p), &room.collision, now, true)?;
        m.sync_hold(now, true)?;
        if !bound {
            assert!(m.held.is_none());
            assert_eq!(m.state, State::Damage);
            assert_eq!(m.animation.rotation, 0.);
            released = true;
            break;
        }
        assert_eq!(m.state, State::Held);
        assert!(!m.eligible_for_grab());
        assert!(m.super_armor());
        tilted |= m.animation.rotation == -0.785;
        if m.grab_pose().unwrap().down {
            assert_eq!(m.animation.rotation, 0.);
            assert_eq!(m.position(), [275, 99, 0]);
            assert!(Arc::ptr_eq(
                &m.animation.clip,
                &m.data.motion(State::Damage).clip
            ));
            down = true;
        }
    }
    assert!(tilted && down && released);
    Ok(())
}
