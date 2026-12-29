//! 用原图摆放和脚本逐帧驱动末动作及下一代召唤物。
use super::*;
use crate::passive_object::ObjectDefinition;

/// 三名骑士各用自己的物件与主体时钟，重生后的下一次死亡仍会创建新的倒计时。
#[test]
fn last_actions_avengers() -> Result<()> {
    for (row, index, child) in [(0, 61348, 8076), (1, 61349, 8077), (2, 61347, 8075)] {
        let (pvf, room, mut battle, _) = placement_fixture(16205, row, 60)?;
        let map = &room.collision;
        battle.install_control(11, None, 0);
        let mut local = actor(&pvf, 11, [410, 284, 0])?;
        let mut scene = death::DeathScene::load(&pvf)?;
        let pos = battle.monsters[0].position();
        assert_eq!(battle.monsters[0].info.monster_index, index);
        battle.monsters[0].confirm_death()?;
        for now in [0, 300, 9999, 10000, 10001] {
            battle.update(&mut local, map, now, &[])?;
            battle.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, now)?;
            assert_eq!(battle.open(), now < 10000);
            assert_eq!(battle.monsters.len(), if now < 10000 { 1 } else { 2 });
            assert_eq!(
                battle.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .filter(|o| o.definition.index == child && !o.dead)
                    .count(),
                usize::from(now < 10000),
                "{index} {now}"
            );
        }
        let m = &mut battle.monsters[1];
        assert_eq!(
            (m.info.monster_index, m.info.monster_level, m.team()),
            (index, 60, 100)
        );
        assert_eq!(m.position(), pos);
        assert!(!m.is_map_monster());
        m.confirm_death()?;
        for now in [10001, 10300, 10301, 20000, 20001, 20002] {
            battle.update(&mut local, map, now, &[])?;
            battle.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, now)?;
            assert_eq!(
                battle.monsters.iter().filter(|m| m.hp > 0).count(),
                usize::from(now >= 20001),
                "{index} {now}"
            );
        }
    }
    Ok(())
}

/// 第十四帧再查裂缝，不能在死亡时提前决定，且首帧召唤不会等到下一次更新。
#[test]
fn last_actions_rift() -> Result<()> {
    for alive in [false, true] {
        let (pvf, room, mut battle, _) = placement_fixture(7106, 0, 58)?;
        let (_, _, mut portal, _) = placement_fixture(7106, 1, 58)?;
        let mut gate = portal.monsters.remove(0);
        gate.info.monster_unique_id += 1;
        battle.monsters.push(gate);
        let map = &room.collision;
        battle.install_control(11, None, 0);
        let mut local = actor(&pvf, 11, [410, 284, 0])?;
        let mut scene = death::DeathScene::load(&pvf)?;
        battle.monsters[0].confirm_death()?;
        for now in [0, 300, 1169, 1170, 1450] {
            if now == 1170 && !alive {
                battle.monsters[1].confirm_death()?;
            }
            battle.update(&mut local, map, now, &[])?;
            battle.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, now)?;
            assert_eq!(
                battle.monsters.len(),
                2 + usize::from(alive && now >= 1170),
                "{now} {alive}"
            );
            if battle.monsters.len() == 3 {
                let m = &battle.monsters[2];
                assert_eq!(
                    (m.info.monster_index, m.info.monster_level, m.team()),
                    (61423, 60, 100)
                );
                if now == 1170 {
                    assert_eq!(m.position()[2], 3);
                }
                assert!(m.data.last_action.is_none());
            }
        }
    }
    Ok(())
}

