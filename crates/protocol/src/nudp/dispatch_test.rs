use super::*;
/// 同一轮两个受体共用余量，回调派生的本机消息按提交顺序排在原节点之后。
#[test]
fn mixed_local_dispatch() -> anyhow::Result<()> {
    let mut q = LocalMessages::default();
    let mut seen = vec![];
    q.post((0x13, 1));
    q.post((0x13, 2));
    q.dispatch::<anyhow::Error>(|msg, q| {
        seen.push(msg);
        if msg.0 == 0x13 {
            q.post((0x14, msg.1));
            q.post((0x17, msg.1));
            q.post((0x13, msg.1 + 2));
        }
        Ok(())
    })?;
    assert_eq!(seen, [(0x13, 1), (0x13, 2), (0x14, 1), (0x17, 1)]);
    assert_eq!(q.pending(), 4);
    q.post((0x15, 5));
    q.post((0x1a, 6));
    seen.clear();
    q.dispatch::<anyhow::Error>(|msg, _| {
        seen.push(msg);
        Ok(())
    })?;
    assert_eq!(
        seen,
        [
            (0x13, 3),
            (0x14, 2),
            (0x17, 2),
            (0x13, 4),
            (0x15, 5),
            (0x1a, 6)
        ]
    );
    Ok(())
}
/// 定向消息缺失目标时不隐式转广播。
#[test]
fn local_application_destination() {
    for (kind, to, expected) in [
        (0, None, false),
        (0, Some(1), true),
        (0, Some(2), false),
        (1, None, false),
        (2, None, true),
    ] {
        let msg = PeerMessage {
            kind,
            opcode: 0x23,
            body: vec![],
        };
        assert_eq!(msg.addressed_to_local(1, to), expected);
    }
}

/// 用实际包头、序号和聚合段打乱多席的到达顺序。注销后原席两类包都不能泄漏。
#[test]
fn mixed_network_dispatch() -> anyhow::Result<()> {
    use super::super::{FLUSH_MS, NUDPCore};
    let mut dst = NUDPCore::new(0)?;
    for slot in [3, 2, 1] {
        let mut src = NUDPCore::new(slot)?;
        src.register(0)?;
        dst.register(slot)?;
        for op in [0x13, 0x14, 0x13] {
            assert!(src.send(0, &[op], true, 0)?.is_empty());
        }
        for (_, body) in src.update(FLUSH_MS + 1)? {
            dst.receive(slot, &body)?;
            dst.receive(slot, &body)?;
        }
        for op in [4, 7] {
            for body in src.send(0, &[op], false, 1)? {
                dst.receive(slot, &body)?;
            }
        }
    }
    dst.register(2)?;
    let mut q = LocalMessages::default();
    q.post(5);
    let mut order = vec![];
    q.dispatch::<anyhow::Error>(|op, q| {
        order.push((0, op));
        q.post(0x13);
        Ok(())
    })?;
    for (slot, bytes) in dst.drain() {
        order.push((slot, bytes[0]));
        if bytes[0] == 0x13 {
            q.post(0x14);
        }
    }
    assert_eq!(
        order,
        [
            (0, 5),
            (0, 0x13),
            (0, 0x13),
            (1, 4),
            (1, 7),
            (3, 4),
            (3, 7),
            (1, 0x13),
            (1, 0x14),
            (1, 0x13),
            (3, 0x13),
            (3, 0x14),
            (3, 0x13)
        ]
    );
    assert_eq!(q.pending(), 5);
    assert_eq!(dst.drain().count(), 0);
    Ok(())
}
