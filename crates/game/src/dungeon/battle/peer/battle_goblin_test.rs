/// 旧式怪物即使本次没有攻击目标也推进检查时间。首次检查、取余边界和回绕独立验证。
#[test]
fn goblin_attack_clock() -> Result<()> {
    let (_, _, mut battle, _) = fixture()?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.data.delay, Some(1500));
    assert!(m.data.action.is_none());
    let start = i32::MAX - 3001;
    m.created = start;
    m.next_attack = start;
    assert!(!m.attack_check(start + 2999, || panic!()));
    assert!(m.attack_check(start + 3000, || 0));
    assert_eq!(m.next_attack, start.wrapping_add(4350));
    assert!(!m.attack_check(m.next_attack - 1, || panic!()));
    assert!(m.attack_check(m.next_attack, || 599));
    assert_eq!(m.next_attack, start.wrapping_add(5999));
    Ok(())
}

/// 用真实怪物和地图的虚拟通行区制造左墙。受阻后不能因下一次位移不足半像素反复起步。
#[test]
fn monster_walk_wall() -> Result<()> {
    let (_, mut room, mut battle, _) = fixture()?;
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    room.collision.virtual_movable_area = vec![[x, y - 20, 100, 80]];
    let mut switches = 0;
    let mut retreats = 0;
    for now in 1..=1000 {
        let before = m.state;
        m.move_to(&room.collision, [x - 30, y, 0], 1, now)?;
        switches += usize::from(m.state != before);
        retreats += usize::from(m.position()[0] != x);
    }
    assert_eq!((switches, retreats), (0, 0));
    assert_eq!(m.walking_velocity, [0.; 2]);
    // 斜向沿墙行走时仅保留可通行轴，转身离开墙面应立即恢复水平速度。
    for now in 1001..=1500 {
        m.move_to(&room.collision, [x - 30, y + 40, 0], 1, now)?;
        assert_eq!((m.position()[0], m.walking_velocity[0], m.state), (x, 0., State::Moving));
    }
    assert!(m.position()[1] > y);
    m.move_to(&room.collision, [x + 30, y, 0], 100, 1600)?;
    assert!(m.position()[0] > x);
    Ok(())
}

/// 信徒状态 4 选择停步后冻结方向，到期后切到 5。中间更新不得重复抽取随机数。
#[test]
fn monster_walk_direction_clock() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    let mut info = battle.monsters[0].info.clone();
    info.monster_index = 260;
    info.monster_level = 29;
    info.monster_unique_id += 1;
    info.is_box_monster = 1;
    let origin = [300, 180, 0];
    battle.release_box_monster(&pvf, &room, info, origin, 0)?;
    let m = battle.monsters.last_mut().unwrap();
    let map = &room.collision;
    let target = [600, 280, 0];
    let mut draws = [80, 0, 0, 0].into_iter();
    m.change_native_ai_mode(4, 334)?;
    assert_eq!(m.native_mode_walk(map, Some(target), 334, || draws.next().unwrap())?, Walk::Direction([0; 2]));
    assert!(m.pending_walk(635).is_none());
    for now in 334..=634 {
        assert_eq!(m.native_mode_walk(map, Some(target), now, || panic!())?, Walk::Direction([0; 2]));
    }
    m.advance_pursuit_mode(true, 668, 1, || 0)?;
    assert_eq!(m.native_mode_walk(map, Some(target), 668, || 0)?, Walk::Direction([1, 1]));
    assert!(m.pending_walk(1069).is_none());
    assert_eq!(m.native_mode_walk(map, Some(origin), 1068, || panic!())?, Walk::Direction([1, 1]));
    Ok(())
}

