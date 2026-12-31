//! 70E2D0 的方向三弹壳和烟尘。与子弹分开计时，控制端和回放端都创建显示实例。
use crate::global::object::GetDirection;
use super::*;
use crate::particle_scene::GraphicSource;

pub(super) struct Discharge {
    shell: Arc<GraphicSource>,
    small: EffectClip,
    large: EffectClip,
}

impl Discharge {
    /// 44F290 预载自动手枪弹壳，709FC0 从同一目录取步枪烟尘。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        Ok(Self {
            shell: crate::global::particle::CreateParticleCreater(a, "character/gunner/effect/particle/automaticshell.ptl")?,
            small: EffectClip::load(
                a,
                "character/gunner/effect/animation/musketdust/musketdustsmall4.ani",
            )?,
            large: EffectClip::load(
                a,
                "character/gunner/effect/animation/musketdust/musketdustlarge.ani",
            )?,
        })
    }

    /// 6FE330 依朝向展开相对坐标，704D90 和 709FC0 保留发射时的世界位置与方向。
    pub(super) fn emit(
        &self,
        r: &mut CharacterRuntime,
        kind: GunnerWeapon,
        female: bool,
        particles: &mut ParticleScene,
    ) -> Result<()> {
        let [x, y, z] = r.position();
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let now = r.resources.now_ms;
        let position = |dx: i32, dz: i32| [x + if right { dx } else { -dx }, y, z + dz];
        match kind {
            GunnerWeapon::AutomaticPistol => {
                let (dx, dz) = if female { (47, 61) } else { (74, 57) };
                particles.emit_at(&self.shell, position(dx, dz), right, now)?;
            }
            GunnerWeapon::Rifle => {
                let (dx, dz) = if female { (36, 70) } else { (63, 85) };
                self.small
                    .emit(particles, position(dx, dz), right, None, now)?;
                let dz = (r.damage.random_value() % 40) as i32 + if female { 70 } else { 110 };
                let dx = (r.damage.random_value() % 40) as i32 + if female { -12 } else { 13 };
                self.large
                    .emit(particles, position(dx, dz), right, None, now)?;
            }
            _ => {}
        }
        Ok(())
    }
}
