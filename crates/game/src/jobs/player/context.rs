//! 桌面快捷栏、技能环和临时发动键共用角色的施放条件。预览不触发消耗和通知。
use crate::global::input::GetKeyxEnable;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::GetSkill;
use super::{PlayerCharacter, Profession, SkillHold};
use crate::{
    character::{
        player_skill_environment::PlayerSkillEnvironment,
        skill_use::{SkillShortcut, SkillUseEnvironment, SkillUseState},
        state::{CharacterState, DamagePhase, JumpMode, JumpPhase},
    },
    input::KEYBOARD_SCAN_CODES,
    jobs::common::QUICK,
    skill::CNRDSkill,
};
use dnf_protocol::skill::QUICK_SLOTS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContextSkills {
    pub recovery: Option<i32>,
    pub airborne: Option<i32>,
    pub back_step: Option<i32>,
    pub commands: Option<[ContextCommand; 2]>,
}

/// 由现有指令派生的动作只持有本角色的指令句柄，桌面和触控共用图标、可用状态和冷却。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextCommand {
    pub(in crate::jobs) handle: usize,
    pub path: &'static str,
    pub frame: i32,
    pub enabled: bool,
    pub duration_ms: i32,
    pub remaining_ms: i32,
}

/// 一次快捷键查询同时提供图标状态、当次 MP 需求和持续按住的进度。
pub struct ShortcutStatus {
    pub reason: Option<&'static str>,
    pub mp: i32,
    pub hold: Option<SkillHold>,
}

