use super::*;

/// 真实 EQU/STK 的职业、等级、技能、设计图、脚本禁用、宠物及暂停边界，含图层逐像素比较。
#[test]
#[ignore]
fn item_icon_eligibility() -> Result<()> {
    use crate::canvas::SpriteStyle;
    use dnf_game::character::state::PauseKind;
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let catalog = assets.equipment()?;
    let mut scene = Scene::from_document(
        "test",
        dnf_pvf::ui::Document {
            encoding: "UTF-8",
            controls: vec![],
        },
        &mut assets,
    )?;
    let icon = catalog.icon(1004)?;
    let owner = crate::layout::image(
        &mut scene, &mut assets, "test", &icon.path, icon.frame, [0, 0],
    )?;
    let item = Item { id: 1004, slot: 3, additional: 123, ..Default::default() };
    scene.item_slot(owner, [0, 0], 0, 0, 3, Some(&item));
    scene.item_route(owner, 0, None, &catalog);
    let mut normal = Canvas::desktop()?;
    normal.clear(0xffffff);
    scene.draw_item_decorations(owner.0, &mut assets, &mut font, &mut normal)?;
    let mut player = dnf_game::jobs::player::PlayerCharacter::load_job(
        &assets.pvf, 0, [0.; 3], 0, 0, 1, 0,
    )?;
    scene.items.viewer = Some(Viewer::default());
    scene.disable_item_input();
    let mut actual = Canvas::desktop()?;
    for pause in [PauseKind::Partial, PauseKind::Full, PauseKind::None] {
        player.runtime.movement.pause_kind = pause;
        scene.items.bind_actor(&player);
        actual.clear(0xffffff);
        scene.draw_item_decorations(owner.0, &mut assets, &mut font, &mut actual)?;
        if pause == PauseKind::Full {
            let mut expected = Canvas::desktop()?;
            expected.pixels.copy_from_slice(&normal.pixels);
            expected.sprite_styled(
                &assets.sprite("interface/iteminventorywindow.img", 4)?,
                [0, 0],
                SpriteStyle { rgba: [255, 255, 255, 77], ..Default::default() },
            );
            assert!(expected.pixels != normal.pixels);
            assert!(actual.pixels == expected.pixels);
            scene.items.slots[0].cool_time = Some([10000, 3000]);
            actual.clear(0xffffff);
            scene.draw_item_decorations(owner.0, &mut assets, &mut font, &mut actual)?;
            super::super::quickslot::draw_icon_cool_time(
                &mut assets, &mut font, &mut expected, [0, 0], [10000, 3000],
            )?;
            assert!(actual.pixels == expected.pixels);
            scene.items.slots[0].cool_time = None;
        } else {
            assert!(actual.pixels == normal.pixels);
        }
    }
    // 4C746E 图层用 DGN 的开关，不能按“在塔内”一律遮住，也不能把装备当作 STK。
    for (dungeon, limited) in [(11000, true), (11001, false)] {
        let script = dnf_pvf::town::dungeon::DungeonScript::load(&assets.pvf, dungeon)?;
        let rates = dnf_pvf::parameter::TowerEqualization::load(&assets.pvf, &script)?;
        player.install_tower_skills(&assets.pvf, &rates, &[])?;
        scene.items.bind_actor(&player);
        let mut expected = Canvas::desktop()?;
        expected.pixels.copy_from_slice(&normal.pixels);
        if limited {
            expected.sprite_styled(
                &assets.sprite("interface/iteminventorywindow.img", 4)?,
                [0, 0],
                SpriteStyle { rgba: [255, 255, 255, 77], ..Default::default() },
            );
        }
        actual.clear(0xffffff);
        scene.draw_item_decorations(owner.0, &mut assets, &mut font, &mut actual)?;
        assert!(actual.pixels == expected.pixels, "{dungeon}");
        for id in [1004, 3037, 4041, 6515, 6516, 6518, 6519, 6524, 27044, 24] {
            assert_eq!(
                dnf_game::inventory::meets_item_requirements(
                    &catalog, &Item { id, durability: 1, ..Default::default() },
                    0, 60, PauseKind::None, scene.items.tower_consumables_only, true, |_| None,
                )?,
                !(limited && matches!(id, 1004 | 3037 | 4041)),
                "{dungeon}/{id}"
            );
        }
    }
    let allowed = |id, job, level, pet, skill| {
        dnf_game::inventory::meets_item_requirements(
            &catalog, &Item { id, durability: 1, ..Default::default() },
            job, level, PauseKind::None, None, pet, |index| {
                assert_eq!(index, 33);
                skill
            },
        )
    };
    for (id, job, level, expected) in [
        (27044, 0, 4, false), (27044, 0, 5, true), (27044, 1, 60, false),
        (4041, 0, 1, true), (4041, 1, 60, false), (5001, 0, 1, true),
        (7377, 0, 60, false), (7429, 0, 60, false), (7440, 0, 60, false),
        (3037, 0, 1, true),
    ] {
        assert_eq!(allowed(id, job, level, false, None)?, expected, "{id}");
    }
    for id in [24, 25] {
        assert!(!allowed(id, 0, 60, false, None)?);
        assert!(allowed(id, 0, 60, true, None)?);
    }
    for rank in [None, Some(0), Some(1), Some(-1)] {
        assert_eq!(allowed(28200, 0, 18, false, rank)?, rank.is_some_and(|n| n != 0));
    }
    Ok(())
}

