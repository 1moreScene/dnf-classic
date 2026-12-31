//! 78E276、78CFDD 的两种波动阵。角色只负责施放、选敌和释放，物件拥有独立的命中和显示时钟。

pub(super) const SHOCK_PREPARE: i32 = 0;
pub(super) const SHOCK_SMASH: i32 = 1;

use crate::character::casting::args::{CAST as CAST_RATE, FIXED, NORMAL, PREPARING};
use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::SHOCK_WAVE_AREA;
use crate::jobs::constants::swordman::WAVE_SPIN_AREA;

use crate::global::effects::StartDrawCastGauge;
use crate::global::animation::{
    GetAniFrameNumber, GetAnimationFrameIndex, GetFrameStartTime, IsEnd, ProcAnimation,
    SetAnimationCurrentTimeByFrame,
};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::object::{GetDirection, GetObjectTime, GetState, GetXPos, GetYPos, IsMyControlObject};
use crate::global::skill::GetCastTime;
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    character::{casting::Casting, repeat_input::RepeatInput, runtime_resources::ActionOutput, state::CastingPhase},
    interval_timer::IntervalTimer,
    passive_object::{PassiveObject, StationaryCreation},
    random::interpolate_range,
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{WaveSpinChange, WaveSpinEffect},
};

const CIRCLES: [&str; 3] = [
    "wavespinarea/circle",
    "wavespinarea/circlefront",
    "wavespinarea/circleback",
];
const CREATE: &str = "wavespinarea/create";
const AREA: &str = "shockwavearea/area";
const SMASH: &str = "shockwavearea/smash";
const CAST: &str = "shockwavearea/cast";

#[derive(Default)]
pub(crate) struct WaveArea {
    hold_animations: Option<[crate::passive_object::EffectClip; 2]>,
    shock_offset: i32,
    shock_after: i32,
    hold_distance: i32,
    shock: Option<Shock>,
    spin: Option<Spin>,
    effects: Vec<PeerMessage>,
}
struct Shock {
    smash: bool,
    exit: Option<i32>,
    radius: i32,
    targets: BTreeSet<[u16; 2]>,
}
struct Spin {
    count: i32,
    started: i32,
    creating: bool,
    emitted: bool,
    bomb: bool,
    pressed: RepeatInput,
    rate_timer: IntervalTimer,
    rate: Option<f32>,
    captured: bool,
    targets: BTreeMap<[u16; 2], Option<Hold>>,
    angles: BTreeSet<u16>,
}
struct Hold {
    origin: [i32; 3],
    height: i32,
    angle: i32,
    distance: i32,
    visuals: [Option<crate::passive_object::WorldAnimation>; 2],
}

impl WaveArea {
    /// 附层归被拘束的对象所有，收招和中断时随关系消失。
    pub(crate) fn visuals(&self) -> impl Iterator<Item = &crate::passive_object::WorldAnimation> {
        self.spin
            .iter()
            .filter(|s| !s.bomb)
            .flat_map(|s| s.targets.values().flatten())
            .flat_map(|h| h.visuals.iter().flatten())
    }
    /// 793338、7934A3 离场后不保留房间目标、音效或未发送的技能通知。
    pub(crate) fn reset(&mut self) {
        self.shock = None;
        self.spin = None;
        self.effects.clear();
    }

    /// 78E31B 两次进入同一状态，第二段必须等 788A67 写完收招时间。
    pub(super) fn shock_step(&self, queue: &mut StateRequestQueue, now: i32, done: bool) {
        if let Some(s) = &self.shock {
            if !s.smash && done {
                AddSetStatePacketActiveObject(
                    queue,
                    Action::for_job(State::ShockWaveArea),
                    vec![SHOCK_SMASH],
                    0,
                    true,
                );
            } else if s.exit.is_some_and(|end| now.wrapping_sub(end) >= 0) {
                AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
            }
        }
    }

    /// 78D193 只在技能 74 出手阶段处理按键。
    pub(super) fn spinning(&self) -> bool {
        self.spin.is_some()
    }

