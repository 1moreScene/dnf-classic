//! D69094 的 CNNenFlowerBlast。主动画独占命中记录，纵向平铺和电弧只登记绘制层。
use crate::global::animation::ProcAnimation;
use super::*;
use crate::{
    particle_scene::{GraphicSource, ParticleScene},
    physics::round_coordinate,
    random::{interpolate_curve, interpolate_range},
};
use factory::Class;

pub(super) struct Clips {
    petals: Arc<GraphicSource>,
    layers: Vec<AttachedClip>,
    thunder: EffectClip,
    light: AttachedClip,
}
pub(super) struct Blast {
    emitted: bool,
    initial: f32,
    final_scale: f32,
    last: i32,
}
impl Clips {
    /// 651514…651679 依次取五份 OBJ 附层。651CA8 和 651D30 另建一个带附层的电弧。
    pub(super) fn load(pvf: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        let layers = [1, 2, 3, -1, 4]
            .into_iter()
            .enumerate()
            .map(|(i, layer)| {
                AttachedClip::load(
                    pvf,
                    owner,
                    d.motions.get(i).context("missing NenFlowerBlast layer")?,
                    0,
                    layer,
                )
            })
            .collect::<Result<_>>()?;
        Ok(Box::new(Self {
            petals: crate::global::particle::CreateParticleCreater(
                pvf,
                "passiveobject/character/fighter/particle/nenflower.ptl",
            )?,
            layers,
            thunder: EffectClip::load(
                pvf,
                "passiveobject/character/fighter/animation/nenflower/thunder1.ani",
            )?,
            light: AttachedClip::load(pvf, owner, "Animation/NenFlower/Thunder2.ani", 0, 1)?,
        }))
    }
}
impl Blast {
    /// 651485…6514D3 读取尺寸 WORD 和开花倍率 BYTE，按原浮点常量归一到 408。
    pub(super) fn read(reader: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let width = reader.u16()?;
        let initial = f32::from(reader.u8()?) * 0.01;
        ensure!(initial > 0. && width > 0, "invalid NenFlowerBlast scale");
        Ok(Box::new(Self {
            emitted: false,
            initial,
            final_scale: f32::from(width) * initial * (1. / 408.),
            last: 0,
        }))
    }
}

