//! equipment.lst 注册表与角色装扮 EQU。部位只取原类型表下标，不按目录或编号推断。
mod upgrade;
pub use upgrade::{AmplifyItem, Upgrade};
mod creature;
mod effects;
mod expert;
pub use expert::*;
mod enchant;
pub use enchant::*;
pub use creature::{CreatureGrowth, CreatureSkillInfo};
pub use effects::*;
mod info;
mod material;
pub use material::MaterialItem;
mod lottery;
pub use lottery::*;
mod booster;
pub use booster::*;
mod consumable;
pub use consumable::*;
mod recovery;
pub use recovery::*;
mod parameters;
mod premium;
pub use premium::*;
mod rules;
mod sets;
mod storage;
mod tables;
use crate::{
    Archive,
    appearance::{EquipmentLayer, LayerDocument, numbered_paths},
    character::TextValue,
    reader::Reader,
    script::TokenKind,
};
use anyhow::{Context, Result, bail, ensure};
pub use info::*;
pub use parameters::*;
pub use rules::*;
use serde::Serialize;
pub use sets::*;
use std::collections::{BTreeMap, BTreeSet};
pub use storage::SortedMap;
pub use tables::*;

// 8DBB00 遍历 FECB70 的 23 个指针，8DBB1C 将命中下标写入 +A4。
pub const TYPES: [&str; 23] = [
    "[hat avatar]",
    "[hair avatar]",
    "[face avatar]",
    "[coat avatar]",
    "[pants avatar]",
    "[shoes avatar]",
    "[breast avatar]",
    "[waist avatar]",
    "[skin avatar]",
    "[weapon]",
    "[title name]",
    "[coat]",
    "[shoulder]",
    "[pants]",
    "[shoes]",
    "[waist]",
    "[amulet]",
    "[wrist]",
    "[ring]",
    "[creature]",
    "[artifact red]",
    "[artifact blue]",
    "[artifact green]",
];
pub const JOBS: [&str; 6] = [
    "[swordman]",
    "[fighter]",
    "[gunner]",
    "[mage]",
    "[priest]",
    "[at gunner]",
];

/// 还原装备类型字符串在当前原生表中的下标。
fn slot(name: &str) -> Result<u8> {
    TYPES
        .iter()
        .position(|s| s.eq_ignore_ascii_case(name))
        .map(|n| n as u8)
        .with_context(|| format!("unknown equipment type {name}"))
}

#[derive(Debug, Serialize)]
pub struct Icon {
    pub path: String,
    pub frame: i32,
}

#[derive(Debug, Serialize)]
pub struct Equipment {
    pub weight: i32,
    pub path: String,
    pub slot: u8,
    pub type_parameter: i32,
    pub name: Option<TextValue>,
    pub icon: Option<Icon>,
    pub jobs: Vec<String>,
    pub minimum_level: Option<u32>,
    /// 8DBE71 写入的最大耐久；无此字段的装扮不会因选择项为零而判为损坏。
    pub max_durability: Option<i32>,
    pub part_set_index: Option<i32>,
    pub avatar: Option<Box<Avatar>>,
    /// 普通装备完整声明及公共直接属性；待实现机制仍保留原参数和作用域。
    pub parameters: Option<Box<EquipmentParameters>>,
}

#[derive(Debug, Default, Serialize)]
pub struct Avatar {
    pub texts: SortedMap<TextValue>,
    pub images: SortedMap<Vec<Icon>>,
    pub strings: SortedMap<String>,
    pub integers: SortedMap<i32>,
    pub ability: Ability,
    pub set_ability: Option<Ability>,
    pub set_items: Vec<u32>,
    pub set_master: Option<i32>,
    pub choices: Vec<AvatarType>,
    pub select_ability: Vec<SelectAbility>,
    pub variation: Option<[u32; 2]>,
    pub layers: Vec<EquipmentLayer>,
    pub inline_layers: Vec<LayerDocument>,
    pub animation_jobs: SortedMap<Vec<EquipmentLayer>>,
    pub spectrum: Option<[i32; 5]>,
    pub layer_variations: Vec<(i32, String)>,
    pub hide_equipment: Vec<u8>,
    pub hide_layer: Vec<i32>,
    pub hide_growtype_avatar: Vec<i32>,
    pub expand_ani: Option<ExpandAnimation>,
    pub int_data: Vec<i32>,
    pub string_data: Vec<String>,
    pub triggers: Vec<Trigger>,
}

