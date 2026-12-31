//! 游戏窗口的顶层帧率与频道延迟，独立于页面重建和游戏模拟时钟。
use crate::{canvas::Canvas, font::Font};
use anyhow::Result;
use dnf_pvf::ui::TextStyle;
use std::time::{Duration, Instant};

pub(crate) const MARGIN: u16 = 10;

/// 帧率和延迟各占一行，城镇入口跟随标题高度和公共字体行距。
pub(crate) fn bottom(title_height: i32, font: &Font) -> i32 {
    title_height + i32::from(MARGIN) + 2 * (font.height + 2)
}

#[derive(Default)]
pub(super) struct GameMetrics {
    start: Option<Instant>,
    last_check: Option<Instant>,
    checks: u8,
    frames: u32,
    fps: Option<f64>,
    ping_ms: Option<u128>,
    pub(super) text: String,
}

impl GameMetrics {
    /// 44B4B0…44B6F4 至少隔 100 毫秒检查一次，第零次及其后每十次检查更新帧率。
    pub(super) fn presented(&mut self, now: Instant) {
        let start = *self.start.get_or_insert(now);
        let last = self.last_check.get_or_insert(now);
        if now.duration_since(*last) >= Duration::from_millis(100) {
            *last = now;
            if self.checks == 0 {
                self.fps = Some(f64::from(self.frames) / now.duration_since(start).as_secs_f64());
                self.frames = 0;
                self.start = Some(now);
                self.text.clear();
            }
            self.checks = (self.checks + 1) % 10;
        }
        self.frames += 1;
    }

    /// 沿用 A484A1…A484DD 的当前帧率名称，两项按窗口需求取整数并分别右对齐。
    pub(super) fn draw(
        &mut self,
        font: &mut Font,
        canvas: &mut Canvas,
        ping: Option<Duration>,
        scene: &crate::scene::Scene,
    ) -> Result<()> {
        // 只在显示时四舍五入到整数毫秒，保留实测零毫秒和未连接的区别。
        let ping_ms = ping.map(|value| (value.as_micros() + 500) / 1000);
        if self.text.is_empty() || self.ping_ms != ping_ms {
            self.ping_ms = ping_ms;
            let fps = self
                .fps
                .map_or_else(|| "--".into(), |value| value.round().to_string());
            let ms = ping_ms.map_or_else(|| "--".into(), |value| value.to_string());
            self.text = format!("fps : {fps}\nping : {ms} ms");
        }
        let style = TextStyle {
            string_id: 0,
            width: u16::try_from(canvas.content_right())?
                .saturating_sub(u16::try_from(scene.hud_right_reserve)?)
                .saturating_sub(MARGIN),
            alignment: 2,
            bold: false,
            outline: true,
            line_limit: 1,
            rgba: [255; 4],
        };
        let mut y = scene.hud_title_height + i32::from(MARGIN);
        for line in self.text.lines() {
            font.draw(canvas, line, 0, y, style)?;
            y += font.height + 2;
        }
        Ok(())
    }
}

#[cfg(test)]
include!("metrics_test.rs");
