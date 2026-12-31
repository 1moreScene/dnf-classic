//! 78EF8F、798D2D 和 78688B。状态 40 只在起手与收尾切换，连斩使用角色 1A。
use crate::global::animation::GetCustomAni;
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    character::action_entry::ActionEntryEnvironment, numeric::truncate_i32,
};
use dnf_protocol::peer::{PassiveObjectPacket, SkillEffectPacket, StraightParticle};
use dnf_pvf::particle::ParticleDocument;
use std::collections::VecDeque;

pub(super) const LAYERS: [&str; 2] = ["illusionslash/upper", "illusionslash/smash"];
// DEA100 的八项与 77E5A9 取模同序。77E6D4 把当前额外动作下标加 4E0E。
const MOTIONS: [usize; 8] = [51, 53, 52, 54, 53, 51, 54, 52];
const SKILL: i32 = 73;

#[derive(Default)]
pub(crate) struct Illusion {
    wave: Option<Arc<ParticleDocument>>,
    presses: VecDeque<i32>,
    started: i32,
    step: usize,
    count: i32,
    finish: Option<i32>,
    stage: u8,
    received: bool,
    scale: f32,
    pub(super) pending: Option<u16>,
    pub(crate) notification: Option<SkillEffectPacket<1>>,
}

impl Techniques {
    /// 798D2D..798F7F 起手无本体 ATK，收尾先装 47 号上斩。两段重置水平运动。
    pub(super) fn enter_illusion(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        request: &StateRequest,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            v.rank(SKILL) > 0 && self.loaded.contains(&SKILL),
            "unlearned illusion slash"
        );
        let damage = v.percent(SKILL, 0);
        let illusion = &mut self.illusion;
        illusion.received = false;
        illusion.notification = None;
        match request.arguments.as_slice() {
            [0] => {
                basic::begin_extra(r, MOTIONS[0], None)?;
                illusion.started = r.resources.now_ms;
                illusion.presses.clear();
                illusion.count = 0;
                illusion.step = 0;
                illusion.finish = None;
                illusion.pending = IsMyControlObject(r).then_some(0x4e0e + MOTIONS[0] as u16);
                r.resources.play("SM_HOANYOUNG_START");
                let sound = r.resources.weapon_sound(0);
                r.resources.play(&sound);
            }
            [1, power @ 0..=100] => {
                basic::begin_motion(r, 55, self.attacks[&47])?;
                illusion.finish = Some(*power);
                illusion.pending = None;
                illusion.stage = 0;
                illusion.scale = match kind.index() {
                    3 => 1.,
                    0 => 0.85,
                    _ => 0.9,
                };
                SetCurrentAttackBonusRate(&mut r.resources.motions.attack, damage - 100);
            }
            _ => anyhow::bail!("invalid illusion slash arguments"),
        }
        r.action.current_attack_skill = SKILL;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([2; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: request.arguments.clone(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )
    }

    /// 789EA4、78F051 分别推进本地和远端收尾帧。只有角色控制端采样连按和请求换段。
    pub(super) fn illusion_step(
        &mut self,
        c: &CommonActionControl,
        kind: SwordmanWeapon,
        res: &mut CharacterResources,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        fx: &mut PlayerEffects,
        attack: bool,
    ) -> Result<bool> {
        if !self.illusion.accepting_presses() {
            if self.illusion.stage == 0 && c.animation_frame >= 2 {
                self.attach(res, fx, LAYERS[0], 1, [0; 2])?;
                fx.animations[self.layers[LAYERS[0]]].scale = self.illusion.scale;
                self.illusion.stage = 1;
            }
            if self.illusion.stage == 1 && c.animation_frame >= 6 {
                self.attach(res, fx, LAYERS[1], 2, [0; 2])?;
                res.install_attack_info(Some(self.attacks[&48]))?;
                let mut v = Values {
                    skills: input.skills,
                    modifier: &mut input.environment.modifier,
                };
                SetCurrentAttackBonusRate(&mut res.motions.attack, v.percent(SKILL, 0) - 100);
                self.illusion.pending = c.controlling.then_some(20037);
                res.play("SM_HOANYOUNG_FIN");
                self.illusion.stage = 2;
            }
            if c.controlling
                && c.pause_kind != PauseKind::Full
                && res.motions.motion_snapshot().is_some_and(|s| s.finished)
            {
                AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
            }
            return Ok(true);
        }
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(true);
        }
        let now = res.now_ms;
        if attack || input.match_skill(SKILL)?.is_some() {
            self.illusion.presses.push_back(now);
        }
        if c.animation_frame < 3 {
            return Ok(true);
        }
        let mut v = Values {
            skills: input.skills,
            modifier: &mut input.environment.modifier,
        };
        let (limit, power) = self.illusion.combo(now, kind, &mut v)?;
        if self.illusion.count >= limit - 1 {
            AddSetStatePacketActiveObject(queue, c.state, vec![1, power], 0, true);
        } else {
            let next = (self.illusion.step + 1) % MOTIONS.len();
            self.illusion.change(res, next, true)?;
        }
        Ok(true)
    }
}

