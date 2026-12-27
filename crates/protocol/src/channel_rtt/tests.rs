//! 频道心跳时钟和实服自检。
use super::*;
use crate::tls::{ChannelTarget, PvfCheck};

/// 构造实际线上两种确认共用的命令头。
fn reply(body: &[u8]) -> Frame {
    Frame {
        kind: 1,
        opcode: pvp::HEART_BEAT,
        body: body.to_vec(),
    }
}

/// 只配对已发出的 120，按发包时刻计算，全程不依赖模拟器 TCP 统计。
#[test]
fn only_matching_responses() {
    let mut h = Heartbeats::default();
    let start = Instant::now();
    let delay = Duration::from_micros(24681);
    let answer = start + delay;
    assert!(h.due(start));
    assert!(!h.receive(&reply(&[1]), start));
    assert_eq!(h.value(start), None);
    h.sent(start, true);
    assert!(!h.receive(
        &Frame {
            kind: 0,
            ..reply(&[1])
        },
        answer
    ));
    assert!(!h.receive(
        &Frame {
            opcode: crate::LOGIN,
            ..reply(&[1])
        },
        answer
    ));
    assert_eq!(h.value(answer), None);
    assert!(h.receive(&reply(&[0, 19]), answer));
    assert_eq!(h.value(answer), Some(delay));
    assert!(!h.due(answer));
    assert!(h.due(start + INTERVAL));
    assert!(!h.receive(&reply(&[1]), start + INTERVAL));
    assert_eq!(h.value(start + INTERVAL), Some(delay));
    assert_eq!(h.value(answer + RESPONSE_TIMEOUT), None);
}

/// 原决斗心跳仍到达调用方。两种来源在同一批网络数据中也只各自完成一次。
#[test]
fn duel_and_overlay_share_order() {
    let mut h = Heartbeats::default();
    let t = Instant::now();
    let d = Duration::from_millis(36);
    h.sent(t, true);
    h.sent(t + d, false);
    assert!(h.receive(&reply(&[1]), t + d + d));
    assert_eq!(h.value(t + d + d), Some(d + d));
    assert!(!h.receive(&reply(&[1]), t + d + d));
    assert_eq!(h.value(t + d + d), Some(d));
    assert!(h.pending.is_empty());
    h.sent(t + INTERVAL, false);
    assert!(!h.due(t + INTERVAL + INTERVAL));
}

/// 超时禁止重叠，迟到、未知状态码、空正文均不能刷新读数。
#[test]
fn expired_or_invalid_samples() {
    let mut h = Heartbeats::default();
    let t = Instant::now();
    h.sent(t, true);
    let end = t + RESPONSE_TIMEOUT;
    assert!(!h.due(end));
    assert!(h.receive(&reply(&[1]), end));
    assert_eq!(h.value(end), None);
    assert!(h.due(end));
    for body in [&[][..], &[0, 2], &[1, 2], &[0, 19, 0]] {
        h.sent(end, true);
        assert!(h.receive(&reply(body), end + INTERVAL));
        assert_eq!(h.value(end + INTERVAL), None);
    }
}

/// 显式指定发行资源后运行。只做 TLS、PVF 和心跳，不使用或创建玩家账号。
#[test]
#[ignore = "需要 DNF_HEARTBEAT_ROOT 下的发行配置与原 PVF"]
fn published_channel() -> Result<()> {
    let root = std::path::PathBuf::from(
        std::env::var_os("DNF_HEARTBEAT_ROOT").expect("DNF_HEARTBEAT_ROOT"),
    );
    assert!(root.join("native/connection.json").is_file());
    let target = ChannelTarget::load(&root, None)?;
    let pvf = PvfCheck::new(&std::fs::read(root.join("Script.pvf"))?);
    let (mut client, _, _) = Client::handshake(&target, &pvf)?;
    let seq = client.sequence;
    let idle = Duration::from_millis(20);
    let start = Instant::now();
    let mut seen = 0;
    while seen < 7 {
        assert!(start.elapsed() < crate::tls::PRE_AUTH_TIMEOUT);
        let frames = client.poll_notifications()?;
        assert!(
            !frames
                .iter()
                .any(|f| f.kind == 1 && f.opcode == pvp::HEART_BEAT)
        );
        if client.heartbeats.pending.is_empty() && client.sequence != seq + seen {
            seen += 1;
            assert_eq!(client.sequence, seq + seen);
            let us = client
                .channel_rtt()
                .expect("缺少有效的频道心跳应答")
                .as_micros();
            println!(
                "DNF_RTT sample={seen} elapsed_ms={} us={us} display_ms={}",
                start.elapsed().as_millis(),
                (us + 500) / 1000
            );
        }
        if seen < 7 {
            client.poll_heartbeat()?;
            std::thread::sleep(client.channel_poll_interval(idle));
        }
    }
    Ok(())
}
