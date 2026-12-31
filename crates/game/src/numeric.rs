//! 原公共整数转换的返回位模式，供状态参数、移动、动画和结算共同使用。

/// BD2FA4 装入单精度三角表，BD2E60、BD2E80 对整数度数取正余数。
/// 旋转物件每帧只索引常驻表，复用投射物的角度精度和取样顺序。
pub(crate) fn degree_sin_cos(degrees: i32) -> (f64, f64) {
    static TABLE: std::sync::LazyLock<[(f32, f32); 360]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|n| {
            let (s, c) = crate::global::math::ToRadian(n as f64).sin_cos();
            (s as f32, c as f32)
        })
    });
    let (s, c) = TABLE[degrees.rem_euclid(360) as usize];
    (f64::from(s), f64::from(c))
}

/// 原 C5C294 先向零截断为有符号 64 位，再由调用者使用 EAX 的低 32 位。
/// x87 无效整数转换写回 i64::MIN，其低 32 位为零；不能用 Rust 饱和 i32 转换代替。
pub fn truncate_i32(value: f64) -> i32 {
    if value.is_finite() && value >= i64::MIN as f64 && value < -(i64::MIN as f64) {
        value.trunc() as i64 as i32
    } else {
        0
    }
}
