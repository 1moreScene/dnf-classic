//! DungeonWorldState.RoomSeed 与 AppendEventMonsters 使用的 System.Random(int)。
//! 仅用于参考服按通知 29 种子选房和摆放的抽取。客户端按 EXE 计算的随机数另有入口。

/// DungeonWorldState.cs:96…104 在非负 Int32 范围抽取，再清除 0x40000 位。
pub(in crate::dungeon) fn fresh_seed() -> u32 {
    rand::random::<u32>() & (i32::MAX as u32 & !0x40000)
}

/// .NET 10 System.Private.CoreLib 的 CompatPrng 使用 1…55 的索引和两根游标。
pub(super) struct RoomRandom {
    values: [i32; 56],
    next: usize,
    other: usize,
}

/// 初始化和取样均按 IL 的有符号 32 位减法溢出，再对负数加 Int32.MaxValue。
fn subtract(left: i32, right: i32) -> i32 {
    let value = left.wrapping_sub(right);
    if value < 0 { value + i32::MAX } else { value }
}

impl RoomRandom {
    /// CompatPrng.Initialize 06001C9D。RoomSeed 已保证非负，不需要处理负的构造参数。
    pub(super) fn new(seed: u32) -> Self {
        debug_assert!(seed <= i32::MAX as u32);
        let mut values = [0; 56];
        let mut previous = 161_803_398 - seed as i32;
        values[55] = previous;
        let mut current = 1;
        for i in 1..55 {
            values[(21 * i) % 55] = current;
            (previous, current) = (current, subtract(previous, current));
        }
        for _ in 0..4 {
            for i in 1..=55 {
                values[i] = subtract(values[i], values[1 + (i + 30) % 55]);
            }
        }
        Self {
            values,
            next: 0,
            other: 21,
        }
    }

    /// 06001CA0 → 06001C9E → 06001C84 先抽整数，再用双精度缩放到给定比特宽度。
    fn bits(&mut self, width: u32) -> u64 {
        self.next = self.next % 55 + 1;
        self.other = self.other % 55 + 1;
        let value = subtract(self.values[self.next], self.values[self.other]);
        let sample = if value == i32::MAX { value - 1 } else { value };
        self.values[self.next] = sample;
        let ratio = f64::from(sample) * (1.0 / f64::from(i32::MAX));
        (ratio * f64::from(1u32 << width)) as u64
    }

    /// DungeonRandom 的闭区间 [0,n−1] 调 NextInt64(0,n)。06001C88、06001C89
    /// 依次拼入低 22、中 22、高 20 位，再取最高所需位，超出上界时重抽。
    pub(super) fn below(&mut self, n: u32) -> u32 {
        debug_assert_ne!(n, 0);
        if n <= 1 {
            return 0;
        }
        let width = u32::BITS - (n - 1).leading_zeros();
        loop {
            let sample = self.bits(22) | self.bits(22) << 22 | self.bits(20) << 44;
            let value = (sample >> (64 - width)) as u32;
            if value < n {
                return value;
            }
        }
    }
}

/// 对照本机 .NET 10.0.15 的 Random(seed).NextInt64(0,n)，覆盖大种子、拒绝重抽与单一候选。
#[test]
fn bloodhell_room_random() {
    let limits = [
        10000,
        300,
        16,
        10000,
        300,
        16,
        8,
        1,
        9,
        11,
        i32::MAX as u32,
        u32::MAX,
    ];
    for (seed, expected) in [
        (
            0,
            [9156, 239, 15, 534, 41, 4, 6, 0, 5, 7, 880624069, 2095806954],
        ),
        (
            1,
            [
                7651, 221, 1, 4063, 195, 12, 7, 0, 8, 6, 1015491947, 2260235687,
            ],
        ),
        (
            161803399,
            [7986, 30, 9, 5665, 30, 7, 4, 0, 6, 4, 1904338106, 683494582],
        ),
        (
            2147221503,
            [
                4263, 252, 6, 9132, 54, 11, 7, 0, 2, 10, 1503980532, 2339765288,
            ],
        ),
    ] {
        let mut random = RoomRandom::new(seed);
        assert_eq!(limits.map(|n| random.below(n)), expected, "seed {seed}");
    }
}