#[derive(Debug, Serialize)]
pub struct ExpandAnimation {
    pub parameters: [i32; 4],
    pub variation: [u32; 2],
    pub layers: Vec<EquipmentLayer>,
    pub custom_wav: Vec<String>,
    pub sub_type: Option<i32>,
    pub path: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Ability {
    /// 8D7633、8D7669 为攻击副本的有符号整数增量，不能计入角色面板。
    pub push_aside: i32,
    pub lift_up: i32,
    pub status_controls: Vec<ActiveStatusControl>,
    pub y_move_dash_speed: Option<f32>,
    /// 8D622A 写入 +200；这里只声明元素，实际追加受装备部位和 ATK 武器应用门控制。
    pub elemental_property: Option<i32>,
    pub equipment_physical_attack: Option<[i32; 2]>,
    pub equipment_magical_attack: Option<[i32; 2]>,
    pub equipment_magical_defense: Option<[i32; 2]>,
    pub room_speed: Option<f32>,
    pub fullset_explain: Option<TextValue>,
    pub values: SortedMap<i32>,
    pub floats: SortedMap<f32>,
    pub equipment_physical_defense: Option<[i32; 2]>,
    pub skill_levelup: Vec<(String, i32, i32)>,
    pub item_aura: Option<ItemAura>,
    pub conditions: Vec<EquipmentCondition>,
    pub skill_data_up: Vec<crate::skill::SkillModification>,
}

#[derive(Debug, Serialize)]
pub struct Trigger {
    pub cooltime: i32,
    pub module: String,
    pub condition: String,
    pub argument: i32,
    pub target: String,
    pub passive_objects: Vec<([i32; 6], String)>,
    pub probability: i32,
}

#[derive(Debug, Serialize)]
pub struct AvatarType {
    pub days: i32,
    pub prices: [i32; 3],
    pub sockets: Vec<String>,
}

#[derive(Debug, Serialize)]
pub enum SelectAbility {
    SkillLevel {
        job: String,
        skill: i32,
        level: i32,
    },
    Status {
        attribute: String,
        operator: String,
        value: f32,
    },
}

/// 读取下一个标签前的完整参数列表，不允许空列表或残缺行。
fn list<T>(r: &mut Reader, mut one: impl FnMut(&mut Reader) -> Result<T>) -> Result<Vec<T>> {
    let mut result = Vec::new();
    while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
        result.push(one(r)?);
    }
    ensure!(!result.is_empty(), "empty EQU list");
    Ok(result)
}
/// 校验必需的开闭标签及嵌套次序。
fn expect(r: &mut Reader, expected: &str) -> Result<()> {
    let actual = r.tag()?;
    ensure!(actual == expected, "expected {expected}, got {actual}");
    Ok(())
}
/// 读取不允许负值的编号。
fn number(r: &mut Reader) -> Result<u32> {
    Ok(r.integer()?.try_into()?)
}
/// 读取 variation 的两个来源参数。
fn variation(r: &mut Reader) -> Result<[u32; 2]> {
    Ok([number(r)?, number(r)?])
}

