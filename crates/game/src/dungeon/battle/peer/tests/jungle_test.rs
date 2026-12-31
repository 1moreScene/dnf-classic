//! 树精丛林。状态、根部攻击、抓取以及园丁的被动对象。
use super::*;
use crate::combat::defense_response::DefenseResponse;

/// 实际房间以单只怪物模拟目标靠近，禁止训练角色抢先还手。
fn jungle_actor(pvf: &Archive, m: &Monster, dx: i32) -> Result<PlayerCharacter> {
    let [x, y, _] = m.position();
    let mut p = actor(pvf, 11, [x + if m.right { dx } else { -dx }, y, 0])?;
    p.runtime.attack_enabled = false;
    p.runtime.hit_enabled = false;
    p.runtime.damage.random.borrow_mut().seed = 219;
    Ok(p)
}

/// 罗丁必须通过定时判断自行扎根，起手、待机、拔根分别检查 05 的正文。
#[test]
fn jungle_tree_natural() -> Result<()> {
    let (pvf, r, mut b, _) = placement_fixture(3251, 6, 32)?;
    b.install_control(11, None, 0);
    let mut p = jungle_actor(&pvf, &b.monsters[0], 100)?;
    let before = b.monsters[0].defense_values();
    let mut started = None;
    for now in (0..=15000).step_by(10) {
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &r.collision, now, &[])?;
        let m = &mut b.monsters[0];
        if m.state == State::Custom(2) && started.is_none() {
            let packet = m.state_packet();
            assert_eq!((packet.state, packet.arguments), (19, vec![1]));
            started = Some(m.position());
            assert!(!m.receive_root(19, &[1], now)?);
        }
        if let Some(pos) = started {
            assert_eq!(m.position(), pos);
            assert!(m.display().categories.contains(&24));
            assert_eq!(m.defense_values().vitality, before.vitality * 2.);
            assert_eq!(m.defense_values().spirit, before.spirit);
            if m.state == State::Waiting {
                assert_eq!(m.tree_body(State::Waiting), Some(7));
                assert!(m.receive_root(20, &[], now)?);
                assert_eq!(m.state_packet().state, 20);
                assert_eq!(m.defense_values().vitality, before.vitality);
                assert!(!m.rooted());
                assert!(!m.display().categories.contains(&24));
                return Ok(());
            }
        }
    }
    anyhow::bail!("罗丁未完成扎根 {started:?} {:?}", b.monsters[0].state)
}

