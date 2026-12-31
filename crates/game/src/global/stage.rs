//! 场景查询沿用会话持有的实际副本与脚本，不缓存已退出的房间。
use crate::dungeon::DungeonEntry;
use dnf_pvf::town::dungeon::{DungeonScript, Parameter};

/// A1191 返回当前地下城实例使用的地下城脚本。
pub fn GetDungeonByStage(entry: &DungeonEntry) -> &DungeonScript {
    entry.script()
}
/// A1192 返回异界地下城的分组编号。未配置异界分组时返回 0。
pub fn IsDimensionDungeon(script: &DungeonScript) -> i32 {
    script
        .dimension_dungeon()
        .map_or(0, |(group, _)| i32::from(group))
}
/// A1194 判断地下城是否标记为远古地下城。
pub fn IsAncientDungeon(script: &DungeonScript) -> bool {
    script.parameters.iter().any(|(tag, v)| {
        tag == "[ancient dungeon]" && matches!(v, Parameter::Integer(flag) if *flag!=0)
    })
}

/// A1128 判断角色当前是否处于决斗场对战中。
pub fn isPVPMode(scene: &crate::character::runtime_regeneration::RegenerationScene) -> bool {
    scene.pvp_elapsed_ms.is_some()
}

/// A1155 返回指定能力在当前场景的换算倍率。没有倍率表时返回 1，能力列号须在 0 至 12 之间。
pub fn GetAbilityConvertRate(table: Option<&[f32; 13]>, category: usize) -> f64 {
    table.map_or(1., |values| f64::from(values[category]))
}
/// A1198 返回角色当前的场景模式编号。
pub fn GetCurrentModuleType(environment: &crate::skill::SkillModifierChain) -> i32 {
    environment.mode
}
/// A1342 判断角色当前的场景模式是否与指定编号一致。
pub fn checkModuleType(environment: &crate::skill::SkillModifierChain, expected: i32) -> bool {
    GetCurrentModuleType(environment) == expected
}
