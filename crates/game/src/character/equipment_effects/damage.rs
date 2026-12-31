//! 464914 的防御专用分派与 46EADB 的攻击修正只写本次 9373F0 输入。
use crate::jobs::constants::mage as skill_id;
use super::*;
use crate::combat::damage::DamageCalculationInput;

#[derive(Default, Debug, Clone)]
pub(crate) struct HitConditions {
    pub(crate) specific: super::specific::Specific,
    pub(crate) skill_damage: Option<(i32, f32)>,
    job: u8,
    check_critical: bool,
    check_hp: bool,
    outgoing: Vec<EquipmentCondition>,
    incoming: Vec<EquipmentCondition>,
}

/// 5A6790 与 5A67D5 同一件武器在命中时作用于目标，在 STUCK 时作用于攻击者。
const SWING_WEAPON: u32 = 33061;

/// 仅在两条各自满足前提的回调上抽取，保持原随机源和次数。
fn swing_proc(value: u32) -> bool {
    value % 100 < 5
}

impl crate::character::runtime::CharacterRuntime {
    /// 5A67D5 只在攻击者的接触回调读取动作。碎霸和鞭挞共用 Swing，不能改查技能号。
    pub(crate) fn weapon_stuck(&mut self) -> Result<()> {
        use crate::global::object::GetState;
        use crate::jobs::mage::MageState;
        if IsMyControlObject(self) && self.has_weapon_effect(SWING_WEAPON) && !self.hp.dead
            && GetState(&self.action).job::<MageState>() == Some(MageState::Swing)
            && swing_proc(self.damage.random_value())
        {
            self.request_hp(0, true)?;
        }
        Ok(())
    }

    /// 590B60 的装备修正由两类受体共用。独立物件仅在允许的伤害来源上读取本次条件。
    pub(crate) fn apply_equipment_hit(
        &self,
        input: &mut DamageCalculationInput,
        to: [i32; 3],
        body: bool,
        gunner_bullet: bool,
        monster: Option<(u16, &[usize], i32)>,
    ) {
        if !body && !gunner_bullet
            && (self.action.getCurrentSkillIndex() < 0 || !input.attack.weapon_damage_apply)
        {
            return;
        }
        let conditions = &self.resources.equipment_damage;
        conditions.specific.attack(self, input, to[2], body, monster);
        if !body {
            return;
        }
        // 58E5A7、5A9817 在普通条件分派前覆盖本击 ATK +1BC。
        if let Some((id, rate)) = conditions.skill_damage
            && self.action.getCurrentSkillIndex() == id
        {
            input.attack.damage_rate_percent = rate;
        }
        conditions.attack(input, self.position(), to, self.resources.statuses.mode);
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
    pub(crate) fn attack(
        &self,
        input: &mut DamageCalculationInput,
        from: [i32; 3],
        to: [i32; 3],
        mode: i32,
    ) {
        if self.outgoing.is_empty() {
            return;
        }
        let ctx = EventContext {
            mode,
            counter: input.event.counter_attack,
            back_attack: input.event.back_attack,
            attacker: Some(("character", i32::from(self.job))),
            distance: Some(crate::global::motion::GetDistanceObject(from, to, false)),
            ..EventContext::from_attack(&input.attack)
        };
        // 6FF1DF 先取 4BD4F0 的装备倍率，6FF221 再乘枪手倍率。同类装备仍按原顺序覆盖。
        let skill_critical = input.attacker.critical_damage_multiplier;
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
                        input.attacker.critical_damage_multiplier = skill_critical *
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
        mode: i32,
        maximum: impl FnOnce() -> Result<i32>,
    ) -> Result<()> {
        if self.incoming.is_empty() {
            return Ok(());
        }
        let ctx = EventContext {
            mode,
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

/// 5A7C10 与 58F0F0 的目标请求只由受击者控制端抽取，不交给伤害预览或转发副本。
pub(crate) enum TargetRequest {
    Hp(i32),
    Status(crate::character::active_status::ActiveStatus, i32, i32),
}

/// 在命中回调处读取当前武器和本击技能，不从上一击的伤害值推算。
pub(crate) fn target_request(
    weapon: u32,
    skill: i32,
    hp: i32,
    mut draw: impl FnMut() -> u32,
) -> Option<TargetRequest> {
    if hp <= 0 {
        return None;
    }
    match weapon {
        SWING_WEAPON if skill == skill_id::SWING && swing_proc(draw()) => Some(TargetRequest::Hp(0)),
        27651 if draw() % 100 < 2 => Some(TargetRequest::Hp(crate::numeric::truncate_i32(
            f64::from(hp) * f64::from(0.8_f32),
        ))),
        // 59C840 登记眩晕等级 12，龙牙的 5 秒取自本件 EQU 说明。
        33335 if skill == skill_id::THRUST_SKILL && draw() % 100 < 5 => Some(TargetRequest::Status(
            crate::character::active_status::ActiveStatus::Stun,
            12,
            5000,
        )),
        _ => None,
    }
}
