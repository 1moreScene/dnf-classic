//! 仅改变角色站位、领主生命比例与来袭报文。选招和换招均由原房间自行执行。
use super::*;
use crate::collision::CollisionBox;
use std::collections::BTreeSet;

#[derive(Default)]
struct Replay {
    pillars: BTreeSet<[u16; 2]>,
    accepted: BTreeSet<[u16; 2]>,
    removed: BTreeSet<[u16; 2]>,
    wind: usize,
    broken: usize,
}

/// 用真实 9310 入口和领主类型，保留出生点、初始动作、难度、冷却和原攻击顺序。
fn boss_room() -> Result<(&'static Archive, Room, Battle, Battle)> {
    let (pvf, maps) = antberr_archive();
    let (mut room, _, group) = placement_with_maps(pvf, maps, 9310, 0, 60)?;
    let MapInfo::Create(info) = &mut room.start.info else {
        unreachable!()
    };
    info.monsters[0].monster_type = 3;
    let mut host = Battle::load(pvf, maps, &room, false, 0)?;
    let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
    for (b, seat) in [(&mut host, 11), (&mut peer, 22)] {
        b.install_control(seat, Some(group), 0);
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, 61456);
        assert_eq!(m.position(), [11, 285, 0]);
        m.set_master(Some(11), 0);
    }
    Ok((pvf, room, host, peer))
}

/// 逐包回放 05、15、17、33。观察席不得自行选招。只收集本体的状态 8。
fn relay_state(
    host: &mut Battle,
    peer: &mut Battle,
    room: &Room,
    now: i32,
    slots: &mut Vec<usize>,
    actor: &PlayerCharacter,
    replay: &mut Replay,
) -> Result<()> {
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
    for msg in out {
        if msg.opcode == DESTROY_OBJECT {
            let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
            assert!(replay.accepted.contains(&id) && replay.removed.insert(id));
            // 9459A1 对同帧已由 [DESTROY] 移除的物件不重复执行销毁。
            let live = |p: &Battle| {
                p.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .any(|o| !o.dead && o.peer_id == Some(id))
            };
            let before = live(peer);
            assert_eq!(
                peer.receive_object(11, ObjectMessage::Destroy(id), &room.collision)?,
                before
            );
            assert!(!live(peer), "17h {id:?} {now}");
        } else if msg.opcode == CREATE_PASSIVE_OBJECT {
            let p = PassiveObjectHeader::decode(&msg.body)?;
            let owner = p.owner.context("丢失物件来源")?;
            assert!(
                peer.receive_monster_creation(11, owner, p.identity, &msg, now, &actor.objects)?,
                "15h {} {now}",
                p.index
            );
            assert!(replay.accepted.insert(p.identity));
            if p.index == 8148 {
                replay.pillars.insert(p.identity);
            }
        } else if msg.opcode == DO_BEHAVIOR {
            let p = BehaviorPacket::decode_body(&msg.body)?;
            if p.source == host.monsters[0].identity() {
                assert!(peer.receive_wind(11, &p, actor, now), "33h {p:?} {now}");
                replay.wind += 1;
            } else {
                assert!(
                    peer.receive_monster_behavior_in_room(11, &p, now, &actor.objects)
                        .with_context(|| format!("33h {p:?} {now}"))?,
                    "33h {p:?} {now}"
                );
                if p.trigger == u16::MAX {
                    assert!(replay.pillars.contains(&p.source));
                    replay.broken += 1;
                }
            }
        } else if msg.opcode == SET_STATE {
            let packet = SetStatePacket::decode_body(&msg.body)?;
            if [packet.network_id, packet.object_id] == host.monsters[0].identity()
                && packet.state == 8
            {
                slots.push(packet.arguments[0].try_into()?);
            }
            assert!(peer.receive_object(11, ObjectMessage::State(packet), &room.collision)?);
        }
    }
    assert_eq!(
        host.monsters[0].state, peer.monsters[0].state,
        "{now} {slots:?}"
    );
    Ok(())
}