    /// 78D1C7、4E4970 取最近一秒的发动次数，开头不足一秒则按实际秒数换算。
    pub(super) fn presses(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        attack: bool,
    ) -> Result<()> {
        let Some(s) = &mut self.spin else {
            return Ok(());
        };
        let now = input.environment.actor_elapsed_ms;
        if attack || input.match_skill(skill_id::WAVE_SPIN_AREA)?.is_some() {
            s.pressed.press(now);
        }
        // 78D20D 首次检查只记起点，迟到时以本帧为下轮起点，不追赶遗漏的周期。
        if !s.rate_timer.isOnEvent(now) {
            return Ok(());
        }
        let per_second = s.pressed.integer(now, 1000.);
        let mut v = Values {
            skills: input.skills,
            modifier: &mut input.environment.modifier,
        };
        s.rate = Some(interpolate_range(
            1.,
            v.fixed(skill_id::WAVE_SPIN_AREA, 3) as f32 * 0.01,
            per_second,
            v.fixed(skill_id::WAVE_SPIN_AREA, 2) * 1000,
        ) as f32);
        Ok(())
    }

    /// 786915 模式一登记目标。控制端和接收端共用登记表，每个目标只绑定一次。
    fn bind(&mut self, world: &ObjectWorld, ids: Vec<[u16; 2]>, center: [i32; 3]) -> bool {
        let Some(s) = self.spin.as_mut().filter(|s| !s.captured) else {
            return false;
        };
        s.captured = true;
        for id in ids {
            let target = world
                .action_scene()
                .iter()
                .find(|a| a.alive && a.network == Some(id));
            if let Some(c) = target {
                let pos = c.position;
                let dx = pos[0] - center[0];
                let dy = (pos[1] - center[1]) as f32 / 0.29;
                let angle = crate::global::math::ToDegree(crate::global::math::Atan2(dy, dx as f32)) as i32;
                let distance = crate::global::motion::GetDistanceObject(center, pos, false);
                let height = world.target_body_height(c.key).unwrap_or_default();
                s.targets.insert(
                    id,
                    Some(Hold {
                        origin: pos,
                        height,
                        angle,
                        distance,
                        visuals: [None, None],
                    }),
                );
            } else {
                s.targets.insert(id, None);
            }
        }
        true
    }

    /// 5C5650 地面动作播完才开始将目标沿初始方位移向共同半径。死亡通知可早于状态退出。
    pub(crate) fn suspension(
        &self,
        r: &CharacterRuntime,
        id: [u16; 2],
    ) -> Option<crate::character::grab::Suspension> {
        use crate::character::movement::MovementDirection;
        if r.hp.dead {
            return None;
        }
        let s = self.spin.as_ref()?;
        let h = s.targets.get(&id)?.as_ref()?;
        if s.bomb {
            return None;
        }
        let age = r.resources.now_ms.wrapping_sub(s.started) - self.hold_delay();
        let [x, y, _] = r.position();
        let position = if age < 0 {
            h.origin
        } else {
            let radius =
                interpolate_range(h.distance as f32, self.hold_distance as f32, age, 500) as i32;
            let (sin, cos) = crate::global::math::ToRadian(h.angle as f32).sin_cos();
            [
                x + (cos * radius as f32) as i32,
                y + (sin * radius as f32 * 0.29) as i32,
                interpolate_range(h.origin[2] as f32, (130 - h.height / 2) as f32, age, 500) as i32,
            ]
        };
        Some(crate::character::grab::Suspension {
            shakeable: false,
            protect_target: false,
            attached_at: None,
            origin: h.origin,
            position,
            // 5C580A..5C5843 小于施法者 X 时朝右，等于时朝左。
            facing: if position[0] < x {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            },
            // 7A1120 → 648810 → 5B9200，分别保存到 +78、+7C。
            impulse: Some([300, 300]),
        })
    }

