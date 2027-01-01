//! 608FA0 → 6D55A0、6D5870。CNMantis 的双侧起点、三层动画和突进都属于同一个判交对象。
use super::*;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd, ProcAnimation, Rewind};

pub(super) struct Mantis {
    layers: [AttachedClip; 2],
    dust: EffectClip,
    frame: usize,
    offset: [i32; 2],
    speed: i32,
    spread: Option<i32>,
}

impl Mantis {
    /// 6D55CA…6D56D2 从物件表取四个整数和三个附加槽，槽 2 仅供单独登记的扬尘。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let [frame, x, y, speed, ..] = doc.int_data[..] else {
            anyhow::bail!("incomplete CNMantis parameters")
        };
        let [under, over, dust, ..] = doc.motions.as_slice() else {
            anyhow::bail!("incomplete CNMantis motions")
        };
        // 独立图形由 EffectClip 持有静态归档路径。原槽不一致时不借用同名文件。
        let path = match relative(owner, dust)?.as_str() {
            "passiveobject/creature/charp/animation/dust.ani" => {
                "passiveobject/creature/charp/animation/dust.ani"
            }
            "passiveobject/creature/zagan/animation/dust.ani" => {
                "passiveobject/creature/zagan/animation/dust.ani"
            }
            _ => anyhow::bail!("unexpected blade dust motion"),
        };
        Ok(Box::new(Self {
            layers: [
                AttachedClip::load(pvf, owner, under, 0, -1)?,
                AttachedClip::load(pvf, owner, over, 0, 1)?,
            ],
            dust: EffectClip::load(pvf, path)?,
            spread: doc.int_data.get(4).copied(),
            frame: frame.try_into()?,
            offset: [x, y],
            speed,
        }))
    }
}

impl PassiveObject {
    /// 520B50 的平移先修改物理原点，523217 再相对这个原点采样 PTL，保留小数供下一帧积分。
    pub(super) fn step_mantis(
        &mut self,
        now: i32,
        delta: i32,
    ) -> Result<crate::particle::ParticleStep> {
        let factory::Class::CNMantis(m) = &self.definition.class else {
            anyhow::bail!("expected CNMantis")
        };
        // 6D627D 从起动帧起按第五个整数向两侧展开，中心轨迹的纵深速度为零。
        let dy = if !self.class_emitted {
            0.
        } else if m.spread.is_some() {
            self.motion.position[1] - self.motion.spawn.position[1]
                + self.motion.velocity[1] * (delta as f32 * 0.001)
        } else if self.level & 1 != 0 {
            m.offset[1] as f32
        } else {
            -(m.offset[1] as f32)
        };
        self.step_particle_axis(now, delta, 0, dy)
    }

    /// 6D5874 先走 4AAE90。首次更新重启主动画与前后层，达到原帧后才写下一轮物理速度。
    pub(super) fn advance_mantis(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
        map: Option<&crate::world::CNRDMap>,
        bodies: &[MovementBody],
    ) -> Result<()> {
        let def = &self.definition;
        let factory::Class::CNMantis(m) = &def.class else {
            return Ok(());
        };
        let right = self.motion.right;
        let sign = if right { 1 } else { -1 };
        let positive = self.level & 1 != 0;
        let side = if m.spread.is_some() {
            1 - self.level
        } else if positive {
            1
        } else {
            -1
        };
        if !self.class_emitted {
            for (i, shift) in [m.offset[0] * sign, m.offset[1]].into_iter().enumerate() {
                let offset = (side * shift) as f32;
                self.motion.position[i] += offset;
                if i == 0
                    && let Some(axis) = &mut self.particle_axis
                {
                    axis.position += offset;
                }
            }
            let body = self.animation.as_mut().context("missing CNMantis motion")?;
            Rewind(body, now)?;
            ProcAnimation(body, now)?;
            for layer in &m.layers {
                self.attached.push(layer.start(now, 0.)?);
            }
            self.class_emitted = true;
        }
        let body = self.animation.as_ref().context("missing CNMantis motion")?;
        if GetAnimationFrameIndex(body).is_some_and(|f| f >= m.frame) {
            // 6D5710 只有低位为 1 的一侧登记一次扬尘，扬尘朝向与主体相反。
            if positive && !self.field_fired {
                let [x, y, z] = self.position();
                effects.push(m.dust.CreateDrawOnlyObject(
                    now,
                    [x, y - side * m.offset[1], z],
                    !right,
                )?);
                self.field_fired = true;
            }
            self.motion.velocity = [
                (sign * m.speed) as f32,
                (side * m.spread.unwrap_or_default()) as f32,
                0.,
            ];
            if let Some(axis) = &mut self.particle_axis {
                axis.velocity = self.motion.velocity[0];
            }
        }
        let [x, y, _] = self.position();
        if self.native_controls()
            && (!self.can_move_to([x, y, 0], map, bodies, &mut None) || IsEnd(body))
        {
            self.destroy()?;
        }
        Ok(())
    }
}
