use super::*;

/// 阈值比较由 MentorRules 负责。击杀与通关分开测试，返还比例不能改为十进制整除。
#[test]
fn mentor_rounding() -> Result<()> {
    assert_eq!(bonus(99, 1, false), 0);
    assert_eq!(bonus(99, 1, true), 1);
    assert_eq!(bonus(99, 0, true), 0);
    assert_eq!(bonus(159, 10, true), 15);
    assert_eq!(bonus(u32::MAX, 10, false), u32::MAX / 10);
    assert_eq!((1000. * ratio(1, 1, 5)?) as u32, 19);
    assert_eq!((1000. * ratio(10, 2, 5)?) as u32, 119);
    assert_eq!((1000. * ratio(10, 1, 10)?) as u32, 104);
    assert!(ratio(1, 1, 0).is_err());
    Ok(())
}

/// 角色上限、账号共享上限、跨游戏日、师父余额和已用疲劳共同限制返还。
#[test]
fn mentor_settlement_atomic() -> Result<()> {
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rules = MentorRules::load(&pvf)?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1, 2, 3, 4])?;
    db.execute("UPDATE characters SET level=18,used_fatigue=60,cumulative_fatigue=100 WHERE character_id IN (1,4)", [])?;
    db.execute(
        "INSERT INTO character_progress(character_id,gold) VALUES(1,0),(4,2147483644)",
        [],
    )?;
    db.execute(
        "INSERT INTO mentor_relations(student_id,mentor_id,experience) VALUES(2,1,880),(3,1,880)",
        [],
    )?;
    let pending = |student, mentor| {
        db.execute(
        "INSERT INTO mentor_contributions(student_id,mentor_id,gold,fatigue) VALUES(?1,?2,1000,200)",
        [student,mentor],
    )
    };
    let balance = |mentor| {
        db.query_row(
        "SELECT gold,used_fatigue,cumulative_fatigue FROM characters JOIN character_progress USING(character_id)
         WHERE character_id=?1", [mentor], |r| Ok((r.get::<_,u32>(0)?,r.get::<_,u16>(1)?,r.get::<_,u16>(2)?)),
    )
    };
    pending(2, 1)?;
    assert_eq!(
        settle(&db, &rules, 2, |_| true)?,
        Some(MentorReward {
            mentor_id: 1,
            source: "角色2".into(),
            gold: 119,
            fatigue: 10,
        })
    );
    assert_eq!(balance(1)?, (119, 50, 100));
    assert_eq!(settle(&db, &rules, 2, |_| true)?, None);
    pending(3, 1)?;
    let reward = settle(&db, &rules, 3, |id| id != 2)?.unwrap();
    assert_eq!((reward.gold, reward.fatigue), (109, 0));
    assert_eq!(balance(1)?, (228, 50, 100));

    // 同账号换成另一位师父，前一角色已使用的额度仍然计入账号总额。
    db.execute(
        "UPDATE mentor_relations SET mentor_id=4 WHERE student_id=3",
        [],
    )?;
    db.execute("UPDATE mentor_account_fatigue SET amount=28", [])?;
    pending(3, 4)?;
    let reward = settle(&db, &rules, 3, |_| true)?.unwrap();
    assert_eq!((reward.gold, reward.fatigue), (3, 2));
    assert_eq!(balance(4)?, (i32::MAX as u32, 58, 100));
    pending(3, 4)?;
    assert!(settle(&db, &rules, 3, |_| true)?.is_none());
    db.execute("UPDATE mentor_daily_fatigue SET day=day-1", [])?;
    db.execute("UPDATE mentor_account_fatigue SET day=day-1", [])?;
    db.execute(
        "UPDATE characters SET used_fatigue=3 WHERE character_id=4",
        [],
    )?;
    pending(3, 4)?;
    let reward = settle(&db, &rules, 3, |_| true)?.unwrap();
    assert_eq!((reward.gold, reward.fatigue), (0, 3));
    assert_eq!(balance(4)?, (i32::MAX as u32, 0, 100));
    let totals = db.query_row(
        "SELECT (SELECT amount FROM mentor_account_fatigue WHERE account_id=1),
                (SELECT amount FROM mentor_daily_fatigue WHERE character_id=4)",
        [],
        |r| Ok((r.get::<_, u16>(0)?, r.get::<_, u16>(1)?)),
    )?;
    assert_eq!(totals, (3, 3));
    // 进入下一游戏日后师父尚无消耗，仍切换到本日，零返还不占额度。
    db.execute("UPDATE mentor_daily_fatigue SET day=day-1", [])?;
    db.execute("UPDATE mentor_account_fatigue SET day=day-1", [])?;
    pending(3, 4)?;
    assert_eq!(settle(&db, &rules, 3, |_| true)?, None);
    let totals = db.query_row(
        "SELECT d.amount,a.amount FROM mentor_daily_fatigue d
         JOIN mentor_account_fatigue a USING(day)
         WHERE d.character_id=4 AND a.account_id=1 AND a.day=?1",
        [crate::stamina::day(crate::avatar::now()?)],
        |r| Ok((r.get::<_, u16>(0)?, r.get::<_, u16>(1)?)),
    )?;
    assert_eq!(totals, (0, 0));

    // 错误时保留原贡献，修复后才可结算。离线消费不留给下一次重登。
    pending(2, 1)?;
    db.execute("UPDATE characters SET level=1 WHERE character_id=1", [])?;
    assert!(settle(&db, &rules, 2, |_| true).is_err());
    assert_eq!(balance(1)?, (228, 50, 100));
    db.execute("UPDATE characters SET level=18 WHERE character_id=1", [])?;
    assert_eq!(settle(&db, &rules, 2, |_| true)?.unwrap().gold, 109);
    pending(2, 1)?;
    assert!(settle(&db, &rules, 2, |id| id != 1)?.is_none());
    assert!(settle(&db, &rules, 2, |_| true)?.is_none());
    assert_eq!(balance(1)?, (337, 40, 100));
    Ok(())
}

