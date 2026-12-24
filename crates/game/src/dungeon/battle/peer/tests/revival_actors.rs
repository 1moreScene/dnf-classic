//! 诺伊佩拉的实际地图、AI 和末动作。
use super::*;
use crate::action::{Command, Event, Program, Subject};
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{BehaviorPacket, DO_BEHAVIOR, passive_network};

/// 在同一名祭司前放置不同怪物留下的 8255，比较本机和远端实例的触发范围及行为控制权。
#[test]
fn revival_actors_cast() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7104, 3, 58)?;
    let mut player = actor(&pvf, 11, [410, 284, 0])?;
    let definition = Arc::new(ObjectDefinition::load(&pvf, 8255)?);
    let priest = &battle.monsters[0];
    assert_eq!(priest.info.monster_index, 56801);
    assert!(priest.data.action.is_some());
    let cast = priest.data.attack_slot(0).context("missing casting")?;
    let dash = priest.data.attack_slot(1).context("missing dash")?;
    let [x, y, z] = priest.position();
    let program = priest.data.skills[dash].motion.movement.as_ref().unwrap();
    let subject = Subject {
        me: priest.object_candidate().unwrap(),
        frame: 0,
        objects: &[],
        master: None,
        hit: None,
        attacker: None,
        removed: None,
    };
    for axis in 0..3 {
        let mut state = crate::action::State::new(program, 0);
        let commands = state.dispatch(
            program,
            Event::MoveCollision(Some(axis)),
            0,
            &mut BTreeMap::new(),
            &mut crate::random::SeededRandom { seed: 0 },
            &subject,
        );
        assert_eq!(
            commands
                .iter()
                .any(|c| matches!(c, Command::SetAction(crate::action::ActionTarget::Stand))),
            axis == 0
        );
    }
    let (_, _, other, _) = placement_fixture(7104, 0, 58)?;
    let mummy = &other.monsters[0];
    for (n, offset, seat) in [(1, 150, 0), (2, 151, 0), (3, 149, 1)] {
        let mut info = mummy.info.clone();
        info.monster_unique_id += n;
        let mut m = Monster::spawn(mummy.data.clone(), info, mummy.position(), true, 0)?;
        m.objects.remote = seat != 0;
        m.acknowledged = true;
        m.hp = 0;
        m.objects.create_stationary(
            definition.clone(),
            [x + offset, y, z],
            true,
            0,
            0,
            (passive_network(seat), Some(n)),
        )?;
        battle.monsters.push(m);
    }
    battle.install_control(11, None, 0);
    battle.prepare_ai_events(&player, &[], 2400)?;
    let m = &mut battle.monsters[0];
    for (right, now, slot) in [(false, 2400, dash), (true, 3000, cast)] {
        m.right = right;
        let next = m.decide_attack(
            player.runtime.position(),
            0,
            now,
            || 0,
            |m, q| m.query(q, player.runtime.position()),
        );
        assert_eq!(next, Some(slot));
    }
    // 施法并非接触即释放。先让冲刺的 CHECKED NO 触发动作 0，再检查施法帧。
    m.switch(State::Attack(dash), 3000)?;
    battle.update(&mut player, &room.collision, 3000, &[])?;
    assert_eq!(battle.monsters[0].state, State::Attack(cast));
    let mut sent = vec![];
    for now in (3001..=5000).step_by(20) {
        battle.update(&mut player, &room.collision, now, &[])?;
        let frame = battle.monsters[0].animation.frame;
        let mut queued = vec![];
        for (_, target, command) in &battle.monsters[0].objects.directed {
            if matches!(command, Command::SendBehavior(_)) {
                assert_eq!(frame, Some(5));
                queued.push(target.network.unwrap());
            }
        }
        battle.advance_revival_actors(now)?;
        if !queued.is_empty() {
            assert_eq!(queued, [[passive_network(0), 1], [passive_network(1), 3]]);
            let remote = &mut battle.monsters[3].objects;
            remote.advance(now, [0; 3], false)?;
            assert!(remote.take_messages().is_empty() && remote.directed.is_empty());
            assert_eq!(remote.instances.len(), 1);
            let objects = &mut battle.monsters[1].objects;
            objects.advance(now, [0; 3], false)?;
            for msg in objects
                .take_messages()
                .iter()
                .filter(|p| p.opcode == DO_BEHAVIOR)
            {
                let p = BehaviorPacket::decode_body(&msg.body)?;
                assert_eq!(p.source, [passive_network(0), 1]);
                assert_eq!(p.targets, [p.source]);
                assert_eq!((p.action, p.trigger, p.behavior), ([0, 0], u16::MAX, 0));
                sent.push(p);
            }
            assert!(
                matches!(objects.directed.as_slice(), [(_, _, Command::SpawnSummon(s))] if s.index == 61000 && s.level == 58 && s.team == 100)
            );
            assert!(objects.instances.is_empty());
            break;
        }
    }
    assert_eq!(sent.len(), 1);
    assert_eq!(battle.monsters[2].objects.instances.len(), 1);
    // 第一席已回收实例 1。下帧不能从上次 ACT 快照恢复它，也不能把同本地编号的其它表一起删掉。
    battle.install_native_targets(&mut player, &[])?;
    let ids = player.objects.action_scene().iter()
        .filter(|c| c.kind == crate::action::Kind::Passive(8255))
        .filter_map(|c| c.network)
        .collect::<Vec<_>>();
    assert_eq!(ids, [[passive_network(0), 2], [passive_network(1), 3]]);
    Ok(())
}

