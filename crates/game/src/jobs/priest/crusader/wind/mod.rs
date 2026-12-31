//! 76A21C → 77150E → 764B98。圣愈之风先恢复、后保护，期间的两次范围扫描互不影响。

pub(super) const PREPARE: i32 = 0;
pub(super) const RELEASE: i32 = 1;

use crate::jobs::constants::priest as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentAnimation, GetCurrentFrameIndex};
use crate::global::effects::EndDrawCastGauge;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::{
    action_entry::CommonActionState, movement::MovementDirection, state::PauseKind,
};

#[derive(Default)]
pub(super) struct HealWind {
    expires: Option<i32>,
    ending: bool,
}

/// 771946、771A50 仅声明两段动作。原 25 的死亡动作不占用圣愈之风动作槽。
pub(super) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<()> {
    Casting::load_gauge(a, r)?;
    for index in [64, 65] {
        r.resources
            .motions
            .load_extra(a, index, r.resources.now_ms)?;
    }
    Ok(())
}

impl HealWind {
    /// +3838 在释放前没有到期时间，不把上一轮的跳跃取消带入新动作。
    pub(super) fn reset(&mut self) {
        self.expires = None;
        self.ending = false;
    }
}

impl Blessings {
    /// 76C22D 出场时撤下跟随角色的层。已发出的名单和受体的恢复时钟仍独立完成。
    pub(crate) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        next: CharacterState,
        preparing: bool,
    ) {
        // 原 1A 在 05 出手后、下一个动作前可靠交付。打断、复活或再次起手均不能复用前次名单。
        if next != GetState(&r.action) || preparing {
            self.party.pending = None;
        }
        if GetState(&r.action) == CharacterState::for_job(PriestState::HealWind)
            && next != GetState(&r.action)
        {
            self.visuals.clear(fx);
            EndDrawCastGauge(r);
            self.wind.reset();
        }
        if GetState(&r.action) == CharacterState::Casting
            && r.casting.is_some_and(|c| matches!(c.skill, skill_id::HEAVENLY_MELODY..=skill_id::HEAVENLY_HARMONY
                | skill_id::GLORY_BLESSING))
            && (next != CharacterState::Casting || preparing)
        {
            self.visuals.clear(fx);
        }
    }
}

/// 本帧待提交的守护或结束名单。控制席提交后再请求站立。
enum WindDelivery {
    Guard(i32),
    Finish,
}

impl Blessings {
    /// 771960 依据动作长度与实际施放时间调速。771C77、771C8C 只在出手时启动冷却和减少次数。
    #[allow(non_snake_case)]
    pub(super) fn onSetState_HealWind(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        usage: &mut SkillUseState,
    ) -> Result<Option<i32>> {
        let release = match entry.arguments.as_slice() {
            [PREPARE] if GetState(&r.action) != entry.state => false,
            [RELEASE] if GetState(&r.action) == entry.state
                && r.action.first_state_argument == Some(PREPARE) =>
            {
                true
            }
            _ => anyhow::bail!("invalid HealWind phase"),
        };
        let s = GetSkill(&r.skills, super::party::HEAL_WIND)
            .filter(|s| s.level > 0)
            .context("missing HealWind")?;
        let duration = GetCastTime(s, &mut env.modifier);
        ensure!(duration > 0 && !r.hp.dead, "invalid HealWind source");
        let diameter = GetIntData(s, 0, Some(&mut env.modifier));
        basic::begin_extra(r, if release { 65 } else { 64 }, None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        let length = GetCurrentAnimation(&r.resources.motions)
            .context("missing HealWind motion")?
            .1
            .clip
            .duration_ms();
        let multiplier = if release {
            1.
        } else {
            length as f32 / duration as f32
        };
        r.movement.SetStaticSpeedInfo([RateSource::Cast as i32; 2],
            [1000; 2],
            [multiplier; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::finish_motion(r, entry)?;
        r.action.current_attack_skill = skill_id::HEAL_WIND;
        self.wind.reset();
        r.set_skill_gauge((!release).then_some(length), true);
        self.visuals.wind(r, fx, release, diameter)?;
        if release {
            if IsMyControlObject(r) {
                super::super::cast::start_release_cool_time(r, env, skill_id::HEAL_WIND)?;
                super::super::cast::count_release(r, usage, skill_id::HEAL_WIND)?;
            }

            return Ok(Some(diameter / 2));
        }
        Ok(None)
    }
    /// 76A2D8 动画结束请求出手。764BB8 第 10 帧开启守护，76A38E 只在守护开始后允许跳跃结束。
    #[allow(non_snake_case)]
    fn onProc_HealWind(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        particles: &mut ParticleScene,
        jump: bool,
    ) -> Result<Option<WindDelivery>> {
        let now = r.resources.now_ms;
        self.visuals.advance_soul(r, fx, particles)?;
        let state = CharacterState::for_job(PriestState::HealWind);
        if GetState(&r.action) != state
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
            || self.wind.ending
        {
            return Ok(None);
        }
        let Some(motion) = r.resources.motions.motion_snapshot() else {
            return Ok(None);
        };
        if r.action.first_state_argument == Some(PREPARE) {
            if IsMyControlObject(r) && motion.finished {
                AddSetStatePacketActiveObject(&mut r.queue, state, vec![RELEASE], 1, true);
            }
        } else if self.wind.expires.is_none() && GetCurrentFrameIndex(&motion) >= 10 {
            let s = &r.skills.skills[&super::party::HEAL_WIND];
            let diameter = GetIntData(s, 1, Some(&mut *modifier));
            let duration = GetLevelData(s, 4, s.level, Some(&mut *modifier));
            self.wind.expires = Some(now.wrapping_add(duration));
            self.visuals.guard(r, fx, diameter)?;
            if IsMyControlObject(r) {
                return Ok(Some(WindDelivery::Guard(diameter / 2)));
            }
        } else if IsMyControlObject(r)
            && self
                .wind
                .expires
                .is_some_and(|end| jump || now.wrapping_sub(end) >= 0)
        {
            self.wind.ending = true;

            return Ok(Some(WindDelivery::Finish));
        }
        Ok(None)
    }
}
impl PlayerCharacter {
    /// 施法者完成当前阶段的名单投递后才发站立请求。受体光环与恢复仍由各自的时钟结束。
    pub(crate) fn advance_blessings(&mut self, jump: bool) -> Result<()> {
        let Some(b) = &mut self.priest_actions.blessings else {
            return Ok(());
        };
        match b.onProc_HealWind(
            &mut self.runtime,
            &mut self.skill_environment.modifier,
            &mut self.effects,
            &mut self.particles,
            jump,
        )? {
            None => {}
            Some(WindDelivery::Guard(radius)) => self.send_blessing_list(skill_id::HEAL_WIND, heal_wind::PROTECTION, radius)?,
            Some(WindDelivery::Finish) => {
                self.send_blessing_list(skill_id::HEAL_WIND, heal_wind::END, 0)?;
                AddSetStatePacketActiveObject(
                    &mut self.runtime.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
        }
        Ok(())
    }
}
