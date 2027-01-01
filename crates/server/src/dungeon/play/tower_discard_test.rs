/// 读取真实附着类型。手动丢弃与塔内使用道具的限制分开，换层同时回收 UID 和原实例。
#[test]
fn tower_discard() -> Result<()> {
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let kind = |id, slot, sealed| {
        let item = Item {
            id,
            slot,
            sealed,
            ..Default::default()
        };
        discard_kind(&catalog, &pvf, &item, true)
    };
    for (&id, stk) in catalog.1.stackables.range(6500..7000) {
        let slot = dnf_game::inventory::stackable_destination(stk)?.slots.start;
        assert_eq!(kind(id, slot, 0), Some(DiscardKind::Destroy), "{id}");
    }
    assert_eq!(kind(4183, 105, 0), Some(DiscardKind::Destroy));
    assert_eq!(kind(4183, 3, 0), None);
    assert_eq!(kind(1, 41, 0), None);
    assert_eq!(kind(3037, 73, 0), Some(DiscardKind::Drop));
    assert_eq!(kind(1110, 41, 0), Some(DiscardKind::Drop));
    assert_eq!(kind(27044, 9, 0), Some(DiscardKind::Destroy));
    assert_eq!(kind(27044, 9, 1), Some(DiscardKind::Drop));
    // 仍封装的稀有度 2 称号和稀有度 3 拳套都不能因落地失败而进入销毁分支。
    assert_eq!(kind(26231, 9, 1), None);
    assert_eq!(kind(30246, 9, 1), None);

    let maps = MapCatalog::load(&pvf)?;
    let gate = WorldMap::load(&pvf, 100)?;
    for dungeon_index in [11000, 11001] {
        let mut entry = DungeonEntry::select(
            &pvf,
            &gate,
            60,
            SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        entry.notify(&pvf, &maps, &entry.tower_info().unwrap().frame()?)?;
        let mut state = Combat::default();
        state.tower_map(&mut entry, &pvf, &maps, 1)?;
        entry.release_loading()?;
        assert!(state.advance_tower_stage(1));
        let pos = entry.room().unwrap().start.position;
        let item = Item {
            id: 3037,
            slot: 73,
            additional: 2,
            ..Default::default()
        };
        let fields = catalog.item_info(&pvf, item.id)?;
        let instance = Instance {
            destination: destination(&catalog, &pvf, item.id)?,
            routing: super::super::rewards::loot::Routing::read(&fields, true, 0),
            item,
            look: 0,
            acquired: 0,
            expires: 0,
        };
        state.next_drop = 1;
        state.transferred.insert(1, instance);
        state.ground.insert(
            1,
            (
                pos,
                GroundItem {
                    uid: 1,
                    index: 3037,
                    additional: 2,
                    durability: 0,
                    enhance: 0,
                    value: 0,
                    owner: u16::MAX,
                },
            ),
        );
        assert!(state.tower_map(&mut entry, &pvf, &maps, 1).is_err());
        assert!(state.ground.contains_key(&1) && state.transferred.contains_key(&1));
        state.alive.clear();
        assert!(state.advance_tower_stage(2));
        state.tower_map(&mut entry, &pvf, &maps, 1)?;
        assert!(state.ground.is_empty() && state.transferred.is_empty());
        assert_eq!(state.next_drop, 1);
    }
    Ok(())
}