/// 7106 在 56408 末动作第 14 帧统计 61004。重复匹配也只在 ME 执行一次，空列表不会创建。
#[test]
fn revival_actors_rift_condition() -> Result<()> {
    let (pvf, _, battle, _) = placement_fixture(7106, 0, 58)?;
    let (_, _, rift, _) = placement_fixture(7106, 1, 58)?;
    let me = battle.monsters[0].object_candidate().unwrap();
    let portal = rift.monsters[0].object_candidate().unwrap();
    let (path, mob) = Doc::load(&pvf, &Doc::paths(&pvf)?, 56408)?;
    let act = mob.resource(&path, "[last action]", 0)?.unwrap();
    let doc = crate::action::playback_document(&pvf.read(&act)?)?;
    let program = Program::compile_for_playback(&doc)?;
    for (frame, count, expected) in [(13, 1, 0), (14, 0, 0), (14, 1, 1), (14, 2, 1), (15, 1, 0)] {
        let mut objects = vec![me];
        for i in 0..count {
            let id = [0x211, 10001 + i];
            objects.push(crate::action::Candidate {
                key: crate::action::Key::Monster(id),
                network: Some(id),
                ..portal
            });
        }
        let subject = Subject {
            me,
            objects: &objects,
            frame,
            master: None,
            hit: None,
            attacker: None,
            removed: None,
        };
        let mut state = crate::action::State::new(&program, 0);
        let commands = state.dispatch(
            &program,
            Event::Frame(frame as usize),
            0,
            &mut BTreeMap::new(),
            &mut crate::random::SeededRandom { seed: 0 },
            &subject,
        );
        assert_eq!(
            commands
                .iter()
                .filter(|c| matches!(c,Command::Create(c) if c.index == 8858))
                .count(),
            expected
        );
    }
    Ok(())
}

