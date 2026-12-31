//! 6EC9B0 的 42、53、54。05 只携带阶段参数，重入不经第二次技能使用。
use crate::character::movement_control::RateSource;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttacknUpForce};
use crate::global::motion::SetZVelocityByHeight;
use crate::global::object::{GetDirection, GetState, GetZPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::FighterState as State;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, ActionMotion, CommonActionState},
        actions::{CommonActionControl, CommonCommandMatches},
        motion_player::AttackSelection,
        movement::MovementDirection as Direction,
        runtime::{CharacterRuntime, DefenseEvent},
        skill_control::PlayerSkillInput,
        state::{CharacterState, GravityMode, PauseKind},
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectWorld, WorldAnimation},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
#[path = "../beat/mod.rs"]
mod beat;
#[path = "../dance/mod.rs"]
mod dance;
mod peer;
#[cfg(test)]
#[path = "combo_test.rs"]
mod tests;

use crate::jobs::constants::fighter::DANCE;
pub(in crate::jobs) use crate::jobs::constants::fighter::BEAT;
use crate::jobs::constants::fighter::RISING;
crate::character::state::numeric_substate!(RisingPhase, Start, {
    Start = 0,
    Uppercut = 1
});

const RISING_LAYERS: [&str; 3] = [
    "character/fighter/effect/animation/risingupper/move.ani",
    "character/fighter/effect/animation/risingupper/dodge1.ani",
    "character/fighter/effect/animation/risingupper/dodge2.ani",
];

pub(in crate::jobs) struct StrikerCombo {
    dance: dance::Dance,
    beat: beat::Beat,
    rising_attacks: [u32; 2],
    rising_layers: usize,
    dust: [EffectClip; 3],
    upper: Option<IntervalTimer>,
    independent: Vec<WorldAnimation>,
}

