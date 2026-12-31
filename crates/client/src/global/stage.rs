//! 客户端按当前会话借用本机角色和副本。角色创建前、离线及城镇场景允许空值。
use crate::{active_character::ActiveCharacter, characters::Page, dungeon::DungeonScene};

/// A1149 返回当前会话的本机玩家角色。尚未选择角色时返回 `None`。
pub fn getMyCharacter(active: &Option<ActiveCharacter>) -> Option<&ActiveCharacter> {
    active.as_ref()
}
/// A1310 返回本机玩家角色，与 `getMyCharacter` 相同。尚无本机角色时返回 `None`。
pub fn GetMyMasterCharacter(active: &Option<ActiveCharacter>) -> Option<&ActiveCharacter> {
    getMyCharacter(active)
}
/// A1190 返回当前会话中的地下城场景。尚未进入或已经离开时返回 `None`。
pub(crate) fn GetGlobaludpModuleStage(stage: &Option<DungeonScene>) -> Option<&DungeonScene> {
    stage.as_ref()
}
/// A1183 判断当前界面是否为战斗画面。决斗场大厅不计入战斗。
pub fn IsInBattle(page: Page) -> bool {
    page == Page::Dungeon
}

/// A1305 返回通关结算窗口当前所处的阶段名称，进入发牌流程后返回具体领奖阶段。
pub(crate) fn GetResultState(window: &crate::dungeon::ResultWindow) -> &'static str {
    window.stage()
}
/// A1304 返回本机玩家当前的领奖阶段，区分发牌、等待翻牌、已翻牌和领奖结束。
pub(crate) fn GetRewardState(window: &crate::dungeon::ResultWindow) -> &'static str {
    window.reward_stage()
}
