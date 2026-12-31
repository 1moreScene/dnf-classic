use super::*;

/// 大帧不能跳过 72、73，应答到达才重启各阶段计时，等待时不能选牌。
fn open_cards(w: &mut ResultWindow, start: i32) -> i32 {
    let mut commands = Vec::new();
    let deal = start.wrapping_add(w.cards_at);
    w.update(deal);
    w.commands(0, &mut commands);
    assert_eq!(w.stage(), "experience");
    assert_eq!(w.choose(0), None);
    w.score_scrolled();
    w.update(deal);
    let previous = w.elapsed;
    let ready = deal.wrapping_add(DEAL);
    w.update(ready);
    w.commands(previous, &mut commands);
    assert_eq!(w.stage(), "deal");
    assert_eq!(w.choose(0), None);
    assert_eq!(w.choose_paid(0), None);
    assert_eq!(commands, [(72, vec![]), (73, vec![])]);
    w.rights([1; 4]);
    w.update(ready);
    ready
}

/// 无变化的私有应答释放选中状态，其他玩家抢到无关卡位的广播则继续等待。
#[test]
fn review_rejected_card() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut w = ResultWindow::new(&assets, ClearReward::default(), 0)?;
    w.update(0);
    let ready = open_cards(&mut w, 0);
    assert!(w.choose(0).is_some());
    let owners = [255, 1, 255, 255];
    w.confirm(owners);
    assert!(w.choose(2).is_none());
    w.confirm(owners);
    assert!(w.choose(2).is_some());
    w.confirm(owners);
    let end = ready + CARD_WAIT;
    assert!(w.update(end).is_some());
    w.confirm(owners);
    assert!(w.update(end + 1).is_none());
    assert!(!w.owners.contains(&w.seat));
    Ok(())
}

/// 真实 35 收到后，抢同一张、重复点击、落选与超时都依赖频道返回的牌号，不推测奖励归属。
#[test]
fn competing_cards() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut reward = ClearReward {
        base: 100,
        party: 25,
        rank: 5,
        channel: 10,
        ..Default::default()
    };
    reward.free[0].push((0, 11));
    reward.free[1].push((0, 22));
    let mut w = ResultWindow::new(&assets, ClearReward::parse(&reward.body()?)?, 1)?;
    let start = i32::MAX - 10;
    assert_eq!(w.update(start), None);
    assert_eq!(w.choose(1), None);
    let ready = open_cards(&mut w, start);
    assert_eq!(w.update(ready), None);
    assert_eq!(w.choose(4), None);
    assert_eq!(w.choose(1), Some((SELECT_CARD, vec![0, 1])));
    assert_eq!(w.choose(0), None);
    w.confirm([255, 0, 255, 255]);
    assert_eq!(w.choose(1), None);
    let end = ready.wrapping_add(CARD_WAIT);
    assert_eq!(w.update(end.wrapping_sub(1)), None);
    assert_eq!(w.update(end), Some((SELECT_CARD, vec![0, 2])));
    assert_eq!(w.update(end.wrapping_add(1)), None);
    w.confirm([255, 0, 1, 255]);
    assert_eq!(w.gold(w.owners[2]), Some(22));
    assert_eq!(w.update(end.wrapping_add(2)), None);
    assert_eq!(w.choose(3), None);
    assert_eq!(w.stage(), "revealed");
    assert_eq!(w.update(end.wrapping_add(CARD_SHOW + EPLP_DELAY)), None);
    assert_eq!(w.stage(), "finished");
    Ok(())
}