/// 投石车移除后原 21h 编号仍能标记末动作来源，基础动作强制朝左覆盖初始方向。
#[test]
fn last_actions_catapult() -> Result<()> {
    for right in [false, true] {
        let (pvf, room, mut battle, _) = placement_fixture(9001, 0, 41)?;
        battle.install_control(11, None, 0);
        let mut local = actor(&pvf, 11, [410, 284, 0])?;
        let mut world = ObjectWorld::default();
        world.create_stationary(
            Arc::new(ObjectDefinition::load(&pvf, 8104)?),
            [1478, 462, 0],
            right,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(10)),
        )?;
        world.instances[0].damage_from(
            crate::action::Key::Character([0x111, 11]),
            4000,
            true,
            0,
        )?;
        for now in [0, 99, 100, 300] {
            world.advance(now, [0; 3], false)?;
            battle.resolve_map_last_actions(&pvf, &room.collision, &mut world, &mut local, now)?;
            assert_eq!(battle.monsters.len(), 1 + usize::from(now >= 100), "{now}");
        }
        let m = &battle.monsters[1];
        assert_eq!(
            (m.info.monster_index, m.info.monster_level, m.team()),
            (56705, 41, 100)
        );
        assert_eq!(m.source(), Some([MAP_OBJECT_NETWORK, 10]));
        assert_eq!(m.position(), [1458, 462, 60]);
    }
    Ok(())
}

/// 同一批送达致死 05、0C 和 15，接收端不依赖更晚的频道确认。十秒后再核对 16 与 17。
#[test]
fn last_actions_peer_death() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(16205, 1, 60)?;
    let (_, _, mut peer, _) = placement_fixture(16205, 1, 60)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [410, 284, 0])?;
    let mut other = actor(&pvf, 22, [430, 290, 0])?;
    let map = &room.collision;
    let mut scene = death::DeathScene::load(&pvf)?;
    let mut events = vec![];
    for now in [0, 300, 9999, 10000, 10001] {
        host.update(&mut local, map, now, &[&other])?;
        if now == 0 {
            let m = &mut host.monsters[0];
            m.apply_damage(
                m.hp,
                Some(11),
                &AttackInfo::default(),
                MovementDirection::Left,
                0,
                now,
            )?;
        }
        host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, now)?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    assert_eq!((now, p.index), (0, 8077));
                    assert!(peer.monsters[0].death.is_some());
                    assert_eq!(peer.receive_last_child(&pvf, 11, &p, now)?, Some(true));
                    assert_eq!(peer.receive_last_child(&pvf, 11, &p, now)?, Some(false));
                }
                DO_BEHAVIOR => {
                    let p = BehaviorPacket::decode_body(&msg.body)?;
                    assert!(peer.receive_monster_behavior(11, &p, now)?);
                }
                SUMMON_MONSTER => {
                    let p = SummonPacket::decode_body(&msg.body)?;
                    let mut wrong = p.clone();
                    wrong.monsters[0].level += 1;
                    assert!(!peer.receive_summon(&pvf, map, &local, wrong, now)?);
                    assert!(peer.receive_summon(&pvf, map, &local, p.clone(), now)?);
                    assert!(!peer.receive_summon(&pvf, map, &local, p, now)?);
                }
                _ => {
                    if let Some(obj) =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                    {
                        assert!(peer.receive_object(11, obj, map)?);
                    }
                    if msg.opcode != DESTROY_OBJECT {
                        continue;
                    }
                }
            }
            events.push(msg.opcode);
        }
        peer.update(&mut other, map, now, &[&local])?;
        peer.resolve_monster_summons(&pvf, map, &mut other, &mut scene.scene, now)?;
        if now == 300 {
            peer.monsters[0].confirm_death()?;
            host.monsters[0].confirm_death()?;
        }
    }
    assert_eq!(
        events,
        [
            CREATE_PASSIVE_OBJECT,
            DO_BEHAVIOR,
            SUMMON_MONSTER,
            DESTROY_OBJECT
        ]
    );
    assert_eq!(peer.monsters.len(), 2);
    assert_eq!(peer.monsters[1].identity(), host.monsters[1].identity());
    assert!(peer.monsters[0].objects.directed.is_empty());
    Ok(())
}

