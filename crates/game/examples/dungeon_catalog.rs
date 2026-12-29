//! 从正式选图与建房逻辑导出离线资源范围。Python 只按返回的编号引用原始脚本。
use anyhow::{Context, Result};
use dnf_game::dungeon::{DungeonEntry, MapCatalog};
use dnf_protocol::dungeon::{DungeonInfo, SelectDungeon};
use dnf_pvf::{
    Archive, KeyMaterial,
    appearance::numbered_paths,
    town::{WorldMap, resolve},
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// 分别核对两种 MAP 怪物声明和 monster.lst。保留相同编号的重复行，不能据此决定服务端实际生成数量。
fn monster_sources(
    pvf: &Archive,
    maps: &MapCatalog,
    rooms: &BTreeSet<u16>,
) -> Result<serde_json::Value> {
    let list = "monster/monster.lst";
    let paths = numbered_paths(&pvf.read(list)?)?;
    let mut sources = BTreeMap::new();
    let mut placements = BTreeMap::new();
    for &index in rooms {
        let data = &maps.maps[&index].map.dungeon;
        let mut groups = [Vec::new(), Vec::new()];
        for (rows, ids) in [&data.monsters, &data.monster_condition]
            .into_iter()
            .zip(&mut groups)
        {
            for row in rows {
                let id = u32::try_from(row.index)?;
                if let std::collections::btree_map::Entry::Vacant(slot) = sources.entry(id) {
                    let path = resolve(
                        list,
                        paths
                            .get(&id)
                            .with_context(|| format!("MAP {index}: unknown monster {id}"))?,
                    )?;
                    pvf.read(&path).with_context(|| path.clone())?;
                    slot.insert(path);
                }
                ids.push(id);
            }
        }
        placements.insert(index, groups);
    }
    Ok(json!({"sources":sources,"placements":placements}))
}

/// 全部 WDM 保留任务行。普通模式按最低等级进入，逐个展开非任务迷宫和每个可能的首领位置。
fn main() -> Result<()> {
    let path = std::env::args().nth(1).context("PVF path required")?;
    let pvf = Archive::open(path, &KeyMaterial::default())?;
    let maps = MapCatalog::load(&pvf)?;
    if std::env::args().any(|arg| arg == "--entries") {
        return entries(&pvf, &maps);
    }
    let check = std::env::args().any(|v| v == "--battle");
    // 仅供制作已有固定名基础包。异界资源由 dungeon-entry 按完整目录和全部任务另行收集。
    let base_pack = std::env::args().any(|v| v == "--base-pack");
    // 仅供离线收集和验证，直接展开 WDM 全部任务行，不改变玩家的任务记录。
    let all_quests = std::env::args().any(|v| v == "--all-quests");
    let quests = std::env::args()
        .skip(2)
        .filter(|arg| !matches!(arg.as_str(), "--battle" | "--all-quests" | "--base-pack"))
        .map(|arg| arg.parse::<i32>())
        .collect::<Result<BTreeSet<_>, _>>()?;
    let include_quest_rooms = all_quests || !quests.is_empty();
    let mut checked = BTreeSet::new();
    let mut failures = BTreeMap::new();
    let mut spawns = BTreeMap::new();
    let mut worlds = BTreeMap::new();
    let mut entries = BTreeMap::new();
    let mut starts = BTreeSet::new();
    let mut rooms = BTreeSet::new();
    let mut gates = BTreeSet::new();
    for id in numbered_paths(&pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        let world = WorldMap::load(&pvf, id.try_into()?)?;
        for dungeon in world.visible_dungeons(&pvf, |id| all_quests || quests.contains(&id))? {
            if !dungeon.normal_entry {
                continue;
            }
            let dungeon_index = u16::try_from(dungeon.id)?;
            let request = SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 0,
                mode: 0,
            };
            let level = u8::try_from(dungeon.minimum_required_level)?;
            let entry = DungeonEntry::select(&pvf, &world, level, request)?;
            let script = entry.script();
            if base_pack && script.dimension_dungeon().is_some() {
                continue;
            }
            gates.extend(
                script
                    .pathgate_object
                    .context("missing gates")?
                    .into_iter()
                    .filter(|&v| v != -1),
            );
            let mut layouts = Vec::new();
            for (index, maze) in script.mazes.iter().enumerate() {
                if maze.quest_connection.is_some() {
                    continue;
                }
                for &[x, y] in &maze.boss_map {
                    let info = DungeonInfo {
                        dungeon_index,
                        dungeon_difficulty: 0,
                        maze_index: index.try_into()?,
                        boss_position: [x.try_into()?, y.try_into()?],
                        seal_door_position: Default::default(),
                    };
                    let layout = maps.layout(script, info).with_context(|| {
                        format!("dungeon {dungeon_index}, maze {index}, boss {x},{y}")
                    })?;
                    starts.extend(
                        layout
                            .starts
                            .iter()
                            .flat_map(|(_, ids)| ids.iter().copied()),
                    );
                    rooms.extend(layout.rooms.iter().flat_map(|row| row.maps.iter().copied()));
                    if include_quest_rooms {
                        rooms.extend(layout.quest_rooms.iter().map(|rule| rule.map));
                    }
                    if check {
                        use dnf_protocol::dungeon::{MapCreateInfo, MapInfo, StartMap};
                        for choice in &layout.rooms {
                            let extra = layout.quest_rooms.iter()
                                .filter(|q| include_quest_rooms && q.position == choice.position)
                                .map(|rule| &rule.map);
                            for &map_index in choice.maps.iter().chain(extra) {
                                if !checked.insert((dungeon_index, map_index)) {
                                    continue;
                                }
                                // 覆盖全部条件声明，不依赖本次随机分配的房间。
                                let targets = maps.maps[&map_index]
                                    .map
                                    .dungeon
                                    .monster_condition
                                    .iter()
                                    .map(|m| m.index)
                                    .collect::<BTreeSet<_>>()
                                    .into_iter()
                                    .collect::<Vec<_>>();
                                let (monsters, _) =
                                    maps.monster_rows(&entry, map_index, 1, 10000, &targets)?;
                                // 同一摆放行按每一种实际人数生成，保留重复行、原等级和类型。
                                let mut by_size = Vec::new();
                                for size in 1..=4 {
                                    let (rows, _) = maps
                                        .monster_rows(&entry, map_index, size, 10000, &targets)?;
                                    by_size.push(
                                        rows.into_iter()
                                            .map(|m| {
                                                (
                                                    m.list_index,
                                                    m.monster_index,
                                                    m.monster_level,
                                                    m.monster_type,
                                                )
                                            })
                                            .collect::<Vec<_>>(),
                                    );
                                }
                                spawns.insert(map_index, (dungeon_index, by_size));
                                let start = StartMap {
                                    position: choice.position,
                                    map_random_seed: 0,
                                    dungeon_flags: 0,
                                    info: MapInfo::Create(MapCreateInfo {
                                        map_index,
                                        monsters,
                                        items: vec![],
                                        hell_enabled: 0,
                                    }),
                                };
                                let room = layout.room(&pvf, &maps, script, start)?;
                                if let Err(e) = dnf_game::dungeon::battle::Battle::load(
                                    &pvf, &maps, &room, false, 0,
                                ) {
                                    failures.insert(map_index, format!("{e:#}"));
                                }
                            }
                        }
                    }
                    layouts.push(layout);
                }
            }
            entries.insert(
                dungeon_index,
                json!({"world":id, "level":level, "layouts":layouts, "minimap_image":script.minimap_image}),
            );
        }
        worlds.insert(id, world.dungeons);
    }
    if check {
        serde_json::to_writer(
            std::io::stdout(),
            &json!({"rooms":checked.len(),"errors":failures,"spawns":spawns}),
        )?;
        return Ok(());
    }
    let monsters = monster_sources(&pvf, &maps, &rooms)?;
    serde_json::to_writer(
        std::io::stdout(),
        &json!({"worlds":worlds, "dungeons": entries,
        "starts":starts, "maps":rooms, "gates":gates, "monsters":monsters}),
    )?;
    Ok(())
}

