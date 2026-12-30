//! 8D91BC..8D93C7 读取恢复方式、数值、时间、目标。只对完整支持的物品开放使用。
use super::*;

/// 592C10 直接乘单精度比例，和 47E1A0 的整数百分数乘 0.01 有不同的取整结果。
#[derive(Debug, Clone, Copy, Serialize)]
pub enum RecoveryValue {
    Fixed(i32),
    Percent(i32),
    Ratio(f32),
    DoubleRatio(f64),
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

/// 8D946A 读取使用者自身异常。概率以百分数保存，和 ATK 的概率判定分开。
#[derive(Debug, Clone, Copy, Serialize)]
pub struct ItemActiveStatus {
    pub status: usize,
    pub chance: u32,
    pub duration_ms: i32,
    pub level: i32,
    pub parameter: Option<i32>,
}

/// 8D1040 按活动异常名称表查找，STK 使用不带方括号的名称。
fn status_index(name: &str) -> Result<usize> {
    crate::active_status::NAMES
        .iter()
        .position(|n| n.trim_matches(['[', ']']) == name)
        .context("未知异常名称")
}

impl ItemActiveStatus {
    /// 8D94C0..8D9663 按状态读取后续列。仅开放注册恢复品使用的四种状态。
    fn read(values: &[String]) -> Result<Self> {
        let [name, chance, duration, level, rest @ ..] = values else {
            bail!("自身异常参数数量错误")
        };
        let parameter = match (name.as_str(), rest) {
            ("stun" | "sleep", []) => None,
            ("poison" | "confuse", [v]) => Some(crate::script::float_value(v)? as i32),
            // 8D9656 → 899610 遇到非数值时返回单精度零。
            ("confuse", []) => Some(0),
            _ => bail!("未支持的自身异常或参数数量错误：{name}"),
        };
        let chance = crate::script::integer_value(chance)?;
        let duration_ms = crate::script::integer_value(duration)?;
        let level = crate::script::integer_value(level)?;
        ensure!(
            (0..=100).contains(&chance) && duration_ms > 0 && level > 0,
            "自身异常参数越界"
        );
        Ok(Self {
            status: status_index(name)?,
            chance: chance as u32,
            duration_ms,
            level,
            parameter,
        })
    }
}

/// 8D0F80 的特殊解除和 8D1040 的活动异常编号不是同一张表。
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[repr(u8)]
pub enum ExceptStatus {
    Silence = 1,
    MindControl = 2,
    Disease = 3,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RecoveryItem {
    pub minimum_level: Option<i32>,
    pub hp: Option<RecoveryAmount>,
    pub mp: Option<RecoveryAmount>,
    /// 594500、594660 在同一时点另挂一份恢复，不能合并两种持续时间。
    pub additional: Option<(bool, RecoveryAmount)>,
    pub cure: Option<StatusRecovery>,
    pub except: Option<(ExceptStatus, i32)>,
    pub my_status: Option<ItemActiveStatus>,
    /// 5947FF 余数超过此值才选 HP，否则选 MP。未设置时两者独立生效。
    pub hp_above: Option<u32>,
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
    /// 5947ED 在每次成功使用时抽一次，普通双恢复不消耗随机数。
    pub fn select(mut self, random: impl FnOnce() -> u32) -> Self {
        if let Some(limit) = self.hp_above.take() {
            if random() % 100 > limit {
                self.mp = None;
            } else {
                self.hp = None;
            }
        }
        self
    }

    /// 47F8CE 按 HP、MP 的顺序登记，每个已声明的恢复量只提交一次。
    pub fn amounts(self) -> impl Iterator<Item = (bool, RecoveryAmount)> {
        [(true, self.hp), (false, self.mp)]
            .into_iter()
            .filter_map(|(hp, amount)| Some((hp, amount?)))
            .chain(self.additional)
    }

    /// 5956A0 按注册编号构造派生类。仍校验 STK，防止遗漏未支持的复合效果。
    pub(super) fn from_factory(id: u32, fields: &ItemFields) -> Result<Option<Self>> {
        let (hp, mp, hp_above) = match id {
            // 595754 → 592BF0，D366E4+C0 → 592C10，D20138 为单精度 0.3。
            8 => {
                let amount = RecoveryAmount {
                    value: RecoveryValue::Ratio(0.3),
                    duration_ms: 1000,
                };
                (Some(amount), Some(amount), None)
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
                    None,
                )
            }
            // 596643..5966F3 → 592350，按顺序挂接两个定量恢复实例。
            7102 => {
                let fixed = |value| {
                    Some(RecoveryAmount {
                        value: RecoveryValue::Fixed(value),
                        duration_ms: 1000,
                    })
                };
                (fixed(500), fixed(300), None)
            }
            // 5941CB 取 D36ED0 的双精度 0.2；5943B0 取 D2AE78 的单精度 0.15。
            7109 | 7158 | 7159 => (
                Some(RecoveryAmount {
                    value: if id == 7109 {
                        RecoveryValue::DoubleRatio(0.2)
                    } else {
                        RecoveryValue::Ratio(0.15)
                    },
                    duration_ms: if id == 7109 { 100 } else { 1000 },
                }),
                None,
                None,
            ),
            // 59453A、59469A 取 D0A520 的单精度系数，各自读取使用时的上限。
            7175 | 7176 => {
                let amount = RecoveryAmount {
                    value: RecoveryValue::Ratio(0.2),
                    duration_ms: 1000,
                };
                ((id == 7175).then_some(amount), (id == 7176).then_some(amount), None)
            }
            // 59695E → 5947C0，先二选一，再乘 D372E8 的单精度比例。
            7185 => {
                let amount = RecoveryAmount {
                    value: RecoveryValue::Ratio(0.4),
                    duration_ms: 1000,
                };
                (Some(amount), Some(amount), Some(50))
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
        rule.hp_above = hp_above;
        if matches!(id, 7175 | 7176) {
            rule.additional = Some((id == 7175, RecoveryAmount {
                value: RecoveryValue::Fixed(600),
                duration_ms: 300_000,
            }));
        }
        Ok(Some(rule))
    }

    /// 只有说明、背包元数据、冷却和已支持的恢复声明可以共存。出现其他效果时整件保留。
    pub(super) fn parse(fields: &ItemFields) -> Result<Option<Self>> {
        if fields.value("[stackable type]") != "[waste]"
            || fields.args("[usable job]") != ["[all]"]
            || fields.0.iter().any(|f| {
                if fields.field("[stat change]").is_some()
                    && matches!(
                        f.tag.as_str(),
                        "[stat change]"
                            | "[stat change duration]"
                            | "[effect maintenance]"
                            | "[consume item]"
                            | "[expiration date]"
                            | "[buff]"
                    )
                {
                    return false;
                }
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
                            | "[except status recovery]"
                            | "[my status]"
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
        let except = if let Some(field) = fields.field("[except status recovery]") {
            let [kind, level, target] = field.values.as_slice() else {
                bail!("特殊解除参数数量错误")
            };
            ensure!(target == "myself", "未知特殊解除目标");
            let status = match kind.as_str() {
                "silence" => ExceptStatus::Silence,
                "mindcontrol" => ExceptStatus::MindControl,
                "disease" => ExceptStatus::Disease,
                _ => bail!("未知特殊解除类型"),
            };
            Some((status, crate::script::integer_value(level)?))
        } else {
            None
        };
        let cure = if let Some(field) = fields.field("[active status recovery]") {
            let [name, level, target] = field.values.as_slice() else {
                bail!("解除异常参数数量错误")
            };
            let status = if name == "all" {
                None
            } else {
                Some(status_index(name)?)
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
            except,
            my_status: fields
                .field("[my status]")
                .map(|f| ItemActiveStatus::read(&f.values))
                .transpose()?,
            hp_above: None,
            additional: None,
        }))
    }
    /// 483BE0 的临时物品不能在普通地下城使用。
    pub fn allowed_in_normal_dungeon(self, id: u32, level: i32) -> bool {
        !is_tower_temporary_item(id) && self.accepts_recovery(level)
    }
    /// 所在场景和塔内物品资格由调用者验证。
    pub(super) fn accepts_recovery(self,level:i32)->bool {
        // 47F115 的非 2 分支直接结束，不能把 3 号映射成中毒或强删疾病宿主。
        !matches!(self.except, Some((ExceptStatus::Disease, _)))
            && self.minimum_level.is_none_or(|v| level >= v)
    }
}
