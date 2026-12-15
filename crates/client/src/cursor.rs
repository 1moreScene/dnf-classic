//! 原 CNRDCursor 的基础指针；资源、按键帧和城镇空闲门来自同版本 EXE。
use crate::{
    assets::Assets,
    canvas::{Canvas, SpriteStyle},
};
use anyhow::Result;
use serde::Serialize;

const BASE: &str = "sprite/interface/base.img";

#[derive(Clone, Debug)]
pub struct CNRDCursor {
    left_down: bool,
    right_down: bool,
    previous_position: Option<[i32; 2]>,
    last_activity_ms: u64,
    resident_window_open: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct CursorReport {
    pub position: Option<[i32; 2]>,
    pub frame: i32,
    pub visible: bool,
    pub owns_pointer: bool,
}

impl CNRDCursor {
    /// 挂载已经选择性重打包的 Base，沿用原 A6C000 的 ImageManager 编号三资源。
    pub fn mount(assets: &mut Assets) -> Result<()> {
        assets.mount("town-player-resources.json")?;
        assets.sprite(BASE, 62)?;
        assets.sprite(BASE, 63)?;
        for frame in 124..=127 {
            assets.sprite(BASE, frame)?;
        }
        Ok(())
    }
    /// 创建城镇基础指针；A6BAA0 通过管理器常驻槽判断是否持续重置空闲时钟。
    pub fn new(resident_window_open: bool) -> Self {
        Self {
            left_down: false,
            right_down: false,
            previous_position: None,
            last_activity_ms: 0,
            resident_window_open,
        }
    }
    /// 重建控件树时保留输入与空闲进度，常驻窗口条件仍由新管理器快照决定。
    pub(crate) fn inherit(&mut self, previous: &Self) {
        let resident_window_open = self.resident_window_open;
        *self = previous.clone();
        self.resident_window_open = resident_window_open;
    }
    /// 按物理按键记录状态，不依赖按钮命中或标题捕获；只有按下边沿唤醒指针。
    pub(crate) fn button(&mut self, left: bool, down: bool, now: u64) {
        let state = if left {
            &mut self.left_down
        } else {
            &mut self.right_down
        };
        if down && !*state {
            self.last_activity_ms = now;
        }
        *state = down;
    }
    /// 窗口失焦清理按键，重新获得焦点后从当前时间重新等待空闲。
    pub(crate) fn focus(&mut self, focused: bool, now: u64) {
        if !focused {
            self.left_down = false;
            self.right_down = false;
        }
        self.last_activity_ms = now;
    }
    /// A6BBD3、A6BD2B 对 0x12 使用同一指针时钟，悬停期间优先于基础按键帧。
    fn frame(&self, player: bool, now: u64) -> i32 {
        if player {
            124 + ((now / 180) % 4) as i32
        } else if self.left_down {
            63
        } else {
            62
        }
    }
    /// A6BAA0 的可见门供鼠标与 A52420 的提示框共同消费，绘制顺序不各自维护计时。
    pub(crate) fn proc(&mut self, position: Option<[i32; 2]>, focused: bool, now: u64) -> bool {
        if position != self.previous_position || self.resident_window_open {
            self.last_activity_ms = now;
        }
        self.previous_position = position;
        focused && position.is_some() && now.saturating_sub(self.last_activity_ms) < 2000
    }
    /// 使用本帧已判定的可见性与位置，避免绘制鼠标时再次推进空闲时钟。
    pub(crate) fn report(
        &self,
        focused: bool,
        visible: bool,
        now: u64,
        player: bool,
    ) -> CursorReport {
        CursorReport {
            position: self.previous_position,
            frame: self.frame(player, now),
            visible,
            owns_pointer: focused && self.previous_position.is_some(),
        }
    }
}

impl CursorReport {
    /// 在所有窗口与拖动物品之上绘制，原图裁剪原点承担热点。
    pub(crate) fn render(&self, assets: &mut Assets, canvas: &mut Canvas, alpha: u8) -> Result<()> {
        if self.visible
            && let Some(position) = self.position
        {
            let previous_clip = canvas.clip(None);
            canvas.sprite_styled(
                &assets.sprite(BASE, self.frame)?,
                position,
                SpriteStyle {
                    rgba: [255, 255, 255, alpha],
                    ..Default::default()
                },
            );
            canvas.clip(previous_clip);
        }
        Ok(())
    }
}
