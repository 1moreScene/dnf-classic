//! 洛兰组队分别在角色控制席和怪物控制席确认 41 与 88 的接触，按受体身份跟随及解抓。
use super::*;
use crate::{character::StateRequest, collision::CollisionBox, jobs::priest::PriestState};

/// 真正的状态和 05 参数进角色分派，同一抓取不能复用上一个目标。
fn phase(p: &mut PlayerCharacter, state: PriestState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(state),
        arguments,
        priority: 4,
        sent: true,
    })
}

/// 即使怪物由房主控制，星落打也只能由实际施放者生成一次末击，且不能抓不可抓取怪物。
#[test]
fn exorcist_home_run_cross_seat() -> Result<()> {
    let (a, room, mut host, party) = fixture()?;
    let mut guest = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
    host.install_control(11, Some(party.clone()), 0);
    guest.install_control(22, Some(party), 0);
    let id = host.monsters[0].identity();
    let k = (u32::from(id[0]) << 16) | u32::from(id[1]);
    let owner = [0x111, 22];
    let make = || PlayerCharacter::load_job(&a, 4, [320., 100., 0.], 0, 0, 60, 3);
    let (mut local, mut remote) = (make()?, make()?);
    for (b, p, controls) in [
        (&mut guest, &mut local, true),
        (&mut host, &mut remote, false),
    ] {
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = controls;
        p.objects.install_scene(owner, !controls, [].into());
        p.install_skills(&a, &[[41, 1], [88, 1]])?;
        p.update(0, &Default::default(), None)?;
        p.runtime.resources.facing = MovementDirection::Right;
        let m = &mut b.monsters[0];
        m.animation.advance(0)?;
        phase(p, PriestState::HomeRun, vec![0])?;
        let attack = p.runtime.resources.motions.attack.clone();
        let hit = CollisionBox::from_bounds([320, 100, 60, 1, 1, 1]);
        crate::global::state::SetGrabable(&mut m.grab_disabled, false);
        m.grab_contact(p, &attack, hit, !controls)?;
        assert!(p.runtime.queue.unsent().is_none());
        assert!(p.grab_target().is_none());
        assert!(phase(p, PriestState::HomeRun, vec![1, k as i32, 0]).is_err());
        crate::global::state::SetGrabable(&mut m.grab_disabled, true);
        m.grab_contact(p, &attack, hit, !controls)?;
        if controls {
            p.apply_local_notifications()?;
        } else {
            phase(p, PriestState::HomeRun, vec![1, k as i32, 0])?;
        }
        assert_eq!(p.grab_target(), Some(k));
        assert!(!p.runtime.attack_enabled && !p.runtime.hit_enabled);
    }
    let m = &mut host.monsters[0];
    assert!(m.sync_grab(std::iter::once(&remote), &room.collision, 10, true)?);
    m.sync_hold(10, true)?;
    assert_eq!(m.state, State::Held);
    assert!(guest.receive_object(11, ObjectMessage::State(m.state_packet()), &room.collision)?);
    for (b, p, controls) in [
        (&mut guest, &mut local, true),
        (&mut host, &mut remote, false),
    ] {
        let m = &mut b.monsters[0];
        let impact = p
            .runtime
            .resources
            .motions
            .getCurrentAnimation()
            .unwrap()
            .1
            .GetFrameStartTime(4)
            + 1;
        for now in (20..=impact + 500).step_by(10) {
            p.update(now, &Default::default(), None)?;
            assert!(m.sync_grab(std::iter::once(&*p), &room.collision, now, !controls)?);
            if p.home_run_direct(id) {
                break;
            }
        }
        if controls {
            assert!(p.home_run_direct(id));
            let [x, y, _] = p.runtime.position();
            assert_eq!(
                p.direct_contact(id, m.position()[1]).unwrap().origin,
                [(x + 133) as f32, y as f32, 0.]
            );
            assert!(p.direct_contact(id, m.position()[1]).is_none());
        }
        phase(p, PriestState::HomeRun, vec![2, 0])?;
        assert!(p.runtime.attack_enabled && p.runtime.hit_enabled);
        let smash = p.runtime.resources.now_ms + 400;
        p.update(smash, &Default::default(), None)?;
        assert!(!m.sync_grab(std::iter::once(&*p), &room.collision, smash, !controls)?);
        assert!(p.home_run_direct(id));
        assert!(!p.home_run_direct([id[0], id[1] + 1]));
        let direct = p.direct_contact(id, m.position()[1]);
        if controls {
            let [x, y, z] = p.runtime.position();
            assert_eq!(
                direct.unwrap().origin,
                [(x + 88) as f32, y as f32, (z + 55) as f32]
            );
            assert!(p.direct_contact(id, m.position()[1]).is_none());
        } else {
            assert!(direct.is_none());
            assert!(p.home_run_confirmation(id));
            assert!(!p.home_run_confirmation([id[0], id[1] + 1]));
            assert!(!p.receive_direct([id[0], id[1] + 1]));
            assert!(p.receive_direct(id));
            assert!(!p.receive_direct(id));
            assert!(p.direct_contact(id, m.position()[1]).is_none());
            assert_eq!(m.state, State::Damage);
        }
    }
    Ok(())
}
