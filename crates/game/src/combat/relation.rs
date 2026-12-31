//! 原 4FB700 的敌我基础关系，附加效果通过统一消费者修改同一个结果。
use super::target_kind::ObjectFlags;
use serde::{Deserialize, Serialize};

/// 原附加效果 +68 的有效性与 +4C 的敌我修改接口；具体效果由各自模块实现。
pub trait RelationAppendage {
    /// 原 +68 非零才参与本次修改。
    fn is_active(&self) -> bool;
    /// 原 +4C 接收同一结果地址与原目标，后续效果可以覆盖之前的结果。
    fn modify_enemy_relation(&mut self, target: u32, enemy: &mut bool);
}

/// 原 4FF2C0 按当前容器的初始顺序处理非空、活动对象；不按效果种类排序或提前短路。
pub fn apply_enemy_relation_appendages<T: RelationAppendage>(
    appendages: &mut [Option<T>],
    target: u32,
    enemy: &mut bool,
) {
    for appendage in appendages {
        if let Some(appendage) = appendage
            && appendage.is_active()
        {
            appendage.modify_enemy_relation(target, enemy);
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct EnemyRelationContext {
    pub target_present: bool,
    pub attribute_source_present: bool,
    pub attribute_source_is_target: bool,
    /// 原属性来源 +434(15)，15 为该版本 confuse 状态。
    pub attribute_source_confused: bool,
    pub target_flags: u32,
    pub mode: i32,
    pub attacker_character_present: bool,
    pub target_character_present: bool,
    /// 原模式 6 的 4DB170 返回位；尚未确认完整游戏术语，不命名成队伍或技能开关。
    pub mode6_relation_flag: bool,
    pub attacker_team: i32,
    pub target_team: i32,
}
impl EnemyRelationContext {
    /// 4FB722 的施法者是角色或 APC。4DB170 读取角色 +2F18，普通副本未收到模式 6 的切换。
    pub fn character(mode: i32, attacker_team: i32, target_team: i32, confused: bool, same: bool, character: bool) -> bool {
        Self {
            target_present: true, attribute_source_present: true, attribute_source_is_target: same,
            attribute_source_confused: confused, target_flags: if character { ObjectFlags::CHARACTER.0 } else { 0 },
            mode, attacker_character_present: true, target_character_present: character,
            mode6_relation_flag: false, attacker_team, target_team,
        }.is_enemy(|_| {})
    }
    /// 4FB722..4FB756 普通地下城的活动对象关系。只有不同于来源的非角色目标受混乱影响。
    pub fn dungeon(attacker_team: i32, target_team: i32, confused: bool, same: bool, target_flags: u32) -> bool {
        Self {
            target_present: true, attribute_source_present: true, attribute_source_is_target: same,
            attribute_source_confused: confused, target_flags, mode: 0,
            attacker_character_present: false, target_character_present: ObjectFlags(target_flags).isObjectType(ObjectFlags::CHARACTER),
            mode6_relation_flag: false, attacker_team, target_team,
        }.is_enemy(|_| {})
    }

    /// 原 4FB700 → 属性来源 +3E8 取容器 → 4FF2C0 消费活动附加效果；getter 本身不修改结果。
    pub fn is_enemy(self, apply_appendages: impl FnOnce(&mut bool)) -> bool {
        if !self.target_present {
            return false;
        }
        let mut enemy = if self.attribute_source_present
            && !self.attribute_source_is_target
            && self.attribute_source_confused
            && !ObjectFlags(self.target_flags).isObjectType(ObjectFlags::CHARACTER)
        {
            true
        } else if self.mode == 6
            && self.attacker_character_present
            && self.target_character_present
            && !self.mode6_relation_flag
        {
            false
        } else {
            self.attacker_team != self.target_team
        };
        if self.attribute_source_present {
            apply_appendages(&mut enemy);
        }
        enemy
    }
}

/// 4FCA19…4FCA8B 在敌我判定之后排除非战斗队伍，矩形包含边界，不比较高度。
pub(crate) fn in_enemy_rectangle(
    [x, y, _]: [i32; 3],
    [tx, ty, _]: [i32; 3],
    team: Option<i32>,
    [width, depth]: [i32; 2],
) -> bool {
    !matches!(team, Some(200..=204))
        && i64::from(x.abs_diff(tx)) <= i64::from(width)
        && i64::from(y.abs_diff(ty)) <= i64::from(depth)
}
