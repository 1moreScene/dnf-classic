//! 76A21C → 77150E → 764B98。圣愈之风先恢复、后保护，期间的两次范围扫描互不影响。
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
        args: &[i32],
    ) {
        // 原 1A 在 05 出手后、下一个动作前可靠交付。打断、复活或再次起手均不能复用前次名单。
        if next != GetState(&r.action)
            || (next == CharacterState::Casting && args.first() == Some(&0))
        {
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
            && r.casting.is_some_and(|c| matches!(c.skill, 19..=24 | 45))
            && (next != CharacterState::Casting || args.first() == Some(&0))
        {
            self.visuals.clear(fx);
        }
    }
}

impl PlayerCharacter {
    /// 771960 准备按动作长度和原施放时间调速。771C77、771C8C 在出手才启动冷却和减少次数。
    pub(super) fn enter_heal_wind(&mut self, entry: ActionEntryRequest) -> Result<()> {
        let r = &mut self.runtime;
        let b = self.blessings.as_mut().context("missing wind resources")?;
        let env = &mut self.skill_environment;
        let release = match entry.arguments.as_slice() {
            [0] if GetState(&r.action) != entry.state => false,
            [1] if GetState(&r.action) == entry.state
                && r.action.first_state_argument == Some(0) =>
            {
                true
            }
            _ => anyhow::bail!("invalid HealWind phase"),
        };
        let s = GetSkill(&r.skills, 26)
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
        r.movement.SetStaticSpeedInfo(
            [4; 2],
            [1000; 2],
            [multiplier; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::finish_motion(r, entry)?;
        r.action.current_attack_skill = 26;
        b.wind.reset();
        r.set_skill_gauge((!release).then_some(length), true);
        b.visuals.wind(r, &mut self.effects, release, diameter)?;
        if release {
            if IsMyControlObject(r) {
                super::super::cast::start_release_cool_time(r, env, 26)?;
                super::super::cast::count_release(r, &mut self.usage, 26)?;
            }
            self.send_blessing_list(26, 0, diameter / 2)?;
        }
        Ok(())
    }

    /// 76A2D8 动画结束请求出手。764BB8 的第 10 帧开启守护，76A38E 只在守护已开始后允许跳跃结束。
    pub(crate) fn advance_blessings(&mut self, jump: bool) -> Result<()> {
        let r = &mut self.runtime;
        let Some(b) = &mut self.blessings else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        b.visuals
            .advance_soul(r, &mut self.effects, &mut self.particles)?;
        let state = CharacterState::for_job(PriestState::HealWind);
        if GetState(&r.action) != state || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full || b.wind.ending
        {
            return Ok(());
        }
        let Some(motion) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if r.action.first_state_argument == Some(0) {
            if IsMyControlObject(r) && motion.finished {
                AddSetStatePacketActiveObject(&mut r.queue, state, vec![1], 1, true);
            }
        } else if b.wind.expires.is_none() && GetCurrentFrameIndex(&motion) >= 10 {
            let s = &r.skills.skills[&26];
            let diameter = GetIntData(s, 1, Some(&mut self.skill_environment.modifier));
            let duration = GetLevelData(s, 4, s.level, Some(&mut self.skill_environment.modifier));
            b.wind.expires = Some(now.wrapping_add(duration));
            b.visuals.guard(r, &mut self.effects, diameter)?;
            if IsMyControlObject(r) {
                self.send_blessing_list(26, 1, diameter / 2)?;
            }
        } else if IsMyControlObject(r)
            && b.wind
                .expires
                .is_some_and(|end| jump || now.wrapping_sub(end) >= 0)
        {
            b.wind.ending = true;
            self.send_blessing_list(26, 2, 0)?;
            AddSetStatePacketActiveObject(
                &mut self.runtime.queue,
                CharacterState::Standing,
                vec![],
                0,
                true,
            );
        }
        Ok(())
    }
}
