use super::*;

/// 鬼剑士职业状态在 19 至 54 间连续，保留 repr(i32) 及职业边界外的拒收。
#[test]
fn phase11_swordman_native_state() {
    for id in 19..=54 {
        let state = SwordmanState::from_native(id).unwrap();
        assert_eq!(state as i32, id);
        assert_eq!(state.native_code(), id);
    }
    for id in [i32::MIN, -1, 0, 18, 55, i32::MAX] {
        assert_eq!(SwordmanState::from_native(id), None);
    }
}
