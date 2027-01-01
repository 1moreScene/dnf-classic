use super::*;
use dnf_pvf::equipment::LotteryChoice;

/// A05360 的截取边界按 STK 整数编号计算，跳过概率和数量，保留重复物品。
#[test]
fn preview_table_boundaries() {
    let choice = |item| LotteryChoice { item, count: 2 };
    let mut rule = LotteryRule {
        upgrade: true,
        default: choice(1),
        choices: (1..=65).map(|id| (id, choice(id))).collect(),
    };
    let all = candidates(&rule, || panic!("短表不得抽取起点"));
    assert_eq!(all.len(), 66);
    assert_eq!(&all[..3], &[1, 1, 2]);
    assert_eq!(all.last(), Some(&65));
    rule.choices.push((66, choice(66)));
    // 恰好 200 个整数，起点 0 含默认项。起点 2 含第 101 号整数对应的物品。
    assert_eq!(candidates(&rule, || 100), all[..34]);
    assert_eq!(candidates(&rule, || 2), all[1..35]);
    assert_eq!(candidates(&rule, || 99), (34..=66).collect::<Vec<_>>());
}

/// A04670 一次绘制最多换一项，摇动和缩放独立于换项。碎片从首个实际绘制时刻计时。
#[test]
fn preview_frame_clock() {
    let mut roll = Roll { items: vec![1, 2, 3], ..Default::default() };
    assert_eq!(roll.advance(99), None);
    assert_eq!(roll.advance(100), Some(2));
    assert_eq!((roll.angle, roll.scale), (0.05, 0.25));
    for at in [116, 132, 148, 164, 180, 196] {
        assert_eq!(roll.advance(at), Some(2));
    }
    assert_eq!(roll.advance(200), Some(3));
    assert_eq!(roll.scale, 0.);
    assert_eq!(roll.advance(2120), Some(1));
    assert_eq!(roll.burst_elapsed(2120, 1), 0);
    assert_eq!(roll.burst_elapsed(2136, 1), 16);
    assert_eq!(roll.burst_elapsed(3000, 2), 880);
    assert_eq!(roll.burst_elapsed(3120, 2), 0);
    assert_eq!(roll.burst_elapsed(4122, 3), 0);
    assert_eq!(roll.burst_elapsed(4272, 3), 150);
}
