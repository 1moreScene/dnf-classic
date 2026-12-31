//! 准备和出手阶段使用同一动作中的不同时间，投掷物品编号保留原义。
use super::*;
use crate::{character::damage::DamageFrames, global::object::ObjectPosition};

/// 手动蓄力只关闭准备自动到期，出手和选目标期间不能交换时长。
#[test]
fn phase_and_charge_time() {
    let mut cast = Casting {
        skill: 42,
        item_style: CastingStyle::Set,
        phase: CastingPhase::Preparing,
        times: [10, 30],
        completion: None,
        fixed: [0; 2],
        rates: [0; 2],
        target_range: None,
        motion: 0,
        gauge_ms: None,
    };
    assert_eq!(cast.getThrowChargeTime(), 10);
    cast.hold_preparation();
    for phase in [CastingPhase::Preparing, CastingPhase::Recovery, CastingPhase::Casting] {
        cast.phase = phase;
        assert_eq!(cast.getThrowState(), phase);
        assert_eq!(cast.getThrowIndex(), 42);
        assert_eq!(cast.getThrowChargeTime(), -1);
        assert_eq!(cast.getThrowShootTime(), 30);
    }
}

/// 保留浮空、反弹和躺地的非连续帧，负数缺省值交给动作层判断。
#[test]
fn distinct_damage_frames() {
    let frames = DamageFrames {
        airborne_hold: -1,
        airborne_end: 2,
        landing_start: 5,
        landing_end: 7,
        recovery_start: 8,
    };
    assert_eq!(frames.getDownUpFrame(), -1);
    assert_eq!(frames.getDownDownFrame(), 2);
    assert_eq!(frames.getDownBounceUpFrame(), 5);
    assert_eq!(frames.getDownLieFrame(), 8);
}

/// 两个世界快照仅使用 XY，纵深开关不混入 Z。
#[test]
fn distance_and_elevation() {
    let from = [2, 3, i32::MAX];
    let to = [5, 7, i32::MIN];
    assert_eq!(from.getDistance(&to, true), 5);
    for planar in [true, false] {
        assert_eq!(from.getDistance(&to, planar), crate::global::motion::GetDistance([2, 3], [5, 7], planar));
    }
}
