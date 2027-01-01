//! 只在 Python 启动的离屏探针中遍历登记表，不连接频道、不修改角色或入场材料。
use super::*;
use crate::{canvas::Canvas, font::Font, game_ui::GameUi};
use dnf_pvf::{appearance::numbered_paths, town::dungeon::DungeonScript};
use serde_json::json;
use std::{collections::BTreeMap, path::Path};

/// 所有入口均从真实地图生成怪物和静态 APC，依次走加载确认、场景更新和离屏绘制。
fn enter(
    assets: &mut Assets,
    maps: &MapCatalog,
    worlds: &BTreeMap<u16, WorldMap>,
    id: u16,
    map_index: u16,
    report: &mut serde_json::Value,
    out: &Path,
) -> Result<()> {
    let script = DungeonScript::load(&assets.pvf, id.into())?;
    let request = SelectDungeon {
        dungeon_index: id,
        dungeon_difficulty: 0,
        mode: 0,
    };
    report["item"] = json!(script.required_item);
    let special = !(script.normal_entry() || script.power_entry()) || !worlds.contains_key(&id);
    let tutorial = request == dnf_protocol::dungeon::TUTORIAL;
    report["route"] = json!(if tutorial {
        "tutorial"
    } else if special {
        "direct"
    } else {
        "normal"
    });
    let mut entry = if tutorial {
        DungeonEntry::tutorial(&assets.pvf, 60)?
    } else if special {
        DungeonEntry::probe_special(&assets.pvf, 60, request)?
    } else {
        DungeonEntry::select(
            &assets.pvf,
            worlds.get(&id).context("missing WDM")?,
            60,
            request,
        )?
    };
    let standalone = match script.tower_maps.first() {
        Some(&[_, n]) => Some(n.try_into()?),
        None => maps.war_map(id, &script)?,
    };
    let position = if let Some(index) = standalone {
        ensure!(map_index == index, "wrong standalone MAP");
        [0, 0]
    } else {
        // 同一 MAP 可以出现在多份迷宫。取第一种合法组合，仍由通知 28、29 复核。
        let mut candidate = None;
        'layouts: for (i, maze) in script.mazes.iter().enumerate() {
            if maze.quest_connection.is_some() {
                continue;
            }
            for boss in &maze.boss_map {
                let info = DungeonInfo {
                    dungeon_index: id,
                    dungeon_difficulty: 0,
                    maze_index: i.try_into()?,
                    boss_position: boss.map(|n| n.max(0) as u8),
                    seal_door_position: [0; 2],
                };
                for &start in &maze.start_map {
                    if maps.initial_maps(&info, maze, start)?.contains(&map_index) {
                        candidate =
                            Some((info, [u8::try_from(start[0])?, u8::try_from(start[1])?]));
                        break 'layouts;
                    }
                }
            }
        }
        let (info, pos) = candidate.context("missing start MAP")?;
        if !tutorial && !worlds.contains_key(&id) {
            report["route"] = json!("start_only");
            entry.probe_start(maps, info, pos)?;
        } else {
            entry.notify(&assets.pvf, maps, &Notification::DungeonInfo(info).frame()?)?;
        }
        pos
    };
    report["standalone"] = json!(standalone.is_some());
    report["path"] = json!(maps.maps[&map_index].path);
    let (monsters, _) = maps.monster_rows(&entry, map_index, 1, 10000, &[])?;
    report["monsters"] = json!(monsters.len());
    let start = StartMap {
        position,
        map_random_seed: 0,
        dungeon_flags: 0,
        info: MapInfo::Create(MapCreateInfo {
            map_index,
            monsters,
            items: vec![],
            hell_enabled: 0,
        }),
    };
    if standalone.is_some() {
        entry.probe_first_floor(&assets.pvf, maps, start)?;
    } else {
        entry.notify(&assets.pvf, maps, &Notification::StartMap(start).frame()?)?;
    }
    let details = swordman_details(assets, 9, 60)?;
    let character = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: vec![dnf_protocol::Appearance {
            slot: 9,
            item: details.equipment[0].id,
            attribute: 0,
            look: 0,
            enchant: 0,
        }],
    };
    let mut active =
        ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &character, &details, 0)?;
    active.player.runtime.controlling = true;
    let mut room = DungeonScene::load(assets, entry, maps, &mut active, character, 0, 0)?;
    if standalone.is_some()
        && let Some(traps) = &mut room.world.traps
    {
        traps.minimum_required_level = script.minimum_required_level;
        traps.basis_level = script.basis_level;
        traps.reference_hp = room.combat.battle.gauge_reference_hp;
    }
    room.await_finish()?;
    room.confirm(assets, maps, &Notification::FinishLoading.frame()?, 0)?;
    ensure!(room.ready(), "not ready");
    room.start_actor_clocks(&mut active, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let mut audio = Default::default();
    let mut ui = GameUi::default();
    for now in [0, 16, 32] {
        if standalone.is_some() {
            // 塔和战场没有普通迷宫，单独推进房间对象和战斗，不能构造普通迷宫格。
            room.world.advance_traps(
                &assets.pvf,
                now,
                [].into(),
                false,
                Some((0, &mut active.player.objects)),
            )?;
            let map = room.world.collision_map();
            active.player.update(now, &Default::default(), Some(map))?;
            room.combat
                .battle
                .update(&mut active.player, map, now, &[])?;
        } else {
            room.update(
                assets,
                &mut active,
                now,
                now as u64,
                true,
                &mut audio,
                &mut ui,
            )?;
        }
        room.scene(assets, &mut font, &active)?
            .render(assets, &mut font, &mut canvas)?;
        ensure!(
            canvas.pixels.iter().any(|p| *p != canvas.pixels[0]),
            "empty frame"
        );
    }
    canvas.save(&out.join(format!("{id}-{map_index}.png")))?;
    Ok(())
}

/// 一项失败后继续记录下一项，最终由 Python 按原表核对覆盖范围。
#[test]
#[ignore = "由 tests/test_dungeon_entry_all.py 执行"]
fn all_dungeon_entries() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let out = std::path::PathBuf::from(std::env::var("DNF_ENTRY_OUT")?);
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    GameUi::mount(&mut assets)?;
    for name in [
        "character",
        "appearance",
        "job",
        "initial-skill",
        "throw",
        "town",
        "town-object",
        "town-area",
        "town-player",
        "game-ui",
        "dungeon",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut worlds = BTreeMap::new();
    for gate in numbered_paths(&assets.pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        let w = WorldMap::load(&assets.pvf, gate.try_into()?)?;
        for &[id, _] in &w.dungeons {
            worlds.insert(id.try_into()?, w.clone());
        }
    }
    let targets: BTreeMap<u16, Vec<u16>> =
        serde_json::from_slice(&std::fs::read(out.join("targets.json"))?)?;
    let paths = numbered_paths(&assets.pvf.read("dungeon/dungeon.lst")?)?;
    let mut failures = 0;
    for (id, starts) in targets {
        for map in starts {
            let mut report = json!({"id":id, "dgn":paths[&u32::from(id)], "map":map});
            let result = enter(&mut assets, &maps, &worlds, id, map, &mut report, &out);
            failures += usize::from(result.is_err());
            report["error"] = json!(result.err().map(|e| format!("{e:#}")));
            eprintln!("{report}");
            std::fs::write(
                out.join(format!("{id}-{map}.json")),
                serde_json::to_vec(&report)?,
            )?;
        }
    }
    ensure!(failures == 0, "{failures} entry failures");
    Ok(())
}
