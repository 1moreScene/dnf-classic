//! 幻影化身、双重幻影与天谴飓风。角色施法、延时绘制和被动对象分开计时。
use crate::character::movement_control::RateSource;
use crate::global::animation::{
    GetAnimationFrameIndex, GetCurrentAnimation, GetCurrentFrameIndex, GetCustomAni,
    GetFrameStartTime, ProcAnimation, SetAnimationFrameIndex,
};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::super::PriestState;
use crate::{
    animation::CNRDAnimation,
    attack::AttackInfo,
    character::{
        StateRequestQueue,
        action_effects::Afterimage,
        action_entry::{
            ActionEntryEnvironment, ActionEntryRequest, CommonActionState,
        },
        actions::CommonActionControl,
        casting::Casting,
        motion_player::{AttackSelection, BodyMotion},
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::ActionOutput,
        skill_control::PlayerSkillControl,
        state::{CastingPhase, CharacterState, PauseKind},
    },
    collision::CollisionBox,
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    particle_scene::{GraphicSource, ParticleScene},
    passive_object::{
        EffectClip, ObjectDefinition, ObjectWorld,
        priest_monk::{CORKSCREW, HURRICANE, HurricaneResources, SHADOW, ShadowHit},
    },
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};
use dnf_pvf::Archive;
use std::{collections::VecDeque, sync::Arc};

const BOXER: i32 = 35;
const DOUBLE: i32 = 36;
const STORM: i32 = 37;
const BODY: &str = "character/priest/effect/animation/shadowboxer/body.ani";

struct Wind {
    attack: u32,
    definition: Arc<ObjectDefinition>,
    clips: Arc<HurricaneResources>,
    frame: i32,
    offset: i32,
    emitted: bool,
    sounded: bool,
}

struct PursuitSource {
    hit: Arc<ObjectDefinition>,
    max_distance: i32,
    pending: VecDeque<Pending>,
}

struct Shadow {
    pursuit: PursuitSource,
    base: usize,
    delay: u16,
    body: EffectClip,
    end: EffectClip,
    particles: Arc<GraphicSource>,
    release: [EffectClip; 2],
    live: Option<CNShadowBoxer>,
}

struct Pending {
    hit: ShadowHit,
    attack: AttackInfo,
    target: [i32; 3],
}

struct CNShadowBoxer {
    start: i32,
    duration: i32,
    strikes: Vec<(i32, i16)>,
    react: bool,
    ending: bool,
    opening: Option<(BodyMotion, CNRDAnimation, bool)>,
    frames: VecDeque<Afterimage>,
    body: CNRDAnimation,
}

#[derive(Default)]
pub(in crate::jobs) struct Apparition {
    extra: Option<PursuitSource>,
    shadow: Option<Shadow>,
    wind: Option<Wind>,
}

/// 768506 使用本职业状态 34。
fn state() -> CharacterState {
    CharacterState::for_job(PriestState::HurricaneOfJudgement)
}

/// 7684D0。飓风用地面及干涸之泉入口，幻影化身由 cast::process 按 FE8650 顺序启动。
pub(in crate::jobs) fn process(
    control: &CommonActionControl,
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    let ground =
        basic::ground_skill_allowed(control) && control.state != CharacterState::NormalAttack;
    if ground || super::awakening::can_cancel(control, input, STORM) {
        return basic::request_skill(input, queue, STORM, state(), &[]);
    }
    Ok(false)
}

/// 7762D1。出手只识别相同技能留下的上一段，不接收其他职业投掷的后半段。
pub(in crate::jobs) fn handles(r: &CharacterRuntime, e: &ActionEntryRequest) -> bool {
    e.state == state()
        || (e.state == CharacterState::Casting
            && match e.arguments.as_slice() {
                [0, 0, BOXER, ..] => true,
                [1] => r
                    .casting
                    .is_some_and(|c| c.skill == BOXER && c.item_style == 0),
                _ => false,
            })
}

