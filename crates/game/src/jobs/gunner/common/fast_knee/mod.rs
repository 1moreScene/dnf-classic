//! 瞬踢、刺踢共用状态 23。三重控制的第一段增幅属于本次近战，第二段仍由浮空弹处理。
use crate::jobs::constants::gunner as skill_id;
use super::apply_triple_clutch;
use crate::{
    character::{
        StateRequestQueue,
        action_effects::FrameAfterimageParameters,
        action_entry::ActionEntryRequest,
        movement::MovementDirection,
        movement_control::RateSource,
        runtime::CharacterRuntime,
        skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::PlayerSkillInput,
        state::CharacterState,
    },
    global::{
        animation::SetParameterOcularSpectrum,
        attack::{SetAttackInfoHitDelayRateDamager, SetChangeStatusIntoAttackInfoWithEtc},
        object::{GetState, IsMyControlObject},
        skill::GetLevelData,
    },
    jobs::{
        basic,
        gunner::{GunnerState, LIFT_SHOT},
        melee::MeleeMotion,
        player::PlayerEffects,
    },
    skill::SkillModifierChain,
};
use anyhow::{Result, ensure};
use dnf_pvf::Archive;

#[cfg(test)]
mod action_test;

pub(in crate::jobs) use crate::jobs::constants::gunner::FAST_KNEE;
pub(super) const EFFECT: &str = "character/gunner/effect/animation/fastknee.ani";
pub(super) const AT_EFFECT: &str = "character/gunner/effect/animation/atfastknee.ani";

/// 6FD550 用技能 18 开放普攻强制，702420 在回旋状态独立检查三重控制等级。
pub(in crate::jobs::gunner) fn enable(
    state: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    let enabled = matches!(
        state.state,
        CharacterState::Standing | CharacterState::Running
    ) || (state.state == CharacterState::NormalAttack
        && state.cancel_requested
        && access.skill_level(skill_id::CANCEL_FAST_KNEE)? > 0)
        || (state.state.job::<GunnerState>() == Some(GunnerState::Windmill)
            && access.skill_level(skill_id::TRIPLE_CLUTCH)? > 0);
    access.set_optional_skill_enabled(FAST_KNEE, enabled)
}

/// 7218DF、72193F 的职业输入共用技能使用与状态请求，普通形态没有状态参数。
#[allow(non_snake_case)]
pub(super) fn checkExecutableSkill_FastKnee(
    input: &mut impl PlayerSkillInput,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    basic::request_skill(
        input,
        queue,
        FAST_KNEE,
        CharacterState::for_job(GunnerState::FastKnee),
        &[],
    )
}

pub(super) struct FastKnee {
    motion: MeleeMotion,
    triple_clutch: bool,
}

impl FastKnee {
    /// 70E6B3…70EABD 按实际角色的 CHR 取额外动作 14 与额外攻击 3。
    pub(super) fn load(archive: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        Ok(Self {
            motion: MeleeMotion::load(archive, r, 14, 3)?,
            triple_clutch: false,
        })
    }

    /// 只有从回旋衔接进入的控制席可提前开放浮空弹，观察席等待收到状态。
    pub(super) fn frame_commands(&self, r: &mut CharacterRuntime) -> Result<()> {
        if IsMyControlObject(r)
            && self.triple_clutch
            && GetState(&r.action).job::<GunnerState>() == Some(GunnerState::FastKnee)
        {
            r.availability_access(None)
                .set_optional_skill_enabled(LIFT_SHOT, true)?;
        }
        Ok(())
    }

    /// 70E709、70E738 在切换主体前取一次回旋帧，随后由公共残影时钟取样。
    #[allow(non_snake_case)]
    pub(super) fn onSetState_FastKnee(
        &mut self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        quality: usize,
    ) -> Result<()> {
        self.triple_clutch =
            GetState(&r.action).job::<GunnerState>() == Some(GunnerState::Windmill);
        if self.triple_clutch && quality > 0 {
            let mut frames = SetParameterOcularSpectrum(FrameAfterimageParameters {
                duration: 240,
                interval: 40,
                rgb_ms: 100,
                colors: [[200, 80, 20, 255], [200, 80, 20, 0]],
            });
            frames.capture(r, effects.snapshot_layers())?;
            effects.frame_afterimages = Some(frames);
        }
        ensure!(
            request.arguments.is_empty(),
            "unsupported melee state arguments"
        );
        let skill = self
            .motion
            .begin(r, modifier, FAST_KNEE, 6, 0, |skills, modifier, info| {
                if self.triple_clutch {
                    apply_triple_clutch(skills, modifier, info, 0);
                }
            })?;
        // 70E983…70EA35 依次取眩晕三列、命中特效和速度。原 Rust 遍历 0..=5，重复读取了固伤列。
        let [probability, level, duration, hit_scale, speed] =
            [2, 3, 4, 5, 1].map(|column| GetLevelData(skill, column, skill.level, Some(modifier)));
        let info = &mut r.resources.motions.attack;
        // 沿用 ATK 指定的异常种类与附加参数，不能用无参数入口清空原槽。
        let status = std::mem::take(&mut info.active_status[0]);
        SetChangeStatusIntoAttackInfoWithEtc(
            info,
            0,
            crate::attack::AttackActiveStatus {
                probability: probability as f32 * 0.1_f32,
                level,
                duration,
                ..status
            },
        );
        // 8A2A3E 的 [hit info] 浮点列和 STUCK 的概率字段相互独立。
        SetAttackInfoHitDelayRateDamager(info, hit_scale as f32 * 0.01_f32);
        let rate = speed as f32 * 0.01_f32 + 1.;
        r.movement.SetStaticSpeedInfo(
            [RateSource::JumpAttack as i32; 2],
            [1000; 2],
            [rate; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        r.resources.play("MACH_SWING");
        basic::finish_motion(r, request)?;
        effects.attach_melee_range(r, 1., [0; 2], 0..1)
    }
}
