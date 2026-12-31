/// 强拳原 EQU 的整张 LAY 经公共缓存装入，重施、隐藏与撤销在双消费者前保持一致。
#[test]
fn noirpera_fighter_temporary_equipment_cache() -> Result<()> {
    use crate::character::action_entry::ActionMotion;
    let pvf = crate::test_archive()?;
    let mut cache = TemporaryEquipment::default();
    let path = cache.cache(
        &pvf,
        "equipment/character/fighter/custom/slowdownpowerup.equ",
        1,
    )?;
    let motion = BodyMotion {
        action: ActionMotion::Extra,
        index: 54,
    };
    assert_eq!(cache.layers(motion).count(), 0);
    cache.activate(&path, true)?;
    let layer = cache.layers(motion).next().unwrap();
    assert_eq!((layer.0, layer.1, layer.2), (2800, 3, [0; 2]));
    assert!(layer.3.ends_with("/skill_slowdownpowerup/dashpunch.ani"));
    assert!(!layer.4.frames.is_empty());
    cache.activate(&path, true)?;
    assert_eq!(cache.layers(motion).count(), 1);
    cache.set_hidden_layers(BTreeSet::from([2800]));
    assert_eq!(cache.layers(motion).count(), 0);
    cache.set_hidden_layers(BTreeSet::new());
    assert_eq!(cache.layers(motion).count(), 1);
    cache.activate(&path, false)?;
    assert_eq!(cache.layers(motion).count(), 0);
    Ok(())
}

/// CNAdor2 的原 MageFireGlow 内嵌 LAY 不需要角色职业枚举，可按怪物动作表的原标签访问。
#[test]
fn noirpera_equipment_monster_inline() -> Result<()> {
    let pvf = crate::test_archive()?;
    let mut cache = TemporaryEquipment::default();
    let path = cache.cache(&pvf, "equipment/monster/spirit/magefireglow.equ", 255)?;
    cache.activate(&path, true)?;
    let layer = cache
        .layers_at("[attack motion]", 1)
        .next()
        .context("missing inline monster attack layer")?;
    assert_eq!((layer.0, layer.1, layer.2), (1000, 2, [0; 2]));
    assert!(layer.3.ends_with("/magefireglow/attack2start.ani"));
    assert!(!layer.4.frames.is_empty());
    assert!(
        cache
            .layers_at("[etc motion]", 3)
            .next()
            .unwrap()
            .3
            .ends_with("/magefireglow/attack2loop.ani")
    );
    cache.activate(&path, false)?;
    assert_eq!(cache.layers_at("[attack motion]", 1).count(), 0);
    Ok(())
}