impl Illusion {
    /// 收尾已经确定威力，不再计入攻击键或幻影剑舞的按下次数。
    pub(super) fn accepting_presses(&self) -> bool {
        self.finish.is_none()
    }

    /// 43F720 的整数插值，控制端和回放端使用同一份实时等级列与静态列。
    fn wave_values(v: &mut Values<'_>, power: i32) -> (i32, i32, u8) {
        let value = |a: i32, b: i32| GetUniformVelocity(a as f32, b as f32, power, 100);
        (
            value(v.percent(SKILL, 1), v.percent(SKILL, 2)) - 100,
            value(v.fixed(SKILL, 13), v.fixed(SKILL, 14)),
            value(v.fixed(SKILL, 16), v.fixed(SKILL, 17)) as u8,
        )
    }

    /// 789FAF..78A106 从 PTL 复制基础运动，再写本次的寿命、纵轴方向和 Y 轴偏角。
    fn motion(
        &self,
        v: &mut Values<'_>,
        position: [i32; 3],
        right: bool,
        dir: u8,
        life: i32,
    ) -> Result<StraightParticle> {
        let doc = self.wave.as_ref().context("missing illusion PTL")?;
        let yaw = match dir {
            2 => -v.fixed(SKILL, 15),
            3 => v.fixed(SKILL, 15),
            4 => 0,
            _ => anyhow::bail!("invalid wave direction"),
        };
        Ok(StraightParticle {
            position,
            right,
            straight_x: true,
            speed: doc.axes[0].first,
            yaw: yaw.try_into()?,
            pitch: doc.rotation[1].try_into()?,
            roll: doc.rotation[2].try_into()?,
            life,
            alpha: doc.transparency.unwrap_or([100; 2]).map(|n| n as u8),
        })
    }

