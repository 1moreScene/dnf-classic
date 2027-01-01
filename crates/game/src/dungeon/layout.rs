//! 按通知 28 的迷宫与首领坐标展开本次副本。只检查可达房间，不提前抽取后续 MAP。
use super::{Direction, DungeonEntry, DungeonInfo, DungeonScript, MapCatalog, MapInfo};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, serde::Serialize)]
pub struct DungeonLayout {
    pub info: DungeonInfo,
    pub starts: Vec<([u8; 2], Vec<u16>)>,
    pub rooms: Vec<RoomChoice>,
    /// 仅供校验通知 29。普通抽取和首房均不使用此表。
    pub quest_rooms: Vec<QuestRoomOverride>,
    /// 只在声明了假领主的迷宫保存各格替换表。未来的坐标仅频道知道。
    #[serde(skip)]
    pub(super) dummy: Option<Box<DummyRooms>>,
}

#[derive(Debug)]
pub(super) struct DummyRooms {
    remaining: u8,
    reload: bool,
    cells: BTreeMap<[u8; 2], BossMaps>,
}

#[derive(Debug)]
struct BossMaps {
    normal: Vec<u16>,
    dummy: Vec<u16>,
    boss: Vec<u16>,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct QuestRoomOverride {
    pub quest: u16,
    pub map: u16,
    pub position: [u8; 2],
    pub chance: u8,
}

#[derive(Debug, serde::Serialize)]
pub struct RoomChoice {
    pub position: [u8; 2],
    pub maps: Vec<u16>,
    pub exits: Vec<[u8; 2]>,
}

impl DungeonLayout {
    /// 通知 28 只揭示第一格，离线资源目录的两类候选在这里收窄到本阶段。
    pub(super) fn start_boss_route(&mut self) -> Result<()> {
        if let Some(route) = &self.dummy {
            let pos = self.info.boss_position;
            let room = self.rooms.iter_mut().find(|r| r.position == pos).context("missing boss room")?;
            let maps = route.cells.get(&pos).context("missing dummy maps")?;
            room.maps.clone_from(&maps.dummy);
        }
        Ok(())
    }

    /// DungeonRoomsHandler.reloadRooms 只重建新目标格，经过其他旧房间仍走复用分支。
    pub fn reload_boss(&self, pos: [u8; 2]) -> bool {
        pos == self.info.boss_position && self.dummy.as_ref().is_some_and(|route| route.reload)
    }

    /// BuildDummyRoute 的步数不含最后一次真领主。
    pub fn dummy_remaining(&self) -> u8 {
        self.dummy.as_ref().map_or(0, |route| route.remaining)
    }

