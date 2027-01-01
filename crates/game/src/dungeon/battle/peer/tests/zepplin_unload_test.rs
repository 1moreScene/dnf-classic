//! 多尼尔按真实地图行进入战斗。用固定种子覆盖 +6F8 的边界与两种 16h。
use super::*;

/// 让真实 92B830 第一次取余落在给定边界，第二次取值决定跳出还是直接落下。
fn seed(player: &mut PlayerCharacter, first: u32, jump: bool) {
    let value = (0..)
        .find(|&seed| {
            let mut random = crate::random::SeededRandom { seed };
            random.next_value() % 300 == first && (random.next_value() & 1 != 0) == jump
        })
        .unwrap();
    player.runtime.damage.random.borrow_mut().seed = value;
}

/// 保留真实怪物表，独立检查目标存在、控制权与场上实例数的门槛。
fn attempt(
    b: &mut Battle,
    player: &mut PlayerCharacter,
    target: bool,
    local: bool,
    now: i32,
) -> Result<()> {
    let (m, others) = b.monsters.split_first_mut().unwrap();
    let party = PartyFrame {
        map_targets: &[],
        controller: local,
        others: &[],
        before: &[],
        after: others,
        seat: 0,
        winds: &mut b.winds,
        summons: &mut b.summons,
        monster_hit: None,
        player_object_count: 0,
        projectile_count: 0,
        target_hit: &mut b.target_hit,
        equipment_hits: &mut b.equipment_hits,
        hits: &mut b.hits,
        score: &mut b.score,
    };
    m.try_zepplin_unload(player, &party, target, now)
}

/// 死亡之塔五只在场时不投放。已倒地的同伴仍占名额，读条中受击或换主不补发。
#[test]
fn zepplin_unload_gate_and_hit() -> Result<()> {
    let (pvf, _, mut host, group) = purgatory::fixture(30015, 0, 50)?;
    host.install_control(11, Some(group), 0);
    host.monsters[0].set_master(Some(11), 0);
    for i in 1..=4 {
        let (_, _, mut b, _) = purgatory::fixture(30015, i, 50)?;
        let mut ally = b.monsters.pop().unwrap();
        ally.info.monster_unique_id += u16::from(i);
        host.monsters.push(ally);
    }
    let mut local = actor(pvf, 11, [350, 180, 0])?;
    host.monsters[1].hp = 0;
    seed(&mut local, 9, false);
    attempt(&mut host, &mut local, true, true, 0)?;
    assert_eq!(host.monsters[0].casting_gauge_width(), None);
    host.monsters[1].acknowledged = true;
    attempt(&mut host, &mut local, false, true, 0)?;
    attempt(&mut host, &mut local, true, false, 0)?;
    assert_eq!(host.monsters[0].casting_gauge_width(), None);
    seed(&mut local, 10, false);
    attempt(&mut host, &mut local, true, true, 0)?;
    assert_eq!(host.monsters[0].casting_gauge_width(), None);
    seed(&mut local, 9, true);
    attempt(&mut host, &mut local, true, true, 0)?;
    let m = &mut host.monsters[0];
    assert_eq!(m.casting_gauge_width(), Some(0));
    assert!(!m.advance_zepplin_unload(&mut local, true, 1200, 1000)?);
    assert_eq!(m.casting_gauge_width(), Some(25));
    seed(&mut local, 9, false);
    attempt(&mut host, &mut local, true, true, 1200)?;
    let m = &mut host.monsters[0];
    assert_eq!(m.casting_gauge_width(), Some(0));
    local.runtime.attack_enabled = true;
    local.runtime.resources.now_ms = 1200;
    let p = crate::global::network::SendHitObjectPacket(
        &mut local,
        [0x111, 11],
        m.identity(),
        CollisionBox {
            origin: m.position,
            size: [1.; 3],
        },
        true,
    );
    assert!(m.receive_attack(&mut local, &p, true, &host.rules, &mut host.effects, None)?);
    assert_eq!(m.casting_gauge_width(), None);
    seed(&mut local, 9, false);
    attempt(&mut host, &mut local, true, true, 1300)?;
    let m = &mut host.monsters[0];
    assert_eq!(m.casting_gauge_width(), Some(0));
    m.set_master(Some(22), 1301);
    assert_eq!(m.casting_gauge_width(), None);
    assert!(!m.advance_zepplin_unload(&mut local, false, 3500, 2200)?);
    assert!(m.native_summons.is_empty() && m.objects.effects.is_empty());
    // 单独覆盖已完成读条、刚提交状态 20 时移交，旧投放不能授权后续控制周期。
    m.set_master(Some(11), 3501);
    seed(&mut local, 9, false);
    attempt(&mut host, &mut local, true, true, 3501)?;
    let m = &mut host.monsters[0];
    assert!(m.advance_zepplin_unload(&mut local, true, 5501, 2000)?);
    let (_, packet) = m.native_summons.pop().unwrap();
    assert!(!m.permits_zepplin_unload(&packet));
    assert!(m.apply_zepplin_unload());
    assert!(!m.apply_zepplin_unload());
    assert!(m.permits_zepplin_unload(&packet));
    m.set_master(Some(22), 5502);
    m.set_master(Some(11), 5503);
    assert!(!m.permits_zepplin_unload(&packet));
    Ok(())
}

