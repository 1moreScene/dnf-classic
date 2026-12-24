//! 由 tools/monster_getup_evidence.py 执行 7C22C0 并读取 +5F4 生成。

/// 500A60、86EAB0 的资格门；其他覆盖方法不能按普通领主回调兼容。
#[rustfmt::skip]
pub(super) fn enabled(index: u16, role: u8) -> bool {
    match index {
        71 | 50007 | 55023 => false, // 7FDD70
        3001 => false, // 806D30
        200 | 201 | 202 | 906 | 3015 | 10004 | 41004 | 42002 | 42003 | 43003 | 50095 | 55014 => false, // 81C290
        15 => false, // 845AD0
        9 | 43001 | 55022 => false, // 851E90
        5002 => false, // 854710
        1013 | 55010 => false, // 861840
        1014 => false, // 863790
        50089 => false, // 8638D0
        1017 | 50086 => false, // 86CE80
        1050 | 1051 | 1052 | 1053 | 61425 | 61426 | 61427 | 61428 => true, // 86EAB0
        1072 | 55012 => false, // 87D930
        _ => crate::combat::is_boss(role), // 500A60；编号先由 monster.lst 校验。
    }
}