    /// 7869D6 只接受本段旋转有效范围内的速度。按两端各自持有的物件列表更新。
    pub(crate) fn receive(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        packet: WaveSpinEffect,
    ) -> bool {
        if IsMyControlObject(r)
            || r.hp.dead
            || r.network_identity != Some(packet.identity)
            || self.spin.is_none()
            || GetState(&r.action) != Action::Casting
        {
            return false;
        }
        match packet.effect {
            WaveSpinChange::Speed(rate) => {
                let mut v = Values {
                    skills: &r.skills,
                    modifier,
                };
                if !(1.0..=v.fixed(skill_id::WAVE_SPIN_AREA, 3) as f32 * 0.01).contains(&rate) {
                    return false;
                }
                for o in &mut world.instances {
                    o.spin_speed(rate);
                }
                true
            }
            WaveSpinChange::Hold(ids) => self.bind(world, ids, r.position()),
        }
    }

    /// 5C5940 将 HoldFloor 总时长写到 +B0，作为位移延迟。
    fn hold_delay(&self) -> i32 {
        self.hold_animations.as_ref().map_or(0, |a| a[0].duration())
    }

    /// 1A 由控制端按发出顺序取出，单机同样清空缓存。
    pub(crate) fn drain(&mut self) -> Vec<PeerMessage> {
        std::mem::take(&mut self.effects)
    }
}

