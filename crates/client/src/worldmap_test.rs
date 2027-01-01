/// 用真实选图检查可选难度、解锁限制、命令 16 和入场后的档位，另测 B07940 的两端。
#[test]
fn worldmap_difficulty_selection() -> Result<()> {
    use dnf_game::dungeon::DungeonEntry;
    assert_eq!(worldmap_difficulty(10999, 2), Some(2));
    assert_eq!(worldmap_difficulty(11000, 2), None);
    assert_eq!(worldmap_difficulty(11999, 2), None);
    assert_eq!(worldmap_difficulty(12000, 2), Some(2));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("town-resources.json")?;
    assets.mount("town-area-resources.json")?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    let tutorial = DungeonEntry::tutorial(&assets.pvf, 60)?;
    assert_eq!(tutorial.selected_difficulty(), None);
    for (gate, id, expected) in [
        (1, 1, Some(0)),
        (1, 1, Some(1)),
        (100, 11000, None),
        (100, 11001, None),
    ] {
        let mut map = Selection::load(&assets, gate, 60, 0, |_| false)?;
        let index = map.dungeons.iter().position(|d| d.id == id).context("缺少选图入口")?;
        map.select(index);
        if expected != Some(0) {
            map.permissions.insert(id, 3);
        }
        assert_eq!(map.change_difficulty(true), expected == Some(1));
        if expected.is_none() {
            // 即使有上次选图留下的难度，也不能借此切换档位、发包或叠加难度遮罩。
            map.difficulty = 3;
            assert!(!map.change_difficulty(false));
        }
        let request = map.request().context("未生成选图请求")?;
        assert_eq!(request.dungeon_difficulty, expected.unwrap_or_default());
        let entry = DungeonEntry::select(&assets.pvf, &map.map, 60, request)?;
        assert_eq!(entry.selected_difficulty(), expected);
        assert_eq!(entry.difficulty(), expected.unwrap_or_default());
        let mut scene = Scene::from_document(
            "worldmap",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.enable_wide_preview();
        map.build(&mut scene, &mut assets, &mut font)?;
        for name in ["worldmap-prev", "worldmap-next"] {
            assert_eq!(scene.find(name).is_ok(), expected.is_some());
        }
        assert_eq!(scene.find("worldmap-difficulty").is_ok(), expected == Some(1));
    }
    Ok(())
}

/// 通知 27 逐席判定，切换模式时按编号保留同一个地下城和难度。
#[test]
fn hellparty_selection_limits() -> Result<()> {
    use dnf_protocol::town::WorldMapSelection;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut map = Selection::load(&assets, 1, 60, 0, |_| true)?;
    for seat in [0u16, 3, u16::MAX] {
        let [lo, hi] = seat.to_le_bytes();
        let body = [19, 0, 0, 0, 1, 1, lo, hi];
        let notice = WorldMapSelection::parse(&body)?;
        assert_eq!(notice.body()?, body);
        map.apply_hell_selection(&notice, [60, 52].into_iter());
        assert!(!map.toggle_hell());
    }
    let notice = WorldMapSelection::parse(&[19, 0, 0, 0, 1, 0])?;
    map.apply_hell_selection(&notice, [58, 51].into_iter());
    assert!(!map.toggle_hell());
    map.apply_hell_selection(&notice, [58, 52].into_iter());
    assert!(map.toggle_hell());
    assert_eq!(map.request().unwrap().mode, 1);
    map.difficulty = 2;
    map.submitted = true;
    assert!(!map.toggle_hell());
    map.submitted = false;
    assert!(map.toggle_hell());
    let request = map.request().unwrap();
    assert_eq!(
        (
            request.dungeon_index,
            request.dungeon_difficulty,
            request.mode
        ),
        (1500, 2, 0)
    );
    let mut locked = Selection::load(&assets, 1, 60, 0, |_| false)?;
    locked.apply_hell_selection(&notice, std::iter::empty());
    assert!(locked.toggle_hell());
    assert!(locked.request().is_none());
    assert!(locked.toggle_hell());
    assert!(locked.request().is_some());
    Ok(())
}

/// 13 号选图使用真实任务筛选和 DGN 登记，三个异界分组不能共享难度和入场份额。
#[test]
fn status_icon_dimension_entry() -> Result<()> {
    use dnf_game::dungeon::DungeonEntry;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut map = Selection::load(&assets, 13, 60, 0, |quest| quest == 5155)?;
    for (group, id) in [(1, 62), (2, 63), (3, 64)] {
        let index = map.dungeons.iter().position(|d| d.id == i32::from(id)).unwrap();
        map.select(index);
        let request = map.request().context("异界地下城缺少可用入口")?;
        assert_eq!(request.dungeon_index, id);
        let dungeon = DungeonEntry::select(&assets.pvf, &map.map, 60, request)?;
        assert_eq!(dungeon.script().dimension_dungeon(), Some((group, 3)));
        assert_eq!(dungeon.script().necessary_party(), Some(4));
        let mut player = dnf_game::jobs::player::PlayerCharacter::load_job(&assets.pvf, 0, [0.; 3], 0, 0, 60, 0)?;
        let mut projection = dnf_game::character::equipment_effects::StatusProjection::default();
        projection.enter_dungeon(&mut player, &dungeon)?;
        let rate = dungeon.script().exorcism().unwrap().multiplier(0, 0);
        assert_eq!(player.runtime.attributes.exorcism_multiplier, Some(rate));
    }
    let locked = Selection::load(&assets, 13, 60, 0, |_| false)?;
    assert!(locked.dungeons.iter().all(|d| d.id != 64));
    let low = Selection::load(&assets, 13, 59, 0, |_| true)?;
    assert!(low.request().is_none());
    Ok(())
}
