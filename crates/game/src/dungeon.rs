//! 普通地下城的 MAP 登记、迷宫房间与单人进图顺序。地图和生成记录以服务端通知为准。
mod entry;
use crate::world::CNRDMap;
use anyhow::{Context, Result, bail, ensure};
use dnf_protocol::{
    Frame,
    dungeon::{
        self, DungeonInfo, FinishLoading, MapInfo, Notification, SelectDungeon, SelectDungeonReply,
        StartMap,
    },
};
use dnf_pvf::{
    Archive,
    appearance::numbered_paths,
    town::{
        Map, WorldMap,
        dungeon::{DungeonScript, MazeInfo},
        resolve,
    },
};
pub use entry::{LORIEN, LoadingValues};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct RegisteredMap {
    pub path: String,
    pub map: Map,
}

/// map.lst 的编号索引供各副本共用，不按目录前缀推断房间归属。
pub struct MapCatalog {
    pub maps: BTreeMap<u16, RegisteredMap>,
}

impl MapCatalog {
    /// 保留可解析的文件登记。登记表中的非文件值不产生地图，实际文件缺失则报错。
    pub fn load(pvf: &Archive) -> Result<Self> {
        let list = "map/map.lst";
        let mut maps = BTreeMap::new();
        for (index, relative) in numbered_paths(&pvf.read(list)?)? {
            if !relative.ends_with(".map") {
                continue;
            }
            let path = resolve(list, &relative)?;
            let map = Map::parse(&pvf.read(&path)?).with_context(|| path.clone())?;
            maps.insert(index.try_into()?, RegisteredMap { path, map });
        }
        Ok(Self { maps })
    }

    /// 先取房间显式指定的 MAP（优先首领表），没有指定才按 MAP 归属和图形查找。
    /// 第二列为入口声明，不能作为另一个可匹配的第一列。
    pub fn candidates(
        &self,
        info: &DungeonInfo,
        maze: &MazeInfo,
        pos: [i32; 2],
    ) -> Result<Vec<u16>> {
        let shape = maze.cell(pos)?;
        let boss = pos == info.boss_position.map(i32::from);
        let kind = if boss { "[boss]" } else { "[normal]" };
        let accepts = |map: &Map| map.kind.as_deref() == Some(kind);
        let spec = maze
            .specified(pos, boss)
            .filter(|v| !v.is_empty())
            .or_else(|| maze.specified(pos, false).filter(|v| !v.is_empty()));
        if let Some(ids) = spec {
            let mut result = Vec::new();
            for &id in ids {
                let index = u16::try_from(id)?;
                let entry = self.maps.get(&index).context("unknown specified map")?;
                if accepts(&entry.map) {
                    result.push(index);
                }
            }
            return Ok(result);
        }
        Ok(self
            .maps
            .iter()
            .filter_map(|(&id, entry)| {
                let map = &entry.map;
                let data = &map.dungeon;
                (accepts(map)
                    && data.dungeons.contains(&i32::from(info.dungeon_index))
                    && (data.greed.is_empty() || data.greed.iter().any(|pair| pair[0] == shape)))
                .then_some(id)
            })
            .collect())
    }

    /// 首次进图要求实际存在可用的起始矩形，同一图形的普通房间未必能承担起点。
    pub fn initial_maps(
        &self,
        info: &DungeonInfo,
        maze: &MazeInfo,
        pos: [i32; 2],
    ) -> Result<Vec<u16>> {
        ensure!(maze.start_map.contains(&pos), "invalid start position");
        let mut ids = self.candidates(info, maze, pos)?;
        ids.retain(|id| {
            self.maps[id]
                .map
                .dungeon
                .dungeon_start_area
                .is_some_and(|[_, _, w, h]| w > 0 && h > 0)
        });
        Ok(ids)
    }
}

