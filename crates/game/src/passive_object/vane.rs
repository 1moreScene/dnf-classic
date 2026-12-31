//! 649610 和 6494A0。主体动作的时长由创建者传入，旋转循环不能改变多段攻击的绝对计时。
use crate::global::animation::{
    GetAnimationFrameIndex, GetFrameStartTime, IsEnd, SetAnimationCurrentTimeByFrame,
};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use super::*;

pub(super) struct Wind {
    next: i32,
    interval: i32,
    remaining: u8,
    release: i32,
    released: bool,
}
impl PassiveObject {
    /// 64974A 取第十三帧之后的尾段，从第五帧起均分中间可攻击的时间。
    pub(crate) fn install_vane(&mut self, data: [u8; 7]) -> Result<()> {
        let fixed = u32::from_le_bytes(data[..4].try_into()?);
        let count = data[4];
        let duration = i32::from(u16::from_le_bytes(data[5..].try_into()?));
        let clock = self.animation.as_ref().context("missing vane clip")?;
        let start = GetFrameStartTime(clock, 5);
        let release = duration - (clock.clip.duration_ms() - GetFrameStartTime(clock, 13));
        ensure!(count > 0 && release > start, "invalid vane time");
        let interval = (release - start) / i32::from(count);
        self.attack.as_mut().context("missing vane hit")?.damage = fixed as f32;
        self.vane = Some(Wind {
            next: start + interval,
            interval,
            remaining: count - 1,
            release,
            released: false,
        });
        Ok(())
    }

    /// 6494EB 末次重置改用终结攻击。第十二帧回卷，尾段起点强制切到第十三帧。
    pub(super) fn advance_vane(&mut self, now: i32) -> Result<()> {
        let Some(w) = self.vane.as_mut() else {
            return Ok(());
        };
        let elapsed = now.wrapping_sub(self.motion.spawn.at);
        if w.remaining > 0 && elapsed >= w.next {
            w.next += w.interval;
            w.remaining -= 1;
            self.history.reset_for_attack();
            if w.remaining == 0
                && let factory::Class::VaneSlash(data) = &self.definition.class
            {
                let atk = self.attack.as_mut().context("missing vane hit")?;
                let fixed = atk.damage;
                *atk = data.1.clone();
                SetCurrentAttackBonusRate(atk, self.level);
                SetCurrentAttackPower(atk, fixed);
            }
        }
        let a = self.animation.as_mut().context("missing vane clip")?;
        let next = if !w.released && elapsed >= w.release {
            w.released = true;
            Some(13)
        } else if !w.released && GetAnimationFrameIndex(a).is_some_and(|i| i >= 12) {
            Some(9)
        } else {
            None
        };
        if let Some(i) = next {
            SetAnimationCurrentTimeByFrame(a, i, now)?;
            for layer in &mut self.attached {
                SetAnimationCurrentTimeByFrame(&mut layer.clock, i, now)?;
            }
        }
        let finished = IsEnd(a);
        if !self.class_emitted && GetAnimationFrameIndex(a).is_some_and(|i| i >= 6) {
            self.class_emitted = true;
            self.class_sound("YEOLPA_WIND");
        }
        if finished && (!self.remote || self.peer_id.is_none()) {
            self.destroy()?;
        }
        Ok(())
    }
    /// 785410 对应的解抓时间由独立对象尾段决定。
    pub(crate) fn vane_release(&self) -> Option<i32> {
        self.vane
            .as_ref()
            .map(|v| self.motion.spawn.at.wrapping_add(v.release))
    }
}
