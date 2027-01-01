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
    let ready = deal.wrapping_add(w.cards_at - w.deal_at);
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
    let mut w = ResultWindow::new(&assets, ClearReward::default(), 0, Defeated::default())?;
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
    let mut w = ResultWindow::new(
        &assets,
        ClearReward::parse(&reward.body()?)?,
        1,
        Defeated::default(),
    )?;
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

/// 35 的 46 字节经验头保留全部分项，显示和入账都不能重复累加组队值。
#[test]
fn clear_reward_header() -> Result<()> {
    let fields = [1000_u32, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
    let mut wire = ClearReward::default().body()?;
    for (i, field) in fields.into_iter().enumerate() {
        let at = 1 + 4 * i + usize::from(i >= 4);
        wire[at..at + 4].copy_from_slice(&field.to_le_bytes());
    }
    wire[17] = 4;
    let mut reward = ClearReward::parse(&wire)?;
    assert_eq!(reward.body()?, wire);
    assert_eq!(reward.bonuses()?, [10, 20, 90, 30, 100, 90, 130, 80]);
    assert_eq!(reward.total()?, 1530);
    let mut invalid = wire.clone();
    invalid[46] = 1;
    assert!(ClearReward::parse(&invalid).is_err());
    invalid[46] = 0;
    invalid[47] = 3;
    assert!(ClearReward::parse(&invalid).is_err());
    let mut variable = wire.clone();
    variable[55] = 1;
    variable.splice(56..56, [1; 8]);
    assert_eq!(ClearReward::parse(&variable)?, reward);
    reward.party = 1001;
    assert!(reward.total().is_err());
    reward.party = 0;
    reward.item = u32::MAX;
    assert!(reward.total().is_err());
    Ok(())
}

/// 以最后一个有效席位的成功应答为起点，重播和中途离队不能延长半秒期限。
#[test]
fn all_seats_confirmed() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    for cost in [0, 10] {
        for leaves in [false, true] {
            let mut reward = ClearReward {
                cost,
                ..Default::default()
            };
            for i in [0, 2] {
                reward.free[i].push((0, 1));
            }
            let mut w = ResultWindow::new(&assets, reward, 0, Defeated::default())?;
            w.update(0);
            let ready = open_cards(&mut w, 0);
            w.confirm([255, 0, 255, 255]);
            w.confirm_paid([255, 255, 0, 255], Default::default());
            assert_eq!(w.closed, None);
            w.update(ready + 100);
            if leaves {
                w.retain_seats(|i| i == 0);
            } else {
                w.confirm([2, 0, 255, 255]);
                w.confirm_paid(w.paid, Default::default());
                if cost > 0 {
                    assert_eq!(w.closed, None);
                    w.confirm_paid([255, 2, 0, 255], Default::default());
                }
            }
            assert_eq!(w.closed, Some(w.cards_at + 100));
            w.update(ready + 599);
            w.confirm_paid(w.paid, Default::default());
            assert_eq!(w.stage(), "revealed");
            assert_eq!(w.cards_end(), w.cards_at + 600);
            assert_eq!(w.update(ready + 600), None);
            assert_eq!(w.stage(), "finished");
        }
    }
    Ok(())
}