/// 4FA3A0 把角色网络标识作为直接父对象，控制席负责稍后分配物件编号。
fn packet(
    r: &CharacterRuntime,
    index: u16,
    parameter: i32,
    offset: i32,
) -> StationaryObjectPacket<0> {
    let right = GetDirection(&r.resources) == MovementDirection::Right;
    let mut pos = r.position();
    pos[0] += if right { offset } else { -offset };
    StationaryObjectPacket {
        index,
        parameter,
        owner: r.network_identity,
        identity: [0; 2],
        position: pos.map(|i| i as i16),
        direction: if index == SHADOW {
            ObjectDirection::Neutral
        } else {
            right.into()
        },
        data: [],
    }
}

impl Apparition {
    /// 技能表可重复装配，16、35 与 37 按需装入，不重复附加或重建已生效的状态。
    pub(in crate::jobs) fn load(
        slot: &mut Option<Self>,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let learned = |id| r.skills.skills.contains_key(&id);
        let (boxer, wind) = (learned(BOXER), learned(STORM));
        if !boxer && !wind && !learned(16) {
            return Ok(());
        }
        let this = slot.get_or_insert_with(Self::default);
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?;
        let now = r.resources.now_ms;
        if learned(16) && this.extra.is_none() {
            this.extra = Some(PursuitSource::load(a, &sd, CORKSCREW)?);
        }
        if boxer && this.shadow.is_none() {
            Casting::load_pair(a, r, 3)?;
            r.resources.motions.load_extra(a, 3, now)?;
            let base = fx.animations.len();
            for (path, layer) in [
                (
                    "character/priest/effect/animation/shadowboxer/start_01.ani",
                    2,
                ),
                (
                    "character/priest/effect/animation/shadowboxer/start_02.ani",
                    1,
                ),
                (
                    "character/priest/effect/animation/shadowboxer/start_03.ani",
                    0,
                ),
                (
                    "character/priest/effect/animation/shadowboxer/end_01.ani",
                    1,
                ),
            ] {
                let animation = EffectClip::load(a, path)?.start(now)?;
                fx.animations.push(EffectAnimation {
                    variation: None,
                    ground: false,
                    alpha: None,
                    layer,
                    path: path.into(),
                    animation,
                    attached: false,
                    offset: [0; 2],
                    scale: 1.,
                });
            }
            this.shadow = Some(Shadow {
                base,
                delay: sd.int("sb shadow delay")?.try_into()?,
                pursuit: PursuitSource::load(a, &sd, SHADOW)?,
                body: EffectClip::load(a, BODY)?,
                end: EffectClip::load(a, "character/priest/effect/animation/shadowboxer/end.ani")?,
                particles: crate::global::particle::CreateParticleCreater(
                    a,
                    "character/priest/effect/particle/shadowboxer.ptl",
                )?,
                release: [
                    EffectClip::load(
                        a,
                        "character/priest/effect/animation/shadowboxer/end_02.ani",
                    )?,
                    EffectClip::load(
                        a,
                        "character/priest/effect/animation/shadowboxer/end_03.ani",
                    )?,
                ],
                live: None,
            });
        }
        if wind && this.wind.is_none() {
            r.resources.motions.load_extra(a, 22, now)?;
            this.wind = Some(Wind {
                attack: r
                    .resources
                    .load_attack(a, AttackSelection::Extra(19))?
                    .context("missing hurricane ATK")?,
                definition: Arc::new(ObjectDefinition::load(a, HURRICANE.into())?),
                clips: HurricaneResources::load(a, &sd)?,
                frame: sd.int("hoj create frame index")?,
                offset: sd.int("hoj create x offset")?,
                emitted: false,
                sounded: false,
            });
        }
        Ok(())
    }

