//! CNSwordman 77D060 的防御覆盖；防御百分比及霸体仍消费公共附加效果查询结果。
use super::state::SwordmanState;
use crate::character::state::JobState;
use crate::combat::defense_response::DefenseResponse;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub struct SwordmanDefense {
    /// 原 +3770/+376C：前置受击钩子可安装本次防御及剩余伤害百分比。
    pub guard_damage_percent: Option<i32>,
    /// 原 +37AC 和 +3854 是两个独立的霸体门。
    pub super_armor: [bool; 2],
}
impl SwordmanDefense {
    /// 原 77D060，公共类型三优先；防御覆盖取较小百分比，再检查职业霸体门。
    pub fn apply(self, mut base: DefenseResponse, native_state: i32) -> DefenseResponse {
        if base.kind == 3 {
            return base;
        }
        if let Some(percent) = self.guard_damage_percent {
            base = base.with_guard(percent);
        } else if self.super_armor.into_iter().any(|v| v) || SwordmanState::from_native(native_state) == Some(SwordmanState::HitBack) {
            base.kind = 1;
        }
        base
    }
    /// 原 77D030 在受击后回调先复位四个职业字段，再调用公共 4DAB50。
    pub fn finish_hit(&mut self) {
        self.guard_damage_percent = None;
        self.super_armor = [false; 2];
    }
}

use super::Swordman;
use crate::{
    character::{
        player_skill_environment::PlayerSkillEnvironment, runtime::CharacterRuntime,
        skill_use::SkillUseState,
    },
    combat::character_hit::DefenseHit,
    global::skill::GetSkillLevel,
    jobs::player::PlayerEffects,
    passive_object::ObjectWorld,
    skill::SkillModifierChain,
};
use anyhow::Result;

impl Swordman {
    /// 自动格挡只查实际命中，逆转反击保留 STUCK 路径。抽样仍由本席战斗入口决定。
    pub(in crate::jobs) fn needs_defense_seed(r: &CharacterRuntime, stuck: bool) -> bool {
        (!stuck && r.common_skills.active(super::buff::AUTO_GUARD))
            || GetSkillLevel(&r.skills, super::techniques::HIT_BACK) > 0
    }

    /// 784D5D 同步检查格挡、挫折意志和反击资格。格挡成功不触发反击的再次消耗。
    pub(in crate::jobs) fn before_defense(
        &mut self,
        r: &mut CharacterRuntime,
        usage: &mut SkillUseState,
        env: &mut PlayerSkillEnvironment,
        hit: DefenseHit<'_>,
    ) -> Result<()> {
        let guard = self.techniques.defend(r, usage, env, hit)?;
        self.defense.guard_damage_percent = guard;
        self.techniques
            .asura
            .check_mind_flash(r, hit, guard.is_some());
        self.defense.super_armor[0] =
            guard.is_none() && self.techniques.hit_back(r, usage, env, hit)?;
        Ok(())
    }

    /// 786080 先结算本击的意志，再决定是否向攻击对象提交反击。
    pub(in crate::jobs) fn after_defense(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        objects: &ObjectWorld,
        attacker: [u16; 2],
    ) -> Result<Option<i32>> {
        self.techniques
            .asura
            .mind_flash(r, modifier, effects, objects, attacker)?;
        if self.defense.super_armor[0] {
            return self.techniques.request_hit_back(r, attacker);
        }
        Ok(None)
    }
}
