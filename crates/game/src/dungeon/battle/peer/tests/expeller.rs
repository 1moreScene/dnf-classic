//! 真实天空之城 MAP 行，走正式起身时钟、场景查询、受击回调、装备槽与可靠通知。
use super::*;
use crate::character::runtime_resources::ActionOutput;
use std::collections::BTreeSet;

/// 实际 MAP 和 ANI 推进到挥动、突刺及收招。逐次对照原 80F1D0 的写轴和 520B50 的减速距离。
#[test]
fn expeller_attack_distance() -> Result<()> {
    use crate::physics::MotionAxis;
    for (map, row, id) in [
        (2203, 0, 700),
        (2203, 2, 701),
        (2203, 6, 702),
        (4605, 0, 704),
        (4605, 2, 705),
        (4607, 5, 50063),
    ] {
        let (pvf, room, mut battle, _) = placement_fixture(map, row, 27)?;
        battle.install_control(11, None, 0);
        let mut player = actor(&pvf, 11, [0, 0, 0])?;
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, id);
        if map == 2203 {
            m.trigger_soldier(0);
            assert!(m.advance_knight_wake(2000)?);
        }
        let mut now = 2000 + m.animation.clip.duration_ms();
        assert!(!m.advance_knight_wake(now)?);
        for (slot, right) in [(0, true), (0, false), (1, true), (1, false)] {
            let m = &mut battle.monsters[0];
            m.right = right;
            m.last = Some(now);
            m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), now)?;
            let origin = m.position[0];
            let sign = if right { 1 } else { -1 };
            let (speed, accel, duration) = match (id, slot) {
                (702, 0) => (0., 0, 0),
                (702, 1) => (800., 1200, 666),
                (50063, 0) => (259., 740, 350),
                (50063, 1) => (370., 1110, 333),
                (_, 0) => (210.00002, 600, 350),
                _ => (300., 900, 333),
            };
            let mut expected = MotionAxis {
                position: origin,
                velocity: 0.,
                acceleration: 0,
                acceleration_remaining_ms: 0,
            };
            let mut writes = 0;
            for _ in 0..400 {
                now += 10;
                player.runtime.resources.now_ms = now;
                battle.update(&mut player, &room.collision, now, &[])?;
                let m = &battle.monsters[0];
                expected.advance(10, None)?;
                assert_eq!(m.position[0], expected.position, "{id} slot={slot} t={now}");
                if !matches!(m.state, State::Attack(_)) {
                    assert!(m.attack_motion.axes.is_none());
                    break;
                }
                if m.animation.frame == Some(1) {
                    writes += 1;
                    expected.velocity = speed * sign as f32;
                    expected.acceleration = -accel * sign;
                    expected.acceleration_remaining_ms = duration;
                }
                if speed == 0. || writes == 0 {
                    assert!(m.attack_motion.axes.is_none());
                    assert_eq!(m.position[0], origin);
                } else {
                    let axis = m.attack_motion.axes.unwrap()[0];
                    assert_eq!(
                        (
                            axis.velocity,
                            axis.acceleration,
                            axis.acceleration_remaining_ms
                        ),
                        (
                            expected.velocity,
                            expected.acceleration,
                            expected.acceleration_remaining_ms
                        ),
                        "{id} slot={slot} rate={}",
                        m.attack_rate()
                    );
                }
            }
            assert!(writes > 1 && !matches!(battle.monsters[0].state, State::Attack(_)));
            if id == 700 && slot == 0 {
                // tests/test_expeller.py 独立执行原版写轴和积分，10 ms 采样。
                assert_eq!(writes, 67);
                assert!((expected.position - origin - sign as f32 * 173.37).abs() < 0.001);
            }
        }
    }
    Ok(())
}

