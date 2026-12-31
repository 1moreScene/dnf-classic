//! 鬼斩状态 20 的普通挥击。技能 6 的蓄力、释放与追击仍由原鬼神技能阶段处理。
use crate::{
    character::{
        StateRequest, StateRequestQueue, action_entry::ActionEntryRequest,
        actions::CommonActionControl, movement::MovementDirection, movement_control::RateSource,
        player_skill_environment::PlayerSkillEnvironment, runtime::CharacterRuntime,
        skill_control::PlayerSkillControl, state::CharacterState,
    },
    global::skill::{GetIntData, GetSkillLevel},
    jobs::{basic, melee::MeleeMotion, player::PlayerEffects, swordman::state::SwordmanState},
    skill::SkillModifierChain,
};
use anyhow::{Result, ensure};
use dnf_pvf::Archive;

const SKILL: i32 = 5;
const CHARGE: i32 = 6;
const ARGUMENTS: [i32; 2] = [0, 0];
pub(in crate::jobs::swordman) const EFFECTS: &[&str] = &[
    "character/swordman/effect/animation/hardattack1.ani",
    "character/swordman/effect/animation/hardattack2.ani",
];

/// 78C38D..78C454 先查技能 6，不能提前匹配并消费蓄力分支的发动键。
#[allow(non_snake_case)]
pub(in crate::jobs::swordman) fn checkExecutableSkill_HardAttack(
    control: &CommonActionControl,
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    if !basic::ground_skill_allowed(control) || GetSkillLevel(input.skills, CHARGE) != 0 {
        return Ok(false);
    }
    basic::request_skill(
        input,
        queue,
        SKILL,
        CharacterState::for_job(SwordmanState::HardAttack),
        &ARGUMENTS,
    )
}

pub(in crate::jobs::swordman) struct HardAttack(MeleeMotion);

impl HardAttack {
    /// 7944C6..79464D 使用 CHR 额外动作 1 与额外攻击 0。
    pub(in crate::jobs::swordman) fn load(
        archive: &Archive,
        r: &mut CharacterRuntime,
    ) -> Result<Self> {
        Ok(Self(MeleeMotion::load(archive, r, 1, 0)?))
    }

    /// 794542..79459A、794C6C..794E00 主体按攻速播放，仅两份附层取静态列零缩放。
    #[allow(non_snake_case)]
    pub(in crate::jobs::swordman) fn onSetState_HardAttack(
        &self,
        r: &mut CharacterRuntime,
        request: &StateRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        ensure!(
            request.arguments == ARGUMENTS,
            "unsupported melee state arguments"
        );
        let skill = self.0.begin(r, modifier, SKILL, 0, 1, |_, _, _| {})?;
        let scale = GetIntData(skill, 0, Some(modifier)) as f32 * 0.01;
        r.resources.play("R_SM_GUE");
        r.resources.weapon_attack(0, 2);
        r.movement.SetStaticSpeedInfo(
            [0, RateSource::Attack as i32],
            [1000; 2],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: request.arguments.clone(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        effects.attach_melee_range(r, scale, [40, 0], 0..EFFECTS.len())
    }
}
