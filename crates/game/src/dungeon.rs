//! 普通地下城的 MAP 登记、迷宫房间与单人进图顺序。地图和生成记录以服务端通知为准。
pub mod battle;
pub mod countdown;
pub mod buildings;
pub mod event_monsters;
pub mod warroom;
mod battle_talk;
pub use battle_talk::{BattleTalk, TalkImage};
mod tower;
mod entry;
mod layout;
pub mod score;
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
pub use entry::LoadingValues;
pub use layout::{DungeonLayout, QuestRoomOverride};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct RegisteredMap {
    pub path: String,
    pub map: Map,
}

/// 4BA8C6、630C9A、630E84 读取当前地下城编号，判定移动时是否产生水下气泡。
pub(crate) fn water_bubbles(dungeon: Option<u16>) -> bool {
    matches!(dungeon, Some(15 | 16))
}

/// B230FD → B07940 按选图编号判断有无难度档位。账号暂时只能选普通时仍返回 Some(0)。
pub fn worldmap_difficulty(index: i32, difficulty: u8) -> Option<u8> {
    (!(11000..12000).contains(&index)).then_some(difficulty)
}

/// 953BE3..953C21 普通地下城与塔内只允许这组 NPC 打开服务菜单。
pub fn is_dungeon_npc(index: u32) -> bool {
    (1000..2000).contains(&index)
}

/// 5200E1..520114 首领地图会把地下城 NPC 的 Z 抬高，直到结算才落到角色身边。
pub fn npc_waits_for_result(map: &Map, index: i32) -> bool {
    map.kind.as_deref() == Some("[boss]") && u32::try_from(index).is_ok_and(is_dungeon_npc)
}