/// 接收端不因本地到达第 1 帧自行加速。04 校正后继续减速，05 收招清轴。
#[test]
fn expeller_peer_slide() -> Result<()> {
    let (pvf, room, mut peer, group) = placement_fixture(2203, 0, 27)?;
    peer.install_control(22, Some(group), 0);
    let mut player = actor(&pvf, 22, [0, 0, 0])?;
    let m = &mut peer.monsters[0];
    m.trigger_soldier(0);
    assert!(m.advance_knight_wake(2000)?);
    let start = 2000 + m.animation.clip.duration_ms();
    assert!(!m.advance_knight_wake(start)?);
    let idle = m.state_packet();
    m.last = Some(start);
    let mut attack = idle.clone();
    attack.state = 8;
    attack.arguments = vec![0];
    let map = &room.collision;
    let origin = m.position;
    assert!(peer.receive_object(11, ObjectMessage::State(attack), map)?);
    let now = start + 700;
    player.runtime.resources.now_ms = now;
    peer.update(&mut player, map, now, &[])?;
    let m = &peer.monsters[0];
    assert_eq!(m.animation.frame, Some(1));
    assert_eq!(m.position, origin);
    assert!(m.attack_motion.axes.is_none());
    let motion = MotionPacket {
        object: m.identity(),
        owner: [0x111, 11],
        room: [0; 2],
        position: origin,
        velocity: [210.00002, 0., 0.],
        acceleration: [-600, 0, 0],
        remaining: [350, 0, 0],
        direction: 1,
    };
    assert!(peer.receive_object(11, ObjectMessage::Motion(motion), map)?);
    player.runtime.resources.now_ms = now + 100;
    peer.update(&mut player, map, now + 100, &[])?;
    let m = &peer.monsters[0];
    assert_eq!(m.position[0], origin[0] + 18.);
    assert_eq!(
        m.attack_motion.axes.unwrap()[0].acceleration_remaining_ms,
        250
    );
    assert!(peer.receive_object(11, ObjectMessage::State(idle), map)?);
    assert!(peer.monsters[0].attack_motion.axes.is_none());
    Ok(())
}

/// 200 的双轴边界、伪装、移出范围、两秒等待和主体结束分别取样，验证对端 04 不重置动作。
#[test]
fn expeller_proximity_peer() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(2401, 1, 27)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    let m = &host.monsters[0];
    assert_eq!(m.info.monster_index, 700);
    let [x, y, _] = m.position();
    let duration = m.animation.clip.duration_ms();
    let mut a = actor(&pvf, 11, [x + 250, y, 0])?;
    let mut b = actor(&pvf, 22, [x + 200, y + 200, 0])?;
    let end = 2300 + duration;
    for (now, dx, dy, hidden) in [
        (0, 201, 200, false),
        (100, 200, 201, false),
        (200, 200, 200, true),
        (300, 200, 200, false),
        (2299, 400, 0, false),
        (2300, 400, 0, false),
        (end - 1, 400, 0, false),
        (end, 400, 0, false),
    ] {
        b.runtime.physics.axes[0].position = (x + dx) as f32;
        b.runtime.physics.axes[1].position = (y + dy) as f32;
        b.effects.camouflaged = hidden;
        a.runtime.resources.now_ms = now;
        b.runtime.resources.now_ms = now;
        host.update(&mut a, &room.collision, now, &[&b])?;
        guest.update(&mut b, &room.collision, now, &[&a])?;
        let mut packets = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut packets)?;
        for msg in transfer(0, packets)? {
            if !matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                continue;
            }
            assert!(!(msg.opcode == SET_STATE && now < end));
            let packet =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?.unwrap();
            assert!(guest.receive_object(11, packet, &room.collision)?);
        }
        for (battle, actor) in [(&host, &a), (&guest, &b)] {
            let m = &battle.monsters[0];
            assert_eq!(m.soldier_sleeping(), now < end, "{now}");
            assert_eq!(m.knight_grabbable(), now >= end);
            assert_eq!(m.display().categories.contains(&24), now < end);
            assert!(m.data.display.categories.contains(&24));
            assert_eq!(m.animation.is_paused(), now < 2300);
            if now < end {
                assert_eq!(m.state_packet().state, 22);
                assert_eq!(m.layers().len(), 1);
                assert!(m.layers()[0].ends_with("expellerwakeup.ani"));
                assert_eq!(m.knight_damage_percent(&AttackInfo::default()), 0);
                assert!(!m.animation.current_frame().unwrap().damage_boxes.is_empty());
            } else {
                assert_eq!(m.layers().len(), 7);
                assert_eq!(m.motion_scale(), 1.);
                assert_eq!(m.knight_damage_percent(&AttackInfo::default()), 100);
                assert!(
                    actor.runtime.resources.outputs.iter().any(
                        |o| matches!(o,ActionOutput::SoundResource(s) if s=="R_EXPELLER_ALIVE")
                    )
                );
            }
        }
    }
    Ok(())
}

