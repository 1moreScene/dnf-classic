/// 19h 不含被击位置，16h 传递发射点和八字节速度。主动设置机器人仍须同时符合 05 指定的落点。
#[test]
fn mechanic_crisis_peer_packet() -> Result<()> {
    use crate::character::skill_use::SkillUseNotification;
    let a = crate::test_archive()?;
    let mut p = PlayerCharacter::load_job(&a, 2, [315., 240., 0.], 0, 0, 60, 3)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = false;
    p.objects.install_scene(owner, true, [].into());
    p.install_skills(&a, &[[27, 5], [42, 1]])?;
    p.receive_skill_use(&SkillUseNotification {
        skill: 42, level: 1, remaining_mp: p.usage.mp.value, run_skill_hooks: false,
    })?;
    let viewer = p.gunner_actions.ordnance.as_ref().unwrap().mechanic.crisis.get().context("missing crisis authorization")?;
    let mut owner_robot = viewer;
    owner_robot.origin[0] += 3;
    owner_robot.origin[1] -= 1;
    owner_robot.launch = Some((9, crate::jobs::gunner::mechanic::robots::launch_data(|| 7)));
    let wire = owner_robot.packet(owner, 0, [0x211, 9], 0);
    assert_eq!(viewer.accepts(&wire), Some(None));
    let mut invalid = wire.clone();
    invalid.monsters[0].position[2] = -1;
    assert_eq!(viewer.accepts(&invalid), None);
    let mut invalid = wire.clone();
    invalid.monsters[0].data[7] = 0;
    assert_eq!(viewer.accepts(&invalid), None);
    let mut placed = viewer;
    placed.launch = None;
    owner_robot.launch = None;
    assert_eq!(placed.accepts(&owner_robot.packet(owner, 0, [0x211, 9], 0)), None);
    Ok(())
}
