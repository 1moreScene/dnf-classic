//! 移动端 共用触点分派和视口反投影。
use super::{App, TouchPhase};
use anyhow::Result;
use std::time::Instant;
#[cfg(not(target_env = "ohos"))]
use winit::{event::Touch, window::Window};

#[derive(Default)]
pub(super) struct Mobile {
    finger: Option<u64>,
    last: Option<Instant>,
    intervals: Vec<u64>,
    map: String,
    stages: [u64; 5],
}

impl Mobile {
    /// 每 120 个帧间隔向设备日志写入耗时及分位数，失焦时清空，不记录触点及账号。
    pub(super) fn presented(
        &mut self,
        now: Instant,
        path: &str,
        start: Instant,
        [update, text_start, ready, draw]: [Instant; 4],
    ) {
        if self.map != path {
            self.map.clear();
            self.map.push_str(path);
            self.intervals.clear();
            self.stages = [0; 5];
            self.last = None;
        }
        let Some(last) = self.last.replace(now) else {
            return;
        };
        // 按地图分别累计逻辑、场景录制、绘制和交换缓冲耗时，跨地图首帧不计入稳态。
        for (total, d) in self.stages.iter_mut().zip([
            update - start,
            ready - update,
            draw - ready,
            now - draw,
            ready - text_start,
        ]) {
            *total += d.as_nanos() as u64;
        }
        self.intervals.push((now - last).as_nanos() as u64);
        if self.intervals.len() == 120 {
            self.intervals.sort_unstable();
            let total = self.intervals.iter().sum::<u64>();
            eprintln!(
                "DNF_FRAME frames=120 ns={total} p95_ns={} p99_ns={} max_ns={} map={} update_us={} record_us={} draw_us={} present_us={} text_us={}",
                self.intervals[113],
                self.intervals[118],
                self.intervals[119],
                path,
                self.stages[0] / 120_000,
                self.stages[1] / 120_000,
                self.stages[2] / 120_000,
                self.stages[3] / 120_000,
                self.stages[4] / 120_000
            );
            self.intervals.clear();
            self.stages = [0; 5];
        }
    }
}

impl App {
    /// winit 的触点已使用物理像素，转换后统一分发。
    #[cfg(not(target_env = "ohos"))]
    pub(super) fn touch(&mut self, window: &Window, touch: Touch) -> Result<()> {
        let size = super::surface_pixels(window);
        if self.touch_at(
            [size.width, size.height],
            touch.id,
            touch.phase,
            [touch.location.x, touch.location.y],
        )? {
            window.request_redraw();
        }
        Ok(())
    }

    /// 摇杆、技能和普通控件共用视口反投影及首指捕获，不依赖平台窗口对象。
    pub(super) fn touch_at(
        &mut self,
        [width, height]: [u32; 2],
        id: u64,
        phase: TouchPhase,
        location: [f64; 2],
    ) -> Result<bool> {
        let pos = self
            .canvas
            .pointer(location[0], location[1], width as usize, height as usize);
        let captured = if let Some(controller) = &mut self.controller {
            controller.game_touch(
                &mut self.scene,
                &mut self.font,
                self.mobile.finger.is_none(),
                id,
                phase,
                pos,
            )?
        } else {
            false
        };
        if captured
            || crate::touch_pad::pointer(
                &mut self.mobile.finger,
                &mut self.scene,
                &mut self.font,
                id,
                phase,
                pos,
            )?
        {
            #[cfg(mobile_install)]
            if phase == TouchPhase::Ended
                && let (Some(point), Some(rect)) = (pos, self.scene.ime_rect())
                && crate::input::contains(rect, point)
            {
                #[cfg(target_os = "android")]
                self.android_ime.reopen();
                #[cfg(target_env = "ohos")]
                {
                    self.keyboard.reopen = true;
                }
            }
            // 真机联调仅输出本次命中的控件编号与坐标，不读编辑器或键盘内容。
            #[cfg(target_os = "ios")]
            if phase != TouchPhase::Moved && std::env::var_os("DNF_CHECK_TOUCH").is_some() {
                eprintln!(
                    "DNF_TOUCH {:?} pixels={:?} ui={pos:?} hit={:?} focus={:?} editing={}",
                    phase,
                    location,
                    self.scene.hit(),
                    self.scene.focus,
                    self.scene.is_editing()
                );
            }
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(mobile_install)]
use crate::scene::{ControlId, Scene};

#[cfg(mobile_install)]
/// 只为当前模态范围内可编辑且未禁用的控件打开系统输入连接。
pub(super) fn editor(scene: &Scene) -> Option<Focus> {
    let id = scene.focus?;
    let state = scene.states.get(id.index())?;
    let edit = state.editor.as_ref()?;
    (scene.window_focused
        && id.index() >= scene.modal_start
        && state.alive
        && state.visible
        && !state.disabled
        && !edit.read_only)
        .then_some(Focus {
            id,
            password: edit.password,
            max_units: edit.max_units.try_into().unwrap_or(i32::MAX),
        })
}

#[cfg(mobile_install)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Focus {
    id: ControlId,
    pub(super) password: bool,
    pub(super) max_units: i32,
}
