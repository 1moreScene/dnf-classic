/// 703920、722D1B 共用 30 台上限。在计数写回后检查快捷栏与按键，随后推进至实际设置快照。
#[test]
fn phase6_robot_limit_both_jobs() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        for id in [27, 28, 29, 63] {
            for count in [29, 30] {
                let mut p = actor(&a, job, false, true, &[[id, 1]])?;
                let slot = p.skill_environment.bindings.shortcuts[0];
                p.runtime.skill_input.entries[0] = Some(i32::from(id));
                p.gunner_actions.ordnance.as_mut().unwrap().robots = count;
                let before = p.usage.mp.value;
                let enabled = p.shortcut_status(i32::from(id), 0).reason.is_none();
                assert_eq!(enabled, count < 30, "预览 {job}/{id}/{count}");
                let mut keys = BindingInputContext::default();
                let mut installed = false;
                for t in (20..=3400).step_by(20) {
                    let pressed = t == 20 || id == 28 && t <= 1600;
                    frame(&mut p, &mut keys, t, pressed.then_some(slot))?;
                    let pending = p.gunner_actions.ordnance.as_ref().unwrap().pending.get();
                    if let Some(robot) = pending {
                        assert!(count < 30, "满额仍发出 {job}/{id}");
                        assert!(id != 28 || t > 1600);
                        println!("设置 {job}/{id}/{count} {} {t}", robot.model.template());
                        installed = true;
                        break;
                    }
                    if count == 30 {
                        assert_eq!(p.usage.mp.value, before, "满额耗蓝 {job}/{id}");
                        assert_eq!(p.runtime.action.state, crate::character::state::CharacterState::Standing);
                    }
                }
                assert_eq!(installed, count < 30, "设置 {job}/{id}/{count}");
                if !installed {
                    println!("拒绝 {job}/{id}/{count}");
                }
            }
        }
    }
    Ok(())
}
