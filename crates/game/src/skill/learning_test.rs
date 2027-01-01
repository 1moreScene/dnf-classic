/// 六职业共用两种费用和八级转职上限，不能按二十行效果表授予额外等级。
#[test]
fn guild_skills_purchase_levels() -> Result<()> {
    let pvf = crate::test_archive()?;
    for job in 0..6 {
        let mut actor = Character {
            slot: 0, name: String::new(), job, growth: 0, level: 1, pvp_grade: 0, appearance: vec![],
        };
        for (id, first) in [(common::GUILD_STATUS_UP, 2), (common::EXPERIENCE_UP, 1)] {
            let mut data = load(&pvf, job, id.try_into()?)?;
            for growth in [0, 1, 2, 3, 4, 0x11, 0x12, 0x13, 0x14] {
                actor.growth = growth;
                for old in 0..8 {
                    let purchase = prepare_guild_skill(&data, &actor, old).unwrap();
                    assert_eq!(purchase.required_level, first + 2 * u16::from(old));
                    assert_eq!((purchase.points, purchase.gold), (1, 100_000));
                }
                assert_eq!(prepare_guild_skill(&data, &actor, 8), Err(0x12));
            }
            data.learning.required_level_range = None;
            assert_eq!(prepare_guild_skill(&data, &actor, 0), Err(0x15));
        }
    }
    Ok(())
}

/// 职业表只在本次请求内共享，说明原文与角色使用的解析结果必须来自同一份 SKL。
#[test]
fn skill_documents_for_job_and_preview() -> Result<()> {
    let pvf = crate::test_archive()?;
    assert!(SkillDocuments::for_job(&pvf, u32::MAX)?.is_none());
    let mut docs = SkillDocuments::for_job(&pvf, 0)?.unwrap();
    assert!(docs.script(u32::MAX)?.is_none());
    assert!(docs.get(-1).is_err());
    let raw = docs.script(5)?.unwrap();
    let first = std::ptr::from_ref(docs.get(5)?);
    assert_eq!(&dnf_pvf::skill::SkillDocument::parse(&raw)?, docs.get(5)?);
    assert_eq!(first, std::ptr::from_ref(docs.get(5)?));
    let mut batch = load_batch(&pvf, 0);
    assert_eq!(batch(5)?, SkillDataTables::from_document(docs.get(5)?, 0, 0)?);
    assert!(batch(u8::MAX).is_err());
    assert_eq!(batch(1)?, load_for_mode(&pvf, 0, 1, 0)?);
    assert_eq!(batch(5)?, load(&pvf, 0, 5)?);
    let guard = docs.get(1)?;
    assert_ne!(guard, &dnf_pvf::skill::SkillDocument::parse(&raw)?);
    Ok(())
}

/// 固伤基数先按原有顺序截断乘法，再拒绝除零与有符号溢出。
#[test]
fn normalized_power_boundaries() {
    use crate::skill::normalized_power;
    assert_eq!(normalized_power(3, 2), Some(66));
    assert_eq!(normalized_power(0, 1), None);
    assert_eq!(normalized_power(100, i32::MAX), Some(-1));
    assert_eq!(normalized_power(-1, 1 << 29), None);
}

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