/// 间隔较大的对等端可能在两帧之间连续收到 17、16。短动画补播不能再次允许相同的召唤。
#[test]
fn last_actions_catapult_peer() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(9001, 0, 41)?;
    let (_, _, mut peer, _) = placement_fixture(9001, 0, 41)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [410, 284, 0])?;
    let map = &room.collision;
    let mut world = ObjectWorld::default();
    let mut replica = ObjectWorld::default();
    let source = [MAP_OBJECT_NETWORK, 10];
    for (objects, remote) in [(&mut world, false), (&mut replica, true)] {
        objects.install_map_control(Arc::from([]), remote);
        objects.create_stationary(
            Arc::new(ObjectDefinition::load(&pvf, 8104)?),
            [1478, 462, 0],
            true,
            0,
            0,
            (source[0], Some(source[1])),
        )?;
        objects.advance(0, [0; 3], true)?;
    }
    for msg in world
        .take_messages()
        .iter()
        .filter(|p| p.opcode == DO_BEHAVIOR)
    {
        replica.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?, 0)?;
    }
    world.instances[0].damage(4000, true, 10)?;
    replica.receive_destroy(source)?;
    for now in [10, 110] {
        world.advance(now, [0; 3], true)?;
        host.resolve_map_last_actions(&pvf, map, &mut world, &mut local, now)?;
    }
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0; 2], 110, &mut out)?;
    let msg = out
        .iter()
        .find(|p| p.opcode == SUMMON_MONSTER)
        .context("missing catapult 16")?;
    let mut p = SummonPacket::decode_body(&msg.body)?;
    assert!(peer.receive_map_summon(&pvf, map, &local, &mut replica, p.clone(), 110)?);
    replica.advance(110, [0; 3], true)?;
    p.monsters[0].identity[1] ^= 1;
    assert!(!peer.receive_map_summon(&pvf, map, &local, &mut replica, p, 111)?);
    assert_eq!(peer.monsters.len(), 2);
    #[cfg(debug_assertions)]
    {
        // 投石车已通过 16 生成敌人，清房回执先于 06。仅接管方发一次 17，不上报地图击杀。
        let mut other = actor(&pvf, 22, [430, 290, 0])?;
        let id = host.monsters[1].identity();
        for battle in [&mut host, &mut peer] {
            battle.monsters[0].confirm_death()?;
            assert!(!battle.open());
            assert_eq!(battle.monsters[1].master(), None);
            battle.gm_clear_enemies()?;
            assert!(battle.monsters[1].hp > 0);
        }
        host.monsters[1].set_master(Some(22), 110);
        assert!(peer.receive_master(11, id, 22));
        let mut removed = 0;
        for now in [111, 411, 511] {
            assert!(peer.update(&mut other, map, now, &[&local])?.is_empty());
            let mut out = vec![];
            peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
            for msg in transfer(1, out)? {
                if let Some(obj) =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |id| host.motion(id))?
                    && obj.identity() == id
                {
                    removed += usize::from(matches!(obj, ObjectMessage::Destroy(_)));
                    assert!(host.receive_object(22, obj, map)?);
                }
            }
            assert!(host.update(&mut local, map, now, &[&other])?.is_empty());
        }
        assert_eq!(removed, 1);
        assert!(!host.has_object(id) && !peer.has_object(id));
        assert!(host.open() && peer.open());
    }
    Ok(())
}

/// 逐个装载原登记表中有末动作的 MOB。核对原档唯一缺失主体，避免列举召唤模板作为白名单。
#[test]
fn last_actions_catalog() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let paths = Doc::paths(&pvf)?;
    let mut missing = vec![];
    let mut count = 0;
    for &key in paths.keys() {
        let id = u16::try_from(key)?;
        let (path, doc) = Doc::load(&pvf, &paths, id)?;
        let Some(last) = doc
            .last("[last action]")
            .and_then(|r| r.values.first())
            .filter(|v| !v.is_empty())
        else {
            continue;
        };
        count += 1;
        if ObjectDefinition::monster_last(&pvf, id, 0, &path, last)?.is_none() {
            missing.push(id);
        }
    }
    assert_eq!(count, 44);
    assert_eq!(missing, [56106]);
    Ok(())
}