/// 怪物未注册 EQU 的普通装备与装扮都可内嵌多份 LAYER。动作列表和空槽复用装扮读取器。
pub fn monster_layers(raw: &[u8]) -> Result<(u8, Option<[u32; 2]>, Vec<LayerDocument>)> {
    let mut r = Reader::new(raw)?;
    let mut part = None;
    let mut avatar = Avatar::default();
    while r.more() {
        let tag = r.tag()?;
        match tag.as_str() {
            "[name]" => { r.text()?; }
            "[equipment type]" => {
                part = Some(slot(&r.string()?)?);
                r.integer()?;
            }
            "[layer]" | "[variation]" => avatar.field(&mut r, &tag)?,
            _ => bail!("unknown monster equipment tag {tag}"),
        }
    }
    Ok((part.context("missing equipment type")?, avatar.variation, avatar.inline_layers))
}
/// 解析层目录和可选 LAY，皮肤的独立层声明没有 include。
fn layer(r: &mut Reader, a: &mut Avatar) -> Result<()> {
    let priority = r.integer()?;
    let folder = r.string()?;
    ensure!(!folder.is_empty(), "empty layer directory");
    if r.peek().is_some_and(|v| v.kind == TokenKind::Atom) {
        ensure!(
            r.take(TokenKind::Atom)? == "<include>",
            "invalid layer include"
        );
        let include = crate::normalize_path(&r.string()?);
        ensure!(include.ends_with(".lay"), "invalid LAY path");
        a.layers.push(EquipmentLayer {
            priority,
            folder,
            include,
        });
    } else {
        a.layer_variations.push((priority, folder));
    }
    Ok(())
}
/// 字符串职业和编号共用同一张职业表，技能另有 common。
fn job(r: &mut Reader, extra: &str) -> Result<String> {
    let name = r.string()?.to_ascii_lowercase();
    ensure!(
        name == extra || JOBS.contains(&name.as_str()),
        "unknown EQU job {name}"
    );
    Ok(name)
}
/// 分别消费技能等级和数值属性，绝对防御的 3.5 必须保留小数。
fn choice(r: &mut Reader) -> Result<SelectAbility> {
    let attribute = r.string()?;
    if attribute == "[SKILL_LEVEL]" {
        return Ok(SelectAbility::SkillLevel {
            job: job(r, "[common]")?,
            skill: r.integer()?,
            level: r.integer()?,
        });
    }
    ensure!(
        matches!(
            attribute.as_str(),
            "[PHYSICAL_ATTACK]"
                | "[MAGICAL_ATTACK]"
                | "[PHYSICAL_DEFENSE]"
                | "[MAGICAL_DEFENSE]"
                | "[ATTACK_SPEED]"
                | "[MOVE_SPEED]"
                | "[CAST_SPEED]"
                | "[HIT_RECOVERY]"
                | "[JUMP_POWER]"
                | "[HP MAX]"
                | "[MP MAX]"
                | "[HP_REGENRATE]"
                | "[MP_REGENRATE]"
                | "[INVENTORY_MAX_WEIGHT]"
                | "[ACTIVESTATUS_TOLERANCE_ALL]"
                | "[ACTIVESTATUS_TOLERANCE_STUCK]"
                | "[ELEMENT_TOLERANCE_FIRE]"
                | "[ELEMENT_TOLERANCE_LIGHT]"
                | "[ELEMENT_TOLERANCE_WATER]"
                | "[ELEMENT_TOLERANCE_DARK]"
                | "[EQUIPMENT_PHYSICAL_DEFENSE]"
                | "[EQUIPMENT_MAGICAL_DEFENSE]"
                | "[PHYSICAL ABSOLUTE DEFENSE]"
                | "[MAGICAL ABSOLUTE DEFENSE]"
                | "[STUCK ON ATTACK]"
        ),
        "unknown avatar select ability {attribute}"
    );
    let operator = r.string()?;
    ensure!(operator == "+", "unknown avatar operator");
    Ok(SelectAbility::Status {
        attribute,
        operator,
        value: r.float()?,
    })
}
/// 每行的第五个整数决定随后读取的插槽数，不依赖脚本换行。
fn avatar_type(r: &mut Reader) -> Result<AvatarType> {
    let days = r.integer()?;
    let prices = r.integers()?;
    let count = number(r)?;
    let mut sockets = Vec::new();
    for _ in 0..count {
        let socket = r.string()?;
        ensure!(
            matches!(
                socket.as_str(),
                "[A socket]" | "[B socket]" | "[C socket]" | "[D socket]" | "[S socket]"
            ),
            "unknown socket {socket}"
        );
        sockets.push(socket);
    }
    Ok(AvatarType {
        days,
        prices,
        sockets,
    })
}
/// 每对 if 和 then 独立存放，保留被动对象的六个数值和对应路径。
fn trigger(r: &mut Reader) -> Result<Trigger> {
    expect(r, "[cooltime]")?;
    let cooltime = r.integer()?;
    expect(r, "[module]")?;
    let module = r.string()?;
    expect(r, "[/module]")?;
    let condition = r.tag()?;
    ensure!(
        matches!(condition.as_str(), "[attack success]" | "[casting]"),
        "unknown EQU condition {condition}"
    );
    let argument = r.integer()?;
    expect(r, "[/if]")?;
    expect(r, "[then]")?;
    expect(r, "[target]")?;
    let target = r.string()?;
    expect(r, "[passive object]")?;
    let passive_objects = list(r, |r| Ok((r.integers()?, r.string()?)))?;
    expect(r, "[/passive object]")?;
    expect(r, "[probability]")?;
    let probability = r.integer()?;
    expect(r, "[/then]")?;
    Ok(Trigger {
        cooltime,
        module,
        condition,
        argument,
        target,
        passive_objects,
        probability,
    })
}