/// 真实树魔的十五秒首帧由三秒读条结束。分别验证打断、施法后非火防御和恢复上限。
#[test]
fn jungle_tree_heal() -> Result<()> {
    let (pvf, r, mut b, group) = placement_fixture(3217, 2, 31)?;
    let (_, _, mut peer, _) = placement_fixture(3217, 2, 31)?;
    peer.install_control(22, Some(group), 0);
    peer.monsters[0].set_master(Some(11), 0);
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, 501);
    let mut p = jungle_actor(&pvf, m, 100)?;
    // 隔离 MOB 自然再生。否则五秒内的自然再生也会计入拔根时的 HP。
    m.selected_regeneration = Some(0);
    m.hp = m.max_hp() / 3;
    assert!(m.receive_root(19, &[2], 0)?);
    assert_eq!(m.casting_gauge_width(), Some(0));
    m.switch(State::Knockback(0), 1)?;
    assert_eq!(m.casting_gauge_width(), None);
    // 旧 19 转硬直只停条，旧 0 退出才经 +6F4 清 +3008。
    assert!(m.rooted());
    assert!(!m.display().categories.contains(&24));
    m.switch(State::Waiting, 2)?;
    m.probe_attack(0, 3)?;
    assert!(!m.rooted());
    m.switch(State::Waiting, 4)?;
    assert!(m.receive_root(19, &[2], 10)?);
    let mut observer = actor(&pvf, 22, p.runtime.position())?;
    observer.runtime.hit_enabled = false;
    peer.update(&mut observer, &r.collision, 10, &[&p])?;
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), &r.collision)?);
    let mut flowers = std::collections::BTreeSet::new();
    for now in (10..=12010).step_by(10) {
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &r.collision, now, &[])?;
        observer.runtime.resources.now_ms = now;
        peer.update(&mut observer, &r.collision, now, &[&p])?;
        let m = &b.monsters[0];
        if now == 3010 {
            assert!(peer.monsters[0].display().categories.contains(&24));
            assert!(peer.summons.created.is_empty());
        }
        if now == 1510 {
            assert_eq!(m.casting_gauge_width(), Some(25));
        }
        if now == 3000 || now == 3010 {
            assert_eq!(m.state, State::Custom(2));
            assert_eq!(m.display().categories.contains(&24), now == 3010);
            assert_eq!(m.animation.frame, Some(usize::from(now == 3010)));
            let mut attack = AttackInfo::default();
            for fire in [false, true] {
                if fire {
                    attack.elemental_properties.insert(0);
                }
                let mut response = DefenseResponse {
                    kind: 0,
                    damage_percent: 100,
                };
                m.tree_defense(&attack, true, &mut response);
                assert_eq!(
                    response.damage_percent,
                    if now == 3010 && !fire { 0 } else { 75 }
                );
            }
        }
        for o in &m.objects.instances {
            if matches!(o.definition.index, 1006 | 1007) {
                flowers.insert(o.id);
            }
        }
        if !m.rooted() {
            assert!((3..=5).contains(&flowers.len()), "{flowers:?}");
            assert!(
                (m.hp - m.max_hp() * 3 / 4).abs() <= 1,
                "{} / {}",
                m.hp,
                m.max_hp()
            );
            assert!(now >= 8010);
            assert_eq!(m.state_packet().state, 20);
            assert!(m.state_changed);
            assert!(peer.monsters[0].rooted());
            assert!(peer.receive_object(
                11,
                ObjectMessage::State(m.state_packet()),
                &r.collision
            )?);
            assert!(!peer.monsters[0].display().categories.contains(&24));
            b.update(&mut p, &r.collision, now + 10, &[])?;
            let waiting = b.monsters[0].state_packet();
            assert_eq!(waiting.state, 0);
            assert!(peer.receive_object(11, ObjectMessage::State(waiting), &r.collision)?);
            assert!(!peer.monsters[0].rooted());
            assert_eq!(peer.monsters[0].state, State::Waiting);
            return Ok(());
        }
    }
    anyhow::bail!("治疗结束没有拔根")
}

/// 17 保留受体身份和种类，受体每帧跟随树臂；最后一次投掷另建一次爆炸。
#[test]
fn jungle_tree_grab() -> Result<()> {
    for (slot, right) in [(1, true), (2, false)] {
        let (pvf, r, mut b, party) = placement_fixture(3251, 6, 32)?;
        let map = &r.collision;
        b.install_control(11, Some(party), 0);
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.right = right;
        let [x, y, _] = m.position();
        let mut p = actor(&pvf, 11, [x + if right { 350 } else { -350 }, y, 0])?;
        p.runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        p.runtime.attributes.set_base("[hp max]", 1000000)?;
        p.runtime.assign_hp(1000000, true);
        let other = actor(&pvf, 22, [x, y, 0])?;
        m.probe_attack(slot, 0)?;
        assert!(m.try_bite(map, &mut p, 0)?);
        let packet = m.state_packet();
        assert_eq!(
            (packet.state, packet.arguments),
            (17, vec![0x111, 11, slot as i32])
        );
        let mut hits = 0;
        let mut high = false;
        let mut released = false;
        for now in (0..15000).step_by(10) {
            p.update(now, &Default::default(), Some(map))?;
            b.update(&mut p, map, now, &[&other])?;
            let hold = b.monster_hold([0x111, 11]);
            if p.runtime
                .update_body_hold(hold, map, hold.is_some(), false, None)
            {
                p.apply_notifications(None)?;
            }
            if let Some(v) = hold {
                assert_eq!(v.position[1], y - 1);
                high |= v.position[2] == 232;
            }
            for hit in std::mem::take(&mut b.hits) {
                assert_eq!(hit.target, [0x111, 11]);
                hits += 1;
            }
            let m = &b.monsters[0];
            if m.state_packet().state == 18 {
                assert!(hold.is_none());
                assert_eq!(
                    m.objects
                        .instances
                        .iter()
                        .filter(|o| o.definition.index == 30032)
                        .count(),
                    usize::from(slot == 2)
                );
                released = true;
                break;
            }
        }
        assert!(released, "slot={slot},hits={hits}");
        assert_eq!(high, slot == 2);
        assert!(
            if slot == 1 {
                matches!(hits, 4 | 8)
            } else {
                (1..=3).contains(&hits)
            },
            "{hits}"
        );
    }
    Ok(())
}

