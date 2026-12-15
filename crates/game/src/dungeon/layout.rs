//! 按通知 28 的迷宫与首领坐标展开本次副本。只检查可达房间，不提前抽取后续 MAP。
use super::{Direction, DungeonInfo, DungeonScript, MapCatalog};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, serde::Serialize)]
pub struct DungeonLayout {
    pub info: DungeonInfo,
    pub starts: Vec<([u8; 2], Vec<u16>)>,
    pub rooms: Vec<RoomChoice>,
}

#[derive(Debug, serde::Serialize)]
pub struct RoomChoice {
    pub position: [u8; 2],
    pub maps: Vec<u16>,
    pub exits: Vec<[u8; 2]>,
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
        ensure!(maze.quest_connection.is_none(), "quest state required");
        let boss = info.boss_position.map(i32::from);
        ensure!(maze.boss_map.contains(&boss), "invalid boss position");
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
        ensure!(rooms.contains_key(&boss), "unreachable boss");
        let mut starts = Vec::new();
        for &pos in &maze.start_map {
            ensure!(rooms.contains_key(&pos), "disconnected start");
            let maps = self.initial_maps(&info, maze, pos)?;
            ensure!(!maps.is_empty(), "no initial MAP at {pos:?}");
            starts.push((coordinate(pos)?, maps));
        }
        Ok(DungeonLayout {
            info,
            starts,
            rooms: rooms.into_values().collect(),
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
