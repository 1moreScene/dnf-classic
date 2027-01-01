//! 8DC296 → 8D3360 的普通装备声明，复用装扮属性读取并保留尚未执行的作用域。
use super::*;

/// 8DE282..8DE359 的每条记录。脚本按两个 (HP 百分比，属性百分比) 端点排列。
#[derive(Clone, Debug, Serialize)]
pub struct HpChange {
    pub attribute: String,
    pub points: [[f32; 2]; 2],
}

/// 8D7E14..8D800D 的三组逐槽整数与五项独立参数修正。专有尾项按原读取宽度消费。
#[derive(Clone, Debug, Serialize)]
pub struct ActiveStatusControl {
    pub status: usize,
    pub probability: i32,
    pub level: i32,
    pub duration: i32,
    pub power: Option<i32>,
}

impl ActiveStatusControl {
    /// 8D1040 的 18、19 分别为 any、all。9 号槽读取三项，仅第一项写入 +564。
    pub(super) fn read(r: &mut Reader) -> Result<Self> {
        let name = r.string()?;
        let status = match name.as_str() {
            "any" => crate::active_status::ANY as usize,
            "all" => crate::active_status::ALL as usize,
            _ => crate::active_status::equipment_index(&name)
                .context("unknown [active status control info] status")?,
        };
        let [probability, level, duration] = r.integers()?;
        let power = match name.as_str() {
            "poison" | "lightning" | "stone" | "bleeding" => Some(r.integer()?),
            "burn" => Some(r.integers::<3>()?[0]),
            "slow" | "blind" => {
                r.integers::<2>()?;
                None
            }
            "curse" | "weapon break" | "armor break" => {
                r.integer()?;
                None
            }
            _ => None,
        };
        Ok(Self {
            status,
            probability,
            level,
            duration,
            power,
        })
    }
}

/// 8DBEB9..8DC106 的宠物装备参数。普通装备也可携带这些字段，不能用装备类型过滤。
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct CreatureEquipment {
    pub minimum_level: i32,
    pub physical_attack: i32,
    pub magical_attack: i32,
    pub skill_consume_mp_rate: f32,
    pub skill_charge_time_rate: f32,
    pub skill_over_charge_time_rate: f32,
    pub experience_amount_rate: f32,
    pub physical_critical_hit: f32,
    pub magical_critical_hit: f32,
    pub stuck: f32,
    pub piercing: i32,
}

impl CreatureEquipment {
    /// 8DBF6B..8DC0B7 分别以精度 2、1 调用 899E60，负数也要先加半再截断。
    fn read(fields: &ItemFields) -> Result<Option<Box<Self>>> {
        let mut result = Self::default();
        for field in &fields.0 {
            if !field.tag.starts_with("[creature ") {
                continue;
            }
            let mut r = field.reader();
            match field.tag.as_str() {
                "[creature minimum level]" => result.minimum_level = r.integer()?,
                "[creature physical attack]" => result.physical_attack = r.integer()?,
                "[creature magical attack]" => result.magical_attack = r.integer()?,
                "[creature skill consume mp rate]" => result.skill_consume_mp_rate = r.rounded_float(2)?,
                "[creature skill charge time rate]" => result.skill_charge_time_rate = r.rounded_float(2)?,
                "[creature skill over charge time rate]" => result.skill_over_charge_time_rate = r.rounded_float(2)?,
                "[creature experience amount rate]" => result.experience_amount_rate = r.rounded_float(2)?,
                "[creature physical critical hit]" => result.physical_critical_hit = r.rounded_float(1)?,
                "[creature magical critical hit]" => result.magical_critical_hit = r.rounded_float(1)?,
                "[creature stuck]" => result.stuck = r.rounded_float(1)?,
                "[creature piercing]" => result.piercing = r.integer()?,
                _ => continue,
            }
            ensure!(!r.more() && field.children.0.is_empty(), "invalid {}", field.tag);
        }
        Ok((result != Self::default()).then(|| Box::new(result)))
    }
}

