//! 原 4EC9B0 的公共动作指令分派；职业模块提供动作可用性和当前连段窗口。
use crate::jobs::constants::common as skill_id;
use crate::global::input::IsEnterCommand;
use crate::global::state::AddSetStatePacketActiveObject;
use super::state::{CharacterState, JumpMode, JumpPhase, PauseKind};
use super::{StateRequestQueue, input::CharacterCommandBindings};
use crate::command::CNCommandChecker;
#[cfg(feature = "probe")]
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Serialize, Deserialize))]
pub struct CommonCommandMatches {
    pub dash: [bool; 2],
    pub attack: bool,
    pub jump: bool,
    /// 4E8472 的 +23E4 是公共技能键，不要求重新完成技能指令。
    #[cfg_attr(feature = "probe", serde(default))]
    pub skill: bool,
}
impl CommonCommandMatches {
    /// 原 B472E0 对已注册的公共指令查询状态 1；查询本身不会消费或再次求匹配。
    pub fn from_checker(checker: &CNCommandChecker, bindings: &CharacterCommandBindings) -> Self {
        let matched = |index: usize| {
            checker
                .commands
                .get(index)
                .is_some_and(|command| IsEnterCommand(command))
        };
        Self {
            dash: bindings.dash.map(matched),
            attack: matched(bindings.attack),
            jump: matched(bindings.jump),
            skill: matched(bindings.skill),
        }
    }
}

/// 对象状态由收包入口应用；本消费者只发请求，不提前执行动作或将发送标记当作生效。
#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Serialize, Deserialize))]
pub struct CommonActionControl {
    pub controlling: bool,
    /// 原对象 +184；2 阻断此分派，普通攻击和连段另要求零。
    pub pause_kind: PauseKind,
    pub state: CharacterState,
    pub dash_motion_available: bool,
    pub attack_motion_available: bool,
    /// 原拾取目标及拾取动作检查的结果，由世界交互消费者提供。
    pub pick_up_instead_of_attack: bool,
    pub jump_phase: JumpPhase,
    pub jump_attack_limit: i32,
    pub jump_attack_count: i32,
    pub attack_index: i32,
    pub animation_frame: i32,
    /// None 表示当前攻击没有后续连段；具体帧来自职业接口 +698/+69C。
    pub combo_accept_frame: Option<i32>,
    pub attack_buffer: i32,
    /// 原 -1 表示攻击编号加一，其它值作为下一个攻击编号原样传出。
    pub next_attack_override: i32,
}
impl CommonActionControl {
    /// 原 4EE09B..4EE1CB 的公共后跳分支；按原顺序在基本动作后、职业技能前仲裁。
    pub fn process_back_step(
        &self,
        input: &mut (
                 impl super::skill_control::PlayerSkillInput + super::skill_control::PlayerSkillValues
             ),
        queue: &mut StateRequestQueue,
    ) -> anyhow::Result<bool> {
        // 原公共帧入口控制/暂停门及 +79C → 7A8050 的三种状态允许门。
        if !self.controlling
            || self.pause_kind == PauseKind::Full
            || !matches!(
                self.state,
                CharacterState::Standing | CharacterState::Running | CharacterState::NormalAttack
            )
            || input.match_skill(skill_id::BACK_STEP)?.is_none()
            || !input.use_skill(
                skill_id::BACK_STEP,
                super::skill_use::SkillUseOptions {
                    show_alerts: true,
                    consume_mp: true,
                    consume_items: true,
                },
            )?
        {
            return Ok(false);
        }
        let power = input.static_skill_data(skill_id::BACK_STEP, 0)?;
        Ok(AddSetStatePacketActiveObject(
            queue,
            CharacterState::Jump,
            JumpPhase::Airborne.arguments(JumpMode::Alternate, power),
            1,
            self.controlling,
        ))
    }
    /// 原 4EDBF1..4EE09B 的状态 0/6/8/11 分派；技能在该公共分派之后仍可按优先级覆盖请求。
    pub fn process_commands(
        &mut self,
        commands: CommonCommandMatches,
        queue: &mut StateRequestQueue,
    ) {
        self.process_commands_with_dash_attack(commands, queue, true);
    }

    /// 摇杆可以限制前冲攻击，仍按真实奔跑状态处理起跳和技能，普通攻击共用拾取与暂停检查。
    pub(super) fn process_commands_with_dash_attack(
        &mut self,
        commands: CommonCommandMatches,
        queue: &mut StateRequestQueue,
        allow_dash_attack: bool,
    ) {
        if !self.controlling || self.pause_kind == PauseKind::Full {
            return;
        }
        let mut request = |state, arguments| {
            AddSetStatePacketActiveObject(queue, state, arguments, 1, self.controlling);
        };
        match self.state {
            CharacterState::Standing | CharacterState::Running => {
                let running = self.state == CharacterState::Running;
                if !running
                    && commands.dash.into_iter().any(|matched| matched)
                    && self.dash_motion_available
                {
                    request(CharacterState::Running, Vec::new());
                } else if commands.jump {
                    request(
                        CharacterState::Jump,
                        JumpPhase::Preparing.arguments(JumpMode::Normal, 0),
                    );
                } else if running && commands.attack && allow_dash_attack {
                    request(CharacterState::DashAttack, Vec::new());
                } else if commands.attack && self.pause_kind == PauseKind::None {
                    if self.pick_up_instead_of_attack {
                        request(CharacterState::PickUp, Vec::new());
                    } else if self.attack_motion_available {
                        request(CharacterState::NormalAttack, vec![0]);
                    }
                }
            }
            CharacterState::Jump
                if self.jump_phase == JumpPhase::Airborne
                    && commands.attack
                    && self.jump_attack_count < self.jump_attack_limit =>
            {
                request(CharacterState::JumpAttack, Vec::new());
            }
            CharacterState::NormalAttack => {
                if self
                    .combo_accept_frame
                    .is_some_and(|frame| self.animation_frame >= frame)
                    && self.pause_kind == PauseKind::None
                    && (commands.attack || self.attack_buffer > 0)
                {
                    let next = if self.next_attack_override == -1 {
                        self.attack_index.wrapping_add(1)
                    } else {
                        self.next_attack_override
                    };
                    request(CharacterState::NormalAttack, vec![next]);
                    // 原 +774 → 4E0EA0 每次仅减一，即使本次请求因更高优先级而未被保存。
                    if self.attack_buffer > 0 {
                        self.attack_buffer -= 1;
                    }
                }
            }
            _ => {}
        }
    }
}