/// 按真实注册号逐件绘制说明，解析背包图标、角标以及地面实际使用帧。
#[test]
#[ignore]
fn material_items() -> Result<()> {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut a = Assets::open(root)?;
    a.load_chinese_numbered_strings()?;
    GameUi::mount(&mut a)?;
    a.mount("dungeon-monsters-resources.json")?;
    a.mount("dungeon-breakable-resources.json")?;
    let mut font = Font::new(a.font()?)?;
    let catalog = a.equipment()?;
    let mut counts = [0; 3];
    for (&id, stk) in &catalog.1.stackables {
        let Some(material) = &stk.material else { continue };
        let (group, first) = match stk.kind.as_str() {
            "[material]" => (0, 73),
            "[material expert job]" => (1, 137),
            "[quest]" => (2, 105),
            _ => panic!("unexpected material {id}"),
        };
        counts[group] += 1;
        let dest = dnf_game::inventory::destination(&catalog, &a.pvf, id)?;
        assert_eq!((dest.space, dest.slots), (0, first..first + 32));
        assert!(stk.recovery.is_none() && !a.missing_item_icons.contains(&id), "{id}");
        for image in [stk.icon.as_ref(), stk.field_image.as_ref(), material.icon_mark.as_ref()]
            .into_iter().flatten()
        {
            a.sprite(&image.path, image.frame).with_context(|| format!("item {id}: {image:?}"))?;
        }
        let item = Item { id, slot: first, additional: dest.stack_limit, ..Default::default() };
        render_item_info(&mut a, &mut font, &item, 0, None, false)
            .with_context(|| format!("item description {id}"))?;
    }
    assert_eq!(counts, [376, 142, 395]);
    Ok(())
}

/// 用工作区原始客户端逐项构建说明，检查未翻译键、特殊格式与跨表引用。
#[test]
#[ignore]
fn all_item_descriptions() -> Result<()> {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut a = Assets::open(root)?;
    a.load_chinese_numbered_strings()?;
    GameUi::mount(&mut a)?;
    let mut font = Font::new(a.font()?)?;
    let catalog = a.equipment()?;
    let viewer = Viewer {
        level: 1,
        ..Default::default()
    };
    let mut failures = std::collections::BTreeMap::new();
    for &id in catalog.0.keys().chain(catalog.1.stackables.keys()) {
        let item = Item {
            id,
            ..Default::default()
        };
        let hit = ItemHover {
            cash_slot: None,
            store_price: None,
            context: 1,
            space: 0,
            slot: 9,
            item: Some(item.clone()),
            after: 0,
            another: false,
            pending: false,
            position: [334, 206],
        };
        for detailed in [false, true] {
            if let Err(err) =
                content::populate(&mut a, &mut font, &item, &hit, &viewer, detailed)
            {
                failures.entry(format!("{err:#}")).or_insert(id);
            }
        }
    }
    anyhow::ensure!(failures.is_empty(), "{failures:?}");
    Ok(())
}
