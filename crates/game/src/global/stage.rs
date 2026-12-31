//! 场景查询沿用会话持有的实际副本与脚本，不缓存已退出的房间。
use crate::dungeon::DungeonEntry;
use dnf_pvf::town::dungeon::{DungeonScript, Parameter};

/// A1191 5A339A 从已选择的副本实例借用其声明。
pub fn GetDungeonByStage(entry: &DungeonEntry) -> &DungeonScript {
    entry.script()
}
/// A1192 5A33DA 返回异界的分组号。每日次数仍由同一声明的第二列和频道记录决定。
pub fn IsDimensionDungeon(script: &DungeonScript) -> i32 {
    script
        .dimension_dungeon()
        .map_or(0, |(group, _)| i32::from(group))
}
/// A1194 5A33BA 读取远古副本标记。沿用本版地狱派对进度与虚弱判定的非零语义。
pub fn IsAncientDungeon(script: &DungeonScript) -> bool {
    script.parameters.iter().any(|(tag, v)| {
        tag == "[ancient dungeon]" && matches!(v, Parameter::Integer(flag) if *flag!=0)
    })
}

/// A1128 5A3EC0 只读取现有决斗场上下文。未创建比赛时钟的角色按本版普通场景处理。
pub fn isPVPMode(scene: &crate::character::runtime_regeneration::RegenerationScene) -> bool {
    scene.pvp_elapsed_ms.is_some()
}

/// A1155 75BF50、44ABC0 在已按攻守方登记等级选中的场景倍率表上取列，无场景配置时取一。
pub fn GetAbilityConvertRate(table: Option<&[f32; 13]>, category: usize) -> f64 {
    table.map_or(1., |values| f64::from(values[category]))
}
/// A1198 441A70 读取角色共用的当前场景模式。活动编号、频道和窗口页另有来源。
pub fn GetCurrentModuleType(environment: &crate::skill::SkillModifierChain) -> i32 {
    environment.mode
}
/// A1342 75C090 的具体模式相等分支。这里只接收 60 版已有的具体场景编号，不引入后期 12h 至 14h 分组。
pub fn checkModuleType(environment: &crate::skill::SkillModifierChain, expected: i32) -> bool {
    GetCurrentModuleType(environment) == expected
}
