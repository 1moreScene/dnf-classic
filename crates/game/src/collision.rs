//! 原 4FA010 → AD6440 的 ANI 三维框判定；公共命中链与所有职业共用。
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct CollisionBox {
    pub origin: [f32; 3],
    pub size: [f32; 3],
}
impl CollisionBox {
    /// 4FF050、4FF080、4FF0B0 将半宽存回单精度，再加起点并向零截断。
    pub fn center(&self) -> [i32; 3] {
        use crate::global::attack::{GetCenterXPos, GetCenterZPos};
        [
            GetCenterXPos(self),
            self.axis_center(1),
            GetCenterZPos(self),
        ]
    }
    /// 三轴共用单精度半宽与向零截断，不混用接触框的起点和中心。
    pub(crate) fn axis_center(&self, axis: usize) -> i32 {
        crate::numeric::truncate_i32(
            f64::from(self.origin[axis]) + f64::from(self.size[axis] * 0.5)
        )
    }
    /// 6BE920 将即时命中的六个浮点分量向零截断，再各取低十六位。
    pub(crate) fn temporary_contact(self) -> [i16; 6] {
        let [x, y, z] = self.origin;
        let [w, d, h] = self.size;
        [x, y, z, w, d, h].map(|v| crate::numeric::truncate_i32(f64::from(v)) as i16)
    }
    /// ANI 六整数依次为起点三轴、尺寸三轴；转为原浮点存储精度。
    pub fn from_bounds(bounds: [i32; 6]) -> Self {
        Self {
            origin: [bounds[0] as f32, bounds[1] as f32, bounds[2] as f32],
            size: [bounds[3] as f32, bounds[4] as f32, bounds[5] as f32],
        }
    }
    /// 原 4FA010：左向先把局部 X 变为 -X-宽，再逐轴加对象世界整数位置。
    pub fn in_world(mut self, position: [i32; 3], facing_right: bool) -> Self {
        if !facing_right {
            self.origin[0] = -self.origin[0] - crate::global::attack::GetBoundingBoxXSize(&self);
        }
        for (origin, coordinate) in self.origin.iter_mut().zip(position) {
            *origin += coordinate as f32;
        }
        self
    }
    /// 原 AD6440：任意零尺寸排除，边界接触仍命中；交集允许零厚度。
    pub fn intersection(self, other: Self) -> Option<Self> {
        if self
            .size
            .into_iter()
            .chain(other.size)
            .any(|size| size == 0.0 || !size.is_finite())
            || self
                .origin
                .into_iter()
                .chain(other.origin)
                .any(|origin| !origin.is_finite())
        {
            return None;
        }
        let mut result = Self {
            origin: [0.0; 3],
            size: [0.0; 3],
        };
        for axis in 0..3 {
            let end = self.origin[axis] + self.size[axis];
            let other_end = other.origin[axis] + other.size[axis];
            if other.origin[axis] > end || self.origin[axis] > other_end {
                return None;
            }
            result.origin[axis] = self.origin[axis].max(other.origin[axis]);
            result.size[axis] = end.min(other_end) - result.origin[axis];
        }
        Some(result)
    }
}

/// 原 4FA010 的声明顺序首个相交框；动作当前帧与命中共享，不能取所有帧的合并范围。
pub fn intersect_animation_boxes(
    attack: &[[i32; 6]],
    attacker_position: [i32; 3],
    attacker_facing_right: bool,
    damage: &[[i32; 6]],
    target_position: [i32; 3],
    target_facing_right: bool,
) -> Option<CollisionBox> {
    for bounds in attack {
        let attack_box =
            CollisionBox::from_bounds(*bounds).in_world(attacker_position, attacker_facing_right);
        for bounds in damage {
            let damage_box =
                CollisionBox::from_bounds(*bounds).in_world(target_position, target_facing_right);
            if let Some(intersection) = attack_box.intersection(damage_box) {
                return Some(intersection);
            }
        }
    }
    None
}
