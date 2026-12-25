//! 由 tools/monster_getup_evidence.py 读取 7C22C0 的 +238、+5F4、+6F0 生成。
use super::Route;

/// 起身直接创建和公共概率回调可在同一状态切换中执行。
#[rustfmt::skip]
pub(super) fn route(index: u16) -> Route {
    match index {
        711 | 50064 | 50065 | 50066 | 50067 | 50068 | 60109 => Route::Knight, // 80B950
        200 | 906 | 41004 | 42002 | 50095 | 55014 => Route::Hunter, // 81BD60
        202 => Route::Master, // 81C340
        201 | 3015 | 10004 | 42003 | 43003 => Route::Alex, // 81C3D0
        50071 => Route::Captain, // 83F990
        17 => Route::MetaCow, // 843800
        50072 => Route::Heart, // 85AB10
        71 | 50007 | 55023 => Route::None, // 7FDD70
        3001 => Route::Platany, // 806D30
        15 => Route::None, // 845AD0
        9 | 43001 | 55022 => Route::None, // 851E90
        5002 => Route::None, // 854710
        1013 | 55010 => Route::None, // 861840
        1050 | 1051 | 1052 | 1053 | 61425 | 61426 | 61427 | 61428 => Route::CosmoFiend, // 86EAB0
        _ => Route::Boss, // 500A60，包括四处直接调用它的覆盖。
    }
}