#[derive(Debug, Serialize)]
pub struct EquipmentParameters {
    /// 保留根作用域的武器或防具子类，运行目录释放正文后仍可与部位、职业一起查询。
    pub sub_type: Option<i32>,
    /// 运行目录释放说明正文前保留修理基价及品级。
    pub repair_price: Option<i32>,
    pub grade: Option<i32>,
    /// 8DDCE7 的专用整数向量。各类装备自行解释布局。
    pub int_data: Vec<i32>,
    /// 8DB8F3 和 8DD9C0 的有序文件名及声音名。
    pub custom_animation: Vec<String>,
    pub custom_wav: Vec<String>,
    /// 8DB6CE 按脚本次序将前四项的低字节写至 +7EC，第五项完整写至 +7F0。
    pub spectrum: Option<([u8; 4], i32)>,
    /// 8DB5A2 只在装备本件保存 ATK 文件名，46A853 用该装备所在目录解析。
    pub attack_info: Option<String>,
    pub hp_changes: Vec<HpChange>,
    /// 8DBAB6 读取穿戴冷却，运行目录释放说明字段后仍需按部位计时。
    pub cool_time: Option<i32>,
    pub hardcoding_cooltime: Option<i32>,
    /// 8CAC9A / 8DBAAB：-1 和缺省均无技能要求，零仍是技能编号。
    pub required_skill: Option<i32>,
    /// 46A896 的非零参数表，运行目录释放正文后仍供宠物读取。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creature: Option<Box<CreatureEquipment>>,
    /// 运行目录会释放 fields。只为实际声明聊天表情的普通装备保留原整数。
    #[serde(skip_serializing_if = "Option::is_none")]
    emoticon: Option<Box<SortedMap<i32>>>,
    pub ability: Ability,
    pub fields: ItemFields,
    pub set: EquipmentSet,
}

impl EquipmentParameters {
    /// 校验已有物品说明消费者的公共元数据；价格、期限与附着类型仍不执行交易或到期流程。
    fn validate_metadata(fields: &ItemFields) -> Result<()> {
        for field in &fields.0 {
            let mut r = field.reader();
            match field.tag.as_str() {
                "[weight]"
                | "[price]"
                | "[value]"
                | "[repair price]"
                | "[finish point price]"
                | "[cool time]"
                | "[creation rate]"
                | "[cash]"
                | "[medal]"
                | "[expiration date]"
                | "[usable period]" => {
                    r.integer()?;
                }
                "[attach type]" | "[move wav]" => {
                    r.string()?;
                }
                "[field image]" | "[icon mark]" | "[extra icon]" => {
                    icon(&mut r)?;
                }
                "[name2]" | "[explain]" | "[basic explain]" | "[detail explain]"
                | "[flavor text]" | "[set name]" => {
                    ensure!(field.text.is_some(), "missing equipment text");
                }
                _ => continue,
            }
            ensure!(
                !r.more() && field.children.0.is_empty(),
                "line {}: excess parameters in {}",
                field.line,
                field.tag
            );
        }
        Ok(())
    }

    /// 已确认的结束段必须闭合，否则条件、套装或技能声明会泄漏到基础作用域。
    fn validate_blocks(fields: &ItemFields) -> Result<()> {
        for field in &fields.0 {
            if matches!(
                field.tag.as_str(),
                "[usable job]"
                    | "[if]"
                    | "[then]"
                    | "[set ability]"
                    | "[piece set ability]"
                    | "[change status on change hp]"
                    | "[int data]"
                    | "[custom animation]"
                    | "[custom wav]"
                    | "[enchant]"
            ) {
                ensure!(
                    field.closed,
                    "line {}: missing closing tag for {}",
                    field.line,
                    field.tag
                );
            }
            Self::validate_blocks(&field.children)?;
        }
        Ok(())
    }
}

impl Ability {
    /// 已有角色属性消费者的整数声明；重量属于物品元数据，不追加为角色体重。
    pub(super) fn integer_tag(tag: &str) -> bool {
        (crate::character::ATTRIBUTE_TAGS.contains(&tag) && tag != "[weight]")
            || matches!(
                tag,
                "[all elemental resistance]"
                    | "[all activestatus resistance]"
                    | "[fire attack]"
                    | "[water attack]"
                    | "[dark attack]"
                    | "[light attack]"
                    | "[anti evil]"
                    | "[rigidity]"
            )
    }

    /// 仅声明本轮已有公共消费者的字段；光环和条件效果不作为常驻直接属性。
    pub fn direct_tag(tag: &str) -> bool {
        Self::integer_tag(tag)
            || matches!(
                tag,
                "[equipment physical attack]"
                    | "[push aside]"
                    | "[lift up]"
                    | "[active status control info]"
                    | "[y move dash speed]"
                    | "[elemental property]"
                    | "[equipment magical attack]"
                    | "[equipment physical defense]"
                    | "[equipment magical defense]"
                    | "[physical critical hit]"
                    | "[magical critical hit]"
                    | "[stuck]"
                    | "[mp max rate]"
                    | "[mp regen speed rate]"
                    | "[skill levelup]"
                    | "[skill data up]"
                    | "[room list move speed rate]"
            )
    }

