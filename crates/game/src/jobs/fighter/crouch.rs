//! 6EDC3A、6EDD4E 蹲伏和反击。退出保护是对象事件，不能绑在下一段的动作时钟上。
use super::FighterState;
use crate::{
    character::{
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonCommandMatches,
        character_entry::CharacterActionState,
        movement::MovementDirection,
        runtime::{CharacterRuntime, DefenseEvent},
        state::{CharacterState, PauseKind},
    },
    jobs::basic,
    numeric::truncate_i32,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

pub(super) const SKILL: i32 = 2;

pub(super) struct Crouch {
    duration: i32,
}

impl Crouch {
    /// 6EDC3E 的额外动作零与反击的公共冲刺攻击使用不同的动作槽。
    pub(super) fn load(pvf: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        r.resources.motions.load_extra(pvf, 0, r.resources.now_ms)?;
        Ok(Self { duration: 0 })
    }

    /// 只处理 19 和 20，避免把其他职业同号动作视为蹲伏。
    pub(super) fn handles(state: CharacterState) -> bool {
        matches!(
            state.job::<FighterState>(),
            Some(FighterState::Crouch | FighterState::CrouchAttack)
        )
    }

    /// 6EDC73 先取实际横向速度的绝对值，再按等级列一减速，列零为最长持续时间。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        ensure!(entry.arguments.is_empty(), "unexpected Crouch parameters");
        let skill = r
            .skills
            .skills
            .get(&SKILL)
            .filter(|s| s.level > 0)
            .context("unlearned Crouch")?;
        if entry.state.job::<FighterState>() == Some(FighterState::CrouchAttack) {
            ensure!(
                r.action.state.job::<FighterState>() == Some(FighterState::Crouch),
                "Crouch attack without preparation"
            );
            r.character
                .begin_common_entry(r.action.state, &mut r.resources);
            r.action.begin_common_entry(&mut r.resources);
            CharacterActionState::install_dash_attack(
                &mut r.movement,
                &mut r.physics,
                &mut r.resources,
            )?;
            r.resources.motions.attack.damage_bonus =
                skill.attack_percent(2, Some(modifier)).wrapping_sub(100);
        } else {
            basic::begin_extra(r, 0, None)?;
            r.movement
                .set_rates([0; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
            let speed = truncate_i32(f64::from(r.physics.axes[0].velocity).abs());
            let skill = &r.skills.skills[&SKILL];
            let acceleration = if speed == 0 {
                0
            } else {
                skill.level_data(1, skill.level, Some(modifier))
            };
            if r.controlling {
                self.duration = skill.level_data(0, skill.level, Some(modifier));
            }
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            basic::decelerate(r, 0, speed, acceleration)?;
            basic::directions(r, [r.resources.facing, MovementDirection::Stopped])?;
            r.resources.play("FT_SIT");
        }
        basic::finish_motion(r, entry)
    }

    /// 6E8F33 先查攻击，再查跳跃或超时，由公共队列裁决同帧请求。反击结束只请求一次待机。
    pub(super) fn advance(&self, r: &mut CharacterRuntime, commands: CommonCommandMatches) {
        if !r.controlling || r.movement.pause_kind == PauseKind::Full {
            return;
        }
        match r.action.state.job::<FighterState>() {
            Some(FighterState::Crouch) => {
                if commands.attack {
                    r.queue.request(
                        CharacterState::for_job(FighterState::CrouchAttack),
                        vec![],
                        1,
                        true,
                        false,
                    );
                }
                if commands.jump
                    || crate::character::charge::ChargeTime::elapsed(&r.resources) >= self.duration
                {
                    r.queue
                        .request(CharacterState::Standing, vec![], 1, true, false);
                }
            }
            Some(FighterState::CrouchAttack)
                if r.resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|m| m.finished) =>
            {
                r.queue
                    .request(CharacterState::Standing, vec![], 0, true, false);
            }
            _ => {}
        }
    }

    /// 6ECA01 在任意离开路径发消息零；决斗场的静态列零是零，仍交给公共定时队列。
    pub(super) fn leave(
        &self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if r.action.state.job::<FighterState>() == Some(FighterState::Crouch) {
            let duration = r.skills.skills[&SKILL].static_data(0, Some(modifier));
            r.start_defense_event(DefenseEvent::DisableDamageBox, duration)?;
        }
        Ok(())
    }
}
