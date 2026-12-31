//! 绿都格罗兹尼原 MAP、MOB、ACT。控制席与观察席分别维护自己的实例和对象标识。
use super::*;
#[path = "grozni/natural_test.rs"]
mod natural;
use crate::action::Candidate;
use dnf_protocol::peer::{
    BehaviorPacket, CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, StationaryObjectPacket,
};

/// 进入的五帧各调用三次相同行为。时间停止只在每个筛选出的敌人位置创建一份。
#[test]
fn grozni_controlled_creations() -> Result<()> {
    for (slot, index, expected) in [(5, 8035, 15), (2, 8028, 2)] {
        let (pvf, room, mut host, party) = placement_fixture(11217, 3, 56)?;
        let (_, _, mut peer, _) = placement_fixture(11217, 3, 56)?;
        host.install_control(11, Some(party), 0);
        peer.install_control(22, Some(party), 0);
        let [x, y, _] = host.monsters[0].position();
        let mut local = actor(&pvf, 11, [x - 60, y, 0])?;
        let mut remote = actor(&pvf, 22, [x - 120, y, 0])?;
        let scene: Arc<[Candidate]> = Arc::from([
            candidate_test::character(11, 0, local.runtime.position()),
            candidate_test::character(22, 1, remote.runtime.position()),
        ]);
        local
            .objects
            .install_scene([0x111, 11], false, scene.clone());
        remote.objects.install_scene([0x111, 22], false, scene);
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.control.target = Some(crate::action::Key::Character([0x111, 11]));
            m.probe_attack(slot, 0)?;
        }
        let mut positions = vec![];
        let mut groups = BTreeMap::new();
        for now in (0..=4000).step_by(20) {
            local.runtime.resources.now_ms = now;
            remote.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[&remote])?;
            peer.update(&mut remote, &room.collision, now, &[&local])?;
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            let owner = host.monsters[0].identity();
            for msg in out {
                match msg.opcode {
                    DO_BEHAVIOR => {
                        let p = BehaviorPacket::decode_body(&msg.body)?;
                        if p.source != owner {
                            continue;
                        }
                        assert!(!peer.receive_monster_behavior_in_room(
                            22,
                            &p,
                            now,
                            &remote.objects
                        )?);
                        assert!(
                            peer.receive_monster_behavior_in_room(11, &p, now, &remote.objects)?,
                            "slot {slot}, time {now}, {p:?}"
                        );
                        let n = groups.entry(p.trigger).or_insert(0);
                        *n += 1;
                        if *n == if slot == 5 { 3 } else { 1 } {
                            assert!(!peer.receive_monster_behavior_in_room(
                                11,
                                &p,
                                now,
                                &remote.objects
                            )?);
                        }
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        if p.owner != Some(owner) {
                            continue;
                        }
                        assert_eq!(p.index, index);
                        let id = p.identity;
                        assert!(
                            peer.receive_monster_creation(
                                11,
                                owner,
                                id,
                                &msg,
                                now,
                                &remote.objects
                            )?,
                            "slot {slot}, time {now}, {p:?}"
                        );
                        assert!(!peer.receive_monster_creation(
                            11,
                            owner,
                            id,
                            &msg,
                            now,
                            &remote.objects
                        )?);
                        positions.push(p.position.map(i32::from));
                    }
                    _ => {}
                }
            }
            if positions.len() >= expected {
                peer.resolve_act_targets(&mut remote, &room.collision, now)?;
                break;
            }
        }
        assert_eq!(positions.len(), expected, "slot {slot}, {groups:?}");
        assert_eq!(peer.monsters[0].objects.instances.len(), expected);
        if slot == 5 {
            assert_eq!(groups.into_values().collect::<Vec<_>>(), [3; 5]);
            assert!(
                positions
                    .iter()
                    .all(|p| (-150..150).contains(&(p[1] - y)) && p[2] == 0)
            );
        } else {
            assert_eq!(groups.into_values().collect::<Vec<_>>(), [1]);
            for actor in [&local, &remote] {
                assert!(positions.contains(&actor.runtime.position()));
                assert!(
                    actor
                        .runtime
                        .appendages
                        .changes()
                        .any(|c| c.percent && c.value == -70.)
                );
            }
        }
    }
    Ok(())
}

