/// 以原公会参数核对两次疲劳、跨图重置、无资格结算、重放和等级上限。
#[test]
fn common_skill_guild_experience() -> Result<()> {
    let pvf = dnf_pvf::Archive::open(
        std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../dnf-client/Script.pvf"
        )),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let rules = dnf_pvf::guild::GuildRules::load(&pvf)?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1, 2])?;
    db.execute("UPDATE characters SET level=15", [])?;
    db.execute("INSERT INTO guilds VALUES(1,'Citris','citris')", [])?;
    db.execute("INSERT INTO guild_state(guild_id,master) VALUES(1,1)", [])?;
    db.execute("INSERT INTO guild_members VALUES(1,1,1)", [])?;
    let rates = ExperienceRates::load(&pvf)?;
    assert_eq!(rates.bonus(&db, 1, 0, 199)?, 0);
    db.execute("INSERT INTO guild_members VALUES(2,1,0)", [])?;
    db.execute("INSERT INTO guild_skills VALUES(1,201,1)", [])?;
    for job in 0..6 {
        assert_eq!(rates.bonus(&db, 1, job, 199)?, 1);
        assert_eq!(rates.bonus(&db, 2, job, 199)?, 0);
    }
    db.execute("UPDATE guild_members SET grade=4 WHERE character_id=2", [])?;
    db.execute("UPDATE guild_skills SET skill_level=20", [])?;
    assert_eq!(rates.bonus(&db, 2, 0, 199)?, 39);
    assert_eq!(rates.bonus(&db, 2, 0, u32::MAX)?, u32::MAX / 5);
    db.execute("DELETE FROM guild_members WHERE character_id=2", [])?;
    db.execute("DELETE FROM guild_skills", [])?;
    assert_eq!(rates.bonus(&db, 2, 0, 199)?, 0);
    charge(&db, &rules, 1, true)?;
    charge(&db, &rules, 1, false)?;
    let frame = settle(&db, &rules, 1, true)?.context("missing guild settlement")?;
    assert_eq!(GuildInfo::parse(&frame.body)?.experience, 7);
    assert!(settle(&db, &rules, 1, true)?.is_none());
    charge(&db, &rules, 1, true)?;
    assert!(settle(&db, &rules, 1, false)?.is_none());
    assert!(settle(&db, &rules, 1, true)?.is_none());
    charge(&db, &rules, 1, true)?;
    db.execute("UPDATE characters SET level=16", [])?;
    charge(&db, &rules, 1, true)?;
    let frame = settle(&db, &rules, 1, true)?.context("missing second guild settlement")?;
    assert_eq!(GuildInfo::parse(&frame.body)?.experience, 8);
    db.execute(
        "UPDATE guild_state SET experience=?1",
        [rules.levels[0][1] - 1],
    )?;
    charge(&db, &rules, 1, true)?;
    charge(&db, &rules, 1, false)?;
    let frame = settle(&db, &rules, 1, true)?.context("missing capped settlement")?;
    assert_eq!(
        GuildInfo::parse(&frame.body)?.experience,
        rules.levels[0][1]
    );
    charge(&db, &rules, 1, true)?;
    assert!(settle(&db, &rules, 1, true)?.is_none());
    Ok(())
}
