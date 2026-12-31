//! CNCrossShoot 的伤害修正、重复命中计时。附层从不进入碰撞回调。
use crate::global::attack::SetAttackInfoHitDelayRateDamager;
use crate::global::animation::GetFrameStartTime;
use crate::global::attack::{GetCurrentAttackBonusRate, SetCurrentAttackBonusRate};
use super::*;

pub(super) struct CrossShoot {
    distance: i32,
    close: f32,
    previous: f32,
    hit_scale: f32,
    count: u8,
    next: i32,
    interval: i32,
}
impl CrossShoot {
    /// 602080，静态加成和等级硬直先换算为单精度倍率。攻击次数含第一次。
    pub(super) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Self> {
        let distance = i32::from(r.u16()?);
        let close = (1. + f64::from(r.u16()?) * f64::from(0.01_f32)) as f32;
        let count = r.u8()?;
        ensure!(count > 0, "invalid CrossShoot attack count");
        let hit_scale = f32::from(r.u16()?) * 0.01;
        Ok(Self {
            distance,
            close,
            previous: 1.,
            hit_scale,
            count,
            next: 0,
            interval: 0,
        })
    }
    /// 602109…6021C9 只取发射物当前 ANI 的 1 和 5 帧，不使用角色动画或独立时钟。
    pub(super) fn install(&mut self, object: &mut PassiveObject) -> Result<()> {
        let clock = object
            .animation
            .as_ref()
            .context("missing CNCrossShoot motion")?;
        self.next = GetFrameStartTime(clock, 1);
        self.interval = (GetFrameStartTime(clock, 5) - self.next) / i32::from(self.count);
        object.begin_contact_series(usize::from(self.count));
        self.count -= 1;
        let attack = object
            .attack
            .as_mut()
            .context("missing CNCrossShoot attack")?;
        SetAttackInfoHitDelayRateDamager(attack, self.hit_scale);
        SetCurrentAttackBonusRate(attack, object.level);
        object.hit_effect = Some("character/gunner/effect/animation/hiteffect/updefault.ani");
        Ok(())
    }
}
impl PassiveObject {
    /// 602280 → BC7400 用接触框起点计算 X 距离。先消掉上次倍率，再写本次，保持原截断顺序。
    pub(crate) fn adjust_contact_distance(&mut self, contact: &crate::collision::CollisionBox) {
        let Some(c) = self.additional.cross_shoot.as_mut() else {
            return;
        };
        let distance = crate::numeric::truncate_i32(
            (f64::from(contact.origin[0]) - f64::from(round_coordinate(self.motion.position[0])))
                .abs(),
        );
        let scale = crate::random::interpolate_range(c.close, 1., distance, c.distance) as f32;
        if let Some(a) = self.attack.as_mut() {
            a.damage_bonus = crate::numeric::truncate_i32(
                f64::from(GetCurrentAttackBonusRate(a) + 100) / f64::from(c.previous)
                    * f64::from(scale)
                    - 100.,
            );
            c.previous = scale;
        }
    }
    /// 6021E0 和 B2FAA0 一次更新至多重置一轮，耗尽后不再清空贯穿目标表。
    pub(super) fn advance_cross_shoot(&mut self) {
        let Some(c) = self.additional.cross_shoot.as_mut() else {
            return;
        };
        if c.count > 0
            && self
                .animation
                .as_ref()
                .is_some_and(|a| a.frame_start_ms + a.frame_elapsed_ms() >= c.next + c.interval)
        {
            c.next += c.interval;
            c.count -= 1;
            self.history.reset_for_attack();
        }
    }
}