/// 目标移动间歇与怪物短暂同格，间隔内不重选方向、不因经过旧坐标而换成待机。
#[test]
fn monster_walk_tracking() -> Result<()> {
    let (_, room, mut battle, _) = fixture()?;
    let m = &mut battle.monsters[0];
    let map = &room.collision;
    let [x, y, _] = m.position();
    let next = (x / 16 + 1) * 16;
    let mut previous = 0;
    for now in [0, 1, 50, 120, 230, 280, 300, 333, 350, 350, 399, 400] {
        let mut draws = 0;
        let step = m.tracking_walk(map, [next, y, 0], now, || {
            draws += 1;
            0
        });
        assert_eq!(draws, if now == 0 { 3 } else { 0 });
        assert_eq!(step, Walk::Direction([1, 0]));
        m.animation.advance(now)?;
        m.move_to(map, step, now - previous, now)?;
        assert_eq!(m.state, State::Moving);
        assert_eq!(m.animation.frame, Some((now / 333) as usize));
        previous = now;
    }
    assert!(m.position()[0] > next);
    let stop = m.tracking_walk(map, m.position(), 401, || 0);
    assert_eq!(stop, Walk::Direction([0, 0]));
    m.move_to(map, stop, 1, 401)?;
    assert_eq!(m.state, State::Waiting);
    assert_eq!(m.tracking_walk(map, [x, y, 0], 1401, || panic!()), stop);
    assert_eq!(m.tracking_walk(map, [x, y, 0], 1402, || 0), Walk::Direction([-1, 0]));
    m.set_master(Some(22), 1402);
    assert!(m.pending_walk(1402).is_none());
    m.tracking_walk(map, [x, y, 0], 1402, || 0);
    m.switch(State::Attack(0), 1402)?;
    assert!(m.pending_walk(1402).is_none());
    Ok(())
}

/// 固定 501D15 的方向命令，排除模式 4 的 20% 停步分支，仍由正式时钟推进移动和换模式。
fn commit_goblin_walk(m: &mut Monster, now: i32) -> Result<()> {
    m.change_native_ai_mode(4, now)?;
    assert_eq!(m.movement_rate(), 330);
    let walk = m.choose_walk(walking::Mode::Approach, [1, 0], now, || 999);
    assert_eq!(walk, Walk::Direction([1, 0]));
    Ok(())
}

/// 丢失目标时保持已提交的方向，只有 5018D5 再次到期后 849A6D 才转入巡逻。
#[test]
fn monster_walk_vision() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    battle.install_control(11, None, 0);
    let [x, y, _] = battle.monsters[0].position();
    let mut player = actor(&pvf, 11, [x + 120, y, 0])?;
    player.runtime.attack_enabled = false;
    let map = &room.collision;
    battle.update(&mut player, map, 999, &[])?;
    assert!(battle.monsters[0].control.target.is_none());
    commit_goblin_walk(&mut battle.monsters[0], 1000)?;
    battle.update(&mut player, map, 1000, &[])?;
    let m = &battle.monsters[0];
    assert_eq!(m.state, State::Moving);
    assert!(m.control.target.is_some());
    let limit = m.sight.unwrap() * 2;
    player.runtime.physics.axes[0].position = (x + limit) as f32;
    for now in [0, 16, 16, 332, 332] {
        battle.update(&mut player, map, 1000 + now, &[])?;
        let m = &battle.monsters[0];
        assert!(m.control.target.is_none());
        assert_eq!(m.native_ai_mode.mode, 4);
        assert_eq!(m.state, State::Moving);
        assert_eq!(m.animation.frame, Some((now / (10000 / 33)) as usize));
    }
    battle.update(&mut player, map, 1333, &[])?;
    assert_eq!(battle.monsters[0].native_ai_mode.mode, 13);
    assert_eq!(battle.monsters[0].movement_rate(), 291);
    Ok(())
}

/// 未声明攻击间隔时，动作冷却尚未结束就算在前方攻击范围内也不能反复抽取、停步。
#[test]
fn monster_walk_cooldown() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    Arc::get_mut(&mut m.data).unwrap().delay = None;
    // 以首次选敌为起点保留一秒动作冷却。
    m.next_attack = 2000;
    commit_goblin_walk(m, 1000)?;
    let [x, y, _] = m.position();
    let mut player = actor(&pvf, 11, [x + 40, y, 0])?;
    player.runtime.attack_enabled = false;
    for now in 0..=400 {
        for _ in 0..2 {
            battle.update(&mut player, &room.collision, 1000 + now, &[])?;
            let m = &battle.monsters[0];
            assert_eq!(m.state, State::Moving, "t={now}");
            assert_eq!(m.animation.frame, Some((now / (10000 / 33)) as usize));
        }
    }
    Ok(())
}