/// 两端从 61000 的死亡开始。祭司由第二席控制，第一席管理 8255，只有后者发布 33、16 和 17。
#[test]
fn revival_actors_peer() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(7104, 0, 58)?;
    let (_, _, mut peer, _) = placement_fixture(7104, 0, 58)?;
    let (_, _, template, _) = placement_fixture(7104, 3, 58)?;
    let priest = &template.monsters[0];
    let cast = priest.data.attack_slot(0).unwrap();
    let mut local = actor(&pvf, 11, [410, 284, 0])?;
    let mut other = actor(&pvf, 22, [420, 284, 0])?;
    let map = &room.collision;
    let mut scene = death::DeathScene::load(&pvf)?;
    let mut remote = death::DeathScene::load(&pvf)?;
    for (battle, actor) in [(&mut host, 11), (&mut peer, 22)] {
        battle.install_control(actor, Some(group), 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, 61000);
        m.confirm_death()?;
    }
    let mut child = None;
    let mut seen = vec![];
    for now in (0..=8000).step_by(20) {
        host.update(&mut local, map, now, &[&other])?;
        peer.update(&mut other, map, now, &[&local])?;
        host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, now)?;
        peer.resolve_monster_summons(&pvf, map, &mut other, &mut remote.scene, now)?;
        let mut echo = vec![];
        peer.collect_peer([0x111, 22], [0; 2], now, &mut echo)?;
        assert!(!echo.iter().any(|p| matches!(
            p.opcode,
            CREATE_PASSIVE_OBJECT | DO_BEHAVIOR | SUMMON_MONSTER
        )));
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    assert_eq!(p.index, 8255);
                    assert_eq!(p.owner, Some([MAP_OBJECT_NETWORK, 10000]));
                    assert!(child.replace(p.identity).is_none());
                    assert_eq!(peer.receive_last_child(&pvf, 11, &p, now)?, Some(true));
                    assert_eq!(peer.receive_last_child(&pvf, 11, &p, now)?, Some(false));
                    // 固定施法时机，另一个用例检查选招。两端在相同施法帧执行 DIRECT。
                    for battle in [&mut host, &mut peer] {
                        let mut info = priest.info.clone();
                        info.monster_unique_id += 1;
                        let mut m = Monster::spawn(
                            priest.data.clone(),
                            info,
                            p.position.map(i32::from),
                            true,
                            now,
                        )?;
                        m.set_master(Some(22), now);
                        m.switch(State::Attack(cast), now)?;
                        battle.monsters.push(m);
                    }
                }
                DO_BEHAVIOR => {
                    let p = BehaviorPacket::decode_body(&msg.body)?;
                    assert_eq!(Some(p.source), child);
                    assert_eq!((p.trigger, p.behavior), (u16::MAX, 0));
                    assert_eq!(p.targets, [p.source]);
                    assert!(!peer.receive_monster_behavior(22, &p, now)?);
                    assert!(peer.receive_monster_behavior(11, &p, now)?);
                }
                SUMMON_MONSTER => {
                    let p = SummonPacket::decode_body(&msg.body)?;
                    assert_eq!(Some(p.source), child);
                    assert_eq!(p.monsters.len(), 1);
                    let row = &p.monsters[0];
                    assert_eq!((row.index, row.level, p.team), (61000, 58, 100));
                    assert!(peer.receive_summon(&pvf, map, &local, p.clone(), now)?);
                    assert!(!peer.receive_summon(&pvf, map, &local, p, now)?);
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    assert_eq!(Some(id), child);
                    assert!(peer.receive_object(11, ObjectMessage::Destroy(id), map)?);
                }
                _ => continue,
            }
            seen.push(msg.opcode);
        }
        if seen.last() == Some(&DESTROY_OBJECT) {
            break;
        }
    }
    assert_eq!(
        seen,
        [
            CREATE_PASSIVE_OBJECT,
            DO_BEHAVIOR,
            SUMMON_MONSTER,
            DESTROY_OBJECT
        ]
    );
    for battle in [&host, &peer] {
        assert_eq!(battle.monsters.len(), 3);
        let revived = &battle.monsters[2];
        assert!(revived.hp > 0 && revived.hostile && !revived.is_map_monster());
        assert_eq!(revived.info.monster_index, 61000);
    }
    Ok(())
}
