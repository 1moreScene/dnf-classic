/// 4E4970 首秒与过期边界，起点按有符号毫秒回绕，最后用技能 73 的 S0 计算百分比。
#[test]
fn swordman_repeat_boundaries() -> Result<()> {
    use crate::jobs::player::PlayerCharacter;
    let a = crate::test_archive()?;
    let mut p = PlayerCharacter::load_job(&a, 0, [350., 225., 0.], Katana.index(), 0, 60, 1)?;
    p.install_skills(&a, &[[73, 1]])?;
    let mut v = Values {
        skills: &p.runtime.skills,
        modifier: &mut p.skill_environment.modifier,
    };
    let mut illusion = Illusion::default();
    for start in [0, i32::MAX - 500] {
        illusion.presses.reset(start);
        illusion.presses.press(start);
        for (delta, expected) in [(0, 0), (250, 57), (333, 42), (1000, 14), (1001, 0)] {
            let (_, power) = illusion.combo(start.wrapping_add(delta), Katana, &mut v)?;
            assert_eq!(power, expected, "start={start} delta={delta}");
        }
    }
    // 78F08B 攻击与技能重按同帧到达，只写入一个事件，持续按住不再次计数。
    let entries = &mut p.runtime.skill_input.entries;
    let pos = entries.iter().position(|id| *id == Some(73)).unwrap();
    entries.swap(pos, 0);
    p.receive_state(&StateRequest {
        state: Action::for_job(State::IllusionSlash),
        arguments: vec![0],
        priority: 1,
        sent: true,
    })?;
    let mut device = crate::input::BindingInputContext::default();
    let bindings = &p.skill_environment.bindings;
    device.primary.set_key(bindings.shortcuts[0], true);
    device
        .primary
        .set_key(bindings.keys[&(LogicalKey::Attack as i32)].key, true);
    for now in [10, 20] {
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut device, &mut p.runtime, true);
        p.update(now, &keys, None)?;
    }
    let elapsed = crate::global::object::GetObjectTime(&p.runtime);
    let presses = &mut p.swordman_mut()?.techniques.illusion.presses;
    assert_eq!(presses.integer(elapsed, 1000.), 50_000);
    Ok(())
}
