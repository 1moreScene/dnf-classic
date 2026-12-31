//! CNMage 的职业被动、移动施法和冷却时机。施法参数与对象控制权仍交给原公共入口。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::mage as skill_id;
use crate::global::object::GetState;
use crate::global::skill::{GetLevelData, GetSkill, GetSkillLevel};
use super::native::Mage;
use crate::{
    character::{
        charge::ChargeTime, player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime, state::CharacterState,
    },
    jobs::player::PlayerEffects,
    skill::{CoolTimeRequest, SkillModifierChain},
};
use anyhow::Result;

// mage.lst 对应的施法速度及火、冰、暗、光系精通，次序与 element_group 一致。
use crate::jobs::constants::mage::{
    CAST_SPEED_UP, FIRE_MASTERY, WATER_MASTERY, DARK_MASTERY, LIGHT_MASTERY,
};

/// 75398F、754028 和 754200。被动变化从装备修正后的等级重建，不在已有倍率上累乘。
pub(in crate::jobs) fn refresh_passive(
    r: &mut CharacterRuntime,
    modifier: &mut SkillModifierChain,
) {
    let passive = &mut r.common_skills.passive;
    passive.clear();
    let mut rates = [1.0; 4];
    for id in [CAST_SPEED_UP, FIRE_MASTERY, WATER_MASTERY, DARK_MASTERY, LIGHT_MASTERY] {
        let Some(s) = GetSkill(&r.skills, id).filter(|s| s.level > 0) else {
            continue;
        };
        let (kind, column) = if id == CAST_SPEED_UP {
            (stat::CAST_SPEED, 0)
        } else {
            let reduction = GetLevelData(s, 0, s.level, Some(modifier));
            rates[(id - FIRE_MASTERY) as usize] = (1. - f64::from(reduction) * f64::from(0.01_f32)) as f32;
            (stat::FIRE_RESISTANCE + (id - FIRE_MASTERY), 2)
        };
        passive.push(crate::global::status::CreateChangeStatus(
            kind,
            false,
            GetLevelData(s, column, s.level, Some(modifier)) as f32,
        ));
    }
    for (&id, s) in r.skills.skills.range_mut(skill_id::ENABLE_FINISH_ATTACK..=skill_id::SUCCESS_PREMONITION) {
        s.mp_cost_rate = if s.level > 0 && s.isSkillClassType(crate::skill::CNRDSkill::ELEMENTAL_SKILL_CLASS) {
            super::element_group(id).map_or(1., |group| rates[group])
        } else {
            1.
        };
    }
}

impl Mage {
    /// 72FF10 与 72CC68 使用相同条件，准备阶段及原地施法的收招均不进入移动施法。
    fn mobile(&self, r: &CharacterRuntime) -> bool {
        self.caster.charge.is_some()
            && matches!(
                GetState(&r.action),
                CharacterState::Standing | CharacterState::Running
            )
    }

    /// 72FF10 在等待、步行、奔跑各自原有速度源上应用技能 38 第一列。
    pub(super) fn mobile_rates(
        &self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if self.mobile(r)
            && let Some(s) = GetSkill(&r.skills, skill_id::MOVE_ON_CAST).filter(|s| s.level > 0)
        {
            let rate = GetLevelData(s, 0, s.level, Some(modifier)) as f32 * 0.001;
            let factors = [
                rate,
                if r.action.isStay() {
                    1.
                } else {
                    rate
                },
            ];
            if r.movement.rate_multipliers != factors {
                r.movement.SetStaticSpeedInfo(
                    r.movement.rate_sources,
                    [1000; 2],
                    factors,
                    &mut r.physics,
                    &mut r.resources,
                )?;
            }
        }
        Ok(())
    }

    /// 72CC68 在魔法护盾与原防御百分比取小后再乘移动施法第二列，保留带符号整数截断。
    pub(in crate::jobs) fn incoming_percent(
        &self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        value: i32,
    ) -> i32 {
        if self.mobile(r)
            && let Some(s) = GetSkill(&r.skills, skill_id::MOVE_ON_CAST).filter(|s| s.level > 0)
        {
            return value.wrapping_mul(1000 + GetLevelData(s, 1, s.level, Some(modifier))) / 1000;
        }
        value
    }

    /// 743741..743767 保留移动中的施法数据。变更公共状态时钟前累计已扣除命中停顿的本段时间。
    pub(in crate::jobs) fn transition(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        next: CharacterState,
    ) -> Result<bool> {
        let charged = self.caster.charge.as_mut();
        if matches!(next, CharacterState::Standing | CharacterState::Running)
            && let Some(c) = charged
        {
            // 743757、74375F 在地面移动状态不启动额外蓄力的冷却。
            if GetSkillLevel(&r.skills, skill_id::MOVE_ON_CAST) <= 0 {
                return Ok(false);
            }
            c.carried_ms = c.carried_ms.wrapping_add(ChargeTime::elapsed(&r.resources));
            return Ok(true);
        }
        // 74473F、7433EF 连发内的重新准备和出手不重启冷却，末次退出或中断才结算。
        let next_cast = next == CharacterState::Casting;
        let id = charged
            .map(|c| c.skill)
            .filter(|&id| {
                matches!(id, skill_id::VOID_SKILL | skill_id::HALLOWEEN_BUSTER
                    | skill_id::SUN_BURST | skill_id::BLACK_HOLE)
                    || !next_cast && matches!(id, skill_id::THUNDER_STRIKE | skill_id::ICE_FIELD)
            })
            .or_else(|| self.storm.active_skill().filter(|_| !next_cast));
        if let Some(id) = id
            && let Some(s) = GetSkill(&r.skills, id).filter(|s| s.level > 0)
        {
            let level = s.level;
            let duration_override_ms = super::buffs::cool_time(r, env, id, level)?;
            r.skills.start_cool_time(
                id,
                CoolTimeRequest {
                    level,
                    multiplier: 1.,
                    duration_override_ms,
                    now_ms: r.resources.now_ms,
                },
                Some(&mut env.owner()),
            )?;
        }
        Ok(false)
    }

    /// 只摘掉施法期间持有的图层和光标。已发射的 OBJ 保留独立身份，归对象世界销毁。
    pub(in crate::jobs) fn clear_cast(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        self.caster.clear(r, effects);
        self.dark.clear(r, effects);
        self.storm.clear(r, effects);
        self.awakening.clear(r, effects)?;
        r.RemoveAimPointMark();
        Ok(())
    }
}
