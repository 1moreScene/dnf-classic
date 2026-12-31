use super::*;

/// 沿用同版控制端的完整装置流程，保留原有错误身份、截断、重复和观察席不回发的断言。
#[test]
fn peer_notices() -> Result<()> {
    witch_devices_peer()
}

/// 真实碰撞机按 BYTE 个数先加三人、再加一人、最后移除一人，收包后重放仍拒绝。
#[test]
fn collider_notices() -> Result<()> {
    witch_devices_collider_targets()
}
