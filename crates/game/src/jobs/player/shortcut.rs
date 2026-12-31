//! 依据本次状态和技能实例选择快捷栏行为及蓄力进度。
use super::*;

impl PlayerCharacter {
    /// 仅预览本次快捷键的用途。动作阶段来自控制者，续按不会提前提交状态或重置冷却。
    pub fn skill_shortcut(&mut self, id: i32) -> (SkillShortcut, Option<SkillHold>) {
        let hold = self.skill_hold(id);
        (self.shortcut_action(id, hold), hold)
    }

    /// 施放、追加操作和持续按住共用角色实例，同一帧只查询一次蓄力阶段。
    pub(super) fn shortcut_action(&mut self, id: i32, hold: Option<SkillHold>) -> SkillShortcut {
        let r = &self.runtime;
        let Some(skill) = GetSkill(&r.skills, id) else { return SkillShortcut::Disabled };
        if !IsMyControlObject(r) || r.hp.dead || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
            || !r.accepts_shortcuts() || skill.level <= 0
            || skill.data.skill_type != crate::skill::SkillType::Active
        {
            return SkillShortcut::Disabled;
        }
        // 56B360 已记录发动键。蓄力中重新按住只补回该键的物理状态，B47150 仍核对原绑定组。
        if hold.is_some_and(|h| h.active) {
            return SkillShortcut::InputOnly;
        }
        // 凡是再次走 56B360 的输入都服从同一允许位，快捷栏不能绕过角色的接续帧。
        if !skill.IsCommandEnable() {
            return SkillShortcut::Disabled;
        }
        if self.priest_actions.shortcut_continuation(r, id) {
            return SkillShortcut::InputOnly;
        }
        if let Profession::Basic(job) = self.profession && job.gunner()
            && let Some(mode) = self.gunner_actions.shortcut(
                r, &mut self.skill_environment, &self.objects, self.gunner.as_ref(), skill, hold,
            )
        {
            return mode;
        }
        if r.personal_cast().is_some_and(|cast| cast.skill == id)
        {
            return SkillShortcut::InputOnly;
        }
        if let Profession::Swordman(s) = &self.profession
            && let Some(action) = s.shortcut_usage(r, id, &mut self.skill_environment.modifier)
        {
            return action;
        }
        if let Some(action) = self.priest_actions.shortcut(r, skill, &mut self.skill_environment.modifier) {
            return action;
        }
        if self.fighter.as_ref().is_some_and(|f| f.repeating(r, &self.objects, id)) {
            return SkillShortcut::InputOnly;
        }
        if let Some(mage) = &self.mage {
            return mage.shortcut(r, skill, &mut self.skill_environment);
        }
        SkillShortcut::Use(SkillUseOptions::STANDARD)
    }

    /// 查询当前角色、武器及已学技能对应的持续按键状态。不写入技能参数或发送状态请求。
    pub fn skill_hold(&mut self, id: i32) -> Option<SkillHold> {
        if let Some(x) = &self.priest_actions.exorcist && let Some(hold) = x.hold(&self.runtime, id) {
            return Some(hold);
        }
        let r = &self.runtime;
        if let Profession::Basic(job) = self.profession && job.gunner()
            && let Some(hold) = self.gunner_actions.skill_hold(
                r, &mut self.skill_environment, &self.objects, self.gunner.as_ref(), id,
            )
        {
            return Some(hold);
        }
        if let Some(f) = &self.fighter && let Some(hold) = f.skill_hold(r, id) {
            return Some(hold);
        }
        if id == crate::jobs::common::QUICK {
            return Some(crate::jobs::common::quick_standing::skill_hold(r));
        }
        if let (Profession::Swordman(s), WeaponSubType::Swordman(kind)) = (&self.profession, self.weapon) {
            return s.techniques.skill_hold(r, kind, &mut self.skill_environment.modifier, id);
        }
        if let Some(mage) = &self.mage {
            return mage.skill_hold(r, id, &mut self.skill_environment.modifier);
        }
        self.priest_actions.skill_hold(r, id)
    }
}
