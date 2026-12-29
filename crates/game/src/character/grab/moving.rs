//! 5D49D0 保存相对位置，5D4820 在状态九逐轴更新。目标本身的脚点决定可通过的位置。
use crate::character::pull::translate;
use crate::world::{CNRDMap, CollisionFootprint};

/// 同一帧的受体通行资料在运动抓取之间共享。
pub(crate) type HoldFoot = ([u16; 2], CollisionFootprint, i32);

pub(crate) struct MovingHold {
    pub(crate) origin: [i32; 3],
    pub(crate) position: [i32; 3],
    offset: [i32; 2],
    foot: Option<(CollisionFootprint, i32)>,
}

impl MovingHold {
    /// 5D49F5 仅缓存 X、Y 两轴的相对偏移。Z 始终跟随受体本身。
    pub(crate) fn new(origin: [i32; 3], source: [i32; 3]) -> Self {
        Self {
            origin,
            position: origin,
            offset: std::array::from_fn(|i| origin[i] - source[i]),
            foot: None,
        }
    }

    /// 4F81E0 使用受体自己的足迹和浮空阈值，不以发射物的碰撞框替换。
    pub(crate) fn bind(&mut self, foot: CollisionFootprint, floating: i32) {
        self.foot = Some((foot, floating));
    }

    /// 5D4890、5D4940 两轮 4F8320。第一轮仅在可到达处与来源的间隔小于缓存偏移时收拢，第二轮验证跟随后的位置。
    pub(crate) fn advance(&mut self, map: Option<&CNRDMap>, source: [i32; 3]) -> bool {
        let position = self.foot.map_or(self.position, |(foot, _)| foot.position);
        self.position = position;
        let reach = |from: [i32; 3], axis: usize, to: i32| {
            let (Some(map), Some((mut foot, height))) = (map, self.foot) else {
                return to;
            };
            foot.position = from;
            let mut delta = [0; 2];
            delta[axis] = to - from[axis];
            translate(map, foot, height, delta, &[], &Default::default())[axis]
        };
        for axis in 0..2 {
            if self.offset[axis] == 0 {
                continue;
            }
            let value = reach(self.position, axis, source[axis]);
            if source[axis].abs_diff(value) < self.offset[axis].unsigned_abs() {
                self.position[axis] = value;
                self.offset[axis] = value - source[axis];
            }
        }
        let mut blocked = false;
        for axis in 0..2 {
            let goal = source[axis] + self.offset[axis];
            self.position[axis] = reach(self.position, axis, goal);
            blocked |= self.position[axis] != goal;
        }
        blocked
    }
}