/// 48FB40 索引顺序为左、右、上、下。坐标增量见 494520 的相邻首领房检查。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Up, Self::Down];

    /// 48FB40 按 MAP+238 的方向位判断是否存在通路。
    pub fn open(self, shape: u8) -> bool {
        let mask = match self {
            Self::Left => 4,
            Self::Right => 1,
            Self::Up => 2,
            Self::Down => 8,
        };
        shape & mask != 0
    }

    /// 迷宫位置以格子为单位，不与 MAP 的像素坐标混用。
    fn neighbor(self, [x, y]: [i32; 2]) -> [i32; 2] {
        match self {
            Self::Left => [x - 1, y],
            Self::Right => [x + 1, y],
            Self::Up => [x, y - 1],
            Self::Down => [x, y + 1],
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PathGate {
    pub direction: Direction,
    pub position: [i32; 2],
    pub object: i32,
    pub destination: Option<[i32; 2]>,
}

/// 494A45 至 494D12 选择通道或墙壁，并使用 MAP 的同方向坐标。-1 不创建对象。
pub fn path_gates(
    objects: [i32; 10],
    positions: [[i32; 2]; 4],
    shape: u8,
    pos: [i32; 2],
    boss: [i32; 2],
) -> Vec<PathGate> {
    let [ln, lb, lw, rn, rb, rw, un, ub, dn, db] = objects;
    let ids = [[ln, lb, lw], [rn, rb, rw], [un, ub, -1], [dn, db, -1]];
    let mut result = Vec::new();
    for ((direction, position), [normal, leader, wall]) in
        Direction::ALL.into_iter().zip(positions).zip(ids)
    {
        let destination = direction.open(shape).then(|| direction.neighbor(pos));
        let object = match destination {
            None => wall,
            Some(next) if pos == boss || next == boss => leader,
            Some(_) => normal,
        };
        if object != -1 {
            result.push(PathGate {
                direction,
                position,
                object,
                destination,
            });
        }
    }
    result
}

#[derive(Debug)]
pub struct Room {
    pub start: StartMap,
    pub map_index: u16,
    pub gates: Vec<PathGate>,
    pub collision: CNRDMap,
    pub start_area: [i32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum EntryPhase {
    Selecting,
    AwaitingInfo,
    AwaitingMap,
    Loading,
    AwaitingFinish,
    Ready,
    Rejected,
}

/// 限定普通单人首次进图。构造前由调用方从实际城镇门取得 WDM；不生成未经核实的服务端随机值。
pub struct DungeonEntry {
    selection: SelectDungeon,
    script: DungeonScript,
    phase: EntryPhase,
    info: Option<DungeonInfo>,
    room: Option<Room>,
}

impl DungeonEntry {
    /// 从选图门复查无任务条件、最低等级及普通难度，不默许材料、任务或地狱条件。
    pub fn select(
        pvf: &Archive,
        world: &WorldMap,
        level: u8,
        selection: SelectDungeon,
    ) -> Result<Self> {
        let id = i32::from(selection.dungeon_index);
        ensure!(
            world.dungeons.contains(&[id, -1]),
            "dungeon unavailable at this gate"
        );
        ensure!(
            selection.dungeon_difficulty == 0 && selection.mode == 0,
            "unsupported difficulty or mode"
        );
        let script = DungeonScript::load(pvf, selection.dungeon_index.into())?;
        ensure!(
            i32::from(level)
                >= script
                    .minimum_required_level
                    .context("missing minimum level")?,
            "level too low"
        );
        ensure!(
            script.required_item.is_none()
                && script.tower_maps.is_empty()
                && script.pathgate_object.is_some()
                && !script.mazes.is_empty(),
            "unsupported entry requirements"
        );
        Ok(Self {
            selection,
            script,
            phase: EntryPhase::Selecting,
            info: None,
            room: None,
        })
    }

    /// 服务端抽取候选和客户端核对通知共用本次选择的声明。
    pub fn script(&self) -> &DungeonScript {
        &self.script
    }

    /// 已通过起始房间检查的地图资料，仅允许加载阶段安装额外通行表。
    pub fn loading_room(&mut self) -> Result<&mut Room> {
        ensure!(self.phase == EntryPhase::Loading, "room not loading");
        self.room.as_mut().context("missing loading room")
    }

    /// 外部只读状态，解析失败不推进会话。
    pub fn phase(&self) -> EntryPhase {
        self.phase
    }

    /// 返回已经通过地图和通行记录校验的房间。
    pub fn room(&self) -> Option<&Room> {
        self.room.as_ref()
    }

    /// 命令 16 的成功分支本身不切图，通知 28 才确定迷宫；拒绝后会话终止。
    pub fn reply(&mut self, frame: &Frame) -> Result<SelectDungeonReply> {
        ensure!(
            self.phase == EntryPhase::Selecting
                && frame.kind == 1
                && frame.opcode == dungeon::SELECT_DUNGEON,
            "unexpected SELECT_DUNGEON reply"
        );
        let reply = SelectDungeonReply::parse(&frame.body)?;
        self.phase = match reply {
            SelectDungeonReply::Accepted => EntryPhase::AwaitingInfo,
            SelectDungeonReply::Rejected { .. } => EntryPhase::Rejected,
        };
        Ok(reply)
    }

    /// 28、29、30 的入场顺序。29 成功读完 TIL 和通道之前不允许提交加载完成。
    pub fn notify(&mut self, pvf: &Archive, catalog: &MapCatalog, frame: &Frame) -> Result<()> {
        match (self.phase, Notification::parse(frame)?) {
            // 参考端以通知 28 确认选图，允许不单独发成功应答。收到一次应答后不能再次应答。
            (EntryPhase::Selecting | EntryPhase::AwaitingInfo, Notification::DungeonInfo(info)) => {
                ensure!(
                    info.dungeon_index == self.selection.dungeon_index
                        && info.dungeon_difficulty == self.selection.dungeon_difficulty,
                    "selection mismatch"
                );
                let maze = self
                    .script
                    .mazes
                    .get(usize::from(info.maze_index))
                    .context("unknown maze")?;
                ensure!(maze.quest_connection.is_none(), "quest state required");
                ensure!(
                    maze.boss_map.contains(&info.boss_position.map(i32::from)),
                    "invalid boss position"
                );
                self.info = Some(info);
                self.phase = EntryPhase::AwaitingMap;
            }
            (EntryPhase::AwaitingMap, Notification::StartMap(start)) => {
                self.room = Some(self.load_room(pvf, catalog, start)?);
                self.phase = EntryPhase::Loading;
            }
            (EntryPhase::AwaitingFinish, Notification::FinishLoading) => {
                self.phase = EntryPhase::Ready
            }
            _ => bail!("unexpected dungeon notification during {:?}", self.phase),
        }
        Ok(())
    }

    /// 首次进图不能复用未建立的房间；地图必须满足本迷宫、坐标和 MAP 的起始区域声明。
    fn load_room(&self, pvf: &Archive, catalog: &MapCatalog, start: StartMap) -> Result<Room> {
        let info = self.info.as_ref().context("missing dungeon info")?;
        let maze = &self.script.mazes[usize::from(info.maze_index)];
        let pos = start.position.map(i32::from);
        let data = match &start.info {
            MapInfo::Create(data) | MapInfo::Recreate(data) => data,
            MapInfo::Reuse => bail!("cannot reuse absent map"),
        };
        let map_index = data.map_index;
        ensure!(
            catalog.initial_maps(info, maze, pos)?.contains(&map_index),
            "map outside entry candidates"
        );
        let entry = catalog.maps.get(&map_index).context("unknown entry map")?;
        let map = &entry.map.dungeon;
        let start_area = map
            .dungeon_start_area
            .context("missing dungeon start area")?;
        let gates = path_gates(
            self.script
                .pathgate_object
                .context("missing pathgate object")?,
            map.pathgate_pos.context("missing pathgate pos")?,
            maze.cell(pos)?,
            pos,
            info.boss_position.map(i32::from),
        );
        let collision = CNRDMap::load(pvf, &entry.path, &entry.map)?;
        Ok(Room {
            start,
            map_index,
            gates,
            collision,
            start_area,
        })
    }

    /// 命令 40 只确认本端加载，仍需通知 30 才能进入房间。
    pub fn finish_loading(&mut self, body: &[u8]) -> Result<FinishLoading> {
        ensure!(
            self.phase == EntryPhase::Loading,
            "unexpected FINISH_LOADING"
        );
        let request = FinishLoading::parse(body)?;
        self.phase = EntryPhase::AwaitingFinish;
        Ok(request)
    }
}
