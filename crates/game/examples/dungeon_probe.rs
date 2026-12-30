//! Python 驱动的无窗口进图验证。接收完整双向线帧，不内置房间、怪物或服务器随机值。
use anyhow::{Context, Result, bail, ensure};
use dnf_game::{
    dungeon::{Direction, DungeonEntry, MapCatalog, path_gates},
    world::CNRDMap,
};
use dnf_protocol::{
    self as wire,
    dungeon::{self, DungeonInfo, Notification, SelectDungeon},
};
use dnf_pvf::{
    Archive, KeyMaterial,
    ani::Animation,
    appearance::numbered_paths,
    town::{WorldMap, dungeon::DungeonScript, resolve},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Deserialize)]
struct Input {
    worldmap: i32,
    level: u8,
    info: DungeonInfo,
    cases: Vec<Vec<Packet>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Packet {
    Command(Vec<u8>),
    Server(Vec<u8>),
}

/// 双向解析后重新编码，由 Python 比对原线帧。单帧失败保留旧状态以便测重试。
fn apply(
    packet: Packet,
    session: &mut Option<DungeonEntry>,
    pvf: &Archive,
    maps: &MapCatalog,
    world: &WorldMap,
    level: u8,
) -> Result<Value> {
    let mut encoded = Vec::new();
    let result = match packet {
        Packet::Command(data) => {
            let mut raw = data.as_slice();
            let (frame, sequence) = wire::read_command(&mut raw)?;
            ensure!(raw.is_empty(), "extra command");
            let body = match frame.opcode {
                dungeon::SELECT_DUNGEON => {
                    ensure!(session.is_none(), "entry already started");
                    let request = SelectDungeon::parse(&frame.body)?;
                    let bytes = request.body();
                    *session = Some(DungeonEntry::select(pvf, world, level, request)?);
                    bytes
                }
                dungeon::FINISH_LOADING => session
                    .as_mut()
                    .context("missing selection")?
                    .finish_loading(&frame.body)?
                    .body(),
                dungeon::MOVE_MAP => {
                    let request = dungeon::MoveMap::parse(&frame.body)?;
                    wire::write_command(&mut encoded, frame.opcode, sequence, &request.body())?;
                    return Ok(json!({"wire":encoded,"decoded":request}));
                }
                _ => bail!("unexpected command"),
            };
            wire::write_command(&mut encoded, frame.opcode, sequence, &body)?;
            json!(body)
        }
        Packet::Server(data) => {
            let mut raw = data.as_slice();
            let frame = wire::read_server(&mut raw)?;
            ensure!(raw.is_empty(), "extra server frame");
            let entry = session.as_mut().context("missing selection")?;
            if frame.kind == 1 {
                let reply = entry.reply(&frame)?;
                wire::write_server(
                    &mut encoded,
                    &wire::Frame {
                        body: reply.body()?,
                        ..frame
                    },
                )?;
                json!(reply)
            } else {
                entry.notify(pvf, maps, &frame)?;
                let message = Notification::parse(&frame)?;
                wire::write_server(&mut encoded, &message.frame()?)?;
                match message {
                    Notification::StartMap(v) => json!(v),
                    Notification::DungeonInfo(v) => json!(v),
                    Notification::DeathTowerInfo { dungeon_index, floors } => json!({ "dungeon_index": dungeon_index, "floors": floors }),
                    Notification::StartDeathTowerMap { floor, map_random_seed, map } => json!({ "floor": floor, "map_random_seed": map_random_seed, "map": map }),
                    Notification::FinishLoading => Value::Null,
                }
            }
        }
    };
    Ok(json!({"wire":encoded,"decoded":result}))
}

/// 独立遍历房间、动画和场景图块，输出供 Python 与 PVF 原文逐条核对的结构。
fn inspect(pvf: &Archive, maps: &MapCatalog, info: &DungeonInfo) -> Result<Value> {
    let script = DungeonScript::load(pvf, info.dungeon_index.into())?;
    let maze = script
        .mazes
        .get(usize::from(info.maze_index))
        .context("unknown maze")?;
    let mut rooms = BTreeMap::new();
    let mut cells = Vec::new();
    let mut animations = BTreeSet::new();
    let mut indices: BTreeSet<_> = maps
        .maps
        .iter()
        .filter(|(_, v)| {
            v.map
                .dungeon
                .dungeons
                .contains(&i32::from(info.dungeon_index))
        })
        .map(|(&k, _)| k)
        .collect();
    for y in 0..maze.size[1] {
        for x in 0..maze.size[0] {
            let pos = [x, y];
            let shape = maze.cell(pos)?;
            let choices = maps.candidates(info, maze, pos)?;
            indices.extend(choices.iter().copied());
            let mut gates = BTreeMap::new();
            for &i in &choices {
                let map = &maps.maps[&i].map;
                gates.insert(
                    i,
                    path_gates(
                        script.pathgate_object.context("missing gates")?,
                        map.dungeon.pathgate_pos.context("missing positions")?,
                        shape,
                        pos,
                        info.boss_position.map(i32::from),
                    ),
                );
            }
            let initial = maze
                .start_map
                .contains(&pos)
                .then(|| maps.initial_maps(info, maze, pos))
                .transpose()?;
            cells.push(json!({"position":pos,"shape":shape,"maps":choices,"initial":initial,"gates":gates}));
        }
    }
    for i in indices {
        let entry = &maps.maps[&i];
        let map = &entry.map;
        let collision = CNRDMap::load(pvf, &entry.path, map)?;
        for name in map
            .animations
            .iter()
            .map(|a| &a.path)
            .chain(map.background_animations.iter().map(|a| &a.path))
        {
            let path = resolve(&entry.path, name)?;
            if animations.insert(path.clone()) {
                Animation::parse(&pvf.read(&path)?).with_context(|| path)?;
            }
        }
        rooms.insert(
            i,
            json!({"path":entry.path,"map":map,"collision":collision}),
        );
    }
    let masks: Vec<_> = (0..16)
        .map(|shape| Direction::ALL.map(|d| d.open(shape)))
        .collect();
    Ok(json!({"dgn":script,"rooms":rooms,"cells":cells,"animations":animations,"directions":masks}))
}

/// 每个重放用例从选图状态开始，登记表在同一次进程中只加载一次。
fn main() -> Result<()> {
    let path = std::env::args().nth(1).context("PVF path required")?;
    let pvf = Archive::open(path, &KeyMaterial::default())?;
    let input: Input = serde_json::from_reader(io::stdin())?;
    let world = WorldMap::load(&pvf, input.worldmap)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut report = inspect(&pvf, &maps, &input.info)?;
    let mut projected = BTreeSet::new();
    for id in numbered_paths(&pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        for d in WorldMap::load(&pvf, id.try_into()?)?.visible_dungeons(&pvf, |_| true)? {
            projected.insert(d.id);
        }
    }
    report["visible"] = json!(projected);
    let mut cases = Vec::new();
    for events in input.cases {
        let mut entry = None;
        let mut results = Vec::new();
        for event in events {
            let mut row = apply(event, &mut entry, &pvf, &maps, &world, input.level)
                .unwrap_or_else(|e| json!({"error":format!("{e:#}")}));
            if let Some(current) = &entry {
                row["phase"] = json!(current.phase());
                if let Some(room) = current.room() {
                    row["room"] = json!({"index":room.map_index,"start_area":room.start_area,"gates":room.gates,
                        "rows":room.collision.rows(),"columns":room.collision.columns()});
                }
            }
            results.push(row);
        }
        cases.push(results);
    }
    report["cases"] = json!(cases);
    serde_json::to_writer(io::stdout(), &report)?;
    Ok(())
}