/// 保留首房的击杀记录并装入哈穆林实际领主房，核对 38、50、35 和宽屏绘制与原程序采样值。
#[test]
fn reward_chest_frames() -> Result<()> {
    use crate::canvas::Canvas;
    use dnf_protocol::dungeon::{
        CITRIS_NOTIFICATION_50, CLEAR_REWARD, MONSTER_DIED, MapInfo, MonsterDied,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let (mut dungeon, mut active) =
        crate::dungeon::benchmark_room::setup_level(&mut assets, 0, 8, (7, 51), 27675, 60)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    for (i, (kind, marks)) in [
        (0, 255),
        (1, 1),
        (1, 1),
        (1, 2),
        (1, 3),
        (1, 4),
        (1, 5),
        (2, 6),
    ]
    .into_iter()
    .enumerate()
    {
        if kind == 2 {
            // 先收到非 MOB 的印记同步，此后未增加印记的超级精英不能入列。
            let notice = Frame {
                kind: 0,
                opcode: CITRIS_NOTIFICATION_50,
                body: vec![6],
            };
            dungeon.battle_frame(&mut assets, &notice, 0, &mut active)?;
        }
        let info = &mut dungeon.combat.battle.monsters[i].info;
        info.monster_type = kind;
        let died = MonsterDied {
            uid: info.monster_unique_id,
            drops: vec![],
            marks,
            boss: None,
        };
        let f = Frame {
            kind: 0,
            opcode: MONSTER_DIED,
            body: died.body()?,
        };
        dungeon.battle_frame(&mut assets, &f, 0, &mut active)?;
        assert!(
            dungeon
                .battle_frame(&mut assets, &f, 0, &mut active)?
                .is_none()
        );
    }
    let maps = MapCatalog::load(&assets.pvf)?;
    let (rows, _) = maps.monster_rows(&dungeon.entry, 6423, 1, 10020, &[])?;
    let uid = rows
        .iter()
        .find(|m| m.monster_type == 3 && m.monster_index == 1077)
        .unwrap()
        .monster_unique_id;
    let room = dungeon.entry.loading_room()?;
    room.map_index = 6423;
    room.gates.clear();
    let map = &maps.maps[&room.map_index];
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &map.path, &map.map)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    data.map_index = room.map_index;
    data.monsters = rows;
    dungeon.world = MapScene::load_dungeon(&mut assets, &maps, room)?;
    dungeon.combat = combat::RoomCombat::load(&mut assets, &maps, room, false, 0)?;
    dungeon
        .combat
        .battle
        .install_control(active.actor_id, None, 0);
    let f = Frame {
        kind: 0,
        opcode: MONSTER_DIED,
        body: MonsterDied {
            uid,
            marks: 6,
            drops: vec![],
            boss: None,
        }
        .body()?,
    };
    dungeon.battle_frame(&mut assets, &f, 0, &mut active)?;
    let mut reward = ClearReward {
        base: 1000,
        avatar: 20,
        item: 15,
        event: 40,
        event_type: 1,
        cost: 100,
        ..Default::default()
    };
    reward.free[0].push((0, 11));
    let frame = Frame {
        kind: 0,
        opcode: CLEAR_REWARD,
        body: reward.body()?,
    };
    dungeon.battle_frame(&mut assets, &frame, 0, &mut active)?;
    let mut w = dungeon.combat.window.take().unwrap();
    let roster = w.chest_state();
    assert!(roster["boss"].is_string());
    assert_eq!(roster["champions"].as_array().unwrap().len(), 5);
    assert_eq!(w.deal_at, 12160);
    assert_eq!(w.cards_at - w.deal_at, 3940);
    for (name, time) in [
        ("avatar", wall_ms(EXPERIENCE + 1500)),
        ("event", wall_ms(EXPERIENCE + 2500)),
        ("total", w.total_at() + 80),
        ("rows", w.deal_at + 320),
        ("transfer", w.deal_at + 700),
        ("glitter", w.deal_at + 2100),
        ("divide", w.deal_at + 3060),
    ] {
        w.elapsed = time;
        let mut scene = dungeon.scene(&mut assets, &mut font, &active)?;
        let first = scene.document().controls.len();
        let mut panel = Panel {
            scene: &mut scene,
            assets: &mut assets,
            opacity: 255,
        };
        if time < w.deal_at {
            panel.score(&w, &Default::default(), 0)?;
        } else {
            panel.deal(&w, &mut font)?;
        }
        let mut sprites = vec![];
        let mut numbers = vec![];
        let mut names = vec![];
        for (i, c) in scene.document().controls.iter().enumerate().skip(first) {
            match c.parameters()? {
                Parameters::Image(image) => sprites.push((
                    image.sprite.path,
                    image.sprite.frame,
                    c.position,
                    scene.state(ControlId(i))?.alpha,
                )),
                Parameters::NumberSet(n) => numbers.push((n.first_frame, n.value)),
                Parameters::Text(_) if c.name == "reward-name" => names.push(c.position),
                _ => {}
            }
        }
        let has = |f, pos, a| sprites.contains(&(REWARD.into(), f, pos, a));
        match name {
            "avatar" => {
                for frame in [187, 172] {
                    assert!(sprites.iter().any(|(p, f, ..)| p == RESULT && *f == frame));
                }
                assert!(numbers.contains(&(161, 20)));
            }
            "event" => assert!(numbers.contains(&(161, 40)) && numbers.contains(&(161, 15))),
            "total" => assert!(numbers.contains(&(150, 1075))),
            "rows" => assert_eq!(
                names,
                [[133, 140], [133, 184], [133, 215], [133, 246], [133, 277]]
            ),
            "transfer" => {
                assert!(names.contains(&[208, 184]));
                assert!(
                    sprites
                        .iter()
                        .any(|(_, _, pos, a)| *pos == [180, 177] && *a == 142)
                );
                assert!(
                    sprites
                        .iter()
                        .any(|(_, _, pos, a)| *pos == [105, 186] && *a == 255)
                );
                assert!(has(0, [0, 0], 127));
            }
            "glitter" => assert!(has(58, [175, 20], 111) && has(54, [0, 0], 170)),
            "divide" => assert!(has(45, [121, 103], 127) && has(124, [218, 356], 21)),
            _ => unreachable!(),
        }
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = std::env::var_os("DNF_RESULT_FRAMES") {
            canvas.save(&std::path::PathBuf::from(dir).join(format!("{name}.png")))?;
        }
    }
    Ok(())
}
