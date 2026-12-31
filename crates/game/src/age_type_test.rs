/// 核对入口初态、两个有符号边界、测试账号、真实 PVF 的大区号以及切回普通频道。
#[test]
fn client_age_type_channel() -> anyhow::Result<()> {
    let pvf = crate::test_archive()?;
    let groups = dnf_pvf::channel::light_servers(&pvf)?;
    assert_eq!(groups, BTreeSet::from([8]));
    assert_eq!(AgeType::default(), AgeType::Teen);
    for (age, kind, suffix) in [
        (-1, 2, "TN"),
        (14, 2, "TN"),
        (15, 0, "18"),
        (17, 0, "18"),
        (18, 1, ""),
        (20, 1, ""),
    ] {
        let selected = AgeType::for_channel(age, "123", 0, &groups);
        assert_eq!(selected as i32, kind);
        assert_eq!(selected.suffix(), suffix);
    }
    for id in ["TESTMAN111", "DNFtest248", "dnftest249", "dnftest250"] {
        assert_eq!(AgeType::for_channel(20, id, 0, &groups), AgeType::Teen);
    }
    for (group, expected) in [(8, AgeType::Teen), (0, AgeType::Adult)] {
        assert_eq!(
            AgeType::for_channel(AgeType::CITRIS_USER_AGE, "dnftest2500", group, &groups),
            expected
        );
    }
    Ok(())
}