impl Ability {
    /// 完成解析后只保留实际键值和参数元素，避免每份小表预留整棵 BTree 节点。
    pub(super) fn compact(&mut self) {
        self.values.compact();
        self.floats.compact();
        self.skill_levelup.shrink_to_fit();
        self.skill_data_up.shrink_to_fit();
    }
    /// 单件和套装共用属性读取器，两个作用域分别检查重复。
    fn read(&mut self, r: &mut Reader, t: &str) -> Result<()> {
        match t {
            "[push aside]" => self.push_aside = r.integer()?,
            "[lift up]" => self.lift_up = r.integer()?,
            "[y move dash speed]" => self.y_move_dash_speed = Some(r.float()?),
            "[active status control info]" => self.status_controls.push(ActiveStatusControl::read(r)?),
            "[elemental property]" => {
                self.elemental_property = Some(crate::attack::elemental_property(&r.string()?));
            }
            "[equipment physical attack]" => self.equipment_physical_attack = Some(r.integers()?),
            "[equipment magical attack]" => self.equipment_magical_attack = Some(r.integers()?),
            "[equipment physical defense]" => ensure!(
                self.equipment_physical_defense
                    .replace(r.integers()?)
                    .is_none(),
                "duplicate {t}"
            ),
            "[equipment magical defense]" => self.equipment_magical_defense = Some(r.integers()?),
            "[room list move speed rate]" => self.room_speed = Some(r.float()?),
            "[item aura]" => ensure!(
                self.item_aura.replace(ItemAura::read(r, true)?).is_none(),
                "duplicate {t}"
            ),
            "[skill levelup]" => {
                ensure!(self.skill_levelup.is_empty(), "duplicate {t}");
                self.skill_levelup =
                    list(r, |r| Ok((job(r, "[common]")?, r.integer()?, r.integer()?)))?;
                expect(r, "[/skill levelup]")?;
            }
            "[skill data up]" => {
                let start = self.skill_data_up.len();
                while let Some(token) = r.peek().filter(|value| value.kind != TokenKind::Tag) {
                    let misspelled = token.value == "`[gt unner]`";
                    let mut row = crate::skill::SkillModification::read(r)?;
                    // 同一段内成对声明，男枪后紧跟相同修正的女枪误拼时，限定为女枪。
                    // 其余未知职业以及单独出现的原拼写沿用 89C230 的通配回退。
                    if misspelled && let Some(previous) = self.skill_data_up[start..].last() {
                        let mut paired = row.clone();
                        paired.job = 2; // JOBS[2] = [gunner]
                        if previous == &paired {
                            row.job = 5; // JOBS[5] = [at gunner]
                        }
                    }
                    self.skill_data_up.push(row);
                }
                expect(r, "[/skill data up]")?;
            }
            "[mp max rate]" => {
                ensure!(
                    self.floats.insert(t.into(), r.rounded_float(1)?).is_none(),
                    "duplicate {t}"
                );
            }
            "[stuck]"
            | "[physical critical hit]"
            | "[magical critical hit]"
            | "[mp regen speed rate]" => {
                ensure!(
                    self.floats.insert(t.into(), r.float()?).is_none(),
                    "duplicate {t}"
                );
            }
            _ if Self::integer_tag(t) => {
                ensure!(
                    self.values.insert(t.into(), r.integer()?).is_none(),
                    "duplicate {t}"
                );
            }
            _ => bail!("unknown equipment ability tag {t}"),
        }
        Ok(())
    }
}

