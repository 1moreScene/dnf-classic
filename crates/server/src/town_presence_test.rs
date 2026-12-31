use super::*;

/// 两条同号身份分别来自街道与组队，换区后只保留频道消息及其原始顺序。
#[test]
fn area_change_keeps_channel_order() {
    let out = Outbox::default();
    out.queue_area(&notification(wire::USERINFO, vec![1]));
    out.queue(&notification(wire::USERINFO, vec![2]));
    out.queue_area(&notification(town::USER_MOVE, vec![3]));
    out.queue(&notification(wire::party::REQUEST, vec![4, 5]));
    out.discard_area();
    let pending = out.0.lock().unwrap();
    assert_eq!(pending.bytes, 3);
    assert_eq!(pending.frames.len(), 2);
    assert_eq!(pending.frames[0].frame.body, [2]);
    assert_eq!(pending.frames[1].frame.body, [4, 5]);
}

/// 不消耗队列模拟慢连接。达到上限后先淘汰移动，可靠通知仍然保序，无法保留则断开。
#[test]
fn slow_receiver_preserves_departure() {
    let outbox = Outbox::default();
    let status = user_state(1);
    let movement = notification(town::USER_MOVE, vec![0; 9]);
    let leave = notification(town::CITRIS_NOTIFICATION_6, 1u16.to_le_bytes().to_vec());
    for _ in 1..MAX_PENDING_COUNT {
        outbox.queue(&status);
    }
    outbox.queue(&movement);
    assert!(outbox.queue(&leave));
    assert!(!outbox.queue(&movement));
    {
        let pending = outbox.0.lock().unwrap();
        assert!(!pending.overflow);
        assert_eq!(pending.frames.len(), MAX_PENDING_COUNT);
        assert_eq!(pending.frames.back().unwrap().frame.opcode, leave.opcode);
        assert_eq!(
            pending.bytes,
            status.body.len() * (MAX_PENDING_COUNT - 1) + leave.body.len()
        );
    }
    assert!(!outbox.queue(&status));
    assert!(outbox.0.lock().unwrap().overflow);
}
