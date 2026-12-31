//! 6EACA8、6F256F 格斗家前踢。只有控制席根据横向输入设置本次减速参数。
use crate::{
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        movement::MovementDirection,
        movement_control::RateSource,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillInput,
        state::{CharacterState, GravityMode},
    },
    global::{
        attack::{SetCurrentAttacknBackForce, SetCurrentAttacknUpForce},
        motion::SetZVelocity,
        object::{GetDirection, IsMyControlObject},
        skill::{GetIntData, GetLevelData},
    },
    jobs::{basic, fighter::FighterState, melee::MeleeMotion, player::PlayerEffects},
    skill::SkillModifierChain,
};
use anyhow::{Result, ensure};
use dnf_pvf::Archive;

pub(in crate::jobs::fighter) use crate::jobs::constants::fighter::SINGLE_KICK as SKILL;
pub(in crate::jobs::fighter) const EFFECTS: &[&str] =
    &["character/fighter/effect/animation/singlekick.ani"];

/// 6EAC7D..6EAD12 上勾拳未受理才查询前踢，强制技能 47 的允许位由原职业表控制。
#[allow(non_snake_case)]
pub(in crate::jobs::fighter) fn checkExecutableSkill_SingleKick(
    input: &mut impl PlayerSkillInput,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    basic::request_skill(
        input,
        queue,
        SKILL,
        CharacterState::for_job(FighterState::SingleKick),
        &[],
    )
}

pub(in crate::jobs::fighter) struct SingleKick(MeleeMotion);

impl SingleKick {
    /// 6F258D 取当前格斗家 CHR 的额外动作和攻击资料。
    pub(in crate::jobs::fighter) fn load(
        archive: &Archive,
        r: &mut CharacterRuntime,
    ) -> Result<Self> {
        Ok(Self(MeleeMotion::load(archive, r, 42, 12)?))
    }

    /// 6F261A..6F27E7 区分直立与同向输入，反向和观察席不额外赋予起步速度。
    #[allow(non_snake_case)]
    pub(in crate::jobs::fighter) fn onSetState_SingleKick(
        &self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        ensure!(
            request.arguments.is_empty(),
            "unsupported melee state arguments"
        );
        let facing = GetDirection(&r.resources);
        let input = r.resources.input_directions[0];
        let stopped = MovementDirection::Stopped;
        let local = IsMyControlObject(r);
        let skill = self.0.begin(r, modifier, SKILL, 2, 3, |_, _, _| {})?;
        let push = GetLevelData(skill, 0, skill.level, Some(modifier));
        let lift = GetLevelData(skill, 1, skill.level, Some(modifier));
        let movement = (local && (input == stopped || input == facing)).then(|| {
            let column = if input == stopped { 0 } else { 2 };
            (
                GetIntData(skill, column, Some(modifier)),
                GetIntData(skill, column + 1, Some(modifier)),
            )
        });
        let info = &mut r.resources.motions.attack;
        SetCurrentAttacknBackForce(info, push);
        SetCurrentAttacknUpForce(info, lift);
        if let Some((speed, acceleration)) = movement {
            basic::decelerate(r, 0, speed, acceleration)?;
        }
        r.movement.SetStaticSpeedInfo(
            [RateSource::Attack as i32; 2],
            [1000; 2],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [facing, stopped])?;
        SetZVelocity(&mut r.physics, 0.)?;
        r.action.SetZAccel(
            GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        r.resources.play("FT_HAMMER_KICK");
        basic::finish_motion(r, request)?;
        effects.attach_melee_range(r, 1., [0; 2], 0..EFFECTS.len())
    }
}
