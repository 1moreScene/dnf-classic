//! 原 CNRDCursor 的基础指针；资源、按键帧和城镇空闲门来自同版本 EXE。
use crate::{
    assets::Assets,
    canvas::{Canvas, SpriteStyle},
};
use anyhow::Result;
use serde::Serialize;

const BASE: &str = "sprite/interface/base.img";

/// A6BB70 的非零类型优先于场景查找。10 为锁定，11 为解除。
#[derive(Clone, Copy)]
pub(crate) enum CursorAction {
    Normal,
    Player,
    Npc,
    SkillNpc,
    Disjoint,
    Buy,
    Sell,
    Repair,
    Deposit,
    Withdraw,
    Lock,
    Unlock,
}

#[derive(Clone, Debug)]
pub struct CNRDCursor {
    left_down: bool,
    right_down: bool,
    previous_position: Option<[i32; 2]>,
    last_activity_ms: u64,
    keep_visible: bool,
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
        for frame in (120..=127).chain(220..=222).chain([9]) {
            assets.sprite(BASE, frame)?;
        }
        for frame in (157..=164).chain(193..=200) {
            assets.sprite(BASE, frame)?;
        }
        Ok(())
    }
    /// A6BAA0 在入口页面或打开常驻窗口时持续重置空闲时钟。
    pub fn new(keep_visible: bool) -> Self {
        Self {
            left_down: false,
            right_down: false,
            previous_position: None,
            last_activity_ms: 0,
            keep_visible,
        }
    }
    /// 重建控件树时保留输入与空闲进度，是否持续显示仍取决于当前页面和窗口。
    pub(crate) fn inherit(&mut self, previous: &Self) {
        let keep_visible = self.keep_visible;
        *self = previous.clone();
        self.keep_visible = keep_visible;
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
    fn frame(&self, action: CursorAction, now: u64) -> i32 {
        match action {
            CursorAction::Normal => {
                if self.left_down {
                    63
                } else {
                    62
                }
            }
            // A6BDC1 对应模式六。
            CursorAction::Repair => 9,
            CursorAction::Disjoint => self.action_frame(117, now),
            CursorAction::Buy => self.action_frame(67, now),
            CursorAction::Sell => self.action_frame(71, now),
            // A6BC79、A6BD6E 的技能指针只有三帧。
            CursorAction::SkillNpc => 220 + ((now / 180) % 3) as i32,
            CursorAction::Npc => 120 + ((now / 180) % 4) as i32,
            CursorAction::Deposit => self.action_frame(196, now),
            CursorAction::Withdraw => self.action_frame(200, now),
            CursorAction::Player => 124 + ((now / 180) % 4) as i32,
            CursorAction::Lock => self.action_frame(160, now),
            CursorAction::Unlock => self.action_frame(164, now),
        }
    }

    /// A6BF62 按下时固定到末帧，松开时按 EBE9B0 的十个有符号偏移循环。
    fn action_frame(&self, last: i32, now: u64) -> i32 {
        const OFFSETS: [i32; 10] = [-3, -3, -3, -3, -3, -2, -1, 0, -1, -2];
        if self.left_down {
            last
        } else {
            last + OFFSETS[((now / 100) % OFFSETS.len() as u64) as usize]
        }
    }
    /// A6BAA0 的可见门供鼠标与 A52420 的提示框共同消费，绘制顺序不各自维护计时。
    pub(crate) fn proc(&mut self, position: Option<[i32; 2]>, focused: bool, now: u64) -> bool {
        if position != self.previous_position || self.keep_visible {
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
        action: CursorAction,
    ) -> CursorReport {
        CursorReport {
            position: self.previous_position,
            frame: self.frame(action, now),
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
