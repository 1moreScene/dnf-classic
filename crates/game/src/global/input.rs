//! 物理按键、逻辑历史和指令锁存是三个独立的输入阶段。
use crate::{
    command::{CNCommandChecker, KeyCommand},
    input::KeyboardState,
};

/// A1144 判断一条已启用的指令是否在本次输入中触发。
pub fn IsEnterCommand(command: &KeyCommand) -> bool {
    command.matched()
}

/// A1145 判断指定逻辑键是否按住。`once` 为真时只在刚按下的这一帧返回真。
pub fn IsDownKey(checker: &CNCommandChecker, key: i32, once: bool) -> bool {
    checker.key_down(key, once)
}

/// A1336 判断指定物理键是否按住，持续按住期间每帧都返回真。
pub fn IsKey(keyboard: &KeyboardState, key: i32) -> bool {
    keyboard.down(key)
}

/// A1337 判断指定物理键是否在本帧刚按下，持续按住不会重复触发。
pub fn IsKeyDown(keyboard: &KeyboardState, key: i32) -> bool {
    keyboard.down_once(key)
}

/// A1338 判断指定逻辑键是否在本帧刚松开。没有该键的输入记录时返回假。
pub fn IsKeyUp(checker: &CNCommandChecker, key: i32) -> bool {
    checker.key_up(key, true)
}

/// A1146 启用或禁用指定指令，保留已记录的触发状态。
pub fn SetKeyxEnable(command: &mut KeyCommand, enabled: bool) {
    command.enabled = enabled;
}

/// A1147 查询指定指令是否已启用，不判断本次输入是否匹配。
pub fn GetKeyxEnable(command: &KeyCommand) -> bool {
    command.enabled
}

/// A1167 统一允许或禁止角色使用已登记的技能指令，不影响基本动作指令。
pub fn SetAllCommandEnable(
    context: &mut crate::character::skill_availability::SkillAvailabilityContext<'_>,
    enabled: bool,
) -> anyhow::Result<()> {
    use crate::character::skill_availability::SkillAvailabilityAccess;
    for index in context.entries.iter().flatten() {
        context.set_skill_enabled(*index, enabled)?;
    }
    Ok(())
}

/// A1314 为当前模式注册技能的按键指令，返回该技能与指令检查器之间的绑定关系。
pub fn ApplySkillCommand(
    document: &dnf_pvf::skill::SkillDocument,
    mode: usize,
    keys: &std::collections::BTreeMap<String, i32>,
    checker: &mut CNCommandChecker,
) -> anyhow::Result<crate::skill::commands::SkillCommandBindings> {
    crate::skill::commands::SkillCommandBindings::from_document(document, mode, keys, checker)
}
