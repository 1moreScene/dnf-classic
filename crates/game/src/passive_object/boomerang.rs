//! 6D2320 在公共 PTL 更新后按动画时间重置命中，返回位置由同一运动块决定。
use super::*;
use crate::global::animation::GetCurrentTime;

impl PassiveObject {
    /// 6D236E 每次更新至多清一次攻击历史，延迟时保留下一段的原到期时间。
    pub(super) fn advance_boomerang(
        &mut self,
        now: i32,
        interval: i32,
        remove_on_return: bool,
    ) -> Result<()> {
        let next = self.last_class_reset.wrapping_add(interval);
        if self
            .animation
            .as_ref()
            .is_some_and(|ani| GetCurrentTime(ani) >= next)
        {
            self.history.reset_for_attack();
            self.last_class_reset = next;
        }

        // 6D23BF 只改 Y，转向后还要严格越过直接创建者才经 +170(0) 注销。
        if self.getParent().is_some()
            && let ([x, y, _], true) = self.master_position(self.position(), true)
        {
            self.motion.position[1] = y as f32;
            if remove_on_return
                && self
                    .particle
                    .as_ref()
                    .is_some_and(|ptl| self.motion.elapsed_ms(now) > ptl.changing_term)
                && (if self.motion.right {
                    GetXPos(self) < x
                } else {
                    GetXPos(self) > x
                })
            {
                return self.request_native_removal();
            }
        }

        // 6D247F…6D24CE 的两个首次标志在同一轮写入。切换声组先停止 0，注销时停 1。
        if !self.class_emitted {
            self.play_motion_sound(0, "BOOMERANG_SHOOT_LOOP");
            self.play_motion_sound(1, "BOOMERANG_BACK_LOOP");
            self.class_emitted = true;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "boomerang_test.rs"]
mod tests;
