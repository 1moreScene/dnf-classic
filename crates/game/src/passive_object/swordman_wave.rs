//! 645A40、63FFE0、640200。后继物件仍属于原施法者，接收端只推进已有物件。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use super::*;
use crate::particle_scene::MotionEmitter;

pub(crate) struct OwnedSpawn {
    pub index: u16,
    pub parameter: i32,
    pub position: [i32; 3],
    pub right: bool,
}

pub(super) struct Pillar {
    next: Option<i32>,
    appeared: bool,
    shattered: bool,
}

impl PassiveObject {
    /// 64579A 读取原第零帧延时，6457F5 只写本实例的第一帧，不改共享 ANI。
    pub(crate) fn install_pillar(
        &mut self,
        duration: i32,
        count: i32,
        interval: i32,
    ) -> Result<()> {
        let step = self.level >> 16;
        let clock = self
            .animation
            .as_mut()
            .context("missing ice wave animation")?;
        let frames = &mut Arc::make_mut(&mut clock.clip).frames;
        ensure!(frames.len() >= 2, "invalid ice wave animation");
        frames[1].delay_ms = duration - frames[0].delay_ms;
        self.ice_pillar = Some(Box::new(Pillar {
            next: (step < count - 1).then(|| self.motion.spawn.at.wrapping_add(interval)),
            appeared: false,
            shattered: false,
        }));
        self.scale_motion(1.5 + step as f32 * 0.075)
    }

    /// 645A7F 使用原地通行检查，645BAB 按本枚冰柱的时钟决定是否生成下一枚。
    pub(super) fn advance_swordman_wave(
        &mut self,
        now: i32,
        map: Option<&crate::world::CNRDMap>,
        bodies: &[MovementBody],
        children: &mut Vec<OwnedSpawn>,
    ) -> Result<()> {
        let mut position = self.position();
        let right = self.motion.right;
        let sign = if right { 1 } else { -1 };
        let finished = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        if let factory::Class::IceWave(sources) = &self.definition.class {
            if !self.can_move_to(position, map, bodies, &mut None) {
                return self.destroy();
            }
            let scale = self.body_scale();
            let p = self
                .ice_pillar
                .as_mut()
                .context("missing ice wave parameters")?;
            let step = self.level >> 16;
            let first = !p.appeared;
            if first {
                p.appeared = true;
                crate::global::particle::AddParticleObject(MotionEmitter::new(&sources[0], position, scale, now), &mut self.motion_emitters);
            }
            if !self.remote && p.next.is_some_and(|at| now.wrapping_sub(at) >= 0) {
                p.next = None;
                let [x, y, z] = position;
                let dx = 21 - (step as f32 * -1.2) as i32;
                let dy = if step % 2 == 0 { 8 } else { -8 };
                children.push(OwnedSpawn {
                    index: 20002 + ((step + 1) % 6) as u16,
                    parameter: ((step + 1) << 16) | (self.level & 0xffff),
                    position: [x + sign * dx, y + dy, z],
                    right,
                });
            }
            if !p.shattered
                && self
                    .animation
                    .as_ref()
                    .and_then(|a| GetAnimationFrameIndex(a))
                    .is_some_and(|f| f >= 3)
            {
                p.shattered = true;
                position[2] += 20 - (step as f32 * -1.5) as i32;
                for source in &sources[1..] {
                    crate::global::particle::AddParticleObject(MotionEmitter::new(source, position, scale, now), &mut self.motion_emitters);
                }
            }
            if first && step == 0 {
                self.class_sound("ICEWAVE_CREATE");
            }
        } else if self.definition.index == 20024 {
            // 64004F..6400C4 按火焰自身的朝向和坐标创建爆炸，角色转身不会改变方向。
            if finished && !self.remote {
                position[0] += sign * 360;
                children.push(OwnedSpawn {
                    index: 20025,
                    parameter: self.level,
                    position,
                    right,
                });
            }
        } else {
            // 640219 提前卸下爆炸背层，主体剩余帧和命中历史继续保留。
            self.attached
                .retain(|a| a.layer != -1 || GetAnimationFrameIndex(&a.clock).is_none_or(|f| f < 4));
        }
        if finished {
            self.destroy()?;
        }
        Ok(())
    }
}
