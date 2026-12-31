//! 799B0D、790996 邪光斩使用与鬼斩相同的主体，出手才生成独立的波。
use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::GRAND_WAVE;

use crate::global::effects::StartDrawCastGauge;
use crate::character::movement_control::RateSource;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetIntData};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{numeric::truncate_i32, random::interpolate_range};
use dnf_protocol::peer::{PassiveObjectPacket, StraightParticle};
use dnf_pvf::particle::ParticleDocument;

#[derive(Default)]
pub(crate) struct GrandWave {
    pub(super) doc: Option<Arc<ParticleDocument>>,
    pub(super) full_fx: Vec<crate::passive_object::EffectClip>,
    pub(crate) phase: GrandWavePhase,
    full_shown: bool,
    delay: i32,
    charge: i32,
    emitted: bool,
}

impl Techniques {
    /// 799B18、799E00 固定在第一帧等待读条。蓄力阶段由技能 51 的静态列零提供上限。
    pub(super) fn enter_grand_wave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
    ) -> Result<()> {
        let &[phase, charge] = request.arguments.as_slice() else {
            anyhow::bail!("invalid grand wave")
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let same = GetState(&r.action) == request.state;
        let phase = GrandWavePhase::from_native(phase);
        let prev = self.grand.phase;
        ensure!(
            v.rank(skill_id::GRAND_WAVE) > 0
                && self.grand.doc.is_some()
                && match phase {
                    GrandWavePhase::Preparing => !same && charge == 0,
                    GrandWavePhase::Charging => same && prev == GrandWavePhase::Preparing && charge == 0 && v.rank(skill_id::GRAND_WAVE_CHARGE) > 0,
                    GrandWavePhase::Release => same && (prev == GrandWavePhase::Preparing && charge == 0 || prev == GrandWavePhase::Charging && charge >= 0),
                    _ => false,
                },
            "invalid grand wave phase"
        );
        let ms = GetCastTime(&v.skills.skills[&GRAND_WAVE], v.modifier);
        let full = v.rank(skill_id::GRAND_WAVE_CHARGE) > 0 && charge >= v.fixed(skill_id::GRAND_WAVE_CHARGE, 0);
        if phase == GrandWavePhase::Release && full {
            super::asura::grant_mark(r, modifier, r.resources.now_ms)?;
        }
        basic::begin_extra(r, 1, None)?;
        r.action.current_attack_skill = skill_id::GRAND_WAVE;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::Cast as i32], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        basic::finish_motion(
            r,
            ActionEntryRequest::from(request),
        )?;
        let res = &mut r.resources;
        self.grand.phase = phase;
        self.grand.full_shown = false;
        self.grand.charge = charge;
        self.grand.emitted = false;
        res.motions.seek_frame(i32::from(phase == GrandWavePhase::Release), res.now_ms)?;
        res.motions.set_paused(phase != GrandWavePhase::Release, res.now_ms)?;
        match phase {
            GrandWavePhase::Preparing => {
                self.grand.delay = ms * 1000 / r.movement.animation_rate;
                StartDrawCastGauge(r, ms, true);
            }
            GrandWavePhase::Charging => {
                self.attach(res, fx, "grandwaveoncharge1", 1, [0; 2])?;
                self.attach(res, fx, "grandwaveoncharge2", 2, [0; 2])?;
                res.play("SM_GUE_CHARGE");
                res.play("AIR_SWORD_READY");
            }
            _ => {
                self.attach(res, fx, "grandwave", 1, [0; 2])?;
                res.play(if full {
                    "SM_SURA_JINGONG"
                } else {
                    "SM_JINGONG"
                });
            }
        }
        Ok(())
    }

    /// 78AF7F 仅达到蓄力上限时撤销两层附着，改在角色的当前坐标创建两份独立动画。
    pub(crate) fn advance_charge(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() != Some(State::GrandWave) || self.grand.phase != GrandWavePhase::Charging {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let full = GetIntData(&r.skills.skills[&skill_id::GRAND_WAVE_CHARGE], 0, Some(modifier));
        let elapsed = ChargeTime::elapsed(&r.resources) - full;
        if elapsed < 0 {
            return Ok(());
        }
        if !self.grand.full_shown {
            self.grand.full_shown = true;
            for name in ["grandwaveoncharge1", "grandwaveoncharge2"] {
                fx.animations[self.layers[name]].attached = false;
            }
            for clip in &self.grand.full_fx {
                world.effects.push(clip.CreatePooledObject(
                    now,
                    r.position(),
                    GetDirection(&r.resources) == Direction::Right,
                )?);
            }
            r.resources.play("GHOSTSLASH_CHARGE_END");
        }
        fx.motion_color = ChargeTime::full_color(elapsed)?;
        Ok(())
    }

    /// 7909BF、790AAA 只有控制者决定是否继续蓄力，出手帧四和十七使用跨帧判断。
    pub(super) fn grand_step(
        &mut self,
        c: &CommonActionControl,
        res: &CharacterResources,
        down: bool,
        learned: bool,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        let elapsed = ChargeTime::elapsed(res);
        match self.grand.phase {
            GrandWavePhase::Preparing if elapsed >= self.grand.delay => {
                AddSetStatePacketActiveObject(
                    queue,
                    c.state,
                    vec![if learned && down { GrandWavePhase::Charging } else { GrandWavePhase::Release }.native_code(), 0],
                    0,
                    true,
                );
            }
            GrandWavePhase::Charging if !down => {
                AddSetStatePacketActiveObject(queue, c.state, vec![GrandWavePhase::Release.native_code(), elapsed], 0, true);
            }
            GrandWavePhase::Release => {
                if c.animation_frame >= 4 && !self.grand.emitted {
                    self.pending = Some(20019);
                    self.grand.emitted = true;
                }
                if c.animation_frame >= 17 {
                    AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
                }
            }
            _ => {}
        }
        Ok(true)
    }
}

