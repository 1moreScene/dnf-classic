//! tools/monster_condition_callbacks.py 根据原版 500DD0 的前后回调生成。
use super::Change::{self, *};
use super::ActiveStatus;

/// +6E0 只写此次回调实际覆盖的选敌参数与攻击原槽。
#[rustfmt::skip]
pub(super) fn leave(mob: u16, hp: i32, allies: i32) -> &'static [Change] {
    match mob {
        70 | 72 => match (hp, allies) { // 7FD270
            (-2, 0) | (0, 0) | (2, 0) => &[Multiply(0, 1.3), Divide(2, 1.3)],
            _ => &[],
        },
        53 => match (hp, allies) { // 802C60
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Enable(2, false)],
            _ => &[],
        },
        35 => match (hp, allies) { // 8052E0
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Divide(2, 1.3)],
            _ => &[],
        },
        3001 => match (hp, allies) { // 8054B0
            (0, 0) => &[Divide(1, 2.0)],
            (0, 1) | (0, 2) | (2, 0) | (2, 1) => &[Divide(2, 2.0), Divide(3, 2.0)],
            _ => &[],
        },
        3000 => match (hp, allies) { // 808BE0
            (0, 0) | (0, 1) | (2, 0) | (2, 1) => &[Divide(2, 2.0)],
            _ => &[],
        },
        500 => match (hp, allies) { // 81A580
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Primary(1, 1), Warlike(50), Divide(1, 2.0)],
            (2, -2) | (2, 1) | (2, 2) => &[Primary(0, 1)],
            (2, 0) => &[Primary(0, 1), Warlike(50)],
            _ => &[],
        },
        501 => match (hp, allies) { // 81AC30
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Extreme(0, 1), Warlike(-50), Divide(1, 2.0)],
            (2, -2) | (2, 1) | (2, 2) => &[Extreme(0, 1)],
            (2, 0) => &[Extreme(0, 1), Warlike(-50)],
            _ => &[],
        },
        502 => match (hp, allies) { // 81AE70
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Extreme(1, 1), Warlike(50), Divide(1, 2.0), Divide(2, 2.0)],
            (2, -2) | (2, 1) | (2, 2) => &[Extreme(1, 2)],
            (2, 0) => &[Extreme(1, 2), Warlike(50)],
            _ => &[],
        },
        201 | 3015 | 10004 | 42003 | 43003 => match (hp, allies) { // 81C4B0
            (-2, 0) | (0, 0) | (2, 0) => &[Warlike(0)],
            _ => &[],
        },
        202 => match (hp, allies) { // 81C6D0
            (-2, 0) | (2, 0) => &[Warlike(0)],
            (0, -2) | (0, 1) | (0, 2) => &[Enable(3, false)],
            (0, 0) => &[Warlike(0), Enable(3, false)],
            _ => &[],
        },
        200 | 906 | 41004 | 42002 | 50095 | 55014 => match (hp, allies) { // 81C850
            (-2, 0) | (0, 0) | (2, 0) => &[Warlike(0)],
            (-2, 1) | (-2, 2) | (0, 1) | (0, 2) | (2, 1) | (2, 2) => &[Divide(4, 2.0)],
            _ => &[],
        },
        3002 => match (hp, allies) { // 81F140
            (0, -2) | (0, 0) => &[Extreme(1, 0), Enable(16, false)],
            (0, 1) | (0, 2) => &[Extreme(1, 0), HalveLotus, Enable(16, false)],
            (2, -2) | (2, 1) | (2, 2) => &[Extreme(0, 0)],
            (2, 0) => &[Extreme(0, 0), HalveLotus],
            _ => &[],
        },
        250 | 252 => match (hp, allies) { // 82E5F0
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Divide(0, 2.0)],
            _ => &[],
        },
        253 | 60100 => match (hp, allies) { // 82EB60
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Divide(0, 2.0)],
            _ => &[],
        },
        251 => match (hp, allies) { // 82EC70
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Extreme(1, 0), Warlike(0), Divide(5, 2.0)],
            (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Speed(false)],
            _ => &[],
        },
        270 | 272 | 41005 | 42004 => match (hp, allies) { // 831B30
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Divide(0, 3.0)],
            _ => &[],
        },
        273 => match (hp, allies) { // 831C30
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Divide(4, 3.0)],
            _ => &[],
        },
        50012 | 56417 => match (hp, allies) { // 834E00
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Enable(3, false)],
            _ => &[],
        },
        21 | 3014 | 50024 | 60104 => match (hp, allies) { // 83A120
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Divide(1, 2.0), Divide(2, 2.0)],
            _ => &[],
        },
        11 | 16 => match (hp, allies) { // 83D7F0
            (0, -2) | (0, 0) => &[Warlike(30)],
            (0, 1) | (0, 2) => &[Warlike(30), Divide(1, 1.3)],
            (2, -2) | (2, 1) | (2, 2) => &[Extreme(1, 0)],
            (2, 0) => &[Extreme(1, 0), Divide(1, 1.3)],
            _ => &[],
        },
        13 | 10001 | 50002 => match (hp, allies) { // 83E2D0
            (-2, 0) => &[Divide(1, 1.3)],
            (0, -2) | (0, 1) | (0, 2) => &[Warlike(0), Divide(1, 1.3)],
            (0, 0) => &[Warlike(0), Divide(1, 1.3), Divide(1, 1.3)],
            (2, -2) | (2, 1) | (2, 2) => &[Primary(1, 0)],
            (2, 0) => &[Primary(1, 0), Divide(1, 1.3)],
            _ => &[],
        },
        12 | 908 => match (hp, allies) { // 83EE30
            (0, -2) | (0, 0) | (0, 2) => &[Warlike(0)],
            (0, 1) => &[Warlike(0), Divide(2, 1.3)],
            (2, 0) => &[Divide(2, 1.3)],
            _ => &[],
        },
        14 => match (hp, allies) { // 8413F0
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Warlike(0)],
            _ => &[],
        },
        17 => match (hp, allies) { // 842B10
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Warlike(30)],
            (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Extreme(1, 0)],
            _ => &[],
        },
        6 | 40003 | 41003 | 50004 => match (hp, allies) { // 847490
            (-2, 0) | (0, 0) | (2, 0) => &[Warlike(0)],
            _ => &[],
        },
        7 => match (hp, allies) { // 84D6B0
            (-2, 0) | (0, 0) | (2, 0) => &[Divide(0, 1.2)],
            (-2, 1) | (0, 1) | (2, 1) => &[Divide(1, 1.2)],
            _ => &[],
        },
        8 | 1021 => match (hp, allies) { // 84F9B0
            (-2, 0) | (0, 0) | (2, 0) => &[Divide(0, 1.2)],
            _ => &[],
        },
        5002 => match (hp, allies) { // 8540D0
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Divide(3, 1.3), Divide(2, 1.3)],
            _ => &[],
        },
        5005 => match (hp, allies) { // 855AF0
            (0, 0) | (2, 0) => &[Divide(4, 1.3)],
            (0, 1) | (2, 1) => &[Divide(2, 1.3)],
            _ => &[],
        },
        5007 => match (hp, allies) { // 857720
            (0, 0) | (2, 0) => &[Divide(4, 1.3)],
            (0, 1) | (2, 1) => &[Divide(2, 1.3)],
            _ => &[],
        },
        50072 => match (hp, allies) { // 859C00
            (0, 0) | (2, 0) => &[Divide(4, 1.3)],
            (0, 1) | (2, 1) => &[Divide(2, 1.3)],
            _ => &[],
        },
        5001 | 50000 => match (hp, allies) { // 85C310
            (0, 1) | (0, 2) => &[Divide(3, 1.3)],
            _ => &[],
        },
        5004 => match (hp, allies) { // 85D880
            (0, 0) | (2, 0) => &[Divide(4, 1.3)],
            (0, 1) | (2, 1) => &[Divide(2, 1.3)],
            _ => &[],
        },
        5003 => match (hp, allies) { // 85F0C0
            (-2, 0) | (0, 0) | (2, 0) => &[Divide(3, 1.3)],
            _ => &[],
        },
        _ => &[],
    }
}

