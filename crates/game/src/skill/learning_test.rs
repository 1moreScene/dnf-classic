/// 98B768 普通导师与阿尔伯特按不同的适用转职筛选，同一技能的本职价格不受影响。
#[test]
fn swordman_steal_learning() -> Result<()> {
    let pvf = crate::test_archive()?;
    let mut c = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0x11,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    let mut info = SkillInfo {
        sp: 100,
        ..Default::default()
    };
    for (id, cap, need, cost) in [
        (31, 10, 24, 59),
        (32, 5, 24, 59),
        (41, 5, 24, 59),
        (50, 10, 29, 49),
    ] {
        let data = load(&pvf, 0, id)?;
        assert_eq!(steal_offered(&pvf, 0, id)?, id != 32);
        assert_eq!(steal_limit(&data, c.growth), Some(cap));
        assert_eq!(teacher_limit(&data, c.growth), None);
        assert_eq!(student_level(&data, c.growth, 0), Some(need));
        assert_eq!(price(&data, &c, 0), Some(cost));
        c.level = need as u8 - 1;
        assert_eq!(prepare(&data, id, &c, &info), Err(1250));
        c.level += 1;
        if id == 41 {
            assert_eq!(prepare(&data, id, &c, &info), Err(13060));
            info.skills.push([0, 25, 5]);
        }
        assert_eq!(prepare(&data, id, &c, &info).unwrap().sp, 100 - cost);
    }
    let native = load(&pvf, 0, 7)?;
    assert_eq!(steal_limit(&native, 1), None);
    assert_eq!(price(&native, &c, 0), Some(30));
    Ok(())
}
