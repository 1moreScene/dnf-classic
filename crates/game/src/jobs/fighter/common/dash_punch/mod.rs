//! 6EAF33、6F27EC、6DF654 崩拳。动作只在经过首帧时采样方向，首次有效命中挂接反馈。
use super::{FighterState, striker_status::shift_state, strikes::layers};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        motion_player::AttackSelection,
        movement::MovementDirection,
        movement_control::RateSource,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillInput,
        state::CharacterState,
    },
    global::{
        animation::GetCurrentFrameIndex,
        attack::{
            GetAttackInfoHitDelayRateDamager, SetAttackInfoHitDelayRateDamager,
            SetCurrentAttackBonusRate,
        },
        motion::SetZVelocity,
        object::{GetDirection, GetState, IsMyControlObject},
        skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill},
        state::AddSetStatePacketActiveObject,
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

pub(super) use crate::jobs::constants::fighter::DASH_PUNCH as SKILL;
const MOTION: usize = 54;
const ATTACK: usize = 24;

/// 6EAF33 的强制崩拳与柔化沿用原允许位，入口排在组合技之后。
#[allow(non_snake_case)]
pub(super) fn checkExecutableSkill_DashPunch(
    control: &CommonActionControl,
    input: &mut impl PlayerSkillInput,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    if !shift_state(control.state)
        && !matches!(
            control.state,
            CharacterState::Standing
                | CharacterState::Running
                | CharacterState::NormalAttack
                | CharacterState::DashAttack
        )
    {
        return Ok(false);
    }
    basic::request_skill(
        input,
        queue,
        SKILL,
        CharacterState::for_job(FighterState::DashPunch),
        &[],
    )
}

pub(super) struct DashPunch {
    attack: u32,
    first: usize,
    pub(super) moved: bool,
    contacted: bool,
}

#[allow(non_snake_case)]
impl DashPunch {
    /// 6F2841、6F2863 分别取 CHR 动作、攻击，6F299A、6F29E3、6F2A29 缓存主体、命中与尘土。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        start: usize,
    ) -> Result<Self> {
        let res = &mut r.resources;
        res.motions.load_extra(pvf, MOTION, res.now_ms)?;
        let attack = res
            .load_attack(pvf, AttackSelection::Extra(ATTACK))?
            .context("missing DashPunch ATK")?;
        let first = layers(
            pvf,
            effects,
            &[
                "character/fighter/effect/animation/dashpunch.ani",
                "character/fighter/effect/animation/dashpunchsub.ani",
                "character/fighter/effect/animation/dashpunchdust.ani",
            ],
            res.now_ms,
            start,
        )?;
        effects[start + first + 1].layer = 3;
        effects[start + first + 2].layer = 2;
        Ok(Self {
            attack,
            first,
            moved: false,
            contacted: false,
        })
    }

    /// 6F27EC…6F2AFA 使用攻速来源。传入的固定速率仍按原列六计算。
    pub(super) fn onSetState_DashPunch(
        &mut self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        ensure!(
            request.state.job::<FighterState>() == Some(FighterState::DashPunch)
                && request.arguments.is_empty(),
            "invalid Fighter DashPunch state"
        );
        basic::begin_motion(r, MOTION, self.attack)?;
        let skill = GetSkill(&r.skills, SKILL)
            .filter(|s| s.level > 0)
            .context("unlearned DashPunch")?;
        SetCurrentAttackBonusRate(
            &mut r.resources.motions.attack,
            GetAttackBonusRate(skill, 0, Some(modifier)).wrapping_sub(100),
        );
        let scale = (f64::from(GetLevelData(skill, 5, skill.level, Some(modifier)))
            * f64::from(0.001_f32)) as f32;
        let attack = &mut r.resources.motions.attack;
        let rate = (f64::from(GetAttackInfoHitDelayRateDamager(attack)) * f64::from(scale)) as f32;
        SetAttackInfoHitDelayRateDamager(attack, rate);
        let multiplier = (f64::from(GetLevelData(skill, 6, skill.level, Some(modifier)))
            * f64::from(0.01_f32)
            + 1.) as f32;
        let fixed = crate::numeric::truncate_i32(
            f64::from(r.resources.attributes.attack_speed) * f64::from(multiplier),
        );
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement.SetStaticSpeedInfo(
            [RateSource::Attack as i32; 2],
            [1000, fixed],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        self.moved = false;
        self.contacted = false;
        basic::finish_motion(r, request)?;
        effects.attach_melee_range(r, 1., [0; 2], self.first..self.first + 1)?;
        effects.attach_melee_range(r, 1., [0; 2], self.first + 2..self.first + 3)?;
        r.resources.play("FT_BOONG");
        r.resources.play("DDASH");
        Ok(())
    }

    /// 6E3FC3 起只在首个非零帧采样方向，接收端依靠普通 04h 运动通知取得位移。
    pub(super) fn onProc_DashPunch(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if GetState(&r.action).job::<FighterState>() != Some(FighterState::DashPunch) {
            return Ok(());
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if !self.moved && GetCurrentFrameIndex(&body) > 0 {
            self.moved = true;
            let skill = GetSkill(&r.skills, SKILL).context("missing DashPunch skill")?;
            let mut speeds = [0; 2];
            let mut accelerations = [0; 2];
            let mut vertical = MovementDirection::Stopped;
            if IsMyControlObject(r) {
                let horizontal = r.resources.input_directions[0];
                vertical = r.resources.input_directions[1];
                if horizontal == GetDirection(&r.resources) {
                    speeds[0] = GetLevelData(skill, 1, skill.level, Some(modifier));
                    accelerations[0] = GetLevelData(skill, 2, skill.level, Some(modifier));
                } else if horizontal == MovementDirection::Stopped {
                    speeds[0] = GetIntData(skill, 0, Some(modifier));
                    accelerations[0] = GetIntData(skill, 1, Some(modifier));
                }
                if vertical != MovementDirection::Stopped {
                    speeds[1] = GetLevelData(skill, 3, skill.level, Some(modifier));
                    accelerations[1] = GetLevelData(skill, 4, skill.level, Some(modifier));
                }
            }
            for axis in 0..2 {
                basic::decelerate(r, axis, speeds[axis], accelerations[axis])?;
            }
            basic::directions(r, [GetDirection(&r.resources), vertical])?;
            SetZVelocity(&mut r.physics, 0.)?;
        }
        if IsMyControlObject(r) && body.finished {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }

    /// 6DF654 的首个非 STUCK 回调只挂命中层，不增加第二份碰撞或伤害。
    pub(super) fn onAttack_DashPunch(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        stuck: bool,
    ) -> Result<()> {
        if GetState(&r.action).job::<FighterState>() != Some(FighterState::DashPunch)
            || stuck
            || self.contacted
        {
            return Ok(());
        }
        self.contacted = true;
        effects.attach_melee_range(r, 1., [0; 2], self.first + 1..self.first + 2)?;
        if let Some(skill) = GetSkill(&r.skills, SKILL)
            && let Some(rate) = skill.data.durability_decrease_rate
        {
            r.skill_wear(rate, skill.data.weapon_effect_type);
        }
        Ok(())
    }
}