    /// 普通装备、品质抽取后的实例共用装扮属性读取器，严格限制在调用方传入的作用域。
    pub fn from_fields(fields: &ItemFields) -> Result<Self> {
        let mut result = Self {
            conditions: EquipmentCondition::collect(fields)?,
            ..Self::default()
        };
        let mut seen = BTreeSet::new();
        for field in &fields.0 {
            if !Self::direct_tag(&field.tag) && field.tag != "[item aura]" {
                continue;
            }
            ensure!(
                seen.insert(&field.tag)
                    || matches!(
                        field.tag.as_str(),
                        "[skill data up]" | "[active status control info]"
                    ),
                "line {}: duplicate {}",
                field.line,
                field.tag
            );
            let mut r = field.reader();
            if matches!(field.tag.as_str(), "[skill levelup]" | "[skill data up]") {
                ensure!(
                    field.closed,
                    "line {}: missing closing tag for {}",
                    field.line,
                    field.tag
                );
                r.values.push(crate::script::Token {
                    kind: TokenKind::Tag,
                    line: field.line,
                    utf8_start: 0,
                    utf8_end: 0,
                    value: format!("[/{}", &field.tag[1..]),
                });
            }
            ensure!(
                field.children.0.is_empty(),
                "line {}: unexpected children in {}",
                field.line,
                field.tag
            );
            result
                .read(&mut r, &field.tag)
                .with_context(|| format!("line {}: {}", field.line, field.tag))?;
            ensure!(
                !r.more(),
                "line {}: excess parameters in {}",
                field.line,
                field.tag
            );
        }
        result.compact();
        Ok(result)
    }
}

impl Equipment {
    /// 装扮和普通装备共用 8DE407..8DE488 的三项声明，缺省和显式零分开。
    fn emoticon_integer(&self, tag: &str) -> Option<i32> {
        let integers = match &self.avatar {
            Some(avatar) => &avatar.integers,
            None => self.parameters.as_ref()?.emoticon.as_deref()?,
        };
        integers.get(tag).copied()
    }

    /// 8DE425 写入 +81C 的特殊能力参数。
    pub fn special_ability(&self) -> Option<i32> {
        self.emoticon_integer("[special ability]")
    }

    /// 8DE451 写入 +820 的聊天表情编号，按 EmoticonTypeTags 的原下标查询。
    pub fn chat_emoticon_index(&self) -> Option<i32> {
        self.emoticon_integer("[chat emoticon index]")
    }

    /// 8DE47D 对此整数作非零判断后写入 +824，声明层保留原值。
    pub fn required_full_set_for_chatting_emoticon(&self) -> Option<i32> {
        self.emoticon_integer("[required full set for chatting emoticon]")
    }

    /// 46A21B 复制到实例的技能编号；运行时目录释放说明字段后仍可直接读取。
    pub fn required_skill(&self) -> Option<i32> {
        self.parameters.as_ref()?.required_skill
    }