/// 给园丁四次相同的成功判定，验证旧计数门及 261 的对象类别。
#[test]
fn jungle_tree_gardener() -> Result<()> {
    let (pvf, r, mut b, group) = placement_fixture(3206, 3, 31)?;
    let (_, _, mut peer, _) = placement_fixture(3206, 3, 31)?;
    b.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    peer.monsters[0].set_master(Some(11), 0);
    b.monsters[0].set_master(Some(11), 0);
    let m = &mut b.monsters[0];
    let mut p = jungle_actor(&pvf, m, 100)?;
    let seed = (1..)
        .find(|&s| crate::random::room_random(s, 0x54a8a9f, 100) < 10)
        .unwrap();
    for _ in 0..4 {
        m.gardener_hit(seed, true);
        peer.monsters[0].gardener_hit(seed, false);
    }
    let mut observer = actor(&pvf, 22, p.runtime.position())?;
    b.update(&mut p, &r.collision, 0, &[&observer])?;
    for packet in &b.summons.created {
        if packet.opcode == CREATE_PASSIVE_OBJECT {
            let creation = StationaryObjectPacket::<0>::decode_body(&packet.body)?;
            assert_eq!(peer.receive_jungle_object(11, &creation, 0)?, Some(true));
            assert_eq!(peer.receive_jungle_object(11, &creation, 0)?, Some(false));
        }
    }
    peer.update(&mut observer, &r.collision, 0, &[&p])?;
    use crate::character::runtime_resources::ActionOutput;
    for (m, actor) in [(&b.monsters[0], &p), (&peer.monsters[0], &observer)] {
        assert_eq!(
            actor
                .runtime
                .resources
                .outputs
                .iter()
                .filter(
                    |output| matches!(output,ActionOutput::SoundResource(tag) if tag=="GDRAL_01")
                )
                .count(),
            4
        );
        assert_eq!(
            m.objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 261)
                .count(),
            3
        );
    }
    assert!(peer.summons.created.is_empty());
    assert_eq!(b.monsters.len(), 1);
    Ok(())
}