/// 59 级差一点到上限，累计经验只加一点，击杀分项仍显示计算值，60 级 SP 一次性发放。
#[test]
fn mentor_progress_at_cap() -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1, 2])?;
    let mut store = Store::open(
        &fixture.path,
        &crate::Resources::Files(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        ),
    )?;
    db.execute("UPDATE characters SET level=60 WHERE character_id=1", [])?;
    db.execute("UPDATE characters SET level=59 WHERE character_id=2", [])?;
    db.execute(
        "INSERT INTO mentor_relations(student_id,mentor_id,experience) VALUES(2,1,880)",
        [],
    )?;
    let previous = store.progression.earned_sp(59)?;
    db.execute(
        "INSERT INTO character_progress(character_id,experience,skill_points,sp_awarded_level)
         VALUES(2,211790100,?1,59)",
        [previous],
    )?;
    let mut actors = store.list(1)?.into_iter();
    let mut master = crate::Session::new(1, Default::default());
    master.account = Some(1);
    master.selected = actors.next();
    master.town_announced = true;
    master.outbox = Some(Default::default());
    store.world.register(&master)?;
    let mut student = actors.next().unwrap();
    assert_eq!(student.id, 2);
    store.load_character_document(student.character.job)?;
    assert!(store.leases.insert(2));
    let tx = store.database.unchecked_transaction()?;
    let mentor = store.mentor_bonus(&tx, student.id, 20, false)?;
    assert_eq!(mentor, 2);
    let (award, frames) =
        store.stage_experience(&tx, &mut student, 2, 20 + mentor, [5, mentor], None)?;
    assert_eq!((award.gained, award.points), (1, 3481 - previous));
    let progress = dnf_protocol::inventory::Progress::parse(&frames[0].body)?;
    assert_eq!(
        (progress.level, progress.experience, progress.skill_points),
        (60, 211790101, 3481)
    );
    assert_eq!(
        (
            progress.party_experience,
            progress.master_apprentice_experience
        ),
        (5, 2)
    );
    let (award, frames) = store.stage_experience(&tx, &mut student, 2, 0, [0; 2], None)?;
    assert_eq!((award.gained, award.points), (0, 0));
    assert!(frames.is_empty());
    tx.commit()?;
    Ok(())
}
