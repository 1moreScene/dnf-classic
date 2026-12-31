//! 控件和弹窗沿用场景的焦点管理、句柄代际与延迟关闭。
use crate::{
    game_ui::{CNRDInterfaceManager, GameUi, IRDWindow, WindowHandle, WindowKind},
    scene::{ControlId, Scene},
};
use anyhow::Result;

/// A1293 启用或禁用指定控件。禁用时取消该控件正在处理的输入。
pub fn SetEnableControl(scene: &mut Scene, id: ControlId, enabled: bool) -> Result<()> {
    scene.set_disabled(id, !enabled)
}
/// A1294 显示或隐藏指定控件。隐藏时取消该控件的输入并清理焦点。
pub fn SetVisibleControl(scene: &mut Scene, id: ControlId, visible: bool) -> Result<()> {
    scene.set_visible(id, visible)
}
/// A1297 判断指定类型的窗口打开时是否保留原窗口的输入焦点。
pub fn IsIgnoreWindowFocusOnOpen(kind: WindowKind) -> bool {
    !kind.takes_focus_on_open()
}
/// A1302 判断指定类型的弹窗是否仍然打开。已请求关闭的弹窗在实际关闭前仍返回真。
pub fn IsPopupWindowOpened(manager: &CNRDInterfaceManager, id: u16) -> bool {
    manager.find(WindowKind::Popup(id)).is_some()
}
/// A1303 按绘制顺序遍历可见弹窗和物品领取窗口。反向遍历时先访问最上层窗口。
pub fn GetPopupWindows(
    manager: &CNRDInterfaceManager,
) -> impl DoubleEndedIterator<Item = &IRDWindow> {
    manager
        .visible()
        .filter(|w| matches!(w.kind, WindowKind::Popup(_) | WindowKind::ItemClaim))
}
/// A1331 在指定位置打开对应类型的弹窗，返回可用于后续操作的窗口句柄。
pub fn OpenPopupWindow(
    manager: &mut CNRDInterfaceManager,
    id: u16,
    position: [i32; 2],
) -> Result<WindowHandle> {
    manager.open(WindowKind::Popup(id), position)
}
/// A1300 判断当前是否已打开商城。
pub fn GetStateCashShop(ui: &GameUi) -> bool {
    ui.cash_open()
}

/// A1180 返回鼠标在游戏逻辑画布上的横坐标，无需再补偿宽屏偏移。
pub fn GetMouseXPos(pointer: [i32; 2]) -> i32 {
    pointer[0]
}

/// A1181 返回鼠标在游戏逻辑画布上的纵坐标。
pub fn GetMouseYPos(pointer: [i32; 2]) -> i32 {
    pointer[1]
}

/// 学习窗口保留预览和确认状态，复用同一弹窗管理器。
pub(crate) use crate::game_ui::requestBuySkill;

/// A1296 判断弹窗是否有可供拖动窗口的标题区域。
pub(crate) fn IsDraggablePopupWindow(window: &crate::control_windows::ControlWindow) -> bool {
    window.title_rect[2] > 0 && window.title_rect[3] > 0
}

pub(crate) use crate::game_ui::quickslot::SetExSkillSlotVisible;
pub(crate) use crate::game_ui::quickslot::SetSkillSlotEnable;
pub(crate) use crate::game_ui::quickslot::SetSkillSlotPos;
pub(crate) use crate::game_ui::quickslot::SetSkillSlotVisible;

/// A1160 返回当前 HUD 上的状态图标数量，包含仍在过渡动画中占位的图标。
pub(crate) fn getMyBuffInfoCount(icons: &[crate::game_ui::ChangeStatusIconInfo]) -> usize {
    icons.len()
}
/// A1290 返回当前游戏界面的聊天控制器，供调用方修改聊天状态或添加消息。
pub(crate) fn GetGlobalChatControl(ui: &mut GameUi) -> &mut crate::game_ui::CNRDChatting {
    &mut ui.chatting
}
/// A1289 显示或隐藏聊天操作区。隐藏时关闭筛选菜单，保留已有聊天消息。
pub(crate) fn SetGlobalChattingVisible(chat: &mut crate::game_ui::CNRDChatting, visible: bool) {
    chat.visible = visible;
    if !visible {
        chat.close_filter();
    }
}
/// A1158 按字符串编号取得提示文本，在聊天区添加指定类别的系统消息。
pub(crate) fn AddMessage(
    ui: &mut GameUi,
    assets: &crate::assets::Assets,
    category: u8,
    key: i32,
) -> Result<()> {
    GetGlobalChatControl(ui).system_notice(category, assets.strings.getStr(key)?.to_owned());
    Ok(())
}
/// A1246 在聊天区添加带数量的系统消息。只将提示文本中的第一个 `%d` 替换为指定数量。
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
/// A1285 判断鼠标是否位于游戏视口内。传入经视口换算的逻辑坐标，视口外传 `None`。
pub fn IsMousePtInWindowRect(pointer: Option<[i32; 2]>) -> bool {
    pointer.is_some()
}
/// A1279 判断游戏内的鼠标指针当前是否可见，不涉及系统指针。
pub fn IsVisibleCursor(cursor: &crate::cursor::CNRDCursor) -> bool {
    cursor.visible
}
/// A1280 显示或隐藏游戏内的鼠标指针，同时影响悬停判定。
pub fn SetVisibleCursor(cursor: &mut crate::cursor::CNRDCursor, visible: bool) {
    cursor.visible = visible;
}
