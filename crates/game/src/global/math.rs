//! 角度和随机数。保留调用者原有浮点精度、控制端随机源和读取顺序。
use crate::numeric::degree_sin_cos;

/// A1220 计算余弦值，输入为整数度数。
pub fn CosTable(degrees: i32) -> f64 {
    degree_sin_cos(degrees).1
}
/// A1221 计算正弦值，输入为整数度数。
pub fn SinTable(degrees: i32) -> f64 {
    degree_sin_cos(degrees).0
}
/// A1199 返回从给定 X 坐标沿指定角度和距离移动后的横坐标。角度以度为单位，朝左时水平偏移反向。
pub fn GetAngleDistanceXPos(x: i32, degrees: i32, distance: i32, right: bool) -> i32 {
    let delta = crate::numeric::truncate_i32(CosTable(degrees) * f64::from(distance));
    if right {
        x.wrapping_add(delta)
    } else {
        x.wrapping_sub(delta)
    }
}
/// A1228 返回整数的绝对值。`i32::MIN` 没有可表示的正值，原样返回。
pub const fn Abs(x: i32) -> i32 {
    x.wrapping_abs()
}

/// 为单精度和双精度角度提供三角函数和单位换算，返回值与输入精度相同。
pub trait Angle: Copy {
    /// 以自身为 Y 分量，返回向量相对 X 轴正方向的有符号角度（弧度）。
    fn atan2(self, x: Self) -> Self;
    /// 弧度余弦。
    fn cos(self) -> Self;
    /// 弧度正弦。
    fn sin(self) -> Self;
    /// 将度数转换为弧度。
    fn to_radians(self) -> Self;
    /// 将弧度转换为度数。
    fn to_degrees(self) -> Self;
}
macro_rules! angle {
    ($ty:ty) => {
        impl Angle for $ty {
            /// 返回向量 `(x, self)` 的方向角（弧度）。
            fn atan2(self, x: Self) -> Self {
                self.atan2(x)
            }
            /// 返回给定弧度角的余弦值。
            fn cos(self) -> Self {
                self.cos()
            }
            /// 返回给定弧度角的正弦值。
            fn sin(self) -> Self {
                self.sin()
            }
            /// 将度数转换为弧度。
            fn to_radians(self) -> Self {
                self.to_radians()
            }
            /// 将弧度转换为度数。
            fn to_degrees(self) -> Self {
                self.to_degrees()
            }
        }
    };
}
angle!(f32);
angle!(f64);
/// A1227 返回向量 `(x, y)` 相对 X 轴正方向的有符号角度（弧度）。调用时先传 Y，再传 X。
pub fn Atan2<T: Angle>(y: T, x: T) -> T {
    y.atan2(x)
}
/// A1230 返回给定弧度角的余弦值。
pub fn Cos<T: Angle>(angle: T) -> T {
    angle.cos()
}
/// A1231 返回给定弧度角的正弦值。
pub fn Sin<T: Angle>(angle: T) -> T {
    angle.sin()
}
/// A1232 将度数转换为弧度。
pub fn ToRadian<T: Angle>(degrees: T) -> T {
    degrees.to_radians()
}
/// A1233 将弧度转换为度数。
pub fn ToDegree<T: Angle>(radians: T) -> T {
    radians.to_degrees()
}

/// A1008 在包含两端的整数范围内随机取值。上界不大于下界时直接返回下界，不消耗随机数。
pub fn getRandom(min: i32, max: i32, draw: impl FnOnce() -> u32) -> i32 {
    if max <= min {
        return min;
    }
    let width = max.wrapping_sub(min).wrapping_add(1);
    if width == 0 {
        return min;
    }
    min.wrapping_add((draw() as i32).wrapping_rem(width))
}
/// A1007 从含下界、不含上界的整数范围随机取值，返回乘以 `scale` 后的浮点数。上界为零或两端相等时直接返回 0。
pub fn getRandomFloat(min: i32, max: i32, scale: f32, draw: impl FnOnce() -> u32) -> f32 {
    let width = max.wrapping_sub(min);
    if max == 0 || width == 0 {
        return 0.;
    }
    let v = min.wrapping_add((draw() as i32).wrapping_rem(width));
    (f64::from(v) * f64::from(scale)) as f32
}
