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
            assert_eq!(m.animation.IsPause(), now < 2300);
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
        assert!(m.animation.IsPause());
        assert!(m.advance_knight_wake(end + 2000)?);
        assert!(!m.animation.IsPause());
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
            let packet = crate::global::network::SendHitObjectPacket(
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
        assert!(m.animation.IsPause());
        assert!(m.advance_knight_wake(2000)?);
        assert!(!m.animation.IsPause());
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
        assert!(!m.animation.IsPause());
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

/// 2401 第零行的原槽 2，在两端经过真实 ANI、命中框、受击反应、附加音效及破碎粒子。
#[test]
fn palace_expeller_axe_armor() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(2401, 0, 28)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for battle in [&mut host, &mut peer] {
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        assert_eq!(m.info.monster_index, 701);
        assert_eq!(m.data.reaction.damage_sound.as_deref(), Some("AMOR_HIT"));
        m.last = Some(super::monster_audit::awaken_knight(m)?);
        assert!(!m.super_armor());
    }
    let m = &mut host.monsters[0];
    let start = m.last.unwrap();
    let slot = m.data.attack_slot(2).unwrap();
    m.switch(State::Attack(slot), start)?;
    let request = m.state_packet();
    assert_eq!(request.arguments, [2]);
    assert!(peer.receive_object(11, ObjectMessage::State(request), &room.collision)?);
    for (battle, uid) in [(&mut host, 11), (&mut peer, 22)] {
        let m = &mut battle.monsters[0];
        let mut actor = actor(&pvf, uid, [0, 0, 0])?;
        actor.particles.quality = 0;
        let mut hit = false;
        for age in (0..=2000).step_by(10) {
            let now = start + age;
            m.advance_body(now)?;
            m.sync_soldier_effects(&mut actor, now)?;
            m.update_armor(now);
            m.advance_knight_visual(&mut actor, now)?;
            actor.particles.advance(&pvf, &mut actor.objects, now)?;
            assert!(m.super_armor() && m.armor.is_some());
            assert!(m.attack_armor().is_none());
            assert!(m.attack_motion.axes.is_none());
            assert!(actor.particles.particles.is_empty(), "槽 2 误触发扬尘");
            if age == 100 {
                let attack = AttackInfo {
                    damage_reaction: 1,
                    ..AttackInfo::default()
                };
                let before = m.hp;
                m.apply_damage_from(true, 1, None, &attack, MovementDirection::Left, 0, now)?;
                assert_eq!(m.state, State::Attack(slot));
                assert_eq!(m.hp, before - 1);
            }
            if m.animation.finished {
                break;
            }
            hit |= m
                .animation
                .current_frame()
                .is_some_and(|f| !f.attack_boxes.is_empty());
        }
        assert!(hit && m.animation.finished);
        assert_eq!(
            m.native
                .sounds
                .iter()
                .filter(|&&s| s == "SUPERARMOR")
                .count(),
            1
        );
        let now = start + 2010;
        m.switch(State::Waiting, now)?;
        m.sync_soldier_effects(&mut actor, now)?;
        m.update_armor(now);
        assert!(!m.super_armor() && m.armor.is_none());
        assert!(!actor.particles.particles.is_empty());
        let count = actor.particles.particles.len();
        m.sync_soldier_effects(&mut actor, now + 1)?;
        assert_eq!(actor.particles.particles.len(), count);
    }
    Ok(())
}

