use super::*;
use crate::passive_object::{ObjectDefinition, ObjectWorld};

/// 用 8260 的第 4 帧真实触发 CUSTOM 0。远端即使先跑到同一帧，也必须等待对象所有者的 05。
#[test]
fn passive_actions_follow_creator() -> Result<()> {
    let pvf = crate::test_archive()?;
    let def = std::sync::Arc::new(ObjectDefinition::load(&pvf, 8260)?);
    let (mut local, mut remote) = (ObjectWorld::default(), ObjectWorld::default());
    let id = [passive_network(1), 1];
    for (w, controlled) in [(&mut local, false), (&mut remote, true)] {
        w.install_scene([0x111, 1], controlled, std::sync::Arc::from([]));
        w.create(def.clone(), [0.; 3], true, 0)?;
        w.instances[0].peer_id = Some(id);
    }
    // 本机直接绑定网络号的装备对象没有动作队列，也不能从对端接收销毁。
    assert!(!local.receive_instance(1, ObjectMessage::Destroy(id), 0, None)?);
    assert!(!local.instances[0].dead);
    local.instances[0].action_requests = Some(Vec::new());
    local.published.insert(id);
    for w in [&mut local, &mut remote] {
        for ms in [319, 320, 400] {
            w.advance(ms, [0; 3], true)?;
        }
    }
    assert_eq!(local.instances[0].received_state, Some(2));
    assert_eq!(remote.instances[0].received_state, None);
    let mut messages = Vec::new();
    local.publish_creations(1, &mut messages)?;
    local.instances[0].destroy()?;
    local.publish_removals(&mut messages)?;
    local.publish_removals(&mut messages)?;
    assert_eq!(messages.len(), 2);
    assert_eq!(
        (messages[0].opcode, messages[1].opcode),
        (SET_STATE, DESTROY_OBJECT)
    );
    let decode = |m: &PeerMessage| {
        ObjectMessage::decode(m, [0; 2], [0x111, 1], |_| None)?.context("missing object packet")
    };
    for m in &messages {
        assert!(!remote.receive_instance(0, decode(m)?, 400, None)?);
        assert!(!local.receive_instance(1, decode(m)?, 400, None)?);
        assert!(remote.receive_instance(1, decode(m)?, 400, None)?);
    }
    assert_eq!(remote.instances[0].received_state, Some(2));
    assert!(remote.instances[0].dead);
    assert!(!remote.receive_instance(1, decode(&messages[1])?, 400, None)?);
    assert_eq!(remote.received_removals, 1);
    messages.clear();
    remote.publish_creations(1, &mut messages)?;
    remote.publish_removals(&mut messages)?;
    assert!(messages.is_empty());
    assert!(remote.take_messages().is_empty());
    Ok(())
}
