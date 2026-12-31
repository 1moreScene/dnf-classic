#[test]
/// 五件防具逐件截断，武器使用独立比例。
fn gravity_slots() {
    assert_eq!(contribution(19, 9, false), 15);
    assert_eq!(contribution(19, 11, false), 11);
    assert_eq!(contribution(19, 15, false), 11);
    assert_eq!(contribution(19, 15, true), 1);
    assert!(!gravity(20138));
}

/// 空间 0 加上实际穿戴后取整，空间 2 独立取整，同一份列表不能重复叠加。
#[test]
fn gravity_inventory() -> Result<()> {
    use dnf_protocol::inventory::Item;
    use dnf_protocol::player::{CharacterDetails, CharacterStats, EquippedItem};
    let archive = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&archive)?;
    let equipment = [10917, 12912]
        .into_iter()
        .map(|id| EquippedItem {
            id,
            slot: catalog.0[&id].slot,
            durability: 2,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        })
        .collect();
    let mut data = PlayerData {
        actor_id: Some(1),
        details: vec![CharacterDetails {
            actor_id: 1,
            experience: 0,
            stats: CharacterStats::new(vec![0; 83])?,
            equipment,
            skills: vec![],
            creature_level: 0,
            extensions: [0; 3],
        }],
        ..Default::default()
    };
    let mut bonuses = EquipmentBonuses::default();
    assert_eq!(bonuses.refresh_gravity(&catalog, &data)?, 3);
    for (space, slot) in [(0, 41), (2, 0)] {
        data.inventory.spaces.entry(space).or_default().insert(
            slot,
            Item {
                slot,
                id: 1110,
                additional: 600,
                ..Default::default()
            },
        );
    }
    assert_eq!(bonuses.refresh_gravity(&catalog, &data)?, 8);
    assert_eq!(bonuses.ignore_attack[0], 11);
    assert_eq!(bonuses.refresh_gravity(&catalog, &data)?, 0);
    data.inventory.spaces.remove(&2);
    assert_eq!(bonuses.refresh_gravity(&catalog, &data)?, -4);
    data.details[0].equipment.clear();
    assert_eq!(bonuses.refresh_gravity(&catalog, &data)?, -7);
    assert_eq!(bonuses.ignore_attack[0], 0);
    Ok(())
}
