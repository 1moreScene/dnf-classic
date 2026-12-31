use super::*;

/// 同一施法者的 05h 中断、重复进入与关闭跟随均走真实状态入口，确认技能变化只在站立时发生。
#[test]
fn follow_and_reentry() -> Result<()> {
    let a = archive()?;
    for host in [true, false] {
        let mut p = player(&a, &[[30, 1], [37, 1], [29, 1]])?;
        p.runtime.controlling = host;
        for args in [vec![30], vec![30, 2], vec![37, 0], vec![47], vec![]] {
            assert!(state(&mut p, CharacterState::Buff, args).is_err());
        }
        let mp = p.usage.mp.value;
        for (id, flag, standing, active) in [
            (30, 1, false, false),
            (30, 1, true, true),
            (30, 0, true, false),
            (37, 1, true, true),
            (29, 1, true, true),
            (29, 1, true, true),
        ] {
            let args = if id == 30 { vec![id, flag] } else { vec![id] };
            state(&mut p, CharacterState::Buff, args)?;
            if standing {
                state(&mut p, CharacterState::Standing, vec![])?;
            }
            assert_eq!(p.runtime.common_skills.active(id), active);
            assert_eq!(mp, p.usage.mp.value);
            println!(
                "P7 buff {host} {id} {flag} {:?} {active} {mp} {}",
                p.runtime.action.state,
                p.effects.animations.len()
            );
        }
        p.leave_room_objects(400)?;
        p.clear_object_effects()?;
        println!(
            "P7 clear {host} {:?} {}",
            p.runtime.action.state,
            p.effects.animations.len()
        );
    }
    Ok(())
}
