//! WDM 及选图消费者读取的 DGN 字段。保留同一地下城对应的多条任务条件。
use super::Reader;
use crate::{Archive, appearance::numbered_paths, character::TextValue, script::TokenKind};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct WorldMap {
    pub name: TextValue,
    pub map_image: (String, i32),
    pub dungeons: Vec<[i32; 2]>,
    pub hell_dungeon: Option<i32>,
    pub hell_quest: Vec<i32>,
    pub item_condition: Vec<[i32; 2]>,
}
impl Reader {
    /// 限定于选图字段投影，跳过当前段内容但保留下一个真实标签。
    fn skip_fields(&mut self) {
        while self.more() && self.values[self.at].kind != TokenKind::Tag {
            self.at += 1;
        }
    }
}
impl WorldMap {
    /// 92179F 起的 WDM 字段，闭合标签按所在段检查，禁止将任务号当作下一个地下城。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(raw)?;
        let (mut name, mut map_image, mut hell_dungeon) = (None, None, None);
        let (mut dungeons, mut hell_quest, mut item_condition) =
            (Vec::new(), Vec::new(), Vec::new());
        while reader.more() {
            match reader.tag()?.as_str() {
                "[name]" => name = Some(TextValue::from_token(reader.next()?)?),
                "[map image]" => map_image = Some((reader.string()?, reader.integer()?)),
                "[dungeon]" => {
                    while !reader.ended("[/dungeon]")? {
                        dungeons.push(reader.integers()?);
                    }
                }
                "[hell dungeon]" => hell_dungeon = Some(reader.integer()?),
                "[hell quest]" => {
                    while !reader.ended("[/hell quest]")? {
                        hell_quest.push(reader.integer()?);
                    }
                }
                "[item condition]" => {
                    while !reader.ended("[/item condition]")? {
                        item_condition.push(reader.integers()?);
                    }
                }
                tag => bail!("unsupported WDM tag {tag}"),
            }
        }
        ensure!(!dungeons.is_empty(), "empty WDM dungeon list");
        Ok(Self {
            name: name.context("missing WDM name")?,
            map_image: map_image.context("missing WDM map image")?,
            dungeons,
            hell_dungeon,
            hell_quest,
            item_condition,
        })
    }
    /// TWN 的 dungeon gate 参数直接索引 worldmap.lst。
    pub fn load(archive: &Archive, id: i32) -> Result<Self> {
        let paths = numbered_paths(&archive.read("worldmap/worldmap.lst")?)?;
        let path = paths.get(&u32::try_from(id)?).context("unknown worldmap")?;
        Self::parse(&archive.read(&format!("worldmap/{path}"))?).with_context(|| path.clone())
    }
    /// 保留脚本顺序；多条任务条件中的任意一条满足时只显示一次。
    pub fn visible_dungeons(
        &self,
        archive: &Archive,
        mut quest: impl FnMut(i32) -> bool,
    ) -> Result<Vec<Dungeon>> {
        let paths = numbered_paths(&archive.read("dungeon/dungeon.lst")?)?;
        let mut result = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for &[id, condition] in &self.dungeons {
            if (condition == -1 || quest(condition)) && seen.insert(id) {
                let path = paths.get(&u32::try_from(id)?).context("unknown dungeon")?;
                result.push(
                    Dungeon::parse(id, &archive.read(&format!("dungeon/{path}"))?)
                        .with_context(|| path.clone())?,
                );
            }
        }
        Ok(result)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Dungeon {
    pub id: i32,
    pub name: TextValue,
    pub worldmap_info: [[i32; 2]; 2],
    pub image: String,
    pub minimum_required_level: i32,
    pub basis_level: i32,
    pub explain: TextValue,
    pub required_item: Option<[i32; 3]>,
    pub recommended_level: Option<[i32; 2]>,
    pub tower_maps: Vec<[i32; 2]>,
}
impl Dungeon {
    /// 9F5E90 从基础等级计算范围，死亡之塔的楼层表及显式推荐等级依次覆盖。
    pub fn recommended(&self) -> [i32; 2] {
        if let Some([low, high]) = self.recommended_level
            && low > 0
        {
            return [low, high];
        }
        if !self.tower_maps.is_empty() {
            return [1, 60];
        }
        let level = self.basis_level;
        [
            match level {
                ..=2 => level,
                3..=4 => level - 1,
                _ => level - 2,
            },
            level.saturating_add(1),
        ]
    }
    /// 当前选图所用的入场材料通过原 stackable.lst 读取名称，不构造物品或扣减数量。
    pub fn entry_item_name(archive: &Archive, id: i32) -> Result<TextValue> {
        let paths = numbered_paths(&archive.read("stackable/stackable.lst")?)?;
        let path = paths
            .get(&u32::try_from(id)?)
            .context("missing stackable item")?;
        let mut r = Reader::new(&archive.read(&format!("stackable/{path}"))?)?;
        while r.more() {
            if r.tag()? == "[name]" {
                return TextValue::from_token(r.next()?);
            }
            r.skip_fields();
        }
        bail!("missing stackable name")
    }
    /// 8AB7B2 连续两次读取坐标对和图集；副本内部布局不参与选图。
    pub fn parse(id: i32, raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let (mut explain, mut required_item, mut recommended_level) = (None, None, None);
        let mut tower_maps = Vec::new();
        let (mut name, mut info, mut minimum, mut basis) = (None, None, None, None);
        while r.more() {
            match r.tag()?.as_str() {
                "[explain]" => explain = Some(TextValue::from_token(r.next()?)?),
                "[required item]" => required_item = Some(r.integers()?),
                "[recommended level]" => recommended_level = Some(r.integers()?),
                "[death tower map indexes]" => {
                    let count = usize::try_from(r.integer()?)?;
                    for _ in 0..count {
                        tower_maps.push(r.integers()?);
                    }
                }
                "[worldmap info]" => info = Some(([r.integers()?, r.integers()?], r.string()?)),
                "[minimum required level]" => minimum = Some(r.integer()?),
                "[basis level]" => basis = Some(r.integer()?),
                "[name]" => name = Some(TextValue::from_token(r.next()?)?),
                _ => r.skip_fields(),
            }
        }
        let (worldmap_info, image) = info.context("missing DGN worldmap info")?;
        Ok(Self {
            id,
            name: name.context("missing DGN name")?,
            explain: explain.context("missing DGN explain")?,
            required_item,
            recommended_level,
            tower_maps,
            worldmap_info,
            image,
            minimum_required_level: minimum.context("missing minimum required level")?,
            basis_level: basis.context("missing basis level")?,
        })
    }
}