    /// 77E610 和 78A106 的附加参数分别为主体动画速度及方向、最大命中次数。
    pub(super) fn emit(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        defs: &BTreeMap<u16, Arc<ObjectDefinition>>,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        let Some(index) = self.pending.take() else {
            return Ok(());
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let mut pos = r.position();
        let right = GetDirection(&r.resources) == Direction::Right;
        let now = r.resources.now_ms;
        let def = defs[&index].clone();
        if index == 20037 {
            let power = self.finish.context("missing wave power")?;
            let (parameter, life, hits) = Self::wave_values(&mut v, power);
            let dir = r.resources.input_directions[1] as u8;
            pos[0] += if right { 65 } else { -65 };
            let motion = self.motion(&mut v, pos, right, dir, life)?;
            let data = vec![dir, hits];
            let object = world.skill_particle(
                def,
                self.wave.as_ref().unwrap(),
                &motion,
                parameter,
                now,
                None,
            )?;
            object.illusion_wave(dir, hits, now)?;
            if let Some(owner) = r.network_identity {
                object.register_creation(owner, [u16::MAX, 0], motion, parameter, data)?;
            }
        } else {
            let parameter = v.percent(SKILL, 0) - 100;
            pos[1] += 1;
            pos[2] += 1;
            let speed = r
                .resources
                .current_motion()
                .context("missing illusion motion")?
                .1
                .speed_percent;
            let id = world.create_at_level(def, pos.map(|x| x as f32), right, now, parameter)?;
            let obj = world
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing illusion melee")?;
            // D74FEC +1A4 调用 6462B0，D75384 的远程剑气仅调用 4FD250。
            r.resources.install_weapon_attack_change(obj.attack.as_mut(), now);
            obj.illusion_melee(speed, now)?;
            if let Some(owner) = r.network_identity {
                let packet = StationaryObjectPacket {
                    owner: Some(owner),
                    identity: obj.local_identity(),
                    index,
                    parameter,
                    direction: if right {
                        ObjectDirection::Right
                    } else {
                        ObjectDirection::Left
                    },
                    position: pos.map(|x| x as i16),
                    data: speed.to_le_bytes(),
                };
                obj.stationary_creation = Some(Box::new(
                    crate::passive_object::StationaryCreation::Actor(packet, owner),
                ));
            }
            if self.count > 0 {
                self.notification = r.network_identity.map(|identity| SkillEffectPacket {
                    identity,
                    skill: SKILL as u8,
                    data: [self.step as u8],
                });
            }
        }
        Ok(())
    }

    /// 944CEE 对移动和定点对象分别复核。远端不能自行指定伤害、寿命、轴速度和命中次数。
    pub(super) fn receive(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        defs: &BTreeMap<u16, Arc<ObjectDefinition>>,
        modifier: &mut SkillModifierChain,
        h: PassiveObjectHeader,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(owner) = r.network_identity else {
            return Ok(false);
        };
        let Some(def) = defs.get(&h.index) else {
            return Ok(false);
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if IsMyControlObject(r)
            || self.received
            || GetState(&r.action).job::<State>() != Some(State::IllusionSlash)
            || (h.index != 20037
                && (self.finish.is_some() || h.index != 0x4e0e + MOTIONS[self.step] as u16))
            || v.rank(SKILL) <= 0
            || h.owner != Some(owner)
            || h.identity[0] != passive_network(seat)
            || h.identity[1] == u16::MAX
            || world
                .instances
                .iter()
                .any(|o| o.local_identity() == h.identity)
        {
            return Ok(false);
        }
        if h.index == 20037 {
            let p = PassiveObjectPacket::decode_body(body)?;
            let Some(power) = self.finish else {
                return Ok(false);
            };
            let [dir, hits] = p.data[..] else {
                return Ok(false);
            };
            let (parameter, life, count) = Self::wave_values(&mut v, power);
            if p.secondary != [u16::MAX, 0]
                || p.parameter != parameter
                || hits != count
                || !(2..=4).contains(&dir)
                || p.motion != self.motion(&mut v, p.motion.position, p.motion.right, dir, life)?
            {
                return Ok(false);
            }
            world
                .skill_particle(
                    def.clone(),
                    self.wave.as_ref().unwrap(),
                    &p.motion,
                    parameter,
                    now,
                    Some(h.identity),
                )?
                .illusion_wave(dir, hits, now)?;
        } else {
            let p = StationaryObjectPacket::<4>::decode_with_secondary(body, owner)?;
            let speed = f32::from_le_bytes(p.data);
            if !p.direction.horizontal()
                || h.parameter != v.percent(SKILL, 0) - 100
                || !speed.is_finite()
                || speed <= 0.
                || r.resources
                    .current_motion()
                    .is_none_or(|(_, m)| m.speed_percent != speed)
            {
                return Ok(false);
            }
            let id = world.create_stationary(
                def.clone(),
                p.position.map(i32::from),
                p.direction.initial_right(),
                p.parameter,
                now,
                (h.identity[0], Some(h.identity[1])),
            )?;
            let obj = world
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing illusion replica")?;
            r.resources.install_weapon_attack_change(obj.attack.as_mut(), now);
            obj.illusion_melee(speed, now)?;
        }
        self.received = true;
        Ok(true)
    }

    /// 789FAF 指向角色目录下的运动 PTL，和 OBJ 下的显示粒子同名。
    pub(super) fn load(&mut self, a: &Archive) -> Result<()> {
        self.wave = Some(Arc::new(crate::global::particle::GetParticleInfo(a, "character/swordman/particle/illusionslash.ptl")?));
        Ok(())
    }

    /// 4E4970..4E4A7F 保留最近一秒的输入，首秒以已经过去的毫秒数折算。
    fn combo(&mut self, now: i32, kind: SwordmanWeapon, v: &mut Values<'_>) -> Result<(i32, i32)> {
        while self
            .presses
            .front()
            .is_some_and(|&t| now.wrapping_sub(t) > 1000)
        {
            self.presses.pop_front();
        }
        let elapsed = now.wrapping_sub(self.started).min(1000);
        let max = v.fixed(SKILL, 0) * 1000;
        ensure!(elapsed > 0 && max > 0, "invalid illusion input period");
        let rate = truncate_i32(self.presses.len() as f64 * 1_000_000. / f64::from(elapsed));
        let col = kind.index() as i32 * 2 + 1;
        let count = GetUniformVelocity(
            v.fixed(SKILL, col) as f32,
            v.fixed(SKILL, col + 1) as f32,
            rate,
            max);
        Ok((
            count,
            ((i64::from(rate) * 100 / i64::from(max)).min(100)) as i32,
        ))
    }

    /// 78688B 从 1A 取一个字节，替换主体并从第一帧重播，不再使用一次技能。
    fn change(&mut self, res: &mut CharacterResources, step: usize, local: bool) -> Result<()> {
        let body = GetCustomAni(&res.motions, MOTIONS[step]).context("missing illusion body")?;
        res.motions.setCurrentAnimation(Some(body))?;
        res.motions.seek_frame(0, res.now_ms)?;
        res.motions
            .change_speed(res.animation_percent, res.now_ms)?;
        self.received = false;
        self.step = step;
        self.count += 1;
        if local {
            self.pending = Some(0x4e0e + MOTIONS[step] as u16);
        }
        res.play("R_SM_HOANYOUNG");
        let sound = res.weapon_sound(0);
        res.play(&sound);
        Ok(())
    }

    /// 77E580 只允许当前连段的下一项；远端的被动对象必须等待独立的 15。
    pub(crate) fn receive_effect(
        &mut self,
        r: &mut CharacterRuntime,
        p: SkillEffectPacket<1>,
    ) -> Result<bool> {
        let step = usize::from(p.data[0]);
        if i32::from(p.skill) != SKILL
            || GetState(&r.action).job::<State>() != Some(State::IllusionSlash)
            || self.finish.is_some()
            || step != (self.step + 1) % MOTIONS.len()
        {
            return Ok(false);
        }
        self.change(&mut r.resources, step, false)?;
        Ok(true)
    }
}