    /// 只在启用深渊时替换封印格，保持原有迷宫连通关系，排除同格任务替换。
    pub(super) fn install_seal(
        &mut self,
        script: &DungeonScript,
        catalog: &MapCatalog,
    ) -> Result<()> {
        let (position, map) = script.seal(usize::from(self.info.maze_index)).context("missing seal declaration")?;
        ensure!(
            self.info.seal_door_position == position
                && self.info.boss_position != position
                && !self.starts.iter().any(|(p, _)| *p == position),
            "invalid seal position"
        );
        let data = &catalog
            .maps
            .get(&map)
            .context("missing seal MAP")?
            .map
            .dungeon;
        ensure!(data.pathgate_pos.is_some(), "missing seal gates");
        let cell = self
            .rooms
            .iter_mut()
            .find(|r| r.position == position)
            .context("unreachable seal")?;
        cell.maps = vec![map];
        self.quest_rooms.retain(|r| r.position != position);
        Ok(())
    }
}

impl DungeonEntry {
    /// 频道在进入假领主房时推进，客户端等 42D2C2 的通知 38。旧 MAP 和通道对象保留到重建。
    pub fn reveal_boss(&mut self, uid: u16, next: [u8; 2]) -> Result<()> {
        let room = self.room.as_ref().context("missing dummy room")?;
        let layout = self.layout.as_mut().context("missing dungeon layout")?;
        let route = layout.dummy.as_mut().context("unexpected boss reveal")?;
        let current = room.start.position;
        let previous = route.cells.get(&current).context("invalid dummy room")?;
        let target = route.cells.get(&next).context("invalid boss target")?;
        ensure!(
            current == layout.info.boss_position && current != next && route.remaining > 0
                && previous.dummy.contains(&room.map_index)
                && matches!(&room.start.info, MapInfo::Create(data) | MapInfo::Recreate(data)
                    if data.monsters.iter().any(|m| m.monster_unique_id == uid && m.monster_type == 3)),
            "invalid dummy boss"
        );
        route.remaining -= 1;
        route.reload = self.visited.contains_key(&next);
        layout.info.boss_position = next;
        for room in self.room.iter_mut().chain(self.visited.values_mut()) {
            room.monster_difficulty.boss_position = Some(next);
        }
        for cell in &mut layout.rooms {
            if cell.position == current {
                cell.maps.clone_from(&previous.normal);
            } else if cell.position == next {
                cell.maps.clone_from(if route.remaining == 0 { &target.boss } else { &target.dummy });
            }
        }
        Ok(())
    }
}

/// 通知 28、29 的每一维均为无符号单字节。脚本哨兵不能转换为有效坐标。
fn coordinate([x, y]: [i32; 2]) -> Result<[u8; 2]> {
    Ok([x.try_into()?, y.try_into()?])
}

impl MapCatalog {
    /// 从一个合法起点沿 48FB40 的方向位遍历，校验每个通道对面的返回位和相应的候选地图。
    pub fn layout(&self, script: &DungeonScript, info: DungeonInfo) -> Result<DungeonLayout> {
        let maze = script
            .mazes
            .get(usize::from(info.maze_index))
            .context("unknown maze")?;
        // 任务和组队条件由频道选取 maze_index 前统一校验，客户端只展开已确认的迷宫。
        let boss = info.boss_position.map(i32::from);
        // LoadTutorialDungeon 保留 BossX/Y 的零初值，脚本 [-1,-1] 表示没有首领。
        let no_boss = maze.boss_map.as_slice() == [[-1, -1]] && boss == [0, 0];
        ensure!(no_boss || maze.boss_map.contains(&boss), "invalid boss position");
        let first = *maze.start_map.first().context("missing start")?;
        let mut pending = VecDeque::from([first]);
        let mut rooms = BTreeMap::new();
        while let Some(pos) = pending.pop_front() {
            if rooms.contains_key(&pos) {
                continue;
            }
            let shape = maze.cell(pos)?;
            let maps = self.candidates(&info, maze, pos)?;
            ensure!(!maps.is_empty(), "no MAP at {pos:?}");
            ensure!(
                maps.iter()
                    .all(|id| self.maps[id].map.dungeon.pathgate_pos.is_some()),
                "missing pathgate pos at {pos:?}"
            );
            let mut exits = Vec::new();
            for direction in Direction::ALL {
                if !direction.open(shape) {
                    continue;
                }
                let next = direction.neighbor(pos);
                ensure!(
                    direction.opposite().open(maze.cell(next)?),
                    "missing return gate at {next:?}"
                );
                exits.push(coordinate(next)?);
                pending.push_back(next);
            }
            rooms.insert(
                pos,
                RoomChoice {
                    position: coordinate(pos)?,
                    maps,
                    exits,
                },
            );
        }
        ensure!(no_boss || rooms.contains_key(&boss), "unreachable boss");
        let count = script.dummy_appear_count()?;
        let dummy = if count > 0 && maze.boss_map.len() > 1 {
            let mut cells = BTreeMap::new();
            for &pos in &maze.boss_map {
                let cell = rooms.get_mut(&pos).context("unreachable dummy room")?;
                let boss_maps = self.room_candidates(info.dungeon_index, maze, pos, true)?;
                let dummy = self.matching_maps(info.dungeon_index, maze.cell(pos)?, "[dummy]");
                ensure!(
                    !dummy.is_empty() && !boss_maps.is_empty()
                        && dummy.iter().chain(&boss_maps)
                            .all(|id| self.maps[id].map.dungeon.pathgate_pos.is_some()),
                    "missing boss MAP or pathgate at {pos:?}"
                );
                let normal = if pos == boss {
                    // 资源枚举同时经过假房和最终房。运行时在通知 28 处只保留当前候选。
                    cell.maps.splice(..0, dummy.iter().copied());
                    self.room_candidates(info.dungeon_index, maze, pos, false)?
                } else {
                    cell.maps.clone()
                };
                cells.insert(cell.position, BossMaps { normal, dummy, boss: boss_maps });
            }
            Some(Box::new(DummyRooms { remaining: count, reload: false, cells }))
        } else {
            None
        };
        let mut starts = Vec::new();
        for &pos in &maze.start_map {
            ensure!(rooms.contains_key(&pos), "disconnected start");
            let maps = self.initial_maps(&info, maze, pos)?;
            ensure!(!maps.is_empty(), "no initial MAP at {pos:?}");
            starts.push((coordinate(pos)?, maps));
        }
        let mut quest_rooms = Vec::new();
        if let Some(rules) = self.quest_maps.get(&info.dungeon_index)
            && let Some(i) = maze.boss_map.iter().position(|&p| p == boss)
            && maze.boss_map.len() > 1
        {
            // BuildQuestRoom 依声明顺序取下一候选，末项才回退一格。只有一个首领格时不替换。
            let cell = maze.boss_map.get(i + 1).unwrap_or_else(|| &maze.boss_map[i - 1]);
            if *cell != boss && rooms.contains_key(cell) {
                let position = coordinate(*cell)?;
                for &(quest, map, chance) in rules {
                    quest_rooms.push(QuestRoomOverride { quest, map, position, chance });
                }
            }
        }
        Ok(DungeonLayout {
            dummy,
            info,
            starts,
            rooms: rooms.into_values().collect(),
            quest_rooms,
        })
    }
}

impl Direction {
    /// 过图时本房出口和相邻房入口相反。
    pub fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
        }
    }
}