/// 实图回放 15h 和 48012 的延迟创建；禁止错席、同身份重放，首次预警后移走真实目标。
#[test]
fn jungle_tree_peers() -> Result<()> {
    for slot in [3, 4] {
        let (pvf, r, mut host, group) = placement_fixture(3251, 6, 32)?;
        let (_, _, mut peer, _) = placement_fixture(3251, 6, 32)?;
        let [x, y, _] = host.monsters[0].position();
        let pos = [x - 100, y, 0];
        let mut local = actor(&pvf, 11, pos)?;
        let mut other = actor(&pvf, 22, [x - 180, y, 0])?;
        let scene: Arc<[_]> = Arc::from([
            super::candidate_test::character(11, 0, pos),
            super::candidate_test::character(22, 1, other.runtime.position()),
        ]);
        for (id, p, b) in [(11, &mut local, &mut host), (22, &mut other, &mut peer)] {
            b.install_control(id, Some(group), 0);
            p.runtime.hit_enabled = false;
            p.objects.install_scene([0x111, id], false, scene.clone());
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.control.target = Some(scene[0].key);
            m.right = false;
            assert!(m.receive_root(19, &[1], 0)?);
            m.probe_attack(slot, 0)?;
            // 由 05 控制第二轮攻击的精确时刻，不允许自主抢先出招。
            for timer in &mut m.attack_timers {
                timer.set_enabled(false);
            }
        }
        let mut seen = std::collections::BTreeMap::<u16, usize>::new();
        let mut waves = vec![];
        for now in (0..6500).step_by(10) {
            local.runtime.resources.now_ms = now;
            other.runtime.resources.now_ms = now;
            if now == 2200 && slot == 3 {
                host.monsters[0].probe_attack(slot, now)?;
                let packet = host.monsters[0].state_packet();
                assert_eq!(packet.arguments, vec![3]);
                assert!(peer.monsters[0].receive(&r.collision, ObjectMessage::State(packet))?);
            }
            host.update(&mut local, &r.collision, now, &[&other])?;
            host.resolve_zealots(&pvf, &r.collision, &mut local, now)?;
            peer.update(&mut other, &r.collision, now, &[&local])?;
            let mut fired = 0;
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode != CREATE_PASSIVE_OBJECT {
                    continue;
                }
                let index = if let Ok(child) = WarningChild::decode(&msg.body) {
                    assert!(peer.receive_monster_warning_child(11, &child, now)?);
                    assert!(!peer.receive_monster_warning_child(11, &child, now)?);
                    peer.monsters[0]
                        .objects
                        .instances
                        .last()
                        .unwrap()
                        .definition
                        .index as u16
                } else if let Ok(p) = StationaryObjectPacket::<24>::decode_body(&msg.body) {
                    assert!(peer.receive_monster_warning(&pvf, 11, &p, &r.collision, now)?);
                    assert!(!peer.receive_monster_warning(&pvf, 11, &p, &r.collision, now)?);
                    local.runtime.physics.axes[0].position = (pos[0] - 120) as f32;
                    p.index
                } else if let Ok(p) = StationaryObjectPacket::<0>::decode_body(&msg.body) {
                    assert_eq!(
                        peer.receive_jungle_object(11, &p, now)?,
                        Some(true),
                        "{p:?}"
                    );
                    assert_eq!(peer.receive_jungle_object(11, &p, now)?, Some(false));
                    p.index
                } else {
                    let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                    fired += 1;
                    assert_eq!(peer.receive_tree_seed(22, &p, now)?, Some(false));
                    assert_eq!(
                        peer.receive_tree_seed(11, &p, now)?,
                        Some(true),
                        "{p:?} {now} {seen:?}, peer={:?}, host={:?}",
                        peer.monsters[0].state,
                        host.monsters[0].state
                    );
                    assert_eq!(peer.receive_tree_seed(11, &p, now)?, Some(false));
                    p.index
                };
                *seen.entry(index).or_default() += 1;
            }
            if fired != 0 {
                waves.push(fired);
            }
            if slot == 3
                && waves.len() == 2
                && seen.contains_key(&30031)
                && seen.get(&30031) == seen.get(&30033)
                || slot == 4 && seen.get(&30040) == Some(&4)
            {
                break;
            }
        }
        if slot == 3 {
            assert_eq!(waves.len(), 2, "{waves:?}");
            assert!(waves.iter().all(|v| (4..=8).contains(v)), "{waves:?}");
            assert_eq!(seen.get(&30031), seen.get(&30033), "{seen:?}");
            let m = &mut peer.monsters[0];
            let pos = m.position();
            let w = &mut m.objects;
            let o = w
                .instances
                .iter_mut()
                .find(|o| o.definition.index == 30033)
                .unwrap();
            let id = o.peer_id.unwrap();
            let local_id = o.id;
            o.history.objects.insert(77);
            w.advance_on_map(7000, pos, true, Some(&r.collision))?;
            w.compact_finished(|_| panic!("观察席不拥有爆炸"));
            assert!(w.has_inactive(id));
            assert!(w.resume_contact(id, 7010)?);
            let o = w.instances.last().unwrap();
            assert_eq!(o.id, local_id);
            assert!(o.history.objects.contains(&77));
            assert!(o.attack_boxes().is_empty());
            w.compact_finished(|_| unreachable!());
            assert!(peer.has_object(id));
            assert!(!peer.receive_object(22, ObjectMessage::Destroy(id), &r.collision)?);
            assert!(peer.receive_object(11, ObjectMessage::Destroy(id), &r.collision)?);
            assert!(!peer.has_object(id));
        } else {
            assert_eq!(seen.get(&48012), Some(&4), "{seen:?}");
            assert_eq!(seen.get(&30040), Some(&4), "{seen:?}");
        }
    }
    Ok(())
}

/// 50AA07 的反击只在来自独立对象的攻击上抽取。水属性独立恢复，火属性优先。
#[test]
fn jungle_tree_elements() -> Result<()> {
    let (_, _, mut b, _) = placement_fixture(3252, 6, 32)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let at = [510, 270, 90];
    let mut attack = AttackInfo {
        damage: 1200.,
        ..Default::default()
    };
    m.condition = Some([2, 0]);
    for (now, draw, object, count) in [
        (2000, 0, true, 0),
        (2001, 0, false, 0),
        (2002, 10, true, 0),
        (2003, 9, true, 1),
        (4003, 0, true, 1),
        (4004, 0, true, 2),
    ] {
        m.jungle_hit(
            &attack,
            now,
            MovementDirection::Left,
            None,
            object.then_some(at),
            || draw,
        )?;
        assert_eq!(m.native.lotus.len(), count);
    }
    for warning in &m.native.lotus {
        assert_eq!(
            (warning.index, warning.position, warning.speed),
            (30040, [510, 270, 0], 100)
        );
    }
    attack.elemental_properties.insert(1);
    m.jungle_hit(&attack, 4100, MovementDirection::Left, None, None, || 0)?;
    assert_eq!(m.sync.delayed.len(), 1);
    assert_eq!(m.sync.delayed[0].0.tick(4200), 12);
    attack.elemental_properties.insert(0);
    m.jungle_hit(&attack, 4300, MovementDirection::Left, None, None, || 0)?;
    assert_eq!(m.sync.delayed.len(), 1);
    Ok(())
}

