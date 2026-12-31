use super::*;

#[path = "master/tests/spine_test.rs"]
mod spine;

/// 多对象 22h 只延后等待频道确认的 06 目标，确认后按原次序恢复。
#[test]
fn breakable_monster_condition_order() -> Result<()> {
    let mut pending = Assignments::default();
    let object = [0x211, 10000];
    let master = ObjectMessage::SetMaster { object, actor: 22 }.message()?;
    pending.submit(master.clone());
    let first = MonsterAICondition {
        object,
        hp: 0,
        allies: 1,
    };
    let second = MonsterAICondition {
        object: [0x211, 10001],
        hp: 2,
        allies: 2,
    };
    let packet = MonsterAICondition::messages(&[first, second])
        .next()
        .unwrap();
    for n in 0..packet.body.len() {
        assert!(MonsterAICondition::decode_body(&packet.body[..n]).is_err());
    }
    let mut invalid = packet.body.clone();
    invalid[5] = 3;
    assert!(MonsterAICondition::decode_body(&invalid).is_err());
    invalid = packet.body.clone();
    invalid.push(0);
    assert!(MonsterAICondition::decode_body(&invalid).is_err());
    let now = pending.outbound(packet).unwrap();
    assert_eq!(MonsterAICondition::decode_body(&now.body)?, [second]);
    pending.confirm(&master.body);
    assert_eq!(pending.ready[0], master);
    assert_eq!(
        MonsterAICondition::decode_body(&pending.ready[1].body)?,
        [first]
    );
    Ok(())
}

/// 模拟两次交接、同号不同域和拒绝后恢复。确认前禁止发布本机刚接管对象的动作与销毁。
#[test]
fn confirm_before_baseline() -> Result<()> {
    let mut q = Assignments::default();
    let object = [passive_network(0), 10000];
    let stale = ObjectMessage::SetMaster {
        object: [0x211, 10000],
        actor: 22,
    }
    .message()?;
    let give = ObjectMessage::SetMaster { object, actor: 22 }.message()?;
    let take = ObjectMessage::SetMaster { object, actor: 11 }.message()?;
    let end = ObjectMessage::Destroy(object).message()?;
    q.submit(stale);
    q.submit(give.clone());
    q.died(10000);
    q.submit(take.clone());
    assert!(q.outbound(end.clone()).is_none());
    assert!(
        q.outbound(ObjectMessage::Destroy([0xf001, 10000]).message()?)
            .is_some()
    );
    q.confirm(&give.body);
    q.confirm(&give.body);
    assert_eq!(q.ready, std::slice::from_ref(&give));
    q.confirm(&take.body);
    assert_eq!(q.ready, [give, take, end]);
    Ok(())
}
