//! 取点和销毁使用同一准星及同一帧的目标快照。
use super::*;
use crate::action::{Candidate, Key, Kind};

/// 存活目标覆盖准星，失效后退回准星，开始消失时立即回到调用方坐标。
#[test]
fn aim_point_precedence_and_retirement() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut player = crate::jobs::player::PlayerCharacter::load_job(
        &archive, 2, [300., 300., 0.], 0, 0, 60, 0,
    )?;
    let r = &mut player.runtime;
    let fallback = [260, 245];
    let point = [321, 322];
    let mut target = Candidate {
        key: Key::Monster([529, 1]), network: None, kind: Kind::Monster(0), team: None,
        position: [401, 330, 18], right: true, level: 1, hp: None, max: None, mp: None,
        alive: true, confused: false, master: None, ai_target: None, attack: None, velocity: None,
    };
    let apc = Candidate {
        key: Key::Character([273, 2]), kind: Kind::Apc, ai_target: Some(target.key), ..target
    };
    assert_eq!(r.aim_point(&[], None, fallback), fallback);
    r.load_gunner_target_cursor(&archive)?;
    r.AddAimPointMark(point[0], point[1], 120, 80, 0)?;
    assert_eq!(r.aim_point(&[target], None, fallback), point);
    assert_eq!(r.aim_point(&[target], Some(&apc), fallback), [401, 330]);
    target.alive = false;
    assert_eq!(r.aim_point(&[target], Some(&apc), fallback), point);
    r.RemoveAimPointMark();
    r.RemoveAimPointMark();
    assert_eq!(r.aim_point(&[target], Some(&apc), fallback), fallback);
    assert!(r.target_cursor.current.as_ref().unwrap().vanishing);
    Ok(())
}
