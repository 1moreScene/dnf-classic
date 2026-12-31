//! 05h 发送失败、队列开关和回包确认各自独立。
use super::*;

/// 失败时仍可重试，成功后只能提交一次。回包只确认同一状态。
#[test]
fn flush_only_after_submission() -> Result<()> {
    let mut queue = StateRequestQueue::new(ObjectFlags::CHARACTER.0);
    let state = CharacterState::Down;
    assert!(queue.addSetStatePacket(state, vec![-1, 0, 128], 1, true, false));
    queue.setEnableChangeState(false);
    assert!(!queue.addSetStatePacket(CharacterState::Dead, vec![], 2, false, true));
    assert!(
        queue
            .flushSetStatePacket(|_| anyhow::bail!("模拟提交失败"))
            .is_err()
    );
    assert_eq!(queue.getSendState(), Some(state));
    assert!(!queue.unsent().unwrap().sent);
    let submitted = queue.flushSetStatePacket(|request| {
        assert_eq!(request.arguments, [-1, 0, 128]);
        Ok(())
    })?;
    assert_eq!(submitted.unwrap().state, state);
    assert_eq!(queue.getSendState(), Some(state));
    assert!(queue.unsent().is_none());
    assert!(queue.flushSetStatePacket(|_| panic!("重复提交"))?.is_none());
    queue.acknowledge(CharacterState::Standing);
    assert_eq!(queue.getSendState(), Some(state));
    queue.acknowledge(state);
    assert_eq!(queue.getSendState(), None);
    Ok(())
}

/// 强制位仅跳过控制判断，不能绕过待死亡保护或更高优先级。
#[test]
fn priority_and_forced_requests() {
    let mut queue = StateRequestQueue::new(ObjectFlags::MONSTER.0);
    assert!(!queue.addSetStatePacket(CharacterState::Down, vec![], 2, false, false));
    assert!(queue.addSetStatePacket(CharacterState::Down, vec![], 2, false, true));
    assert!(!queue.addSetStatePacket(CharacterState::Standing, vec![], 1, true, true));
    assert!(queue.addSetStatePacket(CharacterState::Dead, vec![], 2, true, false));
    assert!(!queue.addSetStatePacket(CharacterState::Standing, vec![1], 3, true, true));
    assert_eq!(queue.getSendState(), Some(CharacterState::Dead));
}
