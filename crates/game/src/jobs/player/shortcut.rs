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
        let Some(skill) = GetSkill(&r.skills, id) else {
            return SkillShortcut::Disabled;
        };
        if !IsMyControlObject(r)
            || r.hp.dead
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
            || !r.accepts_shortcuts()
            || skill.level <= 0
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
        // 枪手有独立的装填和续按判定。其他职业先保留个人施法的发动键，再决定能否新起手。
        let personal_cast = || r.personal_cast().is_some_and(|cast| cast.skill == id);
        let action = match &self.profession {
            Profession::Gunner(_) | Profession::AtGunner(_) => self
                .gunner_actions
                .shortcut(r, &mut self.skill_environment, &self.objects, skill, hold)
                .or_else(|| personal_cast().then_some(SkillShortcut::InputOnly)),
            Profession::Priest if self.priest_actions.shortcut_continuation(r, id) => {
                Some(SkillShortcut::InputOnly)
            }
            _ if personal_cast() => Some(SkillShortcut::InputOnly),
            Profession::Swordman(s) => {
                s.shortcut_usage(r, id, &mut self.skill_environment.modifier)
            }
            Profession::Priest => {
                self.priest_actions
                    .shortcut(r, skill, &mut self.skill_environment.modifier)
            }
            Profession::Fighter(f) => f
                .repeating(r, &self.objects, id)
                .then_some(SkillShortcut::InputOnly),
            Profession::Mage(m) => Some(m.shortcut(r, skill, &mut self.skill_environment)),
        };
        action.unwrap_or(SkillShortcut::Use(SkillUseOptions::STANDARD))
    }

    /// 查询当前角色、武器及已学技能对应的持续按键状态。不写入技能参数或发送状态请求。
    pub fn skill_hold(&mut self, id: i32) -> Option<SkillHold> {
        let r = &self.runtime;
        if id == crate::jobs::common::QUICK {
            return Some(crate::jobs::common::quick_standing::skill_hold(r));
        }
        match &self.profession {
            Profession::Swordman(s) => {
                let WeaponSubType::Swordman(kind) = self.weapon else {
                    return None;
                };
                s.techniques
                    .skill_hold(r, kind, &mut self.skill_environment.modifier, id)
            }
            Profession::Fighter(f) => f.skill_hold(r, id),
            Profession::Gunner(g) | Profession::AtGunner(g) => {
                self.gunner_actions
                    .skill_hold(r, &mut self.skill_environment, &self.objects, g, id)
            }
            Profession::Mage(m) => m.skill_hold(r, id, &mut self.skill_environment.modifier),
            Profession::Priest => self
                .priest_actions
                .exorcist
                .as_ref()
                .and_then(|x| x.hold(r, id))
                .or_else(|| self.priest_actions.skill_hold(r, id)),
        }
    }
}