/// 独立于 WDM 任务进度枚举所有登记副本的可能起点，塔和战场使用各自的声明。
fn entries(pvf: &Archive, maps: &MapCatalog) -> Result<()> {
    let mut starts = BTreeSet::new();
    let mut gates = BTreeSet::new();
    let mut by_dungeon = BTreeMap::new();
    for id in numbered_paths(&pvf.read("dungeon/dungeon.lst")?)?.into_keys() {
        let script = dnf_pvf::town::dungeon::DungeonScript::load(pvf, id)?;
        let mut rooms = BTreeSet::new();
        if let Some(&[_, n]) = script.tower_maps.first() {
            rooms.insert(u16::try_from(n)?);
        } else if let Some(map) = maps.war_map(id.try_into()?, &script)? {
            rooms.insert(map);
        } else {
            gates.extend(script.pathgate_object.into_iter().flatten().filter(|i| *i >= 0));
            for (i, maze) in script.mazes.iter().enumerate() {
                if maze.quest_connection.is_some() {
                    continue;
                }
                for boss in &maze.boss_map {
                    let info = DungeonInfo {
                        dungeon_index: id.try_into()?,
                        dungeon_difficulty: 0,
                        maze_index: i.try_into()?,
                        boss_position: boss.map(|n| n.max(0) as u8),
                        seal_door_position: [0; 2],
                    };
                    for &pos in &maze.start_map {
                        rooms.extend(maps.initial_maps(&info, maze, pos)?);
                    }
                }
            }
        }
        anyhow::ensure!(!rooms.is_empty(), "missing start for DGN {id}");
        starts.extend(rooms.iter().copied());
        by_dungeon.insert(id, rooms);
    }
    let monsters = monster_sources(pvf, maps, &starts)?;
    serde_json::to_writer(std::io::stdout(), &json!({
        "dungeons": by_dungeon, "maps": starts, "gates": gates, "monsters": monsters
    }))?;
    Ok(())
}
