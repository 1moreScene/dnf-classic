//! CNSwordman 77D060 的防御覆盖；防御百分比及霸体仍消费公共附加效果查询结果。
use crate::combat::defense_response::DefenseResponse;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub struct SwordmanDefense {
    /// 原 +3770/+376C：前置受击钩子可安装本次防御及剩余伤害百分比。
    pub guard_damage_percent: Option<i32>,
    /// 原 +37AC 和 +3854 是两个独立的霸体门。
    pub super_armor: [bool; 2],
}
impl SwordmanDefense {
    /// 原 77D060，公共类型三优先；防御覆盖取较小百分比，再检查职业霸体门。
    pub fn apply(self, mut base: DefenseResponse, native_state: i32) -> DefenseResponse {
        if base.kind == 3 {
            return base;
        }
        if let Some(percent) = self.guard_damage_percent {
            base.damage_percent = base.damage_percent.min(percent);
            base.kind = 2;
        } else if self.super_armor.into_iter().any(|v| v) || native_state == 0x15 {
            base.kind = 1;
        }
        base
    }
    /// 原 77D030 在受击后回调先复位四个职业字段，再调用公共 4DAB50。
    pub fn finish_hit(&mut self) {
        self.guard_damage_percent = None;
        self.super_armor = [false; 2];
    }
}