    /// 76EE52 安装主体攻击，升空和推力保留原 ATK。幻影释放走公共投掷动作。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if e.state == state() {
            ensure!(e.arguments.is_empty(), "invalid hurricane arguments");
            let wind = self.wind.as_mut().context("missing hurricane resources")?;
            let s = GetSkill(&r.skills, STORM)
                .filter(|s| s.level > 0)
                .context("unlearned hurricane")?;
            let rate = GetAttackBonusRate(s, 0, Some(&mut env.modifier));
            basic::begin_motion(r, 22, wind.attack)?;
            r.action.current_attack_skill = STORM;
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            r.movement
                .SetStaticSpeedInfo([RateSource::Attack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
            basic::directions(r, [MovementDirection::Stopped; 2])?;
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, rate.wrapping_sub(100));
            wind.sounded = false;
            wind.emitted = false;
            r.resources.play("PR_HURRICANE");
            basic::finish_motion(r, e)
        } else {
            let shadow = self.shadow.as_mut().context("missing shadow resources")?;
            let s = GetSkill(&r.skills, BOXER)
                .filter(|s| s.level > 0)
                .context("unlearned shadow boxer")?;
            ensure!(
                !r.resources.motions.isCarryWeapon()
                    && (e.arguments == [1]
                        || e.arguments
                            == Casting::arguments(
                                BOXER,
                                crate::global::skill::GetCastTime(s, env),
                                crate::global::skill::GetIntData(s, 1, Some(env)),
                                3
                            )),
                "invalid shadow cast"
            );
            let cast = Casting::enter_with_rate(r, e, 4, 3)?;
            if cast.phase == CastingPhase::Preparing {
                PlayerEffects::start(
                    &mut fx.animations[shadow.base..shadow.base + 3],
                    r,
                    1.,
                    0,
                    [0; 2],
                )?;
                r.resources.play("PR_SBOXER");
            } else {
                // 76BAB5 在出手前卸掉准备阶段的三个独立 +104 层。
                for layer in &mut fx.animations[shadow.base..shadow.base + 3] {
                    layer.attached = false;
                }
                PlayerEffects::start(
                    &mut fx.animations[shadow.base + 3..shadow.base + 4],
                    r,
                    1.,
                    0,
                    [0; 2],
                )?;
                shadow.begin(r, &mut env.modifier, w)?;
            }
            Ok(())
        }
    }

    /// 763379 对实际帧号作不小于判断，角色控制权只限制 15 的创建，不抑制旁观端声音。
    pub(in crate::jobs) fn update(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        env: &mut PlayerSkillEnvironment,
        scene: &mut ParticleScene,
    ) -> Result<()> {
        if let Some(s) = &mut self.shadow {
            s.advance(r, fx, w, scene)?;
        }
        if GetState(&r.action) != state() || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let Some(frame) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let wind = self.wind.as_mut().context("missing hurricane")?;
        if GetCurrentFrameIndex(&frame) >= wind.frame && !wind.sounded {
            if IsMyControlObject(r) && !wind.emitted {
                let (damage, bytes) = Wind::data(r, &mut env.modifier)?;
                let p = packet(r, HURRICANE, damage, wind.offset);
                wind.spawn(w, p, bytes, r.resources.now_ms, true)?;
            }
            r.resources.play("GC_03");
            wind.sounded = true;
        }
        if frame.finished && IsMyControlObject(r) {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }

    /// 5E0BC0 的持有者分支，仅由已接触的主体回调调用。命中 13 与随后 15 之间允许切动作。
    pub(in crate::jobs) fn contact(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        target: [u16; 2],
        at: [i32; 3],
        bounds: CollisionBox,
    ) -> Result<()> {
        let Some(s) = &mut self.shadow else {
            return Ok(());
        };
        let Some(active) = &s.live else { return Ok(()) };
        let atk = crate::global::attack::GetCurrentAttackInfo(&r.resources.motions);
        if r.resources.motions.isCarryWeapon() || !r.common_skills.active(BOXER) || !atk.has_damage() {
            return Ok(());
        }
        let hit = ShadowHit {
            target,
            position: bounds.center(),
            strikes: active.strikes.clone(),
            delay: s.delay,
            react: active.react,
        };
        s.pursuit.queue(r, w, at, hit)
    }

    /// 75EEAD…75F20E。追击精通由本体命中次数决定是否触发，定点目标和延迟队列复用 6AEB00。
    pub(in crate::jobs) fn contact_extra(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        target: [u16; 2],
        at: [i32; 3],
        bounds: CollisionBox,
        strikes: Vec<(i32, i16)>,
        delay: u16,
        react: bool,
    ) -> Result<()> {
        let Some(s) = &mut self.extra else {
            return Ok(());
        };
        s.queue(
            r,
            w,
            at,
            ShadowHit {
                target,
                position: bounds.center(),
                strikes,
                delay,
                react,
            },
        )
    }

    /// 944F0D。由玩家或 APC 接收端先校验席位，本层核对归属、技能参数或已经抵达的主体命中。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        let header = StationaryObjectPacket {
            index: p.index,
            parameter: p.parameter,
            direction: p.direction,
            owner: p.owner,
            identity: p.identity,
            position: p.position,
            data: [],
        };
        self.receive_data(r, w, m, header, &p.data, now)
    }

    /// 15 附加区由预登记的各击数据逐字节比对，不把 SKL 的影子数当作固定报文长度。
    fn receive_data(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<0>,
        data: &[u8],
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r) || p.owner.is_none() || p.owner != r.network_identity {
            return Ok(false);
        }
        match p.index {
            HURRICANE => {
                let Some(wind) = &mut self.wind else {
                    return Ok(false);
                };
                if wind.emitted || GetState(&r.action) != state() || !p.direction.horizontal() {
                    return Ok(false);
                }
                let (damage, bytes) = Wind::data(r, m)?;
                if damage != p.parameter || bytes != data {
                    return Ok(false);
                }
                wind.spawn(w, p, bytes, now, false)?;
            }
            SHADOW | CORKSCREW => {
                let source = if p.index == SHADOW {
                    self.shadow.as_mut().map(|s| &mut s.pursuit)
                } else {
                    self.extra.as_mut()
                };
                let Some(s) = source else {
                    return Ok(false);
                };
                let Some(i) = s.pending.iter().position(|expected| {
                    p.parameter == expected.hit.strikes.len() as i32
                        && if p.index == SHADOW {
                            p.direction == ObjectDirection::Neutral
                        } else {
                            p.direction.horizontal()
                        }
                        && expected.hit.bytes() == data
                }) else {
                    return Ok(false);
                };
                let expected = s.pending.remove(i).unwrap();
                s.spawn(w, p, expected, now, false)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 76BAB5…76BAF3 的卸层在打断时同样执行，不需要等动画自然播放完。
    pub(in crate::jobs) fn detach_cast(&self, r: &CharacterRuntime, fx: &mut PlayerEffects) {
        if GetState(&r.action) == CharacterState::Casting
            && r.casting
                .is_some_and(|c| c.skill == BOXER && c.item_style == 0)
            && let Some(s) = &self.shadow
        {
            for a in &mut fx.animations[s.base..s.base + 4] {
                a.attached = false;
            }
        }
    }

    /// 55073D 普通房间不走 +35C，保留同一计时附加。旧地图的轨迹、被击者和投掷动作不能跨图。
    pub(in crate::jobs) fn leave_room(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> bool {
        if let Some(s) = &mut self.shadow {
            s.pursuit.pending.clear();
            if let Some(live) = &mut s.live {
                live.opening = None;
                live.frames.clear();
            }
        }
        if let Some(extra) = &mut self.extra {
            extra.pending.clear();
        }
        fx.shadow_boxers.clear();
        GetState(&r.action) == state()
            || (GetState(&r.action) == CharacterState::Casting
                && r.casting
                    .is_some_and(|c| c.skill == BOXER && c.item_style == 0))
    }

    /// 5E1791 在死亡、退出地下城和武器回到手中后停止幻影和循环音。
    pub(in crate::jobs) fn clear(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) {
        self.leave_room(r, fx);
        if let Some(s) = &mut self.shadow {
            s.stop(r, fx);
        }
    }
}

impl Wind {
    /// 76340E…7634B1。技能 37 的等级列分别用于本体、物件攻击值和物件寿命。
    fn data(r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<(i32, Vec<u8>)> {
        let s = GetSkill(&r.skills, STORM)
            .filter(|s| s.level > 0)
            .context("missing hurricane skill")?;
        let mut data = Vec::with_capacity(13);
        for i in 0..4 {
            data.extend((GetIntData(s, i, Some(m)) as u16).to_le_bytes());
        }
        data.push(u8::from(GetIntData(s, 4, Some(m)) == 1));
        data.extend(GetLevelData(s, 2, s.level, Some(m)).to_le_bytes());
        Ok((GetPower(s, 1, Some(m)), data))
    }

    /// 4FA8F0 共用定点创建与收发，子对象持有独立的运动和粒子时钟。
    fn spawn(
        &mut self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        data: Vec<u8>,
        now: i32,
        controlling: bool,
    ) -> Result<()> {
        crate::global::projectile::SendCreatePassiveObjectPacket(
            w,             self.definition.clone(),
            p,
            data,
            now,
            controlling,
            |o, bytes| o.install_hurricane(self.clips.clone(), bytes, now),
        )?;
        self.emitted = true;
        Ok(())
    }
}

impl Shadow {
    /// 776577…7766F4 生成首组和额外组。共用归一化固定攻击力，第二组只再次缩放倍率。
    fn begin(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let s = &r.skills.skills[&BOXER];
        let percent = GetAttackBonusRate(s, 2, Some(m));
        let (bonus, fixed) = crate::jobs::basic::skill_damage_parts(percent, GetPower(s, 1, Some(m)))
            .context("invalid shadow percent")?;
        let count = GetIntData(s, 0, Some(m));
        let extra = GetSkill(&r.skills, DOUBLE).filter(|v| v.level > 0);
        let mut strikes = Vec::new();
        for _ in 0..count {
            strikes.push((fixed, bonus as i16));
        }
        if let Some(other) = extra {
            let rate = GetLevelData(other, 1, other.level, Some(m)).wrapping_mul(percent) / 100;
            for _ in 0..GetLevelData(other, 0, other.level, Some(m)) {
                strikes.push((fixed, rate.wrapping_sub(100) as i16));
            }
        }
        let react = GetIntData(s, 3, Some(m)) == 1;
        let duration = GetLevelData(s, 0, s.level, Some(m));
        let now = r.resources.now_ms;
        ensure!(duration > 0 && !strikes.is_empty(), "invalid shadow effect");
        r.common_skills
            .timed_projection(BOXER, now, duration, vec![]);
        r.common_skills.show_timed_icon(BOXER, 45, now, r.height)?;
        r.resources
            .outputs
            .push(ActionOutput::StatusLoop("S_BOXER_LOOP".into(), 10));
        let motion = GetCustomAni(&r.resources.motions, 3).context("missing shadow boxer split")?;
        let clock = r.resources.motions.snapshot_frame(motion, 0, now)?;
        self.live = Some(CNShadowBoxer {
            opening: Some((
                motion,
                clock,
                GetDirection(&r.resources) == MovementDirection::Left,
            )),
            start: now,
            duration,
            strikes,
            react,
            ending: false,
            frames: VecDeque::new(),
            body: self.body.start(now)?,
        });
        for (clip, dy) in self.release.iter().zip([10, -10]) {
            let mut image = clip.CreateDrawOnlyObject(
                now,
                r.position(),
                GetDirection(&r.resources) == MovementDirection::Right,
            )?;
            image.depth_offset = dy;
            w.effects.push(image);
        }
        Ok(())
    }

    /// 5E1791 重新手持武器或死亡即结束附加，已提交的追击由其物件独立完成。
    fn stop(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) {
        if self.live.take().is_some() {
            r.common_skills.remove_effect(BOXER);
            r.resources.stop_sound_group(10);
        }
        fx.shadow_boxers.clear();
    }

    /// 5E1110…5E16D0。帧、位置和朝向分别采样，复制的帧没有碰撞身份。
    fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        scene: &mut ParticleScene,
    ) -> Result<()> {
        let Some(live) = &mut self.live else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        if r.hp.dead || r.resources.motions.isCarryWeapon() {
            self.stop(r, fx);
            return Ok(());
        }
        if !live.ending && now.wrapping_sub(live.start) >= live.duration - 80 {
            live.ending = true;
            for (frame, _) in fx.shadow_boxers.drain(..) {
                let [x, y, z] = frame.position;
                w.effects
                    .push(self.end.CreateDrawOnlyObject(now, [x, y + 1, z], !frame.mirrored)?);
                // 5E18E1 的结束动画纵深加一，5E192E 的 PTL 高度另加三十。
                scene.emit_at_position(&self.particles, [x, y, z + 30], !frame.mirrored, now);
            }
        }
        if !r.common_skills.active(BOXER) || now.wrapping_sub(live.start) >= live.duration {
            self.stop(r, fx);
            return Ok(());
        }
        if !live.ending {
            live.sample(r, fx, self.delay, scene.quality)?;
        }
        Ok(())
    }
}

/// 5E09F0。低画质只画主体，首个影像更亮。
fn alpha(quality: usize, index: usize) -> u8 {
    (if quality >= 2 { 120 } else { 180 }) - if index == 0 { 0 } else { 50 }
}

impl CNShadowBoxer {
    /// 5E1320、5E0EE0。初次出手在后趟绘制额外动作 3 的第一帧，沿投掷时钟分开再合拢。
    fn split(&self, r: &CharacterRuntime, fx: &mut PlayerEffects, quality: usize) -> bool {
        let Some((motion, clock, mirrored)) = &self.opening else {
            return false;
        };
        let Some(cast) = r
            .casting
            .filter(|v| GetState(&r.action) == CharacterState::Casting && v.skill == BOXER)
        else {
            return false;
        };
        let now = r.resources.now_ms;
        let elapsed = r.resources.GetStateTimer();
        let duration = cast.getThrowShootTime();
        let (rise, fall) = (duration.wrapping_mul(3) / 10, duration.wrapping_mul(7) / 10);
        let drift = |from: i32, to: i32| {
            if elapsed <= rise {
                super::input::interpolate(from, to, elapsed, rise)
            } else if elapsed <= fall {
                to
            } else {
                super::input::interpolate(to, from, elapsed - fall, duration - fall)
            }
        };
        let [mut x, y, _] = r.position();
        x += if GetDirection(&r.resources) == MovementDirection::Left {
            -drift(10, -100)
        } else {
            drift(10, -100)
        };
        fx.shadow_boxers.clear();
        for i in 0..self.strikes.len() {
            let dy = if self.strikes.len() == 1 {
                0
            } else {
                drift(0, if i == 0 { -50 } else { 50 })
            };
            let frame = Afterimage {
                motion: *motion,
                clock: clock.clone(),
                position: [x, y + dy, 0],
                mirrored: *mirrored,
                layers: vec![],
                start: now,
                duration: self.duration,
                rgb_ms: self.duration,
                colors: [[255, 255, 255, alpha(quality, 0)]; 2],
            };
            fx.shadow_boxers.push((frame, self.body.clone()));
        }
        true
    }

    /// 5E118C 同一帧与方向 200 毫秒内不重复入队；按延迟只留插值仍需的最新区间。
    fn sample(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        delay: u16,
        quality: usize,
    ) -> Result<()> {
        let Some((motion, ani)) = GetCurrentAnimation(&r.resources.motions) else {
            return Ok(());
        };
        let Some(frame) = GetAnimationFrameIndex(ani) else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        ProcAnimation(&mut self.body, now)?;
        if self.split(r, fx, quality) {
            return Ok(());
        }
        self.opening = None;
        let mirrored = GetDirection(&r.resources) == MovementDirection::Left;
        if self.frames.back().is_none_or(|s| {
            s.motion != motion
                || GetAnimationFrameIndex(&s.clock) != Some(frame)
                || s.mirrored != mirrored
                || now.wrapping_sub(s.start) >= 200
        }) {
            let mut clock = ani.clone();
            SetAnimationFrameIndex(&mut clock, frame)?;
            self.frames.push_back(Afterimage {
                motion,
                clock,
                position: r.position(),
                mirrored,
                layers: fx.snapshot_layers(),
                start: now,
                duration: self.duration,
                rgb_ms: self.duration,
                colors: [[255; 4]; 2],
            });
        }
        let last = i32::from(delay) * self.strikes.len() as i32;
        while self
            .frames
            .get(1)
            .is_some_and(|s| now.wrapping_sub(s.start) > last)
        {
            self.frames.pop_front();
        }
        fx.shadow_boxers.clear();
        for i in 0..self.strikes.len() {
            let back = i32::from(delay) * (i as i32 + 1);
            let Some(n) = self
                .frames
                .iter()
                .rposition(|s| now.wrapping_sub(s.start) >= back)
            else {
                continue;
            };
            let a = &self.frames[n];
            let (end, to) = self
                .frames
                .get(n + 1)
                .map_or((now, r.position()), |v| (v.start, v.position));
            let age = now.wrapping_sub(a.start) - back;
            let duration = end.wrapping_sub(a.start);
            let position = std::array::from_fn(|j| {
                GetUniformVelocity(a.position[j] as f32, to[j] as f32, age, duration)
            });
            let alpha = alpha(quality, i);
            let image = Afterimage {
                motion: a.motion,
                clock: a.clock.clone(),
                position,
                mirrored: a.mirrored,
                layers: a.layers.clone(),
                start: now,
                duration: self.duration,
                rgb_ms: self.duration,
                colors: [[255, 255, 255, alpha]; 2],
            };
            fx.shadow_boxers.push((image, self.body.clone()));
        }
        fx.shadow_boxers.sort_by_key(|(s, _)| s.position[1]);
        Ok(())
    }
}

impl PursuitSource {
    /// 5F9B60 注册的两种对象分别读自身 OBJ，共用 SB 的追击距离。
    fn load(a: &Archive, sd: &dnf_pvf::sd::Document, id: u16) -> Result<Self> {
        Ok(Self {
            hit: Arc::new(ObjectDefinition::load(a, id.into())?),
            max_distance: sd.int("sb max distance")?,
            pending: VecDeque::new(),
        })
    }
    /// 控制者发 15，其他席只登记本次 13 的目标、交集和攻击快照，供接收验证。
    fn queue(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        at: [i32; 3],
        hit: ShadowHit,
    ) -> Result<()> {
        ensure!(
            !hit.strikes.is_empty() && hit.delay > 0,
            "invalid pursuit data"
        );
        let p = packet(
            r,
            self.hit.index.try_into()?,
            hit.strikes.len().try_into()?,
            0,
        );
        let pending = Pending {
            hit,
            target: at,
            attack: r.resources.motions.attack.clone(),
        };
        if IsMyControlObject(r) {
            self.spawn(w, p, pending, r.resources.now_ms, true)?;
        } else {
            self.pending.push_back(pending);
        }
        Ok(())
    }

    /// 6AEB00。远端使用该次接触记录的攻击副本，避免下一段 ATK 污染继承的击退与反应。
    fn spawn(
        &self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        pending: Pending,
        now: i32,
        local: bool,
    ) -> Result<()> {
        crate::global::projectile::SendCreatePassiveObjectPacket(
            w,             self.hit.clone(),
            p,
            pending.hit.bytes(),
            now,
            local,
            |o, _| {
                o.install_shadow(
                    pending.hit,
                    pending.target,
                    &pending.attack,
                    self.max_distance,
                )
            },
        )?;
        Ok(())
    }
}

impl PlayerCharacter {
    /// 944CEE 先验证席位与编号，再按本次 13 对应的有效 SKL 行核对可变长攻击列表。
    pub fn receive_monk_object(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        let (p, data) = StationaryObjectPacket::<0>::decode_stationary_data(body)?;
        if p.identity[0] != dnf_protocol::peer::passive_network(seat)
            || p.identity[1] == u16::MAX
            || self
                .objects
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(s) = &mut self.priest_actions.apparition else {
            return Ok(false);
        };
        s.receive_data(
            &self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            p,
            data,
            now,
        )
    }

    /// 5E0EFC 仅允许在后趟登记出手动画，即使第二个影像的 Y 大于角色自身。
    pub fn shadow_boxer_opening(&self) -> bool {
        self.priest_actions.apparition
            .as_ref()
            .and_then(|s| s.shadow.as_ref())
            .and_then(|s| s.live.as_ref())
            .is_some_and(|s| s.opening.is_some())
    }

    /// 75A62C…75A6A1。准备阶段看 start_02 的第五帧，出手沿角色 ANI 到第四帧淡出。
    pub fn shadow_boxer_overlay(&self) -> Option<(i16, [u8; 4])> {
        if GetState(&self.runtime.action) != CharacterState::Casting {
            return None;
        }
        let c = self
            .runtime
            .casting
            .filter(|v| v.skill == BOXER && v.item_style == 0)?;
        let s = self.priest_actions.apparition.as_ref()?.shadow.as_ref()?;
        let alpha = match c.phase {
            CastingPhase::Preparing
                if GetAnimationFrameIndex(&self.effects.animations[s.base + 1].animation)? >= 5 =>
            {
                255
            }
            CastingPhase::Casting => {
                let (_, clock) = GetCurrentAnimation(&self.runtime.resources.motions)?;
                GetUniformVelocity(
                    255.,
                    0.,
                    clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms()),
                    GetFrameStartTime(clock, 4),
                ) as u8
            }
            _ => return None,
        };
        (alpha != 0).then_some((0, [255, 255, 255, alpha]))
    }
}

#[cfg(test)]
#[path = "apparition_test.rs"]
mod tests;