/// map.lst 的编号索引供各副本共用，不按目录前缀推断房间归属。
pub struct MapCatalog {
    pub maps: BTreeMap<u16, RegisteredMap>,
    /// 按地下城登记 QST 的任务号、指定地图和出现概率。队友任务也可能改变通知 29。
    quest_maps: BTreeMap<u16, Vec<(u16, u16, u8)>>,
    pub(crate) apc_paths:BTreeMap<u32,String>,
    apc_points: BTreeMap<i32,Vec<u16>>,
    apc_levels:BTreeMap<i32,u8>,
    monster_tables: std::sync::Arc<dnf_pvf::monster::MonsterTables>,
    monster_resources: std::sync::Arc<battle::MonsterResources>,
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
        // DungeonLoader.AppendRandomApcs 的候选还包括从未在固定行中出现的登记角色。
        let list = "aicharacter/aicharacter.lst";
        let apc_paths = numbered_paths(&pvf.read(list)?)?;
        let mut apc_levels = BTreeMap::new();
        let mut apc_points = BTreeMap::<i32,Vec<u16>>::new();
        for (&index, name) in &apc_paths {
            let path = resolve(list, name)?;
            let doc = dnf_pvf::monster::MonsterDocument::parse(&pvf.read(&path)?)?;
            let level = u8::try_from(doc.field("[minimum info]")?.integer(5)?)?;
            ensure!(level!=0, "invalid APC level {path}");
            apc_levels.insert(index.try_into()?, level);
            if let Some(field) = doc.get("[appearance point]") {
                let points = field.integer(0)?;
                ensure!(points >= 0, "invalid appearance point {path}");
                if points > 0 {
                    apc_points.entry(points).or_default().push(index.try_into()?);
                }
            }
        }
        let mut quest_maps = BTreeMap::<_, Vec<_>>::new();
        for (quest, definition) in dnf_pvf::quest::QuestDefinition::catalog(pvf)? {
            // DungeonLoader.BuildQuestRoom 跳过全 -1 的空声明和第二列未支持的规则。
            let Some([dungeon, -1, map, chance]) = definition.appear_map else { continue };
            if [dungeon, map, chance] == [-1; 3] {
                continue;
            }
            let map = u16::try_from(map)?;
            ensure!(map != 0 && maps.contains_key(&map) && (0..=100).contains(&chance),
                "invalid quest room for quest {quest}");
            quest_maps.entry(u16::try_from(dungeon)?).or_default()
                .push((quest, map, chance as u8));
        }
        Ok(Self {
            maps,quest_maps,apc_paths,apc_levels,apc_points,
            monster_tables: std::sync::Arc::new(dnf_pvf::monster::MonsterTables::load(pvf)?),
            monster_resources: std::sync::Arc::new(battle::MonsterResources::load(pvf)?),
        })
    }

    /// 两张指定表分别约束普通房和首领房。没有对应指定表才按 MAP 类型、归属和图形查找。
    /// 第二列为入口声明，不能作为另一个可匹配的第一列。
    pub fn candidates(
        &self,
        info: &DungeonInfo,
        maze: &MazeInfo,
        pos: [i32; 2],
    ) -> Result<Vec<u16>> {
        let boss = !maze.boss_map.contains(&[-1, -1]) && pos == info.boss_position.map(i32::from);
        self.room_candidates(info.dungeon_index, maze, pos, boss)
    }

    /// 同一格在领主转移前后可承担不同用途，分别遵守两张指定表。
    fn room_candidates(
        &self,
        dungeon: u16,
        maze: &MazeInfo,
        pos: [i32; 2],
        boss: bool,
    ) -> Result<Vec<u16>> {
        let shape = maze.cell(pos)?;
        let kind = if boss { "[boss]" } else { "[normal]" };
        let spec = maze.specified(pos, boss).filter(|v| !v.is_empty());
        if let Some(ids) = spec {
            let mut result = Vec::new();
            for &id in ids {
                let index = u16::try_from(id)?;
                ensure!(
                    self.maps.contains_key(&index),
                    "unknown specified map {index}"
                );
                result.push(index);
            }
            return Ok(result);
        }
        Ok(self.matching_maps(dungeon, shape, kind))
    }

    /// LoadMatchingRoom 按所属地下城、通路图形和类型查表，假领主房直接使用此入口。
    fn matching_maps(&self, dungeon: u16, shape: u8, kind: &str) -> Vec<u16> {
        self
            .maps
            .iter()
            .filter_map(|(&id, entry)| {
                let map = &entry.map;
                let data = &map.dungeon;
                (map.kind.as_deref() == Some(kind)
                    && data.dungeons.contains(&i32::from(dungeon))
                    && data.greed.iter().any(|pair| pair[0] == shape))
                .then_some(id)
            })
            .collect()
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
    pub fn neighbor(self, [x, y]: [i32; 2]) -> [i32; 2] {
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
    /// 场景切换时从当前 MAP 与本机画质装入，队伍和 APC 共用。
    pub shadow_type: crate::character::character_entry::ShadowType,
    pub monster_difficulty: battle::MonsterDifficulty,
    /// 当前房间的创建记录。复用时只更新本次报文携带的随机种子与标志。
    pub start: StartMap,
    pub map_index: u16,
    pub gates: Vec<PathGate>,
    pub collision: CNRDMap,
    pub start_area: Option<[i32; 4]>,
}

impl Room {
    /// 43FBB0 使用 DGN 安装的塔类型，不能从地图编号推导。
    pub(crate) fn tower_dungeon(&self) -> bool {
        self.monster_difficulty.tower
    }

    /// 441A70 的场景号用于角色出生前选择技能段，地狱派对仍属于普通地下城。
    pub fn skill_mode(&self) -> i32 {
        if crate::global::object::IsTowerDungeon(self) {
            10
        } else if self.monster_difficulty.war_room {
            6
        } else {
            3
        }
    }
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

/// 普通单人和组队共用的选图、首次进图和相邻房间加载。
pub struct DungeonEntry {
    tower: Option<tower::DeathTower>,
    dungeon: Option<(SelectDungeon,DungeonScript)>,
    /// 仅记录世界地图提供的难度，直接进入的房间没有选图档位。
    selected_difficulty: Option<u8>,
    /// 4ABB28 的剩余量属于所选迷宫，离开房间时不重置。
    destroy_remaining: Vec<(u16, u32)>,
    phase: EntryPhase,
    layout: Option<DungeonLayout>,
    room: Option<Room>,
    visited: BTreeMap<[u8; 2], Room>,
}

impl DungeonEntry {
    /// 决斗场没有地下城的怪物等级和血条基准。
    pub fn pvp(map_index:u16, collision:CNRDMap, start_area:[i32;4], room_id:u16,
        shadow_type:crate::character::character_entry::ShadowType)->Self {
        Self::arena(map_index,collision,start_area,room_id,shadow_type,battle::MonsterDifficulty::without_dungeon())
    }

    /// 练习场没有固定的 DGN 等级，按进入者等级读取血条基准及召唤成长表。
    pub fn training(map_index:u16, collision:CNRDMap, start_area:[i32;4], level:u8,
        shadow_type:crate::character::character_entry::ShadowType)->Self {
        let mut difficulty=battle::MonsterDifficulty::without_dungeon();
        difficulty.basis=i32::from(level);
        Self::arena(map_index,collision,start_area,0,shadow_type,difficulty)
    }

    /// 决斗场和单人修炼道场直接安装 MAP，跳过地下城的迷宫、通道、怪物表和加载应答。
    fn arena(
        map_index: u16,
        collision: CNRDMap,
        start_area: [i32; 4],
        room_id: u16,
        shadow_type: crate::character::character_entry::ShadowType,
        monster_difficulty:battle::MonsterDifficulty,
    ) -> Self {
        let room=Room{
            shadow_type,
            map_index, collision, start_area:Some(start_area), gates:Vec::new(),
            monster_difficulty,
            start:StartMap{position:room_id.to_le_bytes(),map_random_seed:u32::from(map_index),
                dungeon_flags:0,info:MapInfo::Reuse},
        };
        Self{tower:None,dungeon:None,selected_difficulty:None,destroy_remaining:Vec::new(),phase:EntryPhase::Ready,layout:None,room:Some(room),visited:BTreeMap::new()}
    }
    /// 无 DGN 的房间不进入通关、疲劳和迷宫分支。
    pub fn is_arena(&self)->bool{self.dungeon.is_none()}

    /// 仅向本次迷宫开放已通过通知 28 验证的候选和领主坐标。
    pub fn layout(&self) -> Option<&DungeonLayout> {
        self.layout.as_ref()
    }

    /// 8ABDC2、8ABE60 按本次选择的迷宫装入破坏条件，离屏直达入口使用同一张表。
    fn destruction_targets(maze: &MazeInfo) -> Result<Vec<(u16, u32)>> {
        maze.clear_condition.iter()
            .filter(|(kind, _)| kind == "[destroy object]")
            .map(|(_, [id, count])| Ok((u16::try_from(*id)?, u32::try_from(*count)?)))
            .collect()
    }

    /// 4ABB47…4ABBBF 仅消耗当前迷宫内模板匹配且尚未完成的破坏目标。
    pub fn record_destruction(&mut self, index: u16) -> bool {
        let mut changed = false;
        for (id, left) in &mut self.destroy_remaining {
            if *id == index && *left != 0 {
                *left -= 1;
                changed = true;
            }
        }
        changed
    }

    /// 4ABC14 汇总每行剩余数。只有破坏目标的迷宫才按该表替代普通领主通关。
    pub fn destruction_clear(&self) -> Option<bool> {
        if self.destroy_remaining.is_empty() {
            return None;
        }
        Some(self.destroy_remaining.iter().all(|&(_, left)| left == 0))
    }

    /// 客户端切换本房通道附件时复用当前通行表。
    pub fn current_mut(&mut self) -> Option<&mut Room> {
        self.room.as_mut()
    }

    /// 判断是否可以沿通知 29 的复用分支恢复。
    pub fn visited(&self, position: [u8; 2]) -> bool {
        self.visited.contains_key(&position)
    }

    /// 108E53C 只包含已经建立的地图，当前房和回访缓存共同构成这张表。
    pub fn loaded_room(&self, position: [u8; 2]) -> Option<&Room> {
        self.room.as_ref().filter(|room| room.start.position == position)
            .or_else(|| self.visited.get(&position))
    }

    /// 复查选图门归属和地下城声明。任务及账号难度由选图和频道准入分别校验。
    pub fn select(
        pvf: &Archive,
        world: &WorldMap,
        level: u8,
        selection: SelectDungeon,
    ) -> Result<Self> {
        let id = i32::from(selection.dungeon_index);
        ensure!(
            world.dungeons.iter().any(|row| row[0] == id),
            "dungeon unavailable at this gate"
        );
        if selection.mode == 1 {
            ensure!(
                world.hell_dungeon == Some(1) && !world.item_condition.is_empty(),
                "hell gate unavailable"
            );
        }
        let mut entry = Self::from_selection(pvf, level, selection)?;
        entry.selected_difficulty = worldmap_difficulty(id, entry.difficulty());
        Ok(entry)
    }

    /// 4353FF 直接选教学地下城，不经世界地图。资格由频道按选角进度验证。
    pub fn tutorial(pvf: &Archive, level: u8) -> Result<Self> {
        Self::from_selection(pvf, level, dungeon::TUTORIAL)
    }

    /// 只有经核准的教学入口可跳过疲劳与虚弱。
    pub fn is_tutorial(&self) -> bool {
        self.dungeon.as_ref().is_some_and(|(s,_)| *s == dungeon::TUTORIAL)
    }

    /// 所有入口共用 DGN 读取、等级和模式检查。
    fn from_selection(pvf: &Archive, level: u8, selection: SelectDungeon) -> Result<Self> {
        ensure!(
            selection.dungeon_difficulty <= dungeon::MAX_DIFFICULTY && selection.mode <= 1,
            "unsupported difficulty or mode"
        );
        let script = DungeonScript::load(pvf, selection.dungeon_index.into())?;
        ensure!(script.meets_level(level), "level too low");
        let tower = tower::DeathTower::load(&script)?;
        ensure!(script.normal_entry() || ((tower.is_some() || script.power_entry()) && selection.mode == 0),
            "unsupported entry requirements");
        ensure!(
            selection.mode == 0 || script.has_seal(),
            "missing hell room"
        );
        Ok(Self {
            tower,
            dungeon: Some((selection,script)),
            selected_difficulty: None,
            destroy_remaining: Vec::new(),
            phase: EntryPhase::Selecting,
            layout: None,
            room: None,
            visited: BTreeMap::new(),
        })
    }

    /// 服务端抽取候选和客户端核对通知共用本次选择的声明。
    pub fn script(&self) -> &DungeonScript {
        &self.dungeon.as_ref().expect("DGN entry required").1
    }

    /// 本次命令 16 选择的难度，进入房间前由通知 28 复核，后续换房保持不变。
    pub fn difficulty(&self) -> u8 {
        self.dungeon.as_ref().map_or(0,|(s,_)|s.dungeon_difficulty)
    }

    /// 标题只显示选图时提供的难度。战斗计算仍读取命令 16 的原始难度。
    pub fn selected_difficulty(&self) -> Option<u8> {
        self.selected_difficulty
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
            _ => EntryPhase::Rejected,
        };
        Ok(reply)
    }

    /// 28、29、30 的入场顺序。29 成功读完 TIL 和通道之前不允许提交加载完成。
    pub fn notify(&mut self, pvf: &Archive, catalog: &MapCatalog, frame: &Frame) -> Result<()> {
        self.notify_with_map_commit(pvf, catalog, frame, || Ok(()))
    }

    /// 首次创建地图时，在通过通道和地图校验后、替换当前房间前提交入场消耗。折返不重复扣费。
    pub fn notify_with_map_commit(
        &mut self,
        pvf: &Archive,
        catalog: &MapCatalog,
        frame: &Frame,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let (selection,script)=self.dungeon.as_ref().context("dungeon notification outside dungeon")?;
        match (self.phase, Notification::parse(frame)?) {
            (EntryPhase::Selecting | EntryPhase::AwaitingInfo, info @ Notification::DeathTowerInfo { .. }) => {
                ensure!(self.tower_info().as_ref() == Some(&info), "invalid tower info");
                self.phase = EntryPhase::AwaitingMap;
            }
            (EntryPhase::AwaitingMap | EntryPhase::Ready, Notification::StartDeathTowerMap { floor, map_random_seed, map }) => {
                self.start_floor(pvf, catalog, floor, map_random_seed, map, commit)?;
                self.phase = EntryPhase::Loading;
            }
            // 参考端以通知 28 确认选图，允许不单独发成功应答。收到一次应答后不能再次应答。
            (EntryPhase::Selecting | EntryPhase::AwaitingInfo, Notification::DungeonInfo(info)) => {
                ensure!(
                    self.tower.is_none() && info.dungeon_index == selection.dungeon_index
                        && info.dungeon_difficulty == selection.dungeon_difficulty,
                    "selection mismatch"
                );
                let mut layout = catalog.layout(script, info)?;
                layout.start_boss_route()?;
                if selection.mode == 1 {
                    layout.install_seal(script, catalog)?;
                }
                let maze = &script.mazes[usize::from(layout.info.maze_index)];
                self.destroy_remaining = Self::destruction_targets(maze)?;
                self.layout = Some(layout);
                self.phase = EntryPhase::AwaitingMap;
            }
            (EntryPhase::AwaitingMap | EntryPhase::Ready, Notification::StartMap(start)) => {
                // RandomHell 的队长仍以普通模式提交。直到 29 才能区分封印位于原点和未开启。
                if self.phase == EntryPhase::AwaitingMap
                    && selection.mode == 0
                    && matches!(&start.info,MapInfo::Create(data) if data.hell_enabled!=0)
                {
                    self.layout
                        .as_mut()
                        .context("missing dungeon info")?
                        .install_seal(script, catalog)?;
                }
                self.start_room(pvf, catalog, start, commit)?;
                self.phase = EntryPhase::Loading;
            }
            (EntryPhase::AwaitingFinish, Notification::FinishLoading) => {
                self.phase = EntryPhase::Ready
            }
            _ => bail!("unexpected dungeon notification during {:?}", self.phase),
        }
        Ok(())
    }

    /// 494520 按格子复用或重建。先验证下一间再换出当前房间，错误报文不改变访问记录。
    fn start_room(
        &mut self,
        pvf: &Archive,
        catalog: &MapCatalog,
        start: StartMap,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let layout = self.layout.as_ref().context("missing dungeon info")?;
        let pos = start.position;
        if let Some(current) = &self.room {
            ensure!(
                current
                    .gates
                    .iter()
                    .any(|g| g.destination == Some(pos.map(i32::from))),
                "no pathgate to next room"
            );
        }
        let next = match &start.info {
            MapInfo::Reuse => {
                ensure!(!layout.reload_boss(pos), "cannot reuse previous boss target");
                let mut old = self
                    .visited
                    .remove(&pos)
                    .context("cannot reuse absent map")?;
                old.start.map_random_seed = start.map_random_seed;
                old.start.dungeon_flags = start.dungeon_flags;
                old
            }
            MapInfo::Create(data) | MapInfo::Recreate(data) => {
                // DungeonRoomsHandler 只为已走过的格发状态 2，首次创建必须与扣费分支一致。
                let reload = matches!(start.info, MapInfo::Recreate(_));
                ensure!(reload == self.visited.contains_key(&pos), "invalid map creation state");
                if layout.dummy.is_some() {
                    ensure!(reload == layout.reload_boss(pos), "unexpected boss room reload");
                }
                if self.room.is_none() {
                    ensure!(
                        layout
                            .starts
                            .iter()
                            .any(|(p, ids)| *p == pos && ids.contains(&data.map_index)),
                        "map outside entry candidates"
                    );
                }
                let room = layout.room(pvf, catalog, self.script(), start)?;
                if !reload {
                    commit()?;
                }
                self.visited.remove(&pos);
                room
            }
        };
        if let Some(previous) = self.room.replace(next) {
            self.visited.insert(previous.start.position, previous);
        }
        Ok(())
    }

    /// 命令 40 只确认本端加载，仍需通知 30 才能进入房间。
    pub fn finish_loading(&mut self, body: &[u8]) -> Result<FinishLoading> {
        let request = FinishLoading::parse(body)?;
        self.await_finish()?;
        Ok(request)
    }

    /// 窗口排入命令 40 后立即禁止重复提交，正文由持有最新角色资料的连接线程生成。
    pub fn await_finish(&mut self) -> Result<()> {
        ensure!(
            self.phase == EntryPhase::Loading,
            "unexpected FINISH_LOADING"
        );
        self.phase = EntryPhase::AwaitingFinish;
        Ok(())
    }

    /// 服务端已核对全部在线成员的命令 40，按房间只发布一次 30。
    pub fn release_loading(&mut self) -> Result<Frame> {
        ensure!(self.phase == EntryPhase::Loading, "room not loading");
        let done = Notification::FinishLoading.frame()?;
        self.phase = EntryPhase::Ready;
        Ok(done)
    }
}

impl DungeonLayout {
    /// 按本次迷宫的实际格子安装通道和通行表。起始矩形只在首次放置角色时使用。
    pub fn room(
        &self,
        pvf: &Archive,
        catalog: &MapCatalog,
        script: &DungeonScript,
        start: StartMap,
    ) -> Result<Room> {
        let map_index = match &start.info {
            MapInfo::Create(data) | MapInfo::Recreate(data) => data.map_index,
            MapInfo::Reuse => bail!("cannot construct a reused map"),
        };
        ensure!(
            self.rooms
                .iter()
                .any(|r| r.position == start.position && r.maps.contains(&map_index))
                || (self.info.boss_position != start.position
                    && self.quest_rooms.iter().any(|r| r.position == start.position && r.map == map_index)),
            "map outside maze candidates"
        );
        let maze = script
            .mazes
            .get(usize::from(self.info.maze_index))
            .context("unknown maze")?;
        let pos = start.position.map(i32::from);
        let entry = catalog.maps.get(&map_index).context("unknown map")?;
        let map = &entry.map.dungeon;
        let gates = path_gates(
            script.pathgate_object.context("missing pathgate object")?,
            map.pathgate_pos.context("missing pathgate pos")?,
            maze.cell(pos)?,
            pos,
            self.info.boss_position.map(i32::from),
        );
        let collision = CNRDMap::load(pvf, &entry.path, &entry.map)?;
        let mut monster_difficulty = battle::MonsterDifficulty::new(script, self.info.dungeon_difficulty)?;
        monster_difficulty.dungeon_index = Some(self.info.dungeon_index);
        if !maze.boss_map.contains(&[-1, -1]) {
            monster_difficulty.boss_position = Some(self.info.boss_position);
        }
        Ok(Room {
            shadow_type: Default::default(),
            monster_difficulty,
            start,
            map_index,
            gates,
            collision,
            start_area: map.dungeon_start_area,
        })
    }
}

#[cfg(feature = "probe")]
mod entry_probe;
