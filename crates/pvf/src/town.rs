//! 城镇 TWN、地图 MAP 和图块 TIL 的声明；场景路径继续从完整 PVF 读取。
use crate::{
    Archive,
    appearance::tokens,
    script::{Token, TokenKind},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

pub mod dungeon;
pub mod dungeon_map;
pub mod hellparty;
pub mod tutorial;
pub mod minimap;
mod storage;
pub use storage::StorageNpc;
mod worldmap;
pub use worldmap::{Dungeon, WorldMap};

pub(crate) struct Reader {
    values: Vec<Token>,
    at: usize,
}
impl Reader {
    /// 严格解码脚本并保留原标签大小写，词法错误不进入场景消费者。
    pub(crate) fn new(raw: &[u8]) -> Result<Self> {
        Ok(Self {
            values: tokens(raw)?,
            at: 0,
        })
    }
    /// 读取下一个原始词元，截断返回错误。
    fn next(&mut self) -> Result<&Token> {
        let value = self.values.get(self.at).context("truncated world script")?;
        self.at += 1;
        Ok(value)
    }
    /// 读取标签，禁止把带反引号的区域类型误当成段落标签。
    pub(crate) fn tag(&mut self) -> Result<String> {
        let value = self.next()?;
        ensure!(value.kind == TokenKind::Tag, "expected world tag");
        Ok(value.value.clone())
    }
    /// 使用公共脚本整数转换，不接受带反引号的数字。
    pub(crate) fn integer(&mut self) -> Result<i32> {
        let value = self.next()?;
        ensure!(value.kind == TokenKind::Atom, "expected world integer");
        crate::script::integer_value(&value.value)
    }
    /// 读取固定数量整数，避免不完整记录进入运行时。
    pub(crate) fn integers<const N: usize>(&mut self) -> Result<[i32; N]> {
        let mut result = [0; N];
        for item in &mut result {
            *item = self.integer()?;
        }
        Ok(result)
    }
    /// 读取反引号正文，空路径仍保留为空。
    pub(crate) fn string(&mut self) -> Result<String> {
        let value = self.next()?;
        ensure!(value.kind == TokenKind::Quoted, "expected world string");
        Ok(value.value[1..value.value.len() - 1].to_owned())
    }
    /// 读取文本或字符串表引用，保留引用语法供本地化消费者处理。
    fn text(&mut self) -> Result<String> {
        Ok(self.next()?.value.clone())
    }
    /// 检查并消耗严格匹配的闭合标签。
    fn ended(&mut self, closing: &str) -> Result<bool> {
        let value = self
            .values
            .get(self.at)
            .context("world section missing closing tag")?;
        if value.kind != TokenKind::Tag {
            return Ok(false);
        }
        ensure!(
            value.value == closing,
            "unexpected tag {}, expected {closing}",
            value.value
        );
        self.at += 1;
        Ok(true)
    }
    /// 判断脚本是否仍有未读取词元。
    pub(crate) fn more(&self) -> bool {
        self.at < self.values.len()
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Area {
    pub id: u8,
    pub map: String,
    pub minimap_rects: Vec<[i32; 4]>,
    pub kind: String,
    pub parameters: Vec<i32>,
}
impl Area {
    /// 登录房间由 TWN 的 gate 类型指定，普通街道与地下城入口不会按编号误判。
    pub fn is_gate(&self) -> bool {
        self.kind == "[gate]"
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Town {
    pub name: Option<String>,
    pub entering_title: Option<String>,
    pub cutscene_image: Option<(String, i32)>,
    pub dungeon_what_must_be_cleared: Option<i32>,
    pub areas: Vec<Area>,
}
impl Town {
    /// TWN 保留原始引用，显示时经共享文本解析器读取编号与键。
    pub fn localized_name(&self) -> Result<crate::character::TextValue> {
        let values = tokens(self.name.as_ref().context("missing town name")?.as_bytes())?;
        ensure!(values.len() == 1, "invalid town name");
        crate::character::TextValue::from_token(&values[0])
    }
    /// 按 TWN 的实际编号查询，区域编号不等于记录在脚本中的序号。
    pub fn area(&self, id: u8) -> Result<&Area> {
        self.areas
            .iter()
            .find(|a| a.id == id)
            .context("unknown town area")
    }
    /// 解释来源 TWN 的全部标签和区域类型，未知或重复区域明确失败。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut result = Self {
            name: None,
            entering_title: None,
            cutscene_image: None,
            dungeon_what_must_be_cleared: None,
            areas: Vec::new(),
        };
        while r.more() {
            match r.tag()?.as_str() {
                "[name]" => result.name = Some(r.text()?),
                "[entering title]" => result.entering_title = Some(r.string()?),
                "[cutscene image]" => result.cutscene_image = Some((r.string()?, r.integer()?)),
                "[dungeon what must be cleared]" => {
                    result.dungeon_what_must_be_cleared = Some(r.integer()?)
                }
                "[area]" => {
                    let id = r.integer()?.try_into()?;
                    ensure!(
                        !result.areas.iter().any(|a| a.id == id),
                        "duplicate town area"
                    );
                    let map = r.string()?;
                    let mut kind = r.string()?;
                    let mut minimap_rects = Vec::new();
                    if kind == "[minimap rect]" {
                        while r
                            .values
                            .get(r.at)
                            .is_some_and(|t| t.kind == TokenKind::Atom)
                        {
                            minimap_rects.push(r.integers()?);
                        }
                        ensure!(
                            r.string()? == "[/minimap rect]",
                            "missing minimap rect closing string"
                        );
                        kind = r.string()?;
                    }
                    ensure!(
                        [
                            "[normal]",
                            "[gate]",
                            "[fishing place]",
                            "[pub]",
                            "[dungeon gate]",
                            "[safe zone against a]",
                            "[safe zone against b]"
                        ]
                        .contains(&kind.as_str()),
                        "unknown town area kind {kind}"
                    );
                    let mut parameters = Vec::new();
                    while !r.ended("[/area]")? {
                        parameters.push(r.integer()?);
                    }
                    result.areas.push(Area {
                        id,
                        map,
                        minimap_rects,
                        kind,
                        parameters,
                    });
                }
                tag => bail!("unsupported TWN tag {tag}"),
            }
        }
        Ok(result)
    }
    /// 与 411657 的有序区域表一致，选择编号最小的 gate 区域。
    pub fn login_area(&self) -> Result<&Area> {
        self.areas
            .iter()
            .filter(|a| a.is_gate())
            .min_by_key(|a| a.id)
            .context("town has no gate area")
    }
    /// 从 town.lst 按城镇编号读取声明，不把 MAP 路径写死为赛利亚房间。
    pub fn load(archive: &Archive, id: u8) -> Result<Self> {
        Ok(Self::load_with_path(archive, id)?.1)
    }
    /// 保留登记表指定的 TWN 路径，以脚本所在目录解析 entering title。
    pub fn load_with_path(archive: &Archive, id: u8) -> Result<(String, Self)> {
        let paths = crate::appearance::numbered_paths(&archive.read("town/town.lst")?)?;
        let path = format!(
            "town/{}",
            paths.get(&u32::from(id)).context("unknown town id")?
        );
        let town = Self::parse(&archive.read(&path)?)?;
        Ok((path, town))
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub enum Layer {
    Close,
    Normal,
    Bottom,
    Closeback,
    Middleback,
    Distantback,
    Cover,
}
impl Layer {
    /// 按 899760 的公共层类型表解释原始字符串，未知层不当作正常层。
    pub fn parse(value: &str) -> Result<Self> {
        Ok(match value {
            "[close]" => Self::Close,
            "[normal]" => Self::Normal,
            "[bottom]" => Self::Bottom,
            "[closeback]" => Self::Closeback,
            "[middleback]" => Self::Middleback,
            "[distantback]" => Self::Distantback,
            "[cover]" => Self::Cover,
            _ => bail!("unknown map layer {value}"),
        })
    }
    /// 返回 54ECF0 从远到近的绘制顺序，保留同层稳定顺序。
    pub fn draw_order(self) -> u8 {
        match self {
            Self::Distantback => 0,
            Self::Middleback => 1,
            Self::Closeback => 2,
            Self::Bottom => 3,
            Self::Normal => 4,
            Self::Close => 5,
            Self::Cover => 6,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct MapAnimation {
    pub path: String,
    pub layer: Layer,
    pub position: [i32; 3],
}
#[derive(Clone, Debug, Serialize)]
pub struct BackgroundAnimation {
    pub path: String,
    pub layer: Layer,
    pub below: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct Npc {
    pub id: i32,
    pub direction: String,
    pub position: [i32; 3],
}
#[derive(Clone, Debug, Serialize)]
pub struct Map {
    pub dungeon: dungeon_map::DungeonMap,
    pub player_number: Option<[i32; 2]>,
    pub pvp_start_area: Option<[i32; 12]>,
    pub pvp_practice_start_area: Option<[i32; 8]>,
    pub shadow_type: Option<String>,
    pub guild_agit_entrance_info: Vec<[i32; 6]>,
    pub kind: Option<String>,
    pub tiles: Vec<String>,
    pub extended_tiles: Vec<String>,
    pub animations: Vec<MapAnimation>,
    pub background_animations: Vec<BackgroundAnimation>,
    pub town_movable_area: Vec<[i32; 6]>,
    pub virtual_movable_area: Vec<[i32; 4]>,
    pub passive_objects: Vec<[i32; 4]>,
    pub npcs: Vec<Npc>,
    pub sounds: Vec<String>,
    pub name: Option<String>,
    pub scroll: [i32; 3],
}
impl Map {
    /// 8EE368、8EFABD…8EFB1E 只在未声明练习区域时复制普通战的红蓝两组，保留显式零值。
    pub fn practice_areas(&self) -> Option<[i32; 8]> {
        self.pvp_practice_start_area
            .or_else(|| self.pvp_start_area?.last_chunk().copied())
    }

    /// 按城镇清单和 TWN 定位 MAP，切图两端复用相同的编号解析。
    pub fn load(archive: &Archive, area: &Area) -> Result<(String, Self)> {
        let path = resolve("map/town", &area.map)?;
        let map = Self::parse(&archive.read(&path)?).with_context(|| path.clone())?;
        Ok((path, map))
    }
    /// 城镇和地下城共用 MAP 声明，战斗记录按原顺序交给地下城读取器。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        // 8F5600 将远、中、近三种横向滚动比例全部初始化为 100。
        let mut result = Self {
            dungeon: dungeon_map::DungeonMap::default(),
            player_number: None,
            pvp_start_area: None,
            pvp_practice_start_area: None,
            shadow_type: None,
            guild_agit_entrance_info: Vec::new(),
            kind: None,
            tiles: Vec::new(),
            extended_tiles: Vec::new(),
            animations: Vec::new(),
            background_animations: Vec::new(),
            town_movable_area: Vec::new(),
            virtual_movable_area: Vec::new(),
            passive_objects: Vec::new(),
            npcs: Vec::new(),
            sounds: Vec::new(),
            name: None,
            scroll: [100; 3],
        };
        while r.more() {
            match r.tag()?.as_str() {
                "[player number]" => result.player_number = Some(r.integers()?),
                "[pvp start area]" => result.pvp_start_area = Some(r.integers()?),
                "[pvp practice start area]" => result.pvp_practice_start_area = Some(r.integers()?),
                "[shadow type]" => result.shadow_type = Some(r.string()?),
                "[guild agit entrance info]" => {
                    while !r.ended("[/guild agit entrance info]")? {
                        result.guild_agit_entrance_info.push(r.integers()?);
                    }
                }
                "[type]" => result.kind = Some(r.string()?),
                "[map name]" => result.name = Some(r.text()?),
                "[far sight scroll]" => result.scroll[0] = r.integer()?,
                "[middle sight scroll]" => result.scroll[1] = r.integer()?,
                "[near sight scroll]" => result.scroll[2] = r.integer()?,
                "[tile]" => {
                    while !r.ended("[/tile]")? {
                        result.tiles.push(r.string()?);
                    }
                }
                "[extended tile]" => {
                    while !r.ended("[/extended tile]")? {
                        result.extended_tiles.push(r.string()?);
                    }
                }
                "[sound]" => {
                    while !r.ended("[/sound]")? {
                        result.sounds.push(r.string()?);
                    }
                }
                "[town movable area]" => {
                    while !r.ended("[/town movable area]")? {
                        result.town_movable_area.push(r.integers()?);
                    }
                }
                "[virtual movable area]" => {
                    while !r.ended("[/virtual movable area]")? {
                        result.virtual_movable_area.push(r.integers()?);
                    }
                }
                "[passive object]" => {
                    while !r.ended("[/passive object]")? {
                        result.passive_objects.push(r.integers()?);
                    }
                }
                "[NPC]" => {
                    while !r.ended("[/NPC]")? {
                        result.npcs.push(Npc {
                            id: r.integer()?,
                            direction: r.string()?,
                            position: r.integers()?,
                        });
                    }
                }
                "[animation]" => {
                    while !r.ended("[/animation]")? {
                        result.animations.push(MapAnimation {
                            path: r.string()?,
                            layer: Layer::parse(&r.string()?)?,
                            position: r.integers()?,
                        });
                    }
                }
                "[background animation]" => {
                    while !r.ended("[/background animation]")? {
                        let path = r.string()?;
                        let layer = Layer::parse(&r.string()?)?;
                        let placement = r.string()?;
                        // 8EE833 仅比较 [below]，其余为上层；例如 q6220.map 原文为 upper。
                        result.background_animations.push(BackgroundAnimation {
                            path,
                            layer,
                            below: placement == "[below]",
                        });
                    }
                }
                tag => result
                    .dungeon
                    .read(tag, &mut r)
                    .with_context(|| format!("MAP {tag}"))?,
            }
        }
        ensure!(!result.tiles.is_empty(), "MAP has no tiles");
        Ok(result)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Tile {
    pub images: Vec<(String, i32)>,
    pub kind: String,
    pub pass_type: Vec<[i32; 14]>,
}
impl Tile {
    /// 支持 TIL 的全部三个标签，保留重复 IMAGE 与十四列通行记录。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut result = Self {
            images: Vec::new(),
            kind: "[basic]".into(),
            pass_type: Vec::new(),
        };
        while r.more() {
            match r.tag()?.as_str() {
                "[IMAGE]" => result.images.push((r.string()?, r.integer()?)),
                "[tile type]" => {
                    result.kind = r.string()?;
                    ensure!(
                        ["[basic]", "[extended]"].contains(&result.kind.as_str()),
                        "unknown tile type"
                    );
                }
                "[pass type]" => {
                    while r.values.get(r.at).is_some_and(|v| v.kind != TokenKind::Tag) {
                        result.pass_type.push(r.integers()?);
                    }
                }
                tag => bail!("unsupported TIL tag {tag}"),
            }
        }
        ensure!(
            !result.images.is_empty() && !result.pass_type.is_empty(),
            "incomplete TIL"
        );
        Ok(result)
    }
}

/// MAP 动画可指向同级 CommonAnimation 或 PVF 根下的 PassiveObject，禁止逃出归档。
pub fn resolve(owner: &str, relative: &str) -> Result<String> {
    let path = relative.replace('\\', "/").to_ascii_lowercase();
    ensure!(
        !path.is_empty()
            && !path.starts_with('/')
            && !path.contains(':')
            && path.split('/').all(|p| !matches!(p, "." | "")),
        "invalid world resource path"
    );
    if path.split('/').any(|p| p == "..") {
        ensure!(
            owner.ends_with(".map") && path.ends_with(".ani"),
            "invalid world resource path"
        );
    }
    crate::passive_object::relative(owner, &path)
}

#[derive(Clone, Debug, Serialize)]
pub struct ObjectVisuals {
    pub layer: Layer,
    pub basic_motion: Option<String>,
    pub string_data: Vec<String>,
    pub int_data: Vec<i32>,
    pub name: Option<String>,
}
impl ObjectVisuals {
    /// 读取场景被动对象的外观声明；未知 OBJ 标签明确失败，不宣称完整战斗 OBJ 解释器。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut result = Self {
            layer: Layer::Normal,
            basic_motion: None,
            string_data: Vec::new(),
            int_data: Vec::new(),
            name: None,
        };
        while r.more() {
            match r.tag()?.as_str() {
                "[layer]" => result.layer = Layer::parse(&r.string()?)?,
                "[basic motion]" => result.basic_motion = Some(r.string()?),
                "[name]" => result.name = Some(r.text()?),
                "[string data]" => {
                    while !r.ended("[/string data]")? {
                        result.string_data.push(r.string()?);
                    }
                }
                "[int data]" => {
                    while !r.ended("[/int data]")? {
                        result.int_data.push(r.integer()?);
                    }
                }
                tag => bail!("unsupported scene OBJ tag {tag}"),
            }
        }
        Ok(result)
    }
}
