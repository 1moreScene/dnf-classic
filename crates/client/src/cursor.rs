//! 原 CNRDCursor 的基础指针；资源、按键帧和城镇空闲门来自同版本 EXE。
use crate::global::draw::releaseClip;
use crate::{
    assets::Assets,
    canvas::{Canvas, SpriteStyle},
};
use anyhow::Result;
use serde::Serialize;

const BASE: &str = "sprite/interface/base.img";

/// 原管理器 +19A0，显式操作和场景拾取分开，类型编号沿用 A6BB70。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum CursorAction {
    #[default]
    Normal = 0,
    Skill = 1,
    Item = 2,
    Learn = 3,
    Buy = 4,
    Sell = 5,
    Repair = 6,
    Disjoint = 7,
    Lock = 10,
    Unlock = 11,
    Deposit = 14,
    Withdraw = 15,
    PlacePrivateStore = 16,
    PlaceStore = 17,
    Waiting = 18,
    Upgrade = 19,
    Produce = 20,
    AuctionBid = 25,
    AuctionBuy = 26,
    AuctionWithdraw = 27,
    AvatarConvert = 28,
    Amplify = 29,
    Purify = 30,
    Twist = 31,
    Invest = 32,
    Drill = 33,
    Gift = 34,
}

impl CursorAction {
    /// A6C0EB 的 16 和 17 共用浮标与释放命中，953AE7 依操作类型决定提交入口。
    pub(crate) fn placing_store(self) -> bool {
        matches!(self, Self::PlacePrivateStore | Self::PlaceStore)
    }

    /// 98C284 和 A469F0 为两种技能指令模式指定最终值。
    pub(crate) fn command(self) -> Option<bool> {
        match self {
            Self::Lock => Some(true),
            Self::Unlock => Some(false),
            _ => None,
        }
    }

    /// 97659F 等入口阻止目标物品变成拖动源，交给释放分支处理。
    pub(crate) fn selects_item(self) -> bool {
        matches!(
            self,
            Self::Sell
                | Self::Repair
                | Self::Disjoint
                | Self::Deposit
                | Self::Withdraw
                | Self::Upgrade
                | Self::Amplify
                | Self::Purify
                | Self::Twist
                | Self::Invest
                | Self::AvatarConvert
                | Self::Drill
                | Self::Gift
        )
    }
}

/// A6BB70 中所有已复核的类型，包括没有找到操作入口的编号。
/// 业务只设置 CursorAction 中有证据的类型，未接入的编号仅用于资源和绘制对照。
#[derive(Clone, Copy)]
enum CursorFrames {
    Hand,
    Action(i32),
    Fixed(i32),
    Waiting,
}

const FRAMES: [CursorFrames; 35] = {
    use CursorFrames::*;
    [
        Hand,
        Hand,
        Hand,
        Action(67),
        Action(67),
        Action(71),
        Fixed(9),
        Action(117), // 0..7
        Action(134),
        Action(113),
        Action(160),
        Action(164),
        Action(172),
        Action(168), // 8..13
        Action(196),
        Action(200),
        Hand,
        Hand,
        Waiting,
        Action(208),
        Action(204), // 14..20
        Action(63),
        Action(63),
        Action(232),
        Action(254),
        Action(262),
        Action(258), // 21..26
        Action(266),
        Action(270),
        Action(278),
        Action(274),
        Action(282),
        Action(286), // 27..32
        Action(270),
        Action(290),
    ]
};

/// 类型零的城镇目标只影响绘制，不改变右键处理条件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CursorHover {
    Player,
    Npc,
    Skill,
    Quest,
}

#[derive(Clone, Debug)]
pub struct CNRDCursor {
    left_down: bool,
    right_down: bool,
    previous_position: Option<[i32; 2]>,
    last_activity_ms: u64,
    keep_visible: bool,
    pub(crate) visible: bool,
    // BCF86E 只缓存按键消息，坐标取解除等待时的当前位置。
    queued_buttons: Vec<(bool, bool)>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CursorReport {
    pub position: Option<[i32; 2]>,
    pub frame: i32,
    pub visible: bool,
    pub owns_pointer: bool,
}

impl CNRDCursor {
    /// A547 BCF6ED 读取左键持续按住位，不能以命中控件或单帧按下事件替代。
    #[allow(non_snake_case)]
    pub(crate) fn IsLBDown(&self) -> bool {
        self.left_down
    }

    /// A551 BCF723 读取右键持续按住位，失焦时与左键同时清除。
    #[allow(non_snake_case)]
    pub(crate) fn IsRBDown(&self) -> bool {
        self.right_down
    }

    /// 挂载已经选择性重打包的 Base，沿用原 A6C000 的 ImageManager 编号三资源。
    pub fn mount(assets: &mut Assets) -> Result<()> {
        assets.mount("town-player-resources.json")?;
        for frame in (120..=127).chain(216..=222) {
            assets.sprite(BASE, frame)?;
        }
        for group in FRAMES {
            let frames = match group {
                CursorFrames::Hand => 62..=63,
                CursorFrames::Action(last) => (last - 3)..=last,
                CursorFrames::Fixed(frame) => frame..=frame,
                CursorFrames::Waiting => 4..=8,
            };
            for frame in frames {
                assets.sprite(BASE, frame)?;
            }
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
            visible: false,
            queued_buttons: Vec::new(),
        }
    }
    /// 重建控件树时保留输入与空闲进度，是否持续显示仍取决于当前页面和窗口。
    pub(crate) fn inherit(&mut self, previous: &Self) {
        let keep_visible = self.keep_visible;
        *self = previous.clone();
        self.keep_visible = keep_visible;
    }
    /// 94E0F4..BCF86E 在等待中延迟派发窗口按键消息。
    pub(crate) fn queue_button(&mut self, left: bool, down: bool) {
        self.queued_buttons.push((left, down));
    }

