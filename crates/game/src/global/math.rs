//! 角度和随机数。保留调用者原有浮点精度、控制端随机源和读取顺序。
use crate::numeric::degree_sin_cos;

/// A1220 11D9940 和 BD2E80 按整数度取正余数，查表后保留原单精度值。
pub fn CosTable(degrees: i32) -> f64 {
    degree_sin_cos(degrees).1
}
/// A1221 11D9900 和 BD2E60 与余弦共用同一张三百六十项表。
pub fn SinTable(degrees: i32) -> f64 {
    degree_sin_cos(degrees).0
}
/// A1199 7F0750、4A6AD0 先截断横向分量，方向为零时取反。
pub fn GetAngleDistanceXPos(x: i32, degrees: i32, distance: i32, right: bool) -> i32 {
    let delta = crate::numeric::truncate_i32(CosTable(degrees) * f64::from(distance));
    if right {
        x.wrapping_add(delta)
    } else {
        x.wrapping_sub(delta)
    }
}
/// A1228 5A5203 使用符号扩展和异或相减，最小负数仍保留原位模式。
pub const fn Abs(x: i32) -> i32 {
    x.wrapping_abs()
}

/// 角度换算保持原有 60 版调用点的单精度或双精度，避免在运算中间改变舍入时机。
pub trait Angle: Copy {
    /// 按 Y、X 顺序取带象限的弧度。
    fn atan2(self, x: Self) -> Self;
    /// 弧度余弦。
    fn cos(self) -> Self;
    /// 弧度正弦。
    fn sin(self) -> Self;
    /// 整数度查表以外的连续角度换算。
    fn to_radians(self) -> Self;
    /// 返回连续角度，整数截断由消费处执行。
    fn to_degrees(self) -> Self;
}
macro_rules! angle {
    ($ty:ty) => {
        impl Angle for $ty {
            /// 保留符号零与完整象限。
            fn atan2(self, x: Self) -> Self {
                self.atan2(x)
            }
            /// 同精度余弦。
            fn cos(self) -> Self {
                self.cos()
            }
            /// 同精度正弦。
            fn sin(self) -> Self {
                self.sin()
            }
            /// 同精度转弧度。
            fn to_radians(self) -> Self {
                self.to_radians()
            }
            /// 同精度转角度。
            fn to_degrees(self) -> Self {
                self.to_degrees()
            }
        }
    };
}
angle!(f32);
angle!(f64);
/// A1227 5A51F9 按 FPATAN 操作数顺序，第一参数为 Y。
pub fn Atan2<T: Angle>(y: T, x: T) -> T {
    y.atan2(x)
}
/// A1230 5A5226 输入为弧度。
pub fn Cos<T: Angle>(angle: T) -> T {
    angle.cos()
}
/// A1231 5A5236 输入为弧度。
pub fn Sin<T: Angle>(angle: T) -> T {
    angle.sin()
}
/// A1232 5A5246 使用 0157B6A0 的 π/180。
pub fn ToRadian<T: Angle>(degrees: T) -> T {
    degrees.to_radians()
}
/// A1233 5A5256 使用 01582BB0 的 180/π。
pub fn ToDegree<T: Angle>(radians: T) -> T {
    radians.to_degrees()
}

/// A1008 5A3820 整数闭区间。上下界倒置或相等时返回下界，不推进随机源。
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
/// A1007 5A3850 上界不包含在内，整数取余后再乘倍率。上界或跨度为零时不抽取。
pub fn getRandomFloat(min: i32, max: i32, scale: f32, draw: impl FnOnce() -> u32) -> f32 {
    let width = max.wrapping_sub(min);
    if max == 0 || width == 0 {
        return 0.;
    }
    let v = min.wrapping_add((draw() as i32).wrapping_rem(width));
    (f64::from(v) * f64::from(scale)) as f32
}
