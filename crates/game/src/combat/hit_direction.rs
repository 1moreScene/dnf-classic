//! 原 4F8B90 命中方向与 4F9880 背击判定；伤害、闪避及受击位移共用。
use super::target_kind::ObjectFlags;
use crate::global::motion::GetOppositeDirection;
use crate::{attack::AttackInfo, character::movement::MovementDirection};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct HitDirectionContext {
    /// 原攻击本体 +3C4，来自已安装 ATK 的 [hit direction]，不是 [attack direction]。
    pub hit_direction: i32,
    pub attacker_flags: u32,
    pub attacker_x: i32,
    pub target_x: i32,
    pub attacker_facing: MovementDirection,
    /// 原 +354 返回的水平运动整数，由实际物理消费者提供。
    pub attacker_horizontal_motion: i32,
}
impl HitDirectionContext {
    /// 原五类方向；非角色自动分支先看近距离水平运动，整数差值与绝对值保留 i32 回绕。
    pub fn direction(self) -> MovementDirection {
        let from_bool = |right| {
            if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            }
        };
        match self.hit_direction {
            2 => self.attacker_facing,
            3 if self.attacker_x != self.target_x => from_bool(self.target_x <= self.attacker_x),
            4 => {
                if self.attacker_x == self.target_x {
                    self.attacker_facing
                } else {
                    from_bool(self.attacker_x < self.target_x)
                }
            }
            0 => {
                if !ObjectFlags(self.attacker_flags).isObjectType(ObjectFlags::ACTIVE)
                    && self.attacker_horizontal_motion != 0
                    && crate::global::math::Abs(self.target_x.wrapping_sub(self.attacker_x)) < 150
                {
                    return from_bool(self.attacker_horizontal_motion < 1);
                }
                if self.attacker_x == self.target_x {
                    GetOppositeDirection(self.attacker_facing)
                } else {
                    from_bool(self.target_x <= self.attacker_x)
                }
            }
            _ => GetOppositeDirection(self.attacker_facing),
        }
    }
    /// 原背击仅在武器伤害应用、正基础伤害或正绝对伤害至少一个成立时比较方向；加成列不替代。
    pub fn is_back_attack(self, attack: &AttackInfo, target_facing: MovementDirection) -> bool {
        Self::back_attack(attack, self.direction(), target_facing)
    }
    /// 4F9880 在命中方向已由角色或被动对象解析时复用同一判据。
    pub fn back_attack(
        attack: &AttackInfo,
        direction: MovementDirection,
        target_facing: MovementDirection,
    ) -> bool {
        (attack.weapon_damage_apply || attack.damage > 0.0 || attack.absolute_damage > 0)
            && direction != target_facing
    }
}
