//! 受体换房与挂接来源各自有独立生命周期。
use super::*;

/// 固定一条非百分比能力变化，按来源和起点构造不同实例。
fn modifier(source: Key, start: i32, duration: i32) -> Modifier {
    Modifier {
        order: 0,
        source: Some(source),
        change: ChangeStatus {
            kind: 0,
            percent: false,
            value: 1.,
        },
        info: AppendageInfo::new(start, duration),
    }
}

/// 房间内保留常驻项，计时溢出和恰好到期时只移除超时项。
#[test]
fn duration_and_wrap() {
    let mut list = Appendages::default();
    let actor = Key::Character([1, 2]);
    let start = i32::MAX - 1;
    list.modifiers
        .extend([modifier(actor, start, 0), modifier(actor, start, 3)]);
    list.expire_modifiers(i32::MIN);
    assert_eq!(list.timed_statuses(i32::MIN).next().unwrap().1, 1);
    list.expire_modifiers(i32::MIN + 1);
    assert_eq!(list.modifiers.len(), 1);
    assert_eq!(list.timed_statuses(i32::MIN + 1).count(), 0);
    list.change_room(i32::MIN + 1);
    assert!(list.modifiers.is_empty());
}

/// 移除来源后保留有效期，房间复用原编号不能删除旧效果。
#[test]
fn source_and_expiration_are_independent() {
    let actor = Key::Character([1, 2]);
    let monster = Key::Monster([3, 4]);
    let mut list = Appendages::default();
    list.modifiers.extend([
        modifier(actor, 0, 10),
        modifier(monster, 1, 10),
        modifier(actor, 0, 9),
    ]);
    list.change_room(9);
    assert_eq!(list.modifiers.len(), 2);
    let change = list.modifiers[0].change.clone();
    list.remove_changes(monster, std::slice::from_ref(&change));
    assert_eq!(list.modifiers.len(), 2);
    list.remove_changes(actor, &[change]);
    assert_eq!(list.modifiers.len(), 1);
    assert_eq!(list.modifiers[0].getSource(), None);
    assert_eq!(list.modifiers[0].info.remaining(9), Some(2));
    list.expire_modifiers(11);
    assert!(list.modifiers.is_empty());
}

/// 到期边界保持有符号比较。常驻和负期限都不能显示正数倒计时。
#[test]
fn valid_time_and_remaining_are_separate() {
    let permanent = AppendageInfo::new(7, 0);
    assert!(!permanent.expired(300));
    assert_eq!(permanent.remaining(300), None);
    assert!(AppendageInfo::new(7, -1).expired(7));
    let timed = AppendageInfo::new(7, 3);
    assert_eq!(timed.getValidTime(), 3);
    assert_eq!(timed.remaining(9), Some(1));
    assert!(timed.expired(10));
    assert_eq!(timed.remaining(10), None);
}

/// 从 ACT 挂入相同行时改用新来源和本次起点，旧来源的撤销不能移除新实例。
#[test]
fn append_replaces_source_and_clock() {
    let mut list = Appendages::default();
    let actor = Key::Character([1, 2]);
    let monster = Key::Monster([3, 4]);
    let source = character(actor);
    let changes = vec![modifier(actor, 0, 10).change];
    let effect = Appendage::Change { duration: 10, changes: changes.clone() };
    list.Append(source, effect.clone(), 0);
    list.Append(Candidate { key: monster, kind: Kind::Monster(1), ..source }, effect, 9);
    assert_eq!(list.modifiers.len(), 1);
    list.remove_changes(actor, &changes);
    list.expire_modifiers(10);
    assert_eq!(list.modifiers[0].getSource(), Some(monster));
    assert_eq!(list.timed_statuses(18).next().unwrap().1, 1);
    list.expire_modifiers(19);
    assert!(!list.has_live_appendage());
}

/// 构造实际挂接需要的来源或受体快照。
fn character(actor: Key) -> Candidate {
    Candidate {
        key: actor, network: None, kind: Kind::Character(0), team: None,
        position: [0; 3], right: true, level: 1, hp: None, max: None, mp: None,
        alive: true, confused: false, master: None, ai_target: None, attack: None, velocity: None,
    }
}

/// 到期帧仅在双方仍在场时推进。退出、过门和重复更新均不得再移动目标。
#[test]
fn pull_final_step_and_early_exit() {
    let target = character(Key::Character([1, 1]));
    let source = Candidate { position: [100, 0, 0], ..character(Key::Character([1, 2])) };
    for (alive, present, room, expected) in [
        (true, true, false, Some([3, 0, 0])),
        (false, true, false, None),
        (true, false, false, None),
        (true, true, true, None),
    ] {
        let mut list = Appendages::default();
        list.Append(source, Appendage::Pull {speed: [3, 0], duration: 30}, 0);
        assert!(list.pulling());
        if room { list.change_room(29); }
        let actors = if present { std::slice::from_ref(&source) } else { &[] };
        let out = list.advance(Candidate {alive, ..target}, actors, 30, |_| true);
        assert_eq!(out.position, expected);
        assert!(!list.pulling());
        assert!(list.advance(target, actors, 30, |_| true).position.is_none());
    }
}