impl GrandWave {
    /// 790B70、790C01、790D24。每次施放单独修改 PTL 两个速度端点，附加参数按大小、间隔写入。
    pub(super) fn spawn(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        defs: &BTreeMap<u16, Arc<ObjectDefinition>>,
        modifier: &mut SkillModifierChain,
        peer: Option<(PassiveObjectPacket, u8)>,
        now: i32,
    ) -> Result<bool> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if GetState(&r.action).job::<State>() != Some(State::GrandWave)
            || self.phase != GrandWavePhase::Release
            || v.rank(skill_id::GRAND_WAVE) <= 0
        {
            return Ok(false);
        }
        let mut doc = self
            .doc
            .as_ref()
            .context("missing grand wave PTL")?
            .as_ref()
            .clone();
        let life = v.level(skill_id::GRAND_WAVE, 0);
        let mut damage = v.damage(skill_id::GRAND_WAVE, 1);
        let mut size = 100;
        let mut interval = v.fixed(skill_id::GRAND_WAVE, 0);
        let mut index = 20019;
        if self.charge > 0 && v.rank(skill_id::GRAND_WAVE_CHARGE) > 0 {
            let max = v.fixed(skill_id::GRAND_WAVE_CHARGE, 0);
            let lerp = |a, b| GetUniformVelocity(a as f32, b as f32, self.charge, max);
            let scale = interpolate_range(1., v.fixed(skill_id::GRAND_WAVE_CHARGE, 2) as f32 * 0.01, self.charge, max);
            doc.axes[0].first = doc.axes[0]
                .first
                .map(|n| truncate_i32(f64::from(n) * scale));
            damage += damage * lerp(0, v.level(skill_id::GRAND_WAVE_CHARGE, 0)) / 100;
            size = lerp(size, v.fixed(skill_id::GRAND_WAVE_CHARGE, 1));
            interval = lerp(interval, v.fixed(skill_id::GRAND_WAVE_CHARGE, 3));
            if self.charge >= max {
                index = 20008;
            }
        }
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut position = r.position();
        position[0] += if right { 80 } else { -80 };
        let motion = StraightParticle {
            position,
            right,
            straight_x: true,
            speed: doc.axes[0].first,
            yaw: doc.rotation[0].try_into()?,
            pitch: doc.rotation[1].try_into()?,
            roll: doc.rotation[2].try_into()?,
            life,
            alpha: doc.transparency.unwrap_or([100; 2]).map(|n| n as u8),
        };
        let data = [size, interval].map(|n| (n as u16).to_le_bytes()).concat();
        let identity = if let Some((p, seat)) = peer {
            if IsMyControlObject(r)
                || self.emitted
                || Some(p.owner) != r.network_identity
                || p.secondary != [u16::MAX, 0]
                || p.identity[0] != passive_network(seat)
                || p.identity[1] == u16::MAX
                || p.index != index
                || p.parameter != damage
                || p.data != data
                || p.motion != motion
                || world
                    .instances
                    .iter()
                    .any(|o| o.local_identity() == p.identity)
            {
                return Ok(false);
            }
            Some(p.identity)
        } else {
            None
        };
        let obj =
            world.skill_particle(defs[&index].clone(), &doc, &motion, damage, now, identity)?;
        obj.grand_wave(size, interval, now)?;
        if identity.is_none()
            && let Some(owner) = r.network_identity
        {
            obj.register_creation(owner, [u16::MAX, 0], motion, damage, data)?;
        }
        self.emitted = true;
        Ok(true)
    }
}