/// 7ABC10 的目的地更新和 501948 的重选方向独立。新命令替代未到期的方向，近轴依接令点裁剪。
#[test]
fn monster_walk_script() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    let path = "monster/newmonsters/aradman/grim_neuer/grim_neuer.mob";
    let doc = Doc::parse(&pvf.read(path)?)?;
    let m = &mut battle.monsters[0];
    Arc::get_mut(&mut m.data).unwrap().action =
        ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
    m.destination_mode = Some(0);
    let map = &room.collision;
    m.position = [500., 180., 0.];
    let goal = m.destination(Some(([523, 179, 0], 0, true)), map, 0, || 0);
    assert_eq!(goal, [523, 179, 0]);
    let right = m.tracking_walk(map, goal, 0, || 299);
    assert_eq!(right, Walk::Direction([1, 0]));
    m.move_to(map, right, 400, 400)?;
    assert_eq!(m.position(), [517, 180, 0]);
    assert_eq!(m.tracking_walk(map, goal, 499, || panic!()), right);
    let goal = m.destination(Some(([480, 180, 0], 0, true)), map, 500, || 0);
    let left = m.tracking_walk(map, goal, 500, || 0);
    assert_eq!(left, Walk::Direction([-1, 0]));
    assert_eq!(m.pending_walk(800), Some(left));
    assert_eq!(m.pending_walk(801), None);
    Ok(())
}

/// 同样的经过时间切成不同长度，检查斜走转直行、停步和动画帧，包括同毫秒多次重绘。
#[test]
fn monster_walk_cadence() -> Result<()> {
    let (_, room, battle, _) = fixture()?;
    let base = &battle.monsters[0];
    let [x, y, _] = base.position();
    let mut reference = None;
    for fps in [1000, 30, 60, 144, 600, 2000] {
        let mut m = Monster::spawn(base.data.clone(), base.info.clone(), base.position(), true, 0)?;
        let mut samples = Vec::new();
        let mut previous = 0;
        for n in 0..=fps * 3 {
            let now = n * 1000 / fps;
            m.animation.advance(now)?;
            m.move_to(&room.collision, [x + 100, y + 13, 0], now - previous, now)?;
            previous = now;
            if n % (fps / 2) == 0 {
                samples.push((m.position(), m.state, m.animation.frame, m.walking_velocity));
            }
        }
        assert_eq!(m.position(), [x + 100, y + 13, 0]);
        assert_eq!(m.state, State::Waiting);
        assert_eq!(&samples, reference.get_or_insert_with(|| samples.clone()), "fps={fps}");
    }
    Ok(())
}

/// 505E20 完整函数的最终方向。同格停止，跨越相邻格即能移动，保持距离先调整目标列。
#[test]
fn monster_approach_path() -> Result<()> {
    let (_, room, mut battle, _) = fixture()?;
    let m = &mut battle.monsters[0];
    for (x, tx, ty, keep, expected) in [
        (500, 511, 180, None, [0, 0]), (500, 512, 180, None, [1, 0]),
        (527, 512, 180, None, [0, 0]), (528, 512, 180, None, [-1, 0]),
        (500, 500, 179, None, [0, -1]), (500, 500, 191, None, [0, 0]),
        (500, 500, 192, None, [0, 1]), (500, 512, 180, Some(40), [-1, 0]),
        (500, 556, 180, Some(40), [-1, 0]), (500, 557, 180, Some(40), [0, 0]),
        (500, 444, 180, Some(40), [1, 0]), (500, 443, 180, Some(40), [0, 0]),
    ] {
        m.position = [x as f32, 180., 0.];
        Arc::get_mut(&mut m.data).unwrap().keep_distance = keep;
        let step = m.approach_direction(&room.collision, [tx, ty, 0]);
        assert_eq!(step, expected, "{x} {tx} {ty} {keep:?}");
    }
    Ok(())
}

