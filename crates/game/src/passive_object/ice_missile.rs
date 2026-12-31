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
mod tests {
    use super::*;
    use crate::particle_scene::{ParticleScene, Visual};

    /// 六条实际工厂路径读取各自的 OBJ 和 ATK，覆盖越界读零、非整数等级插值和超过表上限。
    #[test]
    fn charnak_ice_missile_levels() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )?;
        for (index, level, damage, probability, freeze) in [
            (30057, 0, 0., 0., 0),
            (30058, 1, 0., 1., 1),
            (30058, 21, 0., 21., 10),
            (30058, 50, 0., 40., 20),
            (30262, 50, 0., 50., 20),
            (30265, 50, 0., 50., 20),
            (42001, 50, 261.5, 0., 0),
            (42002, 40, 0., 40., 20),
        ] {
            let mut world = ObjectWorld::default();
            let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
            world.create_at_level(def, [500., 300., 60.], true, 0, level)?;
            let object = &world.instances[0];
            let attack = object.attack.as_ref().unwrap();
            let status = &attack.active_status[0];
            assert_eq!(
                (attack.damage, status.probability, status.level),
                (damage, probability, freeze),
                "{index} {level}"
            );
            if index == 30058 {
                assert_eq!(status.duration, 2000);
            }
            assert_eq!(object.attached.len(), 1);
            assert_eq!(object.attached[0].layer, 1);
            assert!(object.attached[0].path.ends_with("icemissile2.ani"));
            assert!(!object.attack_boxes().is_empty());
        }
        Ok(())
    }

    /// 同一 103 字节 PTL 运动块交给两席，核对首次更新音效、方向、两个光点发射器和主体退场后的自然回收。
    #[test]
    fn charnak_ice_missile_trails() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )?;
        let ptl = load_motion(&pvf, "passiveobject/common/particle/icemissile.ptl")?;
        for (index, right) in [(30057, false), (30058, true)] {
            let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
            let origin = [500, 300, 60];
            let motion = moving::movement(&ptl, origin, right)?;
            for remote in [false, true] {
                let mut world = ObjectWorld::default();
                let mut scene = ParticleScene::default();
                world.remote = remote;
                crate::global::projectile::AddObject(&mut world,
                    ObjectSpawn {
                        definition: def.clone(),
                        level: 40,
                        master: Some(Key::Monster([0x211, 10000])),
                    },
                    Some(ptl.clone()),
                    moving::initial_motion(&motion, 0),
                    false,
                    Some((dnf_protocol::peer::passive_network(0), Some(11))),
                )?;
                let mut tags = [false; 2];
                for now in (0..=500).step_by(10) {
                    world.advance(now, origin, true)?;
                    let o = &mut world.instances[0];
                    let [x, y, z] = o.position();
                    assert_eq!(o.motion_emitters.len(), 2);
                    for stream in &o.motion_emitters {
                        assert_eq!(stream.point, [x + if right { -15 } else { 15 }, y, z]);
                    }
                    scene.advance_motion_emitters(o, now)?;
                    scene.advance_instances(&mut world, now)?;
                    for particle in &scene.particles {
                        if let Visual::Animation(path, _) = &particle.visual {
                            tags[0] |= path.contains("icemissileparticlelight");
                            tags[1] |= path.contains("icemissileparticletail");
                            assert_eq!(particle.motion.right, right);
                        }
                    }
                }
                assert_eq!(tags, [true, true], "{index} {remote}");
                assert_eq!(
                    world
                        .outputs
                        .iter()
                        .filter(
                            |(_, _, _, cmd)| matches!(cmd,Command::Sound(s) if s=="ICICLE_CREATE")
                        )
                        .count(),
                    1
                );
                assert!(!scene.particles.is_empty());
                world.instances[0].deactivate();
                // 光点寿命 700，随机范围 60 对寿命产生 ±30% 的变化。
                scene.advance_instances(&mut world, 500 + 700 * 130 / 100)?;
                assert!(scene.particles.is_empty());
            }
        }
        Ok(())
    }
}