    /// 普通装备只从根作用域读取工厂字段，嵌套段不能覆盖耐久、职业或直接属性。
    pub(super) fn read_parameters(path: String, r: Reader, registered: bool) -> Result<Self> {
        let fields = ItemFields::read(r)?;
        EquipmentParameters::validate_blocks(&fields)?;
        EquipmentParameters::validate_metadata(&fields)?;
        let (mut name, mut image, mut jobs, mut minimum_level) = (None, None, None, None);
        let mut required_skill = None;
        let mut emoticon: Option<Box<SortedMap<i32>>> = None;
        let mut attack_info = None;
        let mut hp_changes = Vec::new();
        let mut hardcoding_cooltime = None;
        let (mut int_data, mut custom_animation, mut custom_wav) = (vec![], vec![], vec![]);
        let mut spectrum = None;
        let (mut max_durability, mut part_set_index, mut equipment_type) = (None, None, None);
        let mut seen = BTreeSet::new();
        for field in &fields.0 {
            let tag = field.tag.as_str();
            if matches!(
                tag,
                "[name]"
                    | "[icon]"
                    | "[equipment type]"
                    | "[usable job]"
                    | "[minimum level]"
                    | "[required skill]"
                    | "[special ability]"
                    | "[chat emoticon index]"
                    | "[required full set for chatting emoticon]"
                    | "[attack info]"
                    | "[change status on change hp]"
                    | "[hardcoding cooltime]"
                    | "[int data]"
                    | "[custom animation]"
                    | "[custom wav]"
                    | "[spectrum]"
                    | "[durability]"
                    | "[part set index]"
                    | "[grade]"
                    | "[rarity]"
                    | "[sub type]"
            ) {
                ensure!(seen.insert(tag), "line {}: duplicate {tag}", field.line);
            } else {
                continue;
            }
            let mut r = field.reader();
            match tag {
                "[name]" => name = field.text.clone(),
                "[icon]" => image = Some(icon(&mut r)?),
                "[equipment type]" => equipment_type = Some((slot(&r.string()?)?, r.integer()?)),
                "[usable job]" => {
                    ensure!(
                        field.closed && field.children.0.is_empty(),
                        "invalid usable job block"
                    );
                    jobs = Some(list(&mut r, |r| job(r, "[all]"))?);
                }
                "[minimum level]" => minimum_level = Some(number(&mut r)?),
                "[special ability]"
                | "[chat emoticon index]"
                | "[required full set for chatting emoticon]" => {
                    emoticon
                        .get_or_insert_default()
                        .insert(tag.to_owned(), r.integer()?);
                }
                "[attack info]" => {
                    let name = r.string()?;
                    ensure!(!name.is_empty(), "empty [attack info]");
                    attack_info = Some(name);
                }
                "[hardcoding cooltime]" => hardcoding_cooltime = Some(r.integer()?),
                "[int data]" => int_data = list(&mut r, Reader::integer)?,
                "[custom animation]" => custom_animation = list(&mut r, Reader::string)?,
                "[custom wav]" => custom_wav = list(&mut r, Reader::string)?,
                "[spectrum]" => {
                    let bytes = r.integers::<4>()?.map(|value| value as u8);
                    spectrum = Some((bytes, r.integer()?));
                }
                "[change status on change hp]" => {
                    hp_changes = list(&mut r, |r| {
                        let attribute = r.string()?;
                        ensure!(
                            matches!(
                                attribute.as_str(),
                                "[attack speed]" | "[move speed]" | "[cast speed]"
                            ),
                            "unsupported HP change attribute {attribute}"
                        );
                        let [a, b, c, d] = r.integers()?.map(|n| n as f32);
                        Ok(HpChange {
                            attribute,
                            points: [[a, b], [c, d]],
                        })
                    })?;
                }
                "[required skill]" => {
                    let id = r.integer()?;
                    required_skill = (id != -1).then_some(id);
                }
                "[durability]" => max_durability = Some(r.integer()?),
                "[part set index]" => part_set_index = Some(r.integer()?),
                "[grade]" | "[rarity]" | "[sub type]" => {
                    r.integer()?;
                }
                _ => unreachable!(),
            }
            ensure!(
                !r.more() && field.children.0.is_empty(),
                "line {}: excess parameters in {tag}",
                field.line
            );
        }
        if registered {
            ensure!(
                name.is_some() && image.is_some() && jobs.is_some(),
                "missing EQU name, icon or usable job"
            );
        }
        let (slot, type_parameter) =
            equipment_type.context("missing equipment type in root scope")?;
        let ability = Ability::from_fields(&fields)?;
        let set = EquipmentSet::from_fields(&fields)?;
        Ok(Self {
            path,
            slot,
            type_parameter,
            name,
            icon: image,
            jobs: jobs.unwrap_or_default(),
            minimum_level,
            max_durability,
            part_set_index,
            weight: fields.number("[weight]").unwrap_or_default(),
            avatar: None,
            parameters: Some(Box::new(EquipmentParameters {
                sub_type: fields.number("[sub type]"),
                grade: fields.number("[grade]"),
                repair_price: ["[repair price]", "[value]", "[price]"]
                    .into_iter()
                    .filter_map(|tag| fields.number(tag))
                    .find(|&v| v >= 0),
                int_data,
                custom_animation,
                custom_wav,
                spectrum,
                attack_info,
                hp_changes,
                cool_time: fields.number("[cool time]"),
                hardcoding_cooltime,
                required_skill,
                creature: CreatureEquipment::read(&fields)?,
                emoticon,
                ability,
                fields,
                set,
            })),
        })
    }
}