/// 洛兰移动 ANI 的 100 毫秒帧在模式 4 按 33% 播放。模拟一毫秒更新两次，检查位置与帧进度。
#[test]
fn goblin_same_millisecond_walk() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    battle.install_control(11, None, 0);
    let [x, y, _] = battle.monsters[0].position();
    let mut player = actor(&pvf, 11, [x + 120, y, 0])?;
    player.runtime.controlling = true;
    player.runtime.attack_enabled = false;
    player.runtime.damage.clock = || 0;
    player.runtime.damage.random.borrow_mut().seed = 123;
    let map = &room.collision;
    commit_goblin_walk(&mut battle.monsters[0], 1000)?;
    battle.update(&mut player, map, 1000, &[])?;
    let mut switches = 0;
    let mut frames = Vec::new();
    for now in 1..=1999 {
        battle.update(&mut player, map, 1000 + now, &[])?;
        let m = &battle.monsters[0];
        let before = (m.state, m.animation.frame, m.position, m.walking_velocity);
        battle.update(&mut player, map, 1000 + now, &[])?;
        let m = &battle.monsters[0];
        if before != (m.state, m.animation.frame, m.position, m.walking_velocity) {
            switches += 1;
        }
        if (now - 1) % 333 == 0 {
            frames.push(m.animation.frame);
        }
    }
    let m = &battle.monsters[0];
    assert_eq!(switches, 0, "frames={frames:?} state={:?}", m.state);
    assert_eq!(m.state, State::Moving);
    assert_eq!(m.animation.speed_percent, 33.);
    assert_eq!(frames, [0, 1, 2, 3, 4, 5, 0].map(Some));
    assert!((m.walking_velocity[0] - 47.19).abs() < 0.001);
    assert_eq!(m.position()[0], x + crate::physics::round_coordinate(47.19 * 1.999));
    Ok(())
}

/// 04 的平面速度在 ±5 以内仍然待机。相同走路状态不能重置已经进入的帧。
#[test]
fn goblin_peer_walk_clock() -> Result<()> {
    let (pvf, room, mut peer, group) = fixture()?;
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 22, [180, 60, 0])?;
    let map = &room.collision;
    let m = &peer.monsters[0];
    let standing = m.state_packet();
    let mut packet = MotionPacket {
        object: m.identity(),
        owner: [0x111, 11],
        room: [0; 2],
        position: m.position,
        velocity: [-42.9, 0., 0.],
        acceleration: [0; 3],
        remaining: [0; 3],
        direction: 0,
    };
    assert!(peer.receive_object(11, ObjectMessage::Motion(packet), map)?);
    assert_eq!(peer.monsters[0].animation.speed_percent, 30.);
    peer.update(&mut local, map, 334, &[])?;
    packet.velocity = [35.7, 28.5, 0.];
    assert!(peer.receive_object(11, ObjectMessage::Motion(packet), map)?);
    assert!(peer.receive_object(11, ObjectMessage::State(standing), map)?);
    assert_eq!(peer.monsters[0].animation.frame, Some(1));
    packet.velocity = [5., -5., 0.];
    assert!(peer.receive_object(11, ObjectMessage::Motion(packet), map)?);
    assert_eq!(peer.monsters[0].state, State::Waiting);
    assert_eq!(peer.monsters[0].animation.speed_percent, 100.);
    packet.velocity = [0., -5.1, 0.];
    assert!(peer.receive_object(11, ObjectMessage::Motion(packet), map)?);
    assert_eq!(peer.monsters[0].state, State::Moving);
    Ok(())
}

/// 状态 0 以移动倍率推进直行和斜行，状态 8 按攻击倍率播放，切换受击不能继承攻击速率。
#[test]
fn goblin_action_rates() -> Result<()> {
    let (_, room, mut battle, _) = fixture()?;
    let m = &mut battle.monsters[0];
    let start = m.position();
    let [x, y, _] = start;
    assert!(m.follow(&room.collision, [x + 50, y, 0], 100)?);
    assert!((m.walking_velocity[0] - 42.9).abs() < 0.001);
    assert_eq!(m.position()[0], x + 4);
    assert!(m.follow(&room.collision, [x + 50, y + 20, 0], 100)?);
    assert!((m.walking_velocity[0] - 35.7).abs() < 0.001);
    assert!((m.walking_velocity[1] - 28.5).abs() < 0.001);
    m.switch(State::Attack(0), 200)?;
    assert_eq!(m.animation.speed_percent, 40.);
    m.switch(State::Knockback(0), 210)?;
    assert_eq!(m.animation.speed_percent, 100.);
    Ok(())
}