impl Avatar {
    /// 装扮长期保存的所有参数保持原值，仅释放各级容器未使用的容量。
    fn compact(&mut self) {
        self.texts.compact();
        self.images.compact();
        self.strings.compact();
        self.integers.compact();
        self.animation_jobs.compact();
        for value in self.images.values_mut() {
            value.shrink_to_fit();
        }
        for value in self.animation_jobs.values_mut() {
            value.shrink_to_fit();
        }
        self.ability.compact();
        if let Some(a) = &mut self.set_ability {
            a.compact();
        }
        for choice in &mut self.choices {
            choice.sockets.shrink_to_fit();
        }
        self.set_items.shrink_to_fit();
        self.choices.shrink_to_fit();
        self.select_ability.shrink_to_fit();
        self.layers.shrink_to_fit();
        self.inline_layers.shrink_to_fit();
        self.layer_variations.shrink_to_fit();
        self.hide_equipment.shrink_to_fit();
        self.hide_layer.shrink_to_fit();
        self.hide_growtype_avatar.shrink_to_fit();
        self.int_data.shrink_to_fit();
        self.string_data.shrink_to_fit();
        self.triggers.shrink_to_fit();
        if let Some(a) = &mut self.expand_ani {
            a.layers.shrink_to_fit();
            a.custom_wav.shrink_to_fit();
        }
    }
    /// 按作用域读取所有装扮专属字段。展开动画不能覆盖常规外观，套装不能覆盖单件属性。
    fn field(&mut self, r: &mut Reader, t: &str) -> Result<()> {
        match t {
            "[name2]" | "[explain]" | "[set name]" => {
                self.texts.insert(t.into(), r.text()?);
            }
            "[extra icon]" | "[field image]" | "[icon mark]" => {
                self.images.get_or_default(t.into()).push(icon(r)?)
            }
            "[move wav]" | "[attach type]" => {
                self.strings.insert(t.into(), r.string()?);
            }
            "[grade]"
            | "[weight]"
            | "[price]"
            | "[rarity]"
            | "[cash]"
            | "[expiration date]"
            | "[usable period]"
            | "[sub type]"
            | "[avatar func filter]"
            | "[chat emoticon index]"
            | "[clear avatar]"
            | "[epic routing]"
            | "[part set index]"
            | "[required full set for chatting emoticon]"
            | "[special ability]" => {
                self.integers.insert(t.into(), r.integer()?);
            }
            "[variation]" => self.variation = Some(variation(r)?),
            "[layer variation]" => layer(r, self)?,
            "[spectrum]" => self.spectrum = Some(r.integers()?),
            "[animation job]" => {
                let job = job(r, "[all]")?;
                let mut group = Self::default();
                while r
                    .peek()
                    .is_some_and(|v| v.value.eq_ignore_ascii_case("[layer variation]"))
                {
                    r.tag()?;
                    layer(r, &mut group)?;
                }
                ensure!(
                    group.layer_variations.is_empty()
                        && !group.layers.is_empty()
                        && self.animation_jobs.insert(job, group.layers).is_none(),
                    "invalid animation job"
                );
            }
            "[layer]" => {
                let start = r.at - 1;
                while let Some(token) = r.peek() {
                    if token.kind == TokenKind::Tag
                        && !token.value.to_ascii_lowercase().ends_with(" motion]")
                        && !token.value.to_ascii_lowercase().contains(" motion ")
                    {
                        break;
                    }
                    r.at += 1;
                }
                self.inline_layers
                    .push(LayerDocument::from_tokens(&r.values[start..r.at], true)?);
            }
            "[set item master]" => self.set_master = Some(r.integer()?),
            "[set item]" => self.set_items = list(r, number)?,
            "[set ability]" => {
                let mut ability = Ability::default();
                loop {
                    let tag = r.tag()?;
                    if tag == "[/set ability]" {
                        break;
                    }
                    if tag == "[fullset explain]" {
                        ensure!(
                            ability.fullset_explain.replace(r.text()?).is_none(),
                            "duplicate fullset explain"
                        );
                    } else {
                        ability.read(r, &tag)?;
                    }
                }
                self.set_ability = Some(ability);
                return Ok(());
            }
            "[avatar select ability]" => self.select_ability = list(r, choice)?,
            "[avatar type select]" => self.choices = list(r, avatar_type)?,
            "[hide equipment]" => {
                self.hide_equipment = list(r, |r| {
                    let s = slot(&r.string()?)?;
                    ensure!(s <= 10, "invalid hide equipment");
                    Ok(s)
                })?
            }
            "[hide layer]" => self.hide_layer = list(r, Reader::integer)?,
            "[hide growtype avatar]" => self.hide_growtype_avatar = list(r, Reader::integer)?,
            "[string data]" => self.string_data = list(r, Reader::string)?,
            "[int data]" => self.int_data = list(r, Reader::integer)?,
            "[if]" => {
                self.triggers.push(trigger(r)?);
                return Ok(());
            }
            "[expand ani]" => {
                let parameters = r.integers()?;
                expect(r, "[variation]")?;
                let variation = variation(r)?;
                let mut nested = Self::default();
                let mut tag = r.tag()?;
                while tag == "[layer variation]" {
                    layer(r, &mut nested)?;
                    tag = r.tag()?;
                }
                ensure!(
                    nested.layer_variations.is_empty() && !nested.layers.is_empty(),
                    "expand ani requires LAY"
                );
                let sub_type = if tag == "[sub type]" {
                    let value = r.integer()?;
                    tag = r.tag()?;
                    Some(value)
                } else {
                    None
                };
                let mut custom_wav = Vec::new();
                if tag == "[custom wav]" {
                    custom_wav = list(r, Reader::string)?;
                    expect(r, "[/custom wav]")?;
                    tag = r.tag()?;
                }
                ensure!(tag == "[expand path]", "missing expand path");
                let path = r.string()?;
                self.expand_ani = Some(ExpandAnimation {
                    parameters,
                    variation,
                    layers: nested.layers,
                    sub_type,
                    custom_wav,
                    path,
                });
            }
            _ => return self.ability.read(r, t),
        }
        if matches!(
            t,
            "[set item]"
                | "[avatar select ability]"
                | "[avatar type select]"
                | "[hide equipment]"
                | "[hide layer]"
                | "[hide growtype avatar]"
                | "[string data]"
                | "[int data]"
                | "[expand ani]"
        ) {
            expect(r, &format!("[/{}", &t[1..]))?;
        }
        Ok(())
    }
}

