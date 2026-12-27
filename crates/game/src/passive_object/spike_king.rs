//! 6CFE70 的单个攻击物件和四个独立的 CNSpikeKingLaser，粒子与 ANI 分别计时。
use super::*;

pub(super) struct Clips {
    particle: ParticleDocument,
    beams: Vec<(EffectClip, AttachedClip)>,
}

/// 6D00A5 记录的是图形引用，图形消失时停止参与管理器更新，不派发四个命中。
pub(super) struct Beam {
    registration: u64,
    motion: ParticleMotion,
}

impl Clips {
    /// 6CFA24、6CFA8A 的两组路径与 OBJ 的前八个 ETC 一致，最后一组取暗属性 normal。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let particle = ParticleDocument::parse_for_playback(
            &pvf.read("passiveobject/monster/spikeking/particle/laser.ptl")?,
        )?;
        let mut beams = Vec::new();
        for (i, path) in [
            "passiveobject/monster/spikeking/animation/fire.ani",
            "passiveobject/monster/spikeking/animation/water.ani",
            "passiveobject/monster/spikeking/animation/light.ani",
            "passiveobject/monster/spikeking/animation/dark_normal.ani",
        ]
        .into_iter()
        .enumerate()
        {
            let tile = doc
                .motions
                .get(i * 2 + 1)
                .context("missing SpikeKing beam tile")?;
            beams.push((
                EffectClip::load(pvf, path)?,
                AttachedClip::load(pvf, owner, tile, 0, 1)?,
            ));
        }
        Ok(Box::new(Self { particle, beams }))
    }
}

impl PassiveObject {
    /// 6CFF54 的 AD7B20 只给主动画写图像比例，保留原 10000 长度的攻击框。
    /// 6D005B 逆向偏移五十五，6D00F0 将 z 轴周期的四分之一用作相位差。
    pub(super) fn advance_king_laser(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
        map: Option<&crate::world::CNRDMap>,
    ) -> Result<()> {
        let def = self.definition.clone();
        let factory::Class::CNSpikeKingLaserManager(clips) = &def.class else {
            return Ok(());
        };
        if self.king_beams.is_none() {
            let Some(map) = map else { return Ok(()) };
            let right = self.motion.right;
            let distance = |x| {
                if right {
                    map.columns() as i32 * 16 - x
                } else {
                    x
                }
            };
            let [x, y, z] = self.position();
            if let Some(clock) = &mut self.animation {
                for f in &mut Arc::make_mut(&mut clock.clip).frames {
                    f.image_rate_x = Some((distance(x) / 120) as f32);
                }
            }
            let start = [x + if right { -55 } else { 55 }, y, z + 25];
            let mut beams = Vec::with_capacity(clips.beams.len());
            for (i, (body, tile)) in clips.beams.iter().enumerate() {
                let mut graphic = body.independent(now, start, right)?;
                let phase = clips.particle.axes[2].second[0] * i as i32 / 4;
                let mut motion = ParticleMotion::new(
                    crate::particle::Spawn {
                        at: now.wrapping_sub(phase),
                        object: i,
                        position: start.map(|v| v as f32),
                        rotation: [0.; 3],
                        variation: Default::default(),
                    },
                    right,
                );
                motion.advance(&clips.particle, now)?;
                // 6CFB85 由实际图形的 x 算段数，并包含偏移零的一段。
                for n in 0..=distance(round_coordinate(motion.position[0])) / 120 {
                    let mut a = tile.start(now, 0.)?;
                    a.offset = [120 * n, 0];
                    graphic.attached.push(a);
                }
                beams.push(Beam {
                    registration: graphic.registration,
                    motion,
                });
                effects.push(graphic);
            }
            self.king_beams = Some(beams.into_boxed_slice());
        }
        let mut alive = false;
        for beam in self.king_beams.as_mut().unwrap().iter_mut() {
            if let Some(graphic) = effects
                .iter_mut()
                .find(|e| e.registration == beam.registration)
            {
                beam.motion.advance(&clips.particle, now)?;
                graphic.position = beam.motion.position.map(round_coordinate);
                alive = true;
            }
        }
        if !alive && self.native_controls() {
            self.destroy()?;
        }
        Ok(())
    }
}
