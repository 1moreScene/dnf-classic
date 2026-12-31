/// 7867F8 的分类 6 只替换旧暗抗。受体同时持有本职 30 号召唤兽跟随，其属性和时钟保持独立。
#[test]
fn dark_moon_same_number() -> Result<()> {
    use crate::jobs::player::PlayerCharacter;
    let a = crate::test_archive()?;
    let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 1, 0, 60, 2)?;
    let mut other = PlayerCharacter::load_job(&a, 3, [0.; 3], 1, 0, 60, 0)?;
    p.install_skills(&a, &[[30, 3]])?;
    other.install_skills(&a, &[[30, 1]])?;
    let target = [0x111, 22];
    p.runtime.network_identity = Some([0x111, 11]);
    other.runtime.network_identity = Some(target);
    for (state, arguments) in [(Action::Buff, vec![30, 1]), (Action::Standing, vec![])] {
        other.receive_state(&StateRequest { state, arguments, priority: 1, sent: true })?;
    }
    let skill = &p.runtime.skills.skills[&SKILL];
    let moon = Moon {
        values: [0, 1, 2].map(|col| crate::global::skill::GetLevelData(skill, col, skill.level, None)),
        ..Default::default()
    };
    let own_clock = other.runtime.common_skills.effect_clock(30, 0);
    assert!(own_clock.is_some());
    for (ally, value) in [(true, 9.), (false, -15.)] {
        moon.apply(&mut p.runtime, target, ally)?;
        let effect = p.runtime.common_skills.area_changes.pop().unwrap();
        effect.apply(&mut other.runtime)?;
        let c = &other.runtime.common_skills;
        assert_eq!(c.changes().filter(|v| v.kind == 22).map(|v| v.value).collect::<Vec<_>>(), [value]);
        assert_eq!(c.effect_clock(30, 0), own_clock);
        assert_eq!(c.status_changes(0).map(|(v, _, _)| v.kind).collect::<Vec<_>>(), [5, 32, 3]);
    }
    other.disenchant()?;
    assert!(!other.runtime.common_skills.changes().any(|v| v.kind == 22));
    Ok(())
}
