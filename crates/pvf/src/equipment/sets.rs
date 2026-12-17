//! 8DDAEB..8DDCD2 的成员、主件及档位表；普通装备和 ETC 部位套装共用声明。
use super::*;

#[derive(Debug, Default, Serialize)]
pub struct EquipmentSet {
    pub master: Option<u32>,
    /// 新旧两套共用同一件装备时，说明可跟随实际穿戴的新主件。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_master: Option<u32>,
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
    /// 配对同目录的完整两套 EQU。必须同时满足原清单、主件引用、部位和图标，
    /// 不允许用同部位的其他物品补缺。此为项目数据修正，不是原 EXE 计件规则。
    fn paired_members(
        &self,
        paths: &BTreeMap<&str, u32>,
        master: u32,
        members: &[u32],
    ) -> Option<Vec<u32>> {
        let (&old_master, _) = members.split_first()?;
        let original = &self.0.get(&old_master)?.parameters.as_ref()?.set;
        if original.members != members || !original.abilities.contains_key(&0) {
            return None;
        }
        let mut paired = Vec::with_capacity(members.len());
        for &id in members {
            let old = self.0.get(&id)?;
            let (dir, name) = old.path.rsplit_once('/')?;
            let Some(name) = name.strip_prefix("n_") else {
                // 两份古拉德清单只有一个称号，保留原编号和原说明入口。
                if old.slot != 10 || old.parameters.as_ref()?.set.master != Some(old_master) {
                    return None;
                }
                paired.push(id);
                continue;
            };
            let &other = paths.get(format!("{dir}/{name}").as_str())?;
            let new = self.0.get(&other)?;
            let (a, b) = (old.icon.as_ref()?, new.icon.as_ref()?);
            if old.slot != new.slot
                || old.type_parameter != new.type_parameter
                || a.path != b.path
                || a.frame != b.frame
            {
                return None;
            }
            if id == old_master {
                if other != master {
                    return None;
                }
            } else if old.parameters.as_ref()?.set.master != Some(old_master)
                || new.parameters.as_ref()?.set.master != Some(old_master)
            {
                return None;
            }
            paired.push(other);
        }
        Some(paired)
    }

    /// 先在未经修正的注册表上核对整组，再一次性改写运行时的双向引用。
    pub(super) fn separate_equipment_sets(&mut self) {
        let paths = self
            .0
            .iter()
            .filter_map(|(&id, e)| {
                e.parameters
                    .as_ref()?
                    .set
                    .is_member()
                    .then_some((e.path.as_str(), id))
            })
            .collect::<BTreeMap<_, _>>();
        let pairs = self
            .0
            .iter()
            .filter_map(|(&id, e)| {
                let set = &e.parameters.as_ref()?.set;
                if !set.abilities.contains_key(&0) || set.members.contains(&id) {
                    return None;
                }
                Some((id, self.paired_members(&paths, id, &set.members)?))
            })
            .collect::<Vec<_>>();
        for (master, members) in pairs {
            let set = &mut self
                .0
                .get_mut(&master)
                .unwrap()
                .parameters
                .as_mut()
                .unwrap()
                .set;
            let old = std::mem::replace(&mut set.members, members.clone());
            for (before, id) in old.into_iter().zip(members).skip(1) {
                let member = &mut self
                    .0
                    .get_mut(&id)
                    .unwrap()
                    .parameters
                    .as_mut()
                    .unwrap()
                    .set;
                if before == id {
                    member.shared_master = Some(master);
                } else {
                    member.master = Some(master);
                }
            }
        }
    }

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
