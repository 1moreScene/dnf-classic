//! 4AA6D0 → 4F9350 的攻击方部分暂停，由物件自身持有，与发射者和受击者分开。
use crate::global::animation::IsPause;
use super::{PassiveObject, factory::Class};
use crate::character::damage::HitPause;
use anyhow::Result;

impl Class {
    /// 43E297 → 43D740 → 439FF5 初始化 +214。仅接入核对过构造器和 +268 的 PTL 投射物。
    fn particle_hit_pause(&self) -> bool {
        matches!(
            self,
            Self::NormalWave             // 5F20B0
                | Self::GrandWave(_)     // 5F4300
                | Self::FireWaveBig(_)   // 5F3290、5F3370
                | Self::GuardWave        // 5FD430
                | Self::ReflectGuardBead(_) // 5FCD60
                | Self::Void // 5F51A0 → 5EC810 保留 +214，5F5513 仍转 4AA6D0
        )
    }
}

impl PassiveObject {
    /// 4F9368 先读本物件 ATK 的 +180。STUCK 仍进入，控制权只影响之后的 4F97C0 贯穿抽选。
    pub(super) fn pause_for_hit(&mut self) {
        if self.dead || self.particle.is_none() || !self.native_hit_pause.unwrap_or_else(||self.definition.class.particle_hit_pause()) {
            return;
        }
        let Some(attack) = &self.attack else { return };
        if let Some(pause) = HitPause::extend(self.hit_pause, self.last, attack.hit_integer, || {
            self.animation.as_ref().is_some_and(|a| IsPause(a))
        }) {
            self.hit_pause = Some(pause);
        }
    }

    /// 4A7A60、521B20、93CD80 同时冻结主体、附层和运动时钟。+80 仅由种类 2 暂停，
    /// 所以外层 5FCF91 仍能按时清除命中历史，独立的接触动画也照常推进。
    pub(super) fn hit_pause_elapsed(&mut self, now: i32, elapsed: i32) -> Result<i32> {
        let Some(pause) = self.hit_pause else {
            return Ok(elapsed);
        };
        let frozen = pause.frozen_ms(self.last, elapsed);
        if frozen > 0 {
            let until = self.last.wrapping_add(frozen);
            if let Some(clock) = &mut self.animation {
                clock.advance_frozen(self.last, until)?;
            }
            for layer in &mut self.attached {
                layer.clock.advance_frozen(self.last, until)?;
            }
            self.motion.advance_frozen(frozen);
        }
        if now.wrapping_sub(pause.until_ms) >= 0 {
            self.hit_pause = None;
        }
        Ok(elapsed - frozen)
    }
}
