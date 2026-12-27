//! Android 与 iOS 共用触点分派和视口反投影。
use super::App;
use anyhow::Result;
use std::time::Instant;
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
    /// 先分派独立的摇杆和动作触点，其余区域由首个有效手指直接操作控件。
    pub(super) fn touch(&mut self, window: &Window, touch: Touch) -> Result<()> {
        let size = super::surface_pixels(window);
        let pos = self.canvas.pointer(
            touch.location.x,
            touch.location.y,
            size.width as usize,
            size.height as usize,
        );
        let captured = if let Some(controller) = &mut self.controller {
            controller.game_touch(
                &mut self.scene,
                &mut self.font,
                self.mobile.finger.is_none(),
                touch.id,
                touch.phase,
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
                touch.id,
                touch.phase,
                pos,
            )?
        {
            // 真机联调仅输出本次命中的控件编号与坐标，不读编辑器或键盘内容。
            #[cfg(target_os = "ios")]
            if touch.phase != winit::event::TouchPhase::Moved
                && std::env::var_os("DNF_CHECK_TOUCH").is_some()
            {
                eprintln!("DNF_TOUCH {:?} pixels={:?} ui={pos:?} hit={:?} focus={:?} editing={}",
                    touch.phase, touch.location, self.scene.hit(), self.scene.focus, self.scene.is_editing());
            }
            window.request_redraw();
        }
        Ok(())
    }
}
