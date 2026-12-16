//! 8DC296 → 8D3360 的普通装备声明，复用装扮属性读取并保留尚未执行的作用域。
use super::*;

#[derive(Debug, Serialize)]
pub struct EquipmentParameters {
    /// 8CAC9A / 8DBAAB：-1 和缺省均无技能要求，零仍是技能编号。
    pub required_skill: Option<i32>,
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
                seen.insert(&field.tag) || field.tag == "[skill data up]",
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
            avatar: None,
            parameters: Some(Box::new(EquipmentParameters {
                required_skill,
                ability,
                fields,
                set,
            })),
        })
    }
}