/// 同一个无主体攻击槽进入三种原 ETC 动作。动作、起手附层、PTL 和对应 05h 都应保留。
#[test]
fn grozni_tree_variants() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(11209, 0, 56)?;
    battle.install_control(11, None, 0);
    let [x, y, _] = battle.monsters[0].position();
    let mut player = actor(&pvf, 11, [x - 90, y, 0])?;
    let target = candidate_test::character(11, 0, player.runtime.position());
    player
        .objects
        .install_scene([0x111, 11], false, Arc::from([target]));
    player.runtime.hit_enabled = false;
    let mut seen = std::collections::BTreeSet::new();
    let mut shots = std::collections::BTreeSet::new();
    for now in (0..=90000).step_by(20) {
        player.runtime.resources.now_ms = now;
        battle.update(&mut player, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        if let State::Custom(i) = m.state {
            assert!(i < 3);
            assert_eq!(usize::from(m.state_packet().state), 17 + i);
            if m.animation.frame == Some(4)
                && m.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 8004 && o.particle.is_some())
            {
                assert!(m.attached.len() >= 2);
                shots.insert(i);
            }
            seen.insert(i);
        }
        if shots.len() == 3 {
            break;
        }
    }
    assert_eq!(seen, [0, 1, 2].into_iter().collect());
    assert_eq!(shots, seen);
    Ok(())
}

/// 检查独立释放体的后继对象，覆盖投球、入场三种外观、抬起、计时和攻击。
#[test]
fn grozni_child_actions() -> Result<()> {
    for (slot, child) in [(0, 8025), (5, 8036)] {
        let (pvf, room, mut battle, _) = placement_fixture(11217, 3, 56)?;
        battle.install_control(11, None, 0);
        let [x, y, _] = battle.monsters[0].position();
        let mut player = actor(&pvf, 11, [x - 90, y, 0])?;
        let target = candidate_test::character(11, 0, player.runtime.position());
        player
            .objects
            .install_scene([0x111, 11], false, Arc::from([target]));
        player.runtime.hit_enabled = false;
        player.runtime.damage.random.borrow_mut().seed = 123;
        let m = &mut battle.monsters[0];
        m.control.target = Some(target.key);
        m.probe_attack(slot, 0)?;
        let mut track = BTreeMap::new();
        let mut emitted = None;
        for now in (0..=12000).step_by(20) {
            player.runtime.resources.now_ms = now;
            battle.update(&mut player, &room.collision, now, &[])?;
            battle.resolve_last_actions(&pvf, &room.collision, &mut player, now)?;
            for o in &battle.monsters[0].objects.instances {
                if o.definition.index == 8035 {
                    if let [10, action] = o.action_pair()? {
                        assert!(action <= 6);
                        track.entry(action).or_insert(now);
                    }
                }
                if o.definition.index == child {
                    assert_eq!(o.particle.is_some(), child == 8025);
                    emitted = Some(now);
                }
            }
            if emitted.is_some() {
                break;
            }
        }
        assert!(emitted.is_some(), "slot {slot}, {track:?}");
        if slot == 5 {
            assert!((4..=6).any(|n| track.contains_key(&n)));
            assert!(track[&1] > track[&0]);
            assert!(track[&2] >= track[&1] + 4500);
        }
    }
    Ok(())
}

/// 二帧的 ETC_COMMAND 应只给在场稻草人传递当前目标，持续时间按原 ACT 计。
#[test]
fn grozni_darkcrow_order() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(11207, 1, 56)?;
    let (_, _, mut crow, _) = placement_fixture(11201, 0, 56)?;
    let mut recipient = crow.monsters.remove(0);
    recipient.info.monster_unique_id += 1;
    let pos = battle.monsters[0].position();
    battle.monsters.push(recipient);
    battle.install_control(11, None, 0);
    let mut player = actor(&pvf, 11, pos)?;
    let target = candidate_test::character(11, 0, pos);
    player
        .objects
        .install_scene([0x111, 11], false, Arc::from([target]));
    let source = &mut battle.monsters[0];
    source.control.target = Some(target.key);
    source.probe_attack(4, 0)?;
    for now in (0..=2000).step_by(20) {
        player.runtime.resources.now_ms = now;
        battle.update(&mut player, &room.collision, now, &[])?;
        let recipient = &mut battle.monsters[1];
        if let Some(order) = &recipient.order {
            assert_eq!(order.command, 1);
            assert_eq!(recipient.command_focus(now + 999), Some([0x111, 11]));
            assert_eq!(recipient.command_focus(now + 1000), None);
            return Ok(());
        }
    }
    anyhow::bail!("未收到稻草人命令")
}

/// 事件树由同版 Event.ai 装载。无色消耗与受击使用不同的分支，分别进入震击和空中移动。
#[test]
fn grozni_event_tree() -> Result<()> {
    let (_, _, mut battle, _) = placement_fixture(11217, 3, 56)?;
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let target = [x - 90, y, 0];
    m.switch(State::Waiting, 0)?;
    assert!(!m.hit_event(target, 0, ai::Event::Cube(0, false), 3000, || 0, |_| false)?);
    for (event, slot, now) in [
        (ai::Event::Cube(1, false), 1, 3020),
        (ai::Event::Hit(false), 3, 3040),
    ] {
        assert!(m.hit_event(target, 0, event, now, || 0, |_| false)?);
        assert_eq!(m.state, State::Attack(m.data.attack_slot(slot).unwrap()));
    }
    Ok(())
}
