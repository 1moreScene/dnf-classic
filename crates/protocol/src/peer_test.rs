use super::*;

/// 固定掩码独立核对零值、向零截断后的相等、原值、负一、方向与截断校验。
#[test]
fn motion_axis_flags_and_baseline() {
    let last = MotionPacket {
        object: [0x111, 8],
        owner: [0x111, 8],
        room: [1, 2],
        position: [20., 15., 0.],
        velocity: [1.22, 0., 0.],
        acceleration: [10, 30, -11],
        remaining: [0, -1, 10],
        direction: 0,
    };
    let current = MotionPacket {
        position: [20.01, 17., -0.09],
        velocity: [1.23, -2.3, 0.05],
        acceleration: [0, 30, -9],
        remaining: [-1, 0, 10],
        direction: 1,
        ..last
    };
    let bytes = current.encode_after(&last);
    let mut expected = vec![0x11, 1, 8, 0, 0x11, 1, 8, 0, 1, 2, 0x20, 0x67, 0x22, 0x49];
    expected.extend(17f32.to_le_bytes());
    expected.extend((-2.3f32).to_le_bytes());
    expected.extend((-9i32).to_le_bytes());
    assert_eq!(bytes, expected);
    let decoded = MotionPacket::decode_after(&bytes, Some(&last)).unwrap();
    assert_eq!(
        decoded,
        MotionPacket {
            position: [20., 17., 0.],
            velocity: [1.22, -2.3, 0.],
            ..current
        }
    );
    assert!(MotionPacket::decode_body(&bytes).is_err());
    let changed = MotionPacket {
        room: [3, 2],
        ..last
    };
    assert!(MotionPacket::decode_after(&bytes, Some(&changed)).is_err());
    assert_eq!(
        MotionPacket::decode_body(&current.encode_after(&changed)).unwrap(),
        current
    );
    for len in 0..bytes.len() {
        assert!(MotionPacket::decode_after(&bytes[..len], Some(&last)).is_err());
    }
}