/// 4C221C 的加值只用于打断攻击的那一次。再击同一已浮空目标仍读原 ATK。
#[test]
fn goblin_counter_launch() -> Result<()> {
    let (_, _, mut host, group) = fixture()?;
    host.install_control(11, Some(group), 0);
    let m = &mut host.monsters[0];
    let attack = AttackInfo {
        damage_reaction: 2,
        lift_up: 400,
        hit_integer: 0,
        ..Default::default()
    };
    m.switch(State::Attack(0), 0)?;
    for (now, expected) in [(0, 450), (16, 400)] {
        m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, now)?;
        let packet = m.state_packet();
        assert_eq!(packet.state, 4);
        assert_eq!(packet.arguments[4], expected);
    }
    Ok(())
}

/// 洛兰 1 级哥布林使用真实恢复值。暂停结束才开始计时，连击切换主体并从本次命中重新计时。
#[test]
fn goblin_hit_recovery() -> Result<()> {
    let (pvf, room, mut host, group) = fixture()?;
    host.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [180, 60, 0])?;
    let attack = AttackInfo {
        hit_scale: 1.,
        hit_integer: 90,
        hit_attack_type: 0,
        ..Default::default()
    };
    let m = &mut host.monsters[0];
    m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 0)?;
    let State::Knockback(i) = m.state else {
        panic!("missing knockback")
    };
    assert_eq!(m.reaction.runtime.knockback_duration_ms, 375);
    let pos = m.position();
    for now in [89, 90, 106] {
        host.update(&mut player, &room.collision, now, &[])?;
        let m = &host.monsters[0];
        assert_eq!(m.position() == pos, now <= 90);
        assert_eq!(m.state, State::Knockback(i));
    }
    let m = &mut host.monsters[0];
    m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 106)?;
    assert_eq!(m.state, State::Knockback(1 - i));
    for now in [196, 465, 570, 571] {
        host.update(&mut player, &room.collision, now, &[])?;
        let m = &host.monsters[0];
        assert_eq!(
            m.state,
            if now < 571 {
                State::Knockback(1 - i)
            } else {
                State::Waiting
            }
        );
        assert_eq!(m.reaction.axes.is_some(), now < 571);
        assert!(!host.open());
    }
    Ok(())
}

/// 原控制者在硬直中掉线，继任者沿 04 的实时位置、速度和剩余时间继续，不能重新开始 375 毫秒。
#[test]
fn goblin_takeover_during_hit() -> Result<()> {
    let (pvf, room, mut peer, group) = fixture()?;
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 22, [180, 60, 0])?;
    let map = &room.collision;
    let m = &mut peer.monsters[0];
    let id = m.identity();
    let pos = m.position;
    let mut motion = MotionPacket {
        object: id,
        owner: [0x111, 11],
        room: [0; 2],
        position: pos,
        velocity: [400., 0., 0.],
        acceleration: [-2666, 0, 0],
        remaining: [150, 0, 0],
        direction: 0,
    };
    let hit = || {
        ObjectMessage::State(SetStatePacket {
            network_id: id[0],
            object_id: id[1],
            state: 3,
            arguments: vec![0, 100, 0, 0, 0],
        })
    };
    assert!(peer.receive_object(11, hit(), map)?);
    assert!(peer.receive_object(11, ObjectMessage::Motion(motion), map)?);
    peer.update(&mut local, map, 100, &[])?;
    motion.position[0] += 26.;
    motion.velocity[0] = 133.4;
    motion.remaining[0] = 50;
    assert!(peer.receive_object(11, ObjectMessage::Motion(motion), map)?);
    peer.reset_peer();
    assert!(peer.receive_object(11, hit(), map)?);
    assert!(peer.receive_object(11, ObjectMessage::Motion(motion), map)?);
    assert!(peer.retain_control(None));
    peer.update(&mut local, map, 150, &[])?;
    let m = &peer.monsters[0];
    assert_eq!(m.master(), Some(22));
    assert!(m.position[0] > motion.position[0]);
    assert_eq!(m.reaction.axes.unwrap()[0].velocity, 0.);
    peer.update(&mut local, map, 374, &[])?;
    assert_eq!(peer.monsters[0].state, State::Knockback(0));
    peer.update(&mut local, map, 375, &[])?;
    assert_eq!(peer.monsters[0].state, State::Waiting);
    Ok(())
}

/// 双端从真实洛兰地图加载。经过可靠报文的重复投递，站立受击、浮空、着地、起身都由原控制端推进。
#[test]
fn goblin_reaction_sync() -> Result<()> {
    check_reaction_sync(3, 0, 1, 1, &[0, 1, 2, 2, 3, 4])
}
