//! Citris-60 地下城声明。迷宫编号按 [maze info] 顺序，地图编号来自 map.lst。
use super::{Reader, resolve};
use crate::{Archive, appearance::numbered_paths, character::TextValue, script::TokenKind};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

mod exorcism;
mod revision;
mod revival;
mod talk;
mod warroom;
pub use exorcism::Exorcism;
pub use revision::RevisionTable;
pub use talk::{Talk, TalkAction, TalkCommand, TalkImageKind};
pub use warroom::{WarArea, WarRoomEqualize, WarRoomLevel, WarRoomRules};

impl Reader {
    /// 非标签参数才属于当前记录，不能从下一段借值。
    pub(super) fn has_field(&self) -> bool {
        self.more() && self.values[self.at].kind != TokenKind::Tag
    }
    /// 对声明数量先检查剩余词元，不按不可信的脚本计数预分配。
    pub(super) fn count(&mut self) -> Result<usize> {
        let n = usize::try_from(self.integer()?)?;
        ensure!(n <= self.values.len() - self.at, "truncated counted list");
        Ok(n)
    }
    /// 读取带计数的整数组，索引和重复值按原顺序保留。
    pub(super) fn counted<const N: usize>(&mut self) -> Result<Vec<[i32; N]>> {
        (0..self.count()?).map(|_| self.integers()).collect()
    }
    /// 读取按闭合标签终止的定长整数记录。
    pub(super) fn rows<const N: usize>(&mut self, end: &str) -> Result<Vec<[i32; N]>> {
        let mut rows = Vec::new();
        while !self.ended(end)? {
            rows.push(self.integers()?);
        }
        Ok(rows)
    }
    /// 整数列表按原顺序消费，不将标量扩展为区间。
    pub(super) fn list(&mut self, end: &str) -> Result<Vec<i32>> {
        let mut values = Vec::new();
        while !self.ended(end)? {
            values.push(self.integer()?);
        }
        Ok(values)
    }
    /// 899610 浮点读取，拒绝非有限值。
    fn float(&mut self) -> Result<f32> {
        let t = self.next()?;
        ensure!(t.kind == TokenKind::Atom, "expected number");
        let v = t.value.parse::<f32>()?;
        ensure!(v.is_finite(), "non-finite DGN value");
        Ok(v)
    }
    /// 浮点参数按读取器规定的列数分组。
    fn floats<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut row = [0.; N];
        for value in &mut row {
            *value = self.float()?;
        }
        Ok(row)
    }
    /// 本版本 nation code 为 1，语言表 10000..10015 为 A..P。DGN 和 MAP 共用转换。
    pub(super) fn greed(&mut self) -> Result<Vec<u8>> {
        self.string()?
            .bytes()
            .filter(|b| !matches!(b, b' ' | b'\r' | b'\n'))
            .map(|b| {
                ensure!((b'A'..=b'P').contains(&b), "invalid Citris grid symbol {b}");
                Ok(b - b'A')
            })
            .collect()
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct MapSpecification {
    pub position: [i32; 2],
    pub maps: Vec<i32>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MazeInfo {
    pub size: [i32; 2],
    pub greed: Vec<u8>,
    pub start_map: Vec<[i32; 2]>,
    pub boss_map: Vec<[i32; 2]>,
    pub map_specification: Vec<MapSpecification>,
    pub boss_map_specification: Vec<MapSpecification>,
    pub quest_connection: Option<(i32, i32, Option<i32>)>,
    pub clear_condition: Vec<(String, [i32; 2])>,
    pub escape_hell: Option<i32>,
    pub seal_door_map_index: Option<i32>,
    pub seal_door_pos: Option<[i32; 2]>,
}

impl MazeInfo {
    /// 8AC0E1/4053DB 均用 y * width + x。短表不推断缺失图形。
    pub fn cell(&self, [x, y]: [i32; 2]) -> Result<u8> {
        let [w, h] = self.size;
        ensure!(
            (0..w).contains(&x) && (0..h).contains(&y),
            "outside maze ({x},{y})"
        );
        let index = y
            .checked_mul(w)
            .and_then(|v| v.checked_add(x))
            .context("maze index overflow")?;
        self.greed
            .get(index as usize)
            .copied()
            .context("undeclared maze cell")
    }
    /// 8AC0F6 与 8AC149 分开保存普通和首领候选，重复声明先清空对应容器。
    pub fn specified(&self, pos: [i32; 2], boss: bool) -> Option<&[i32]> {
        let rows = if boss {
            &self.boss_map_specification
        } else {
            &self.map_specification
        };
        rows.iter()
            .rev()
            .find(|r| r.position == pos)
            .map(|r| r.maps.as_slice())
    }
    /// 检查脚本声明的坐标。保留无首领哨兵和未填满的格子，缺失格不能参与进图。
    fn check(&self) -> Result<()> {
        let [w, h] = self.size;
        ensure!(
            w > 0 && h > 0 && !self.greed.is_empty(),
            "missing maze size or greed"
        );
        ensure!(
            self.greed.len() <= usize::try_from(w.checked_mul(h).context("maze overflow")?)?,
            "too many grid symbols"
        );
        for &p in &self.start_map {
            self.cell(p)?;
        }
        for &p in &self.boss_map {
            if p != [-1, -1] {
                self.cell(p)?;
            }
        }
        for spec in self
            .map_specification
            .iter()
            .chain(&self.boss_map_specification)
        {
            self.cell(spec.position)?;
        }
        Ok(())
    }
    /// 读取单个迷宫的声明，严格区分选图条件、指定房间和通关条件。
    fn read(&mut self, tag: &str, r: &mut Reader) -> Result<()> {
        match tag {
            "[size]" => self.size = r.integers()?,
            "[greed]" => self.greed = r.greed()?,
            "[start map]" => self.start_map = r.rows("[/start map]")?,
            "[boss map]" => self.boss_map = r.rows("[/boss map]")?,
            "[map specification]" | "[boss map specification]" => {
                let spec = MapSpecification {
                    position: r.integers()?,
                    maps: r.list(&format!("[/{}", &tag[1..]))?,
                };
                if tag == "[map specification]" {
                    self.map_specification.push(spec);
                } else {
                    self.boss_map_specification.push(spec);
                }
            }
            "[quest connection]" => {
                let [state, quest] = r.integers()?;
                ensure!((-1..=1).contains(&state), "invalid quest state");
                self.quest_connection =
                    Some((state, quest, (state == 0).then(|| r.integer()).transpose()?));
            }
            "[clear condition]" => loop {
                let kind = r.tag()?;
                match kind.as_str() {
                    "[/clear condition]" => break,
                    "[destroy object]" | "[clear map]" | "[hunt monster]" | "[hunt apc]"
                    | "[hunt boss]" => self.clear_condition.push((kind, r.integers()?)),
                    _ => bail!("unknown clear condition {kind}"),
                }
            },
            "[escape hell]" => self.escape_hell = Some(r.integer()?),
            "[seal door map index]" => self.seal_door_map_index = Some(r.integer()?),
            "[seal door pos]" => self.seal_door_pos = Some(r.integers()?),
            _ => bail!("unsupported DGN maze tag {tag}"),
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SpecialPassiveObjectItem {
    pub index: i32,
    pub value: i32,
    pub items: Vec<[i32; 2]>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EventMonster {
    pub header: [i32; 2],
    pub entries: Vec<[i32; 5]>,
}

impl EventMonster {
    /// 8ACF69/8AD0A8覆盖双整数头并追加五整数行；次数非零时原容器必须非空。
    fn read(r: &mut Reader, end: &str, previous: Option<Self>) -> Result<Self> {
        let header: [i32; 2] = r.integers()?;
        let mut entries = previous.map_or_else(Vec::new, |old| old.entries);
        entries.extend(r.rows::<5>(end)?);
        ensure!(header[0] == 0 || !entries.is_empty(), "nonzero event attempts require entries");
        Ok(Self { header, entries })
    }
}

#[derive(Clone, Debug, Serialize)]
pub enum BossRoomEntranceCondition {
    HuntMonster(Vec<[i32; 3]>),
    Seeking(Vec<[i32; 2]>),
}

/// 特殊地下城的参数保留标签原名及各自读取宽度，不向普通副本注入缺省值。
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Parameter {
    Integer(i32),
    Float(f32),
    Text(String),
    Integers(Vec<i32>),
    Floats(Vec<f32>),
    Equalization(Vec<[f32; 13]>),
    DifficultyBonus([[f32; 4]; 13]),
    Recovery((i32, i32, f32), Vec<[f32; 3]>),
    Dialog(i32, TextValue, String),
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DungeonScript {
    pub name: Option<TextValue>,
    pub explain: Option<TextValue>,
    pub entering_title: Option<String>,
    pub cutscene_image: Option<(String, i32)>,
    pub minimap_image: Option<String>,
    pub worldmap_info: Option<([[i32; 2]; 2], String)>,
    pub minimum_required_level: Option<i32>,
    pub basis_level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub risk_dungeon: Option<i32>,
    pub recommended_level: Option<[i32; 2]>,
    pub required_item: Option<[i32; 3]>,
    pub experience_increasing_point: Option<f32>,
    pub champion: Option<[i32; 4]>,
    pub pathgate_object: Option<[i32; 10]>,
    pub mazes: Vec<MazeInfo>,
    pub special_passive_object_item: Vec<SpecialPassiveObjectItem>,
    /// 49CB29 清零，8ACC30 逐项覆盖，保持原始顺序。
    pub hit_count: [i32; 4],
    /// 49CB41 和 8ACC75 读写的原始整数，未换算为概率。
    pub seal_door_appear_rate: i32,
    pub event_monster: Option<EventMonster>,
    pub event_monster2: Option<EventMonster>,
    pub boss_room_entrance_condition: Option<BossRoomEntranceCondition>,
    pub items: Vec<[i32; 2]>,
    pub tower_maps: Vec<[i32; 2]>,
    /// 495D1C 由 DGN 引用的独立脚本。只在完整装载时读取，不在选图摘要展开。
    #[serde(skip)]
    pub revision_table: Option<RevisionTable>,
    pub parameters: Vec<(String, Parameter)>,
}

impl DungeonScript {
    /// 49D222 默认启用，8AD945 把整数转成布尔值，42BB75 在结算时传给翻牌窗口。
    pub fn gold_card_use(&self) -> bool {
        !matches!(self.parameters.iter().rev().find(|(tag, _)| tag == "[gold card use]"),
            Some((_, Parameter::Integer(0))))
    }

    /// 8AD61E → 49694C → B07960。发牌上限也是结算界面每席的槽数，未发的槽仍然显示。
    pub fn tower_max_clear_item_num(&self) -> Option<usize> {
        self.parameters.iter().find_map(|(name, value)| match value {
            Parameter::Integer(count) if name == "[tower max clear item num]" => {
                usize::try_from(*count).ok()
            }
            _ => None,
        })
    }

    /// 8AD421、A65D10、5514F0 按楼层选择开场或清场的首条对话，保留 string.lst 引用。
    pub fn tower_dialog(&self, floor: u16, complete: bool) -> Option<&TextValue> {
        let phase = if complete { "on complete" } else { "on start" };
        self.parameters.iter().find_map(|(_, p)| match p {
            Parameter::Dialog(n, text, event) if *n == i32::from(floor) && event == phase => Some(text),
            _ => None,
        })
    }

    /// 选图时尚未下发迷宫编号，只检查普通候选中是否声明了完整的封印格。
    pub fn has_seal(&self) -> bool {
        self.mazes.iter().enumerate().any(|(i, maze)| {
            maze.quest_connection.is_none_or(|v| v.0 == -1) && self.seal(i).is_some()
        })
    }

    /// SelectDungeonMaze 先选择布局，ReadHellEntry 只读取该布局内成对的地图和坐标。
    pub fn seal(&self, maze_index: usize) -> Option<([u8; 2], u16)> {
        if !self.parameters.iter().any(|(tag, v)| {
            tag == "[hell dungeon]" && matches!(v, Parameter::Integer(1))
        }) {
            return None;
        }
        let maze = self.mazes.get(maze_index)?;
        let map = maze.seal_door_map_index?;
        let [x, y] = maze.seal_door_pos?;
        if map <= 0 {
            return None;
        }
        Some(([x.try_into().ok()?, y.try_into().ok()?], map.try_into().ok()?))
    }

    /// 单人选图和队伍各席位均按 DGN 的最低入场等级判断。
    pub fn meets_level(&self, level: u8) -> bool {
        self.minimum_required_level
            .is_some_and(|minimum| i32::from(level) >= minimum)
    }

    /// DungeonEntryRules 先按塔和祭坛类型判断，再应用活动副本标志。
    pub fn uses_fatigue(&self) -> bool {
        !self
            .parameters
            .iter()
            .any(|(tag, value)| match (tag.as_str(), value) {
                ("[dungeon type]", Parameter::Text(kind)) => kind == "tower of death",
                ("[blood dungeon]", Parameter::Integer(1)) => true,
                ("[event dungeon]", Parameter::Integer(flag)) => *flag != 0,
                _ => false,
            })
    }

    /// 古代和异界即使消耗疲劳仍免虚弱。教学、攻城由会话入口另行处理。
    pub fn weakness_exempt(&self) -> bool {
        !self.uses_fatigue()
            || self
                .parameters
                .iter()
                .any(|(tag, value)| match (tag.as_str(), value) {
                    ("[ancient dungeon]", Parameter::Integer(flag)) => *flag != 0,
                    ("[dimension dungeon]", Parameter::Integers(group)) => group[0] != 0,
                    _ => false,
                })
    }

    /// [dimension dungeon] 依次为次数分组和该组每日上限，角色详情按原三个分组编号读取。
    pub fn dimension_dungeon(&self) -> Option<(u8, u8)> {
        let (_, Parameter::Integers(row)) = self.parameters.iter().rev()
            .find(|(key, _)| key == "[dimension dungeon]")? else { return None };
        let &[group @ 1..=3, count] = row.as_slice() else { return None };
        Some((group as u8, count.try_into().ok()?))
    }

    /// DungeonLoader.BuildDummyRoute 只接受一项无符号字节范围内的次数，省略即无假领主。
    pub fn dummy_appear_count(&self) -> Result<u8> {
        let mut values = self.parameters.iter().filter(|(key, _)| key == "[dummy appear count]");
        let Some((_, Parameter::Integer(count))) = values.next() else { return Ok(0) };
        ensure!(values.next().is_none(), "duplicate dummy appear count");
        Ok((*count).try_into()?)
    }

    /// [necessary party] 与组队开关独立，实际人数和失败通知由频道按入场规则判定。
    pub fn necessary_party(&self) -> Option<u8> {
        let (_, Parameter::Integer(count)) = self.parameters.iter().rev()
            .find(|(key, _)| key == "[necessary party]")? else { return None };
        (*count).try_into().ok()
    }

    /// 8AD2E2、4C746E。普通地下城没有塔内道具资格，塔内另按 DGN 限制普通消耗品。
    pub fn tower_consumables_only(&self)->Option<bool>{
        (!self.tower_maps.is_empty()).then(||self.parameters.iter().any(|(name,value)|
            name=="[tower limit of stackable item]" && matches!(value,Parameter::Float(v) if *v==1.)))
    }

    /// 普通、远古和异界经同一选图入口。门票、任务、人数和每日次数在频道重新核对。
    pub fn normal_entry(&self) -> bool {
        (self.required_item.is_none()
            || self.parameters.iter().any(|(key, value)| {
                key == "[ancient dungeon]" && matches!(value, Parameter::Integer(1))
            }))
            && self.tower_maps.is_empty()
            && self.pathgate_object.is_some()
            && self.cutscene_image.is_some()
            && self
                .mazes
                .iter()
                .any(|maze| maze.quest_connection.is_none())
            && !self.parameters.iter().any(|(tag, _)| match tag.as_str() {
                "[dungeon type]" | "[powerwar dungeon]" | "[join cost gold]" | "[warroom map index]" => true,
                _ => false,
            })
    }

    /// 从当前登记表收集普通选图会消耗的入场物品，任务道具仍由 STK 决定入库分栏。
    pub fn entry_consumables(archive: &Archive) -> Result<std::collections::BTreeSet<u32>> {
        let list = "dungeon/dungeon.lst";
        let mut items = std::collections::BTreeSet::new();
        // GameServices.cs 1081..1098 在读取登记表时校验同组上限。0 组不占用角色份额。
        let mut limits = [0; 3];
        for path in numbered_paths(&archive.read(list)?)?.values() {
            let path = resolve(list, path)?;
            let script = Self::parse(&archive.read(&path)?).with_context(|| path.clone())?;
            if let Some((group, count)) = script.dimension_dungeon() {
                let limit = &mut limits[usize::from(group - 1)];
                ensure!(*limit == 0 || *limit == count, "conflicting dimension entry limits: {path}");
                *limit = count;
            }
            if let Some([id, count, 1]) = script.required_item
                && id > 0 && count > 0 && (script.normal_entry() || !script.tower_maps.is_empty())
            {
                items.insert(id.try_into()?);
            }
        }
        Ok(items)
    }

    /// 地下城编号只通过 dungeon.lst 解析，不根据名称或路径推断。
    pub fn load(archive: &Archive, id: u32) -> Result<Self> {
        let list = "dungeon/dungeon.lst";
        let paths = numbered_paths(&archive.read(list)?)?;
        let path = resolve(list, paths.get(&id).context("unknown dungeon")?)?;
        let mut script = Self::parse(&archive.read(&path)?).with_context(|| path)?;
        script.revision_table = script.load_revision(archive)?;
        Ok(script)
    }
    /// 8AB68C 起按标签读取，后一个 [maze info] 才开始下一份迷宫。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut script = Self::default();
        while r.more() {
            let tag = r.tag()?;
            script
                .read(&tag, &mut r)
                .with_context(|| format!("DGN {tag}"))?;
        }
        ensure!(
            script.basis_level.is_some() && script.minimum_required_level.is_some(),
            "missing DGN levels"
        );
        ensure!(
            !script.mazes.is_empty() || !script.tower_maps.is_empty(),
            "missing DGN maze or tower maps"
        );
        for maze in &script.mazes {
            maze.check()?;
        }
        Ok(script)
    }
    /// 选图字段和房间字段共用一次读取，遇到未知标签立即报错。
    fn read(&mut self, tag: &str, r: &mut Reader) -> Result<()> {
        match tag {
            "[name]" => self.name = Some(TextValue::from_token(r.next()?)?),
            "[explain]" => self.explain = Some(TextValue::from_token(r.next()?)?),
            "[entering title]" => self.entering_title = Some(r.string()?),
            "[cutscene image]" => self.cutscene_image = Some((r.string()?, r.integer()?)),
            "[minimap image]" => self.minimap_image = Some(r.string()?),
            "[worldmap info]" => {
                self.worldmap_info = Some(([r.integers()?, r.integers()?], r.string()?))
            }
            "[minimum required level]" => self.minimum_required_level = Some(r.integer()?),
            "[risk dungeon]" => self.risk_dungeon = Some(r.integer()?),
            "[basis level]" => self.basis_level = Some(r.integer()?),
            "[recommended level]" => self.recommended_level = Some(r.integers()?),
            "[required item]" => self.required_item = Some(r.integers()?),
            "[experience increasing point]" => self.experience_increasing_point = Some(r.float()?),
            "[champion]" => self.champion = Some(r.integers()?),
            "[pathgate object]" => self.pathgate_object = Some(r.integers()?),
            "[item]" => self.items = r.rows("[/item]")?,
            "[maze info]" => self.mazes.push(MazeInfo::default()),
            "[size]"
            | "[greed]"
            | "[start map]"
            | "[boss map]"
            | "[map specification]"
            | "[boss map specification]"
            | "[quest connection]"
            | "[clear condition]"
            | "[escape hell]"
            | "[seal door map index]"
            | "[seal door pos]" => self
                .mazes
                .last_mut()
                .context("missing maze info")?
                .read(tag, r)?,
            "[special passive object item]" => {
                while !r.ended("[/special passive object item]")? {
                    self.special_passive_object_item
                        .push(SpecialPassiveObjectItem {
                            index: r.integer()?,
                            value: r.integer()?,
                            items: r.counted()?,
                        });
                }
            }
            "[hit count]" => {
                // 899580 遇到下一标签返回零，8ACC39 写完该项才检查成功位并退出。
                for value in &mut self.hit_count {
                    if !r.has_field() {
                        *value = 0;
                        break;
                    }
                    *value = r.integer()?;
                }
                self.parameters.push((tag.to_owned(), Parameter::Integers(self.hit_count.into())));
            }
            "[seal door appear rate]" => {
                self.seal_door_appear_rate = if r.has_field() { r.integer()? } else { 0 };
                self.parameters.push((tag.to_owned(), Parameter::Integer(self.seal_door_appear_rate)));
            }
            "[event monster]" => {
                self.event_monster = Some(EventMonster::read(r, "[/event monster]", self.event_monster.take())?)
            }
            "[event monster2]" => {
                self.event_monster2 = Some(EventMonster::read(r, "[/event monster2]", self.event_monster2.take())?)
            }
            "[boss room entrance condition]" => {
                self.boss_room_entrance_condition = Some(match r.string()?.as_str() {
                    "[hunt monster]" => BossRoomEntranceCondition::HuntMonster(r.counted()?),
                    "[seeking]" => BossRoomEntranceCondition::Seeking(r.counted()?),
                    kind => bail!("invalid boss room entrance {kind}"),
                });
            }
            "[death tower map indexes]" => {
                self.tower_maps = r.counted()?;
                ensure!(
                    r.ended("[/death tower map indexes]")?,
                    "tower map count mismatch"
                );
            }
            _ => self
                .parameters
                .push((tag.to_owned(), Parameter::read(tag, r)?)),
        }
        Ok(())
    }
}

impl Parameter {
    /// 8AC2C3 至 8ADAC9 的地狱、竞争、塔和其他特殊地下城参数，区分整数和浮点表。
    fn read(tag: &str, r: &mut Reader) -> Result<Self> {
        Ok(match tag {
            "[coin limit]" | "[character coin limit]" | "[hell coin limit]" => {
                let value = r.integer()?;
                ensure!(value >= -1, "invalid revival limit {value}");
                Self::Integer(value)
            }
            "[hell dungeon]"
            | "[ai character appear rate]"
            | "[warroom map index]"
            | "[monster spawn base interval]"
            | "[monster spawn random interval]"
            | "[fatigue]"
            | "[fatigue result]"
            | "[max monster]"
            | "[player kc]"
            | "[spawn step max]"
            | "[join cost gold]"
            | "[gold drop prob]"
            | "[common monster item drop prob]"
            | "[common champion item drop prob]"
            | "[super champion item drop prob]"
            | "[boss item drop prob]"
            | "[common monster exp const]"
            | "[common champion exp const]"
            | "[super champion exp const]"
            | "[boss exp const]"
            | "[battle spawn time]"
            | "[ancient dungeon]"
            | "[event dungeon]"
            | "[blood dungeon]"
            | "[powerwar dungeon]"
            | "[dummy appear count]"
            | "[tower item drop]"
            | "[tower max clear item num]"
            | "[gold card use]" => Self::Integer(r.integer()?),
            "[kill count const]" | "[tower fp cubepiece]" | "[tower limit of stackable item]" => {
                Self::Float(r.float()?)
            }
            "[dungeon type]" | "[revision table]" => Self::Text(r.string()?),
            // DungeonAdmissionAndMonsters.cs 296、319 以及 GameServices.cs 的三组持久化范围。
            "[necessary party]" => {
                let count = r.integer()?;
                ensure!((0..=4).contains(&count), "invalid party size");
                Self::Integer(count)
            }
            "[dimension dungeon]" => {
                let [group, count] = r.integers::<2>()?;
                ensure!((0..=3).contains(&group) && (i32::from(group != 0)..=127).contains(&count),
                    "invalid dimension entry rule");
                Self::Integers(vec![group, count])
            }
            "[monster type spawn prob]"
            | "[monster type spawn cost]"
            | "[evil]"
            | "[evil rate]" => Self::Integers(r.integers::<4>()?.into()),
            "[monster type spawn interval rate]" => Self::Floats(r.floats::<4>()?.into()),
            // 8AD205、8AD228 先读浮点，C5C294 转整数。紧接的倍率仍是单精度。
            "[tower high skill initial cool time]" => {
                let times = r.floats::<2>()?;
                ensure!(times.iter().all(|&n| (-2147483648.0..2147483648.0).contains(&f64::from(n))),
                    "tower initial cool time outside i32");
                Self::Integers(times.map(|v| v.trunc() as i32).into())
            }
            "[tower high skill initial cool time rate]" => Self::Floats(r.floats::<2>()?.into()),
            "[spawn common monster index]"
            | "[spawn common champion index]"
            | "[spawn super champion index]"
            | "[spawn boss index]"
            | "[spawn step resource pool]"
            | "[common monster item drop list]"
            | "[common champion item drop list]"
            | "[super champion item drop list]"
            | "[boss item drop list]" => Self::Integers(r.list(&format!("[/{}", &tag[1..]))?),
            "[tower recovery]" => {
                let head = (r.integer()?, r.integer()?, r.float()?);
                let mut rows = Vec::new();
                while !r.ended("[/tower recovery]")? {
                    rows.push(r.floats()?);
                }
                Self::Recovery(head, rows)
            }
            "[tower dialog]" => {
                Self::Dialog(r.integer()?, TextValue::from_token(r.next()?)?, r.string()?)
            }
            "[tower equalization]"
            | "[tower apc equalization]"
            | "[tower monster equalization]" => {
                let mut rows = Vec::new();
                let end = format!("[/{}", &tag[1..]);
                while !r.ended(&end)? {
                    rows.push(r.floats()?);
                }
                Self::Equalization(rows)
            }
            "[monster difficulty bonus]" => {
                let mut rows = [[0.; 4]; 13];
                for row in &mut rows {
                    *row = r.floats()?;
                }
                ensure!(
                    r.ended("[/monster difficulty bonus]")?,
                    "difficulty bonus size mismatch"
                );
                Self::DifficultyBonus(rows)
            }
            _ => bail!("unsupported DGN tag {tag}"),
        })
    }
}

#[cfg(test)]
include!("dungeon_test.rs");
