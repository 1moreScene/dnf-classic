//! 以 Charnak.wdm 展开迷宫、领主位置、封印与实际摆放，供各攻击槽回放共用。
mod snowstorm;
use super::*;
use crate::dungeon::DungeonEntry;
use dnf_protocol::dungeon::{DungeonInfo, MapCreateInfo, SelectDungeon, StartMap};
use dnf_pvf::town::WorldMap;

/// 按通知 29 构造实际房间，逐个检查碰撞图和出入口。
fn create_map(position: [u8; 2], map_index: u16, monsters: Vec<MapMonster>) -> StartMap {
    StartMap {
        position,
        map_random_seed: 0,
        dungeon_flags: 0,
        info: MapInfo::Create(MapCreateInfo {
            map_index,
            monsters,
            items: vec![],
            hell_enabled: 0,
        }),
    }
}

/// 逐一验证按人数展开和 UID 分配。最高难度下完整载入原装备、阵营与 APC 脚本。
#[test]
fn charnak_rooms() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 6)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let mut cases = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut actors = BTreeSet::new();
    let mut mobs = BTreeSet::new();
    let mut seals = BTreeSet::new();
    let mut bwanga = BTreeMap::new();
    for dungeon_index in [40, 41, 42, 43, 44, 45, 141] {
        for dungeon_difficulty in 0..=3 {
            let request = SelectDungeon {
                dungeon_index,
                dungeon_difficulty,
                mode: 0,
            };
            let entry = DungeonEntry::select(&pvf, &world, 60, request)?;
            for (i, maze) in entry.script().mazes.iter().enumerate() {
                for &pos in &maze.boss_map {
                    let boss_position = pos.map(|v| v as u8);
                    let info = DungeonInfo {
                        dungeon_index,
                        dungeon_difficulty,
                        maze_index: i as u8,
                        boss_position,
                        seal_door_position: [0; 2],
                    };
                    let mut layout = maps.layout(entry.script(), info)?;
                    let choices = layout
                        .rooms
                        .iter()
                        .flat_map(|row| row.maps.iter().map(move |&id| (row.position, id)))
                        .chain(layout.quest_rooms.iter().map(|q| (q.position, q.map)));
                    for (position, map_index) in choices {
                        let targets = maps.maps[&map_index]
                            .map
                            .dungeon
                            .monster_condition
                            .iter()
                            .map(|row| row.index)
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .collect::<Vec<_>>();
                        for members in 1..=4 {
                            let (monsters, next) =
                                maps.monster_rows(&entry, map_index, members, 10000, &targets)?;
                            assert_eq!(usize::from(next - 10000), monsters.len());
                            for (line, m) in monsters.iter().enumerate() {
                                assert_eq!(m.monster_unique_id, 10000 + line as u16);
                                cases.entry((m.monster_index, m.monster_type)).or_insert([
                                    dungeon_index,
                                    map_index,
                                    u16::from(m.list_index),
                                    m.monster_index,
                                    u16::from(m.monster_level),
                                    u16::from(m.monster_type),
                                ]);
                                if dungeon_index == 141
                                    && position == boss_position
                                    && crate::combat::is_boss(m.monster_type)
                                {
                                    bwanga.insert(i, m.monster_index);
                                }
                                if m.monster_index == 20607 {
                                    assert_eq!(
                                        m.monster_type,
                                        if map_index == 16024 { 8 } else { 5 }
                                    );
                                }
                            }
                            if members != 1 || !seen.insert((map_index, dungeon_difficulty)) {
                                continue;
                            }
                            let room = layout.room(
                                &pvf,
                                &maps,
                                entry.script(),
                                create_map(position, map_index, monsters),
                            )?;
                            if dungeon_difficulty != 3 {
                                continue;
                            }
                            let battle = Battle::load_with_equipment(
                                &pvf,
                                &maps,
                                &room,
                                false,
                                0,
                                Some(&catalog),
                            )
                            .with_context(|| format!("DGN {dungeon_index} MAP {map_index}"))?;
                            for a in &battle.apcs {
                                assert!(
                                    a.ai.scripts.diagnostics.is_empty(),
                                    "MAP {map_index} {:?}",
                                    a.ai.scripts.diagnostics
                                );
                                actors.insert(a.info.monster_index);
                            }
                            mobs.extend(battle.monsters.iter().map(|m| m.info.monster_index));
                        }
                    }
                    if let Some((pos, id)) = entry.script().seal(i) {
                        layout.info.seal_door_position = pos;
                        layout.install_seal(entry.script(), &maps)?;
                        seals.insert(id);
                        let room = layout.room(
                            &pvf,
                            &maps,
                            entry.script(),
                            create_map(pos, id, vec![]),
                        )?;
                        assert!(room.gates.iter().any(|g| g.destination.is_some()));
                    }
                }
            }
        }
    }
    if let Some(path) = std::env::var_os("CHARNAK_CASES") {
        std::fs::write(
            path,
            serde_json::to_vec(&cases.into_values().collect::<Vec<_>>())?,
        )?;
    }
    assert_eq!(
        seals,
        BTreeSet::from([60027, 60028, 60029, 60030, 60031, 60032])
    );
    assert_eq!(seen.len(), 73 * 4);
    assert_eq!(actors, BTreeSet::from([607, 609, 15600, 20607]));
    assert_eq!(mobs.len(), 58);
    assert_eq!(
        bwanga.into_values().collect::<Vec<_>>(),
        [61806, 56035, 56037, 56038, 56036, 20607, 61806]
    );
    Ok(())
}
