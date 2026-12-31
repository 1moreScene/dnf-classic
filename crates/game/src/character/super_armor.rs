//! CNSuperArmor 的独立期限、原类别替换和 579E40 两遍更新，技能及装备共用消费者。
use crate::{
    jobs::player::PlayerCharacter,
    particle_scene::{GraphicSource, ParticleParent, ParticleScene},
    random::interpolate_range,
};
use anyhow::{Context, Result};
use dnf_pvf::{Archive, equipment::ChangeStatus};
use std::sync::Arc;

pub(crate) const BREAK_PARTICLE: &str = "common/commoneffect/particle/superarmor_damage_break.ptl";

/// 5BBAF4…5BBB73 在受体半身高发射一次。角色和怪物各自维护跟随点，已发出的粒子保持独立寿命。
pub(crate) fn emit_break(
    scene: &mut ParticleScene,
    source: &Arc<GraphicSource>,
    parent: &ParticleParent,
    height: i32,
    now: i32,
) -> Result<()> {
    let mut anchor = parent.get();
    anchor[2] = anchor[2].wrapping_add(height / 2);
    let mut clock = scene.emitter(now);
    scene.emit_attached(source, &mut clock, anchor, now, parent)?;
    Ok(())
}

/// 4729C0/6FA8D0 的实例状态；来源标识只用于缓存重用，不伪装成一个装备截止时间。
struct CNSuperArmor {
    order: u64,
    cached: Option<i32>,
    category: i32,
    dispellable: bool,
    started: i32,
    duration: i32,
    pulse: i32,
    changes: Vec<ChangeStatus>,
}

/// 同一角色的附加列表。资源声明共享，每次附加仍有独立时钟与解除回调。
#[derive(Default)]
pub(crate) struct SuperArmorAppendages {
    active: Vec<Box<CNSuperArmor>>,
    cached: Vec<Box<CNSuperArmor>>,
    attached: usize,
    removed: usize,
    enabled: bool,
    scale: f32,
    last_update: Option<i32>,
    particle: Option<Arc<GraphicSource>>,
}

impl SuperArmorAppendages {
    /// 由调用端给出当前帧时钟，统一交付原附加与解除事件，不推进效果期限。
    pub(crate) fn flush(
        r: &mut crate::character::runtime::CharacterRuntime,
        effects: &mut crate::jobs::player::PlayerEffects,
        particles: &mut ParticleScene,
        now: i32,
    ) -> Result<()> {
        let armor = &mut r.common_skills.super_armor;
        let attached = std::mem::take(&mut armor.attached);
        let removed = std::mem::take(&mut armor.removed);
        if removed != 0 {
            armor.enabled = false;
            r.resources.motions.set_equipment_super_armor(false, now)?;
            effects.body.clear_armor_hit();
            if particles.quality != 2 && !r.hp.dead && !r.native_2c7e {
                let source = armor
                    .particle
                    .as_ref()
                    .context("CNSuperArmor particle not loaded")?
                    .clone();
                let position = r.position();
                let parent = r.resources.statuses.particle_parent(position);
                for _ in 0..removed {
                    emit_break(particles, &source, parent, r.height, now)?;
                }
            }
        }
        for _ in 0..attached {
            r.resources.play("SUPERARMOR");
        }
        Ok(())
    }
    /// 5BBBA0 固定读取的 GraphicSource 只解析一次，各解除发射器分别持有运行状态。
    pub(crate) fn load(&mut self, archive: &Archive) -> Result<()> {
        self.particle = Some(crate::global::particle::CreateParticleCreater(archive, BREAK_PARTICLE)?);
        Ok(())
    }

    /// 578F40 先移除同一缓存，再应用原类别上限；零上限表示不限独立实例数。
    pub(crate) fn attach(
        &mut self,
        cached: Option<i32>,
        category: i32,
        limit: usize,
        dispellable: bool,
        now: i32,
        duration: i32,
        changes: Vec<ChangeStatus>,
    ) {
        if let Some(key) = cached {
            self.remove_cached(key);
        }
        if limit != 0
            && self
                .active
                .iter()
                .filter(|a| a.category == category)
                .count()
                >= limit
            && let Some(i) = self.active.iter().position(|a| a.category == category)
        {
            self.retire(i);
        }
        let order = crate::character::appendage_order();
        let mut instance = if let Some(i) =
            cached.and_then(|key| self.cached.iter().position(|a| a.cached == Some(key)))
        {
            self.cached.remove(i)
        } else {
            Box::new(CNSuperArmor {
                order,
                cached,
                category,
                dispellable,
                started: now,
                duration,
                pulse: 0,
                changes: Vec::new(),
            })
        };
        instance.order = order;
        instance.category = category;
        instance.dispellable = dispellable;
        instance.started = now;
        instance.duration = duration;
        instance.pulse = 0;
        instance.changes = changes;
        self.active.push(instance);
        self.attached += 1;
    }

    /// config+38 为零的缓存实例只移出列表，保留同一分配；独立装备对象按原析构策略回收。
    fn retire(&mut self, index: usize) {
        let instance = self.active.remove(index);
        if instance.cached.is_some() {
            self.cached.push(instance);
        }
        self.removed += 1;
    }

    /// 46D26F 的装备来源使用类别零、无数量上限且不接受驱散。
    pub(crate) fn equipment(&mut self, now: i32, duration: i32) {
        self.attach(None, 0, 0, false, now, duration, Vec::new());
    }

    /// 579780 的来源注销不改变有效位与初始时钟；本地标识不持有旧房间对象引用。
    pub(crate) fn active(&self, cached: i32) -> bool {
        self.active.iter().any(|a| a.cached == Some(cached))
    }

