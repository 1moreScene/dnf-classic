/// B47535 只累计攻击键按下沿。远端不重发，换房清空次数并保留原技巧。
#[test]
fn apc_tower_score_inputs() -> anyhow::Result<()> {
    use crate::{character::input::LogicalKey, command::CNCommandChecker};
    let attack = LogicalKey::Attack as i32;
    let jump = LogicalKey::Jump as i32;
    let mut checker = CNCommandChecker::new([attack, jump]);
    let mut score = Score::default();
    let mut peer = Score::default();
    checker.update(1, &[attack].into())?;
    checker.update(2, &[attack, jump].into())?;
    checker.update(3, &[jump].into())?;
    checker.update(4, &[attack].into())?;
    score.record_room_attacks(9, checker.take_attack_presses());
    score.record_room_attacks(9, checker.take_attack_presses());
    assert_eq!(score.pending.len(), 1);
    let packet = score.pending[0].message();
    assert!(peer.receive(ScorePacket::parse(&packet.body)?));
    assert!(!peer.receive(ScorePacket { actor: 9, category: 7, amount: -1 }));
    assert!(peer.pending.is_empty());
    assert_eq!(peer.room_attacks(9), 2);
    assert_eq!(peer.room_attacks(10), 0);
    peer.add(9, 5, 1);
    peer.reset_room_attacks();
    assert_eq!(peer.room_attacks(9), 0);
    assert_eq!(peer.counts[&9][5], 1);
    Ok(())
}
