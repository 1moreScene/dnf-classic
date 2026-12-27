//! 54A540、54C42A、5514A0 的公共镜头缩放。请求、视点和绘制分开，人物物理位置不随画面改变。
use super::PlayerEffects;
use crate::random::interpolate_range;

#[derive(Clone, Copy, Debug)]
pub(super) struct CameraZoom {
    start: i32,
    scale: f32,
    transition: i32,
    hold: i32,
    center: [i32; 3],
    follow: bool,
    forced: bool,
}

/// 54C42A 按同一段时钟插值相机原点和倍率，固定屏幕层不参与。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomFrame {
    pub scale: f32,
    pub center: [i32; 3],
    pub follow: bool,
    pub progress: f64,
}

impl PlayerEffects {
    /// 54A54C 第八参数为真时不查询选项。其他入口应通过 zoom_with_option 传入实际设置。
    pub fn zoom(
        &mut self,
        now: i32,
        scale: f32,
        transition: i32,
        hold: i32,
        center: [i32; 3],
        flags: [bool; 3],
    ) {
        self.zoom_with_option(now, scale, transition, hold, center, flags, false);
    }

    /// 54A59D 推近中延长停留时间，停留中只向后延长截止时间，回程中不重复推近。
    pub fn zoom_with_option(
        &mut self,
        now: i32,
        scale: f32,
        transition: i32,
        hold: i32,
        center: [i32; 3],
        [enter, forced, follow]: [bool; 3],
        enabled: bool,
    ) {
        if !forced && !enabled {
            if !self.camera_zoom.is_some_and(|v| v.forced) {
                self.camera_zoom = None;
            }
            return;
        }
        if !scale.is_finite() || scale <= 1. || transition <= 0 || hold < -1 {
            return;
        }
        if self.zoom_frame(now).is_none() {
            self.camera_zoom = None;
        }
        if let Some(old) = &mut self.camera_zoom {
            let elapsed = now.wrapping_sub(old.start);
            if enter {
                if old.hold != -1 && elapsed < old.transition.saturating_add(old.hold) {
                    let extra = (elapsed - old.transition).max(0);
                    old.hold = if hold == -1 {
                        -1
                    } else {
                        old.hold.max(extra.saturating_add(hold))
                    };
                }
            } else if old.hold == -1 || elapsed < old.transition.saturating_add(old.hold) {
                let t = elapsed.clamp(0, old.transition);
                old.hold = 0;
                old.start = now.wrapping_sub(old.transition.saturating_add(old.transition - t));
            }
            return;
        }
        if enter {
            self.camera_zoom = Some(CameraZoom {
                start: now,
                scale,
                transition,
                hold,
                center,
                forced,
                follow,
            });
        }
    }

    /// 54C8E1 的三段控制。-1 保持到显式回程，零跳过停留，跨帧结束不再返回变换。
    pub fn zoom_frame(&self, now: i32) -> Option<ZoomFrame> {
        let z = self.camera_zoom?;
        let t = now.wrapping_sub(z.start);
        if t < 0 {
            return None;
        }
        let count = z.transition;
        let at = if t < count {
            t
        } else if z.hold == -1 || t - count < z.hold {
            count
        } else {
            count - (t - count - z.hold)
        };
        if at <= 0 && t > 0 {
            return None;
        }
        Some(ZoomFrame {
            scale: interpolate_range(1., z.scale, at, count) as f32,
            progress: interpolate_range(0., 1., at, count),
            center: z.center,
            follow: z.follow,
        })
    }
}
