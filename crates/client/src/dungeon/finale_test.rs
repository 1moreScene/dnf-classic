use super::*;
/// 擂台与团队生存可多次归零。重启时不追帧，已经恢复速度后不丢失旧段累计时间。
#[test]
fn repeated_final_clock() {
    let mut clock = Finale::default();
    clock.begin(100);
    assert_eq!(clock.update(2100), (200, 1900));
    clock.begin(2100);
    assert_eq!(clock.update(2120), (201, 1919));
    assert_eq!(clock.update(8100), (2979, 5121));
    clock.begin(8100);
    assert_eq!(clock.update(8200), (2984, 5216));
}

/// 跨有符号时钟边界后仍按 549451、54945C、5494BA 切速，恢复时不追赶旧帧。
#[test]
fn final_clock() {
    let start = i32::MAX - 10;
    let mut clock = Finale {
        start: Some(start),
        ..Default::default()
    };
    for (ms, expected) in [
        (0, 0),
        (19, 0),
        (20, 1),
        (2100, 105),
        (3850, 630),
        (3920, 699),
        (6000, 2779),
    ] {
        let (now, lost) = clock.update(start.wrapping_add(ms));
        assert_eq!(now.wrapping_sub(start), expected);
        assert_eq!(lost, (ms - expected) as u64);
    }
}
