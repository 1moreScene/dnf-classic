//! 原 92B830/92B8A0 的公共随机入口，区分系统时钟全局种子与对等通知中的显式种子。
use serde::{Deserialize, Serialize};

/// 原同版本映像 +10285E8 的初始全局种子；运行时抽取前再叠加 timeGetTime。
pub const INITIAL_GLOBAL_RANDOM_SEED: u32 = 87_654_321;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct SeededRandom {
    pub seed: u32,
}
impl SeededRandom {
    /// 原每次抽取推进三次 32 位状态，再组合 11/10/10 位，不能用平台 rand 或单次 LCG 替换。
    pub fn next_value(&mut self) -> u32 {
        let first = self.seed.wrapping_mul(0x41c64e6d).wrapping_add(0x3039);
        let second = first.wrapping_mul(0x41c64e6d).wrapping_add(0x3039);
        self.seed = second.wrapping_mul(0x41c64e6d).wrapping_add(0x3039);
        ((self.seed >> 16) & 0x3ff)
            ^ ((((second >> 16) & 0x3ff) ^ (((first >> 16) & 0x7ff) << 10)) << 10)
    }
}

/// 原 92B8A0 的空种子指针直接返回零；不改为 92B830 的系统时钟种子分支。
pub fn next_random(random: Option<&mut SeededRandom>) -> u32 {
    random.map_or(0, SeededRandom::next_value)
}

/// 原 92B830：显式种子不读时钟；空指针先向共享全局状态加时钟，再执行同一三步序列。
pub fn next_time_random(
    explicit: Option<&mut SeededRandom>,
    global: &mut SeededRandom,
    clock: &mut impl FnMut() -> u32,
) -> u32 {
    if let Some(random) = explicit {
        return random.next_value();
    }
    global.seed = global.seed.wrapping_add(clock());
    global.next_value()
}

/// 原 92AF70 的有限分段插值，端点首先以 f32 读入，运算按原 53 位 x87 精度执行。
pub fn interpolate_range(first: f32, last: f32, index: i32, count: i32) -> f64 {
    if count <= index {
        f64::from(last)
    } else if index < 1 {
        f64::from(first)
    } else {
        (f64::from(last) - f64::from(first)) * f64::from(index) / f64::from(count)
            + f64::from(first)
    }
}
