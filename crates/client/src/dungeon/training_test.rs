/// 在四张练习地图上创建实际角色、怪物和原生控件，检查宽屏收起及展开布局。
#[test]
fn training_design() -> Result<()> {
    use crate::{
        canvas::Canvas,
        font::Font,
        game_ui::{GameUi, training::Training},
    };
    use std::path::Path;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    assets.mount_swordman()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let (base, mut actor) =
        benchmark_room::setup_level(&mut assets, 0, 0, benchmark_room::LORIEN, 27675, 60)?;
    let mut character = base.view.character.clone();
    character.name = "阿拉德".into();
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut settings = Training::load(&mut assets, &maps, character.level)?;
    let ui = GameUi::default();
    for i in 0..4 {
        settings.map = i;
        settings.monster = [2, 0, 3, 4][i];
        settings.rank = [2, 1, 0, 2][i];
        settings.state = 1;
        settings.counter = true;
        let mut room = DungeonScene::load_training(
            &mut assets,
            &maps,
            &mut actor,
            character.clone(),
            settings.map_id(),
            0,
        )?;
        room.summon_target(&assets, &actor, &mut settings, 1, 0)?;
        assert!(room.combat.battle.gauge_reference_hp > 0);
        let target = &room.combat.battle.monsters[0];
        assert_eq!(target.info.monster_type, [3, 1, 0, 3][i]);
        assert_eq!(target.info.monster_level, 60);
        for (suffix, open, conditions) in [
            ("settings", true, false),
            ("conditions", true, true),
            ("combat", false, false),
        ] {
            settings.expanded = open;
            settings.conditions = conditions;
            let mut s = room.scene(&mut assets, &mut font, &actor)?;
            ui.build_with_dungeon(
                &mut s,
                &mut assets,
                &mut font,
                &character,
                Some(&actor.status()),
                Some(&room),
                |s, a, f| settings.draw(s, a, f),
            )?;
            assert_eq!(s.find("training:rank").is_ok(), open);
            assert_eq!(s.find("training:kind").is_ok(), conditions);
            if !open {
                let button = s.state(s.find("training:open")?)?;
                let view = s.screen_view();
                assert_eq!(
                    button.position,
                    [
                        view.left + view.width
                            - assets.sprite(crate::layout::COMMON, 90)?.canvas[0]
                            - 10,
                        25
                    ]
                );
            }
            s.render(&mut assets, &mut font, &mut canvas)?;
            if let Some(dir) = std::env::var_os("DNF_TRAINING_PREVIEW") {
                canvas
                    .save(&Path::new(&dir).join(format!("{}-{suffix}.png", settings.map_id())))?;
            }
            // 单房只显示标题横幅，绝不能将同帧的地图圆框一起画出。
            room.draw_minimap(&mut s, &mut assets, &actor, ui.minimap_value)?;
            let banner = s.find("dungeon-title")?;
            assert_eq!(s.visual_clips[&banner.index()][3], 23);
            assert!(s.find("dungeon-map-toggle").is_err());
            assert!(s.find("minimap-player").is_err());
        }
        let mut audio = crate::audio::SceneAudio::default();
        let id = room.combat.battle.monsters[0].identity();
        room.clear_training_targets(&mut audio);
        room.clear_training_targets(&mut audio);
        assert_eq!(audio.drain(), [crate::audio::Command::StopMonster(id)]);
    }
    Ok(())
}

/// 在同一实际道场逐个载入地图精英、领主和绿名怪，检查召唤及首帧所需的资源。
#[test]
fn training_roster() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, game_ui::GameUi};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    assets.mount_swordman()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let (base, mut actor) =
        benchmark_room::setup_level(&mut assets, 0, 0, benchmark_room::LORIEN, 27675, 60)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut settings = Training::load(&mut assets, &maps, 60)?;
    let mut room = DungeonScene::load_training(
        &mut assets,
        &maps,
        &mut actor,
        base.view.character.clone(),
        settings.map_id(),
        0,
    )?;
    let mut failures = Vec::new();
    let mut table = String::from("monster_index\tmonster_type\t名称\n");
    let mut counts = [0; 4];
    let mut seen = std::collections::BTreeSet::new();
    for (i, (id, kind, name)) in settings.target_rows().into_iter().enumerate() {
        assert!(seen.insert(id), "duplicate monster {id}");
        counts[usize::from(kind)] += 1;
        table.push_str(&format!("{id}\t{kind}\t{name}\n"));
        settings.choose_monster(i);
        let result = (|| -> Result<()> {
            let mut panel = room.scene(&mut assets, &mut font, &actor)?;
            settings.draw(&mut panel, &mut assets, &mut font)?;
            room.summon_target(&assets, &actor, &mut settings, i as u16 + 1, 0)?;
            let m = room
                .combat
                .battle
                .monsters
                .last()
                .context("missing summoned monster")?;
            ensure!(
                m.info.monster_index == id && m.info.monster_type == kind,
                "wrong identity"
            );
            let mut scene = room.scene(&mut assets, &mut font, &actor)?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            Ok(())
        })();
        if let Err(e) = result {
            eprintln!("FAILED_MOB {id} {name} {e:#}");
            failures.push(id);
        }
        room.clear_training_targets(&mut crate::audio::SceneAudio::default());
    }
    // Citris-60 当前 MAP 与 monster.lst 的去重计数。防止漏掉条件怪、精英或绿名。
    assert_eq!(counts, [128, 8, 0, 73]);
    if let Some(dir) = std::env::var_os("DNF_TRAINING_PREVIEW") {
        std::fs::write(std::path::Path::new(&dir).join("monsters.tsv"), table)?;
    }
    ensure!(failures.is_empty(), "failed training targets {failures:?}");
    Ok(())
}
