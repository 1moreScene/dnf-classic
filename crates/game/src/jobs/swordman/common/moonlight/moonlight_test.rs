/// 实际转职和武器配置下验证 77 的两段及 80 的满月斩入口，检查方向修正和等级列。
#[test]
fn swordman_moonlight() -> Result<()> {
    use crate::jobs::player::PlayerCharacter;
    let a = crate::test_archive()?;
    let state = Action::for_job(State::MoonlightSlash);
    for (growth, weapon) in [
        (0, ShortSword),
        (1, LightSword),
        (2, Katana),
        (3, GreatSword),
        (4, Blunt),
    ] {
        let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], weapon.index(), 0, 60, growth)?;
        let mut skills = vec![[77, 1]];
        if growth == 2 {
            skills.push([80, 1]);
        }
        p.install_skills(&a, &skills)?;
        let facing = p.runtime.resources.facing;
        let request = |phase| StateRequest {
            state,
            arguments: vec![phase],
            priority: 1,
            sent: true,
        };
        for (i, (dir, speed, accel)) in [
            (Direction::Stopped, 200, -500),
            (facing, 300, -550),
            (facing.opposite(), 0, 0),
        ]
        .into_iter()
        .enumerate()
        {
            p.runtime.resources.input_directions[0] = dir;
            if i == 2 && growth != 2 {
                assert!(p.receive_state(&request(2)).is_err());
                continue;
            }
            p.receive_state(&request(i as i32))?;
            let r = &p.runtime;
            let axis = &r.movement.axes[0].parameters;
            assert_eq!((axis.straight_speed, axis.acceleration), (speed, accel));
            assert_eq!(
                r.resources.current_motion().unwrap().0.index,
                [61, 62, 65][i]
            );
            assert_eq!(r.movement.rate_sources, [4; 2]);
            let atk = crate::global::attack::GetCurrentAttackInfo(&r.resources.motions);
            let s = &r.skills.skills[&77];
            let percent = crate::global::skill::GetLevelData(s, i as i32, s.level, None);
            assert_eq!(atk.damage_bonus, percent - 100);
            assert_eq!(
                atk.damage as i32,
                crate::global::skill::GetLevelData(s, i as i32 + 3, s.level, None) * 100 / percent
            );
        }
        p.receive_state(&StateRequest {
            state: Action::Standing,
            arguments: vec![],
            priority: 0,
            sent: true,
        })?;
        assert!(p.effects.animations.iter().all(|e| !e.attached));
    }
    Ok(())
}
