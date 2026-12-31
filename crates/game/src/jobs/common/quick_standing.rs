//! 受身蹲伏的发动键组、动作时钟与起身保护。共用 14/15 的参数校验和主体切换。
use super::*;
use crate::{
    character::charge::{ChargeInput, ChargeTime, SkillHold},
    skill::CNRDSkill,
};

#[derive(Default)]
pub(super) struct QuickStanding {
    keys: ChargeInput,
    hold: [i32; 2],
}

impl QuickStanding {
    /// 56B360 只在使用成功且请求入队之后接管实际命中键组。
    pub(super) fn process(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<()> {
        let mut keys = ChargeInput::default();
        if keys.matched(input, QUICK)?
            && basic::request_matched_skill(
                input,
                queue,
                QUICK,
                CharacterState::QuickStanding,
                &[QUICK],
            )?
        {
            self.keys = keys;
        }
        Ok(())
    }

    /// 4E940B 用本次实际等级及装备环境读取最短和最长时长。
    pub(super) fn enter(&mut self, s: &CNRDSkill, env: &mut PlayerSkillEnvironment) {
        self.hold = [
            GetIntData(s, 0, Some(env)),
            GetLevelData(s, 0, s.level, Some(env)),
        ];
    }

    /// 仅由控制席在非全停时检查；最短时间前松键不提前站立。
    pub(super) fn finished(
        &self,
        res: &crate::character::runtime_resources::CharacterResources,
        env: &PlayerSkillEnvironment,
        held: &BTreeSet<i32>,
    ) -> bool {
        let age = res.GetStateTimer();
        age >= self.hold[0]
            && (age >= self.hold[1] || !self.keys.isDownSkillLastKey(&env.bindings, held, res))
    }
}

/// 快捷栏复用动作计时和入场时已计算的上限。
pub(in crate::jobs) fn skill_hold(r: &CharacterRuntime) -> SkillHold {
    if GetState(&r.action) == CharacterState::QuickStanding {
        SkillHold::active(
            ChargeTime::elapsed(&r.resources),
            r.common_skills.quick.hold[1],
        )
    } else {
        SkillHold::default()
    }
}

/// 先还原受击框并清除按键和附层，再按 SKL 的第二列设置起身保护。
pub(super) fn exit(r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment) -> Result<()> {
    r.setEnableDamageBox(true);
    r.common_skills.quick.keys.clear();
    r.common_skills.attached = None;
    if let Some(s) = GetSkill(&r.skills, QUICK) {
        use crate::character::runtime::DefenseEvent;
        let event = if GetIntData(s, 1, Some(env)) == 1 {
            DefenseEvent::DisableDamageBox
        } else {
            DefenseEvent::SuperArmor
        };
        let duration = GetLevelData(s, 1, s.level, Some(env));
        r.start_defense_event(event, duration)?;
    }
    Ok(())
}
