/// 用登记表逐条解析各自的心情、分级和物品偏好。
#[test]
fn npc_favor_rules() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let c = NpcFavorCatalog::load(&a)?;
    assert_eq!(c.rules.len(), 38);
    assert_eq!((c.settings.level(3000), c.settings.level(3001)), (3, 4));
    let r = &c.rules[&1];
    assert_eq!(r.delta(2, 2, 0, "food", 5), (36, false));
    assert_eq!(r.delta(2, 0, 0, "food", 4), (0, true));
    assert_eq!(r.delta(2, 2, 0, "cloth stuff", 5), (-50, false));
    Ok(())
}