/// 预览只读取实际库存的首个匹配堆、需求和物品间隔，不提交扣料或触发失败提示。
fn materials(
    env: &mut PlayerSkillEnvironment,
    usage: &SkillUseState,
    skill: &CNRDSkill,
) -> anyhow::Result<bool> {
    if !env.is_local_player() || env.game_mode() == 4 && env.mode_four_submode() == 8 {
        return Ok(true);
    }
    // 4EEC60 先查沉默时间，空材料表同样不能绕开 4DD390 设下的限制。
    if env.item_timer_started() && env.item_timer_elapsed_ms() < usage.item_decrease_block_limit_ms
    {
        return Ok(false);
    }
    if usage.has_inventory && !skill.data.consume_items.is_empty() {
        for (item, count) in env.item_requirements(skill)? {
            if count == 0 {
                continue;
            }
            let item = env.resolve_item(item)?;
            if !env.inventory.can_submit()
                || env
                    .find_item(item)
                    .is_none_or(|stack| stack.quantity < count as u32)
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

impl PlayerCharacter {
    /// 普通栏和扩展栏按绑定表顺序取键，触屏换位不会改变技能的发动键。
    pub fn shortcut_status(&mut self, id: i32, index: usize) -> ShortcutStatus {
        let (action, hold) = self.skill_shortcut(id);
        let (mut reason, mp) = self.shortcut_reason(id, action);
        let keys = &self.skill_environment.bindings.shortcuts;
        if keys
            .get(index)
            .and_then(|&key| KEYBOARD_SCAN_CODES.get(key as usize))
            .is_none()
        {
            reason = Some("unbound");
        }
        ShortcutStatus { reason, mp, hold }
    }

    /// 普通快捷格与上下文按钮共用使用条件。是否绑定设备键由快捷格另查，续按不重复扣费。
    pub fn shortcut_reason(
        &mut self,
        id: i32,
        action: SkillShortcut,
    ) -> (Option<&'static str>, i32) {
        // 回头一击绑定 20，但 721ED4 的消耗入口需要已学的 5。
        let binding = id;
        let id = if self.gunner.is_some() {
            crate::jobs::gunner::ranger::use_index(binding)
        } else {
            binding
        };
        let Some(skill) =
            GetSkill(&self.runtime.skills, id).filter(|s| id == binding || s.level > 0)
        else {
            return (Some("state"), 0);
        };
        let env = &mut self.skill_environment;
        // 725B38 改回 G-1 属于追加输入，但需要另扣 L5，不能让技能环把它显示为免费。
        if matches!(action, SkillShortcut::InputOnly)
            && let Some(mp) = self.gunner_actions.gseries.as_ref().and_then(|g|
                g.return_cost(id, &self.runtime.skills, &mut env.modifier))
        {
            return ((self.usage.mp.value < mp).then_some("mp"), mp);
        }
        let uses_mp = matches!(action, SkillShortcut::Use(options) if options.consume_mp);
        let uses_items = matches!(action, SkillShortcut::Use(options) if options.consume_items);
        let cost = if uses_mp { env.mp_cost(skill) } else { Ok(0) };
        let mp = cost.as_ref().copied().unwrap_or_default();
        let reason = if matches!(action, SkillShortcut::InputOnly) {
            None
        } else if skill.isInCoolTime(self.runtime.resources.now_ms) {
            Some("cooldown")
        } else if matches!(action, SkillShortcut::Disabled)
            || cost.is_err()
            || env.league_restrictions_apply() && skill.data.league_ban == 1
        {
            Some("state")
        } else if self.usage.mp.value < mp {
            Some("mp")
        } else if skill.limit_count(-1).is_ok_and(|limit| {
            limit > 0 && self.usage.use_counts.get(&id).copied().unwrap_or_default() >= limit
        }) {
            Some("limit")
        } else if uses_items && !materials(env, &self.usage, skill).unwrap_or(false) {
            Some("materials")
        } else {
            None
        };
        (reason, mp)
    }

    /// 对照 4DC850 的公共允许位及职业补充表。后跳使用另一种跳跃模式，不替换普通跳跃键。
    fn context_allowed(&mut self, id: i32) -> bool {
        let r = &self.runtime;
        let a = &r.action;
        let legal = match GetState(a) {
            CharacterState::Damage => a.damage_phase == DamagePhase::Recovery && id == QUICK,
            CharacterState::QuickStanding => id == QUICK,
            CharacterState::Standing | CharacterState::Running | CharacterState::NormalAttack => {
                id == 169
            }
            CharacterState::Jump => {
                a.jump_phase == JumpPhase::Airborne && a.jump_mode == JumpMode::Normal
            }
            _ => false,
        };
        if !legal
            || !GetSkill(&r.skills, id).is_some_and(|s| {
                (s.IsCommandEnable() || GetState(a) == CharacterState::QuickStanding)
                    && s.levels().learned_level > 0
                    && s.data.icons.is_some()
            })
        {
            return false;
        }
        let (action, _) = self.skill_shortcut(id);
        self.shortcut_reason(id, action).0.is_none()
    }

    /// 先按普通栏、已开启的扩展栏顺序，再检查已学但未上栏的记录。空中连斩是已有空中
    /// 攻击后的追加动作，优先留下独立施放的技能，只有追加动作可用时才提供它。
    fn airborne_skill(&mut self, extended: bool) -> Option<i32> {
        let count = if extended {
            QUICK_SLOTS.len()
        } else {
            self.runtime.skill_input.shortcuts_pressed.len()
        };
        let mut follow_up = None;
        for i in QUICK_SLOTS[..count]
            .iter()
            .copied()
            .map(usize::from)
            .chain(0..self.runtime.skill_input.entries.len())
        {
            let Some(id) = self.runtime.skill_input.getSkill(i, &self.runtime.skills).map(|skill| skill.index) else {
                continue;
            };
            if !self.context_allowed(id) {
                continue;
            }
            if matches!(self.profession, Profession::Swordman(_)) && id == 17 {
                follow_up = Some(id);
                continue;
            }
            return Some(id);
        }
        follow_up
    }

    /// 候选必须能被 56B360 在现有管理器记录中找到，不移动槽位，也不要求已经上栏。
    pub fn context_skills(&mut self, extended: bool) -> ContextSkills {
        let mut skills = ContextSkills::default();
        if IsMyControlObject(&self.runtime) {
            skills.commands = self.bellatrix_commands();
        }
        let a = &self.runtime.action;
        match GetState(a) {
            CharacterState::Damage | CharacterState::QuickStanding => {
                if self.runtime.skill_input.getSlotNumber(QUICK).is_some()
                    && self.context_allowed(QUICK)
                {
                    skills.recovery = Some(QUICK);
                }
            }
            CharacterState::Jump
                if a.jump_phase == JumpPhase::Airborne && a.jump_mode == JumpMode::Normal =>
            {
                skills.airborne = self.airborne_skill(extended);
            }
            CharacterState::Standing | CharacterState::Running | CharacterState::NormalAttack => {
                if self.runtime.skill_input.getSlotNumber(169).is_some()
                    && self.context_allowed(169)
                {
                    skills.back_step = Some(169);
                }
            }
            _ => {}
        }
        skills
    }

    /// 临时技能和派生指令均让已登记的快捷键优先。
    fn shortcut_occupied(&self) -> bool {
        let input = &self.runtime.skill_input;
        input.pending_skill.is_some()
            || input.shortcuts_pressed.contains(&true)
            || input.extended_shortcuts_pressed.contains(&true)
    }

    /// 点按只提交仍然允许的指令，实际状态、冷却和通知继续走职业输入入口。
    pub fn context_command(&mut self, command: ContextCommand) {
        if command.enabled
            && IsMyControlObject(&self.runtime)
            && !self.shortcut_occupied()
            && self
                .runtime
                .checker
                .commands
                .get(command.handle)
                .is_some_and(|c| GetKeyxEnable(c))
        {
            self.skill_environment.bindings.press_context_command(command.handle);
        }
    }

    /// 公共设备采样后写入本帧触点。按下时复核角色状态并让已有快捷键优先，持续帧只提供
    /// 发动键的按住状态，不产生额外按下沿；传入空值即松开。
    pub fn context_input(&mut self, held: Option<i32>, pressed: bool) {
        let held = held.filter(|&id| !pressed || !self.shortcut_occupied() && self.context_allowed(id));
        self.skill_environment
            .bindings
            .set_context_input(held, pressed);
    }
}