/// 以同一份非循环 ACT 比较 4ABD02 的构造标志。该实验只改变类型，不改变原图摆放。
#[test]
fn last_actions_auto_removal() -> Result<()> {
    let (pvf, _, _, _) = placement_fixture(7106, 0, 58)?;
    let (path, mob) = Doc::load(&pvf, &Doc::paths(&pvf)?, 56408)?;
    let last = &mob.field("[last action]")?.values[0];
    for kind in [0, 1, 2, 3, 8] {
        let mut world = ObjectWorld::default();
        let def = ObjectDefinition::monster_last(&pvf, 56408, kind, &path, last)?.unwrap();
        world.create_stationary(
            def,
            [681, 228, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(10000)),
        )?;
        world.advance(1500, [0; 3], false)?;
        assert_eq!(world.instances.len(), usize::from(matches!(kind, 3 | 8)));
    }
    Ok(())
}

/// 斯卡萨出生于左侧，静止期间保留构造的朝向，身体、攻击与附层共用此值。
#[test]
fn last_actions_scasa_facing() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(9310, 0, 60)?;
    battle.install_control(11, None, 0);
    let mut local = actor(&pvf, 11, [410, 284, 0])?;
    assert_eq!(battle.monsters[0].info.monster_index, 61456);
    assert!(battle.monsters[0].right);
    for now in [0, 50, 100, 300] {
        battle.update(&mut local, &room.collision, now, &[])?;
        assert!(battle.monsters[0].right);
    }
    Ok(())
}

/// 门前房间中固定摆放和蛋孵出的幼龙都要走死亡动画，提前打碎蛋不会孵化。
#[test]
fn last_actions_scasa_egg() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(9309, 0, 55)?;
    battle.install_control(11, None, 0);
    let mut local = actor(&pvf, 11, [410, 284, 0])?;
    let map = &room.collision;
    let mut world = ObjectWorld::default();
    let egg = Arc::new(ObjectDefinition::load(&pvf, 8144)?);
    for (uid, pos) in [(23, [322, 401, 0]), (24, [371, 452, 0])] {
        world.create_stationary(egg.clone(), pos, true, 0, 0, (MAP_OBJECT_NETWORK, Some(uid)))?;
    }
    let hp = world.instances[1].candidate().hp.unwrap();
    world.instances[1].damage(hp, true, 0)?;
    for now in [0, 100, 4999, 5000, 5010, 5020, 5100, 5600] {
        world.advance(now, [0; 3], true)?;
        battle.resolve_map_last_actions(&pvf, map, &mut world, &mut local, now)?;
        if now < 5000 {
            assert_eq!(battle.monsters.len(), 1);
        }
    }
    assert_eq!(battle.monsters.len(), 2);
    assert!(world.directed.is_empty());
    let baby = &battle.monsters[1];
    assert_eq!(baby.source(), Some([MAP_OBJECT_NETWORK, 23]));
    assert_eq!(baby.position()[..2], [322, 401]);
    assert_eq!((baby.info.monster_level, baby.team()), (55, 100));
    for m in &mut battle.monsters {
        assert_eq!(m.info.monster_index, 61455);
        m.die()?;
    }
    for now in [5600, 5700, 5900, 6100] {
        battle.update(&mut local, map, now, &[])?;
    }
    assert!(battle.monsters.iter().all(|m| !m.visible()));
    Ok(())
}