/// 只留塔内多尼尔，角色跟随在下压范围外。由选敌、模式时钟及真实随机源启动投放。
#[test]
fn zepplin_unload_natural() -> Result<()> {
    let (pvf, room, mut b, _) = purgatory::fixture(30015, 0, 50)?;
    b.install_control(11, None, 0);
    let mut local = actor(pvf, 11, [457, 173, 0])?;
    local.runtime.attack_enabled = false;
    local.runtime.damage.random.borrow_mut().seed = 17;
    let mut start = None;
    for now in (0..=120000).step_by(20) {
        let [x, y, _] = b.monsters[0].position();
        local.runtime.physics.axes[0].position = (x + if x > 400 { -100 } else { 100 }) as f32;
        local.runtime.physics.axes[1].position = y as f32;
        local.runtime.resources.now_ms = now;
        b.update(&mut local, &room.collision, now, &[])?;
        let m = &b.monsters[0];
        if m.casting_gauge_width() == Some(0) && m.native_ai_mode_due(now) {
            start = Some(now);
        }
        if !m.native_summons.is_empty() {
            assert_eq!(now - start.unwrap(), 2000);
            assert_eq!(m.casting_gauge_width(), None);
            let source = m.identity();
            b.resolve_act_summons(pvf, &room.collision, &mut local, now)?;
            assert_eq!(b.monsters.len(), 2);
            let child = &b.monsters[1];
            assert_eq!(child.info.monster_index, 260);
            assert_eq!(child.source(), Some(source));
            assert!(matches!(child.position()[2], 170 | 180));
            return Ok(());
        }
    }
    panic!("未完成自然投放，最近一次起读条时间为 {start:?}")
}

