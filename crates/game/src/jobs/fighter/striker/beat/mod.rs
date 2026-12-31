//! 6E413D 连打采样、1A 的两项无符号短整数与五阶段动作。
use crate::character::movement_control::RateSource;
use crate::global::attack::{GetAttackInfoHitDelayRateDamager, SetAttackInfoHitDelayRateDamager};
use crate::global::animation::{
    CurrentAnimationProc, GetAnimationFrameIndex, GetCurrentFrameIndex, GetCustomAni,
    SetAnimationCurrentTimeByFrame,
};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::input::IsEnterCommand;
use crate::global::motion::{GetUniformVelocity, SetZVelocity};
use crate::global::object::{GetDirection, GetObjectTime, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetSkill};
use super::*;
use crate::character::{
    action_effects::{FlashScreen, FrameAfterimageParameters},
    movement::MovementAxisParameters,
    movement_control::MovementAxisControl,
    repeat_input::RepeatInput,
};
use dnf_protocol::peer::SkillEffectPacket;

const PATHS: [&str; 7] = [
    "character/fighter/effect/animation/randomkick/kick.ani",
    "character/fighter/effect/animation/randomkick/turn.ani",
    "character/fighter/effect/animation/randomkick/spin-punch1.ani",
    "character/fighter/effect/animation/randomkick/spin-punch2.ani",
    "character/fighter/effect/animation/randomkick/kick_dust_foot.ani",
    "character/fighter/effect/animation/randomkick/kick_dust_foot_left.ani",
    "character/fighter/effect/animation/randomkick/randomkickpunch.ani",
];

crate::character::state::numeric_substate!(KickPhase, Start, {
    Start = 0,
    Kick = 1,
    Turn = 2,
    FollowThrough = 3,
    Punch = 4
});

/// 6E471B 末拳附层触发后，在其第一帧和第二帧各闪屏一次。
#[derive(Clone, Copy, PartialEq, Eq)]
enum PunchEffect {
    Inactive,
    Pending,
    FirstFlash,
    SecondFlash,
}

pub(super) struct Beat {
    attacks: [u32; 2],
    base: usize,
    dust: [EffectClip; 2],
    pub(super) phase: KickPhase,
    follow: bool,
    count: i32,
    limit: i32,
    punch: PunchEffect,
    repeat: RepeatInput,
    timer: IntervalTimer,
    pub(super) packet: Option<SkillEffectPacket<4>>,
}

/// 43F720 以 BC7400 插值，C5C294 向零截断。
fn mix(lo: i32, hi: i32, n: i32, total: i32) -> i32 {
    GetUniformVelocity(lo as f32, hi as f32, n, total)
}

