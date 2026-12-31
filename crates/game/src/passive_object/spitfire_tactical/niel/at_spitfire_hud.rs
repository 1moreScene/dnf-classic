//! 67E940 的本机准星显示。只借用 22245，余量和装填时间始终来自该物件。
use crate::global::animation::IsEnd;
use crate::global::motion::GetUniformVelocity;
use super::*;

pub struct SnipingHud<'a> {
    pub appearing: bool,
    pub alpha: u8,
    pub gauge: [i32; 3],
    pub bullets: [i32; 2],
    pub shell: Option<(&'a AttachedAnimation, i32)>,
    pub flash: Option<&'a AttachedAnimation>,
}

impl PassiveObject {
    /// 67E974 排除观察席。67EBBC 出现期间以同一 SD 时限移动表盘并逐枚显示弹壳。
    pub fn sniping_hud(&self) -> Option<SnipingHud<'_>> {
        let aim = self.additional.aim.as_ref()?;
        if self.dead || self.remote || !self.native_controls() {
            return None;
        }
        let Class::CNNielSnipingScope(def) = &self.definition.class else {
            return None;
        };
        let appearing = self.received_state == Some(SCOPE_APPEAR);
        let mut y = 415;
        let mut total = self.level;
        if appearing {
            let elapsed = self.last.wrapping_sub(self.last_class_reset);
            let time = def.appear[2];
            let turn = time * 3 / 4;
            let shift = if elapsed < turn {
                interpolate_curve(-200., 30., elapsed, turn, true)
            } else {
                interpolate_curve(30., 0., elapsed - turn, time / 4, false)
            };
            y -= truncate_i32(shift);
            total = GetUniformVelocity(0., total as f32, elapsed - time / 2, time / 2);
        }
        // 67ED02 耗尽后清空进度，CD 结束前按同一个绝对截止时间折算已过毫秒。
        let elapsed = if aim.count >= self.level {
            0
        } else {
            self.last.wrapping_sub(aim.ready).wrapping_add(aim.interval)
        };
        let mut shell = None;
        let mut flash = None;
        if let Some((at, [bullet, effect])) = &aim.shot {
            if !IsEnd(&effect.clock) {
                flash = Some(effect);
            }
            let t = self.last.wrapping_sub(*at);
            // 67E86D…67E91F 先抛起再下落，动画的末帧在整个抛壳阶段仍可见。
            if t <= 750 {
                let dy = if t < 150 {
                    interpolate_curve(0., -30., t, 150, true)
                } else {
                    interpolate_curve(-30., 400., t - 150, 600, false)
                };
                shell = Some((bullet, truncate_i32(dy)));
            }
        }
        Some(SnipingHud {
            appearing,
            alpha: aim.alpha,
            gauge: [y, elapsed, aim.interval],
            bullets: [aim.count, total],
            shell,
            flash,
        })
    }
}