    /// 75BE6A 检查容器内有效的霸体实例，包含没有技能缓存或能力行的装备来源。
    pub(crate) fn has_live_appendage(&self) -> bool {
        !self.active.is_empty()
    }

    /// 5BBA10 的属性仍进入已有 StatusProjection，与装备和其它附加状态共同恢复基线。
    pub(crate) fn changes(&self) -> impl Iterator<Item = &ChangeStatus> {
        self.active.iter().flat_map(|a| &a.changes)
    }

    /// 579D00 只移除指定缓存；独立装备来源保持各自期限。
    pub(crate) fn remove_cached(&mut self, cached: i32) {
        while let Some(i) = self.active.iter().position(|a| a.cached == Some(cached)) {
            self.retire(i);
        }
    }

    /// 8388E9 按实例计数，同一角色可以同时持有多份可解除霸体。
    pub(crate) fn dispellable_count(&self) -> usize {
        self.active.iter().filter(|a| a.dispellable).count()
    }

    /// 827DB0 选招查询与驱散共用实例的可解除位。
    pub(crate) fn first_dispellable(&self) -> Option<u64> {
        self.active.iter().find(|a| a.dispellable).map(|a| a.order)
    }

    /// 7FD610 只解除首个可驱散实例，沿用原来的破碎和结束计数。
    pub(crate) fn remove_one_dispellable(&mut self) -> bool {
        let Some(i) = self.active.iter().position(|a| a.dispellable) else {return false};
        self.retire(i);
        true
    }

    /// 827FD1 的驱散只移除原 +52 允许的实例，不影响非驱散装备来源。
    pub(crate) fn disenchant(&mut self) {
        let mut i = 0;
        while i < self.active.len() {
            if self.active[i].dispellable {
                self.retire(i);
            } else {
                i += 1;
            }
        }
    }

    /// 新副本在世界注销后移除全部挂接，+60 空世界不产生破碎粒子；换房不调用此方法。
    pub(crate) fn clear(&mut self) {
        while !self.active.is_empty() {
            self.retire(0);
        }
        self.removed = 0;
        self.attached = 0;
        self.enabled = false;
        self.scale = 0.;
        self.last_update = None;
    }

    /// 4D3CE0 → 4BDB60 → 4FC320 清对象覆盖，附加列表和它们的原时钟保留到下次更新。
    pub(crate) fn leave_room(&mut self) {
        self.enabled = false;
    }

    /// 怪物沿用同一附加列表和 +21D4 脉冲，音效及跟随粒子交给本房场景消费。
    pub(crate) fn advance_monster(&mut self, now: i32) -> (usize, usize, f32) {
        self.advance(now);
        let attached = std::mem::take(&mut self.attached);
        let removed = std::mem::take(&mut self.removed);
        let scale = if self.active.is_empty() { 0. } else { (self.scale - 1.).max(0.) };
        (attached, removed, scale)
    }

    /// 578EA0 的零期限永不失效；5BB7B0 在失效帧仍先写覆盖，再由第二遍解除清掉。
    fn advance(&mut self, now: i32) {
        if self.last_update == Some(now) {
            return;
        }
        self.last_update = Some(now);
        for a in &mut self.active {
            let age = now.wrapping_sub(a.started);
            self.enabled = true;
            if a.pulse == 0 {
                a.pulse = age;
            }
            if a.pulse != 0 {
                self.scale = interpolate_range(1.5, 1., age.wrapping_sub(a.pulse), 150) as f32;
                if (age.wrapping_sub(a.pulse) as u32) > 150 {
                    a.pulse = -1;
                }
            }
        }
        let mut i = 0;
        while i < self.active.len() {
            let a = &self.active[i];
            if a.duration != 0 && now.wrapping_sub(a.started) >= a.duration {
                self.retire(i);
            } else {
                i += 1;
            }
        }
    }
}

impl PlayerCharacter {
    /// 827FD1/6C6CBC 的公共驱散在同一调用中执行附加解除，后续同帧命中立即看见已清的覆盖。
    pub fn disenchant(&mut self) -> Result<()> {
        self.runtime.common_skills.disenchant();
        self.flush_dispel()
    }

    /// 原附加回调立即播放每个实例的 SUPERARMOR；解除仍按实例执行描边及破碎粒子。
    pub(crate) fn flush_super_armor(&mut self) -> Result<()> {
        self.flush_super_armor_at(self.runtime.resources.now_ms)
    }

    /// 场景的装备投影可早于角色更新时间，发射与动画回拨统一使用调用者的同一帧时钟。
    fn flush_super_armor_at(&mut self, now: i32) -> Result<()> {
        SuperArmorAppendages::flush(&mut self.runtime, &mut self.effects, &mut self.particles, now)
    }

    /// 4CBD70 驱动完整附加列表，HP 死亡不会代替原 +40 空回调删除 CNSuperArmor。
    pub(crate) fn advance_super_armor(&mut self) -> Result<()> {
        self.advance_super_armor_at(self.runtime.resources.now_ms)
    }

    /// 同一公共消费者接受装备同步时钟，避免将其截止时间错误延后一帧。
    pub(crate) fn advance_super_armor_at(&mut self, now: i32) -> Result<()> {
        self.runtime.common_skills.super_armor.advance(now);
        self.flush_super_armor_at(now)?;
        let armor = &self.runtime.common_skills.super_armor;
        self.runtime
            .resources
            .motions
            .set_equipment_super_armor(armor.enabled, now)?;
        self.runtime
            .resources
            .motions
            .set_appendage_armor_scale(armor.scale);
        Ok(())
    }
}

#[cfg(test)]
#[path = "super_armor/super_armor_test.rs"]
mod tests;