    /// 94E130..BCF950 按原顺序交回普通输入路径。
    pub(crate) fn take_buttons(&mut self) -> Vec<(bool, bool)> {
        std::mem::take(&mut self.queued_buttons)
    }

    /// 按物理按键记录状态，不依赖按钮命中或标题捕获；按下立即唤醒，保持期间由 proc 继续刷新。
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
            self.queued_buttons.clear();
        }
        self.last_activity_ms = now;
    }
    /// A6BB70 先按操作类型分派，只有类型零允许场景对象改写普通手形。
    fn frame(&self, kind: u8, hover: Option<CursorHover>, now: u64) -> i32 {
        let cycle = |first, count| first + ((now / 180) % count) as i32;
        if kind == CursorAction::Normal as u8
            && let Some(hover) = hover
        {
            return match hover {
                CursorHover::Player => cycle(124, 4),
                CursorHover::Npc => cycle(120, 4),
                CursorHover::Skill => cycle(220, 3),
                CursorHover::Quest => cycle(216, 4),
            };
        }
        match FRAMES[usize::from(kind)] {
            CursorFrames::Hand => 62 + i32::from(self.IsLBDown()),
            CursorFrames::Waiting => cycle(4, 5),
            CursorFrames::Fixed(frame) => frame,
            CursorFrames::Action(last) => self.action_frame(last, now),
        }
    }

    /// A6BF62 按下时固定到末帧，松开时按 EBE9B0 的十个有符号偏移循环。
    fn action_frame(&self, last: i32, now: u64) -> i32 {
        const OFFSETS: [i32; 10] = [-3, -3, -3, -3, -3, -2, -1, 0, -1, -2];
        if self.IsLBDown() {
            last
        } else {
            last + OFFSETS[((now / 100) % OFFSETS.len() as u64) as usize]
        }
    }
    /// A6BAA0 的可见门供鼠标与 A52420 的提示框共同消费，绘制顺序不各自维护计时。
    pub(crate) fn proc(
        &mut self,
        position: Option<[i32; 2]>,
        focused: bool,
        now: u64,
        action: CursorAction,
    ) -> bool {
        if position != self.previous_position
            || self.keep_visible
            || self.IsLBDown()
            || self.IsRBDown()
        {
            self.last_activity_ms = now;
        }
        self.previous_position = position;
        let visible = focused
            && crate::global::window::IsMousePtInWindowRect(position)
            && (action.placing_store()
                || now.saturating_sub(self.last_activity_ms) < 2000);
        crate::global::window::SetVisibleCursor(self, visible);
        crate::global::window::IsVisibleCursor(self)
    }
    /// 使用本帧已判定的可见性与位置，避免绘制鼠标时再次推进空闲时钟。
    pub(crate) fn report(
        &self,
        focused: bool,
        visible: bool,
        now: u64,
        action: CursorAction,
        hover: Option<CursorHover>,
    ) -> CursorReport {
        CursorReport {
            position: self.previous_position,
            frame: self.frame(action as u8, hover, now),
            visible,
            owns_pointer: focused && crate::global::window::IsMousePtInWindowRect(self.previous_position),
        }
    }
}

impl CursorReport {
    /// A6C0F9..A6C199 用裁剪尺寸定位商店浮标，原手形在其上绘制。
    pub(crate) fn render_store(
        &self,
        assets: &mut Assets,
        canvas: &mut Canvas,
        now: u64,
    ) -> Result<()> {
        if let Some([x, y]) = self.position {
            let sprite = assets.sprite("character/common/privatestore/donkey/store.img", 3)?;
            let angle = ((now / 25 % 36) * 10) as f64;
            let alpha = (150.0 + 50.0 * dnf_game::global::math::Sin(dnf_game::global::math::ToRadian(angle))) as u8;
            canvas.sprite_styled(
                &sprite,
                [
                    x - sprite.width as i32 / 2,
                    y - sprite.height as i32 * 3 / 2,
                ],
                SpriteStyle {
                    rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                    ..Default::default()
                },
            );
        }
        Ok(())
    }

    /// 在所有窗口与拖动物品之上绘制，原图裁剪原点承担热点。
    pub(crate) fn render(&self, assets: &mut Assets, canvas: &mut Canvas, alpha: u8) -> Result<()> {
        if self.visible
            && let Some(position) = self.position
        {
            let previous_clip = releaseClip(canvas, None);
            canvas.sprite_styled(
                &assets.sprite(BASE, self.frame)?,
                position,
                SpriteStyle {
                    rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                    ..Default::default()
                },
            );
            releaseClip(canvas, previous_clip);
        }
        Ok(())
    }
}

#[cfg(test)]
include!("cursor_test.rs");
