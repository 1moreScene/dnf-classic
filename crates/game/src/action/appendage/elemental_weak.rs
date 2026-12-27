//! 578F40 的 39h 类别在目标上统一限层，CNElementalWeakTarget 持有自己的时钟和 PTL。
use crate::{
    character::attributes::AttributeValue,
    particle::Emitter,
    particle_scene::{GraphicSource, ParticleScene},
};
use anyhow::Result;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Reduction {
    pub group: usize,
    pub points: i32,
    pub floor: i32,
}

impl Reduction {
    /// 5D6730 用带倍率的整数抗性作门槛，用 449F70 把下限还原为基值；原基值低于下限则保持。
    pub(crate) fn apply(&self, group: usize, value: &mut AttributeValue) {
        if self.group != group || value.integer() <= self.floor || value.multiplier == 0. {
            return;
        }
        let floor = crate::physics::round_coordinate(self.floor as f32 / value.multiplier);
        value.base = value.base.wrapping_sub(self.points).max(floor);
    }
}

pub(crate) struct Target {
    pub limit: i32,
    pub start: i32,
    pub duration: i32,
    pub change: Reduction,
    pub source: Arc<GraphicSource>,
    pub emitter: Option<Emitter>,
}

#[derive(Default)]
pub(crate) struct Targets(Vec<Target>);

impl Targets {
    /// 类别 39h 不区分来源或元素；达到上限时逐次替换最早的有效项。
    pub(crate) fn attach(&mut self, target: Target) {
        self.expire(target.start);
        if target.limit > 0 && self.0.len() >= target.limit as usize {
            self.0.remove(0);
        }
        self.0.push(target);
    }

    /// 578EA0 先使到期附加对象失效，已发射的粒子仍由场景推进。
    pub(crate) fn expire(&mut self, now: i32) -> bool {
        let before = self.0.len();
        self.0
            .retain(|v| v.duration == 0 || now.wrapping_sub(v.start) < v.duration);
        self.0.len() != before
    }

    /// 怪物在其他属性、牵引结束时仅释放空容器。
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 角色属性在换装与状态重算时只需轻量变化资料，不克隆时钟和粒子。
    pub(crate) fn project(&self, out: &mut Vec<Reduction>) {
        out.clear();
        out.extend(self.0.iter().map(|target| target.change));
    }

    /// 怪物直接在现有属性计算入口逐项应用，避免每次受击创建新表。
    pub(crate) fn apply(&self, group: usize, value: &mut AttributeValue) {
        for target in &self.0 {
            target.change.apply(group, value);
        }
    }

    /// 5D6810 以受体位置和 max(80,身高/2) 为创建原点，保持每层原始 PTL 发射频率。
    pub(crate) fn emit(
        &mut self,
        scene: &mut ParticleScene,
        [x, y, z]: [i32; 3],
        height: i32,
        now: i32,
    ) -> Result<()> {
        for target in &mut self.0 {
            if target.duration > 0 && now.wrapping_sub(target.start) >= target.duration {
                continue;
            }
            let emitter = target.emitter.get_or_insert_with(|| scene.emitter(now));
            scene.emit_following(
                &target.source,
                emitter,
                [x, y, z + (height / 2).max(80)],
                now,
                None,
            )?;
        }
        Ok(())
    }
}
