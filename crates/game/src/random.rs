//! 原 92B830/92B8A0 的公共随机入口，区分系统时钟全局种子与对等通知中的显式种子。
use serde::{Deserialize, Serialize};

/// BD3C60、C5D24C 采用同一递推。CFDA20、CFDA40 从 EEB4D8、EEB4DC 读取乘数与加数。
pub fn next_15_bits(seed: &mut u32) -> i32 {
    *seed = seed.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
    ((*seed >> 16) & 0x7fff) as i32
}

/// 原同版本映像 +10285E8 的初始全局种子；运行时抽取前再叠加 timeGetTime。
pub const INITIAL_GLOBAL_RANDOM_SEED: u32 = 87_654_321;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct SeededRandom {
    pub seed: u32,
}

/// 93F9D0 按调用点编号从房间基准独立取值。零除数返回完整值，局部种子不写回房间。
pub fn room_random(room_seed: u32, index: u32, modulus: u32) -> u32 {
    let seed = room_seed.wrapping_add(index.wrapping_mul(10));
    let value = SeededRandom { seed }.next_value();
    value.checked_rem(modulus).unwrap_or(value)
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

/// BC7430 以单精度保存速度及加速度，末参数非零时减速，零时反向取样加速。
pub fn interpolate_curve(first: f32, last: f32, index: i32, count: i32, slow: bool) -> f64 {
    if index <= 0 || index >= count {
        return interpolate_range(first, last, index, count);
    }
    let (a, b, t) = if slow { (first, last, index) } else { (last, first, count - index) };
    let t = f64::from(t);
    let d = f64::from(count);
    let distance = f64::from(b) - f64::from(a);
    let speed = 2. * distance.abs() / d;
    let travel = (f64::from(speed as f32) - 0.5 * f64::from((speed / d) as f32) * t) * t;
    f64::from(a) + travel.copysign(distance)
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

/// B3B170 为天启之珠的两轴和苍龙的三轴共用。相同端点和切线直接取端点，
/// 其余使用原双精度切线，最后加半再向零截断，负坐标不使用 round。
pub(crate) fn hermite_axis(t: f64, p: i32, q: i32, m: f64, n: f64) -> i32 {
    if p == q && m == n {
        return p;
    }
    let square = t * t;
    let cube = square * t;
    ((cube - 2. * square + t) * m
        + (2. * cube - 3. * square + 1.) * f64::from(p)
        + (3. - 2. * t) * t * t * f64::from(q)
        + (cube - square) * n
        + 0.5) as i32
}
