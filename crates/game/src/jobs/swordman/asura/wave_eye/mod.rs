//! 791459、79C1E6：暗天波动眼。角色掌管持续时间和输入，四类物件各自持有动作时钟。
use dnf_pvf::equipment::change_status as stat;

pub(super) const PREPARING: i32 = 0;
pub(super) const ACTIVATE: i32 = 1;

use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::WAVE_EYE;

use crate::global::effects::StartDrawCastGauge;
use crate::global::effects::EndDrawCastGauge;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentFrameIndex, Rewind};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::object::{GetCastSpeed, GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::action_effects::MapLayerFade;
use crate::{
    character::equipment_effects::{AuraActor, AuraChanges, CNRDAuraModule},
    jobs::common::CommonSkills,
    passive_object::{
        StationaryCreation,
        wave_eye::{Claw, Parameters},
    },
};
use dnf_pvf::equipment::ItemAura;
use dnf_pvf::town::Layer;

#[derive(Default)]
pub(crate) struct WaveEye {
    pub(crate) screens: Vec<MapLayerFade>,
    slow_rates: [f32; 3],
    quality: usize,
    params: Option<Box<Parameters>>,
    auras: Option<[CNRDAuraModule; 2]>,
    layers: Option<[usize; 2]>,
    phase: i32,
    pub(super) combo: bool,
    pub(super) emitted: bool,
    started: i32,
    duration: i32,
    requested: bool,
    finish: Option<i32>,
}

/// 状态编号只在职业模块解析，动作 51 的两个阶段共用一个状态。
pub(super) fn handles(s: State) -> bool {
    matches!(
        s,
        State::WaveEye | State::WaveEyeClaw | State::WaveEyeWing | State::WaveEyeSpear
    )
}

/// 77E763..77E7CB 冰刃、地裂和爆炎分别读取觉醒静态列 6、7、8。
pub(crate) fn cool_time(
    r: &CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
    id: i32,
) -> Option<i32> {
    let column = match id {
        skill_id::ICE_WAVE => 6,
        skill_id::NORMAL_WAVE => 7,
        skill_id::FIRE_WAVE => 8,
        _ => return None,
    };
    Some(crate::global::skill::GetIntData(GetSkill(&r.skills, WAVE_EYE)?, column, Some(env)))
}

impl WaveEye {
    /// 5C91D0 的光环图层跟随附加状态，主体换动作时继续推进。
    pub(super) fn keeps_layer(&self, index: usize) -> bool {
        self.layers.is_some_and(|slots| slots.contains(&index))
    }

    /// 旧地图移除终结物件和扫描结果，持续时间仍以发动时刻为准。
    pub(super) fn leave_room(&mut self) {
        if let Some(auras) = &mut self.auras {
            for aura in auras {
                aura.members.clear();
            }
        }
    }

    /// 5C9920、5C9A10 独立查询命中与攻击速度的范围，5C9730、5C98B0 按绝对值比较。
    pub(crate) fn scan(
        &mut self,
        now: i32,
        owner: AuraActor,
        actors: &[AuraActor],
        out: &mut AuraChanges,
    ) {
        let Some(auras) = &mut self.auras else { return };
        if owner.excluded {
            return;
        }
        for actor in actors {
            let inside = !actor.excluded
                && crate::global::motion::GetDistanceObject(
                    owner.position,
                    actor.position, false,
                ) <= auras[0].aura.radius;
            for layer in &mut self.screens {
                layer.set_inside(actor.identity, inside, now);
            }
        }
        for (aura, kind) in auras.iter_mut().zip([0x3e, 0x3f]) {
            aura.scan_relation(now, owner, actors, 250, true);
            for &id in &aura.members {
                let mut change = aura.aura.change.clone();
                if kind == 0x3f
                    && let Some(&(target, armor)) = out.targets.get(&id)
                {
                    change.value *= target.slow_rate(armor, self.slow_rates);
                }
                out.insert_single(id, kind, change, |old, new| new.abs() >= old.abs());
            }
        }
    }

    /// 791473 再按直接进入终结分支。首次发动先查 52，再进行一次普通技能消费。
    pub(super) fn request(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        common: &CommonSkills,
    ) -> Result<bool> {
        if input.match_skill(skill_id::WAVE_EYE)?.is_none() {
            return Ok(false);
        }
        if common.active(skill_id::WAVE_EYE) {
            self.requested = true;
            return Ok(true);
        }
        if !common.active(skill_id::DOT_AREA) {
            return Ok(false);
        }
        basic::request_matched_skill(input, queue, skill_id::WAVE_EYE, Action::for_job(State::WaveEye), &[PREPARING])
    }

    /// 78CA03 仍按原技能检查输入、冷却和学习等级，此次使用的消耗开关均为零。
    pub(super) fn request_wave(
        &self,
        id: i32,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        let state = match id {
            skill_id::NORMAL_WAVE => State::WaveEyeWing,
            skill_id::ICE_WAVE => State::WaveEyeClaw,
            skill_id::FIRE_WAVE => State::WaveEyeSpear,
            _ => return Ok(false),
        };
        if input.match_skill(id)?.is_none()
            || !input.use_skill(id, SkillUseOptions::NO_COST)?
        {
            return Ok(false);
        }
        Ok(AddSetStatePacketActiveObject(
            queue,
            Action::for_job(state),
            vec![],
            1,
            true,
        ))
    }

    /// 791545..791630 按动作结束位请求下一阶段。接收端不自行提交请求。
    pub(super) fn step(&self, state: Action, finished: bool, queue: &mut StateRequestQueue) {
        if finished {
            if state.job::<State>() == Some(State::WaveEye) && self.phase == PREPARING {
                AddSetStatePacketActiveObject(queue, state, vec![ACTIVATE], 0, true);
            } else {
                AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
            }
        }
    }
}

impl Techniques {
    /// 79C258..79C77C 装载五个动作对应的 ANI 和四类被动对象。
    pub(super) fn load_eye(&mut self, a: &Archive, names: &mut Vec<String>) -> Result<()> {
        self.eye.params = Some(Box::new(Parameters::load(a)?));
        self.eye.screens = vec![
            MapLayerFade::load(
                a,
                "character/swordman/effect/animation/waveeye/bottomlayer.ani",
                Layer::Bottom,
                150,
            )?,
            MapLayerFade::load(
                a,
                "character/swordman/effect/animation/waveeye/middlebacklayer.ani",
                Layer::Middleback,
                255,
            )?,
        ];
        names.extend(
            [
                "aurarange1",
                "aurarange2",
                "attack1",
                "attack2",
                "attack3",
                "wing1",
                "wing2",
            ]
            .map(|p| format!("waveeye/{p}")),
        );
        for id in 20055..=20058 {
            self.objects
                .insert(id, ObjectDefinition::load(a, u32::from(id))?.into());
        }
        Ok(())
    }

    /// 79C1E6 首段读施法时间，次段才安装光环。光翼只安装 CHR 的第 66 号攻击。
    pub(super) fn enter_eye(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
        state: State,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&skill_id::WAVE_EYE) && v.rank(skill_id::WAVE_EYE) > 0,
            "missing wave eye"
        );
        let (id, motion, phase) = match (state, request.arguments.as_slice()) {
            (State::WaveEye, [PREPARING]) if r.common_skills.active(skill_id::DOT_AREA) && !r.common_skills.active(skill_id::WAVE_EYE) => {
                (WAVE_EYE, 89, PREPARING)
            }
            (State::WaveEye, [ACTIVATE])
                if GetState(&r.action) == request.state && self.eye.phase == PREPARING =>
            {
                (WAVE_EYE, 90, ACTIVATE)
            }
            (State::WaveEyeClaw, []) => (skill_id::ICE_WAVE, 94, PREPARING),
            (State::WaveEyeWing, []) => (skill_id::NORMAL_WAVE, 95, PREPARING),
            (State::WaveEyeSpear, []) => (skill_id::FIRE_WAVE, 96, PREPARING),
            _ => anyhow::bail!("invalid wave eye phase"),
        };
        ensure!(
            id == skill_id::WAVE_EYE || (r.common_skills.active(skill_id::WAVE_EYE) && v.rank(id) > 0 && self.loaded.contains(&id)),
            "inactive wave eye"
        );
        let ms = if motion == 89 {
            GetCastTime(&v.skills.skills[&WAVE_EYE], v.modifier)
        } else {
            0
        };
        let pct = if motion == 95 {
            v.percent(skill_id::WAVE_EYE, 6) - 100
        } else {
            0
        };
        let now = r.resources.now_ms;
        let attack = (motion == 95).then(|| self.attacks[&66]);
        basic::begin_extra(r, motion, attack)?;
        r.action.current_attack_skill = id;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        let rate = if motion == 89 {
            ensure!(ms > 0, "invalid wave eye duration");
            r.resources
                .current_motion()
                .context("missing wave eye cast")?
                .1
                .clip
                .duration_ms() as f32
                / ms as f32
        } else {
            1.
        };
        r.movement.SetStaticSpeedInfo([RateSource::Cast as i32; 2],
            [1000; 2],
            [rate; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::finish_motion(
            r,
            ActionEntryRequest::from(request),
        )?;
        self.eye.phase = phase;
        self.eye.emitted = false;
        match motion {
            89 => {
                let gauge_duration = r.resources
                        .current_motion()
                        .context("missing cast")?
                        .1
                        .clip
                        .duration_ms();
                StartDrawCastGauge(r, gauge_duration, true)
            }
            90 => {
                EndDrawCastGauge(r);
                let mut v = Values {
                    skills: &r.skills,
                    modifier,
                };
                let mut aura = |col, kind, percent, factor| {
                    let radius = v.fixed(skill_id::WAVE_EYE, col + 1) / 2;
                    let change = crate::global::status::CreateChangeStatus(
                        kind,
                        percent,
                        v.level(skill_id::WAVE_EYE, col) as f32 * factor,
                    );
                    CNRDAuraModule::new(ItemAura { radius, change }, None, None)
                };
                let auras = [aura(0, stat::STUCK, false, 0.1), aura(1, stat::ATTACK_SPEED, true, -0.1)];
                self.eye.slow_rates = [3, 4, 5].map(|i| v.fixed(skill_id::WAVE_EYE, i) as f32 * 0.01);
                let radius = auras[0].aura.radius;
                self.eye.started = now;
                self.eye.duration = v.fixed(skill_id::WAVE_EYE, 0);
                self.eye.requested = false;
                self.eye.finish = None;
                self.eye.auras = Some(auras);
                for screen in &mut self.eye.screens {
                    Rewind(&mut screen.clock, now)?;
                    screen.set_inside(r.network_identity.unwrap_or_default(), true, now);
                }
                r.common_skills
                    .timed_changes(88, now, self.eye.duration + 1000, vec![]);
                r.resources.play("A_DARK");
                let slots =
                    ["waveeye/aurarange1", "waveeye/aurarange2"].map(|name| self.layers[name]);
                self.eye.layers = Some(slots);
                for slot in slots {
                    let fx = &mut fx.animations[slot];
                    Self::play(&r.resources, fx, -1, [0; 2])?;
                    fx.animation.setSpeedRate(100., now)?;
                    fx.animation.set_flip_type(3);
                    fx.scale = radius as f32 / 248.;
                }
            }
            95 => {
                SetCurrentAttackBonusRate(&mut r.resources.motions.attack, pct);
                self.attach(&r.resources, fx, "waveeye/wing1", -1, [0, -80])?;
                self.attach(&r.resources, fx, "waveeye/wing2", 1, [0, -80])?;
            }
            96 => r.resources.play("A_FIREWAVE"),
            _ => {}
        }
        Ok(())
    }

    /// 5C9EB5 只在剩余时间短于终结动画且未触发时创建，64C379 破碎 200 毫秒后撤销。
    pub(crate) fn advance_eye(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        quality: usize,
    ) -> Result<()> {
        self.eye.quality = quality;
        let now = r.resources.now_ms;
        for screen in &mut self.eye.screens {
            screen.advance(now)?;
        }
        let Some([_, loop_slot]) = self.eye.layers else {
            return Ok(());
        };
        let time = self
            .eye
            .params
            .as_ref()
            .context("missing wave eye parameters")?
            .break_time;
        if r.hp.dead
            || !r.common_skills.active(skill_id::WAVE_EYE)
            || self
                .eye
                .finish
                .is_some_and(|t| now.wrapping_sub(t) >= time + 200)
        {
            r.common_skills.remove_effect(skill_id::WAVE_EYE);
            for slot in self.eye.layers.take().unwrap() {
                fx.animations[slot].attached = false;
            }
            self.eye.auras = None;
            for screen in &mut self.eye.screens {
                screen.close(now);
            }
            self.eye.requested = false;
            return Ok(());
        }
        if IsMyControlObject(r)
            && self.eye.finish.is_none()
            && self.eye.duration - now.wrapping_sub(self.eye.started) < time + 200
        {
            self.eye.requested = true;
        }
        if !fx.animations[loop_slot].attached {
            let layer = &mut fx.animations[loop_slot];
            Rewind(&mut layer.animation, now)?;
            layer.attached = true;
        }
        Ok(())
    }

    /// 7814D0、78C07C、787977、5C8F30 的创建均归原角色，接收端不生成后继物件。
    pub(super) fn emit_eye(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if v.rank(skill_id::WAVE_EYE) <= 0 {
            return Ok(());
        }
        let params = self
            .eye
            .params
            .as_ref()
            .context("missing wave eye parameters")?;
        let right = GetDirection(&r.resources) == Direction::Right;
        let sign = if right { 1 } else { -1 };
        let [x, y, z] = r.position();
        for claw in std::mem::take(&mut world.eye_claws) {
            self.spawn_eye(
                r,
                world,
                20056,
                claw.power,
                claw.position,
                claw.right,
                &claw.data,
                None,
                now,
            )?;
        }
        if std::mem::take(&mut self.eye.requested)
            && self.eye.finish.is_none()
            && r.common_skills.active(skill_id::WAVE_EYE)
        {
            self.spawn_eye(
                r,
                world,
                20058,
                v.damage(skill_id::WAVE_EYE, 9),
                [x, y, z],
                right,
                &[],
                None,
                now,
            )?;
            self.eye.finish = Some(now);
        }
        if self.eye.emitted {
            return Ok(());
        }
        let frame = r
            .resources
            .motions
            .motion_snapshot()
            .map_or(-1, |m| GetCurrentFrameIndex(&m));
        match GetState(&r.action).job::<State>() {
            Some(State::WaveEyeClaw) if frame >= 2 => {
                let mut clock = r.damage.clock;
                let claw = Claw::new(
                    [x + sign * params.claw_start, y - params.claw_y / 2, 0],
                    right,
                    v.percent(skill_id::WAVE_EYE, 5) - 100,
                    0,
                    params.claws,
                    || {
                        crate::random::next_time_random(
                            None,
                            &mut r.damage.random.borrow_mut(),
                            &mut clock,
                        )
                    },
                );
                self.spawn_eye(
                    r,
                    world,
                    20056,
                    claw.power,
                    claw.position,
                    right,
                    &claw.data,
                    None,
                    now,
                )?;
            }
            Some(State::WaveEyeSpear) => {
                let target = world.eye_target(params, [x, y, z], sign);
                // 7815F5 和 79C2C0 共用 4C9520 的 +248、+250 施放速度。
                let speed = GetCastSpeed(&r.resources.attributes).max(1) as f32 * 0.1;
                let mut data = [0; 10];
                for (i, n) in target.into_iter().enumerate() {
                    data[2 * i..2 * i + 2].copy_from_slice(&(n as i16).to_le_bytes());
                }
                data[6..].copy_from_slice(&speed.to_le_bytes());
                let power = v.percent(skill_id::WAVE_EYE, 7) - 100;
                for [dx, dy, dz] in Parameters::SPEARS {
                    self.spawn_eye(
                        r,
                        world,
                        20055,
                        power,
                        [x + sign * dx, y + dy, z + dz],
                        right,
                        &data,
                        None,
                        now,
                    )?;
                }
            }
            _ if self.eye.combo
                && GetState(&r.action) == Action::NormalAttack
                && r.action.getAttackIndex() == 2
                && frame >= 2 =>
            {
                self.spawn_eye(
                    r,
                    world,
                    20057,
                    v.percent(skill_id::WAVE_EYE, 8) - 100,
                    [x + sign * params.wheel_x, y, z + params.wheel_z],
                    right,
                    &[],
                    None,
                    now,
                )?;
            }
            _ => return Ok(()),
        }
        self.eye.emitted = true;
        Ok(())
    }

    /// 4FA3A0 的三种附加数据布局。创建时保留当前方向、位置及本次独立攻击副本。
    fn spawn_eye(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        index: u16,
        power: i32,
        position: [i32; 3],
        right: bool,
        data: &[u8],
        remote: Option<[u16; 2]>,
        now: i32,
    ) -> Result<()> {
        let definition = self.objects[&index].clone();
        let id = if let Some([network, uid]) = remote {
            world.create_stationary(
                definition,
                position,
                right,
                power,
                now,
                (network, Some(uid)),
            )?
        } else {
            world.create_at_level(definition, position.map(|v| v as f32), right, now, power)?
        };
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("wave eye object missing")?;
        o.install_eye(data, now, r.age_type, self.eye.quality)?;
        if remote.is_none()
            && let Some(owner) = r.network_identity
        {
            macro_rules! packet {
                ($len:literal) => {
                    StationaryObjectPacket::<$len> {
                        owner: Some(owner),
                        identity: o.local_identity(),
                        index,
                        parameter: power,
                        direction: right.into(),
                        position: position.map(|n| n as i16),
                        data: data.try_into()?,
                    }
                };
            }
            o.stationary_creation = Some(Box::new(match index {
                20055 => StationaryCreation::WaveEyeSpear(packet!(10)),
                20056 => StationaryCreation::WaveEyeClaw(packet!(9)),
                _ => StationaryCreation::Empty(
                    packet!(0),
                    if index == 20058 { owner } else { [u16::MAX, 0] },
                ),
            }));
        }
        Ok(())
    }

    /// 944CEE 收到物件时核对技能、参数、席位及归属，终结和后继都只应用一次。
    pub(super) fn receive_eye(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        h: PassiveObjectHeader,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || !self.loaded.contains(&skill_id::WAVE_EYE)
            || h.owner != r.network_identity
            || h.identity[0] != passive_network(seat)
            || h.identity[1] == u16::MAX
            || h.moving
            || world
                .instances
                .iter()
                .any(|o| o.local_identity() == h.identity)
        {
            return Ok(false);
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if v.rank(skill_id::WAVE_EYE) <= 0 {
            return Ok(false);
        }
        let power = match h.index {
            20055 => v.percent(skill_id::WAVE_EYE, 7) - 100,
            20056 => v.percent(skill_id::WAVE_EYE, 5) - 100,
            20057 => v.percent(skill_id::WAVE_EYE, 8) - 100,
            20058 => v.damage(skill_id::WAVE_EYE, 9),
            _ => return Ok(false),
        };
        if h.parameter != power {
            return Ok(false);
        }
        let (p, d, data) = match h.index {
            20055 => {
                let p = StationaryObjectPacket::<10>::decode_body(body)?;
                let speed = f32::from_le_bytes(p.data[6..].try_into()?);
                if !speed.is_finite() || speed <= 0. || v.rank(skill_id::FIRE_WAVE) == 0 {
                    return Ok(false);
                }
                (p.position, p.direction, p.data.to_vec())
            }
            20056 => {
                let p = StationaryObjectPacket::<9>::decode_body(body)?;
                if !Claw::valid(&p.data, self.eye.params.as_ref().unwrap().claws) || v.rank(skill_id::ICE_WAVE) == 0
                {
                    return Ok(false);
                }
                (p.position, p.direction, p.data.to_vec())
            }
            _ => {
                let secondary = if h.index == 20058 {
                    r.network_identity.unwrap()
                } else {
                    [u16::MAX, 0]
                };
                let p = StationaryObjectPacket::<0>::decode_with_secondary(body, secondary)?;
                if h.index == 20058 && (!r.common_skills.active(skill_id::WAVE_EYE) || self.eye.finish.is_some()) {
                    return Ok(false);
                }
                (p.position, p.direction, vec![])
            }
        };
        if !d.horizontal() {
            return Ok(false);
        }
        self.spawn_eye(
            r,
            world,
            h.index,
            power,
            p.map(i32::from),
            d.initial_right(),
            &data,
            Some(h.identity),
            now,
        )?;
        if h.index == 20058 {
            self.eye.finish = Some(now);
        }
        Ok(true)
    }
}

impl Techniques {
    /// 暗天波动眼和仍存活的沼泽需要本帧场景内的目标种类。
    pub(in crate::jobs) fn needs_aura_target_kinds(&self, r:&CharacterRuntime) -> bool {
        r.common_skills.active(skill_id::WAVE_EYE) || self.has_live_swamp()
    }
}
