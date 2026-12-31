//! 5EEF60 安装 CNIceMissile。命中和移动由原投射物持有，两个发射器只创建图形。
use super::*;
use crate::particle_scene::{GraphicSource, MotionEmitter};

pub(super) struct Resources {
    streams: [Arc<GraphicSource>; 2],
}

impl Resources {
    /// 6BAD8F、6BADC7 依次以 DCA9E0、DCA968 建立带直接创建者的 CNRDParticle。
    pub(super) fn load(pvf: &Archive) -> Result<Box<Self>> {
        Ok(Box::new(Self {
            streams: [
                crate::global::particle::CreateParticleCreater(
                    pvf,
                    "passiveobject/common/particle/icemissileparticlelight.ptl",
                )?,
                crate::global::particle::CreateParticleCreater(
                    pvf,
                    "passiveobject/common/particle/icemissileparticletail.ptl",
                )?,
            ],
        }))
    }
}

impl PassiveObject {
    /// 6BAC69 在每轮 +5C 前按本帧朝向将原点移到弹体后方，已经脱离的粒子不跟随。
    fn ice_missile_origin(&self) -> [i32; 3] {
        let [x, y, z] = self.position();
        [x + if self.motion.right { -15 } else { 15 }, y, z]
    }

    /// 6BADDB…6BAF4C 取首项减一为插值分母。只改固定攻击力、首异常概率和等级。
    pub(super) fn start_ice_missile(&mut self) -> Result<()> {
        let factory::Class::CNIceMissile(resources) = &self.definition.class else {
            return Ok(());
        };
        let attack = self.attack.as_mut().context("missing CNIceMissile ATK")?;
        factory::interpolate_attack(attack, self.level, &self.definition.document.int_data);
        let point = self.ice_missile_origin();
        for source in &resources.streams {
            crate::global::particle::AddParticleObject(MotionEmitter::new(source, point, 1., self.motion.spawn.at), &mut self.motion_emitters);
        }
        Ok(())
    }

    /// 6BAF76 写 +7C8，4AAE9F 在首次更新播放。6BAC30 用两个独立时钟持续送入 520160。
    pub(super) fn advance_ice_missile(&mut self) {
        if !self.class_emitted {
            self.class_sound("ICICLE_CREATE");
            self.class_emitted = true;
        }
        let point = self.ice_missile_origin();
        for stream in &mut self.motion_emitters {
            crate::global::particle::SetCNRDObjectParticlePos(stream, point);
        }
    }
}

#[cfg(test)]
#[path = "ice_missile_test.rs"]
mod tests;