/// 当前目标在另一席时，本机挥击不能替代该目标。原状态零涵盖正在行走的实例。
#[test]
fn palace_expeller_defense_target() -> Result<()> {
    use crate::action::Key;
    use crate::character::state::CharacterState;
    let (pvf, room, mut host, group) = placement_fixture(2401, 1, 28)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for battle in [&mut host, &mut peer] {
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        m.last = Some(super::monster_audit::awaken_knight(m)?);
        m.right = true;
    }
    let m = &mut host.monsters[0];
    let start = m.last.unwrap();
    let [x, y, _] = m.position();
    // 两席之间更近的是被瞄准者。本轮由 11 控制，避免 06 在首次检查前转让。
    m.set_master(Some(11), start);
    let mut local = actor(&pvf, 11, [x + 90, y, 0])?;
    let mut target = actor(&pvf, 22, [x + 70, y, 0])?;
    local.runtime.damage.clock = || 0;
    let seed = (0..10000)
        .find(|&seed| crate::random::SeededRandom { seed }.next_value() % 100 == 2)
        .unwrap();
    local.runtime.action.state = CharacterState::NormalAttack;
    local.runtime.resources.facing = MovementDirection::Left;
    target.runtime.resources.facing = MovementDirection::Left;
    m.assign_ai_target(Some(Key::Character([0x111, 22])), start, false);
    m.advance_soldier_mode(false, start)?;
    assert_eq!(m.native_ai_mode.mode, 13);
    m.advance_soldier_mode(true, start)?;
    assert_eq!(m.native_ai_mode.mode, 5);
    m.advance_soldier_mode(true, start)?;
    assert!(
        m.object_audio()
            .any(|s| s == (17, Some("R_EXPELLER_AMB_LOOP")))
    );
    for (elapsed, defend) in [(1, false), (101, true)] {
        let now = start + elapsed;
        let m = &mut host.monsters[0];
        m.right = true;
        m.switch(State::Moving, now)?;
        // 单独检查 100 ms 防御时钟，普攻候选留给下一个完整周期。
        m.next_attack = now + m.data.delay.unwrap();
        m.walking_velocity = [100., 0.];
        m.sync_soldier_effects(&mut local, now)?;
        local.runtime.damage.random.borrow_mut().seed = seed;
        local.runtime.resources.now_ms = now;
        if defend {
            local.runtime.action.state = CharacterState::Standing;
            target.runtime.action.state = CharacterState::DashAttack;
        }
        host.update(&mut local, &room.collision, now, &[&target])?;
        let m = &mut host.monsters[0];
        assert_eq!(m.master(), Some(11));
        assert_eq!(m.knight_defending(), defend);
    }
    let m = &mut host.monsters[0];
    let packet = m.state_packet();
    assert_eq!(packet.state, 17);
    assert_eq!(m.walking_velocity, [0.; 2]);
    assert!(m.object_audio().any(|s| s == (16, None)));
    assert!(peer.receive_object(11, ObjectMessage::State(packet), &room.collision)?);
    let other = &mut peer.monsters[0];
    assert!(other.knight_defending());
    let mut premature = other.state_packet();
    premature.state = 8;
    premature.arguments.push(1);
    assert!(!other.receive(&room.collision, ObjectMessage::State(premature))?);
    assert!(other.knight_defending());
    for (kind, hit, percent) in [(0, 0, 34), (0, 1, 25), (1, 0, 50)] {
        let attack = AttackInfo {
            attack_type: kind,
            hit_attack_type: hit,
            ..AttackInfo::default()
        };
        let d = other.monster_defense(&attack, false);
        assert_eq!((d.kind, d.damage_percent), (2, percent));
    }
    let now = start + 102;
    let contact = CollisionBox {
        origin: [x as f32, y as f32, 30.],
        size: [20.; 3],
    };
    let atk = AttackInfo::default();
    m.soldier_hit(&mut local, true, now);
    assert!(m.native.sounds.contains(&"STAFF_HIT"));
    assert!(m.attack_motion.axes.is_none());
    m.knight_guard_hit(&mut local, &atk, x + 5, true, contact, now)?;
    m.finish_soldier_defense(now)?;
    assert!(m.knight_defending());
    assert!(m.attack_motion.axes.is_some() && !local.particles.particles.is_empty());
    m.knight_guard_hit(&mut local, &atk, x - 5, true, contact, now + 1)?;
    assert_eq!(m.native_ai_mode.mode, 13);
    assert!(m.knight_defending());
    m.finish_soldier_defense(now + 1)?;
    assert_eq!(m.state_packet().state, 0);
    assert!(other.receive(&room.collision, ObjectMessage::State(m.state_packet()))?);
    assert!(!other.knight_defending());
    assert_eq!(other.attack_motion.extra, None);
    Ok(())
}

/// 只移动目标，不写攻击槽、模式或时钟。从 2401 起身至自然命中帧，逐槽核对 05 和霸体。
#[test]
fn palace_expeller_natural_attacks() -> Result<()> {
    for (row, id, count) in [(0, 701, 3), (1, 700, 2)] {
        let (pvf, room, mut battle, _) = placement_fixture(2401, row, 28)?;
        battle.install_control(11, None, 0);
        let mut p = actor(&pvf, 11, [0; 3])?;
        p.runtime.damage.random.borrow_mut().seed = 17;
        p.runtime.hit_enabled = false;
        p.runtime.attack_enabled = false;
        let mut seen = BTreeSet::new();
        let mut pursued = false;
        for now in (0..=120000).step_by(20) {
            let m = &battle.monsters[0];
            assert_eq!(m.info.monster_index, id);
            let [x, y, _] = m.position();
            let dx = if x + 100 < room.collision.columns() as i32 * 16 {
                60
            } else {
                -60
            };
            p.runtime.physics.axes[0].position = (x + dx) as f32;
            p.runtime.physics.axes[1].position = y as f32;
            p.runtime.resources.now_ms = now;
            battle.update(&mut p, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            pursued |= m.native_ai_mode.mode == 5;
            if let State::Attack(i) = m.state {
                let slot = m.data.skills[i].index;
                assert_eq!(m.state_packet().arguments, [slot as i32]);
                assert_eq!(m.knight_attack_armor(), slot == 2);
                if m.animation
                    .current_frame()
                    .is_some_and(|f| !f.attack_boxes.is_empty())
                {
                    seen.insert(slot);
                }
            }
            if pursued && seen.len() == count {
                break;
            }
        }
        assert!(pursued, "MOB {id}");
        assert_eq!(seen, (0..count).collect(), "MOB {id}");
    }
    Ok(())
}
