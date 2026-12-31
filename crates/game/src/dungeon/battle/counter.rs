//! IRDMonster 在通常受击回调前检查反击。开关只由受体实例维护。
use crate::global::attack::GetCurrentAttackeDamageAct;
use super::*;
use dnf_pvf::monster::additional::{Argument, Field};

pub(super) struct Parameters {
    probability: i32,
    slot: usize,
    ranged: Option<bool>,
    need_hp: i32,
}

impl Parameters {
    /// 906049…9061CC 读出概率、原槽和碰撞类型，单行未声明生命门时初值为零。
    pub(super) fn load(mob: &Doc) -> Result<Vec<Self>> {
        let mut result = Vec::new();
        if mob.last("[counter attack]").is_none() {
            return Ok(result);
        }
        for item in mob.additional() {
            let (
                _,
                Field::Special {
                    count: Some(count),
                    fields,
                },
            ) = item?
            else {
                continue;
            };
            if count <= 0 {
                continue;
            }
            let mut p = Self {
                probability: -1,
                slot: usize::MAX,
                ranged: None,
                need_hp: 0,
            };
            for (key, arg) in fields {
                match (key, arg) {
                    ("[probability]", Argument::Value(v)) => p.probability = v,
                    ("[attack index]", Argument::Value(v)) => p.slot = v.try_into()?,
                    ("[damage type]", Argument::Name(v)) => {
                        p.ranged = match v {
                            "[approach attack]" => Some(false),
                            "[range attack]" => Some(true),
                            "[all attack]" => None,
                            _ => anyhow::bail!("invalid damage type {v}"),
                        }
                    }
                    ("[need hp]", Argument::Value(v)) => p.need_hp = v,
                    _ => anyhow::bail!("invalid counter field {key}"),
                }
            }
            // 51371D 本版仅有首行初始 +0D 为 1，实际登记均是单行。
            result.push(p);
        }
        Ok(result)
    }
}

impl Monster {
    /// 50E9B0 按两次有符号整除取阈值，+0C 一旦置位，回血不会关掉同一实例的反击。
    pub(super) fn advance_counter(&mut self) {
        if self.data.counters.is_empty() {
            return;
        }
        let maximum = self.max_hp();
        for (row, enabled) in self.data.counters.iter().zip(&mut self.counter_enabled) {
            let divisor = 100i32.checked_div(row.need_hp).unwrap_or(0);
            *enabled |= row.need_hp <= 0 || divisor > 0 && self.hp < maximum / divisor;
        }
    }
    /// 50A2A6…50A42F 成功后直接提交状态八并结束目标回调，控制者以外不抽取。
    pub(super) fn counter_on_hit(
        &mut self,
        attack: &AttackInfo,
        ranged: bool,
        now: i32,
        mut random: impl FnMut() -> u32,
    ) -> Result<bool> {
        if self.data.counters.is_empty()
            || !self.thief_counter_open()
            || self.hp <= 0
            || self.position()[2] != 0
            // 50A2D1、50A2E5 排除 4 和 9，硬直动作 3 仍然可以反击。
            || matches!(self.state, State::Damage | State::Held | State::Down)
            || self.held.is_some()
            || self.super_armor()
            || self
                .animation
                .current_frame()
                .and_then(|f| f.damage_type)
                .unwrap_or(0)
                != 0
            || GetCurrentAttackeDamageAct(attack) == 0
        {
            return Ok(false);
        }
        for (row, enabled) in self.data.counters.iter().zip(&self.counter_enabled) {
            if !enabled {
                continue;
            }
            if row.ranged.is_some_and(|v| v != ranged) {
                return Ok(false);
            }
            if (random() as i32) % 100 < row.probability
                && let Some(i) = self.data.attack_slot(row.slot)
            {
                self.switch(State::Attack(i), now)?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// 5113EB 初始化 +29BC。50AA07…50AAB0 仅在有归属且 +1C4 为假的来源上查此计时器。
#[derive(Default)]
pub(super) struct ObjectCounter {
    last: i32,
}

impl ObjectCounter {
    /// 外部传入从创建起算的时间。比较为严格大于，未通过时不重新计时。
    pub(super) fn trigger(&mut self, elapsed:i32, chance:u32, cooldown:i32, draw:u32)->bool {
        if draw%100>=chance || elapsed.wrapping_sub(self.last)<=cooldown {return false;}
        self.last=elapsed;
        true
    }
}

