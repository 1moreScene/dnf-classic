//! CNGunner 状态 20 的 BBQ 和状态 26 的重火器共用装配、发射、收招。
use crate::jobs::constants::gunner as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::attack::SetAttackInfoHitDelayRateDamager;
use crate::global::animation::{AnimationSetPause, GetCurrentAnimation, SetfRotateAngle};
use crate::global::attack::{GetCurrentAttackBonusRate, SetCurrentAttacknUpForce};
use crate::global::motion::{GetUniformVelocity, IsMovablePosCollisionObject};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
use super::GunnerState;
use crate::{
    character::{
        StateRequest, StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::{CommonActionControl, CommonCommandMatches},
        charge::{ChargeInput, ChargeTime, SkillHold},
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        repeat_input::RepeatInput,
        runtime::CharacterRuntime,
        runtime_resources::{ActionOutput, CharacterResources},
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        state::{CharacterState, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    numeric::truncate_i32,
    particle::Emitter,
    particle_scene::{GraphicSource, ParticleScene},
    passive_object::{
        EffectClip, ObjectDefinition, ObjectEmitter, ObjectFactory, ObjectSpawn, ObjectWorld,
        PassiveObject, StationaryCreation, heavy::FireClips,
    },
    random::{interpolate_curve, interpolate_range},
    skill::{CNRDSkill, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{
    PassiveObjectPacket, SkillEffectPacket, StationaryObjectPacket, passive_network,
};
use dnf_pvf::Archive;
use std::{collections::BTreeSet, sync::Arc};

#[path = "../bomb/mod.rs"]
mod launcher_bomb;

/// 状态 26 的第二项。再次发送同一续段时，由当前 Stage 判断是否收招。
pub(super) const DRAW_WEAPON: i32 = 0;
pub(super) const ADVANCE_WEAPON: i32 = 1;

use launcher_bomb::{Bombs, STINGER};
pub(crate) use launcher_bomb::URANIUM;
pub(in crate::jobs::gunner) use crate::jobs::constants::gunner::GATLING;
use crate::jobs::constants::gunner::FLAME_THROWER as FLAME;
pub(in crate::jobs) const STEYR_SHELL: u16 = 22203;
pub(super) const FLAME_OBJECT: u16 = 22201;
pub const BOOST_OBJECT: u16 = 22204;
pub(super) use crate::jobs::constants::gunner::BBQ;
use crate::jobs::constants::gunner::FLAME_THROWER_BOOST as BOOST;
pub(crate) use crate::jobs::constants::gunner::STEYR;
#[path="../steyr/mod.rs"]
mod launcher_steyr;
#[cfg(test)]
#[path = "heavy_test.rs"]
mod tests;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    Knee,
    Caught,
    Draw,
    Firing,
    End,
}
pub(in crate::jobs) struct Heavy {
    bombs: Option<Bombs>,
    female: bool,
    laser: Option<super::launcher_laser::Laser>,
    pub(super) draw_atk: super::launcher::DrawAttack,
    pub(in crate::jobs) steyr: launcher_steyr::Steyr,
    knee: u32,
    layers: Vec<EffectClip>,
    slots: Option<std::ops::Range<usize>>,
    flashes: [EffectClip; 4],
    shots: [ObjectEmitter; 3],
    shells: Arc<GraphicSource>,
    flame: Arc<ObjectDefinition>,
    focus: Arc<ObjectDefinition>,
    focused_fire: Arc<FireClips>,
    fire: Arc<FireClips>,
    fire_object: Option<u32>,
    charge: ChargeInput,
    repeat: RepeatInput,
    commands: CommonCommandMatches,
    stream: Option<Emitter>,
    stage: Stage,
    skill: i32,
    up: bool,
    max_time: i32,
    interval: i32,
    count: i32,
    maximum: i32,
    pending: Option<[u16; 2]>,
    caught: super::GrabShotTarget<([u16; 2], i32)>,
    close: std::sync::OnceLock<bool>,
    impact_ms: std::sync::Mutex<Option<i32>>,
    bounce: EffectClip,
    bounced: bool,
    pub(in crate::jobs) notification: Option<SkillEffectPacket<1>>,
}

/// 722593 的 26 是职业状态，不能与其它职业同号状态交叉判断。
fn state() -> CharacterState {
    CharacterState::for_job(GunnerState::SubWeapon)
}

use crate::global::network::GetObjectId;

/// 70F4D6…70F4EB 保留原除法、乘法与截断次序。
pub(super) fn draw_rate(duration: i32, draw: i32, speed: i32) -> i32 {
    truncate_i32(f64::from(duration) / f64::from(draw) * f64::from(speed))
}

/// 5D1114…5D1155 每次受击重新计时。第 50ms 仍在窗口内，向前和向上各偏移 3。
fn impact_offset(at: Option<i32>, now: i32) -> i32 {
    if at.is_some_and(|start| (0..=50).contains(&now.wrapping_sub(start))) {
        3
    } else {
        0
    }
}

/// 5D0F18…5D1114，受体的高度只修正 Z。靠墙时先按弧线到中间点，再直线移动 40ms。
fn aerial_offset(close: bool, age: i32, height: i32) -> [i32; 3] {
    let half = height / 2;
    if close && age >= 610 {
        return [
            GetUniformVelocity(128., 150., age - 610, 40),
            -1,
            GetUniformVelocity((188 - half) as f32, (155 - half) as f32, age - 610, 40),
        ];
    }
    let (x, y, z, rise, fall, apex) = if close {
        (128., -1., 188 - half, 410, 200, 50)
    } else {
        (214., 0., 220 - half, 540, 250, 40)
    };
    let top = (z + apex) as f32;
    let dz = if age < rise {
        interpolate_curve(0., top, age, rise, true)
    } else {
        interpolate_curve(top, z as f32, age - rise, fall, false)
    };
    [
        GetUniformVelocity(0., x, age, rise + fall),
        GetUniformVelocity(0., y, age, rise + fall),
        truncate_i32(dz),
    ]
}

impl Heavy {
    /// 完整技能装配时按原表登记重火器拔击与男枪潜能爆发附层，保留等级重算前的实例检查。
    pub(in crate::jobs) fn load_attachments(
        &mut self,
        archive: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        self.draw_atk.load(archive, r, self.female)?;
        if !self.female && GetSkill(&r.skills, super::launcher::MIRACLE_VISION).is_some() {
            super::launcher::load_buff(archive, fx, r.resources.now_ms)?;
        }
        Ok(())
    }

    /// 7060B0 的武器两层与 70F52E 的枪口常驻层分别装载。每个时钟属于角色或具体 OBJ。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        female: bool,
    ) -> Result<Self> {
        let bombs = Some(Bombs::load(a, r, female)?);
        let res = &mut r.resources;
        for i in [11, 17, 18, 19, 20, 23, 24] {
            res.motions.load_extra(a, i, res.now_ms)?;
        }
        let knee = res
            .load_attack(
                a,
                crate::character::motion_player::AttackSelection::Extra(1),
            )?
            .context("missing AerialKnee ATK")?;
        // 70615B 在武器目录之后、方向名之前插入 AT。编译期保留完整路径供 EffectClip 共享。
        macro_rules! rapid {
            ($weapon:literal, $name:literal) => {
                if female {
                    concat!(
                        "character/gunner/effect/animation/subweapon/",
                        $weapon,
                        "/at",
                        $name,
                        ".ani"
                    )
                } else {
                    concat!(
                        "character/gunner/effect/animation/subweapon/",
                        $weapon,
                        "/",
                        $name,
                        ".ani"
                    )
                }
            };
        }
        let layers = [
            rapid!("gatling", "frontrapid1a"),
            rapid!("gatling", "frontrapid1b"),
            rapid!("gatling", "frontrapid2a"),
            rapid!("gatling", "frontrapid2b"),
            rapid!("gatling", "uprapid1a"),
            rapid!("gatling", "uprapid1b"),
            rapid!("gatling", "uprapid2a"),
            rapid!("gatling", "uprapid2b"),
            rapid!("flamethrower", "frontrapid1a"),
            rapid!("flamethrower", "frontrapid1b"),
            rapid!("flamethrower", "frontrapid2a"),
            rapid!("flamethrower", "frontrapid2b"),
            "character/gunner/effect/animation/gatlinggunshootfront.ani",
            "character/gunner/effect/animation/gatlinggunshootup.ani",
            "character/gunner/effect/animation/gatlinggunoverheat.ani",
            "character/gunner/effect/animation/gatlingoverheat.ani",
            if female {
                "character/gunner/effect/animation/subweapon/flamethrower/body_glow_woman.ani"
            } else {
                "character/gunner/effect/animation/subweapon/flamethrower/body_glow_man.ani"
            },
            "character/gunner/effect/animation/subweapon/flamethrower/weapon_glow.ani",
            rapid!("flamethrowerboost", "frontrapid1a"),
            rapid!("flamethrowerboost", "frontrapid1b"),
            rapid!("flamethrowerboost", "frontrapid2a"),
            rapid!("flamethrowerboost", "frontrapid2b"),
            rapid!("flamethrowerboost", "weapon_glow"),
            "character/gunner/effect/animation/subweapon/flamethrowerboost/weapon_glow_manonly.ani",
            rapid!("steyrheavyrifle", "frontonce1a"),
            rapid!("steyrheavyrifle", "frontonce1b"),
            rapid!("steyrheavyrifle", "frontonce2a"),
            rapid!("steyrheavyrifle", "frontonce2b"),
            "character/gunner/effect/animation/shooteffect/steyrshoot.ani",
            if female {
                "character/gunner/effect/animation/hitonsubweaponat.ani"
            } else {
                "character/gunner/effect/animation/hitonsubweapon.ani"
            },
        ]
        .into_iter()
        .map(|path| EffectClip::load(a, path))
        .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            female,
            draw_atk: Default::default(),
            steyr: launcher_steyr::Steyr::load(a, female)?,
            laser: Some(super::launcher_laser::Laser::load(a, r, female)?),
            bombs,
            knee,
            layers,
            slots: None,
            flashes: [
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/gatlingshootfront1.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/gatlingshootfront2.ani",
                )?,
                EffectClip::load(a, "character/gunner/effect/animation/gatlingshootup1.ani")?,
                EffectClip::load(a, "character/gunner/effect/animation/gatlingshootup2.ani")?,
            ],
            shots: [
                ObjectEmitter::load(a, "character/gunner/particle/subweapon/gatlingfront.ptl")?,
                ObjectEmitter::load(a, "character/gunner/particle/subweapon/gatlingup.ptl")?,
                ObjectEmitter::load(a, "character/gunner/particle/subweapon/gatlingaerial.ptl")?,
            ],
            shells: crate::global::particle::CreateParticleCreater(a, "character/gunner/effect/particle/gatlingshell.ptl")?,
            flame: ObjectDefinition::load(a, u32::from(FLAME_OBJECT))?.into(),
            fire: FireClips::load(a)?,
            focus: ObjectDefinition::load(a, u32::from(BOOST_OBJECT))?.into(),
            focused_fire: FireClips::focused(a)?,
            fire_object: None,
            charge: Default::default(),
            repeat: Default::default(),
            commands: CommonCommandMatches {
                attack: false,
                skill: false,
                jump: false,
                dash: [false; 2],
            },
            stream: None,
            stage: Stage::Idle,
            skill: crate::skill::NO_SKILL,
            up: false,
            max_time: 0,
            interval: 0,
            count: 0,
            maximum: 0,
            pending: None,
            caught: super::GrabShotTarget::Empty,
            close: Default::default(),
            impact_ms: Default::default(),
            bounce: EffectClip::load(a, "common/hiteffect/animation/knocksmall.ani")?,
            bounced: false,
            notification: None,
        })
    }

    /// 70D7B0 只有 14 复用膝撞，其余 20 仍用职业初始技能入口。
    pub(in crate::jobs) fn handles(&self, e: &ActionEntryRequest) -> bool {
        self.laser.is_some() && super::launcher_laser::handles(e)
            || e.state == state()
            || e.state.job::<GunnerState>() == Some(GunnerState::AerialKnee)
                && e.arguments.first() == Some(&BBQ)
    }
    /// 70C6EE 正在持有球或激光的角色需要先退出动作，再清空本房的物件身份。
    pub(in crate::jobs) fn laser_active(&self)->bool {self.laser.as_ref().is_some_and(|l|l.active())}
    /// 721805 在确认后等待 200ms，不由膝撞最后一帧提前结束。
    pub(in crate::jobs) fn confirmed(&self) -> bool {
        self.stage == Stage::Caught
    }
    /// 722720 接受普攻和技能再次匹配，均不再次扣费。
    pub(in crate::jobs) fn firing_gatling(&self) -> bool {
        self.skill == GATLING && self.stage == Stage::Firing
    }
    /// 702A7B…702ABA 在 12 的射击阶段同步开放 +2304、+2330 和技能指令。
    pub(in crate::jobs) fn prepare_commands(&self, r: &mut CharacterRuntime) -> Result<()> {
        use crate::character::skill_availability::BasicCommand;
        if self.firing_gatling() && crate::global::state::GetPauseType(&r.movement) != PauseKind::Full {
            r.set_follow_up_commands(GATLING, 0, &[BasicCommand::Attack, BasicCommand::Jump])?;
        }
        Ok(())
    }

    /// 72297D 只对火焰保留发动键组，格林机枪是重复按键。
    pub(in crate::jobs) fn skill_hold(&self, r: &CharacterRuntime, id: i32) -> Option<SkillHold> {
        if id == STINGER && self.bombs.is_some() {
            return Some(self.stinger_hold(r));
        }
        if let Some(hold) = self.laser.as_ref().and_then(|laser| laser.hold(r, id)) {
            return Some(hold);
        }
        (matches!(id, FLAME | BOOST)).then(|| {
            if self.skill == id && matches!(self.stage, Stage::Draw | Stage::Firing) {
                SkillHold::active(
                    if self.stage == Stage::Firing {
                        self.elapsed(r)
                    } else {
                        0
                    },
                    self.max_time,
                )
            } else {
                SkillHold::default()
            }
        })
    }
    /// 728F90 以状态计时乘实际动画速率，停顿区间由角色公共时钟扣除。
    fn elapsed(&self, r: &CharacterRuntime) -> i32 {
        ChargeTime::elapsed(&r.resources).wrapping_mul(r.movement.animation_rate) / 1000
    }
    /// 7224F8 顺序来自 FE81A4。格林机枪一秒内无再次发动、跳跃键或到期均切换收招。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if let Some(laser) = &mut self.laser
            && laser.process(&self.charge, input, queue, held, res)?
        {
            return Ok(true);
        }
        if basic::ground_skill_allowed(c) {
            for id in [GATLING, FLAME, BOOST, skill_id::LASER_RIFLE, STEYR, STINGER] {
                if id == skill_id::LASER_RIFLE && self.laser.is_none() || id == STINGER && self.bombs.is_none() {continue;}
                if id == STINGER && c.state == CharacterState::NormalAttack {continue;}
                if self.charge.matched(input, id)?
                    && basic::request_matched_skill(input, queue, id, state(), &[id, DRAW_WEAPON])?
                {
                    return Ok(true);
                }
            }
            if self.laser.is_some() && self.charge.matched(input, skill_id::EXTRUDER)?
                && basic::request_matched_skill(input, queue, skill_id::EXTRUDER, CharacterState::for_job(GunnerState::Extruder), &[super::launcher_laser::EXTRUDER_READY])?
            {
                return Ok(true);
            }
        } else if c.state == state() && self.stage == Stage::Firing {
            let release = match self.skill {
                FLAME | BOOST => !self.charge.held(input, held, res),
                GATLING => {
                    let commands = &self.commands;
                    if commands.attack || input.match_skill(GATLING)?.is_some() {
                        self.repeat.press(res.now_ms);
                    }
                    commands.jump
                        || (ChargeTime::elapsed(res) >= 1000 && self.repeat.rate(res.now_ms) < 1.)
                }
                _ => false,
            };
            if release {
                AddSetStatePacketActiveObject(queue, state(), vec![self.skill, ADVANCE_WEAPON], 0, true);
            }
        }
        Ok(false)
    }
    /// 70B9D8…70BA1E 的绑定仅可在 14 的两段之间保留，拔枪或射击被打断时撤销附层和发射器。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        next: &StateRequest,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if let Some(laser) = &mut self.laser {
            laser.leave(r, next, e, w)?;
        }
        self.clear_layers(e);
        if self.stage == Stage::Idle {
            return Ok(());
        }
        if self.skill == STINGER {
            self.leave_stinger(w, e);
        }
        if matches!(self.skill,FLAME | BOOST) && self.stage == Stage::Firing {
            if let Some(id) = self.fire_object.take()
                && let Some(o) = w.instances.iter_mut().find(|o| o.id == id && !o.dead)
            {
                o.detach_flame();
            }
            r.resources.outputs.push(ActionOutput::StopSoundGroup(19));
        }
        self.stream = None;
        let continues = next.state == state() && next.arguments.first() == Some(&self.skill);
        let confirm = self.stage == Stage::Knee
            && next.state.job::<GunnerState>() == Some(GunnerState::AerialKnee)
            && matches!(next.arguments.as_slice(), [BBQ, _, _]);
        if !continues && !confirm {
            self.pending = None;
            self.caught = super::GrabShotTarget::Empty;
            self.stage = Stage::Idle;
        }
        Ok(())
    }

    /// 70F21D 选择本次阶段。第二次收到相同的 [skill,1] 时才进入冷却动作。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if entry.state == state() && entry.arguments.first() == Some(&STINGER) {
            return self.enter_stinger(r, entry, m, e, w);
        }
        if super::launcher_laser::handles(&entry) {
            let laser = self.laser.as_mut().context("missing launcher resources")?;
            let draw = entry.state == state() && entry.arguments.as_slice() == [skill_id::LASER_RIFLE, DRAW_WEAPON];
            laser.enter(r, entry, m, e, w)?;
            if draw {
                super::launcher::draw_attack(r, m, &self.draw_atk, skill_id::LASER_RIFLE, laser.draw_layers())?;
                self.attach_draw(r, e, skill_id::LASER_RIFLE, false, 0)?;
            }
            return Ok(());
        }
        if entry.state != state() {
            return self.knee(r, entry, m);
        }
        let &[id, phase] = entry.arguments.as_slice() else {
            anyhow::bail!("invalid SubWeapon state")
        };
        ensure!(
            matches!(id, GATLING | FLAME | BBQ | BOOST | STEYR)
                && (phase == DRAW_WEAPON
                    || phase == ADVANCE_WEAPON
                        && self.skill == id
                        && matches!(self.stage, Stage::Draw | Stage::Firing)),
            "invalid SubWeapon phase"
        );
        let end = phase == ADVANCE_WEAPON && self.stage == Stage::Firing;
        ensure!(
            id != BBQ || self.caught.shot().is_some() && !end,
            "missing BBQ target"
        );
        self.skill = id;
        if phase == DRAW_WEAPON {
            self.up = id == BBQ;
        }
        let motion = if id == STEYR {17} else if self.up { 23 } else { 19 } + phase as usize;
        let time = ChargeTime::elapsed(&r.resources);
        basic::begin_extra(r, motion, None)?;
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned SubWeapon skill")?;
        let mut rate = 1000;
        let now = r.resources.now_ms;
        self.stage = if phase == DRAW_WEAPON {
            let duration = GetCurrentAnimation(&r.resources.motions)
                .context("missing SubWeapon body")?
                .1
                .clip
                .duration_ms();
            let draw = match id {
                GATLING => GetLevelData(s, 1, s.level, Some(m)),
                FLAME | BOOST => GetIntData(s, 1, Some(m)),
                STEYR => GetLevelData(s, 2, s.level, Some(m)),
                _ => duration,
            };
            ensure!(draw > 0, "invalid SubWeapon draw duration");
            let speed = if id == BBQ {
                1000
            } else {
                r.resources.attributes.jump_attack_speed
            };
            // 70F4D6 先求主体时长与拔枪时长之比，再乘来源 3 的已结算攻速。
            rate = draw_rate(duration, draw, speed);
            self.max_time = 0;
            match (id, self.female) {
                (GATLING, true) => r.resources.play("FG_GATTLING"),
                (GATLING, false) => r.resources.play("GN_GATTLING"),
                (FLAME, true) => r.resources.play("FG_FGUN"),
                (FLAME, false) => r.resources.play("GN_FLAMETHROWER"),
                (BOOST,true) => r.resources.play("FG_FIRE"),
                (STEYR,true) => r.resources.play("FG_STEYR"),
                (BOOST,false) => r.resources.play("R_GN_FLAMETHROWER_SHOT"),
                (STEYR,false) => r.resources.play("GN_STEYR"),
                _ => {}
            }
            r.resources.play("SUBWEAPON_DRAW");
            r.resources.sound_at_frame(3, "SUBWEAPON_GRAB");
            Stage::Draw
        } else if end {
            let base = GetIntData(s, i32::from(id == GATLING), Some(m));
            self.max_time = GetUniformVelocity(0., base as f32, time, self.max_time);
            if id == GATLING {
                r.resources.play("MACHINEGUN_OVERHIT");
            }
            Stage::End
        } else {
            self.count = 0;
            match id {
                GATLING => {
                    let freq = GetIntData(s, 0, Some(m));
                    ensure!(freq > 0, "invalid Gatling frequency");
                    self.max_time = GetLevelData(s, 2, s.level, Some(m));
                    self.interval = 1000 / freq;
                    self.maximum = freq.wrapping_mul(self.max_time) / 1000;
                    self.repeat.reset(now);
                    self.stream = Some(Emitter::new(now));
                }
                STEYR => {},
                BBQ => {
                    self.interval = 100;
                    self.maximum = GetIntData(s, 0, Some(m));
                    self.max_time = self.maximum.wrapping_mul(self.interval).wrapping_add(200);
                    self.stream = Some(Emitter::new(now));
                }
                _ => {
                    self.max_time = GetLevelData(s, 1, s.level, Some(m));
                    r.resources.play("FLAMETHROWER_FIRE");
                    r.resources
                        .outputs
                        .push(ActionOutput::StatusLoop("FLAMETHROWER_LOOP".into(), 19));
                }
            }
            Stage::Firing
        };
        r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32; 2],
            [1000, rate],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        basic::finish_motion(r, entry)?;
        if end {
            r.resources.motions.seek_frame(0, now)?;
            r.resources.motions.set_paused(true, now)?;
        }
        self.attach_layers(r, e, 0)?;
        if self.stage == Stage::Draw {
            let first = self.weapon_slot();
            super::launcher::draw_attack(r,m,&self.draw_atk,id,[&self.layers[first], &self.layers[first+1]])?;
        }
        if id == STEYR && self.stage == Stage::Firing {
            return self.launch_steyr(r,m,w);
        }
        if matches!(id,FLAME | BOOST)
            && self.stage == Stage::Firing
            && IsMyControlObject(r)
            && w.permits_creation(r.network_identity.map(crate::action::Key::Character), u32::from(self.flame_index()))
        {
            let [x, y, z] = r.position();
            let right = GetDirection(&r.resources) == MovementDirection::Right;
            // 710678…7106D0 调 +2CC 之前按职业和武器选择喷口相对坐标。
            let [dx, dz] = match (id, self.female) {
                (BOOST, true) => [158, 60],
                (BOOST, false) => [176, 88],
                (_, true) => [144, 65],
                (_, false) => [161, 78],
            };
            self.spawn_flame(
                r,
                m,
                w,
                [x + if right { dx } else { -dx }, y, z + dz],
                right,
                None,
            )?;
        }
        // 71074F 在物件创建之后、控制席和接收席共用的移动入口取本次等级列。
        if id == BOOST && self.stage == Stage::Firing {
            let skill = &r.skills.skills[&id];
            let speed = GetLevelData(skill, 3, skill.level, Some(m));
            super::launcher::focus_movement(r, speed)?;
        }
        Ok(())
    }

    /// 70D8C0 使用技能四的伤害和速度。BBQ 不装膝撞附层，也不读取前方向。
    fn knee(
        &mut self,
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        ensure!(
            GetSkillLevel(&r.skills, BBQ) > 0,
            "unlearned BBQ"
        );
        let confirmed = match e.arguments.as_slice() {
            [BBQ] => None,
            &[BBQ, n, id] => {
                let id = [u16::try_from(n)?, u16::try_from(id)?];
                ensure!(
                    self.stage == Stage::Knee && self.pending == Some(id),
                    "invalid BBQ contact"
                );
                Some(id)
            }
            _ => anyhow::bail!("invalid BBQ knee"),
        };
        basic::begin_motion(r, 11, self.knee)?;
        let speed = if confirmed.is_none() {
            let s = GetSkill(&r.skills, skill_id::AERIAL_KNEE).context("missing knee skill")?;
            basic::set_skill_damage(
                &mut r.resources.motions.attack,
                GetAttackBonusRate(s, 0, Some(m)),
                GetPower(s, 3, Some(m)),
            )?;
            SetCurrentAttacknUpForce(
                &mut r.resources.motions.attack,
                GetLevelData(s, 2, s.level, Some(m)),
            );
            r.resources
                .play(if self.female { "R_FG_BBQ" } else { "R_GN_BBQ" });
            1. + GetLevelData(s, 1, s.level, Some(m)) as f32 * 0.01
        } else {
            1.
        };
        self.pending = None;
        self.skill = BBQ;
        self.caught = confirmed.map_or(super::GrabShotTarget::Empty, |id| {
            super::GrabShotTarget::Held((id, r.resources.now_ms))
        });
        self.close.take();
        *self.impact_ms.get_mut().unwrap() = None;
        self.bounced = false;
        self.stage = if confirmed.is_some() {
            Stage::Caught
        } else {
            Stage::Knee
        };
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
        r.movement.SetStaticSpeedInfo(
            [if confirmed.is_some() { 0 } else { 3 }; 2],
            [1000; 2],
            [speed; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::finish_motion(r, e)?;
        if self.confirmed() {
            r.resources.motions.seek_frame(2, r.resources.now_ms)?;
        }
        Ok(())
    }

    /// 70A6A7 只响应尚未确认的膝撞，在控制端把组合身份拆成两个整数发布。
    pub(in crate::jobs) fn contact(&mut self, r: &mut CharacterRuntime, id: [u16; 2]) {
        if IsMyControlObject(r)
            && self.trying(r)
            && self.pending.is_none()
            && AddSetStatePacketActiveObject(
                &mut r.queue,
                GetState(&r.action),
                vec![BBQ, id[0].into(), id[1].into()],
                4,
                true,
            )
        {
            self.pending = Some(id);
        }
    }
    /// 与正常膝撞共享状态号，技能四不能进入此处。
    pub(in crate::jobs) fn trying(&self, r: &CharacterRuntime) -> bool {
        self.stage == Stage::Knee
            && GetState(&r.action).job::<GunnerState>() == Some(GunnerState::AerialKnee)
    }
    /// 远端先由场景核验接触与阵营，再关联 05 的两段身份。
    pub(in crate::jobs) fn bind_peer(&mut self, r: &CharacterRuntime, id: u32) -> bool {
        if !self.trying(r) || IsMyControlObject(r) {
            return false;
        }
        self.pending = Some(crate::character::grab::Grab::target_identity(id as i32));
        true
    }
    /// 20 → 26 → 26 之间传递同一目标，普通回收不依赖创建者的当前动作。
    pub(in crate::jobs) fn target(&self) -> Option<u32> {
        self.caught.held().map(|(id, _)| GetObjectId(id))
    }
    /// 9447B5 → 946D55 → 729440，受体当前有效的拘束接收 13，包括 STUCK 与其他攻击者。
    pub(in crate::jobs) fn impact(&self, id: u32, now_ms: i32) {
        if self.target() == Some(id) {
            *self.impact_ms.lock().unwrap() = Some(now_ms);
        }
    }
    /// 受体死亡或离场时解绑，不能让新对象沿用旧的抓取关系。
    pub(in crate::jobs) fn lost(&mut self, id: u32, controlling: bool) {
        if self.target() == Some(id) {
            self.caught.release(controlling);
        }
    }
    /// 5D11C0…5D12D3 只在绑定时用受体的底面试探一次，随后位移与子弹共用 +37AC。
    pub(in crate::jobs) fn check_wall(
        &self,
        r: &CharacterRuntime,
        map: &crate::world::CNRDMap,
        mut foot: crate::world::CollisionFootprint,
        floating_height: i32,
    ) {
        if self.caught.held().is_some() {
            self.close.get_or_init(|| {
                let [x, y, _] = r.position();
                foot.position = [
                    x + if GetDirection(&r.resources) == MovementDirection::Right {
                        214
                    } else {
                        -214
                    },
                    y,
                    0,
                ];
                !IsMovablePosCollisionObject(map, &foot, floating_height, &[])
            });
        }
    }
    /// 5D11C0、5D0EB0 的常规落点以枪手为基准，Z 扣受体身高一半。
    pub(in crate::jobs) fn follow(
        &self,
        r: &CharacterRuntime,
        id: u32,
        _origin: [i32; 3],
        height: i32,
    ) -> Option<[i32; 3]> {
        let (target, start) = self.caught.held()?;
        if GetObjectId(target) != id || r.hp.dead {
            return None;
        }
        let [x, y, z] = r.position();
        let age = r.resources.now_ms.wrapping_sub(start);
        let [dx, dy, dz] = aerial_offset(self.close.get() == Some(&true), age, height);
        let shift = impact_offset(*self.impact_ms.lock().unwrap(), r.resources.now_ms);
        Some([
            x + if GetDirection(&r.resources) == MovementDirection::Right {
                dx + shift
            } else {
                -dx - shift
            },
            y + dy,
            z + dz + shift,
        ])
    }
    /// 706AEC 和 706AFF 写入受击状态的第四、五个参数。
    pub(in crate::jobs) fn release_speed(&self) -> [i32; 2] {
        [100, 10]
    }

    /// 70633D 前十二项是主动画的有序附层，枪口、过热和发光仍走独立效果。
    pub(in crate::jobs) fn equipment_slots(&self) -> std::ops::Range<usize> {
        if self.skill == STINGER && self.stage != Stage::Idle {
            return self.stinger_slots();
        }
        if let Some(slots) = self.laser.as_ref().and_then(|laser| laser.equipment_slots()) {
            return slots;
        }
        self.slots.as_ref().map_or(0..0, |slots| {
            let start=slots.start+self.weapon_slot();
            start..start+2
        })
    }
    /// 7060B0 按武器与方向选出第一层，第二层紧随其后。
    fn weapon_slot(&self)->usize {
        (match self.skill {
            STEYR => 24, BOOST => 18, FLAME => 8,
            _ if self.up => 4, _ => 0,
        }) + 2 * usize::from(self.stage != Stage::Draw)
    }
    /// 710666 选择静止喷口的对象号。两种火焰均以角色为攻击来源。
    fn flame_index(&self)->u16 {if self.skill == BOOST {BOOST_OBJECT} else {FLAME_OBJECT}}
    /// 附层只使用首次登记的槽，不能按图名清除同伴或其它技能的图形。
    fn clear_layers(&self, e: &mut PlayerEffects) {
        if let Some(range) = self.slots.clone() {
            for layer in &mut e.animations[range] {
                layer.removeLayerAnimation();
            }
        }
    }
    /// 710091、7083CF 传入屏幕坐标偏移。71D6B8 共用此修正，世界 Z 与屏幕纵轴方向相反。
    fn muzzle_offset(&self) -> [i32; 2] {
        if self.female {
            [-22, if self.up { 18 } else { 13 }]
        } else {
            [0; 2]
        }
    }
    /// 71D98C 的女枪手分支覆盖 X、Z 两个寄存器，保留先前取得的 Y。450D40 直接写入 PTL。
    fn shell_origin(&self, [x, y, z]: [i32; 3], right: bool) -> [i32; 3] {
        if self.female {
            let [dx, dy] = self.muzzle_offset();
            [if right { dx } else { -dx }, y, -dy]
        } else {
            let [u, v] = if self.up { [79, 86] } else { [77, 64] };
            [x + if right { u } else { -u }, y, z + v]
        }
    }
    /// 激光、刺弹与两种喷火器共享同一个拔击附层，允许先从任意入口进入。
    fn reserve_slots(&mut self, now: i32, e: &mut PlayerEffects) -> Result<()> {
        if self.slots.is_none() {
            let start = e.animations.len();
            for clip in &self.layers {
                e.animations.push(EffectAnimation::detached(clip.path.into(), 1, clip.start(now)?));
            }
            self.slots = Some(start..e.animations.len());
        }
        Ok(())
    }

    /// 707114…707347 设置拔击附层的局部偏移和角度。方向切换只恢复已过时间。
    fn attach_draw(&mut self, r: &CharacterRuntime, e: &mut PlayerEffects, id:i32, up:bool, elapsed:i32) -> Result<()> {
        if id == BBQ || GetSkillLevel(&r.skills, crate::jobs::gunner::HIT_ON_SUB_WEAPON) <= 0 {
            return Ok(());
        }
        let now = r.resources.now_ms;
        self.reserve_slots(now, e)?;
        let slot = self.slots.as_ref().unwrap().start + 29;
        let layer = &mut e.animations[slot];
        layer.offset = match (id, self.female, up) {
            (STEYR, true, _) => [3, 22],
            (STEYR, false, _) => [23, 19],
            (skill_id::LASER_RIFLE, true, _) => [-3, 5],
            (skill_id::LASER_RIFLE, false, _) => [27, -3],
            (FLAME | BOOST, true, _) => [16, 19],
            (FLAME | BOOST, false, _) => [22, 0],
            (GATLING, true, true) => [95, 15],
            (GATLING, true, false) => [10, 40],
            (GATLING, false, true) => [105, 0],
            (GATLING, false, false) => [35, 30],
            (STINGER, true, _) => [60, 6],
            (STINGER, false, _) => [70, 0],
            _ => anyhow::bail!("invalid draw weapon"),
        };
        layer.animation = self.layers[29].start(now)?;
        if id == STINGER || id == GATLING && up {
            SetfRotateAngle(&mut layer.animation, std::f32::consts::FRAC_PI_4);
        }
        layer.animation.seek_elapsed(elapsed, now)?;
        layer.attached = true;
        Ok(())
    }

    /// 70633D 将两个武器层同步到主体延迟，708376 保留射击方向切换前的已过时间。
    fn attach_layers(
        &mut self,
        r: &CharacterRuntime,
        e: &mut PlayerEffects,
        elapsed: i32,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let first = self.weapon_slot();
        self.reserve_slots(now, e)?;
        self.clear_layers(e);
        let slots = &mut e.animations[self.slots.clone().unwrap()];
        let motion = &GetCurrentAnimation(&r.resources.motions)
            .context("missing rapid motion")?
            .1
            .clip;
        // 706365 以有符号层号插入角色当前穿戴动画，空白帧仍保留自身时钟。
        let order = if self.female {
            [3000, -1]
        } else {
            [0x867, 0x28b]
        };
        for (i, layer) in slots.iter_mut().enumerate() {
            layer.layer = match i {
                _ if i == first => order[0],
                _ if i == first + 1 => order[1],
                12 | 13
                    if self.stage == Stage::Firing
                        && matches!(self.skill, GATLING | BBQ)
                        && i == 12 + usize::from(self.up) =>
                {
                    1
                }
                14 | 15 if self.stage == Stage::End && self.skill == GATLING && !self.up => {
                    (i - 13) as i32
                }
                22 | 23 if self.stage == Stage::Firing && self.skill == BOOST => 1,
                28 if self.skill == STEYR && self.stage == Stage::Firing => 1,
                16 | 17 if self.stage == Stage::Firing && self.skill == FLAME => 1,
                _ => continue,
            };
            layer.offset = match i {
                // 7103BE 给 BBQ 的常驻枪口层传入零偏移，只有 12 走 710170 和 7102A3。
                12..=15 if self.skill == GATLING => self.muzzle_offset(),
                // 70F854…70F881 女枪枪口附层的屏幕偏移，角色方向由 +104 的消费者展开。
                28 if self.female => [-24, 8],
                // 703303 直接对绘制坐标加 (13,14)，抵消 draw_attachment 对左向的横轴翻转。
                17 if self.female => [
                    if GetDirection(&r.resources) == MovementDirection::Left {
                        -13
                    } else {
                        13
                    },
                    14,
                ],
                _ => [0; 2],
            };
            let mut a = self.layers[i].start(now)?;
            if i == first || i == first+1 {
                let mut clip = (*a.clip).clone();
                clip.copy_frame_delays_from(motion);
                a.replace_instance_clip(Arc::new(clip));
                // ADE670 的两个装备层等 6FD8D0 明确解除，循环射击不能在第一轮末帧脱枪。
                a.detach_on_finish = false;
                a.setSpeedRate(r.resources.animation_percent, now)?;
                a.seek_elapsed(elapsed, now)?;
                if self.stage == Stage::End {
                    AnimationSetPause(&mut a, true, now)?;
                }
            }
            layer.animation = a;
            layer.attached = true;
        }
        if self.stage == Stage::Draw {
            self.attach_draw(r, e, self.skill, self.up, elapsed)?;
        }
        Ok(())
    }
    /// 70832B 保留当前阶段与时间，下一颗子弹才使用新方向。输出单字节 1A。
    pub(in crate::jobs) fn receive_direction(
        &mut self,
        r: &mut CharacterRuntime,
        e: &mut PlayerEffects,
        dir: u8,
    ) -> Result<bool> {
        if self.skill != GATLING
            || !matches!(self.stage, Stage::Draw | Stage::Firing)
            || !matches!(dir, 1 | 2)
        {
            return Ok(false);
        }
        let up = dir == 2;
        if self.up == up {
            return Ok(true);
        }
        self.up = up;
        let elapsed = ChargeTime::elapsed(&r.resources);
        basic::select_extra_motion(
            r,
            if up { 23 } else { 19 } + usize::from(self.stage == Stage::Firing),
        )?;
        r.resources
            .motions
            .seek_elapsed(elapsed, r.resources.now_ms)?;
        self.attach_layers(r, e, elapsed)?;
        if self.stage==Stage::Draw {
            let first=self.weapon_slot();
            self.draw_atk.rebuild(r, [ &self.layers[first],&self.layers[first+1] ])?;
        }
        Ok(true)
    }

    /// 71D5B8 逐次比较计划时刻，一次更新至多产生一发。已发出的运动块不依赖角色状态。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
        _held: &BTreeSet<i32>,
        p: &mut ParticleScene,
    ) -> Result<()> {
        if let Some(laser) = &mut self.laser {laser.set_view(p.frame());}
        if let Some(laser) = &mut self.laser && laser.active() {
            return laser.advance(r, m, e, w);
        }
        if self.stage == Stage::Idle || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        if self.skill == STINGER {
            return self.advance_stinger(r, e);
        }
        if self.skill == BBQ && self.stage != Stage::Knee && self.caught.shot().is_none() {
            if IsMyControlObject(r) {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
            return Ok(());
        }
        // 5D1380…5D14F8，在第一段受阻轨迹末尾按受体朝向登记一次独立的撞击动画。
        if !self.bounced
            && self.close.get() == Some(&true)
            && let Some((target, start)) = self.caught.held()
            && r.resources.now_ms.wrapping_sub(start) >= 610
        {
            let [x, y, z] = r.position();
            let right = GetDirection(&r.resources) == MovementDirection::Right;
            w.effects.push(self.bounce.referenced(
                r.resources.now_ms,
                [x + if right { 128 } else { -128 }, y, z + 188],
                !right,
                Some(crate::passive_object::GraphicReference {
                    object: crate::passive_object::GraphicObject::Network(target),
                    before: false,
                }),
            )?);
            r.resources.play("BBQ_STUCK");
            self.bounced = true;
        }
        self.commands = CommonCommandMatches::from_checker(&r.checker, &r.bindings);
        let age = self.elapsed(r);
        if IsMyControlObject(r)
            && self.skill == GATLING
            && matches!(self.stage, Stage::Draw | Stage::Firing)
        {
            let up = r.resources.input_directions[1] == MovementDirection::Up;
            if up != self.up {
                let dir = if up { 2 } else { 1 };
                if self.receive_direction(r, e, dir)? {
                    self.notification = r.network_identity.map(|identity| SkillEffectPacket {
                        identity,
                        skill: GATLING as u8,
                        data: [dir],
                    });
                }
            }
        }
        if self.stage == Stage::Firing {
            if self.skill == STEYR {return Ok(());}
            if matches!(self.skill, FLAME | BOOST) {
                let alpha = if age + 500 >= self.max_time {
                    interpolate_range(255., 0., age + 500 - self.max_time, 500)
                } else {
                    interpolate_range(0., 255., age, 500)
                };
                if let Some(slots) = self.slots.as_ref() {
                    for i in if self.skill==BOOST {[22,23]} else {[16,17]} {
                        e.animations[slots.start + i].alpha = Some(alpha as u8);
                    }
                }
            } else if self.count < self.maximum {
                let now = r.resources.now_ms;
                let right = GetDirection(&r.resources) == MovementDirection::Right;
                let origin = self.shell_origin(r.position(), right);
                if age >= self.count * self.interval {
                    self.fire(r, m, w, right)?;
                    self.count += 1;
                }
                if let Some(clock) = &mut self.stream {
                    p.emit_directed(&self.shells, clock, origin, right, now, None)?;
                }
            }
        }
        if IsMyControlObject(r) {
            let finished = r
                .resources
                .motions
                .motion_snapshot()
                .is_some_and(|v| v.finished);
            match self.stage {
                Stage::Caught if ChargeTime::elapsed(&r.resources) >= 200 => {
                    AddSetStatePacketActiveObject(&mut r.queue, state(), vec![BBQ, DRAW_WEAPON], 0, true);
                }
                Stage::Draw if finished => {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        state(),
                        vec![self.skill, ADVANCE_WEAPON],
                        0,
                        true,
                    );
                }
                Stage::Firing if age >= self.max_time && self.skill != BBQ => {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        state(),
                        vec![self.skill, ADVANCE_WEAPON],
                        0,
                        true,
                    );
                }
                Stage::Firing | Stage::End if age >= self.max_time => {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Standing,
                        vec![],
                        0,
                        true,
                    );
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// 71D636…71D923 的枪口偏移与独立图形共享一次抽样，只有控制端另发 PTL 与 15。
    fn fire(
        &self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        right: bool,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let [x, y, z] = r.position();
        let sign = if right { 1 } else { -1 };
        let dy = (r.damage.random_value() % 10) as i32 - 5;
        let dz = if self.up {
            (r.damage.random_value() % 6) as i32 - 3
        } else {
            (r.damage.random_value() % 10) as i32 - 5
        };
        // 71D6B8 在随机偏移之后校正枪口。上射的 X 只与尚未校正的 Z 样本相关。
        let [u, v] = self.muzzle_offset();
        let dx = (u + if self.up { dz } else { 0 }) * sign;
        let dz = dz - v;
        let i = usize::from(self.up) * 2 + (r.damage.random_value() % 2) as usize;
        w.effects
            .push(self.flashes[i].CreateDrawOnlyObject(now, [x + dx, y + dy, z + dz], right)?);
        if IsMyControlObject(r) {
            let mode = if self.skill == BBQ {
                2
            } else {
                usize::from(self.up)
            };
            let gun = &self.shots[mode];
            let [u, v] = if self.up { [148, 155] } else { [175, 57] };
            let origin = [x + dx + u * sign, y + dy, z + dz + v];
            let start = w.instances.len();
            let late = self.elapsed(r) - self.count * self.interval;
            gun.emit(
                &mut Emitter::new(now.wrapping_sub(late)),
                w,
                now,
                origin.map(|v| v as f32),
                right,
                || r.damage.random_value(),
            )?;
            for o in &mut w.instances[start..] {
                self.install_shot(r, m, o, mode, false)?;
                if let Some(owner) = r.network_identity {
                    gun.register_emission(o, owner)?;
                }
            }
        }
        r.resources.play("G_MACHINEGUNA");
        Ok(())
    }
    /// 67B4B3…67B53D 百分比列来自静态 2，固定伤害取等级列 0，沿用 562760 的决斗场换算。
    fn damage(r:&CharacterRuntime,o: &mut PassiveObject, s: &CNRDSkill, m: &mut SkillModifierChain) -> Result<()> {
        let atk = o.attack.as_mut().context("missing SubWeapon ATK")?;
        basic::set_skill_damage(
            atk,
            GetAttackBonusRate(s, GetIntData(s, 2, None), Some(m)),
            GetPower(s, 0, Some(m)),
        )?;
        let rate = super::launcher::attack_rate(r, m, s.index);
        atk.damage_bonus =
            truncate_i32(f64::from(GetCurrentAttackBonusRate(atk) + 100) * rate - 100.);
        atk.damage *= rate as f32;
        atk.stuck -= super::launcher::accuracy(r);
        if s.index == FLAME {
            SetAttackInfoHitDelayRateDamager(atk, GetLevelData(s, 3, s.level, Some(m)) as f32 * 0.01);
        }
        Ok(())
    }
    /// 67B694 的 BBQ 子弹只提交一次指定命中；平射/上射保留 OBJ 的贯穿力。
    fn install_shot(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        o: &mut PassiveObject,
        mode: usize,
        receive: bool,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, self.skill).context("missing gun skill")?;
        Self::damage(r, o, s, m)?;
        o.hit_effect = Some(if mode == 0 {
            "character/gunner/effect/animation/hiteffect/updefault.ani"
        } else {
            "character/gunner/effect/animation/hiteffect/gatlingup.ani"
        });
        if mode == 2 {
            let target = self.caught.shot().context("missing aerial target")?.0;
            o.start_aerial(target, self.close.get() == Some(&true), receive);
        }
        Ok(())
    }
    /// 71065F…71070B 只创建一个静止攻击体，67BB40 使用当前来源技能，而非 15 的构造参数作等级。
    fn spawn_flame(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        position: [i32; 3],
        right: bool,
        peer: Option<[u16; 2]>,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, self.skill).context("missing flame skill")?;
        let now = r.resources.now_ms;
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: if self.skill == BOOST {self.focus.clone()} else {self.flame.clone()},
                level: 0,
                master: r.network_identity.map(crate::action::Key::Character),
            },
            position,
            right,
            now,
            peer.map(|[n, id]| (n, Some(id))),
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing Flamethrower object")?;
        Self::damage(r,o, s, m)?;
        o.start_subweapon_flame(
            if self.skill == BOOST {self.focused_fire.clone()} else {self.fire.clone()},
            GetLevelData(s, 2, s.level, Some(m)),
            self.max_time,
            now,
        )?;
        // 7106EA…71070B 只把聚焦喷火器绑定在角色上。4FA49B 也把这份引用写入 15。
        let following = self.skill == BOOST;
        if following {
            o.follow_flame(r.position());
        }
        if peer.is_none()
            && let Some(owner) = r.network_identity
        {
            o.stationary_creation = Some(Box::new(StationaryCreation::Empty(
                StationaryObjectPacket {
                    owner: Some(owner),
                    identity: [u16::MAX; 2],
                    index: self.flame_index(),
                    parameter: 0,
                    direction: right.into(),
                    position: position.map(|v| v as i16),
                    data: [],
                },
                if following { owner } else { [u16::MAX, 0] },
            )));
        }
        self.fire_object = Some(id);
        Ok(())
    }
    /// 94500B 无附加数据的创建只核销一次。动作、来源与网络身份都必须匹配。
    pub(in crate::jobs) fn receive_flame<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: &StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        if matches!(p.index,super::launcher_laser::BEAM|22237) && let Some(laser) = &mut self.laser {
            return laser.receive(r, m, w, p, seat);
        }
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        if N != 0
            || IsMyControlObject(r)
            || self.stage != Stage::Firing
            || !matches!(self.skill,FLAME|BOOST)
            || self.fire_object.is_some()
            || p.index != self.flame_index()
            || p.parameter != 0
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.direction != right.into()
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        self.spawn_flame(r, m, w, p.position.map(i32::from), right, Some(p.identity))?;
        Ok(true)
    }
}

impl ObjectFactory for Heavy {
    /// 613B0C 的派生工厂由本职业的三张 PTL 模板限定。
    fn supports(&self, index: u16) -> bool {
        self.shots.iter().any(|v| v.template(index).is_some())
    }
    /// 接收方重放 15 的实际方向、位置与角度，不重新抽样或再启动发射时钟。
    fn receive(
        &self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: PassiveObjectPacket,
    ) -> Result<()> {
        ensure!(
            !r.controlling
                && r.network_identity == Some(p.owner)
                && self.stage == Stage::Firing
                && matches!(self.skill, GATLING | BBQ)
                && !w
                    .instances
                    .iter()
                    .any(|o| o.network_identity() == Some(p.identity)),
            "invalid SubWeapon owner or phase"
        );
        let mode = self
            .shots
            .iter()
            .position(|v| v.template(p.index).is_some())
            .context("unknown SubWeapon projectile")?;
        ensure!(
            (mode == 2) == (self.skill == BBQ),
            "invalid SubWeapon projectile"
        );
        let o = self.shots[mode].receive_emission(w, r.resources.now_ms, p)?;
        self.install_shot(r, m, o, mode, true)
    }
}
