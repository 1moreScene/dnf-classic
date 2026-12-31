//! CNPriest 的前冲攻击、勾拳追击、落凤锤与直拳冲击。状态只表示原职业编号，数据由当前技能实例提供。
use crate::global::animation::{GetCurrentAnimation, GetCurrentFrameIndex, GetFrameStartTime};
use crate::global::attack::{
    SetCurrentAttackBonusRate, SetCurrentAttacknBackForce, SetCurrentAttacknUpForce,
};
use crate::global::motion::{GetVelocity, SetZVelocityByHeight};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{PriestState as State, SMASHER, monk::awakening, smasher};
use crate::{
    action::{Command, Key},
    animation::AnimationClip,
    character::{
        StateRequestQueue,
        action_entry::{
            ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState,
        },
        actions::CommonActionControl,
        motion_player::{AttackSelection, BodyMotion},
        movement::{MovementAxisParameters, MovementDirection as Direction},
        movement_control::MovementAxisControl,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::{CharacterRuntime, DefenseEvent},
        skill_control::PlayerSkillControl,
        state::{CharacterState as Action, GravityMode, PauseKind},
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    numeric::truncate_i32,
    passive_object::{EffectClip, ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation},
    physics::AxisMotionState,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::StationaryObjectPacket;
use dnf_pvf::{Archive, ani::Animation};
use std::sync::Arc;

const QUAKE: i32 = 11;
const PUNCH: i32 = 29;
const STRAIGHT: i32 = 61;
const UPPER: i32 = 63;
pub(in crate::jobs) const WAVE: u16 = 24001;

const FX: [&str; 4] = [
    "character/priest/effect/animation/quakeareaweapon.ani",
    "character/priest/effect/animation/quakeareacrash.ani",
    "character/priest/effect/animation/luckystraightglowglove.ani",
    "character/priest/effect/animation/secondupper.ani",
];

/// 7677D5、768020、76868E、7686DE 的共用查询。干涸之泉用原允许位从其他神击动作衔接。
pub(in crate::jobs) fn process(
    c: &CommonActionControl,
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    if !c.controlling || c.pause_kind == PauseKind::Full {
        return Ok(false);
    }
    let ground = basic::ground_skill_allowed(c);
    if ground && basic::request_skill(input, queue, QUAKE, Action::for_job(State::QuakeArea), &[])?
    {
        return Ok(true);
    }
    if !ground
        && awakening::can_cancel(c, input, SMASHER)
        && basic::request_skill(input, queue, SMASHER, smasher::state(), &[0])?
    {
        return Ok(true);
    }
    if (ground || awakening::can_cancel(c, input, STRAIGHT))
        && basic::request_skill(
            input,
            queue,
            STRAIGHT,
            Action::for_job(State::LuckyStraight),
            &[],
        )?
    {
        return Ok(true);
    }
    Ok(c.state == Action::DashAttack
        && basic::request_skill(
            input,
            queue,
            UPPER,
            Action::for_job(State::SecondUpper),
            &[],
        )?)
}

/// 共用命中与离场时只解释本组动作，不能让相同状态号的其他职业进入。
pub(in crate::jobs) fn handles(action: Action) -> bool {
    matches!(
        action.job::<State>(),
        Some(State::QuakeArea | State::LuckyStraight | State::SecondUpper)
    )
}

/// 在 05 的公共退出回调前拒绝无技能、离手、重复通知或没有前冲来源的追击。
pub(in crate::jobs) fn validate(
    r: &CharacterRuntime,
    request: &crate::character::StateRequest,
) -> Result<()> {
    let id = match request.state.job::<State>() {
        Some(State::QuakeArea) => QUAKE,
        Some(State::LuckyStraight) => STRAIGHT,
        Some(State::SecondUpper) => UPPER,
        Some(State::AntiairUpper) => {
            ensure!(
                r.resources.motions.isCarryWeapon(),
                "missing weapon for AntiairUpper"
            );
            return Ok(());
        }
        _ => return Ok(()),
    };
    ensure!(
        request.arguments.is_empty()
            && r.skills.skills.get(&id).is_some_and(|s| s.level > 0)
            && r.action.state != request.state,
        "invalid priest melee skill"
    );
    ensure!(
        id != QUAKE || r.resources.motions.isCarryWeapon(),
        "missing weapon for QuakeArea"
    );
    ensure!(
        id != UPPER || r.action.state == Action::DashAttack,
        "SecondUpper outside DashAttack"
    );
    Ok(())
}

/// 77A6A0 保存普通与拳气两份原始帧，不影响角色当前攻速、装备图层或其他角色。
struct PunchFrames {
    motion: BodyMotion,
    frames: [AnimationClip; 2],
}

impl PunchFrames {
    /// 77A6BD 与 77A804 从两个原目录取同名动作。
    fn load(a: &Archive, motion: BodyMotion, name: &str) -> Result<Self> {
        let read = |folder: &str| -> Result<AnimationClip> {
            let path = format!("character/priest/animation/{folder}{name}.ani");
            AnimationClip::from_animation(&Animation::parse(&a.read(&path)?)?)
        };
        Ok(Self {
            motion,
            frames: [read("")?, read("extendedpunch/")?],
        })
    }
}

pub(in crate::jobs) struct Physical {
    dash_attack: u32,
    dash_rates: [f32; 2],
    dash_smash: [i32; 2],
    dash_frame: i32,
    punch: Option<[PunchFrames; 2]>,
    extended: bool,
    attacks: [u32; 3],
    layers: usize,
    wave: Arc<ObjectDefinition>,
    timer: IntervalTimer,
    moved: bool,
    smacked: bool,
    landed: bool,
    received: bool,
}

impl Physical {
    /// 775474、7686E7 查 SD，CHR 额外动作和 ATK 分开索引。物件随角色复用不可变定义。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<Self> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?;
        let now = r.resources.now_ms;
        let mut attacks = [0; 3];
        for (i, motion) in [11, 14, 16].into_iter().enumerate() {
            r.resources.motions.load_extra(a, motion, now)?;
            attacks[i] = r
                .resources
                .load_attack(a, AttackSelection::Extra(8 + i))?
                .context("missing priest ATK")?;
        }
        let layers = effects.animations.len();
        for path in FX {
            effects.animations.push(EffectAnimation {
                variation: None,
                ground: false,
                alpha: None,
                layer: 1,
                path: path.into(),
                animation: EffectClip::load(a, path)?.start(now)?,
                attached: false,
                offset: [0; 2],
                scale: 1.,
            });
        }
        Ok(Self {
            dash_attack: r
                .resources
                .load_attack(a, AttackSelection::Extra(1))?
                .context("missing dash upper ATK")?,
            dash_rates: [
                *sd.floats
                    .get("da delay velocity rate")
                    .context("missing dash delay rate")?,
                *sd.floats
                    .get("da smash velocity rate")
                    .context("missing dash smash rate")?,
            ],
            dash_smash: [0; 2],
            dash_frame: sd.int("sp start frame index")?,
            punch: None,
            extended: false,
            attacks,
            layers,
            wave: Arc::new(ObjectDefinition::load(a, WAVE.into())?),
            timer: IntervalTimer::new(0, 0, false, false),
            moved: false,
            smacked: false,
            landed: false,
            received: false,
        })
    }

    /// 拳气初次加入技能管理器时再读取替换帧，洗点仍有原版数据可用于恢复。
    pub(in crate::jobs) fn learn(&mut self, a: &Archive, r: &mut CharacterRuntime) -> Result<()> {
        if self.punch.is_none() && r.skills.skills.contains_key(&PUNCH) {
            self.punch = Some([
                PunchFrames::load(
                    a,
                    BodyMotion {
                        action: ActionMotion::DashAttack,
                        index: 0,
                    },
                    "dashattack",
                )?,
                PunchFrames::load(
                    a,
                    BodyMotion {
                        action: ActionMotion::Extra,
                        index: 16,
                    },
                    "secondupper",
                )?,
            ]);
        }
        self.refresh_punch(r)
    }

    /// 7795AD…77977C 按有效等级跨零只改一次，+30 与 +34 分别是受击类别和攻击框。
    fn refresh_punch(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        let active = GetSkillLevel(&r.skills, PUNCH) > 0;
        if self.extended != active
            && let Some(punch) = &self.punch
        {
            for set in punch {
                r.resources
                    .motions
                    .install_frame_attacks(set.motion, &set.frames[usize::from(active)])?;
            }
            self.extended = active;
        }
        Ok(())
    }

    /// 768705 在公共按键检查前刷新前冲攻击的追击起始帧，普通 X 和技能快捷格共用。
    pub(in crate::jobs) fn prepare(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        self.refresh_punch(r)?;
        if GetState(&r.action) == Action::DashAttack {
            r.set_follow_up_frame(UPPER, Some(self.dash_frame))?;
        }
        Ok(())
    }

    /// 77549E…77554F 在公共前冲攻击之后保存第 4 帧的突进值，先按 SD 比例低速前移。
    pub(in crate::jobs) fn dash(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        let clock = GetCurrentAnimation(&r.resources.motions)
            .context("missing dash attack")?
            .1;
        let delta = GetFrameStartTime(clock, r.resources.GetDashAttackSlideStopFrame())
            - GetFrameStartTime(clock, 4);
        let speed = truncate_i32(
            (f64::from(GetVelocity(&r.physics, 0)) * f64::from(self.dash_rates[1])).abs(),
        );
        self.dash_smash = [
            speed,
            speed
                .wrapping_mul(-1000)
                .checked_div(delta)
                .context("invalid dash smash interval")?,
        ];
        let delay = truncate_i32(
            f64::from(r.movement.axes[0].parameters.straight_speed) * f64::from(self.dash_rates[0]),
        );
        r.movement.SetStaticMoveInfo(
            0,
            MovementAxisControl {
                parameters: MovementAxisParameters {
                    straight_speed: delay,
                    diagonal_speed: delay,
                    acceleration: 0,
                },
                accept_direction_input: false,
                stop_at_zero_velocity: false,
            },
            &mut r.physics,
        )?;
        self.moved = false;
        self.smacked = false;
        Ok(())
    }

    /// 4A8C30 只挂本次需要的缓存槽。图层的独立时钟从实际进入帧开始。
    fn attach(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        layer: usize,
        offset: [i32; 2],
    ) -> Result<()> {
        let slot = self.layers + layer;
        PlayerEffects::start(&mut fx.animations[slot..=slot], r, 1., 0, offset)
    }

    /// 76E294、76CA8B、76E5E1 共同入口只使用有效技能等级与当前模式的资料。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let (id, slot, motion) = match entry.state.job::<State>() {
            Some(State::QuakeArea) => (QUAKE, 0, 11),
            Some(State::LuckyStraight) => (STRAIGHT, 1, 14),
            Some(State::SecondUpper) => (UPPER, 2, 16),
            _ => anyhow::bail!("invalid priest melee action"),
        };
        self.moved = false;
        self.smacked = false;
        self.landed = false;
        self.received = false;
        self.refresh_punch(r)?;
        basic::begin_motion(r, motion, self.attacks[slot])?;
        let skill = &r.skills.skills[&id];
        let percent = GetAttackBonusRate(skill, 0, Some(m));
        let speed = GetIntData(skill, 0, Some(m));
        let acceleration = GetIntData(skill, 1, Some(m));
        let mut hits = 0;
        let stopped = Direction::Stopped;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        if id == QUAKE {
            let horizontal = GetIntData(skill, 2, Some(m));
            r.movement.SetStaticMoveInfo(
                0,
                MovementAxisControl {
                    parameters: MovementAxisParameters {
                        straight_speed: horizontal,
                        diagonal_speed: horizontal,
                        acceleration: 0,
                    },
                    accept_direction_input: true,
                    stop_at_zero_velocity: false,
                },
                &mut r.physics,
            )?;
            r.movement
                .SetStaticSpeedInfo([2, 0], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
            basic::directions(r, [stopped; 2])?;
            r.action.SetZAccel(
                GravityMode::Explicit,
                acceleration,
                &mut r.physics,
                &mut r.resources,
            )?;
            SetZVelocityByHeight(&mut r.physics, speed)?;
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, percent.wrapping_sub(100));
            r.resources.motions.attack.hit_wav = r.resources.weapon_sound(1);
            let sound = r.resources.weapon_sound(0);
            r.resources.play(&sound);
            r.resources.play("PR_MINE");
            r.resources.play("QA_JUMP");
        } else {
            let attack = &mut r.resources.motions.attack;
            if id == STRAIGHT {
                basic::set_skill_damage(attack, percent, GetPower(skill, 4, Some(m)))?;
                hits = GetLevelData(skill, 2, skill.level, Some(m));
                ensure!(hits > 0, "invalid LuckyStraight hit count");
                r.resources.play("PR_LUCKY");
            } else {
                basic::set_skill_damage(attack, percent, GetPower(skill, 2, Some(m)))?;
                SetCurrentAttacknUpForce(attack, GetLevelData(skill, 1, skill.level, Some(m)));
                r.resources.play("PR_SE_UPPER");
                r.resources.play("DUPPER");
            }
            basic::decelerate(r, 0, speed, acceleration)?;
            r.movement
                .SetStaticSpeedInfo([2; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
            basic::directions(
                r,
                [
                    if id == UPPER {
                        GetDirection(&r.resources)
                    } else {
                        stopped
                    },
                    stopped,
                ],
            )?;
        }
        r.action.current_attack_skill = id;
        basic::finish_motion(r, entry)?;
        if id == STRAIGHT {
            let clock = GetCurrentAnimation(&r.resources.motions)
                .context("missing LuckyStraight motion")?
                .1;
            let start = GetFrameStartTime(clock, 3);
            self.timer.setParameter(
                (GetFrameStartTime(clock, 6) - start) / hits,
                hits - 1,
                false,
                false,
            );
            self.timer.resetInstant(start);
        } else if id == UPPER {
            self.attach(r, fx, 3, [0; 2])?;
        }
        Ok(())
    }

    /// 762741…7627CB 直接取固定伤害和直径。副本校验与本机创建共用同一组换算。
    fn wave_data(r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<(i32, [u8; 2])> {
        let skill = GetSkill(&r.skills, QUAKE)
            .filter(|s| s.level > 0)
            .context("missing QuakeArea")?;
        Ok((
            GetPower(skill, 1, Some(m)),
            (GetLevelData(skill, 2, skill.level, Some(m)) as u16).to_le_bytes(),
        ))
    }

    /// 6158DD 下发 24001，只有控制端登记 15。观察端沿用同一物件与动画消费者。
    fn create(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        packet: StationaryObjectPacket<2>,
        now: i32,
        peer: bool,
    ) -> Result<()> {
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: self.wave.clone(),
                master: r.network_identity.map(Key::Character),
                level: packet.parameter,
            },
            packet.position.map(i32::from),
            packet.direction.initial_right(),
            now,
            peer.then_some((packet.identity[0], Some(packet.identity[1]))),
        )?;
        let obj = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing QuakeArea object")?;
        obj.apply_creation_data(&packet.data)?;
        if !peer && packet.owner.is_some() {
            obj.stationary_creation = Some(Box::new(StationaryCreation::Scaled(packet)));
        }
        Ok(())
    }

    /// 7626B9…7627E0 着地切到第 5 帧并停止水平移动。网络副本可在本地物理落地前收到 15。
    fn land(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.landed {
            return Ok(());
        }
        self.landed = true;
        r.resources.motions.seek_frame(5, r.resources.now_ms)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        fx.animations[self.layers].attached = false;
        self.attach(r, fx, 1, [0; 2])?;
        if let Some(shake) = r.skills.skills[&QUAKE].shake_screen(-1) {
            w.outputs.push((
                0,
                r.position(),
                GetDirection(&r.resources) == Direction::Right,
                Command::Shake(shake),
            ));
        }
        r.resources.play("QA_CRASH");
        Ok(())
    }

    /// 944CEE 的归属和席位检查之外，额外要求本次状态尚未生成过冲击波，不能重放已回收的物件。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || self.received
            || GetState(&r.action).job::<State>() != Some(State::QuakeArea)
            || p.index != WAVE
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !p.direction.horizontal()
            || p.position[2] != 0
            || p.data.len() != 2
        {
            return Ok(false);
        }
        let (parameter, data) = Self::wave_data(r, m)?;
        if parameter != p.parameter || p.data.as_slice() != data {
            return Ok(false);
        }
        self.create(
            r,
            w,
            StationaryObjectPacket {
                identity: p.identity,
                owner: p.owner,
                position: p.position,
                parameter,
                direction: p.direction,
                index: WAVE,
                data,
            },
            now,
            true,
        )?;
        self.received = true;
        self.land(r, w, fx)?;
        Ok(true)
    }

    /// 7620F5、76254D、762DA2 使用主体时钟。按周期只清一次命中记录，末击单独换攻击列和暴击。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let action = GetState(&r.action);
        if action != Action::DashAttack && !handles(action) {
            return Ok(());
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let frame = GetCurrentFrameIndex(&body);
        if action == Action::DashAttack {
            if !self.moved && frame >= 4 {
                basic::decelerate(r, 0, self.dash_smash[0], self.dash_smash[1])?;
                basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])?;
                self.moved = true;
            }
            if !self.smacked && frame >= 5 {
                r.resources.install_attack_info(Some(self.dash_attack))?;
                self.smacked = true;
            }
            return Ok(());
        }
        match action.job::<State>() {
            Some(State::LuckyStraight) => {
                let clock = GetCurrentAnimation(&r.resources.motions)
                    .context("missing LuckyStraight motion")?
                    .1;
                if self
                    .timer
                    .isOnEvent(clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms()))
                {
                    r.resources.motions.hit_history.reset_for_attack();
                    if self.timer.count() >= self.timer.getEventMaxCount() {
                        let skill = &r.skills.skills[&STRAIGHT];
                        let attack = &mut r.resources.motions.attack;
                        SetCurrentAttacknBackForce(attack, GetIntData(skill, 2, Some(m)));
                        SetCurrentAttacknUpForce(attack, GetIntData(skill, 3, Some(m)));
                        basic::set_skill_damage(
                            attack,
                            GetAttackBonusRate(skill, 1, Some(m)),
                            GetPower(skill, 5, Some(m)),
                        )?;
                        // 762EDB → 46F31B 为 fadd，保留 76CD17 的精通和装备增量。
                        attack.critical_hit +=
                            GetLevelData(skill, 3, skill.level, Some(m)) as f32 * 0.1;
                    }
                }
                if !self.moved && frame >= 1 {
                    self.moved = true;
                    basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])?;
                    r.resources.play("LSTRAIGHT");
                }
                if !self.smacked && frame >= 3 {
                    self.smacked = true;
                    self.attach(r, fx, 2, [121, -60])?;
                } else if frame >= 6 {
                    fx.animations[self.layers + 2].attached = false;
                }
            }
            Some(State::QuakeArea) => {
                if !self.smacked && frame == 4 {
                    let (motion, _) = GetCurrentAnimation(&r.resources.motions)
                        .context("missing QuakeArea motion")?;
                    let offset = r
                        .resources
                        .motions
                        .weapon_attack_boxes(motion, 4)
                        .fold(-200, |z, b| z.max(-b[2]));
                    self.attach(r, fx, 0, [0, offset])?;
                    self.smacked = true;
                    r.resources.play("PR_3ATK");
                    r.resources.play("QA_ATK");
                }
                if !self.landed && frame < 5 && r.vertical_motion == AxisMotionState::Blocked {
                    self.land(r, w, fx)?;
                    if IsMyControlObject(r)
                        && w.permits_creation(r.network_identity.map(Key::Character), WAVE.into())
                    {
                        let (parameter, data) = Self::wave_data(r, m)?;
                        let [x, y, z] = r.position();
                        let right = GetDirection(&r.resources) == Direction::Right;
                        self.create(
                            r,
                            w,
                            StationaryObjectPacket {
                                owner: r.network_identity,
                                identity: [u16::MAX, 0],
                                index: WAVE,
                                parameter,
                                direction: right.into(),
                                position: [
                                    (x + if right { 38 } else { -38 }) as i16,
                                    y as i16,
                                    z as i16,
                                ],
                                data,
                            },
                            r.resources.now_ms,
                            false,
                        )?;
                    }
                }
            }
            _ => {}
        }
        if body.finished && IsMyControlObject(r) {
            AddSetStatePacketActiveObject(&mut r.queue, Action::Standing, vec![], 0, true);
        }
        Ok(())
    }

    /// 76BDF0…76BE4A 只有落凤锤返回站立才排保护事件，受击打断不得启动。所有附层跟随动作撤下。
    pub(in crate::jobs) fn exit(
        &mut self,
        r: &mut CharacterRuntime,
        next: Action,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if !handles(GetState(&r.action)) {
            return Ok(());
        }
        if GetState(&r.action).job::<State>() == Some(State::QuakeArea) && next == Action::Standing
        {
            let duration = GetIntData(&r.skills.skills[&QUAKE], 3, Some(m));
            r.start_defense_event(DefenseEvent::DisableDamageBox, duration)?;
        }
        self.timer.reset();
        for layer in &mut fx.animations[self.layers..self.layers + FX.len()] {
            layer.attached = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