/// 满血的踩地、低血的召唤空行为、召唤冷却时的吐息分支都先由行动树选中，再由 ACT 连续切换。
#[test]
fn charnak_scasa_distance() -> Result<()> {
    for (hp, x, expected) in [
        (100, 410, &[11][..]),
        (60, 511, &[11][..]),
        (60, 512, &[24, 25, 26, 0, 1, 2, 3][..]),
        (30, 630, &[24, 25, 26, 0, 1, 2, 3][..]),
    ] {
        let (pvf, room, mut host, mut peer) = boss_room()?;
        let point = [x, 285, 0];
        let mut local = actor(pvf, 11, point)?;
        let mut remote = actor(pvf, 22, point)?;
        let scene: Arc<[Candidate]> = Arc::from([character(11, 0, point), character(22, 1, point)]);
        local
            .objects
            .install_scene([0x111, 11], false, scene.clone());
        remote.objects.install_scene([0x111, 22], false, scene);
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.hp = (i64::from(m.max_hp()) * hp / 100) as i32;
        }
        let mut slots = vec![];
        let mut replay = Replay::default();
        let mut peak = 0;
        let mut stomp = false;
        for now in (0..=22000).step_by(20) {
            local.runtime.resources.now_ms = now;
            remote.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[&remote])?;
            peer.update(&mut remote, &room.collision, now, &[&local])?;
            // 房间主循环在召唤物阶段把怪物 ACT 的 [SEND] 投递到目标物件。
            host.advance_revival_actors(now)?;
            peer.advance_revival_actors(now)?;
            relay_state(
                &mut host,
                &mut peer,
                &room,
                now,
                &mut slots,
                &remote,
                &mut replay,
            )?;
            assert_eq!(host.monsters.len(), 1);
            let m = &mut host.monsters[0];
            let objects = &m.objects.instances;
            peak = peak.max(
                objects
                    .iter()
                    .filter(|o| o.definition.index == 8148)
                    .count(),
            );
            stomp |= objects.iter().any(|o| o.definition.index == 8147)
                && objects.iter().any(|o| o.definition.index == 8700);
            local.particles.advance_monster_particles(
                pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
            if slots.len() >= expected.len() && m.state == State::Waiting {
                break;
            }
        }
        assert_eq!(slots, expected, "hp {hp}");
        assert_eq!(peak, if x <= 511 { 0 } else { 21 });
        assert_eq!(stomp, x <= 511);
        if x > 511 {
            assert_eq!(
                (replay.pillars.len(), replay.wind, replay.broken),
                (21, 1, 21)
            );
            assert_eq!(replay.pillars, replay.removed);
            for actor in [&local, &remote] {
                assert_eq!(actor.effects.visible_flashes(|_| false).count(), 1);
            }
            assert!(local.runtime.position()[0] < x);
        }
    }
    Ok(())
}

/// 用 13h 模拟二十次成功接触，触发 Stay.act 的累计受击；通过初始随机种子复现三种分支。
#[test]
fn charnak_scasa_reaction() -> Result<()> {
    let mut found = std::collections::BTreeSet::new();
    for seed in 1..=12 {
        let (pvf, room, mut host, mut peer) = boss_room()?;
        let mut local = actor(pvf, 11, [410, 285, 0])?;
        local.runtime.damage.random.borrow_mut().seed = seed;
        let before = host.monsters[0].hp;
        let mut slots = vec![];
        for n in 0..=20 {
            let now = n * 60;
            local.runtime.resources.now_ms = now;
            if n > 0 {
                let m = &mut host.monsters[0];
                local
                    .runtime
                    .resources
                    .motions
                    .hit_history
                    .reset_for_attack();
                local.runtime.resources.motions.attack = AttackInfo {
                    absolute_damage: 1,
                    ..Default::default()
                };
                let p = crate::global::network::SendHitObjectPacket(
                    &mut local,
                    [0x111, 11],
                    m.identity(),
                    CollisionBox::from_bounds([290, 285, 20, 10, 10, 10]),
                    false,
                );
                assert!(m.receive_attack(
                    &mut local,
                    &p,
                    true,
                    &host.rules,
                    &mut host.effects,
                    None
                )?);
                assert!(!m.receive_attack(
                    &mut local,
                    &p,
                    true,
                    &host.rules,
                    &mut host.effects,
                    None
                )?);
            }
            host.update(&mut local, &room.collision, now, &[])?;
            relay_state(
                &mut host,
                &mut peer,
                &room,
                now,
                &mut slots,
                &local,
                &mut Replay::default(),
            )?;
            if n < 20 {
                assert!(slots.is_empty());
            }
        }
        assert!(host.monsters[0].hp < before);
        assert_eq!(slots.len(), 1);
        found.insert(slots[0]);
        if found.len() == 3 {
            break;
        }
    }
    assert_eq!(found, std::collections::BTreeSet::from([13, 14, 15]));
    Ok(())
}

/// 7ACCE0 先用本击扣血前的 HP 执行 Event.ai。距原点 1089，周期树没有可选攻击。
#[test]
fn charnak_scasa_event() -> Result<()> {
    for (hp, stuck, expected) in [(100, false, false), (60, true, false), (60, false, true)] {
        let (pvf, room, mut host, mut peer) = boss_room()?;
        let mut p = actor(pvf, 11, [1100, 285, 0])?;
        for now in (0..=2200).step_by(20) {
            p.runtime.resources.now_ms = now;
            host.update(&mut p, &room.collision, now, &[])?;
        }
        let m = &mut host.monsters[0];
        assert_eq!(m.state, State::Waiting);
        m.hp = (i64::from(m.max_hp()) * hp / 100) as i32;
        let before = m.hp;
        p.runtime.resources.motions.attack = AttackInfo {
            absolute_damage: 10,
            ..Default::default()
        };
        let hit = crate::global::network::SendHitObjectPacket(
            &mut p,
            [0x111, 11],
            m.identity(),
            CollisionBox::from_bounds([290, 285, 20, 10, 10, 10]),
            stuck,
        );
        // 传入固定种子，545770 的初值和 get random() 读不同的随机数。
        p.runtime.damage.random.borrow_mut().seed = 1;
        assert!(m.receive_attack(&mut p, &hit, true, &host.rules, &mut host.effects, None)?);
        assert_eq!(before == m.hp, stuck || expected);
        let mut slots = vec![];
        relay_state(
            &mut host,
            &mut peer,
            &room,
            2200,
            &mut slots,
            &p,
            &mut Replay::default(),
        )?;
        assert_eq!(
            slots,
            if expected { vec![0] } else { vec![] },
            "{hp} {stuck}"
        );
    }
    Ok(())
}

#[path = "ai_test.rs"]
mod ai_test;
