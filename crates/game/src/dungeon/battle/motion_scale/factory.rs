//! tools/monster_motion_scale.py 从原工厂和初始化调用生成。
use super::Source::{self, *};

/// 保留派生构造继承的入口和最终虚表覆盖。
#[rustfmt::skip]
pub(super) fn source(index: u16) -> Option<Source> {
    match index {
        11 | 16 => Some(DefaultPercent(0, f32::from_bits(0x3f4ccccd))), // 83DA60
        12 | 908 => Some(Fixed(f32::from_bits(0x3fc66666))), // 83EFF0
        13 | 10001 | 50002 => Some(Fixed(f32::from_bits(0x3f733333))), // 83E6E0
        14 => Some(Fixed(f32::from_bits(0x3f4ccccd))), // 8422D0
        17 => Some(Percent(13)), // 844A70
        53 => Some(Fixed(f32::from_bits(0x3fc00000))), // 8035D0
        251 => Some(Fixed(f32::from_bits(0x3fc00000))), // 82E490
        900 => Some(Summon(3)), // 848FA0
        901 => Some(Summon(9)), // 80DA00
        902 => Some(Summon(10)), // 83B470
        903 | 905 | 55025 => Some(Summon(1)), // 7D4010
        904 => Some(Summon(17)), // 7F3680
        1030 => Some(Fixed(f32::from_bits(0x3fa66666))), // 869270
        1083 => Some(Health(0, 1)), // 7EB920
        1085 => Some(Percent(4)), // 7EE510
        3001 => Some(Fixed(f32::from_bits(0x3fc00000))), // 808080
        42001 => Some(Fixed(f32::from_bits(0x3f8ccccd))), // 84D0B0
        43002 => Some(Fixed(f32::from_bits(0x3f99999a))), // 84CE40
        50069 | 50507 => Some(Percent(0)), // 82AA70
        _ => None,
    }
}

/// 838A50 在父类模式检查后尾调 838860。
pub(super) fn grows(index: u16) -> bool {
    matches!(index, 50001)
}
