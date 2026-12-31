//! CNDrakeBreath、CNDrakeChain 由创建者控制起喷和回收。运动和落地创建交给共用 OBJ/PTL。
use crate::global::animation::{IsEnd, SetAnimationCurrentTimeByFrame};
use super::*;
use dnf_pvf::particle::ParticleDocument;

pub(super) struct Objects {
    pub(super) pull: EffectClip,
    base: EffectClip,
    ground: EffectClip,
    back: Arc<ParticleDocument>,
    debris: [Arc<GraphicSource>; 2],
    pub(super) impact: Arc<ObjectDefinition>,
}
impl Objects {
    /// 6C80A0、6C7E50 构造和换运动，落地物件编号取自 OBJ 销毁表。
    pub(super) fn load(pvf: &Archive) -> Result<Self> {
        let obj = ObjectDefinition::load(pvf, 30511)?;
        Ok(Self {
            pull: EffectClip::load(pvf, "passiveobject/monster/drake/animation/chainpull.ani")?,
            base: EffectClip::load(pvf, "passiveobject/monster/drake/animation/chain.ani")?,
            ground: EffectClip::load(pvf, "passiveobject/monster/drake/animation/ground.ani")?,
            back: Arc::new(crate::global::particle::GetParticleInfo(pvf, "passiveobject/monster/drake/particle/returnoriginpos.ptl")?),
            debris: [
                crate::global::particle::CreateParticleCreater(pvf, "passiveobject/monster/drake/particle/rocks.ptl")?,
                crate::global::particle::CreateParticleCreater(pvf, "passiveobject/monster/drake/particle/dust.ptl")?,
            ],
            impact: Arc::new(ObjectDefinition::load(
                pvf,
                (*obj
                    .document
                    .destroy
                    .indexes
                    .first()
                    .context("missing chain impact")?)
                .try_into()?,
            )?),
        })
    }
}
impl Monster {
    /// 6C7E50 从物件实际位置重新起算回程，落地子物件的创建标志不重置。
    pub(super) fn pull_chains(world: &mut ObjectWorld, h: &Head, now: i32) -> Result<()> {
        for o in &mut world.instances {
            if o.dead
                || o.definition.index != 30511
                || o.particle
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &h.objects.back))
            {
                continue;
            }
            let mut spawn = o.motion.spawn;
            spawn.at = now;
            spawn.position = o.motion.position;
            o.motion = crate::particle::ParticleMotion::new(spawn, o.motion.right);
            o.particle = Some(h.objects.back.clone());
            o.play_effect_motion(&h.objects.base, now)?;
            if let Some(a) = &mut o.animation {
                SetAnimationCurrentTimeByFrame(a, 4, now)?;
            }
        }
        for layer in &mut world.effects {
            if layer.path == h.objects.ground.path {
                SetAnimationCurrentTimeByFrame(&mut layer.animation, 1, now)?;
            }
        }
        Ok(())
    }
    /// 6C79C0 每次计时到期重开命中表。6C8150 在落地后启用尘土、碎石和地面层。
    pub(in crate::dungeon::battle) fn advance_drake_objects(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let y = self.position()[1];
        let mut predicted = None;
        let d = self.drake.as_mut().unwrap();
        let Some(Parameters::Head(h)) = self.data.native.as_ref().and_then(|n| n.drake.as_deref())
        else {
            return Ok(());
        };
        d.landed.retain(|id| {
            self.objects
                .instances
                .iter()
                .any(|o| o.id == *id && !o.dead)
        });
        for o in &mut self.objects.instances {
            if o.dead {
                continue;
            }
            let [x, oy, z] = o.position();
            match o.definition.index {
                30395 => {
                    if d.end.is_some_and(|t| now.wrapping_sub(t) >= 0) {
                        o.destroy()?;
                        continue;
                    }
                    if !d.landing.is_some_and(|t| now.wrapping_sub(t) >= 0) {
                        o.attack_enabled = false;
                        continue;
                    }
                    let &[gap, count, vx, vy, width, ..] =
                        o.definition.document.int_data.as_slice()
                    else {
                        anyhow::bail!("missing CNDrakeBreath data")
                    };
                    if d.repeat
                        .get_or_insert_with(|| IntervalTimer::new(gap, count - 1, true, false))
                        .isOnEvent(now)
                    {
                        o.history.reset_for_attack();
                    }
                    o.attack_enabled = true;
                    // 522130 只写速度。坐标已经由通用运动轴推进，本帧不能重复位移。
                    if o.level == 0 {
                        o.motion.velocity[0] = if d.end.is_some() { 0. } else { -(vx as f32) };
                    } else {
                        let sign = if oy >= y + width / 2 {
                            -1
                        } else if oy <= y - width / 2 {
                            1
                        } else if o.motion.velocity[1] < 0.
                            || (o.motion.velocity[1] == 0. && oy >= y)
                        {
                            -1
                        } else {
                            1
                        };
                        o.motion.velocity[1] = (sign * vy) as f32;
                    }
                    if d.end.is_none()
                        && d.aim
                            .get_or_insert_with(|| IntervalTimer::new(50, -1, true, true))
                            .isOnEvent(now)
                    {
                        predicted = Some(std::array::from_fn(|i| {
                            (o.motion.position[i] + o.motion.velocity[i] * d.flight as f32 * 0.001)
                                as i32
                        }));
                    }
                }
                30511
                    if z <= 0
                        && !o
                            .particle
                            .as_ref()
                            .is_some_and(|p| Arc::ptr_eq(p, &h.objects.back)) =>
                {
                    if d.landed.insert(o.id) {
                        self.objects.outputs.push((
                            o.id,
                            o.position(),
                            o.motion.right,
                            crate::action::Command::Shake([5, 100]),
                        ));
                        self.objects.effects.push(h.objects.ground.CreateDrawOnlyObject(
                            now,
                            [x + if o.motion.right { -30 } else { 30 }, oy, 0],
                            o.motion.right,
                        )?);
                        for p in &h.objects.debris {
                            player
                                .particles
                                .emit_at_position(p, o.position(), o.motion.right, now);
                        }
                    } else if o.animation.as_ref().is_some_and(|a| IsEnd(a))
                        && o.animation_path() == h.objects.pull.path
                    {
                        o.play_effect_motion(&h.objects.base, now)?;
                        if let Some(a) = &mut o.animation {
                            SetAnimationCurrentTimeByFrame(a, 4, now)?;
                        }
                    }
                }

                _ => {}
            }
        }
        // 4AAC3E 已按 +59C 生成唯一请求。沿实际来源发 15h，接收席只等待创建包。
        let impact = h.objects.impact.clone();
        if let Some(pos) = predicted
            && self.attack_motion.extra == Some(0)
        {
            let params = self.data.native.as_ref().unwrap().drake.clone().unwrap();
            if let Parameters::Head(head) = params.as_ref() {
                self.aim_drake_breath(head, pos, now)?;
            }
        }
        let jobs:Vec<_>=self.objects.outputs.extract_if(..,|(_,_,_,cmd)|matches!(cmd,crate::action::Command::Create(c) if c.index==impact.index)).collect();
        if party.controller {
            for (_, _, _, cmd) in jobs {
                let crate::action::Command::Create(c) = cmd else {
                    continue;
                };
                self.native_stationary(
                    player,
                    party,
                    now,
                    self.identity(),
                    impact.clone(),
                    c.position,
                    c.direction.context("chain direction")?,
                    c.level,
                    false,
                )?;
            }
        }
        Ok(())
    }
}
