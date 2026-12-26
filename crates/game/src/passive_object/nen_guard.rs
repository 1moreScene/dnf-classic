//! 607DC0、6D1BB0、6D1CE0 的 CNVehomosNenGuard。主体、地面和光效各有自己的动画时钟。
use super::*;

pub(super) struct Guard {
    duration: i32,
    hp: i32,
    diameter: i32,
    layers: [AttachedClip; 2],
}

impl Guard {
    /// 6D1BBD、6D1BE8、6D1C5D 顺序读取时长、生命及直径，两份附层使用原槽。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let &[duration, hp, diameter, ..] = doc.int_data.as_slice() else {
            anyhow::bail!("missing CNVehomosNenGuard data")
        };
        let [floor, effect, ..] = doc.motions.as_slice() else {
            anyhow::bail!("missing CNVehomosNenGuard layers")
        };
        Ok(Box::new(Self {
            duration,
            hp,
            diameter,
            layers: [
                AttachedClip::load(pvf, owner, floor, 0, 0)?,
                AttachedClip::load(pvf, owner, effect, 0, 0)?,
            ],
        }))
    }
}

impl PassiveObject {
    /// 6D1BF1、6D1C04 写的是物件本身的最大与当前生命。
    pub(super) fn nen_guard_durability(&self) -> Option<i32> {
        match &self.definition.class {
            factory::Class::CNVehomosNenGuard(g) => Some(g.hp),
            _ => None,
        }
    }

    /// DBCF10 为 1/240 的单精度值。主体受击框和三个绘制层使用同一倍率。
    pub(super) fn start_nen_guard(&mut self) -> Result<()> {
        let factory::Class::CNVehomosNenGuard(g) = &self.definition.class else {
            return Ok(());
        };
        self.hp = Some(g.hp);
        let scale = g.diameter as f32 * (1. / 240.);
        for (i, layer) in g.layers.iter().enumerate() {
            let mut sub = layer.start(self.last, 0.)?;
            sub.scale = scale;
            sub.ground = i == 0;
            self.attached.push(sub);
        }
        self.scale_motion(scale)?;
        self.class_sound("NEN_GUARD");
        Ok(())
    }

    /// 6D18E0 只保护同队活动对象。先按高度排除，再用 408580 对象距离。
    pub(crate) fn nen_guard_area(&self) -> Option<([i32; 3], i32)> {
        let factory::Class::CNVehomosNenGuard(g) = &self.definition.class else {
            return None;
        };
        (!self.dead && self.visual_index < 2).then(|| (self.position(), g.diameter / 2))
    }

    /// 6D1CF0 耐久耗尽切到剩余 400 毫秒。6D1E58 在维持状态循环，退出时解保护并跳转主层和地面。
    pub(super) fn advance_nen_guard(&mut self, now: i32) -> Result<()> {
        let factory::Class::CNVehomosNenGuard(g) = &self.definition.class else {
            return Ok(());
        };
        let mut elapsed = now.wrapping_sub(self.last_class_reset);
        if self.hp.is_some_and(|hp| hp <= 0) && elapsed < g.duration {
            self.last_class_reset = now.wrapping_sub(g.duration);
            elapsed = g.duration;
        }
        let body = self
            .animation
            .as_mut()
            .context("missing CNVehomosNenGuard body")?;
        let frame = body.frame.unwrap_or_default();
        match self.visual_index {
            0 if frame >= 4 => self.visual_index = 1,
            1 if frame >= 9 => {
                body.seek_to_frame(4, now)?;
            }
            1 if elapsed > g.duration => {
                self.visual_index = 2;
                body.seek_to_frame(10, now)?;
                if let Some(floor) = self.attached.iter_mut().find(|a| a.ground) {
                    floor.clock.seek_to_frame(5, now)?;
                }
            }
            _ => {}
        }
        if elapsed >= g.duration.wrapping_add(400) {
            self.destroy()?;
        }
        Ok(())
    }
}
