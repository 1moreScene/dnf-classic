//! 角色 +F8 的镜头目标在地图边界限制之前计算，保持世界坐标与角色物理位置独立。
use crate::global::motion::GetUniformVelocity;
pub(super) struct Return {
    origin: [i32; 3],
    start: i32,
    duration: i32,
}

impl Return {
    /// 4DB890 保存三个坐标、对象时间及回归时长。
    pub(super) fn new(origin: [i32; 3], start: i32, duration: i32) -> Self {
        Self {
            origin,
            start,
            duration,
        }
    }

    /// 4DB760 每次使用当前角色位置作为终点，三轴 BC7400 各自截断。
    pub(super) fn position(&self, body: [i32; 3], now: i32) -> [i32; 3] {
        let elapsed = now.wrapping_sub(self.start);
        if elapsed >= self.duration {
            return body;
        }
        std::array::from_fn(|axis| {
            GetUniformVelocity(
                self.origin[axis] as f32,
                body[axis] as f32,
                elapsed,
                self.duration)
        })
    }
}

#[cfg(test)]
include!("camera_test.rs");