impl ParticleScene {
    /// 651BB9…651C58 与 7D6CA9…7D6DA2 在 Z 加五十处一次性发射，按粒子逐个写入缩放。
    pub(crate) fn emit_nen_petals(
        &mut self,
        source: &Arc<GraphicSource>,
        [x, y, z]: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<()> {
        let mut emitter = self.emitter(now);
        let start = self.particles.len();
        self.emit_directed(source, &mut emitter, [x, y, z + 50], right, now, None)?;
        for i in start..self.particles.len() {
            let v = (self.random_value() % 100) as i32;
            self.particles[i].scale *= interpolate_range(0.8, 1.1, v, 99) as f32;
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 6519D0、651AC0、651B1B 只改实例朝向。已发射的粒子不随父物件提前消失。
    pub(super) fn start_nen_blast(&mut self, p: &Blast) -> Result<()> {
        let Class::CNNenFlowerBlast(clips) = &self.definition.class else {
            anyhow::bail!("not CNNenFlowerBlast")
        };
        let a = self
            .animation
            .as_mut()
            .context("missing NenFlowerBlast animation")?;
        a.set_flip_type(1);
        a.set_action_size(Some(p.initial * 2.));
        self.attack
            .as_mut()
            .context("missing NenFlowerBlast attack")?
            .damage = self.level as f32;
        for i in [1, 3, 4] {
            let mut layer = clips.layers[i].start(self.last, 0.)?;
            layer.clock.set_flip_type(if i < 3 { 1 } else { 3 });
            layer.scale = p.initial;
            if i == 3 {
                layer.ground = true;
            }
            if i == 4 {
                layer.offset = [0, -108];
            }
            self.attached.push(layer);
        }
        self.class_sound("NEN_FLOWER_EXPLOSION");
        Ok(())
    }

    /// 651B60 在第一次物件更新后发射花瓣并检查当前画质。低画质也置 +880，不能中途补发电弧。
    pub(crate) fn emit_nen_blast(
        &mut self,
        scene: &mut ParticleScene,
        effects: &mut Vec<WorldAnimation>,
        now: i32,
    ) -> Result<()> {
        let Class::CNNenFlowerBlast(clips) = &self.definition.class else {
            return Ok(());
        };
        let position = self.position();
        let Some(p) = &mut self.additional.flower else {
            return Ok(());
        };
        if !self.class_emitted || p.emitted {
            return Ok(());
        }
        p.emitted = true;
        scene.emit_nen_petals(&clips.petals, position, self.motion.right, now)?;
        if scene.quality > 1 {
            let right = crate::random::next_time_random(None, &mut self.random, &mut || now as u32)
                % 2
                != 0;
            let mut effect = clips.thunder.CreateDrawOnlyObject(now, position, right)?;
            effect.scale = p.initial;
            effect.attached.push(clips.light.start(now, 0.)?);
            effects.push(effect);
        }
        Ok(())
    }

    /// 651810 主体随时间减速展开。重复层只补至地图上沿，使用与主体相同的实例倍率与时钟。
    pub(super) fn update_nen_blast(
        &mut self,
        now: i32,
        map: Option<&crate::world::CNRDMap>,
        finished: bool,
    ) -> Result<()> {
        if finished {
            return self.destroy();
        }
        let Class::CNNenFlowerBlast(clips) = &self.definition.class else {
            return Ok(());
        };
        let position = self.position();
        let Some(p) = &mut self.additional.flower else {
            return Ok(());
        };
        let a = self
            .animation
            .as_mut()
            .context("missing NenFlowerBlast animation")?;
        let age = a.frame_start_ms + a.frame_elapsed_ms();
        // 65172A…6517F8 从 200 毫秒起只重写主体、附加动作 0 和 3 的当前 alpha。
        a.alpha_override = (age >= 200)
            .then(|| interpolate_range(255., 50., age - 200, a.clip.duration_ms() - 200) as u8);
        let size =
            interpolate_curve(p.initial, p.final_scale, age, a.clip.duration_ms(), true) as f32;
        if age - p.last >= 50 {
            p.last = age;
            a.set_action_size(Some(size * 2.));
        }
        a.setImageRate([size * 2.; 2]);
        if !self.class_emitted {
            let top = map
                .map_or(position[1], |m| m.rows() as i32 * 12)
                .saturating_add(35);
            for (slot, step) in [(0, 118.), (2, 32.)] {
                let height = round_coordinate(step * p.initial).max(1);
                let mut y = height;
                while y < top {
                    let mut layer = clips.layers[slot].start(self.motion.spawn.at, 0.)?;
                    ProcAnimation(&mut layer.clock, now)?;
                    layer.clock.set_flip_type(1);
                    layer.scale = p.initial;
                    layer.offset = [0, -y];
                    self.attached.push(layer);
                    y += height;
                }
            }
            self.attached.sort_by_key(|a| a.layer);
            self.class_emitted = true;
        }
        let step = round_coordinate(size * 118.);
        let mut y = 0;
        for layer in &mut self.attached {
            if layer.layer == 1 {
                y -= step;
                layer.offset[1] = y;
                layer.scale = 1.;
                layer.clock.alpha_override = a.alpha_override;
                layer.clock.setImageRate([size * 2.; 2]);
            }
            if layer.layer == -1 {
                layer.scale = 1.;
                layer.clock.alpha_override = a.alpha_override;
                layer.clock.setImageRate([size; 2]);
            }
        }
        Ok(())
    }
}

/// 651C5B 在所有特效档只判断一次。先用足够高的发射点检查 PTL 全批，再验证空档切高也不补发。
#[test]
fn fighter_nen_flower_blast_quality() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let definition = Arc::new(ObjectDefinition::load(&a, 21021)?);
    for (quality, count) in [(0, 0), (1, 7), (2, 15)] {
        let mut world = ObjectWorld::default();
        let mut scene = ParticleScene::default();
        scene.quality = quality;
        let pos = [300, 200, 160];
        world.stationary_with_binding(
            ObjectSpawn {
                definition: definition.clone(),
                level: 7203,
                master: None,
            },
            pos,
            true,
            0,
            None,
        )?;
        world.instances[0].apply_creation_data(&[238, 2, 100])?;
        for t in [20, 40, 100, 300, 420, 620, 2000] {
            world.advance(t, pos, true)?;
            scene.advance(&a, &mut world, t)?;
            let arcs = world
                .effects
                .iter()
                .filter(|a| a.path.ends_with("/thunder1.ani"))
                .count();
            assert_eq!(
                arcs,
                usize::from(quality == 2 && t < 580),
                "quality={quality} t={t}"
            );
            if t <= 300 {
                assert_eq!(scene.particles.len(), count, "quality={quality} t={t}");
                assert!(
                    scene
                        .particles
                        .iter()
                        .all(|p| (0.8..=1.1).contains(&p.scale)
                            && (130.0..=290.0).contains(&p.motion.spawn.position[2]))
                );
                scene.quality = 2;
            }
        }
        assert!(world.instances.iter().all(|o| o.dead));
        assert!(world.effects.is_empty() && scene.particles.is_empty());
    }
    Ok(())
}
