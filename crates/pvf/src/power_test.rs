#[test]
/// 核对本地完整脚本，负数增益与两个入场参数不被截断。
fn power_rules() -> Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    if !path.is_file() {
        return Ok(());
    }
    let a = Archive::open(path, &Default::default())?;
    let p = PowerRules::load(&a)?;
    assert_eq!(
        (p.cost, p.guild_level, p.quest, p.level, p.age),
        (0, 1, 101, 40, 12)
    );
    assert_eq!(p.random_buffs.len(), 8);
    assert!(p.random_buffs[0].percent);
    assert_eq!(p.random_buffs[0].amounts, [-4., -8., -12., -20.]);
    assert_eq!(p.random_buffs[7].amounts, [4., 8., 12., 20.]);
    let text = String::from_utf8(a.read("etc/power.etc")?)?;
    let decimal = PowerRules::parse(text.replacen("-20", "-20.5", 1).as_bytes())?;
    assert_eq!(decimal.random_buffs[0].amounts[3], -20.5);
    assert_eq!(p.values["[power war dungeon info]"], [2, 7]);
    assert!(
        PowerRules::parse(b"[random buff info] 1 2 [/random buff info] [power parameter end]")
            .is_err()
    );
    Ok(())
}
