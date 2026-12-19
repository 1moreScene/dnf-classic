//! 8D91BC..8D93C7 读取恢复方式、数值、时间、目标。只对完整支持的物品开放使用。
use super::*;

/// 592C10 直接乘单精度比例，和 47E1A0 的整数百分数乘 0.01 有不同的取整结果。
#[derive(Debug, Clone, Copy, Serialize)]
pub enum RecoveryValue {
    Fixed(i32),
    Percent(i32),
    Ratio(f32),
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RecoveryAmount {
    pub value: RecoveryValue,
    pub duration_ms: i32,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct StatusRecovery {
    /// 8D125E 的 any 和 8D1278 的 all 不能共用同一个含义。
    pub status: Option<usize>,
    pub level: i32,
    pub party: bool,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RecoveryItem {
    pub minimum_level: Option<i32>,
    pub hp: Option<RecoveryAmount>,
    pub mp: Option<RecoveryAmount>,
    pub cure: Option<StatusRecovery>,
}

impl RecoveryAmount {
    /// 注册表中所有 HP、MP 均以自身为目标，其他目标不能静默降为自身。
    pub fn read(values: &[String]) -> Result<Self> {
        let [unit, amount, duration, target] = values else {
            bail!("恢复参数数量错误")
        };
        ensure!(
            target == "myself" && matches!(unit.as_str(), "+" | "%"),
            "未知恢复方式或目标"
        );
        let value = crate::script::integer_value(amount)?;
        Ok(Self {
            value: if unit == "%" {
                RecoveryValue::Percent(value)
            } else {
                RecoveryValue::Fixed(value)
            },
            duration_ms: crate::script::integer_value(duration)?,
        })
    }
}

impl RecoveryItem {
    /// 47F8CE 按 HP、MP 的顺序登记，每个已声明的恢复量只提交一次。
    pub fn amounts(self) -> impl Iterator<Item = (bool, RecoveryAmount)> {
        [(true, self.hp), (false, self.mp)]
            .into_iter()
            .filter_map(|(hp, amount)| Some((hp, amount?)))
    }

    /// 5956A0 按注册编号构造派生类。仍校验 STK，防止遗漏未支持的复合效果。
    pub(super) fn from_factory(id: u32, fields: &ItemFields) -> Result<Option<Self>> {
        let (hp, mp) = match id {
            // 595754 → 592BF0，D366E4+C0 → 592C10，D20138 为单精度 0.3。
            8 => {
                let amount = RecoveryAmount {
                    value: RecoveryValue::Ratio(0.3),
                    duration_ms: 1000,
                };
                (Some(amount), Some(amount))
            }
            // 595A58、595C8F、595CE7 → 592DD0。塔内资格由使用环境单独判断。
            1085 | 6500 | 6501 => {
                let amount = RecoveryAmount {
                    value: RecoveryValue::Percent(if id == 1085 { 30 } else { 50 }),
                    duration_ms: 100,
                };
                (
                    (id == 6500).then_some(amount),
                    (id != 6500).then_some(amount),
                )
            }
            _ => return Ok(None),
        };
        let Some(mut rule) = Self::parse(fields)? else {
            return Ok(None);
        };
        ensure!(
            rule.hp.is_none() && rule.mp.is_none(),
            "重复的派生恢复声明 {id}"
        );
        rule.hp = hp;
        rule.mp = mp;
        Ok(Some(rule))
    }

    /// 只有说明、背包元数据、冷却和已支持的恢复声明可以共存。出现其他效果时整件保留。
    pub(super) fn parse(fields: &ItemFields) -> Result<Option<Self>> {
        if fields.value("[stackable type]") != "[waste]"
            || fields.args("[usable job]") != ["[all]"]
            || fields.0.iter().any(|f| {
                !f.children.0.is_empty()
                    || !matches!(
                        f.tag.as_str(),
                        "[name]"
                            | "[name2]"
                            | "[grade]"
                            | "[rarity]"
                            | "[attach type]"
                            | "[weight]"
                            | "[usable job]"
                            | "[minimum level]"
                            | "[icon]"
                            | "[icon mark]"
                            | "[field image]"
                            | "[stack limit]"
                            | "[stackable type]"
                            | "[price]"
                            | "[value]"
                            | "[medal]"
                            | "[item group name]"
                            | "[flavor text]"
                            | "[explain]"
                            | "[move wav]"
                            | "[npc gift disallowance]"
                            | "[finish point price]"
                            | "[cool time]"
                            | "[cooltime group]"
                            | "[cooltime maintenance]"
                            | "[hp recovery]"
                            | "[mp recovery]"
                            | "[active status recovery]"
                    )
            })
        {
            return Ok(None);
        }
        let amount = |tag| {
            fields
                .field(tag)
                .map(|f| RecoveryAmount::read(&f.values))
                .transpose()
        };
        let cure = if let Some(field) = fields.field("[active status recovery]") {
            let [name, level, target] = field.values.as_slice() else {
                bail!("解除异常参数数量错误")
            };
            let status = if name == "all" {
                None
            } else {
                Some(
                    crate::active_status::NAMES
                        .iter()
                        .position(|n| n.trim_matches(['[', ']']) == name)
                        .context("未知异常名称")?,
                )
            };
            ensure!(
                matches!(target.as_str(), "myself" | "party"),
                "未知解除异常目标"
            );
            Some(StatusRecovery {
                status,
                level: crate::script::integer_value(level)?,
                party: target == "party",
            })
        } else {
            None
        };
        Ok(Some(Self {
            minimum_level: fields
                .field("[minimum level]")
                .map(|f| f.reader().integer())
                .transpose()?,
            hp: amount("[hp recovery]")?,
            mp: amount("[mp recovery]")?,
            cure,
        }))
    }
    /// 483BE0 和 IsTowerTemporaryItem 的塔内物品只保留脚本，普通地下城不能使用。
    pub fn allowed_in_normal_dungeon(self, id: u32, level: i32) -> bool {
        !is_tower_temporary_item(id) && self.minimum_level.is_none_or(|v| level >= v)
    }
}
