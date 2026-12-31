use super::*;
/// 54EA47 的 STUCK 在重置普通计时后直接返回，不刷新空中计时。
#[test]
fn score_chain_clocks() {
    let mut score = Score::default();
    score.spawn(2);
    score.contact(11, 0, false, false);
    assert_eq!(score.display(0), None);
    score.contact(11, 100, true, false);
    assert_eq!(score.combo_counts(), [2, 1]);
    assert_eq!(score.display(101), Some((2, 1)));
    score.contact(11, 1100, false, true);
    assert_eq!(score.display(1100), Some((2, 1000)));
    score.tick(1600);
    assert_eq!(score.combo_counts(), [2, 0]);
    assert_eq!(
        score.pending,
        [ScorePacket {
            actor: 11,
            category: 2,
            amount: 1
        }]
    );
    assert_eq!(score.report(1).style, 7);
    score.tick(2600);
    assert_eq!(score.combo_counts(), [0, 0]);
    assert_eq!(score.display(3099), Some((2, 2999)));
    assert_eq!(score.display(3100), None);
    score.contact(11, 3200, true, false);
    assert_eq!(score.display(3200), Some((1, 0)));
    score.contact(11, 4200, true, true);
    score.tick(4700);
    assert_eq!(score.combo_counts(), [1, 0]);
    score.tick(5699);
    assert_eq!(score.combo_counts(), [1, 0]);
    score.tick(5700);
    assert_eq!(score.combo_counts(), [0, 0]);
    assert_eq!(score.pending.len(), 2);
}

/// 操作与技巧共用全队分项，只有明细取人均值。连击在计时结束时才生效。
#[test]
fn contributions() {
    let mut score = Score::default();
    score.spawn(10);
    for _ in 0..5 {
        score.contact(4, 0, false, false);
    }
    score.tick(1499);
    assert_eq!(score.report(2).style, 0);
    score.tick(1500);
    score.add(4, 3, 1);
    score.add(7, 4, 1);
    score.add(7, 5, 1);
    score.add(7, 6, -1);
    score.add(4, 6, -1);
    let result = score.report(2);
    // 两次受击，4.5 和 8.5 分分别换算成 6% 和 12%，不能用网络整数分数反推。
    assert_eq!(score.quest_metrics(), [2, 6, 12]);
    assert_eq!(
        (result.style, result.technic, result.hit_adjustment),
        (4, 8, -1)
    );
    assert_eq!(result.categories, [2, 0, 0, 2, 1, 1]);
    assert_eq!(PlayResult::score(&result.body()).unwrap(), 11);
}