/// 同一领主格内，箱子在领主存活和死亡后分别释放一行。角色召唤仍按实际来源保留。
#[test]
fn last_actions_boss_box() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    battle.install_control(11, None, 0);
    battle.boss_room = true;
    let mut local = actor(&pvf, 11, [500, 180, 0])?;
    let mut row = battle.monsters[0].info.clone();
    let pos = battle.monsters[0].position();
    battle.monsters[0].info.monster_type = 3;
    row.is_box_monster = 1;
    row.monster_unique_id += 1;
    battle.release_box_monster(&pvf, &room, row.clone(), pos, 1)?;
    assert!(battle.monsters[1].hp > 0);
    battle.monsters[0].die()?;
    row.monster_unique_id += 1;
    battle.release_box_monster(&pvf, &room, row.clone(), pos, 2)?;
    assert_eq!(battle.monsters[2].hp, 0);
    assert_eq!(battle.monsters[2].killer, Some(11));
    assert!(battle.monsters[1].hp > 0);
    battle.summon(&pvf, &room.collision, &mut local, native_summon()?, 2)?;
    let ally = battle.monsters.last().unwrap();
    assert_eq!(ally.team(), 0);
    assert!(ally.hp > 0);
    let deaths = battle.update(&mut local, &room.collision, 300, &[])?;
    assert_eq!(deaths.len(), 1);
    assert_eq!(
        (deaths[0].0.monster_unique_id, deaths[0].1),
        (row.monster_unique_id, 11)
    );
    assert!(
        battle
            .update(&mut local, &room.collision, 310, &[])?
            .is_empty()
    );
    Ok(())
}

/// 清房只处理在场敌人。已释放的箱内怪只交一次 42，仍要等 38，角色的召唤物不受影响。
#[cfg(debug_assertions)]
#[test]
fn gm_released_box() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    battle.install_control(11, None, 0);
    let mut local = actor(&pvf, 11, [500, 180, 0])?;
    let mut row = battle.monsters[0].info.clone();
    let pos = battle.monsters[0].position();
    row.is_box_monster = 1;
    row.monster_unique_id += 1;
    battle.monsters[0].confirm_death()?;
    battle.gm_clear_enemies()?;
    battle.release_box_monster(&pvf, &room, row.clone(), pos, 1)?;
    assert!(battle.monsters[1].hp > 0 && !battle.open());
    battle.summon(&pvf, &room.collision, &mut local, native_summon()?, 2)?;
    battle.gm_clear_enemies()?;
    battle.gm_clear_enemies()?;
    let deaths = battle.update(&mut local, &room.collision, 300, &[])?;
    assert_eq!(deaths, [(row, 11)]);
    assert!(!battle.open());
    assert!(battle.update(&mut local, &room.collision, 310, &[])?.is_empty());
    battle.monsters[1].confirm_death()?;
    assert!(battle.open());
    assert!(!battle.monsters[2].hostile && battle.monsters[2].hp > 0);
    Ok(())
}

/// 远端按 05 当前动作复核 16。普通行为即使晚到也不能生成第二只幼龙。
#[test]
fn last_actions_scasa_peer() -> Result<()> {
    replay_scasa_egg(9309, false)?;
    replay_scasa_egg(9310, true)
}