impl Techniques {
    /// 79650C、79F196 先读 PVF，再按 4BA080 覆盖三个独立动画的展开方式。
    pub(super) fn load_wave_area(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        id: i32,
    ) -> Result<()> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
        Casting::load_gauge(a, r)?;
        let index = if id == skill_id::SHOCK_WAVE_AREA {
            for name in [CAST, SMASH, AREA] {
                self.load_layer(a, r, fx, name.into())?;
            }
            self.wave_area.shock_offset = sd.int("swa area offset")?;
            self.wave_area.shock_after = sd.int("swa after delay")?;
            20021
        } else {
            Casting::load_pair(a, r, 1)?;
            for (name, flip) in CIRCLES.into_iter().zip([3, 1, 1]) {
                self.load_layer(a, r, fx, name.into())?;
                fx.animations[self.layers[name]]
                    .animation
                    .set_flip_type(flip);
            }
            self.load_layer(a, r, fx, CREATE.into())?;
            self.wave_area.hold_distance = sd.int("wsa hold distance")?;
            self.wave_area.hold_animations = Some([
                crate::passive_object::EffectClip::load(
                    a,
                    "character/swordman/effect/animation/wavespinarea/holdfloor.ani",
                )?,
                crate::passive_object::EffectClip::load(
                    a,
                    "character/swordman/effect/animation/wavespinarea/hold.ani",
                )?,
            ]);
            20038
        };
        self.objects
            .insert(index, ObjectDefinition::load(a, index.into())?.into());
        Ok(())
    }

    /// 78D0B7 用收招动作的第六帧时间补足旋转总长。
    pub(super) fn spin_arguments(v: &mut Values<'_>, res: &CharacterResources) -> Result<[i32; 8]> {
        let ms = GetCastTime(&v.skills.skills[&WAVE_SPIN_AREA], v.modifier);
        let end = res.motions.body_frame_time(ActionMotion::Extra, 56, 6)?;
        Ok([PREPARING, NORMAL, WAVE_SPIN_AREA, ms, v.fixed(WAVE_SPIN_AREA, 0) - end, 1, CAST_RATE, FIXED])
    }

    /// 78CFF7 先查印数，再向公共入口申请材料、MP 与冷却。
    pub(super) fn request_wave_area(
        &self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        common: &crate::jobs::common::CommonSkills,
        res: &CharacterResources,
    ) -> Result<bool> {
        if self.loaded.contains(&skill_id::WAVE_SPIN_AREA)
            && common.wave_mark_count() > 0
            && input.match_skill(skill_id::WAVE_SPIN_AREA)?.is_some()
        {
            let args = Self::spin_arguments(
                &mut Values {
                    skills: input.skills,
                    modifier: &mut input.environment.modifier,
                },
                res,
            )?;
            if basic::request_matched_skill(input, queue, skill_id::WAVE_SPIN_AREA, Action::Casting, &args)? {
                return Ok(true);
            }
        }
        if self.loaded.contains(&skill_id::SHOCK_WAVE_AREA) {
            return basic::request_skill(
                input,
                queue,
                skill_id::SHOCK_WAVE_AREA,
                Action::for_job(State::ShockWaveArea),
                &[SHOCK_PREPARE],
            );
        }
        Ok(false)
    }

    /// 79F056 准备时冻结印的计时，出手才按当前印数登记旋转物件。
    pub(super) fn enter_wave_spin(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        cast: Casting,
    ) -> Result<()> {
        let radius = Values { skills: &r.skills, modifier }.fixed(WAVE_SPIN_AREA, 4) / 2;
        if cast.phase == CastingPhase::Preparing {
            r.resources.play("SM_BOODONG_START");
            return Ok(());
        }
        let now = r.resources.now_ms;
        r.casting.as_mut().unwrap().completion = Some(Action::for_job(State::WaveSpinAreaBomb));
        r.skill_effects.ungrabbable = true;
        let mut pressed = RepeatInput::default();
        pressed.reset(GetObjectTime(r));
        self.wave_area.spin = Some(Spin {
            count: super::asura::begin_spin(r),
            started: now,
            creating: false,
            emitted: false,
            bomb: false,
            pressed,
            rate_timer: IntervalTimer::new(250, -1, true, false),
            rate: None,
            captured: false,
            targets: BTreeMap::new(),
            angles: BTreeSet::new(),
        });
        for (i, name) in CIRCLES.into_iter().enumerate() {
            self.attach(&r.resources, fx, name, if i == 2 { -1 } else { 1 }, [0; 2])?;
            let e = &mut fx.animations[self.layers[name]];
            e.scale = radius as f32 * f32::from_bits(0x3bbb3ee7);
            e.ground = i == 0;
            e.alpha = (i == 0).then_some(0);
            // 783590 地面只有一帧，以施法阶段控制显隐。前后两层仍按各自的时钟推进。
            e.animation.phase_end = (i == 0).then_some(0);
        }
        r.resources
            .outputs
            .push(ActionOutput::StatusLoop("BOODONG_CIRCLE_LOOP".into(), 24));
        Ok(())
    }

    /// 796480 和 799AE3，职业状态 31 先施法再攻击，状态 41 是技能 74 的终结动作。
    pub(super) fn enter_wave_area(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
        state: State,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let (motion, attack, skill) = if state == State::WaveSpinAreaBomb {
            ensure!(
                request.arguments.is_empty() && self.wave_area.spin.is_some(),
                "missing spin phase"
            );
            (56, None, WAVE_SPIN_AREA)
        } else {
            ensure!(
                self.loaded.contains(&skill_id::SHOCK_WAVE_AREA) && r.skills.skills[&SHOCK_WAVE_AREA].level > 0,
                "missing shock area"
            );
            match request.arguments.as_slice() {
                [SHOCK_PREPARE] if self.wave_area.shock.is_none() => (12, None, SHOCK_WAVE_AREA),
                [SHOCK_SMASH] if self.wave_area.shock.as_ref().is_some_and(|s| !s.smash) => {
                    (13, Some(self.attacks[&15]), SHOCK_WAVE_AREA)
                }
                _ => anyhow::bail!("invalid shock area phase"),
            }
        };
        basic::begin_extra(r, motion, attack)?;
        r.action.current_attack_skill = skill;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let v = Values {
            skills: &r.skills,
            modifier,
        };
        let (rate, speed) = if motion == 12 {
            let duration = r.resources.motions.body_duration(ActionMotion::Extra, 12)?;
            let ms = GetCastTime(&v.skills.skills[&SHOCK_WAVE_AREA], v.modifier);
            ensure!(ms > 0, "invalid shock cast time");
            StartDrawCastGauge(r, duration, true);
            (4, duration as f32 / ms as f32)
        } else {
            (0, 1.)
        };
        r.movement.SetStaticSpeedInfo(
            [rate; 2],
            [1000; 2],
            [speed; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [Direction::Stopped; 2])?;
        basic::finish_motion(r, ActionEntryRequest::from(request))?;
        if motion == 12 {
            self.wave_area.shock = Some(Shock {
                smash: false,
                exit: None,
                radius: 0,
                targets: BTreeSet::new(),
            });
            self.attach(&r.resources, fx, CAST, 1, [0; 2])?;
            r.resources.play("SM_JAKYEOL_WAVE_01");
            r.resources.play("JAKYEOL_FLASH");
        } else if motion == 13 {
            let mut v = Values {
                skills: &r.skills,
                modifier,
            };
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, v.percent(skill_id::SHOCK_WAVE_AREA, 0) - 100);
            let radius = v.level(skill_id::SHOCK_WAVE_AREA, 4) / 2;
            let shock = self.wave_area.shock.as_mut().unwrap();
            shock.smash = true;
            shock.radius = radius;
            let offset = [self.wave_area.shock_offset, 0];
            self.attach(&r.resources, fx, SMASH, 1, offset)?;
            self.attach(&r.resources, fx, AREA, 1, offset)?;
            let layer = &mut fx.animations[self.layers[AREA]];
            layer.scale = radius as f32 / 222.;
            layer.ground = true;
            r.resources.play(&r.resources.weapon_sound(0));
            for tag in ["JAKYEOL_SWING", "JAKYEOL_LAND", "SM_JAKYEOL_WAVE_02"] {
                r.resources.play(tag);
            }
        } else {
            for name in CIRCLES {
                let e = &mut fx.animations[self.layers[name]];
                e.attached = true;
                e.animation.phase_end = GetAniFrameNumber(&e.animation).checked_sub(1);
                ProcAnimation(&mut e.animation, now)?;
            }
            r.resources.play("SM_BOODONG_EXLPOSION");
        }
        Ok(())
    }

    /// 793321 被打断立即释放；自然进入 41 时保留三层动画与目标绑定。
    pub(crate) fn leave_wave_area(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        next: Action,
    ) -> Result<()> {
        if self.wave_area.spin.is_some() && next.job::<State>() != Some(State::WaveSpinAreaBomb) {
            self.wave_area.spin = None;
            self.wave_area.effects.clear();
            r.skill_effects.ungrabbable = false;
            r.resources.outputs.push(ActionOutput::StopSoundGroup(24));
            for o in &mut world.instances {
                o.finish_spin(r.resources.now_ms, false)?;
            }
        }
        if next.job::<State>() != Some(State::ShockWaveArea) {
            self.wave_area.shock = None;
        }
        Ok(())
    }

    /// 788A17 和 7887A4 在角色更新时推进。所有方播放挂接层，只有控制席根据名单创建攻击对象。
    pub(crate) fn advance_wave_area(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == Direction::Right;
        let owner = r.network_identity;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if let Some(shock) = self
            .wave_area
            .shock
            .as_mut()
            .filter(|s| s.smash && s.exit.is_none())
        {
            let clock = &fx.animations[self.layers[AREA]].animation;
            if GetAnimationFrameIndex(clock).is_some_and(|n| n >= 3) || IsEnd(clock) {
                let duration = v.fixed(skill_id::SHOCK_WAVE_AREA, 1);
                shock.exit = Some(now.wrapping_add(duration + self.wave_area.shock_after));
                if IsMyControlObject(r)
                    && let Some(owner) = owner
                {
                    let mut center = r.position();
                    center[0] += if right {
                        self.wave_area.shock_offset
                    } else {
                        -self.wave_area.shock_offset
                    };
                    let mut targets =
                        world.wave_targets(owner, center, shock.radius, v.fixed(skill_id::SHOCK_WAVE_AREA, 0), false);
                    targets.sort_by_key(|(c, _)| std::cmp::Reverse(c.hp.unwrap_or_default()));
                    let limit = v.fixed(skill_id::SHOCK_WAVE_AREA, 3);
                    for (n, (target, height)) in targets.into_iter().enumerate() {
                        let id = target.network.context("missing shock target")?;
                        let scale = interpolate_range(60., 180., height - 70, 180) as u8;
                        let data = shock_data(&mut v, id, scale, (n as i32) < limit);
                        let [x, y, z] = target.position;
                        let parameter = v.damage(skill_id::SHOCK_WAVE_AREA, 3);
                        let obj = spawn(
                            world,
                            &self.objects[&20021],
                            [x, y + 1, z],
                            x < center[0],
                            parameter,
                            now,
                            None,
                        )?;
                        obj.install_shock_area(data, target.position)?;
                        obj.stationary_creation =
                            Some(Box::new(StationaryCreation::ShockWaveArea(
                                StationaryObjectPacket {
                                    identity: obj.local_identity(),
                                    owner: Some(owner),
                                    index: 20021,
                                    parameter,
                                    direction: (x < center[0]).into(),
                                    position: [x as i16, (y + 1) as i16, z as i16],
                                    data,
                                },
                                id,
                            )));
                        shock.targets.insert(id);
                    }
                }
            }
        }
        if self.wave_area.spin.is_none() {
            return Ok(());
        }
        if IsMyControlObject(r)
            && self.wave_area.spin.as_ref().is_some_and(|s| !s.captured)
            && let Some(owner) = owner
        {
            let targets = world
                .wave_targets(
                    owner,
                    r.position(),
                    v.fixed(skill_id::WAVE_SPIN_AREA, 4) / 2,
                    v.fixed(skill_id::WAVE_SPIN_AREA, 5),
                    true,
                )
                .into_iter()
                .filter_map(|(c, _)| c.network)
                .collect::<Vec<_>>();
            self.wave_area.bind(world, targets.clone(), r.position());
            self.wave_area.effects.push(
                WaveSpinEffect {
                    identity: owner,
                    effect: WaveSpinChange::Hold(targets),
                }
                .message()?,
            );
        }
        let hold_delay = self.wave_area.hold_delay();
        let s = self.wave_area.spin.as_mut().unwrap();
        let age = now.wrapping_sub(s.started);
        if let Some(rate) = s.rate.take() {
            for obj in &mut world.instances {
                obj.spin_speed(rate);
            }
            if let Some(owner) = owner {
                self.wave_area.effects.push(
                    WaveSpinEffect {
                        identity: owner,
                        effect: WaveSpinChange::Speed(rate),
                    }
                    .message()?,
                );
            }
        }
        let finishing = GetState(&r.action).job::<State>() == Some(State::WaveSpinAreaBomb);
        for (i, name) in CIRCLES.into_iter().enumerate() {
            let e = &mut fx.animations[self.layers[name]];
            ProcAnimation(&mut e.animation, now)?;
            if !finishing && IsEnd(&e.animation) {
                SetAnimationCurrentTimeByFrame(&mut e.animation, if i == 0 { 0 } else { 4 }, now)?;
                ProcAnimation(&mut e.animation, now)?;
                e.attached = true;
            }
            if i == 0 {
                e.alpha = Some(interpolate_range(0., 255., age, 320) as u8);
            }
        }
        if finishing
            && let Some((_, body)) = r.resources.current_motion()
            && GetAnimationFrameIndex(body).is_some_and(|f| f >= 6)
        {
            let fade = GetFrameStartTime(body, 6);
            let alpha = interpolate_range(
                255.,
                0.,
                r.resources.GetStateTimer() - fade,
                body.clip.duration_ms() - fade,
            ) as u8;
            if !s.bomb {
                s.bomb = true;
                r.resources.outputs.push(ActionOutput::StopSoundGroup(24));
                for o in &mut world.instances {
                    o.finish_spin(now, true)?;
                }
            }
            for name in CIRCLES {
                fx.animations[self.layers[name]].alpha = Some(alpha);
            }
        }
        if !s.bomb
            && let Some(clips) = &self.wave_area.hold_animations
        {
            for (id, hold) in &mut s.targets {
                let Some(h) = hold else { continue };
                let Some(c) = world
                    .action_scene()
                    .iter()
                    .find(|c| c.network == Some(*id) && c.alive)
                else {
                    h.visuals = [None, None];
                    continue;
                };
                let pos = c.position;
                let scale = interpolate_range(0.5, 4., h.height - 50, 250) as f32;
                for (i, clip) in clips.iter().enumerate() {
                    if (i == 0 && age >= hold_delay) || (i == 1 && age < clips[0].frame_time(2)) {
                        h.visuals[i] = None;
                        continue;
                    }
                    if let Some(effect) = &mut h.visuals[i] {
                        effect.position = pos;
                        ProcAnimation(&mut effect.animation, now)?;
                        continue;
                    }
                    let mut effect = clip.CreatePooledObject(now, pos, right)?;
                    effect.animation.seek_elapsed(
                        if i == 0 {
                            age
                        } else {
                            age - clips[0].frame_time(2)
                        },
                        now,
                    )?;
                    ProcAnimation(&mut effect.animation, now)?;
                    effect.scale = scale;
                    h.visuals[i] = Some(effect);
                }
            }
        }
        if age >= 400 && !s.creating {
            let layer = &mut fx.animations[self.layers[CREATE]];
            Self::play(&r.resources, layer, 1, [0, -130])?;
            layer.animation.sample_elapsed(age - 400, now)?;
            s.creating = true;
        }
        if !s.emitted && s.creating {
            let a = &fx.animations[self.layers[CREATE]].animation;
            if GetAnimationFrameIndex(a).is_some_and(|f| f >= 5) || IsEnd(a) {
                s.emitted = true;
                if IsMyControlObject(r) {
                    let position = [GetXPos(r), GetYPos(r), 130];
                    for i in 0..s.count {
                        let angle = (i * 360 / s.count) as u16;
                        let remaining = (v.fixed(skill_id::WAVE_SPIN_AREA, 0) - age).max(1) as u16;
                        let data = spin_data(&mut v, r.damage.random_value(), angle, remaining);
                        let parameter = v.damage(skill_id::WAVE_SPIN_AREA, 0);
                        let obj = spawn(
                            world,
                            &self.objects[&20038],
                            position,
                            true,
                            parameter,
                            now,
                            None,
                        )?;
                        obj.install_spin_area(data, right)?;
                        obj.stationary_creation = Some(Box::new(StationaryCreation::WaveSpinArea(
                            StationaryObjectPacket {
                                identity: obj.local_identity(),
                                owner,
                                index: 20038,
                                parameter,
                                direction: ObjectDirection::Neutral,
                                position: position.map(|n| n as i16),
                                data,
                            },
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    /// 944CEE、648350、64D310 复核创建者、施法阶段、席位与 SKL 字段，副本不自行选敌或抽取随机数。
    pub(super) fn receive_wave_area(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        body: &[u8],
        header: PassiveObjectHeader,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || header.owner != r.network_identity
            || header.moving
            || header.identity[0] != passive_network(seat)
            || header.identity[1] == u16::MAX
            || world
                .instances
                .iter()
                .any(|o| o.local_identity() == header.identity)
        {
            return Ok(false);
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if header.index == 20021 {
            let Some(s) = self.wave_area.shock.as_mut().filter(|s| s.smash) else {
                return Ok(false);
            };
            let id = header.secondary;
            let p = StationaryObjectPacket::<13>::decode_with_secondary(body, id)?;
            // 944DB7 用副标识查找绑定对象。未找到时不占用对象号或目标名额。
            let Some(origin) = world
                .action_scene()
                .iter()
                .find(|c| c.network == Some(id) && c.alive)
                .map(|c| c.position)
            else {
                return Ok(false);
            };
            if !p.direction.horizontal()
                || id[0] == u16::MAX
                || Some(id) == r.network_identity
                || p.parameter != v.damage(skill_id::SHOCK_WAVE_AREA, 3)
                || !(60..=180).contains(&p.data[11])
                || p.data != shock_data(&mut v, id, p.data[11], p.data[12] != 0)
                || !s.targets.insert(id)
            {
                return Ok(false);
            }
            let obj = spawn(
                world,
                &self.objects[&p.index],
                p.position.map(i32::from),
                p.direction.initial_right(),
                p.parameter,
                now,
                Some(p.identity),
            )?;
            obj.install_shock_area(p.data, origin)?;
        } else {
            let Some(s) = self.wave_area.spin.as_mut().filter(|s| !s.bomb) else {
                return Ok(false);
            };
            let p = StationaryObjectPacket::<14>::decode_body(body)?;
            let angle = u16::from_le_bytes([p.data[8], p.data[9]]);
            let remains = u16::from_le_bytes([p.data[12], p.data[13]]);
            let seed = u32::from_le_bytes(p.data[4..8].try_into()?);
            if p.direction != ObjectDirection::Neutral
                || !v.skills.skills.contains_key(&super::asura::WAVE_MARK)
                || p.parameter != v.damage(skill_id::WAVE_SPIN_AREA, 0)
                || p.position[2] != 130
                || !(1..=v.fixed(skill_id::WAVE_SPIN_AREA, 0)).contains(&i32::from(remains))
                || p.data != spin_data(&mut v, seed, angle, remains)
                || angle >= 360
                || s.angles.len() as i32 >= v.fixed(skill_id::WAVE_MARK, 2)
                || (s.count > 0 && !(0..s.count).any(|n| n * 360 / s.count == i32::from(angle)))
                || !s.angles.insert(angle)
            {
                return Ok(false);
            }
            let obj = spawn(
                world,
                &self.objects[&p.index],
                p.position.map(i32::from),
                true,
                p.parameter,
                now,
                Some(p.identity),
            )?;
            obj.install_spin_area(p.data, GetDirection(&r.resources) == Direction::Right)?;
        }
        Ok(true)
    }
}

/// 7839E8..783BB9 按原顺序写目标、两项百分比、次数、时间、大小和扩散标志。
fn shock_data(v: &mut Values<'_>, id: [u16; 2], scale: u8, explode: bool) -> [u8; 13] {
    let mut data = [0; 13];
    data[..2].copy_from_slice(&id[0].to_le_bytes());
    data[2..4].copy_from_slice(&id[1].to_le_bytes());
    data[4..6].copy_from_slice(&((v.percent(skill_id::SHOCK_WAVE_AREA, 1) - 100) as i16).to_le_bytes());
    data[6] = v.fixed(skill_id::SHOCK_WAVE_AREA, 2) as u8;
    data[7..9].copy_from_slice(&((v.percent(skill_id::SHOCK_WAVE_AREA, 2) - 100) as i16).to_le_bytes());
    data[9..11].copy_from_slice(&(v.fixed(skill_id::SHOCK_WAVE_AREA, 1) as u16).to_le_bytes());
    data[11] = scale;
    data[12] = u8::from(explode);
    data
}

/// 78887D、64D310 首项为爆炸伤害，之后是随机数、起始角、旋转周期和剩余时长。
fn spin_data(v: &mut Values<'_>, seed: u32, angle: u16, remaining: u16) -> [u8; 14] {
    let mut data = [0; 14];
    data[..4].copy_from_slice(&v.damage(skill_id::WAVE_SPIN_AREA, 1).to_le_bytes());
    data[4..8].copy_from_slice(&seed.to_le_bytes());
    data[8..10].copy_from_slice(&angle.to_le_bytes());
    data[10..12].copy_from_slice(&(v.fixed(skill_id::WAVE_SPIN_AREA, 1) as u16).to_le_bytes());
    data[12..14].copy_from_slice(&remaining.to_le_bytes());
    data
}

/// 4FA3A0 发射时分配本地身份，收包时使用发射方已有身份。
fn spawn<'a>(
    world: &'a mut ObjectWorld,
    definition: &Arc<ObjectDefinition>,
    pos: [i32; 3],
    right: bool,
    power: i32,
    now: i32,
    peer: Option<[u16; 2]>,
) -> Result<&'a mut PassiveObject> {
    let id = if let Some([network, object]) = peer {
        world.create_stationary(
            definition.clone(),
            pos,
            right,
            power,
            now,
            (network, Some(object)),
        )?
    } else {
        world.create_at_level(definition.clone(), pos.map(|x| x as f32), right, now, power)?
    };
    world
        .instances
        .iter_mut()
        .find(|o| o.id == id)
        .context("missing wave area instance")
}