/// 6F2C95 等处缓存同一角色的实例，层号由各自的 +104 调用给出。
fn layers(
    pvf: &Archive,
    effects: &mut Vec<EffectAnimation>,
    now: i32,
    first: usize,
    paths: &[&'static str],
    levels: &[i32],
) -> Result<usize> {
    ensure!(paths.len() == levels.len(), "unpaired animation layer");
    let start = super::strikes::layers(pvf, effects, paths, now, first)?;
    for (fx, &level) in effects[first + start..].iter_mut().zip(levels) {
        fx.layer = level;
    }
    Ok(start)
}

/// 6F1FDF 等处使用 +1E28 状态时钟。暂停期间该时钟不增加。
fn elapsed(r: &CharacterRuntime) -> i32 {
    crate::character::charge::ChargeTime::elapsed(&r.resources)
}

/// 6EB165 等阶段通知不再次扣除道具和 MP。
fn next(r: &mut CharacterRuntime, args: Vec<i32>, priority: i32) {
    if IsMyControlObject(r) {
        AddSetStatePacketActiveObject(&mut r.queue, GetState(&r.action), args, priority, true);
    }
}

/// 6EB407 结束时由控制者通过公共优先级零通知待机。
fn finish(r: &mut CharacterRuntime) {
    if IsMyControlObject(r) {
        AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
    }
}

impl StrikerCombo {
    /// 6F1DD4、6F3083 和 6F36A3 取得 CHR 的攻击槽。主体与武器共享动作下标。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        first: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        for i in 56..=61 {
            r.resources.motions.load_extra(pvf, i, now)?;
        }
        let mut atk = |i| {
            r.resources
                .load_attack(pvf, AttackSelection::Extra(i))?
                .context("missing striker attack")
        };
        Ok(Self {
            dance: dance::Dance::load(pvf, effects, first, now, atk(19)?)?,
            beat: beat::Beat::load(pvf, effects, first, now, [atk(26)?, atk(27)?])?,
            rising_attacks: [atk(28)?, atk(29)?],
            rising_layers: layers(pvf, effects, now, first, &RISING_LAYERS, &[1, 2, 2])?,
            dust: [
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/risingupper/dust-2.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/risingupper/risingupperdustleft.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/risingupper/risingupperdustright.ani",
                )?,
            ],
            upper: None,
            independent: Vec::new(),
        })
    }

    /// 6DC6E7 的 +3750 为零时仍在冲刺，升空后关闭柔化来源。
    pub(in crate::jobs) fn rising_start(&self) -> bool {
        self.upper.is_none()
    }

    /// 6ED87B 在 53 内只撤踢击和脚尘。第三段的 +3714..371C 转身层随末拳继续播放。
    pub(super) fn keeping_turn(&self, state: CharacterState) -> bool {
        state.job::<State>() == Some(State::RandomKick) && self.beat.phase == beat::KickPhase::FollowThrough
    }

    /// 限定格斗家的三个状态分支。
    pub(super) fn handles(state: CharacterState) -> bool {
        matches!(
            state.job::<State>(),
            Some(State::LightningDance | State::RandomKick | State::RisingUpper)
        )
    }

    /// 6EB042、6EB271、6EC6C8 的顺序。53 内匹配只记录连按，首次发动单独走 +78C。
    pub(super) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        q: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if c.state.job::<State>() == Some(State::RandomKick) {
            return Ok(false);
        }
        let ground = matches!(c.state, CharacterState::Standing | CharacterState::Running);
        if ground
            && basic::request_skill(
                input,
                q,
                BEAT,
                CharacterState::for_job(State::RandomKick),
                &[beat::KickPhase::Start.native_code()],
            )?
        {
            return Ok(true);
        }
        if !ground && !super::striker_status::shift_state(c.state) {
            return Ok(false);
        }
        if basic::request_skill(
            input,
            q,
            RISING,
            CharacterState::for_job(State::RisingUpper),
            &[RisingPhase::Start.native_code()],
        )? {
            return Ok(true);
        }
        basic::request_skill(
            input,
            q,
            DANCE,
            CharacterState::for_job(State::LightningDance),
            &[dance::INITIAL_KICK],
        )
    }

    /// 只接受实际入口的向量形状。先读取旧动作，再安装新主体。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        quality: usize,
    ) -> Result<()> {
        match req.state.job::<State>() {
            Some(State::LightningDance) => self.dance.enter(r, req, m, fx, &mut self.independent),
            Some(State::RandomKick) => {
                self.beat
                    .enter(r, req, m, fx, quality, &mut self.independent)
            }
            Some(State::RisingUpper) => self.rising(r, req, m, fx),
            _ => anyhow::bail!("unexpected striker phase"),
        }
    }

    /// 6F34B0..6F3A10。AD6F00(4) 在换到动作 61 之前，按当前动作已安装的速率计时。
    fn rising(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let &[raw] = req.arguments.as_slice() else {
            anyhow::bail!("invalid RisingUpper phase");
        };
        let phase = RisingPhase::from_native(raw);
        ensure!(
            phase == RisingPhase::Start
                || phase == RisingPhase::Uppercut && GetState(&r.action) == req.state && self.rising_start(),
            "invalid RisingUpper phase"
        );
        let motion = raw as usize;
        let skill = GetSkill(&r.skills, RISING)
            .filter(|s| s.level > 0)
            .context("missing RisingUpper")?;
        let rate = (f64::from(GetLevelData(skill, 3, skill.level, Some(m))) * f64::from(0.01_f32)
            + 1.) as f32;
        let speed = GetIntData(skill, 0, Some(m));
        let accel = GetIntData(skill, 1, Some(m));
        let height = GetIntData(skill, 2, Some(m));
        let hits = GetIntData(skill, 3, Some(m));
        ensure!(hits > 0, "invalid RisingUpper hit count");
        let percent = GetAttackBonusRate(skill, 1, Some(m));
        let lift = GetLevelData(skill, 2, skill.level, Some(m));
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])?;
        r.movement.SetStaticSpeedInfo([RateSource::Attack as i32; 2],
            [1000; 2],
            [rate; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        self.upper = if phase == RisingPhase::Uppercut {
            let duration = r
                .resources
                .motions
                .body_frame_time(ActionMotion::Extra, 60, 4)?;
            Some(IntervalTimer::new(duration / hits, hits - 1, false, false))
        } else {
            None
        };
        basic::begin_motion(r, 60 + motion, self.rising_attacks[motion])?;
        r.resources
            .motions
            .change_speed(r.resources.animation_percent, r.resources.now_ms)?;
        let mut layer = self.rising_layers;
        if phase == RisingPhase::Start {
            r.resources.play("FT_RISING_KNUCKLE_DASH");
            basic::decelerate(r, 0, speed, accel)?;
        } else {
            r.resources.play("FT_RISING_KNUCKLE_ATTACK");
            r.resources.play("YELLOWD_ATK");
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, percent.wrapping_sub(100));
            SetCurrentAttacknUpForce(&mut r.resources.motions.attack, lift);
            r.action.SetZAccel(
                GravityMode::Explicit,
                -1500,
                &mut r.physics,
                &mut r.resources,
            )?;
            SetZVelocityByHeight(&mut r.physics, height)?;
            layer += 2;
        }
        basic::finish_motion(r, req)?;
        fx.attach_melee_range(r, 1., [0; 2], layer..layer + 2 - motion)?;
        let [x, y, _] = r.position();
        for dust in &self.dust[motion..1 + 2 * motion] {
            self.independent.push(dust.CreateDrawOnlyObject(
                r.resources.now_ms,
                [x, y, 0],
                GetDirection(&r.resources) == Direction::Right,
            )?);
        }
        Ok(())
    }

    /// 6E4720 先更新两端命中表，6EB340 仅控制者在第 4 帧落地时请求待机。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        _commands: CommonCommandMatches,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        match GetState(&r.action).job::<State>() {
            Some(State::RisingUpper) => {
                if let Some(timer) = &mut self.upper {
                    if timer.isOnEvent(elapsed(r)) {
                        r.resources.motions.hit_history.reset_for_attack();
                    }
                    if GetCurrentFrameIndex(&body) == 4 && GetZPos(r) <= 0 {
                        finish(r);
                    }
                } else if body.finished {
                    next(r, vec![RisingPhase::Uppercut.native_code()], 1);
                }
            }
            Some(State::RandomKick) => self.beat.advance(r, fx, m)?,
            _ => {}
        }
        Ok(())
    }

    /// 6DFA78 只在末拳非 STUCK 时消耗耐久，6E0FC7 的闪电之舞回调无此分支。
    pub(super) fn hit(
        &mut self,
        r: &mut CharacterRuntime,
        _fx: &mut PlayerEffects,
        stuck: bool,
    ) -> Result<()> {
        let id = match GetState(&r.action).job::<State>() {
            Some(State::RandomKick) if self.beat.phase == beat::KickPhase::Punch && !stuck => BEAT,
            Some(State::LightningDance) => DANCE,
            _ => return Ok(()),
        };
        if let Some(s) = GetSkill(&r.skills, id)
            && let Some(rate) = s.data.durability_decrease_rate
        {
            r.skill_wear(rate, s.data.weapon_effect_type);
        }
        Ok(())
    }

    /// 6ED6B9、6ED864、6ED8EB。状态内重入保留计数与独立图形，退出撤销角色绑定。
    pub(super) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        state: CharacterState,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if state != GetState(&r.action) {
            match GetState(&r.action).job::<State>() {
                Some(State::LightningDance) => {
                    self.dance
                        .leave(r, state, modifier, &mut self.independent)?
                }
                Some(State::RandomKick) => self.beat.leave(fx),
                Some(State::RisingUpper) => self.upper = None,
                _ => {}
            }
        }
        Ok(())
    }

    /// 51F090 创建的图形进入公共场景，由原动画时钟自然回收，不随下次换动作清空。
    pub(in crate::jobs) fn drain(&mut self, world: &mut ObjectWorld) {
        world.effects.append(&mut self.independent);
    }
}