/// 在门前房和领主房共用相同的 16 收发路径。后者在最终 127 前就要死亡。
fn replay_scasa_egg(index: u16, after_boss: bool) -> Result<()> {
    use dnf_protocol::peer::{SET_STATE, SetStatePacket};
    let (pvf, room, mut host, group) = placement_fixture(index, 0, 55)?;
    let (_, _, mut peer, _) = placement_fixture(index, 0, 55)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    if after_boss {
        for battle in [&mut host, &mut peer] {
            battle.boss_room = true;
            battle.monsters[0].info.monster_type = 3;
            battle.monsters[0].confirm_death()?;
        }
    }
    let mut local = actor(&pvf, 11, [410, 284, 0])?;
    let mut remote = actor(&pvf, 22, [580, 285, 0])?;
    let map = &room.collision;
    let mut world = ObjectWorld::default();
    let mut replica = ObjectWorld::default();
    let egg = Arc::new(ObjectDefinition::load(&pvf, 8144)?);
    let pos = if after_boss { [366, 232, 0] } else { [322, 401, 0] };
    for (objects, other) in [(&mut world, false), (&mut replica, true)] {
        objects.install_map_control(Arc::from([]), other);
        objects.create_stationary(egg.clone(), pos, true, 0, 0, (MAP_OBJECT_NETWORK, Some(23)))?;
    }
    let mut received = 0;
    for now in [0, 4999, 5000, 5010, 5020, 5100] {
        world.advance(now, [0; 3], true)?;
        host.resolve_map_last_actions(&pvf, map, &mut world, &mut local, now)?;
        let mut out = world.take_messages();
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        let mut late = vec![];
        for msg in out {
            match msg.opcode {
                SET_STATE => {
                    let p = SetStatePacket::decode_body(&msg.body)?;
                    if p.network_id == MAP_OBJECT_NETWORK {
                        replica.receive_object_state(&p, now)?;
                    }
                }
                DO_BEHAVIOR => {
                    let p = BehaviorPacket::decode_body(&msg.body)?;
                    if p.action[0] == 0 {
                        peer.receive_map_behavior(&mut replica, &p, now)?;
                    } else {
                        late.push(p);
                    }
                }
                SUMMON_MONSTER => {
                    let p = SummonPacket::decode_body(&msg.body)?;
                    let mut wrong = p.clone();
                    wrong.monsters[0].level += 1;
                    assert!(!peer.receive_map_summon(&pvf, map, &local, &mut replica, wrong, now)?);
                    assert!(peer.receive_map_summon(&pvf, map, &local, &mut replica, p.clone(), now)?);
                    assert!(!peer.receive_map_summon(&pvf, map, &local, &mut replica, p, now)?);
                    for battle in [&host, &peer] {
                        let baby = &battle.monsters[1];
                        assert_eq!(baby.hp == 0, after_boss);
                        assert_eq!(baby.state == State::Down, after_boss);
                        assert_eq!(baby.death.as_ref().map(|d| d.at), after_boss.then_some(now));
                        assert_eq!(battle.open(), after_boss);
                    }
                    received += 1;
                }
                _ => {}
            }
        }
        for p in late {
            peer.receive_map_behavior(&mut replica, &p, now)?;
        }
        replica.advance(now, [0; 3], true)?;
        peer.resolve_map_last_actions(&pvf, map, &mut replica, &mut remote, now)?;
        assert!(replica.directed.is_empty());
    }
    assert_eq!(received, 1);
    assert_eq!(peer.monsters.len(), 2);
    assert_eq!(host.monsters[1].identity(), peer.monsters[1].identity());
    if after_boss {
        let id = host.monsters[1].identity();
        let mut states = vec![];
        let mut hp = vec![];
        let mut removed = 0;
        for now in [5100, 5400, 5500] {
            assert!(host.update(&mut local, map, now, &[&remote])?.is_empty());
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in transfer(0, out)? {
                if let Some(obj) =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                    && obj.identity() == id
                {
                    match &obj {
                        ObjectMessage::State(p) => states.push((now, p.state)),
                        ObjectMessage::Hp(p) => hp.push((now, p.requested)),
                        ObjectMessage::Destroy(_) => removed += 1,
                        _ => {}
                    }
                    assert!(peer.receive_object(11, obj, map)?);
                }
            }
            assert!(peer.update(&mut remote, map, now, &[&local])?.is_empty());
            assert!(host.open() && peer.open());
        }
        assert_eq!(states, [(5100, 5)]);
        assert_eq!(hp, [(5100, 0)]);
        assert_eq!(removed, 1);
        assert!(!host.has_object(id) && !peer.has_object(id));
    }
    Ok(())
}
