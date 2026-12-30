//! MAP 的地下城记录，与城镇共享地图、动画、TIL、NPC、被动对象和声音读取。
use super::Reader;
use anyhow::{Result, bail, ensure};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct MonsterType {
    pub kind: String,
    pub properties: Vec<String>,
}

impl MonsterType {
    /// 8EF532、8EF9A7 的精英类型带额外计数及属性，不能把计数当作下一条怪物编号。
    fn read(r: &mut Reader) -> Result<Self> {
        let kind = r.string()?;
        let properties = match kind.as_str() {
            "[normal]" | "[boss]" => Vec::new(),
            "[champion]" | "[super champion]" => {
                (0..r.count()?).map(|_| r.string()).collect::<Result<_>>()?
            }
            _ => bail!("unknown monster type {kind}"),
        };
        Ok(Self { kind, properties })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Monster {
    pub index: i32,
    pub auto_level: i32,
    pub level: i32,
    pub position: [i32; 3],
    pub random_item_drop: i32,
    pub specified_item_drop: i32,
    pub copy_type: String,
    pub monster_type: MonsterType,
}

impl Monster {
    /// 8EF853 的普通怪物与条件怪物共用相同的记录布局。
    fn read(r: &mut Reader) -> Result<Self> {
        let [index, auto_level, level] = r.integers()?;
        let position = r.integers()?;
        let [random_item_drop, specified_item_drop] = r.integers()?;
        let copy_type = r.string()?;
        ensure!(
            matches!(copy_type.as_str(), "[fixed]" | "[half]" | "[ratio]"),
            "invalid copy type"
        );
        Ok(Self {
            index,
            auto_level,
            level,
            position,
            random_item_drop,
            specified_item_drop,
            copy_type,
            monster_type: MonsterType::read(r)?,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct AiCharacter {
    pub index: i32,
    pub position: [i32; 3],
    pub team: String,
    pub monster_type: MonsterType,
    pub parameters: [i32; 2],
}

#[derive(Clone, Debug, Serialize)]
pub struct SpecialPassiveObject {
    pub index: i32,
    pub position: [i32; 3],
    pub contents: Vec<SpecialObjectContent>,
}

#[derive(Clone, Debug, Serialize)]
pub enum SpecialObjectContent {
    Entry { kind: String, parameters: [i32; 5] },
    HellParty(Vec<[i32; 3]>),
}

impl SpecialPassiveObject {
    /// 8EEEAD 起按对象编号、三轴位置和生成条数读取。地狱派对以带引号的标记结束。
    fn read(r: &mut Reader) -> Result<Self> {
        let index = r.integer()?;
        let position = r.integers()?;
        let mut contents = Vec::new();
        for _ in 0..r.count()? {
            let kind = r.string()?;
            contents.push(match kind.as_str() {
                "[monster]" | "[item]" | "[trap]" | "[quest]" => SpecialObjectContent::Entry {
                    kind,
                    parameters: r.integers()?,
                },
                "[hellparty]" => {
                    let mut rows = Vec::new();
                    while r.has_field() && r.values[r.at].kind == crate::script::TokenKind::Atom {
                        rows.push(r.integers()?);
                    }
                    ensure!(r.string()? == "[/hellparty]", "missing hellparty end");
                    SpecialObjectContent::HellParty(rows)
                }
                _ => bail!("unsupported special object content {kind}"),
            });
        }
        Ok(Self {
            index,
            position,
            contents,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ChaosZone {
    pub values: [i32; 4],
    pub team: String,
    pub first: Vec<[i32; 5]>,
    pub second: Vec<[i32; 5]>,
    pub value: i32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DungeonMap {
    pub dungeons: Vec<i32>,
    pub greed: Vec<[u8; 2]>,
    pub elemental_property: Option<String>,
    pub pathgate_pos: Option<[[i32; 2]; 4]>,
    pub dungeon_start_area: Option<[i32; 4]>,
    pub monsters: Vec<Monster>,
    pub monster_condition: Vec<Monster>,
    pub monster_team: Vec<i32>,
    pub monster_specific_ai: Vec<(String, Vec<[i32; 2]>)>,
    pub champion: Option<i32>,
    pub special_passive_objects: Vec<SpecialPassiveObject>,
    pub event_monster_position: Vec<[i32; 3]>,
    pub monster_spawn_pos: Vec<[i32; 3]>,
    pub ai_characters: Vec<AiCharacter>,
    pub apc_random_point: Option<i32>,
    pub map_loading_image_path: Option<String>,
    pub chaos_zones: Vec<ChaosZone>,
    pub chaos_parameters: Vec<(String, i32)>,
}

impl DungeonMap {
    /// 495190 处理点数表在固定 APC 之后追加的敌人。
    pub fn random_apc(&self, index: u8) -> bool {
        (64..128).contains(&index) && self.apc_random_point.is_some_and(|v| v > 0)
    }

    /// 通知 29 中同一个行号在 APC 和 MOB 表中可以同时存在。
    pub fn hostile_row(&self,index:u8,apc:bool)->bool{
        if apc {self.random_apc(index) || self.ai_characters.get(usize::from(index)).is_some_and(|r|r.team=="[monster]")}
        else {self.hostile(index)}
    }

    /// DungeonLoader 分别从两张表读取随机与指定掉落次数。
    pub fn drop_counts(&self,index:u8,apc:bool)->Option<[i32;2]> {
        if apc && self.random_apc(index) { return Some([0, 0]); }
        if apc {return Some(self.ai_characters.get(usize::from(index))?.parameters)}
        let m=self.placement(index)?;
        Some([m.random_item_drop,m.specified_item_drop])
    }

    /// DungeonAndTowerPackets 只把敌方阵营纳入房间和领主存活表。
    pub fn hostile(&self, index: u8) -> bool {
        self.monster_team
            .get(usize::from(index))
            .is_none_or(|&team| team == 100)
    }
    /// 当前普通候选在常规行后声明条件行。通知 29 的序号包含未被本次抽中的条件行。
    pub fn placement(&self, index: u8) -> Option<&Monster> {
        self.monsters
            .iter()
            .chain(&self.monster_condition)
            .nth(usize::from(index))
    }
    /// 8EE3D9 起读取房间归属、出入口、生成记录和特殊模式参数。
    pub(super) fn read(&mut self, tag: &str, r: &mut Reader) -> Result<()> {
        match tag {
            // 未登记的 floatingcastle/sample.map 只有空 [item]，本版 MAP 读取器没有非空分支。
            "[item]" => ensure!(r.ended("[/item]")?, "unsupported nonempty MAP item"),
            "[dungeon]" => self.dungeons = r.list("[/dungeon]")?,
            "[greed]" => {
                let codes = r.greed()?;
                let (pairs, tail) = codes.as_chunks::<2>();
                ensure!(tail.is_empty(), "incomplete map grid pair");
                self.greed = pairs.to_vec();
            }
            "[elemental property]" => self.elemental_property = Some(r.string()?),
            "[pathgate pos]" => {
                self.pathgate_pos =
                    Some([r.integers()?, r.integers()?, r.integers()?, r.integers()?])
            }
            "[dungeon start area]" => self.dungeon_start_area = Some(r.integers()?),
            "[monster]" | "[monster condition]" => {
                let rows = if tag == "[monster]" {
                    &mut self.monsters
                } else {
                    &mut self.monster_condition
                };
                let end = format!("[/{}", &tag[1..]);
                while !r.ended(&end)? {
                    rows.push(Monster::read(r)?);
                }
            }
            "[monster team]" => self.monster_team = r.list("[/monster team]")?,
            "[monster specific AI]" => {
                while !r.ended("[/monster specific AI]")? {
                    let kind = r.string()?;
                    let positions = match kind.as_str() {
                        "[normal]" => vec![],
                        "[zone defence]" => vec![r.integers()?],
                        "[roaming]" => r.counted()?,
                        _ => bail!("unknown monster AI {kind}"),
                    };
                    self.monster_specific_ai.push((kind, positions));
                }
            }
            "[champion]" => self.champion = Some(r.integer()?),
            "[special passive object]" => {
                while !r.ended("[/special passive object]")? {
                    self.special_passive_objects
                        .push(SpecialPassiveObject::read(r)?);
                }
            }
            "[event monster position]" => {
                self.event_monster_position = r.rows("[/event monster position]")?
            }
            "[monster spawn pos]" => self.monster_spawn_pos = r.counted()?,
            "[ai character]" => {
                while !r.ended("[/ai character]")? {
                    self.ai_characters.push(AiCharacter {
                        index: r.integer()?,
                        position: r.integers()?,
                        team: r.string()?,
                        monster_type: MonsterType::read(r)?,
                        parameters: r.integers()?,
                    });
                }
            }
            "[apc random point]" => self.apc_random_point = Some(r.integer()?),
            "[map loading image path]" => self.map_loading_image_path = Some(r.string()?),
            "[chaos zone]" => {
                while r.has_field() {
                    self.chaos_zones.push(ChaosZone {
                        values: r.integers()?,
                        team: r.string()?,
                        first: r.counted()?,
                        second: r.counted()?,
                        value: r.integer()?,
                    });
                }
            }
            "[chaos phase time]"
            | "[chaos phase max]"
            | "[chaos phase fp]"
            | "[chaos gate bonus fp]"
            | "[auto revive interval]"
            | "[chaos gate index]"
            | "[chaos final gate index]" => {
                self.chaos_parameters.push((tag.to_string(), r.integer()?))
            }
            _ => bail!("unsupported MAP tag {tag}"),
        }
        Ok(())
    }
}
