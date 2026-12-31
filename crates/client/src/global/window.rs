//! 控件和弹窗沿用场景的焦点管理、句柄代际与延迟关闭。
use crate::{
    game_ui::{CNRDInterfaceManager, GameUi, IRDWindow, WindowHandle, WindowKind},
    scene::{ControlId, Scene},
};
use anyhow::Result;

/// A1293 原场景存储禁用位，正向允许位在此转换一次。
pub fn SetEnableControl(scene: &mut Scene, id: ControlId, enabled: bool) -> Result<()> {
    scene.set_disabled(id, !enabled)
}
/// A1294 隐藏时仍执行场景内的输入和焦点清理。
pub fn SetVisibleControl(scene: &mut Scene, id: ControlId, visible: bool) -> Result<()> {
    scene.set_visible(id, visible)
}
/// A1297 9512A6 说明窗口不接管焦点。
pub fn IsIgnoreWindowFocusOnOpen(kind: WindowKind) -> bool {
    !kind.takes_focus_on_open()
}
/// A1302 按类型查询活动实例，沿用延迟关闭的生效时刻。
pub fn IsPopupWindowOpened(manager: &CNRDInterfaceManager, id: u16) -> bool {
    manager.find(WindowKind::Popup(id)).is_some()
}
/// A1303 按现有绘制顺序借用弹窗，逆序遍历用于 Esc 分发。
pub fn GetPopupWindows(
    manager: &CNRDInterfaceManager,
) -> impl DoubleEndedIterator<Item = &IRDWindow> {
    manager
        .visible()
        .filter(|w| matches!(w.kind, WindowKind::Popup(_) | WindowKind::ItemClaim))
}
/// A1331 951100 沿用实例容量、复用池和焦点规则。
pub fn OpenPopupWindow(
    manager: &mut CNRDInterfaceManager,
    id: u16,
    position: [i32; 2],
) -> Result<WindowHandle> {
    manager.open(WindowKind::Popup(id), position)
}
/// A1300 查询当前商城实际开启状态。
pub fn GetStateCashShop(ui: &GameUi) -> bool {
    ui.cash_open()
}

/// A1180 BCF120 从输入层已换算好的逻辑指针位置读取 X，不重新执行宽屏偏移。
pub fn GetMouseXPos(pointer: [i32; 2]) -> i32 {
    pointer[0]
}

/// A1181 BCF130 从同一输入事件或已保存的弹窗锚点读取 Y。
pub fn GetMouseYPos(pointer: [i32; 2]) -> i32 {
    pointer[1]
}

/// 学习窗口保留预览和确认状态，复用同一弹窗管理器。
pub(crate) use crate::game_ui::requestBuySkill;

/// A1296 仅已登记非空标题拖动区的控件窗口可进入标题捕获。
pub(crate) fn IsDraggablePopupWindow(window: &crate::control_windows::ControlWindow) -> bool {
    window.title_rect[2] > 0 && window.title_rect[3] > 0
}

pub(crate) use crate::game_ui::quickslot::SetExSkillSlotVisible;
pub(crate) use crate::game_ui::quickslot::SetSkillSlotEnable;
pub(crate) use crate::game_ui::quickslot::SetSkillSlotPos;
pub(crate) use crate::game_ui::quickslot::SetSkillSlotVisible;

/// A1160 A41B46 返回本次 HUD 图标序列的长度，过渡中的图标仍占位。
pub(crate) fn getMyBuffInfoCount(icons: &[crate::game_ui::ChangeStatusIconInfo]) -> usize {
    icons.len()
}
/// A1290 当前游戏界面持有的聊天控制器，切换界面时不保存裸引用。
pub(crate) fn GetGlobalChatControl(ui: &mut GameUi) -> &mut crate::game_ui::CNRDChatting {
    &mut ui.chatting
}
/// A1289 隐藏聊天操作区时同时关闭两层筛选菜单，消息队列和显示期限继续保留。
pub(crate) fn SetGlobalChattingVisible(chat: &mut crate::game_ui::CNRDChatting, visible: bool) {
    chat.visible = visible;
    if !visible {
        chat.close_filter();
    }
}
/// A1158 保留本版调用者的消息类别，文字必须取自已加载的原版字符串表。
pub(crate) fn AddMessage(
    ui: &mut GameUi,
    assets: &crate::assets::Assets,
    category: u8,
    key: i32,
) -> Result<()> {
    GetGlobalChatControl(ui).system_notice(category, assets.strings.getStr(key)?.to_owned());
    Ok(())
}
/// A1246 415F93 的数量提示仅替换首个整数占位符，保留消息类别与显示顺序。
pub(crate) fn AddMessagePrintf(
    ui: &mut GameUi,
    assets: &crate::assets::Assets,
    category: u8,
    key: i32,
    amount: u32,
) -> Result<()> {
    GetGlobalChatControl(ui).system_notice(
        category,
        assets
            .strings
            .getStr(key)?
            .replacen("%d", &amount.to_string(), 1),
    );
    Ok(())
}
/// A1285 平台已将视口外位置转换为空，使用转换后的逻辑坐标，焦点单独判断。
pub fn IsMousePtInWindowRect(pointer: Option<[i32; 2]>) -> bool {
    pointer.is_some()
}
/// A1279 11B39C0 查询本帧游戏指针可见位。系统箭头由视口和焦点控制。
pub fn IsVisibleCursor(cursor: &crate::cursor::CNRDCursor) -> bool {
    cursor.visible
}
/// A1280 FFDA30 同一可见位既控制悬停判定也供绘制读取。
pub fn SetVisibleCursor(cursor: &mut crate::cursor::CNRDCursor, visible: bool) {
    cursor.visible = visible;
}
