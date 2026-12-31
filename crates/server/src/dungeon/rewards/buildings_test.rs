/// 依照正式 EQU 的 creation rate 构建索引并验证首次抽取和复用。
#[test]
fn breakable_equipment_pool() -> Result<()> {
    use rand::{SeedableRng, rngs::StdRng};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(1);
    let id = rules
        .object_equipment(&pvf, 20, 0, [5, 5], &mut rng)?
        .context("empty equipment pool")?;
    let path = relative("equipment/equipment.lst", &rules.buildings.equipment[&id])?;
    let fields = ItemFields::parse(&pvf.read(&path)?)?;
    assert!(fields.number("[creation rate]").unwrap() > 0);
    assert!((15..25).contains(&fields.number("[grade]").unwrap()));
    let mut other = RewardRules::load(&pvf)?;
    other.object_equipment(&pvf, 20, 0, [5, 5], &mut rng)?;
    assert!(std::sync::Arc::ptr_eq(
        other.buildings.pool.as_ref().unwrap(),
        rules.buildings.pool.as_ref().unwrap()
    ));
    Ok(())
}