/// 原 2203 的天之驱逐者与远端未启动的同族，0Eh 空正文按对象与控制席校验，重复通知不重置。
#[test]
fn expeller_heaven_call() -> Result<()> {
    let (pvf, mut room, _, group) = placement_fixture(2203, 6, 27)?;
    let maps = MapCatalog::load(&pvf)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    data.monsters[0].monster_type = 3;
    let mut other = data.monsters[0].clone();
    other.monster_type = 0;
    other.monster_unique_id += 1;
    other.list_index = 0;
    other.monster_index = 700;
    data.monsters.push(other);
    let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    let mut a = actor(&pvf, 11, [0, 0, 0])?;
    let mut b = actor(&pvf, 22, [0, 0, 0])?;
    let m = &mut host.monsters[0];
    assert_eq!(m.info.monster_index, 702);
    m.trigger_soldier(0);
    let end = 2000 + m.animation.clip.duration_ms();
    assert!(m.advance_knight_wake(2000)?);
    // 809DF0 的领主通知会覆盖已由受击启动的计时，重复 0Eh 则由 +311D 拦截。
    host.monsters[1].trigger_soldier(end - 100);
    guest.monsters[1].trigger_soldier(end - 100);
    a.effects.camouflaged = true;
    a.runtime.resources.now_ms = end;
    host.update(&mut a, &room.collision, end, &[])?;
    let mut packets = vec![];
    host.collect_peer([0x111, 11], [0; 2], end, &mut packets)?;
    let messages: Vec<_> = transfer(0, packets)?
        .into_iter()
        .filter(|v| v.opcode == MONSTER_MESSAGE)
        .collect();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].body.len(), 8);
    let p = MonsterMessagePacket::decode_body(&messages[0].body)?;
    assert_eq!(p.command, 0x0e);
    assert!(!guest.receive_monster_message(22, &p, &room.collision, &mut b, end)?);
    let mut spoof = p.clone();
    spoof.object = guest.monsters[1].identity();
    assert!(!guest.receive_monster_message(11, &spoof, &room.collision, &mut b, end)?);
    for t in [end, end + 1] {
        assert!(guest.receive_monster_message(11, &p, &room.collision, &mut b, t)?);
    }
    for battle in [&mut host, &mut guest] {
        let m = &mut battle.monsters[1];
        assert!(m.advance_knight_wake(end + 1999)?);
        assert!(m.animation.is_paused());
        assert!(m.advance_knight_wake(end + 2000)?);
        assert!(!m.animation.is_paused());
    }
    Ok(())
}