/// 81A010 的 280 是横向门，三次扎根耗尽后不得因拔根重置次数。
#[test]
fn jungle_tree_slots() -> Result<()> {
    let (_, _, mut b, _) = placement_fixture(3201, 0, 30)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let [x, y, _] = m.position();
    let ready = |m: &Monster| {
        m.attack_timers
            .iter()
            .map(|t| matches!(t, AttackTimer::Ready))
            .collect::<Vec<_>>()
    };
    for (now, dx, far) in [(334, 280, false), (668, 281, true)] {
        m.tick_native_ai_mode(now);
        m.tree_mode(Some([x + dx, y, 0]), now, || 299)?;
        assert_eq!(ready(m), [true, far, far, false, false]);
    }
    for i in 0..3 {
        let now = 700 + i * 5;
        assert!(m.receive_root(19, &[1], now)?);
        assert_eq!(ready(m), [false, false, false, true, true]);
        m.switch(State::Waiting, now + 1)?;
        assert!(m.receive_root(20, &[], now + 2)?);
        m.switch(State::Waiting, now + 3)?;
        assert_eq!(ready(m), [true, true, true, false, false]);
    }
    assert!(!m.receive_root(19, &[1], 800)?);
    Ok(())
}

/// 从 TryGrab 的真实攻击框进入 17，按 13、05 的顺序交付给角色控制席，抓空只播 ETC 6。
#[test]
fn jungle_tree_contact() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(3251, 6, 32)?;
    let (_, _, mut peer, _) = placement_fixture(3251, 6, 32)?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut owner = actor(&pvf, 11, [x - 90, y, 0])?;
    let mut victim = actor(&pvf, 22, [x - 350, y, 0])?;
    owner.runtime.hit_enabled = false;
    victim
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    victim.runtime.attributes.set_base("[hp max]", 1000000)?;
    victim.runtime.assign_hp(1000000, true);
    for (id, b) in [(11, &mut host), (22, &mut peer)] {
        b.install_control(id, Some(group), 0);
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.right = false;
        m.probe_attack(2, 0)?;
    }
    let mut held = false;
    let mut released = false;
    let mut contacts = 0;
    for now in (0..12000).step_by(10) {
        victim.update(now, &Default::default(), Some(map))?;
        owner.runtime.resources.now_ms = now;
        host.monsters[0].state_changed = false;
        host.update(&mut owner, map, now, &[&victim])?;
        peer.update(&mut victim, map, now, &[&owner])?;
        for hit in std::mem::take(&mut host.hits) {
            assert_eq!(hit.target, [0x111, 22]);
            assert_eq!(
                peer.receive_native_contact(11, &hit, &mut victim, map, now)?,
                Some(true)
            );
            assert_eq!(
                peer.receive_native_contact(11, &hit, &mut victim, map, now)?,
                Some(false)
            );
            contacts += 1;
        }
        let m = &host.monsters[0];
        if m.state_changed {
            let packet = m.state_packet();
            let state = packet.state;
            if state == 17 {
                let mut invalid = packet.clone();
                invalid.arguments[1] = 33;
                assert!(!peer.receive_object(11, ObjectMessage::State(invalid), map)?);
            }
            assert!(peer.receive_object(11, ObjectMessage::State(packet), map)?);
            held |= state == 17;
            released |= state == 18;
            if !held && state == 0 {
                break;
            }
        }
        let hold = peer.monster_hold([0x111, 22]);
        if victim
            .runtime
            .update_body_hold(hold, map, hold.is_some(), false, None)
        {
            victim.apply_notifications(None)?;
        }
        if released {
            assert!(hold.is_none());
            break;
        }
    }
    assert!(
        held && released && (2..=4).contains(&contacts),
        "{held} {released} {contacts}"
    );
    assert!(victim.runtime.hp.value < 1000000);
    let (_, r, mut empty, _) = placement_fixture(3201, 0, 30)?;
    empty.install_control(11, None, 0);
    let m = &mut empty.monsters[0];
    let mut p = jungle_actor(&pvf, m, 100)?;
    m.probe_attack(1, 0)?;
    let mut missed = false;
    for now in (0..4000).step_by(10) {
        p.runtime.resources.now_ms = now;
        empty.update(&mut p, &r.collision, now, &[])?;
        let m = &empty.monsters[0];
        if m.attack_motion.extra == Some(6) {
            assert_eq!(m.state_packet().state, 8);
            missed = true;
            break;
        }
    }
    assert!(missed);
    Ok(())
}