/// 读取带帧号的图像声明。
fn icon(r: &mut Reader) -> Result<Icon> {
    let path = r.string()?;
    let frame = r.integer()?;
    ensure!(!path.is_empty() && frame >= 0, "invalid EQU icon");
    Ok(Icon { path, frame })
}

impl Equipment {
    /// 4F7A10：最大耐久非零且当前耐久为零才损坏，属性与套装说明共用此判断。
    pub fn usable(&self, durability: u16) -> bool {
        durability != 0 || self.max_durability.unwrap_or_default() == 0
    }

    /// 先定位类型，再严格消费装扮全文。普通装备只消费注册和库存所需字段。
    pub fn parse(path: String, raw: &[u8]) -> Result<Self> {
        Self::read(path, Reader::new(raw)?, true)
    }
    /// 只供未注册的角色、转职效果及怪物脚本审计，不添加可穿戴编号。
    pub fn unregistered_avatar(path: String, raw: &[u8]) -> Result<Option<Self>> {
        let r = Reader::new(raw)?;
        if !r.values.windows(2).any(|w| {
            w[0].kind == TokenKind::Tag
                && w[0].value.eq_ignore_ascii_case("[equipment type]")
                && w[1].value.to_ascii_lowercase().ends_with(" avatar]`")
        }) {
            return Ok(None);
        }
        Self::read(path, r, false).map(Some)
    }
    /// 4F7670 的独立装备资源不需要库存注册号或图标；动画读取仍复用同一份 EQU 类型与词法。
    pub fn unregistered(path:String,raw:&[u8])->Result<Self> {
        Self::read(path,Reader::new(raw)?,false)
    }
    /// 注册装备需要物品工厂字段，未注册内嵌外观可没有图标和职业。
    fn read(path: String, mut r: Reader, registered: bool) -> Result<Self> {
        r.at = r
            .values
            .iter()
            .position(|v| {
                v.kind == TokenKind::Tag && v.value.eq_ignore_ascii_case("[equipment type]")
            })
            .context("missing equipment type")?
            + 1;
        let slot = slot(&r.string()?)?;
        let type_parameter = r.integer()?;
        r.at = 0;
        if slot >= 9 {
            return Self::read_parameters(path, r, registered);
        }
        let mut avatar = (slot < 9).then(Avatar::default);
        let (mut max_durability, mut part_set_index) = (None, None);
        let (mut name, mut image, mut jobs, mut minimum_level) = (None, None, None, None);
        let mut seen = BTreeSet::new();
        while r.more() {
            let line = r.values[r.at].line;
            let t = r.tag()?;
            if avatar.is_some()
                || matches!(
                    t.as_str(),
                    "[name]" | "[icon]" | "[equipment type]" | "[minimum level]" | "[usable job]"
                )
            {
                ensure!(
                    matches!(
                        t.as_str(),
                        "[layer variation]"
                            | "[extra icon]"
                            | "[if]"
                            | "[layer]"
                            | "[animation job]"
                    ) || seen.insert(t.clone()),
                    "line {line}: duplicate {t}"
                );
            }
            match t.as_str() {
                "[name]" => name = Some(r.text()?),
                "[icon]" => image = Some(icon(&mut r)?),
                "[equipment type]" => {
                    r.string()?;
                    r.integer()?;
                }
                "[minimum level]" => minimum_level = Some(number(&mut r)?),
                "[durability]" if avatar.is_none() => max_durability = Some(r.integer()?),
                "[part set index]" if avatar.is_none() => part_set_index = Some(r.integer()?),
                "[usable job]" => {
                    jobs = Some(list(&mut r, |r| job(r, "[all]"))?);
                    expect(&mut r, "[/usable job]")?;
                }
                _ => {
                    if let Some(a) = &mut avatar {
                        a.field(&mut r, &t)
                            .with_context(|| format!("line {line}: {t}"))?;
                    } else {
                        while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
                            r.at += 1;
                        }
                    }
                }
            }
        }
        if registered {
            ensure!(
                name.is_some() && image.is_some() && jobs.is_some(),
                "missing EQU name, icon or usable job"
            );
        }
        if registered && let Some(a) = &avatar {
            ensure!(
                a.strings.contains_key("[move wav]") && a.strings.contains_key("[attach type]"),
                "missing avatar metadata"
            );
            ensure!(
                a.layers.is_empty() || a.variation.is_some(),
                "missing layer variation parameters"
            );
            ensure!(
                a.layer_variations.is_empty() || slot == 8,
                "missing layer include"
            );
            ensure!(slot != 8 || a.variation.is_some(), "skin variation missing");
            ensure!(
                a.hide_equipment.is_empty() == a.hide_layer.is_empty(),
                "unpaired hide declarations"
            );
        }
        Ok(Self {
            path,
            slot,
            type_parameter,
            name,
            icon: image,
            jobs: jobs.unwrap_or_default(),
            minimum_level,
            max_durability,
            weight: avatar.as_ref().and_then(|a| a.integers.get("[weight]").copied()).unwrap_or_default(),
            part_set_index: avatar
                .as_ref()
                .and_then(|a| a.integers.get("[part set index]").copied())
                .or(part_set_index),
            avatar: avatar.map(|mut a| {
                a.compact();
                Box::new(a)
            }),
            parameters: None,
        })
    }
    /// 8DB705 只在参数等于一时写入装备记录 +800。
    pub fn clear_avatar(&self) -> bool {
        self.avatar
            .as_ref()
            .is_some_and(|a| a.integers.get("[clear avatar]") == Some(&1))
    }
    /// 4C74F4 只查职业标志，绘制不满足条件的物品时无需构造错误。
    pub fn allows_job(&self, job: u8) -> bool {
        JOBS.get(job as usize)
            .is_some_and(|name| self.jobs.iter().any(|s| s == "[all]" || s == name))
    }

    /// 按声明职业校验穿戴者，背包持有不要求可穿戴。
    pub fn check_job(&self, job: u8) -> Result<()> {
        let name = JOBS.get(job as usize).context("unknown job")?;
        ensure!(
            self.allows_job(job),
            "{} cannot be equipped by {name}",
            self.path
        );
        Ok(())
    }
}

