use super::AttackCancelFrames;

/// 可接下一击的窗口数不含末段。空表、负段号、越过末段都不产生窗口。
#[test]
fn combo_accept_boundaries() {
    let frames = AttackCancelFrames(&[5, 4]);
    assert_eq!(frames.GetAttackCancelStartFrameSize(), 2);
    for (index, expected) in [(-1, None), (0, Some(5)), (1, Some(4)), (2, None), (i32::MAX, None)] {
        assert_eq!(frames.GetAttackCancelStartFrame(index), expected);
    }
    let empty = AttackCancelFrames(&[]);
    assert_eq!(empty.GetAttackCancelStartFrameSize(), 0);
    assert_eq!(empty.GetAttackCancelStartFrame(0), None);
}
