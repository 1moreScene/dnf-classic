/// 换位已由连接确认、升级属性仍在传输时，命令 127 只取新技能槽与本连接掩码。
#[test]
fn review_boss_skill_snapshot() -> Result<()> {
    let mut data = PlayerData {
        stats_outdated: true,
        skill_info: Some(dnf_protocol::skill::SkillInfo {
            skills: vec![[0, 13, 1], [174, 14, 2]],
            ..Default::default()
        }),
        ..Default::default()
    };
    let mask = 0x5566;
    assert!(LoadingValues::from_player(&data).is_err());
    assert_eq!(LoadingValues::skill_value(&data, mask)?, u32::from(mask));
    data.skill_info.as_mut().unwrap().swap([0, 216]);
    assert_eq!(
        LoadingValues::skill_value(&data, mask)?,
        (216 * 14) ^ u32::from(mask)
    );
    Ok(())
}
