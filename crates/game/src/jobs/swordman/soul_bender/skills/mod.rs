//! 鬼神的附加状态、公共施法入口和职业动作。角色、场地及蓄力分别持有时钟。

const LAYER_APPEAR: usize = 0;
const LAYER_LOOP: usize = 1;
const LAYER_DISAPPEAR: usize = 2;


// 鬼影闪和第七鬼神共用准备结束后转入发动的状态参数。鬼影闪命中后继续斩击。
const GHOST_PREPARE: i32 = 0;
pub(in crate::jobs::swordman) const GHOST_RELEASE: i32 = 1;
const GHOST_CUT: i32 = 2;
const HARD_CHARGE: i32 = 1;
const HARD_RELEASE: i32 = 2;
const HARD_FOLLOW_UP: i32 = 3;
const KALLA_GROUND_ATTACK: i32 = 0;
const KALLA_AIR_ATTACK: i32 = 1;
const KALLA_FINISH: i32 = 2;

use dnf_pvf::equipment::change_status as stat;
use crate::character::casting::args::{CAST, FIXED, NORMAL, PREPARING};
use crate::jobs::constants::swordman as skill_id;
#[path = "../hard_attack/mod.rs"]
mod hard_attack;
use crate::global::effects::StartDrawCastGauge;
use crate::passive_object::kalla::{KALLA_GROUND, KALLA_AIR};
use crate::global::animation::{GetCurrentFrameIndex, IsEnd, ProcAnimation, Rewind};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState};
use crate::global::skill::{GetCastTime, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::super::SwordmanInputState;
use super::*;
use crate::{
    character::{
        casting::Casting,
        state::{CastingPhase, JumpMode, JumpPhase},
    },
    jobs::common::{CommonSkills, DamageBarrier},
    passive_object::{
        EffectClip, OwnedSpawn, StationaryCreation,
        tombstone::{Rain, Shower},
    },
    world::CNRDMap,
};
#[cfg(test)]
#[path = "action_test.rs"]
mod action_tests;
#[path = "../dark_moon/mod.rs"]
mod dark_moon;
#[path = "../drive/mod.rs"]
mod drive;
#[path = "../keiga/mod.rs"]
mod keiga;
#[cfg(test)]
#[path = "kalla_air_test.rs"]
mod kalla_air_tests;
#[path = "../objects/mod.rs"]
pub(super) mod objects;
#[path = "../rasa/mod.rs"]
mod rasa;
#[path = "../slash/mod.rs"]
mod slash;
#[path = "../step/mod.rs"]
mod step;

#[derive(Default)]
pub(super) struct Ghosts {
    drive: drive::Drive,
    moon: dark_moon::Moon,
    step: step::GhostStep,
    keiga: keiga::Keiga,
    phase: i32,
    delay: i32,
    charge_limit: i32,
    full: bool,
    charging: bool,
    charge_fx: Vec<EffectClip>,
    shoot: bool,
    projectiles: Vec<Arc<dnf_pvf::particle::ParticleDocument>>,
    finisher: usize,
    kalla_exp: Vec<EffectClip>,
    slash: slash::Slash,
    rain: Option<Rain>,
    shower: Option<Shower>,
    center_offset: i32,
    shake: [i32; 3],
    pub(super) enough: bool,
    swamp: Option<objects::Swamp>,
    body: Option<(u32, u8)>,
    blache: Option<crate::passive_object::blache::Blache>,
    // 附加动作和当前技能的挥剑层分开。换动作只解除后者。
    attached: BTreeMap<i32, (i32, usize)>,
    stages: BTreeMap<i32, Vec<Vec<usize>>>,
}

impl Ghosts {
    /// 清除房间对象的引用，角色身上的鬼神继续使用原来的截止时间。
    pub(super) fn clear_room(&mut self) {
        self.shower = None;
        self.moon = Default::default();
        self.swamp = None;
        self.body = None;
        self.step.run = None;
        self.enough = false;
        self.slash.clear();
    }
}

/// 78D50E、78D7EA、78DB26、78DCFD 和 78F485 传给公共状态十的八项向量。
pub(super) fn arguments(id: i32, v: &mut Values<'_>) -> [i32; 8] {
    let prepare = GetCastTime(&v.skills.skills[&id], v.modifier);
    let release = if id == skill_id::TOMBSTONE_RAIN {
        v.level(id, 1)
    } else {
        v.fixed(id, 0)
    };
    [
        PREPARING,
        NORMAL,
        id,
        prepare,
        release,
        i32::from(matches!(id, skill_id::DARK_MOON | skill_id::TOMBSTONE_RAIN)),
        CAST,
        if matches!(id, skill_id::TOMBSTONE_RAIN | skill_id::EPIDEMIC_RASA) { FIXED } else { CAST },
    ]
}

impl Techniques {
    /// 动作和附层在学习时装载，角色释放技能时不访问磁盘。
    pub(super) fn load_ghost(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        id: i32,
        names: &mut Vec<String>,
    ) -> Result<()> {
        let objects: &[u16] = match id {
            skill_id::HARD_ATTACK_CHARGE => {
                self.load_drive(a)?;
                for path in [
                    "character/swordman/effect/animation/hardattackfullcharge1.ani",
                    "character/swordman/effect/animation/hardattackfullcharge2.ani",
                ] {
                    self.ghost.charge_fx.push(EffectClip::load(a, path)?);
                }
                self.attacks.insert(
                    0,
                    r.resources
                        .load_attack(a, AttackSelection::Extra(0))?
                        .context("missing hard attack")?,
                );
                names.extend(
                    [
                        "hardattackoncharge1",
                        "hardattackoncharge2",
                        "wave-down",
                        "wave-up",
                    ]
                    .map(str::to_owned),
                );
                &[]
            }
            skill_id::GHOST_STEP => {
                self.ghost.step.load_disappear(a)?;
                names.extend(step::FRONT.map(str::to_owned));
                &[]
            }
            skill_id::DARK_MOON => {
                names.extend(dark_moon::LAYERS.map(|(name, _, _)| name.to_owned()));
                &[]
            }
            skill_id::TOMBSTONE_RAIN => {
                self.ghost.rain = Some(Rain::load(a, r.skills.skills[&skill_id::TOMBSTONE_RAIN].level)?);
                let rain = self.ghost.rain.as_ref().unwrap();
                self.objects.insert(20014, rain.emitter.clone());
                self.objects.insert(20015, rain.stone.clone());
                &[]
            }
            skill_id::GHOST_STEP_SLASH => {
                self.ghost.slash.load(a)?;
                names.push("ghoststepslash/move".to_owned());
                &[20026]
            }
            skill_id::EPIDEMIC_RASA => &[20040, 20042],
            skill_id::KALLA => {
                for path in [
                    "character/swordman/particle/kallaland.ptl",
                    "character/swordman/particle/kallaair.ptl",
                ] {
                    self.ghost
                        .projectiles
                        .push(crate::passive_object::load_motion(a, path)?);
                }
                for path in [
                    "character/swordman/effect/animation/kalla/exp1.ani",
                    "character/swordman/effect/animation/kalla/exp2.ani",
                    "character/swordman/effect/animation/kalla/exp3.ani",
                    "character/swordman/effect/animation/kalla/exp4.ani",
                ] {
                    self.ghost.kalla_exp.push(EffectClip::load(a, path)?);
                }
                for (name, count) in [
                    ("land", 4),
                    ("air", 2),
                    ("finishready", 4),
                    ("finish1-", 4),
                    ("finish2-", 4),
                    ("finish3-", 6),
                ] {
                    names.extend((1..=count).map(|n| format!("kalla/{name}{n}")));
                }
                &[KALLA_GROUND, KALLA_AIR, 20047]
            }
            skill_id::KEIGA => {
                self.ghost.keiga.load(a)?;
                &[]
            }
            skill_id::BLACHE => {
                let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
                self.ghost.center_offset = sd.int("blc x offset")?;
                self.ghost.shake = [
                    sd.int("blc shake start rate")?,
                    sd.int("blc init shake degree")?,
                    sd.int("blc final shake degree")?,
                ];
                names.push("blache/ballhead".into());
                names.extend((1..=4).map(|n| format!("blache/balltail{n}")));
                self.ghost.blache = Some(crate::passive_object::blache::Blache::load(a)?);
                names.push("blache/smash".into());
                &[20053, BLACHE_BODY]
            }
            _ => &[],
        };
        for &index in objects {
            self.objects
                .insert(index, ObjectDefinition::load(a, index.into())?.into());
        }
        if matches!(id, skill_id::GHOST_STEP | skill_id::DARK_MOON | skill_id::TOMBSTONE_RAIN | skill_id::EPIDEMIC_RASA | skill_id::KALLA | skill_id::KEIGA) {
            Casting::load_pair(a, r, usize::from(matches!(id, skill_id::DARK_MOON | skill_id::TOMBSTONE_RAIN)))?;
        }
        if let Some((dir, stages, n)) = effect_layers(id) {
            for &stage in stages {
                names.extend((1..=n).map(|i| format!("{dir}/{stage}{i}")));
            }
        }
        Ok(())
    }

    /// 78C38D 有噬灵鬼斩时记录原始发动键，78F4A1 卡洛第二次按键直接进入终结段。
    pub(super) fn request_ghost(
        &mut self,
        ground: bool,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        common: &CommonSkills,
    ) -> Result<bool> {
        if self.request_charged_hard_attack(input, queue)? {
            return Ok(true);
        }
        if !ground {
            return Ok(false);
        }
        if common.phased
            && self.loaded.contains(&skill_id::GHOST_STEP_SLASH)
            && basic::request_skill(
                input,
                queue,
                skill_id::GHOST_STEP_SLASH,
                Action::for_job(State::GhostStepSlash),
                &[GHOST_PREPARE],
            )?
        {
            return Ok(true);
        }
        for id in [skill_id::GHOST_STEP, skill_id::DARK_MOON, skill_id::KEIGA, skill_id::TOMBSTONE_RAIN, skill_id::EPIDEMIC_RASA, skill_id::KALLA] {
            if !self.loaded.contains(&id) || input.match_skill(id)?.is_none() {
                continue;
            }
            if id == skill_id::KALLA && common.active(id) {
                return Ok(AddSetStatePacketActiveObject(
                    queue,
                    Action::for_job(State::Kalla),
                    vec![KALLA_FINISH],
                    1,
                    true,
                ));
            }
            let args = arguments(
                id,
                &mut Values {
                    skills: input.skills,
                    modifier: &mut input.environment.modifier,
                },
            );
            if basic::request_matched_skill(input, queue, id, Action::Casting, &args)? {
                return Ok(true);
            }
        }
        if self.loaded.contains(&skill_id::BLACHE)
            && self.ghost.enough
            && basic::request_skill(input, queue, skill_id::BLACHE, Action::for_job(State::Blache), &[GHOST_PREPARE])?
        {
            return Ok(true);
        }
        Ok(false)
    }

    /// 79E63C、79E6F4、79EAF7、79EF0E、79F910 只在出手段创建对象或附加状态。
    pub(super) fn enter_ghost_cast(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        cast: Casting,
    ) -> Result<()> {
        let id = cast.skill;
        if cast.phase == CastingPhase::Preparing {
            self.cast_received = false;
            match id {
                skill_id::GHOST_STEP => r.resources.play("SM_KEIGA"),
                skill_id::DARK_MOON => {
                    self.ghost.moon = Default::default();
                    r.resources.play("SM_MOON_CURTAIN");
                }
                skill_id::TOMBSTONE_RAIN => r.resources.play("SM_STONE_SHOWER"),
                skill_id::KALLA => r.resources.play("SM_KALRA_01"),
                _ => {}
            }
            return Ok(());
        }
        let now = r.resources.now_ms;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        match id {
            skill_id::DARK_MOON => self.begin_moon(&r.resources, fx, &mut v)?,
            skill_id::TOMBSTONE_RAIN => self.pending = Some(20014),
            skill_id::EPIDEMIC_RASA => {
                r.resources.play("SM_RASA");
                self.pending = Some(20040);
            }
            skill_id::GHOST_STEP | skill_id::KALLA | skill_id::KEIGA => {
                let mut changes = vec![];
                let duration = v.level(id, if id == skill_id::KEIGA { 3 } else { 0 });
                match id {
                    skill_id::GHOST_STEP => {
                        self.ghost.step.start(fx, now, v.fixed(id, 1), v.level(id, 1));
                        r.common_skills.phased = false;
                        r.resources.play("KEIGA_SUMMON");
                        changes.push(crate::global::status::CreateChangeStatus(
                            stat::MOVE_SPEED,
                            false,
                            v.level(id, 2) as f32,
                        ));
                    }
                    skill_id::KEIGA => {
                        r.common_skills.broken_barrier = None;
                        r.resources.play("KEIGA_SHIELD_SUMMON");
                        changes.push(crate::global::status::CreateChangeStatus(
                            stat::STUCK_RESISTANCE,
                            false,
                            v.level(id, 2) as f32,
                        ));
                        r.common_skills.barrier = Some(DamageBarrier {
                            skill: id,
                            ratio: [v.level(id, 0) as f32 * 0.01, v.level(id, 1) as f32 * 0.01],
                            remaining: v.level(id, 4),
                        });
                    }
                    _ => {
                        r.resources.play("SM_KALRA_02");
                        r.resources.play("KALA_SUMMON");
                    }
                }
                // 鬼影步与凯贾各自的 +0C 投影不经过 CNChangeStatus 的 +50。
                // 79EC14、79F04A、79F9C6 的 +52 只有凯贾可驱散。
                r.common_skills.timed_projection(id, now, duration, changes).dispellable = id == skill_id::KEIGA;
                if id == skill_id::GHOST_STEP {
                    r.common_skills.show_timed_icon(id, 20, now, r.height)?;
                }
                self.set_ghost_stage(fx, id, LAYER_APPEAR, now)?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    /// 安装技能时保存实际层号，逐帧查表不用拼接路径。
    pub(super) fn cache_ghost_layers(&mut self, id: i32, fx: &mut PlayerEffects) {
        let Some((dir, names, n)) = effect_layers(id) else {
            return;
        };
        if id == skill_id::GHOST_STEP {
            self.ghost.step.front = step::FRONT.map(|key| self.layers[key]);
            fx.persistent_slots.extend(self.ghost.step.front);
        }
        let stages = names
            .iter()
            .map(|name| {
                (1..=n)
                    .map(|i| {
                        let slot = self.layers[&format!("{dir}/{name}{i}")];
                        fx.persistent_slots.insert(slot);
                        slot
                    })
                    .collect()
            })
            .collect();
        self.ghost.stages.insert(id, stages);
    }

    /// 5C4340、5C76D0、5C7BD0 仅在换段时重启新段的层，换动作不重启附加状态。
    fn set_ghost_stage(
        &mut self,
        fx: &mut PlayerEffects,
        id: i32,
        stage: usize,
        now: i32,
    ) -> Result<()> {
        let layers = &self.ghost.stages[&id];
        if let Some((_, old)) = self.ghost.attached.insert(id, (now, stage)) {
            for &i in &layers[old] {
                fx.animations[i].attached = false;
            }
        }
        for (index, &i) in layers[stage].iter().enumerate() {
            let layer = &mut fx.animations[i];
            if id == skill_id::GHOST_STEP {
                layer.layer = -1;
                layer.alpha = Some(255);
            } else if id == skill_id::KEIGA {
                layer.layer = if index < 2 { -1 } else { 1 };
            }
            Rewind(&mut layer.animation, now)?;
            ProcAnimation(&mut layer.animation, now)?;
            layer.attached = !IsEnd(&layer.animation);
        }
        Ok(())
    }

    /// 5C4950 用奔跑开始时刻和静态列 1 组成无敌窗口，持续奔跑不能反复触发。
    pub(crate) fn advance_ghosts(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        context: &mut SwordmanInputState,
        map: Option<&CNRDMap>,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let alive = |id| r.common_skills.active(id) && !r.hp.dead;
        context.air_attack_override_active = alive(skill_id::KALLA);
        self.finish_ghost_step(r, fx, world)?;
        self.advance_ghost_step(r, fx)?;
        self.advance_keiga(r, fx, world)?;
        for id in [skill_id::KALLA] {
            let Some((_, stage)) = self.ghost.attached.get(&id).copied() else {
                continue;
            };
            let slots = &self.ghost.stages[&id][stage];
            let done = slots.iter().all(|&i| !fx.animations[i].attached);
            if stage == LAYER_DISAPPEAR {
                if done {
                    self.ghost.attached.remove(&id);
                }
                continue;
            }
            let next = if !r.common_skills.active(id) {
                LAYER_DISAPPEAR
            } else if stage > LAYER_DISAPPEAR || stage == LAYER_APPEAR && done {
                LAYER_LOOP
            } else {
                stage
            };
            if next != stage {
                self.set_ghost_stage(fx, id, next, now)?;
            }
        }
        self.update_ghost_objects(r, fx, world, modifier, map)?;
        self.advance_hard(r, fx, world)?;
        Ok(())
    }
}

/// 5C43DA、5C775F、5C7C6F 由附加对象的阶段和层号构造模板名。
fn effect_layers(id: i32) -> Option<(&'static str, &'static [&'static str], i32)> {
    match id {
        skill_id::GHOST_STEP => Some((
            "ghoststep",
            &[
                "appear",
                "stay",
                "ghost",
                "slashready",
                "slashmove",
            ],
            2,
        )),
        skill_id::KALLA => Some(("kalla", &["kallaappear", "kallastay", "kalladisappear"], 2)),
        skill_id::KEIGA => Some(("keiga", &["appear", "loop"], 4)),
        _ => None,
    }
}

impl Techniques {
    /// 78C476、78820D、78E4DC、79139F 以当前子状态决定能否切换，接收方不读取本机按键。
    pub(super) fn ghost_step(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
        finished: bool,
        common: &CommonSkills,
    ) -> Result<bool> {
        let phase = self.ghost.phase;
        match c.state.job::<State>() {
            Some(State::HardAttack) if self.ghost.charging => {
                if phase == HARD_CHARGE && !self.charge_input.held(input, held, res) {
                    AddSetStatePacketActiveObject(
                        queue,
                        c.state,
                        vec![HARD_RELEASE, self.hard_time(res).max(0)],
                        0,
                        true,
                    );
                } else if phase == HARD_RELEASE && self.ghost.full && c.animation_frame >= 9 {
                    AddSetStatePacketActiveObject(queue, c.state, vec![HARD_FOLLOW_UP, 0], 0, true);
                } else if phase != HARD_CHARGE && finished {
                    AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
                }
                Ok(true)
            }
            Some(State::Blache | State::GhostStepSlash) if phase == GHOST_PREPARE && finished => {
                AddSetStatePacketActiveObject(queue, c.state, vec![GHOST_RELEASE], 0, true);
                Ok(true)
            }
            Some(State::GhostStepSlash)
                if phase == GHOST_RELEASE && finished && !common.delayed_hits.targets.is_empty() =>
            {
                AddSetStatePacketActiveObject(queue, c.state, vec![GHOST_CUT], 0, true);
                Ok(true)
            }
            Some(State::GhostStepSlash) if phase == GHOST_CUT => {
                if self.ghost.slash.finished(res) {
                    AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
                }
                Ok(true)
            }
            // 空中动作由 update_ghost_objects 检查触地与收招，不能再走通用的站立请求。
            Some(State::Kalla) if phase == KALLA_AIR_ATTACK => Ok(true),
            Some(State::Kalla) if phase == KALLA_FINISH && self.ghost.finisher < 3 => Ok(true),
            _ => Ok(false),
        }
    }

    /// 78F643 卡洛开启时，地面与空中普通攻击分别请求 44 的第零、一段。
    pub(super) fn kalla_attack(
        &self,
        c: &CommonActionControl,
        queue: &mut StateRequestQueue,
        common: &CommonSkills,
        pressed: bool,
    ) -> bool {
        if !pressed || !common.active(skill_id::KALLA) {
            return false;
        }
        let phase = match c.state {
            // 78F72E 已在 +484 排队的拾取请求优先。
            Action::Standing | Action::Running
                if queue.pending.as_ref().is_some_and(|q| q.state == Action::PickUp) =>
            {
                return true;
            }
            Action::Standing | Action::Running => KALLA_GROUND_ATTACK,
            Action::Jump if c.jump_phase == JumpPhase::Airborne => KALLA_AIR_ATTACK,
            _ => return false,
        };
        AddSetStatePacketActiveObject(queue, Action::for_job(State::Kalla), vec![phase], 1, true)
    }

    /// 79447E、7968D0、79959E、79BF1B。每次收到状态十进制 20、33、44、50 时复核阶段并选择 CHR 动作。
    pub(super) fn enter_ghost_action(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
        state: State,
    ) -> Result<()> {
        let id = match state {
            State::HardAttack => skill_id::HARD_ATTACK_CHARGE,
            State::GhostStepSlash => skill_id::GHOST_STEP_SLASH,
            State::Kalla => skill_id::KALLA,
            State::Blache => skill_id::BLACHE,
            _ => unreachable!(),
        };
        let v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&id) && v.rank(id) > 0,
            "unavailable ghost action"
        );
        let same = GetState(&r.action) == request.state;
        let previous = self.ghost.phase;
        let args = request.arguments.as_slice();
        let phase = *args.first().context("missing ghost phase")?;
        let (motion, attack, rate) = match state {
            State::HardAttack => self.hard_attack_stage(v.rank(skill_id::HARD_ATTACK), same, args, phase)?,
            State::GhostStepSlash => {
                if args == [GHOST_CUT] && same && previous == GHOST_RELEASE {
                    self.ghost.phase = GHOST_CUT;
                    return self.ghost.slash.start(r, fx, request);
                }
                ensure!(
                    matches!(args, [GHOST_PREPARE] if !same && r.common_skills.active(skill_id::GHOST_STEP))
                        || matches!(args, [GHOST_RELEASE] if same && previous == GHOST_PREPARE),
                    "invalid ghost step slash"
                );
                if phase == GHOST_PREPARE {
                    (18, None, 4)
                } else {
                    (19, Some(21), 0)
                }
            }
            State::Kalla => {
                ensure!(
                    !same && r.common_skills.active(skill_id::KALLA) && matches!(args, [KALLA_GROUND_ATTACK..=KALLA_FINISH]),
                    "invalid Kalla attack"
                );
                (68 + phase as usize, None, 4)
            }
            State::Blache => {
                ensure!(
                    matches!(args, [GHOST_PREPARE] if !same) || matches!(args, [GHOST_RELEASE] if same && previous == GHOST_PREPARE),
                    "invalid Blache stage"
                );
                (87 + phase as usize, None, 4)
            }
            _ => unreachable!(),
        };
        self.ghost.charging = state == State::HardAttack;
        self.ghost.phase = phase;
        self.ghost.shoot = false;
        basic::begin_extra(r, motion, attack.map(|i| self.attacks[&i]))?;
        r.action.current_attack_skill = if id == skill_id::HARD_ATTACK_CHARGE { skill_id::HARD_ATTACK } else { id };
        // 79969D、7996C7 空中沿用跳跃移动并累计攻击次数。三段卡洛均依施放速度播放。
        let move_rate = if state == State::Kalla && phase == KALLA_AIR_ATTACK {
            r.action.jump_attack_count = r.action.jump_attack_count.wrapping_add(1);
            1
        } else {
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            basic::directions(r, [Direction::Stopped; 2])?;
            if state == State::Kalla { 4 } else { 0 }
        };
        r.movement.SetStaticSpeedInfo(
            [move_rate, rate],
            [1000; 2],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::finish_motion(r, ActionEntryRequest::from(request))?;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let res = &mut r.resources;
        let now = res.now_ms;
        match (state, phase) {
            (State::HardAttack, HARD_CHARGE) => {
                self.ghost.full = false;
                self.ghost.charge_limit = v.fixed(skill_id::HARD_ATTACK_CHARGE, 1);
                self.ghost.delay = res.motions.body_frame_time(ActionMotion::Extra, 1, 1)?;
                res.motions.seek_frame(0, now)?;
                res.motions.set_paused(true, now)?;
                res.play("SM_GUE_CHARGE");
            }
            (State::HardAttack, HARD_RELEASE) => {
                // 79447E 同一状态内跳过 562570，79469A 仍用本次蓄力开始时保存的 +3784。
                let limit = self.ghost.charge_limit;
                let elapsed = args[1];
                self.ghost.full = elapsed >= limit;
                let percent = v.percent(skill_id::HARD_ATTACK, 0);
                let fixed = v.damage(skill_id::HARD_ATTACK, 1);
                let bonus = GetUniformVelocity(0., v.level(skill_id::HARD_ATTACK_CHARGE, 0) as f32, elapsed, limit);
                let info = &mut res.motions.attack;
                basic::set_skill_damage(info, percent, fixed)?;
                SetCurrentAttackBonusRate(info, percent * (100 + bonus) / 100 - 100);
                res.motions.seek_frame(1, now)?;
                res.play("R_SM_GUE");
                res.weapon_attack(0, 2);
                let scale = v.fixed(skill_id::HARD_ATTACK, 0) as f32 * 0.01;
                fx.attach_melee(r, scale, [40, 0])?;
            }
            (State::HardAttack, HARD_FOLLOW_UP) => {
                let speed = v.fixed(skill_id::HARD_ATTACK_CHARGE, 2);
                let acceleration = v.fixed(skill_id::HARD_ATTACK_CHARGE, 3);
                self.attach(res, fx, "wave-down", 1, [0; 2])?;
                self.attach(res, fx, "wave-up", 2, [0; 2])?;
                basic::decelerate(r, 0, speed, acceleration)?;
                basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])?;
                self.begin_drive(r, modifier);
            }
            (State::GhostStepSlash, GHOST_PREPARE) => {
                res.play("KEIGA_ATK");
                self.ghost.slash.begin(r, fx);
                self.advance_ghost_step(r, fx)?;
            }
            (State::GhostStepSlash, GHOST_RELEASE) => {
                r.common_skills.delayed_hits.collecting = true;
                self.ghost.slash.distance = v.fixed(skill_id::GHOST_STEP_SLASH, 0);
                SetCurrentAttackBonusRate(&mut res.motions.attack, v.percent(skill_id::GHOST_STEP_SLASH, 0) - 100);
                self.pending = Some(20026);
                self.attach(res, fx, "ghoststepslash/move", 1, [0; 2])?;
                self.advance_ghost_step(r, fx)?;
            }
            (State::Kalla, _) => {
                let (base, layers): (_, &[i32]) = match phase {
                    KALLA_GROUND_ATTACK => ("land", &[-2, -1, 1, 2]),
                    KALLA_AIR_ATTACK => ("air", &[1, 2]),
                    _ => ("finishready", &[-1, 1, 2, 3]),
                };
                if phase == KALLA_FINISH {
                    self.ghost.finisher = 0;
                    r.common_skills.remove_effect(skill_id::KALLA);
                    res.play("SM_KALRA_FIN");
                    res.play("KALA_READY");
                } else {
                    res.play("SM_KALRA_ATK");
                }
                for (i, &layer) in layers.iter().enumerate() {
                    self.attach(res, fx, &format!("kalla/{base}{}", i + 1), layer, [0; 2])?;
                }
            }
            (State::Blache, GHOST_PREPARE) => {
                let ms = GetCastTime(&v.skills.skills[&skill_id::BLACHE], v.modifier);
                StartDrawCastGauge(r, ms, true);
                let res = &mut r.resources;
                let duration = res.motions.body_duration(ActionMotion::Extra, 87)?;
                let speed = res.animation_percent * duration as f32 / ms as f32;
                res.motions.change_speed(speed, now)?;
            }
            (State::Blache, GHOST_RELEASE) => {
                self.pending = Some(20053);
                self.attach(res, fx, "blache/smash", 1, [0; 2])?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