/// 真实 04、05 和 16h 顺序、单份创建、接收校验、落地和次数上限。观察席不抽取投放随机数。
#[test]
fn zepplin_unload_two_seats() -> Result<()> {
    for (map_id, row, id, level) in [
        (3613, 1, 280, 33),
        (3613, 5, 281, 33),
        (30015, 0, 55007, 50),
    ] {
        let (pvf, room, mut host, group) = purgatory::fixture(map_id, row, level)?;
        let (_, _, mut peer, _) = purgatory::fixture(map_id, row, level)?;
        let map = &room.collision;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut local = actor(pvf, 11, [180, 180, 0])?;
        let other = actor(pvf, 22, [240, 180, 0])?;
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            assert_eq!(m.info.monster_index, id);
            assert_eq!(m.position()[2], 170);
        }
        let source = host.monsters[0].identity();
        for i in 0..5 {
            let jump = i % 2 == 1;
            let start = 3000 * i;
            let end = start + 2000;
            seed(&mut local, 9, jump);
            attempt(&mut host, &mut local, true, true, start)?;
            let m = &mut host.monsters[0];
            assert_eq!(m.casting_gauge_width(), Some(0));
            assert!(!m.advance_zepplin_unload(&mut local, true, end - 1, 1999)?);
            assert_eq!(m.casting_gauge_width(), Some(49));
            m.position[0] += 1.;
            m.right = jump;
            // 单独验证读条的最后一毫秒，前一帧已经检查过归属与 AI 模式。
            m.set_master(Some(11), end - 1);
            m.tick_native_ai_mode(end - 1);
            m.next_think = end + 1;
            m.next_destination = end + 1;
            m.last = Some(end - 1);
            if i == 4 {
                // 刚校正过且位置没变时沿用上一份 04，状态 20 和 16h 仍可交付。
                let mut baseline = vec![];
                m.collect([0x111, 11], [0; 2], end - 1, &mut baseline)?;
                let msg = baseline.iter().find(|m| m.opcode == MOTION).unwrap();
                let packet =
                    ObjectMessage::decode(msg, [0; 2], [0x111, 11], |key| peer.motion(key))?
                        .unwrap();
                assert!(peer.receive_object(11, packet, map)?);
            }
            host.update(&mut local, map, end, &[&other])?;
            assert_eq!(host.monsters[0].casting_gauge_width(), None);
            assert_eq!(host.monsters[0].native_summons.len(), 1);
            let m = &host.monsters[0];
            assert_eq!(
                m.objects.effects.last().unwrap().follow_offset,
                Some([0, 1, m.hit_height() + 10])
            );
            host.resolve_act_summons(pvf, map, &mut local, end)?;
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], end, &mut out)?;
            let mut order = vec![];
            for msg in transfer(0, out)? {
                if msg.opcode == SUMMON_MONSTER {
                    let p = SummonPacket::decode_body(&msg.body)?;
                    let [child] = &p.monsters[..] else {
                        panic!("投放应只有一只信徒")
                    };
                    assert_eq!((p.source, child.index, child.level), (source, 260, level));
                    assert_eq!(p.inherited, host.monsters[0].inheritance());
                    assert_eq!(child.action, u8::from(jump));
                    assert_eq!(child.position[2], if jump { 180 } else { 170 });
                    assert_eq!(child.direction, u8::from(host.monsters[0].right));
                    assert_eq!(summon::valid_starfish_launch(child), jump);
                    if i == 1 {
                        // 收到 20 后继续飞行和转向。16h 应按投放时刻复核，不能使用新位置。
                        peer.monsters[0].position[0] += 2.;
                        peer.monsters[0].right = !peer.monsters[0].right;
                    }
                    let mut bad = p.clone();
                    bad.monsters[0].position[2] += 1;
                    assert!(!peer.receive_summon(pvf, map, &local, bad, end)?);
                    let mut bad = p.clone();
                    bad.monsters[0].direction ^= 1;
                    assert!(!peer.receive_summon(pvf, map, &local, bad, end)?);
                    let mut bad = p.clone();
                    bad.monsters[0].data.push(1);
                    assert!(!peer.receive_summon(pvf, map, &local, bad, end)?);
                    assert!(!peer.receive_summon(pvf, map, &other, p.clone(), end)?);
                    assert!(peer.receive_summon(pvf, map, &local, p.clone(), end)?);
                    let mut duplicate = p.clone();
                    duplicate.monsters[0].identity[1] += 1;
                    assert!(!peer.receive_summon(pvf, map, &local, duplicate, end)?);
                    order.push(SUMMON_MONSTER);
                } else if matches!(msg.opcode, MOTION | SET_HP | SET_STATE | SET_MASTER) {
                    let packet =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| peer.motion(key))?
                            .unwrap();
                    if packet.identity() == source {
                        match &packet {
                            ObjectMessage::Motion(_) => order.push(MOTION),
                            ObjectMessage::State(s) if s.state == 20 => {
                                assert!(s.arguments.is_empty());
                                order.push(SET_STATE);
                            }
                            _ => {}
                        }
                        assert!(peer.receive_object(11, packet, map)?);
                    }
                }
            }
            if i == 4 {
                assert_eq!(order, [SET_STATE, SUMMON_MONSTER]);
            } else {
                assert_eq!(order, [MOTION, SET_STATE, SUMMON_MONSTER]);
            }
            assert_eq!(
                peer.monsters[0]
                    .native
                    .sounds
                    .iter()
                    .filter(|&&v| v == "AIRSHIP_UNLOAD")
                    .count(),
                1
            );
            peer.monsters[0].native.sounds.clear();
            for b in [&mut host, &mut peer] {
                let m = b.monsters.last_mut().unwrap();
                assert_eq!(m.source(), Some(source));
                assert!(!m.is_map_monster());
                assert!(m.advance_launch(map, 20)?);
                assert_eq!(m.position()[2] > 180, jump);
                for _ in 0..100 {
                    if !m.advance_launch(map, 20)? {
                        break;
                    }
                }
                assert_eq!(m.position()[2], 0);
                m.acknowledged = true;
            }
        }
        seed(&mut local, 9, true);
        attempt(&mut host, &mut local, true, true, 16000)?;
        assert_eq!(host.monsters[0].casting_gauge_width(), None);
        assert!(!peer.monsters[0].apply_zepplin_unload());
    }
    Ok(())
}
