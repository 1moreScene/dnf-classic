//! 鬼神的附加状态、公共施法入口和职业动作。角色、场地及蓄力分别持有时钟。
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
use dnf_pvf::equipment::ChangeStatus;
#[cfg(test)]
mod action_tests;
mod dark_moon;
mod drive;
mod keiga;
#[cfg(test)]
mod kalla_air_tests;
pub(super) mod objects;
mod rasa;
mod slash;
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
fn arguments(id: i32, v: &mut Values<'_>) -> [i32; 8] {
    let prepare = GetCastTime(&v.skills.skills[&id], v.modifier);
    let release = if id == 44 {
        v.level(id, 1)
    } else {
        v.fixed(id, 0)
    };
    [
        0,
        0,
        id,
        prepare,
        release,
        i32::from(matches!(id, 30 | 44)),
        4,
        if matches!(id, 44 | 75) { 0 } else { 4 },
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
            6 => {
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
            18 => {
                self.ghost.step.load_disappear(a)?;
                names.extend(step::FRONT.map(str::to_owned));
                &[]
            }
            30 => {
                names.extend(dark_moon::LAYERS.map(|(name, _, _)| name.to_owned()));
                &[]
            }
            44 => {
                self.ghost.rain = Some(Rain::load(a, r.skills.skills[&44].level)?);
                let rain = self.ghost.rain.as_ref().unwrap();
                self.objects.insert(20014, rain.emitter.clone());
                self.objects.insert(20015, rain.stone.clone());
                &[]
            }
            60 => {
                self.ghost.slash.load(a)?;
                names.push("ghoststepslash/move".to_owned());
                &[20026]
            }
            75 => &[20040, 20042],
            82 => {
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
                &[20045, 20046, 20047]
            }
            84 => {
                self.ghost.keiga.load(a)?;
                &[]
            }
            87 => {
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
                &[20053, 20054]
            }
            _ => &[],
        };
        for &index in objects {
            self.objects
                .insert(index, ObjectDefinition::load(a, index.into())?.into());
        }
        if matches!(id, 18 | 30 | 44 | 75 | 82 | 84) {
            Casting::load_pair(a, r, usize::from(matches!(id, 30 | 44)))?;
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
        if self.loaded.contains(&6)
            && GetSkillLevel(input.skills, 6) > 0
            && self.charge_input.matched(input, 5)?
            && basic::request_matched_skill(
                input,
                queue,
                5,
                Action::for_job(State::HardAttack),
                &[1, 0],
            )?
        {
            return Ok(true);
        }
        if !ground {
            return Ok(false);
        }
        if common.phased
            && self.loaded.contains(&60)
            && basic::request_skill(
                input,
                queue,
                60,
                Action::for_job(State::GhostStepSlash),
                &[0],
            )?
        {
            return Ok(true);
        }
        for id in [18, 30, 84, 44, 75, 82] {
            if !self.loaded.contains(&id) || input.match_skill(id)?.is_none() {
                continue;
            }
            if id == 82 && common.active(id) {
                return Ok(AddSetStatePacketActiveObject(
                    queue,
                    Action::for_job(State::Kalla),
                    vec![2],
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
        if self.loaded.contains(&87)
            && self.ghost.enough
            && basic::request_skill(input, queue, 87, Action::for_job(State::Blache), &[0])?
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
        request: &StateRequest,
        id: i32,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&id) && v.rank(id) > 0,
            "unavailable ghost cast"
        );
        let args = arguments(id, &mut v);
        ensure!(
            request.arguments == [1] || request.arguments == args,
            "invalid ghost cast"
        );
        let cast = Casting::enter_with_rate(r, entry(request), args[7], args[5])?;
        if cast.phase == CastingPhase::Preparing {
            self.cast_received = false;
            match id {
                18 => r.resources.play("SM_KEIGA"),
                30 => {
                    self.ghost.moon = Default::default();
                    r.resources.play("SM_MOON_CURTAIN");
                }
                44 => r.resources.play("SM_STONE_SHOWER"),
                82 => r.resources.play("SM_KALRA_01"),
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
            30 => self.begin_moon(&r.resources, fx, &mut v)?,
            44 => self.pending = Some(20014),
            75 => {
                r.resources.play("SM_RASA");
                self.pending = Some(20040);
            }
            18 | 82 | 84 => {
                let mut changes = vec![];
                let duration = v.level(id, if id == 84 { 3 } else { 0 });
                match id {
                    18 => {
                        self.ghost.step.start(fx, now, v.fixed(id, 1), v.level(id, 1));
                        r.common_skills.phased = false;
                        r.resources.play("KEIGA_SUMMON");
                        changes.push(crate::global::status::CreateChangeStatus(
                            11,
                            false,
                            v.level(id, 2) as f32,
                        ));
                    }
                    84 => {
                        r.common_skills.broken_barrier = None;
                        r.resources.play("KEIGA_SHIELD_SUMMON");
                        changes.push(crate::global::status::CreateChangeStatus(
                            27,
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
                r.common_skills.timed_projection(id, now, duration, changes).dispellable = id == 84;
                if id == 18 {
                    r.common_skills.show_timed_icon(id, 20, now, r.height)?;
                }
                self.set_ghost_stage(fx, id, 0, now)?;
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
        if id == 18 {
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
            if id == 18 {
                layer.layer = -1;
                layer.alpha = Some(255);
            } else if id == 84 {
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
        context.air_attack_override_active = alive(82);
        self.finish_ghost_step(r, fx, world)?;
        self.advance_ghost_step(r, fx)?;
        self.advance_keiga(r, fx, world)?;
        for id in [82] {
            let Some((_, stage)) = self.ghost.attached.get(&id).copied() else {
                continue;
            };
            let slots = &self.ghost.stages[&id][stage];
            let done = slots.iter().all(|&i| !fx.animations[i].attached);
            if stage == 2 {
                if done {
                    self.ghost.attached.remove(&id);
                }
                continue;
            }
            let next = if !r.common_skills.active(id) {
                2
            } else if stage >= 3 || stage == 0 && done {
                1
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
        18 => Some((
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
        82 => Some(("kalla", &["kallaappear", "kallastay", "kalladisappear"], 2)),
        84 => Some(("keiga", &["appear", "loop"], 4)),
        _ => None,
    }
}

/// 本次状态通知保留原始参数，计时器和主体从同一帧起算。
fn entry(request: &StateRequest) -> ActionEntryRequest {
    ActionEntryRequest {
        state: request.state,
        arguments: request.arguments.clone(),
        reset_state_timer: true,
        reset_body_motion: true,
    }
}

impl Techniques {
    /// 初始鬼斩仍走已有的普通近战入口。蓄力段的结束由发动键决定。
    pub(crate) fn charged_attack(&self, state: Action) -> bool {
        state.job::<State>() == Some(State::HardAttack) && self.ghost.charging
    }
    /// 787EAE 扣除主体首帧的实际播放时间，用同一状态时钟判断满蓄及松键。
    fn hard_time(&self, res: &CharacterResources) -> i32 {
        ChargeTime::elapsed(res) - self.ghost.delay
    }
    /// 鬼斩只在原有首段保持发动键，首帧等待时间不计入蓄气进度。
    pub(super) fn hard_hold(&self, r: &CharacterRuntime) -> SkillHold {
        if self.charged_attack(GetState(&r.action)) && self.ghost.phase == 1 {
            SkillHold::active(self.hard_time(&r.resources), self.ghost.charge_limit)
        } else {
            SkillHold::default()
        }
    }
    /// 787F00、787F50 先挂蓄力层，再撤下并在角色坐标创建满蓄层。
    fn advance_hard(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if !self.charged_attack(GetState(&r.action)) {
            return Ok(());
        }
        // 788180..7881B5 只在蓄力释放段跨过第 3 帧时发声，普通鬼斩不经过这里。
        if self.ghost.phase != 1 {
            if self.ghost.phase == 2
                && !self.ghost.shoot
                && r.resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|m| GetCurrentFrameIndex(&m) >= 3)
            {
                r.resources.play("GHOSTSLASH_CRY");
                self.ghost.shoot = true;
            }
            return Ok(());
        }
        let elapsed = self.hard_time(&r.resources);
        if elapsed < 0 {
            return Ok(());
        }
        let full = self.ghost.charge_limit;
        let layers = ["hardattackoncharge1", "hardattackoncharge2"];
        if !self.ghost.shoot {
            for (i, name) in layers.iter().enumerate() {
                self.attach(&r.resources, fx, name, i as i32 + 1, [0; 2])?;
            }
            self.ghost.shoot = true;
        }
        if elapsed >= full && !self.ghost.full {
            self.ghost.full = true;
            for name in layers {
                fx.animations[self.layers[name]].attached = false;
            }
            // 78802C、7880EA 先创建 FullCharge2，再创建 FullCharge1。
            for clip in self.ghost.charge_fx.iter().rev() {
                world.effects.push(clip.CreateDrawOnlyObject(
                    r.resources.now_ms,
                    r.position(),
                    GetDirection(&r.resources) == Direction::Right,
                )?);
            }
            r.resources.play("GHOSTSLASH_CHARGE_END");
        }
        fx.motion_color = ChargeTime::full_color(elapsed - full)?;
        Ok(())
    }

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
                if phase == 1 && !self.charge_input.held(input, held, res) {
                    AddSetStatePacketActiveObject(
                        queue,
                        c.state,
                        vec![2, self.hard_time(res).max(0)],
                        0,
                        true,
                    );
                } else if phase == 2 && self.ghost.full && c.animation_frame >= 9 {
                    AddSetStatePacketActiveObject(queue, c.state, vec![3, 0], 0, true);
                } else if phase != 1 && finished {
                    AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
                }
                Ok(true)
            }
            Some(State::Blache | State::GhostStepSlash) if phase == 0 && finished => {
                AddSetStatePacketActiveObject(queue, c.state, vec![1], 0, true);
                Ok(true)
            }
            Some(State::GhostStepSlash)
                if phase == 1 && finished && !common.delayed_hits.targets.is_empty() =>
            {
                AddSetStatePacketActiveObject(queue, c.state, vec![2], 0, true);
                Ok(true)
            }
            Some(State::GhostStepSlash) if phase == 2 => {
                if self.ghost.slash.finished(res) {
                    AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
                }
                Ok(true)
            }
            // 空中动作由 update_ghost_objects 检查触地与收招，不能再走通用的站立请求。
            Some(State::Kalla) if phase == 1 => Ok(true),
            Some(State::Kalla) if phase == 2 && self.ghost.finisher < 3 => Ok(true),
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
        if !pressed || !common.active(82) {
            return false;
        }
        let phase = match c.state {
            // 78F72E 已在 +484 排队的拾取请求优先。
            Action::Standing | Action::Running
                if queue.pending.as_ref().is_some_and(|q| q.state == Action::PickUp) =>
            {
                return true;
            }
            Action::Standing | Action::Running => 0,
            Action::Jump if c.jump_phase == JumpPhase::Airborne => 1,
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
            State::HardAttack => 6,
            State::GhostStepSlash => 60,
            State::Kalla => 82,
            State::Blache => 87,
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
            State::HardAttack => {
                ensure!(
                    v.rank(5) > 0 && matches!(args,[1,0] if !same)
                        || (same
                            && self.ghost.charging
                            && (matches!((previous, args), (1, [2, 0..=i32::MAX]))
                                || previous == 2 && self.ghost.full && args == [3, 0])),
                    "invalid hard attack stage"
                );
                match phase {
                    1 => (1, None, 2),
                    2 => (1, Some(0), 2),
                    _ => (17, Some(20), 2),
                }
            }
            State::GhostStepSlash => {
                if args == [2] && same && previous == 1 {
                    self.ghost.phase = 2;
                    return self.ghost.slash.start(r, fx, request);
                }
                ensure!(
                    matches!(args,[0] if !same && r.common_skills.active(18))
                        || matches!(args,[1] if same&&previous==0),
                    "invalid ghost step slash"
                );
                if phase == 0 {
                    (18, None, 4)
                } else {
                    (19, Some(21), 0)
                }
            }
            State::Kalla => {
                ensure!(
                    !same && r.common_skills.active(82) && matches!(args, [0..=2]),
                    "invalid Kalla attack"
                );
                (68 + phase as usize, None, 4)
            }
            State::Blache => {
                ensure!(
                    matches!(args,[0] if !same) || matches!(args,[1] if same&&previous==0),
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
        r.action.current_attack_skill = if id == 6 { 5 } else { id };
        // 79969D、7996C7 空中沿用跳跃移动并累计攻击次数。三段卡洛均依施放速度播放。
        let move_rate = if state == State::Kalla && phase == 1 {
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
        basic::finish_motion(r, entry(request))?;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let res = &mut r.resources;
        let now = res.now_ms;
        match (state, phase) {
            (State::HardAttack, 1) => {
                self.ghost.full = false;
                self.ghost.charge_limit = v.fixed(6, 1);
                self.ghost.delay = res.motions.body_frame_time(ActionMotion::Extra, 1, 1)?;
                res.motions.seek_frame(0, now)?;
                res.motions.set_paused(true, now)?;
                res.play("SM_GUE_CHARGE");
            }
            (State::HardAttack, 2) => {
                // 79447E 同一状态内跳过 562570，79469A 仍用本次蓄力开始时保存的 +3784。
                let limit = self.ghost.charge_limit;
                let elapsed = args[1];
                self.ghost.full = elapsed >= limit;
                let percent = v.percent(5, 0);
                let fixed = v.damage(5, 1);
                let bonus = GetUniformVelocity(0., v.level(6, 0) as f32, elapsed, limit);
                let info = &mut res.motions.attack;
                basic::set_skill_damage(info, percent, fixed)?;
                SetCurrentAttackBonusRate(info, percent * (100 + bonus) / 100 - 100);
                res.motions.seek_frame(1, now)?;
                res.play("R_SM_GUE");
                res.weapon_attack(0, 2);
                let scale = v.fixed(5, 0) as f32 * 0.01;
                fx.attach_melee(r, scale, [40, 0])?;
            }
            (State::HardAttack, 3) => {
                let speed = v.fixed(6, 2);
                let acceleration = v.fixed(6, 3);
                self.attach(res, fx, "wave-down", 1, [0; 2])?;
                self.attach(res, fx, "wave-up", 2, [0; 2])?;
                basic::decelerate(r, 0, speed, acceleration)?;
                basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])?;
                self.begin_drive(r, modifier);
            }
            (State::GhostStepSlash, 0) => {
                res.play("KEIGA_ATK");
                self.ghost.slash.begin(r, fx);
                self.advance_ghost_step(r, fx)?;
            }
            (State::GhostStepSlash, 1) => {
                r.common_skills.delayed_hits.collecting = true;
                self.ghost.slash.distance = v.fixed(60, 0);
                SetCurrentAttackBonusRate(&mut res.motions.attack, v.percent(60, 0) - 100);
                self.pending = Some(20026);
                self.attach(res, fx, "ghoststepslash/move", 1, [0; 2])?;
                self.advance_ghost_step(r, fx)?;
            }
            (State::Kalla, _) => {
                let (base, layers): (_, &[i32]) = match phase {
                    0 => ("land", &[-2, -1, 1, 2]),
                    1 => ("air", &[1, 2]),
                    _ => ("finishready", &[-1, 1, 2, 3]),
                };
                if phase == 2 {
                    self.ghost.finisher = 0;
                    r.common_skills.remove_effect(82);
                    res.play("SM_KALRA_FIN");
                    res.play("KALA_READY");
                } else {
                    res.play("SM_KALRA_ATK");
                }
                for (i, &layer) in layers.iter().enumerate() {
                    self.attach(res, fx, &format!("kalla/{base}{}", i + 1), layer, [0; 2])?;
                }
            }
            (State::Blache, 0) => {
                let ms = GetCastTime(&v.skills.skills[&87], v.modifier);
                r.common_skills.gauge_ms = Some(ms);
                let duration = res.motions.body_duration(ActionMotion::Extra, 87)?;
                let speed = res.animation_percent * duration as f32 / ms as f32;
                res.motions.change_speed(speed, now)?;
            }
            (State::Blache, 1) => {
                self.pending = Some(20053);
                self.attach(res, fx, "blache/smash", 1, [0; 2])?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