#[derive(Debug)]
pub struct Catalog(pub BTreeMap<u32, Equipment>, pub AvatarRules);
impl Catalog {
    /// 装备和全部可堆叠物品按注册编号共用图标查询。
    pub fn icon(&self, id: u32) -> Result<&Icon> {
        self.0
            .get(&id)
            .and_then(|e| e.icon.as_ref())
            .or_else(|| self.1.stackables.get(&id).and_then(|s| s.icon.as_ref()))
            .context("missing item icon")
    }
    /// 完整核验编号清单、各条目 CRC、装扮作用域、套装引用和复用的 LAY。
    pub fn load(archive: &Archive) -> Result<Self> {
        Self::load_fields(archive, true)
    }

    /// 客户端仍完整解析并校验每个注册脚本；只长期保留运行参数，说明字段按实际消费者重读。
    pub fn load_runtime(archive: &Archive) -> Result<Self> {
        Self::load_fields(archive, false)
    }

    /// 两种保留策略共用解析和注册检查，不省略标签、校验或关联引用。
    fn load_fields(archive: &Archive, retain_fields: bool) -> Result<Self> {
        let mut entries = BTreeMap::new();
        let mut paths = BTreeSet::new();
        let mut includes = BTreeSet::new();
        for (id, path) in numbered_paths(&archive.read("equipment/equipment.lst")?)? {
            ensure!(
                path.ends_with(".equ")
                    && path.split('/').all(|p| !matches!(p, "" | "." | ".."))
                    && paths.insert(path.clone()),
                "invalid or repeated EQU path {path}"
            );
            let path = format!("equipment/{path}");
            let mut item = Equipment::parse(path.clone(), &archive.read(&path)?)
                .with_context(|| format!("equipment {id}: {path}"))?;
            if !retain_fields && let Some(parameters) = &mut item.parameters {
                // 正文仍留在原 PVF。已经投影的 ability、set 和原作用域的套装字段保持可用。
                parameters.fields = ItemFields::default();
            }
            entries.insert(id, item);
        }
        ensure!(!entries.is_empty(), "empty equipment.lst");
        let rules = AvatarRules::load(archive)?;
        for (id, item) in &entries {
            if let Some(a) = &item.avatar {
                for layer in a
                    .layers
                    .iter()
                    .chain(a.expand_ani.iter().flat_map(|v| &v.layers))
                {
                    if includes.insert(&layer.include) {
                        LayerDocument::parse(&archive.read(&layer.include)?)
                            .with_context(|| layer.include.clone())?;
                    }
                }
                a.socket_plans()?;
                if let Some(index) = a.integers.get("[part set index]") {
                    ensure!(rules.sets.contains_key(index), "unknown part set {index}");
                }
                if let Some(expand) = &a.expand_ani {
                    ensure!(
                        (0..23).contains(&expand.parameters[0]),
                        "invalid expand target"
                    );
                }
                if a.int_data.first() == Some(&654321) {
                    let count = a.int_data.get(1).context("missing particle motion count")?;
                    ensure!(
                        a.int_data.len() == 2 + 4 * (usize::try_from(*count)? + 2)
                            && a.string_data.len() == 1,
                        "invalid particle data"
                    );
                }
                let master = a.set_master.map(u32::try_from).transpose()?;
                if let Some(master) = master {
                    ensure!(
                        entries
                            .get(&master)
                            .and_then(|m| m.avatar.as_ref())
                            .is_some_and(|m| m.set_items.contains(id)),
                        "invalid avatar set master {master}"
                    );
                }
                if a.set_ability.is_some() {
                    ensure!(a.set_items.contains(id), "missing set master {id}");
                }
                for related in a.set_items.iter().chain(&master) {
                    ensure!(
                        entries.get(related).is_some_and(|v| v.avatar.is_some()),
                        "avatar {id}: missing set equipment {related}"
                    );
                }
            }
        }
        let mut catalog = Self(entries, rules);
        catalog.validate_equipment_sets()?;
        // 仅对已核对的 Citris 装备编号表修正引用，原始 EQU 字段和归档保持不变。
        if archive.header.version == 50325
            && archive.find("equipment/equipment.lst")?.crc32 == 2_077_935_065
        {
            catalog.separate_equipment_sets();
        }
        Ok(catalog)
    }
    /// 4B8B0E 先检查透明装扮标志，外观编号只能引用同一部位的装扮。
    pub fn visual(&self, id: u32, look: u32, job: u8) -> Result<&Equipment> {
        let base = self.get(id)?;
        base.check_job(job)?;
        if !base.clear_avatar() || look == 0 {
            return Ok(base);
        }
        let visual = self.get(look)?;
        ensure!(
            base.slot == visual.slot && !visual.clear_avatar(),
            "incompatible avatar look"
        );
        visual.check_job(job)?;
        Ok(visual)
    }
    /// 从该 PVF 的注册表查询，禁止把未知编号当成普通装备。
    pub fn get(&self, id: u32) -> Result<&Equipment> {
        self.0
            .get(&id)
            .with_context(|| format!("unregistered equipment {id}"))
    }
}

