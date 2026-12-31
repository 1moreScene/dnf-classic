//! 受身蹲伏的原始 05 向量、控制席与观察席时钟。
use crate::{
    character::{StateRequest, state::CharacterState},
    jobs::player::PlayerCharacter,
};
use anyhow::Result;
use dnf_pvf::Archive;

/// 拒绝多余参数和其他通用技能，受身期间关闭受击框，退出后清除按住状态。
#[test]
fn quick_standing_hold_and_exit() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for control in [true, false] {
        let mut p = PlayerCharacter::load_job(&a, 1, [300., 210., 0.], 0, 0, 60, 0)?;
        p.install_skills(&a, &[[190, 1]])?;
        p.runtime.controlling = control;
        p.runtime.physics.locally_controlled = control;
        p.skill_environment.controlling = control;
        let request = |state, arguments| StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        };
        for args in [vec![], vec![190, 0], vec![176]] {
            assert!(
                p.receive_state(&request(CharacterState::QuickStanding, args))
                    .is_err()
            );
            assert!(!p.skill_hold(190).unwrap().active);
        }
        p.receive_state(&request(CharacterState::QuickStanding, vec![190]))?;
        assert!(!p.runtime.damage_box_enabled);
        let start = p.skill_hold(190).unwrap();
        assert!(start.active);
        assert_eq!(start.progress, 0.);
        p.update(1, &Default::default(), None)?;
        let held = p.skill_hold(190).unwrap();
        assert!(held.active && held.progress > 0.);
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
        assert!(!p.skill_hold(190).unwrap().active);
    }
    Ok(())
}