/// 原 700、701 的受击先启动起身，再检查三段 EQU、终段偏移、方向限制、恢复生命和重复帧。
#[test]
fn expeller_armor_stages() -> Result<()> {
    let (pvf, mut room, _, _) = placement_fixture(2201, 0, 25)?;
    let maps = MapCatalog::load(&pvf)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    let mut axe = data.monsters[0].clone();
    axe.monster_unique_id += 1;
    axe.list_index = 1;
    axe.monster_index = 701;
    data.monsters.push(axe);
    let mut battle = Battle::load(&pvf, &maps, &room, false, 0)?;
    battle.install_control(11, None, 0);
    let mut a = actor(&pvf, 11, [0, 0, 0])?;
    a.runtime.controlling = true;
    a.runtime.attack_enabled = true;
    for m in &mut battle.monsters {
        let hp = m.hp;
        for t in [0, 500] {
            a.runtime.resources.now_ms = t;
            a.runtime.resources.motions.hit_history.reset_for_attack();
            let packet = hit::contact_packet(
                &mut a,
                [0x111, 11],
                m.identity(),
                CollisionBox {
                    origin: [300., 190., 50.],
                    size: [1.; 3],
                },
                true,
            );
            assert!(m.receive_attack(
                &mut a,
                &packet,
                true,
                &battle.rules,
                &mut battle.effects,
                None
            )?);
            assert_eq!(m.hp, hp);
        }
        assert!(m.advance_knight_wake(1999)?);
        assert!(m.animation.is_paused());
        assert!(m.advance_knight_wake(2000)?);
        assert!(!m.animation.is_paused());
        assert!(!m.advance_knight_wake(2000 + m.animation.clip.duration_ms())?);
    }
    a.runtime.attack_enabled = false;
    let mut count = 0;
    for (step, (percent, slots)) in [
        (76, &[][..]),
        (75, &[0, 1]),
        (50, &[0, 1, 17]),
        (20, &[0, 1, 17, 14]),
        (100, &[0, 1, 17, 14]),
    ]
    .into_iter()
    .enumerate()
    {
        let now = 8000 + step as i32;
        for m in &mut battle.monsters {
            m.hp = m.max_hp() * percent / 100;
        }
        a.runtime.resources.now_ms = now;
        battle.update(&mut a, &room.collision, now, &[])?;
        a.particles.advance(&pvf, &mut a.objects, now)?;
        for m in &battle.monsters {
            assert_eq!(
                m.removed_equipment,
                slots.iter().copied().collect::<BTreeSet<_>>()
            );
            assert_eq!(m.soldier_legs_broken(), step >= 3);
            assert_eq!(
                m.animation.image_position_offset,
                if step >= 3 { [0, 40] } else { [0, 0] }
            );
            assert_eq!(
                m.knight
                    .as_ref()
                    .unwrap()
                    .messages
                    .iter()
                    .filter(|p| p.command == 0x13)
                    .count(),
                usize::from(step >= 3)
            );
            assert!(m.layer_enabled(m.body_layer()));
        }
        if (1..=3).contains(&step) {
            assert!(a.particles.particles.len() > count);
        }
        count = a.particles.particles.len();
    }
    // 回血不会复装。两种驱逐者从静止进入帧 1 时都不能重新发起水平移动。
    for m in &mut battle.monsters {
        let origin = m.position;
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 8100)?;
        for now in (8100..=9500).step_by(10) {
            let mut entered = m.advance_body(now)?;
            m.knight_attack_frame(now, true, &mut entered)?;
            assert!(m.attack_motion.axes.is_none());
            assert_eq!(m.position, origin);
        }
        assert!(m.animation.frame.is_some_and(|f| f > 1));
    }
    Ok(())
}

/// 7C3DD7、7C3E15、7C623C 的第三项都为 1，悬空城不依赖靠近、受击或五守卫计时。
#[test]
fn expeller_immediate() -> Result<()> {
    for (map, row, id) in [(4601, 0, 705), (4604, 0, 704), (4607, 5, 50063)] {
        let (pvf, room, mut b, _) = placement_fixture(map, row, 27)?;
        b.install_control(11, None, 0);
        let mut a = actor(&pvf, 11, [0, 0, 0])?;
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, id);
        let end = m.animation.clip.duration_ms();
        assert!(!m.animation.is_paused());
        assert!(m.advance_knight_wake(end - 1)?);
        assert_eq!(m.layers().len(), 1);
        assert!(!m.advance_knight_wake(end)?);
        assert!(m.layers().len() >= 7);
        assert!(!m.display().categories.contains(&24));
        m.hp = m.max_hp() / 10;
        a.runtime.resources.now_ms = end + 1;
        b.update(&mut a, &room.collision, end + 1, &[])?;
        let m = &mut b.monsters[0];
        assert!(m.removed_equipment.is_empty());
        assert_eq!(m.animation.image_position_offset, [0; 2]);
        if id == 705 {
            m.soldier_hit(&mut a, true, end + 1);
            a.particles.advance(&pvf, &mut a.objects, end + 1)?;
            assert!(a.particles.particles.is_empty());
            m.soldier_hit(&mut a, false, end + 2);
            a.particles.advance(&pvf, &mut a.objects, end + 2)?;
            assert!(!a.particles.particles.is_empty());
        }
    }
    Ok(())
}