/// 单件和套装共用技能资料读取器。仅相邻、同段、六项相同的男女枪误拼配对可以校正。
#[cfg(test)]
#[test]
fn equipment_completion_skill_data_pair() -> Result<()> {
    let mut ability = Ability::default();
    let mut r = Reader::new(br#"
        `[gunner]` 8 `[dungeon]` `[level]` 2 `%` 17
        `[gt unner]` 8 `[dungeon]` `[level]` 2 `%` 17
        `[gunner]` 8 `[dungeon]` `[level]` 2 `%` 17
        `[gt unner]` 8 `[dungeon]` `[level]` 2 `%` 18
        `[gunner]` 8 `[dungeon]` `[level]` 2 `%` 17
        `[common]` 8 `[dungeon]` `[level]` 2 `%` 17
        `[gunner]` 8 `[dungeon]` `[level]` 2 `%` 17
        [/skill data up]
        `[gt unner]` 8 `[dungeon]` `[level]` 2 `%` 17
        [/skill data up]"#)?;
    for _ in 0..2 {
        ability.read(&mut r, "[skill data up]")?;
    }
    assert_eq!(ability.skill_data_up.iter().map(|row| row.job).collect::<Vec<_>>(),
        [2, 5, 2, 6, 2, 6, 2, 6]);
    assert!(!r.more());
    Ok(())
}