/// +6E4 只写此次回调实际覆盖的选敌参数与攻击原槽。
#[rustfmt::skip]
pub(super) fn enter(mob: u16, hp: i32, allies: i32) -> &'static [Change] {
    match mob {
        413 => match (hp, allies) { // 7DC0A0
            (-2, 0) | (-2, 1) | (-2, 2) => &[Clear, Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Element(0, true), Warlike(0)],
            _ => &[],
        },
        761 | 50031 | 60106 => match (hp, allies) { // 7DC220
            (-2, 0) | (-2, 1) | (-2, 2) => &[Clear, Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Element(0, true), Warlike(0)],
            _ => &[],
        },
        37 => match (hp, allies) { // 7F9970
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Primary(1, 2), Warlike(0)],
            _ => &[],
        },
        38 => match (hp, allies) { // 7F9A00
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Primary(1, 2), Warlike(0)],
            _ => &[],
        },
        39 => match (hp, allies) { // 7F9A90
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Primary(0, 2), Warlike(0)],
            _ => &[],
        },
        70 | 72 => match (hp, allies) { // 7FD330
            (-2, 0) | (0, 0) | (2, 0) => &[Clear, Primary(1, 1), Warlike(50), Divide(0, 1.3), Multiply(2, 1.3)],
            (-2, 1) | (-2, 2) | (0, -2) | (0, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Primary(1, 1), Warlike(0)],
            (0, 1) => &[Clear, Primary(1, 1), Warlike(50)],
            _ => &[],
        },
        53 => match (hp, allies) { // 802D30
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Primary(3, 1), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Clear, Primary(3, 1), Warlike(0), Enable(2, true)],
            _ => &[],
        },
        31 | 50008 => match (hp, allies) { // 803B10
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Primary(1, 1), Warlike(0)],
            _ => &[],
        },
        32 | 34 | 61124 => match (hp, allies) { // 803C20
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Primary(1, 1), Warlike(0)],
            _ => &[],
        },
        33 | 61123 => match (hp, allies) { // 803D20
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Primary(1, 1), Warlike(0)],
            _ => &[],
        },
        35 => match (hp, allies) { // 805310
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Speed(true), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Clear, Speed(true), Warlike(0), Multiply(2, 1.3)],
            _ => &[],
        },
        3001 => match (hp, allies) { // 8055A0
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 2) => &[Clear, Primary(1, 1), Warlike(0)],
            (0, -2) => &[Clear, Primary(1, 1), Warlike(50)],
            (0, 0) => &[Clear, Primary(1, 1), Warlike(50), Multiply(1, 2.0)],
            (0, 1) | (0, 2) => &[Clear, Primary(1, 1), Warlike(50), Multiply(2, 2.0), Multiply(3, 2.0)],
            (2, 0) | (2, 1) => &[Clear, Primary(1, 1), Warlike(0), Multiply(2, 2.0), Multiply(3, 2.0)],
            _ => &[],
        },
        3000 => match (hp, allies) { // 808CE0
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 2) => &[Clear, Element(3, true), Warlike(0)],
            (0, -2) | (0, 2) => &[Clear, Element(3, true), Warlike(50)],
            (0, 0) | (0, 1) | (2, 0) => &[Clear, Element(3, true), Warlike(50), Multiply(2, 2.0)],
            (2, 1) => &[Clear, Element(3, true), Warlike(0), Multiply(2, 2.0)],
            _ => &[],
        },
        220 | 55028 => match (hp, allies) { // 815780
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Appendage(true), Primary(3, 1), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Appendage(true), Primary(3, 1), Warlike(-50)],
            _ => &[],
        },
        221 => match (hp, allies) { // 815850
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Appendage(true), Primary(3, 1), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Appendage(true), Primary(3, 1), Warlike(50)],
            _ => &[],
        },
        500 => match (hp, allies) { // 81A620
            (-2, 0) | (-2, 1) | (-2, 2) => &[Clear, Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Clear, Primary(1, 1), Warlike(50), Multiply(1, 2.0)],
            (2, -2) | (2, 1) | (2, 2) => &[Clear, Primary(0, 1), Warlike(0)],
            (2, 0) => &[Clear, Primary(0, 1), Warlike(50)],
            _ => &[],
        },
        501 => match (hp, allies) { // 81ACA0
            (-2, 0) | (-2, 1) | (-2, 2) => &[Clear, Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Clear, Extreme(0, 1), Warlike(-50), Multiply(1, 2.0)],
            (2, -2) | (2, 1) | (2, 2) => &[Clear, Extreme(0, 1), Warlike(0)],
            (2, 0) => &[Clear, Extreme(0, 1), Warlike(-50)],
            _ => &[],
        },
        502 => match (hp, allies) { // 81AF00
            (-2, 0) | (-2, 1) | (-2, 2) => &[Clear, Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Clear, Extreme(1, 1), Warlike(50), Multiply(1, 2.0), Multiply(2, 2.0)],
            (2, -2) | (2, 1) | (2, 2) => &[Clear, Extreme(1, 2), Warlike(0)],
            (2, 0) => &[Clear, Extreme(1, 2), Warlike(50)],
            _ => &[],
        },
        201 | 3015 | 10004 | 42003 | 43003 => match (hp, allies) { // 81C520
            (-2, 0) | (0, 0) | (2, 0) => &[Warlike(50)],
            _ => &[],
        },
        202 => match (hp, allies) { // 81C780
            (-2, 0) | (2, 0) => &[Warlike(50)],
            (0, -2) | (0, 1) | (0, 2) => &[Enable(3, true)],
            (0, 0) => &[Warlike(50), Enable(3, true)],
            _ => &[],
        },
        200 | 906 | 41004 | 42002 | 50095 | 55014 => match (hp, allies) { // 81C8E0
            (-2, 0) | (0, 0) | (2, 0) => &[Warlike(50)],
            (-2, 1) | (-2, 2) | (0, 1) | (0, 2) | (2, 1) | (2, 2) => &[Multiply(4, 2.0)],
            _ => &[],
        },
        3002 => match (hp, allies) { // 81F1E0
            (0, -2) | (0, 0) => &[Extreme(1, 1), Enable(16, true)],
            (0, 1) | (0, 2) => &[Extreme(1, 1), DoubleLotus, Enable(16, true)],
            (2, -2) | (2, 1) | (2, 2) => &[Extreme(0, 2)],
            (2, 0) => &[Extreme(0, 2), DoubleLotus],
            _ => &[],
        },
        602 | 50098 | 55019 | 60008 | 60113 => match (hp, allies) { // 824810
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Element(2, true), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Element(2, true), Warlike(-50)],
            _ => &[],
        },
        603 | 55017 | 60009 | 60115 => match (hp, allies) { // 824A50
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Element(3, true), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Element(3, true), Warlike(50)],
            _ => &[],
        },
        252 => match (hp, allies) { // 82D200
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Primary(1, 1), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Primary(1, 1), Warlike(50)],
            _ => &[],
        },
        250 => match (hp, allies) { // 82E630
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Primary(2, 2), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Primary(2, 2), Warlike(0), Multiply(0, 2.0)],
            _ => &[],
        },
        253 | 60100 => match (hp, allies) { // 82EBA0
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Extreme(1, 2), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Extreme(1, 2), Warlike(50), Multiply(0, 2.0)],
            _ => &[],
        },
        251 => match (hp, allies) { // 82ECC0
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Extreme(1, 2), Warlike(50), Multiply(5, 2.0)],
            (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Speed(true)],
            _ => &[],
        },
        272 => match (hp, allies) { // 8312F0
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Element(0, true), Warlike(0)],
            _ => &[],
        },
        271 => match (hp, allies) { // 8313A0
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Primary(1, 1), Warlike(0)],
            _ => &[],
        },
        270 | 41005 | 42004 => match (hp, allies) { // 831B70
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Extreme(1, 1), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Extreme(1, 1), Warlike(0), Multiply(0, 3.0)],
            _ => &[],
        },
        273 => match (hp, allies) { // 831C80
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Extreme(0, 2), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Extreme(0, 2), Warlike(0), Multiply(4, 3.0)],
            _ => &[],
        },
        260 | 50010 | 56416 | 60102 => match (hp, allies) { // 832FA0
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Primary(2, 1), Warlike(0)],
            _ => &[],
        },
        263 | 55008 => match (hp, allies) { // 833040
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Primary(3, 1), Warlike(0)],
            (2, 0) => &[Clear, Primary(3, 1), Warlike(-50)],
            _ => &[],
        },
        261 | 265 | 55024 | 61433 => match (hp, allies) { // 8330F0
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Extreme(0, 1), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Extreme(0, 1), Warlike(50)],
            _ => &[],
        },
        262 | 266 | 61434 => match (hp, allies) { // 8331E0
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Speed(true), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Speed(true), Warlike(50)],
            _ => &[],
        },
        50009 | 56414 => match (hp, allies) { // 8334E0
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Primary(3, 1), Warlike(0)],
            (2, 0) => &[Clear, Primary(3, 1), Warlike(-50)],
            _ => &[],
        },
        50011 | 56415 => match (hp, allies) { // 834D10
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Primary(2, 1), Warlike(0)],
            _ => &[],
        },
        50012 | 56417 => match (hp, allies) { // 834E50
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Primary(3, 1), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Clear, Primary(3, 1), Warlike(0), Enable(3, true)],
            (2, 0) => &[Clear, Primary(3, 1), Warlike(-50)],
            _ => &[],
        },
        210 | 211 | 212 | 50001 | 50033 | 50501 | 55003 | 55011 | 60114 => match (hp, allies) { // 837D70
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Status(ActiveStatus::Bleeding, true), Extreme(1, 2), Warlike(0)],
            _ => &[],
        },
        21 | 3014 | 50024 | 60104 => match (hp, allies) { // 83A1D0
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) | (2, 1) | (2, 2) => &[Clear, Speed(true), Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) | (2, 0) => &[Clear, Speed(true), Warlike(50), Multiply(1, 2.0), Multiply(2, 2.0)],
            _ => &[],
        },
        11 | 16 => match (hp, allies) { // 83D8A0
            (0, -2) | (0, 0) => &[Warlike(30)],
            (0, 1) | (0, 2) => &[Warlike(30), Multiply(1, 1.3)],
            (2, -2) | (2, 1) | (2, 2) => &[Extreme(1, 2)],
            (2, 0) => &[Extreme(1, 2), Multiply(1, 1.3)],
            _ => &[],
        },
        13 | 10001 | 50002 => match (hp, allies) { // 83E380
            (-2, 0) => &[Multiply(1, 1.3)],
            (0, -2) | (0, 1) | (0, 2) => &[Warlike(30), Multiply(1, 1.3)],
            (0, 0) => &[Warlike(30), Multiply(1, 1.3), Multiply(1, 1.3)],
            (2, -2) | (2, 1) | (2, 2) => &[Primary(1, 2)],
            (2, 0) => &[Primary(1, 2), Multiply(1, 1.3)],
            _ => &[],
        },
        12 | 908 => match (hp, allies) { // 83EEC0
            (0, -2) | (0, 0) | (0, 2) => &[Warlike(30)],
            (0, 1) => &[Warlike(30), Multiply(2, 1.3)],
            (2, 0) => &[Multiply(2, 1.3)],
            _ => &[],
        },
        14 => match (hp, allies) { // 841440
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Warlike(30)],
            _ => &[],
        },
        17 => match (hp, allies) { // 842B80
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Warlike(30)],
            (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Extreme(1, 2)],
            _ => &[],
        },
        10 => match (hp, allies) { // 8464C0
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            (0, 0) | (2, 2) => &[Clear, Warlike(-100)],
            (0, 1) | (0, 2) => &[Clear, Extreme(1, 1), Extreme(2, 2), Warlike(-20)],
            (2, 0) => &[Clear, Extreme(1, 1), Extreme(2, 2), Warlike(50)],
            (2, 1) => &[Clear, Extreme(1, 1), Extreme(2, 2), Warlike(0)],
            _ => &[],
        },
        6 | 40003 | 41003 | 50004 => match (hp, allies) { // 8474E0
            (-2, 0) | (0, 0) | (2, 0) => &[Clear, Warlike(-100)],
            (-2, 1) | (-2, 2) | (0, 1) | (0, 2) | (2, 1) | (2, 2) => &[Clear, Extreme(2, 2), Primary(1, 1), Warlike(0)],
            (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            _ => &[],
        },
        1 | 23 | 24 | 25 | 63 | 900 | 1100 | 5006 | 40001 | 41001 | 50070 | 55001 | 60005 | 60101 => match (hp, allies) { // 848590
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            (0, 0) => &[Clear, Warlike(-50)],
            (0, 1) | (2, 2) => &[Clear, Extreme(1, 1), Extreme(2, 2), Warlike(0)],
            (0, 2) => &[Clear, Extreme(2, 2), Warlike(0)],
            (2, 0) => &[Clear, Extreme(1, 1), Warlike(0)],
            (2, 1) => &[Clear, Extreme(1, 1), Extreme(2, 2), Warlike(50)],
            _ => &[],
        },
        3 => match (hp, allies) { // 84B260
            (-2, 0) | (0, 0) | (2, 0) => &[Clear, Warlike(-50)],
            (-2, 1) | (-2, 2) | (0, 1) | (0, 2) | (2, 1) | (2, 2) => &[Clear, Speed(true), Extreme(2, 2), Warlike(0)],
            (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            _ => &[],
        },
        5 | 907 | 40002 | 41002 | 42001 | 43002 | 50003 => match (hp, allies) { // 84BCA0
            (-2, 0) | (0, 0) | (2, 0) => &[Clear, Warlike(50)],
            (-2, 1) | (0, 1) | (2, 1) => &[Clear, Extreme(0, 1), Extreme(2, 2), Warlike(0)],
            (-2, 2) | (0, 2) | (2, 2) => &[Clear, Extreme(0, 1), Extreme(2, 2), Warlike(50)],
            (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            _ => &[],
        },
        7 => match (hp, allies) { // 84D730
            (-2, 0) | (0, 0) | (2, 0) => &[Clear, Warlike(0), Multiply(0, 1.2)],
            (-2, 1) | (0, 1) | (2, 1) => &[Clear, Extreme(2, 2), Primary(3, 1), Warlike(0), Multiply(1, 1.2)],
            (-2, 2) | (0, 2) | (2, 2) => &[Clear, Extreme(2, 2), Primary(3, 1), Warlike(0)],
            (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            _ => &[],
        },
        4 => match (hp, allies) { // 84DFF0
            (-2, 0) | (0, 0) | (2, 0) => &[Clear, Warlike(-50)],
            (-2, 1) | (-2, 2) | (0, 1) | (0, 2) | (2, 1) | (2, 2) => &[Clear, Extreme(2, 2), Primary(3, 1), Warlike(0)],
            (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            _ => &[],
        },
        8 | 1021 => match (hp, allies) { // 84FA50
            (-2, 0) | (0, 0) | (2, 0) => &[Clear, Warlike(0), Multiply(0, 1.2)],
            (-2, 1) | (-2, 2) | (0, 1) | (0, 2) | (2, 1) | (2, 2) => &[Clear, Speed(true), Extreme(2, 2), Warlike(0)],
            (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            _ => &[],
        },
        2 | 55002 => match (hp, allies) { // 8516C0
            (-2, 0) | (0, 0) | (2, 0) => &[Clear, Warlike(-50)],
            (-2, 1) | (-2, 2) | (0, 1) | (0, 2) | (2, 1) | (2, 2) => &[Clear, Extreme(2, 2), Primary(1, 1), Warlike(0)],
            (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            _ => &[],
        },
        5002 => match (hp, allies) { // 854130
            (-2, 0) | (-2, 1) | (-2, 2) | (2, -2) => &[Clear, Warlike(0)],
            (0, -2) | (0, 0) | (0, 1) | (0, 2) => &[Clear, Extreme(1, 2), Warlike(50), Multiply(3, 1.3), Multiply(2, 1.3)],
            (2, 0) => &[Clear, Element(2, true), Extreme(1, 2), Warlike(50), Multiply(3, 1.3), Multiply(2, 1.3)],
            (2, 1) | (2, 2) => &[Clear, Element(2, true), Warlike(0)],
            _ => &[],
        },
        5005 => match (hp, allies) { // 855C20
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            (0, 0) | (2, 0) => &[Clear, Extreme(1, 1), Warlike(50), Multiply(4, 1.3)],
            (0, 1) => &[Clear, Extreme(0, 1), Warlike(0), Multiply(2, 1.3)],
            (0, 2) => &[Clear, Extreme(0, 1), Warlike(0)],
            (2, 1) => &[Clear, Extreme(1, 1), Warlike(0), Multiply(2, 1.3)],
            (2, 2) => &[Clear, Extreme(1, 1), Warlike(0)],
            _ => &[],
        },
        5007 => match (hp, allies) { // 857850
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            (0, 0) | (2, 0) => &[Clear, Extreme(1, 1), Warlike(50), Multiply(4, 1.3)],
            (0, 1) => &[Clear, Extreme(0, 1), Warlike(0), Multiply(2, 1.3)],
            (0, 2) => &[Clear, Extreme(0, 1), Warlike(0)],
            (2, 1) => &[Clear, Extreme(1, 1), Warlike(0), Multiply(2, 1.3)],
            (2, 2) => &[Clear, Extreme(1, 1), Warlike(0)],
            _ => &[],
        },
        50072 => match (hp, allies) { // 859D30
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            (0, 0) | (2, 0) => &[Clear, Extreme(1, 1), Warlike(50), Multiply(4, 1.3)],
            (0, 1) => &[Clear, Extreme(0, 1), Warlike(0), Multiply(2, 1.3)],
            (0, 2) => &[Clear, Extreme(0, 1), Warlike(0)],
            (2, 1) => &[Clear, Extreme(1, 1), Warlike(0), Multiply(2, 1.3)],
            (2, 2) => &[Clear, Extreme(1, 1), Warlike(0)],
            _ => &[],
        },
        5001 | 50000 => match (hp, allies) { // 85C350
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) => &[Clear, Warlike(0)],
            (0, 0) => &[Clear, Extreme(1, 1), Warlike(-30)],
            (0, 1) | (0, 2) => &[Clear, Extreme(1, 1), Warlike(-30), Multiply(3, 1.3)],
            (2, -2) | (2, 0) | (2, 1) | (2, 2) => &[Clear, Speed(true), Warlike(0)],
            _ => &[],
        },
        5004 => match (hp, allies) { // 85D9B0
            (-2, 0) | (-2, 1) | (-2, 2) | (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            (0, 0) | (2, 0) => &[Clear, Extreme(1, 1), Warlike(50), Multiply(4, 1.3)],
            (0, 1) => &[Clear, Extreme(0, 1), Warlike(0), Multiply(2, 1.3)],
            (0, 2) => &[Clear, Extreme(0, 1), Warlike(0)],
            (2, 1) => &[Clear, Extreme(1, 1), Warlike(0), Multiply(2, 1.3)],
            (2, 2) => &[Clear, Extreme(1, 1), Warlike(0)],
            _ => &[],
        },
        5003 => match (hp, allies) { // 85F0F0
            (-2, 0) | (0, 0) | (2, 0) => &[Clear, Warlike(-30), Multiply(3, 1.3)],
            (-2, 1) | (-2, 2) | (0, 1) | (0, 2) | (2, 1) | (2, 2) => &[Clear, Element(3, true), Warlike(0)],
            (0, -2) | (2, -2) => &[Clear, Warlike(0)],
            _ => &[],
        },
        _ => &[],
    }
}
