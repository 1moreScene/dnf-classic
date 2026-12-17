//! 464914 的防御专用分派与 46EADB 的攻击修正只写本次 9373F0 输入。
use super::*;
use crate::combat::damage::DamageCalculationInput;

#[derive(Default, Debug, Clone)]
pub(crate) struct HitConditions {
    pub(crate) skill_damage: Option<(i32, f32)>,
    job: u8,
    check_critical: bool,
    check_hp: bool,
    outgoing: Vec<EquipmentCondition>,
    incoming: Vec<EquipmentCondition>,
}

impl crate::character::runtime::CharacterRuntime {
    /// 58E5A7、5A9817 读取当前攻击的技能通知，直接覆盖本击 ATK +1BC，随后进入普通条件分派。
    pub(crate) fn apply_equipment_hit(&self, input: &mut DamageCalculationInput, to: [i32; 3]) {
        let conditions = &self.resources.equipment_damage;
        if let Some((id, rate)) = conditions.skill_damage
            && self.action.current_attack_skill == id
        {
            input.attack.damage_rate_percent = rate;
        }
        conditions.attack(input, self.position(), to);
    }
}

impl HitConditions {
    /// 穿脱时筛出只修改本击的声明。概率、冷却、扣料等一般效果仍由事件控制端执行一次。
    pub(crate) fn collect(sources: &[EffectSource], job: u8) -> Self {
        let mut result = Self {
            job,
            ..Default::default()
        };
        for c in sources.iter().flat_map(|s| &s.conditions) {
            if !c.effects.iter().all(|e| {
                matches!(
                    e,
                    Effect::Target(..)
                        | Effect::IncreaseDamage(..)
                        | Effect::IncreaseCriticalDamage(..)
                        | Effect::AddAbsoluteDefense(..)
                )
            }) || c.tests.iter().any(|t| matches!(t, Test::Cooltime(_)))
            {
                continue;
            }
            if matches_event(c, 4)
                && c.effects.iter().any(|e| {
                    matches!(
                        e,
                        Effect::IncreaseDamage(..) | Effect::IncreaseCriticalDamage(..)
                    )
                })
            {
                result.outgoing.push(c.clone());
            }
            if matches_event(c, 1)
                && c.effects
                    .iter()
                    .any(|e| matches!(e, Effect::AddAbsoluteDefense(..)))
            {
                // 仅在穿戴声明实际查询时，才预读同一击的暴击或生命上限。
                result.check_critical |= c
                    .tests
                    .iter()
                    .any(|t| matches!(t, Test::AttackCondition(s) if s == "critical"));
                result.check_hp |= c
                    .tests
                    .iter()
                    .any(|t| matches!(t, Test::StatChange(s, ..) if s == "hp"));
                result.incoming.push(c.clone());
            }
        }
        result
    }
    /// 46EB2C、46EB3D、46EBAE 写入拥有者，多个来源按穿戴顺序覆盖同一字段。
    pub(crate) fn attack(&self, input: &mut DamageCalculationInput, from: [i32; 3], to: [i32; 3]) {
        if self.outgoing.is_empty() {
            return;
        }
        let ctx = EventContext {
            counter: input.event.counter_attack,
            back_attack: input.event.back_attack,
            attacker: Some(("character", i32::from(self.job))),
            distance: Some(object_distance(from, to)),
            ..EventContext::from_attack(&input.attack)
        };
        for c in &self.outgoing {
            if !c
                .tests
                .iter()
                .all(|t| ctx.matches(t, EquipmentEvent::EventAttackSuccess))
            {
                continue;
            }
            for e in &c.effects {
                match e {
                    Effect::IncreaseDamage(unit, n) if unit == "%" => {
                        input.attacker.final_damage_bonus_percent = *n as f32
                    }
                    Effect::IncreaseDamage(unit, n) if unit == "+" => {
                        input.attacker.final_damage_addition = *n as f32
                    }
                    Effect::IncreaseCriticalDamage(unit, n) if unit == "%" => {
                        input.attacker.critical_damage_multiplier =
                            (1. + f64::from(*n) * f64::from(0.01_f32)) as f32
                    }
                    _ => {}
                }
            }
        }
    }
    /// 46C58D 只接受编号 9。46F2F0 逐件相加，物理与魔法各自使用固定值和百分比。
    pub(crate) fn defend(
        &self,
        input: &mut DamageCalculationInput,
        hp: i32,
        maximum: impl FnOnce() -> Result<i32>,
    ) -> Result<()> {
        if self.incoming.is_empty() {
            return Ok(());
        }
        let ctx = EventContext {
            counter: input.event.counter_attack,
            back_attack: input.event.back_attack,
            critical: self.check_critical && input.critical_for_equipment(),
            hp_mp: [(hp, if self.check_hp { maximum()? } else { 0 }), (0, 0)],
            ..EventContext::from_attack(&input.attack)
        };
        for c in &self.incoming {
            if !c.tests.iter().all(|t| ctx.matches(t, EquipmentEvent::Hit)) {
                continue;
            }
            for e in &c.effects {
                if let Effect::AddAbsoluteDefense(kind, unit, n) = e {
                    for (i, name) in ["physical", "magical"].into_iter().enumerate() {
                        if kind != "all" && kind != name {
                            continue;
                        }
                        if unit == "%" {
                            input.defender.flat_reduction[i] += *n as f32;
                        } else if unit == "+" {
                            input.defender.armor_ignore_defense[i] =
                                input.defender.armor_ignore_defense[i].wrapping_add(*n);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
