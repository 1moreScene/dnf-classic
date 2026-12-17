//! 8D91BC..8D93C7 读取恢复方式、数值、时间、目标。只对完整支持的物品开放使用。
use super::*;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RecoveryAmount {
    pub percent: bool,
    pub value: i32,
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
        Ok(Self {
            percent: unit == "%",
            value: crate::script::integer_value(amount)?,
            duration_ms: crate::script::integer_value(duration)?,
        })
    }
}

impl RecoveryItem {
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
        !(6500..7000).contains(&id) && self.minimum_level.is_none_or(|v| level >= v)
    }
}
