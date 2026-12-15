//! 8DDAEB..8DDCD2 的成员、主件及档位表；普通装备和 ETC 部位套装共用声明。
use super::*;

#[derive(Debug, Default, Serialize)]
pub struct EquipmentSet {
    pub master: Option<u32>,
    pub members: Vec<u32>,
    /// 原 map 的键零为整套，其余键为计件档位；不提前累计或把主件表复制给成员。
    pub abilities: BTreeMap<usize, SetAbility>,
}

#[derive(Debug, Serialize)]
pub struct SetAbility {
    pub ability: Ability,
    /// 条件、光环、技能资料和对象声明保留原作用域，不能进入常驻属性。
    pub fields: ItemFields,
}

impl EquipmentSet {
    /// 以公共词法器校验成员和档位，说明与运行时引用同一份字段树。
    pub fn from_fields(fields: &ItemFields) -> Result<Self> {
        let mut result = Self::default();
        let mut seen = BTreeSet::new();
        for field in &fields.0 {
            let tag = field.tag.as_str();
            if !matches!(
                tag,
                "[set item master]" | "[set item]" | "[set ability]" | "[piece set ability]"
            ) {
                continue;
            }
            ensure!(
                tag == "[piece set ability]" || seen.insert(tag),
                "line {}: duplicate {tag}",
                field.line
            );
            let mut r = field.reader();
            match tag {
                "[set item master]" => {
                    let id = r.integer()?;
                    result.master = (id != -1).then(|| u32::try_from(id)).transpose()?;
                }
                "[set item]" => {
                    ensure!(field.closed, "line {}: missing [/set item]", field.line);
                    result.members = list(&mut r, number)?;
                    let unique: BTreeSet<_> = result.members.iter().collect();
                    ensure!(unique.len() == result.members.len(), "duplicate set item");
                }
                _ => {
                    ensure!(
                        field.closed,
                        "line {}: missing closing tag for {tag}",
                        field.line
                    );
                    let count = if tag == "[set ability]" {
                        0
                    } else {
                        usize::try_from(r.integer()?)?
                    };
                    ensure!(
                        tag == "[set ability]" || count != 0,
                        "invalid piece set count"
                    );
                    let ability = Ability::from_fields(&field.children)?;
                    ensure!(
                        result
                            .abilities
                            .insert(
                                count,
                                SetAbility {
                                    ability,
                                    fields: field.children.clone()
                                }
                            )
                            .is_none(),
                        "duplicate set ability count {count}"
                    );
                }
            }
            ensure!(!r.more(), "line {}: excess parameters in {tag}", field.line);
            ensure!(
                matches!(tag, "[set ability]" | "[piece set ability]")
                    || field.children.0.is_empty(),
                "unexpected children in {tag}"
            );
        }
        Ok(result)
    }

    /// 466AB7：成员本身具有成员清单或主件引用，才参与普通装备编号匹配。
    pub fn is_member(&self) -> bool {
        !self.members.is_empty() || self.master.is_some()
    }
}

impl Catalog {
    /// 校验普通装备主件和 ETC 引用，原实例数值表仍属于本件，不能沿说明引用重复安装。
    pub(super) fn validate_equipment_sets(&self) -> Result<()> {
        for (&id, equipment) in &self.0 {
            let Some(parameters) = &equipment.parameters else {
                continue;
            };
            if let Some(part) = equipment.part_set_index.filter(|&part| part != -1) {
                ensure!(
                    self.1.part_sets.contains_key(&part),
                    "equipment {id}: unknown part set {part}"
                );
            }
            for &member in &parameters.set.members {
                self.get(member)
                    .with_context(|| format!("equipment {id}: set member {member}"))?;
            }
            if let Some(master) = parameters.set.master {
                self.get(master)
                    .with_context(|| format!("equipment {id}: set master {master}"))?;
            }
        }
        Ok(())
    }
}