/// 单人不走 collect_peer，多人先发创建再发销毁。反复发射后必须腾出同一个席位的对象编号。
#[test]
fn jungle_tree_recycle() -> Result<()> {
    use std::collections::BTreeSet;
    for shared in [false, true] {
        let (pvf, r, mut host, group) = placement_fixture(3251, 6, 32)?;
        host.install_control(11, shared.then_some(group), 0);
        let m = &mut host.monsters[0];
        let mut local = jungle_actor(&pvf, m, 100)?;
        local.runtime.damage.clock = || 0;
        let mut other = actor(&pvf, 22, local.runtime.position())?;
        other.runtime.hit_enabled = false;
        let scene: Arc<[_]> = Arc::from([super::candidate_test::character(11, 0, local.runtime.position())]);
        local
            .objects
            .install_scene([0x111, 11], false, scene.clone());
        m.set_master(Some(11), 0);
        m.control.target = Some(scene[0].key);
        assert!(m.receive_root(19, &[1], 0)?);
        let mut peak = 0;
        let mut live = BTreeSet::new();
        let mut spawned = 0;
        let others = if shared { vec![&other] } else { vec![] };
        let mut out = vec![];
        for now in (0..80000).step_by(40) {
            local.runtime.resources.now_ms = now;
            if now % 2200 == 0 && now < 70400 {
                let m = &mut host.monsters[0];
                // 只对同一控制席施压。两名玩家完全重合时房主可以周期性将怪物转给观察席。
                m.set_master(Some(11), now);
                m.probe_attack(3, now)?;
                for timer in &mut m.attack_timers {
                    timer.set_enabled(false);
                }
            }
            host.update(&mut local, &r.collision, now, &others)?;
            host.resolve_zealots(&pvf, &r.collision, &mut local, now)?;
            if shared {
                host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
                for message in out.drain(..) {
                    match message.opcode {
                        CREATE_PASSIVE_OBJECT => {
                            assert!(
                                live.insert(PassiveObjectHeader::decode(&message.body)?.identity)
                            );
                            spawned += 1;
                        }
                        DESTROY_OBJECT => assert!(
                            live.remove(&DestroyObjectPacket::decode_body(&message.body)?.0)
                        ),
                        _ => {}
                    }
                }
            } else {
                host.finish_solo_frame()?;
            }
            peak = peak.max(host.monsters[0].objects.published.len());
        }
        let w = &mut host.monsters[0].objects;
        let inactive: BTreeSet<_> = w
            .inactive_candidates(None)
            .map(|c| c.network.unwrap())
            .collect();
        let left = [
            w.instances.len(),
            w.effects.len(),
            w.published.len(),
            w.take_messages().len(),
            host.summons.shots.len(),
        ];
        eprintln!(
            "shared={shared} peak={peak}, emitted={} created={spawned} left={left:?}",
            host.summons.emitted.len()
        );
        assert!(
            host.summons
                .emitted
                .iter()
                .filter(|&&id| id == 30031)
                .count()
                >= 32 * 4
        );
        assert!(peak > 0);
        assert_eq!(left, [0; 5]);
        assert_eq!(inactive.len(), host.summons.emitted.len());
        assert_eq!(local.objects.summon_ids.len(), inactive.len());
        for &id in &inactive {
            assert!(host.has_object(id));
        }
        if shared {
            assert_eq!(live, inactive);
            assert_eq!(spawned, 2 * inactive.len());
        }
        local.objects.reset_for_room();
        assert!(local.objects.summon_ids.is_empty());
    }
    Ok(())
}