impl Beat {
    /// 6F2CA3..6F2E8F 按原字段顺序缓存七层，FE8038 另外两条独立图形。
    pub(super) fn load(
        pvf: &Archive,
        effects: &mut Vec<EffectAnimation>,
        first: usize,
        now: i32,
        attacks: [u32; 2],
    ) -> Result<Self> {
        Ok(Self {
            attacks,
            base: layers(pvf, effects, now, first, &PATHS, &[1, 4, 5, 6, 2, 6, 1])?,
            dust: [
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/randomkick/kick_dust_turn.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/randomkick/kick_dust_foot_right.ani",
                )?,
            ],
            phase: KickPhase::Start,
            follow: false,
            count: 0,
            limit: 0,
            punch: PunchEffect::Inactive,
            repeat: RepeatInput::default(),
            timer: IntervalTimer::new(200, -1, false, false),
            packet: None,
        })
    }

    /// 6FB650 以角色 +20 时钟保存本帧的攻击键或原技能键，二者同时按下只记一次。
    pub(super) fn press(&mut self, now: i32) {
        self.repeat.press(now);
    }

    /// 6F2C3E 中第二个参数存在才更新 +370C。第三阶段不重启动作，末拳沿用第二阶段安装的 ATK。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        mut req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        quality: usize,
        world: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        let Some((&raw, args)) = req.arguments.split_first() else {
            anyhow::bail!("invalid RandomKick phase");
        };
        let phase = KickPhase::from_native(raw);
        match (phase, args) {
            (KickPhase::Start, []) => {}
            (KickPhase::Kick, []) if self.phase == KickPhase::Start => {}
            (KickPhase::Turn, [] | [1]) if self.phase == KickPhase::Kick => {}
            (KickPhase::FollowThrough, [1]) if self.phase == KickPhase::Turn => {}
            (KickPhase::Punch, []) if self.phase == KickPhase::FollowThrough => {}
            _ => anyhow::bail!("invalid RandomKick phase"),
        }
        ensure!(
            phase == KickPhase::Start || r.action.state == req.state,
            "RandomKick sequence without start"
        );
        let s = GetSkill(&r.skills, BEAT)
            .filter(|s| s.level > 0)
            .context("missing RandomKick")?;
        let min = GetIntData(s, 2, Some(m));
        let max = GetIntData(s, 3, Some(m));
        let scale = (f64::from(GetIntData(s, 10, Some(m))) * f64::from(0.001_f32)) as f32;
        ensure!(min > 0 && max >= min, "invalid RandomKick limit");
        let damage = match phase {
            KickPhase::Kick => GetAttackBonusRate(s, 0, Some(m)).wrapping_sub(100),
            KickPhase::Turn => mix(
                GetAttackBonusRate(s, 1, Some(m)).wrapping_sub(100),
                GetAttackBonusRate(s, 2, Some(m)).wrapping_sub(100),
                self.count,
                max,
            ),
            _ => 0,
        };
        self.phase = phase;
        self.follow = req.arguments.get(1) == Some(&1);
        if phase == KickPhase::Start {
            self.repeat.reset(GetObjectTime(r));
            self.limit = min;
            self.count = 0;
            self.packet = None;
            self.punch = PunchEffect::Inactive;
            r.resources.play("FT_BEAT_DRIVE");
            basic::begin_extra(r, 56, None)?;
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            if quality > 1 {
                fx.frame_afterimages = Some(crate::global::animation::SetParameterOcularSpectrum(FrameAfterimageParameters {
                    duration: 400,
                    interval: 160,
                    rgb_ms: 300,
                    colors: [[0, 150, 255, 255], [0, 0, 150, 0]],
                }));
            }
        } else if phase == KickPhase::Kick {
            basic::begin_motion(r, 57, self.attacks[0])?;
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, damage);
            let attack = &mut r.resources.motions.attack;
            let hit_rate = GetAttackInfoHitDelayRateDamager(attack) * scale;
            SetAttackInfoHitDelayRateDamager(attack, hit_rate);
            SetZVelocity(&mut r.physics, 0.)?;
            self.timer.resetInstant(0);
        } else if phase == KickPhase::Turn {
            r.resources.play("CHASERP_SWING");
            r.resources.play("FT_BEAT_DRIVE_SPIN");
            basic::begin_motion(r, 58, self.attacks[1])?;
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, damage);
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            for dust in self.dust.iter().take(quality) {
                world.push(dust.CreateDrawOnlyObject(
                    r.resources.now_ms,
                    r.position(),
                    GetDirection(&r.resources) == Direction::Right,
                )?);
            }
            if let Some(frames) = &mut fx.frame_afterimages {
                frames.endCreateSpectrum();
            }
        } else {
            r.character
                .begin_common_entry(GetState(&r.action), &mut r.resources);
            r.action.begin_common_entry(&mut r.resources);
            if phase == KickPhase::FollowThrough {
                req.reset_body_motion = false;
            } else {
                let body =
                    GetCustomAni(&r.resources.motions, 59).context("missing RandomKick punch")?;
                r.resources.motions.setCurrentAnimation(Some(body))?;
                r.resources.play("H_COUNTER");
                self.punch = PunchEffect::Pending;
            }
        }
        r.movement
            .SetStaticSpeedInfo([RateSource::Attack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::finish_motion(r, req)?;
        let i = self.base;
        match phase {
            KickPhase::Kick => {
                fx.attach_melee_range(r, 1., [0; 2], i..i + 1)?;
                if quality > 0 {
                    fx.attach_melee_range(r, 1., [0; 2], i + 4..i + 5)?;
                }
            }
            KickPhase::FollowThrough => {
                fx.attach_melee_range(r, 1., [0; 2], i + 1..i + 4)?;
                let frame = r
                    .resources
                    .motions
                    .motion_snapshot()
                    .map_or(0, |b| GetCurrentFrameIndex(&b).max(0));
                for n in i + 1..i + 4 {
                    if let Some(layer) = fx.melee_layer_mut(n) {
                        SetAnimationCurrentTimeByFrame(
                            &mut layer.animation,
                            frame,
                            r.resources.now_ms,
                        )?;
                    }
                }
            }
            KickPhase::Punch if quality > 0 => fx.attach_melee_range(r, 1., [0; 2], i + 5..i + 6)?,
            _ => {}
        }
        Ok(())
    }

    /// 6E23B1..6E241C 用相同速度调整当前主体和 +3710 起的四个缓存。
    pub(super) fn update_rate(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        speed: i32,
        limit: i32,
    ) -> Result<()> {
        self.limit = limit;
        let now = r.resources.now_ms;
        r.resources.motions.change_speed(speed as f32, now)?;
        for index in self.base..self.base + 4 {
            let layer = fx
                .melee_layer_mut(index)
                .context("missing RandomKick layer")?;
            layer.animation.setSpeedRate(speed as f32, now)?;
        }
        Ok(())
    }

    /// 6E41AE..6E43EC 只在控制端查询方向键，+3704 与主体速率按 200ms 周期广播。
    fn kicking(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
        follow: bool,
    ) -> Result<()> {
        if self.count >= self.limit {
            next(r, vec![KickPhase::Turn.native_code()], 1);
            return Ok(());
        }
        if IsMyControlObject(r) {
            let s = &r.skills.skills[&BEAT];
            let mut col = |i| GetIntData(s, i, Some(m));
            let [x, y] = r.resources.input_directions;
            let cols = [
                if x == GetDirection(&r.resources) {
                    Some(6)
                } else if x == Direction::Stopped {
                    Some(4)
                } else {
                    None
                },
                (y != Direction::Stopped).then_some(8),
            ];
            for (axis, index) in cols.into_iter().enumerate() {
                let [speed, acceleration] = index.map_or([0, 0], |i| [col(i), col(i + 1)]);
                r.movement.SetStaticMoveInfo(
                    axis,
                    MovementAxisControl {
                        parameters: MovementAxisParameters {
                            straight_speed: speed,
                            diagonal_speed: speed,
                            acceleration,
                        },
                        accept_direction_input: false,
                        stop_at_zero_velocity: true,
                    },
                    &mut r.physics,
                )?;
            }
            let period = col(0) * 1000;
            let max_speed = col(1);
            let min = col(2);
            let max = col(3);
            basic::directions(r, [GetDirection(&r.resources), y])?;
            if self.timer.isOnEvent(elapsed(r)) {
                let n = self.repeat.integer(GetObjectTime(r), 1000.);
                let speed = mix(100, max_speed, n, period);
                let limit = mix(min, max, n, period);
                self.update_rate(r, fx, speed, limit)?;
                if let Some(identity) = r.network_identity {
                    let [a, b] = (speed as u16).to_le_bytes();
                    let [c, d] = (limit as u16).to_le_bytes();
                    self.packet = Some(SkillEffectPacket {
                        identity,
                        skill: BEAT as u8,
                        data: [a, b, c, d],
                    });
                }
            }
            if follow {
                next(r, vec![KickPhase::Turn.native_code(), 1], 1);
            }
        }
        if r.resources
            .motions
            .motion_snapshot()
            .is_some_and(|b| b.finished)
        {
            self.count += 1;
            r.resources.motions.seek_frame(0, r.resources.now_ms)?;
            CurrentAnimationProc(&mut r.resources.motions, r.resources.now_ms)?;
            r.resources.play("R_LIGHTNING_DANCE");
            if self.count < self.limit {
                r.resources.motions.hit_history.reset_for_attack();
            }
        }
        Ok(())
    }

    /// 6E44B4..6E471B 只在转身未结束时接受追加拳。6EB10E..6EB245 控制者推进阶段。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let body = r
            .resources
            .motions
            .motion_snapshot()
            .context("RandomKick without body")?;
        let follow = IsMyControlObject(r) && IsEnterCommand(&r.checker.commands[r.bindings.skill]);
        match self.phase {
            KickPhase::Start if body.finished => next(r, vec![KickPhase::Kick.native_code()], 1),
            KickPhase::Kick => self.kicking(r, fx, m, follow)?,
            KickPhase::Turn if !body.finished && (self.follow || follow) => next(r, vec![KickPhase::FollowThrough.native_code(), 1], 1),
            KickPhase::Turn if body.finished && !self.follow => finish(r),
            KickPhase::FollowThrough if body.finished => next(r, vec![KickPhase::Punch.native_code()], 1),
            KickPhase::Punch => {
                let i = self.base + 6;
                if self.punch == PunchEffect::Pending && GetCurrentFrameIndex(&body) >= 2 {
                    r.resources.play("FT_BEAT_DRIVE_FIN");
                    fx.attach_melee_range(r, 1., [60, -65], i..i + 1)?;
                    self.punch = PunchEffect::FirstFlash;
                } else if matches!(self.punch, PunchEffect::FirstFlash | PunchEffect::SecondFlash)
                    && fx
                        .melee_layer_mut(i)
                        .and_then(|l| GetAnimationFrameIndex(&l.animation))
                        .is_some_and(|f| f >= if self.punch == PunchEffect::FirstFlash { 1 } else { 2 })
                {
                    // 6E46A1 只对本机玩家操作镜头。玩家和 APC 共用 0111 网络号。
                    if IsMyControlObject(r) && m.ai.is_none() {
                        fx.zoom(
                            r.resources.now_ms,
                            if self.punch == PunchEffect::FirstFlash { 1.2 } else { 1.05 },
                            30,
                            0,
                            [-1; 3],
                            [true; 3],
                        );
                    }
                    crate::global::effects::addFlashScreen(&mut fx.flashes, FlashScreen {
                        origin: r.position(),
                        start: r.resources.now_ms,
                        spans: [0, 0, if self.punch == PunchEffect::FirstFlash { 20 } else { 120 }],
                        rgba: [0, 0, 0, 200],
                        effect: 0,
                        layer: dnf_pvf::town::Layer::Normal,
                    });
                    self.punch = if self.punch == PunchEffect::FirstFlash {
                        PunchEffect::SecondFlash
                    } else {
                        PunchEffect::Inactive
                    };
                }
                if body.finished {
                    finish(r);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 6ED864 撤销残影采样及阶段标志，已登记的独立图形继续播放。
    pub(super) fn leave(&mut self, fx: &mut PlayerEffects) {
        if let Some(frames) = &mut fx.frame_afterimages {
            frames.endCreateSpectrum();
        }
        self.phase = KickPhase::Start;
        self.repeat = RepeatInput::default();
        self.packet = None;
        self.follow = false;
    }
}
