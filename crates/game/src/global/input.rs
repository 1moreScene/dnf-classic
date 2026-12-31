//! 物理按键、逻辑历史和指令锁存是三个独立的输入阶段。
use crate::{
    command::{CNCommandChecker, KeyCommand},
    input::KeyboardState,
};

/// A1144 B472E0 只识别本次触发。优惠位仍由技能指令匹配器提交。
pub fn IsEnterCommand(command: &KeyCommand) -> bool {
    command.matched()
}

/// A1145 B46720 按逻辑键倒查历史，可要求本帧改变。
pub fn IsDownKey(checker: &CNCommandChecker, key: i32, once: bool) -> bool {
    checker.key_down(key, once)
}

/// A1336 BCE810 使用设备内部键号，组合键及扩展设备仍由绑定层处理。
pub fn IsKey(keyboard: &KeyboardState, key: i32) -> bool {
    keyboard.down(key)
}

/// A1337 BCE7B0 只在按住沿返回真。
pub fn IsKeyDown(keyboard: &KeyboardState, key: i32) -> bool {
    keyboard.down_once(key)
}

/// A1338 B46850 只查询已有逻辑键的本帧松开沿。
pub fn IsKeyUp(checker: &CNCommandChecker, key: i32) -> bool {
    checker.key_up(key, true)
}

/// A1146 4DC87D 仅更新指令记录的允许位，保留锁存。
pub fn SetKeyxEnable(command: &mut KeyCommand, enabled: bool) {
    command.enabled = enabled;
}

/// A1147 B4699A 读取实际指令，查询不会触发技能或修改优惠。
pub fn GetKeyxEnable(command: &KeyCommand) -> bool {
    command.enabled
}

/// A1167 56ABE0 按管理器的原顺序更新技能指令，基本指令仍由 4DC850 独立处理。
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

/// A1314 4E8140 角色重建时逐项注册当前模式的技能指令，沿用公共检查器的排序和按键历史。
pub fn ApplySkillCommand(
    document: &dnf_pvf::skill::SkillDocument,
    mode: usize,
    keys: &std::collections::BTreeMap<String, i32>,
    checker: &mut CNCommandChecker,
) -> anyhow::Result<crate::skill::commands::SkillCommandBindings> {
    crate::skill::commands::SkillCommandBindings::from_document(document, mode, keys, checker)
}
