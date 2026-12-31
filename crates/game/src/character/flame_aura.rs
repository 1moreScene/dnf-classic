//! 5E7270 的 CNFlameDamageFromFlameAura，范围归 578430 的公共光环扫描，子效果保留自己的伤害时钟。
use crate::{
    particle::Emitter,
    particle_scene::{GraphicSource, ParticleScene},
};
use anyhow::{Result, ensure};
use dnf_pvf::Archive;
use std::sync::Arc;

pub struct Definition {
    pub radius: i32,
    pub damage: i32,
    pub interval: i32,
    pub(crate) graphic: Arc<GraphicSource>,
}

pub struct CNFlameDamageFromFlameAura {
    next: i32,
    visual: i32,
    emitter: Emitter,
}

impl Definition {
    /// 此处按半径、攻击力、间隔传参。5E76A0 的后两项顺序相反。D29538 是原附着粒子的完整 PVF 路径。
    pub fn load(pvf: &Archive, radius: i32, damage: i32, interval: i32) -> Result<Arc<Self>> {
        ensure!(
            radius >= 0 && damage >= 0 && interval > 0,
            "invalid flame aura"
        );
        Ok(Arc::new(Self {
            radius,
            damage,
            interval,
            graphic: crate::global::particle::CreateParticleCreater(pvf, "character/fighter/effect/particle/nenmaster.ptl")?,
        }))
    }
}

impl CNFlameDamageFromFlameAura {
    /// 5E72CC 首次伤害等半个间隔，后续由 5E7130 重新安装整个间隔。
    pub fn new(definition: &Definition, scene: &mut ParticleScene, now: i32) -> Self {
        Self {
            next: now.wrapping_add((definition.interval as f64 * 0.5) as i32),
            visual: now.wrapping_add(300),
            emitter: scene.emitter(now),
        }
    }
    /// 已离开范围的子效果由调用者删除，已发出的图形粒子按 PTL 自身寿命消失。
    pub fn advance(
        &mut self,
        definition: &Definition,
        position: [i32; 3],
        scene: &mut ParticleScene,
        now: i32,
    ) -> Result<bool> {
        let fire = now.wrapping_sub(self.next) >= 0;
        if fire {
            self.next = now.wrapping_add(definition.interval);
            self.emitter = scene.emitter(now);
        }
        if now.wrapping_sub(self.visual) >= 0 {
            scene.emit_following(&definition.graphic, &mut self.emitter, position, now, None)?;
            self.visual = now.wrapping_add(250);
        }
        Ok(fire)
    }
}
