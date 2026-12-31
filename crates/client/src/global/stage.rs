//! 客户端按当前会话借用本机角色和副本。角色创建前、离线及城镇场景允许空值。
use crate::{active_character::ActiveCharacter, characters::Page, dungeon::DungeonScene};

/// A1149 9E9AE0 读取本机会话角色，不按控制席寻找 APC。
pub fn getMyCharacter(active: &Option<ActiveCharacter>) -> Option<&ActiveCharacter> {
    active.as_ref()
}
/// A1310 0627 与 A1149 同址 5A2DC0。直接返回本机角色，不取房主或召唤物的父链。
pub fn GetMyMasterCharacter(active: &Option<ActiveCharacter>) -> Option<&ActiveCharacter> {
    getMyCharacter(active)
}
/// A1190 5A3250 仅在当前会话已有地下城实例时提供场景，保留进入与离房边界。
pub(crate) fn GetGlobaludpModuleStage(stage: &Option<DungeonScene>) -> Option<&DungeonScene> {
    stage.as_ref()
}
/// A1183 5A3280 合并战斗分支。项目在进入战斗视图后统一使用 Dungeon 页，决斗房间大厅仍走原界面。
pub fn IsInBattle(page: Page) -> bool {
    page == Page::Dungeon
}

/// A1305 从本版结算窗口取得当前阶段。无窗口时由场景保留空值。
pub(crate) fn GetResultState(window: &crate::dungeon::ResultWindow) -> &'static str {
    window.stage()
}
/// A1304 发牌后的领奖子阶段，由窗口继续使用原有已揭示与关闭条件。
pub(crate) fn GetRewardState(window: &crate::dungeon::ResultWindow) -> &'static str {
    window.reward_stage()
}
