//! 从雪域的地图行和原 ACT 驱动战斗，分别核对选取、附加、实际属性和对端。
use super::*;
use crate::action::{Command, Key};
use crate::passive_object::ObjectDefinition;

/// 复用只读归档和 MAP 索引，每次新建战斗、实例及冷却。
fn snow_room(
    map: u16,
    row: u8,
    level: u8,
) -> Result<(&'static Archive, Room, Battle, dnf_protocol::party::Party)> {
    static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
        let pvf = crate::test_archive()
        .unwrap();
        let maps = MapCatalog::load(&pvf).unwrap();
        (pvf, maps)
    });
    let (pvf, maps) = &*DATA;
    let (room, battle, group) = placement_with_maps(pvf, maps, map, row, level)?;
    Ok((pvf, room, battle, group))
}

/// 将地图行为和 33h 回放交给客户端使用的同一怪物入口。
fn deliver(world: &mut ObjectWorld, battle: &mut Battle, room: &Room, now: i32) -> Result<()> {
    for (source, target, cmd) in std::mem::take(&mut world.directed) {
        if let Key::Monster(id) = target.key {
            battle.passive_monster_action(source, id, cmd, &room.collision, now)?;
        }
    }
    Ok(())
}

/// 16013 的班图战士走入范围后，攻击图腾在 50% 耐久度切换 ACT，原增益独立到期。
#[test]
fn charnak_totem_change_and_replay() -> Result<()> {
    let (pvf, room, mut host, group) = snow_room(16013, 0, 49)?;
    let (_, _, mut peer, _) = snow_room(16013, 0, 49)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut worlds = [ObjectWorld::default(), ObjectWorld::default()];
    let def = Arc::new(ObjectDefinition::load_map(pvf, 8440, false)?);
    for (i, battle) in [&mut host, &mut peer].into_iter().enumerate() {
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        m.switch(State::Waiting, 0)?;
        let w = &mut worlds[i];
        let candidate = m.object_candidate().unwrap();
        assert_eq!(candidate.team, Some(100));
        assert_eq!(candidate.position, [374, 448, 0]);
        // 408580 会把纵向差值按地图透视换算，初始位置在 240 以外。移动至同一纵坐标。
        let distance = crate::character::equipment_effects::object_distance;
        assert!(distance([419, 523, 0], candidate.position) > 240);
        m.position[1] = 523.;
        let near = m.object_candidate().unwrap();
        assert_eq!(distance([419, 523, 0], near.position), 45);
        w.install_map_control(Arc::from([near]), i != 0);
        w.create_stationary(
            def.clone(),
            [419, 523, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(1)),
        )?;
    }
    let [w, copy] = &mut worlds;
    // 5B0A9E、46F2F0 写回单精度倍率，1.3f 的实际值略小于 1.3，原 getter 最后截断。
    for (now, expected) in [(0, 100), (1499, 100), (1500, 129), (2999, 129), (3000, 129)] {
        w.advance(now, [0; 3], true)?;
        copy.advance(now, [0; 3], true)?;
        for msg in w.take_messages() {
            if msg.opcode == DO_BEHAVIOR {
                let packet = BehaviorPacket::decode_body(&msg.body)?;
                copy.receive_behavior(&packet, now)?;
            }
        }
        if now == 1500 || now == 3000 {
            assert!(
                w.directed.iter().any(|(_, t, c)| matches!(
                    (t.key, c),
                    (Key::Monster(_), Command::Appendage(_))
                )),
                "controller {now}: {:?}, source {:?}",
                w.directed,
                w.instances[0].candidate()
            );
            assert!(
                copy.directed.iter().any(|(_, t, c)| matches!(
                    (t.key, c),
                    (Key::Monster(_), Command::Appendage(_))
                )),
                "replay {now}: {:?}",
                copy.directed
            );
        }
        deliver(w, &mut host, &room, now)?;
        deliver(copy, &mut peer, &room, now)?;
        for (seat, battle) in [&host, &peer].into_iter().enumerate() {
            let m = &battle.monsters[0];
            for stat in [0, 1] {
                assert_eq!(
                    m.equipment_value(stat, 100),
                    expected,
                    "seat {seat} time {now} stat {stat}"
                );
            }
        }
    }
    w.instances[0].damage(4000, true, 3100)?;
    for now in [3100, 3101, 4601] {
        w.advance(now, [0; 3], true)?;
        deliver(w, &mut host, &room, now)?;
    }
    let m = &mut host.monsters[0];
    assert_eq!(m.equipment_value(0, 100), 150);
    m.advance_equipment(7500, true)?;
    assert_eq!(m.equipment_value(0, 100), 120);
    m.advance_equipment(9101, true)?;
    assert_eq!(m.equipment_value(1, 100), 100);
    Ok(())
}

/// 冰冻图腾按脚本检查半径、高度与队伍，空选不得把五秒起点推迟。
#[test]
fn charnak_totem_freeze() -> Result<()> {
    let (pvf, _, _, _) = snow_room(16010, 0, 49)?;
    let mut w = ObjectWorld::default();
    let def = Arc::new(ObjectDefinition::load_map(pvf, 8442, false)?);
    w.create_stationary(
        def,
        [908, 594, 0],
        true,
        0,
        0,
        (MAP_OBJECT_NETWORK, Some(1)),
    )?;
    for (now, x, z, count) in [
        (0, 0, 0, 0),
        (4999, 0, 0, 0),
        (5000, 241, 0, 0),
        (5100, 0, 2, 0),
        (5200, 240, 0, 1),
        (10199, 0, 0, 0),
        (10200, 0, 1, 1),
    ] {
        let hero = super::candidate_test::character(11, 0, [908 + x, 594, z]);
        let mut opponent = super::candidate_test::character(22, 1, [908, 594, 0]);
        opponent.team = Some(100);
        w.install_map_scene(Arc::from([hero, opponent]));
        w.advance(now, [0; 3], true)?;
        let mut hits = 0;
        for (source, target, action) in std::mem::take(&mut w.directed) {
            if let Command::ActiveStatus(slot) = action {
                assert_eq!(source.network, Some([MAP_OBJECT_NETWORK, 1]));
                assert_eq!(target.key, hero.key);
                assert_eq!(
                    slot.status,
                    crate::character::active_status::ActiveStatus::Freeze as i32
                );
                assert_eq!(
                    (slot.level, slot.duration, slot.probability),
                    (30, 3000, 100.)
                );
                hits += 1;
            }
        }
        assert_eq!(hits, count, "time {now}");
    }
    Ok(())
}

/// 以布万加本体的四个标签检查发现目标、攻击、重复确认及实例注销。
#[test]
fn charnak_bwanga_audio() -> Result<()> {
    let (_, _, mut battle, _) = snow_room(16019, 0, 52)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 61806);
    m.info.monster_type = 3;
    m.set_master(Some(11), 0);
    m.switch(State::Waiting, 0)?;
    let id = m.identity();
    let x = m.position()[0];
    m.advance_ai_sound();
    m.advance_ai_sound();
    assert_eq!(
        battle.take_object_audio(),
        [(id, x, 16, Some("BWANGA_AMB"))]
    );
    // 7AB3F0 的脚本对象按 AI 目标发声，仅写入 500E20 的基类目标不触发首见。
    let target = Some(Key::Character([0x111, 11]));
    let m = &mut battle.monsters[0];
    m.assign_ai_target(target, 1, false);
    m.advance_ai_sound();
    assert_eq!(m.action_target(), None);
    assert!(battle.take_boss_appear_audio().next().is_none());
    let m = &mut battle.monsters[0];
    m.set_script_target(target, false);
    assert_eq!(m.action_target(), target);
    m.advance_ai_sound();
    assert_eq!(
        battle.take_boss_appear_audio().collect::<Vec<_>>(),
        [(id, Some("R_BWANGA_MEET"))]
    );
    // 旧目标失效并离场，下一次重新选中同一角色也不能重播。
    let m = &mut battle.monsters[0];
    m.set_script_target(None, false);
    m.retain_script_targets(|_| false);
    assert_eq!(m.action_target(), None);
    m.advance_ai_sound();
    m.set_script_target(target, false);
    assert_eq!(m.action_target(), target);
    m.advance_ai_sound();
    assert!(battle.take_boss_appear_audio().next().is_none());
    let m = &mut battle.monsters[0];
    m.switch(State::Attack(m.data.attack_slot(2).unwrap()), 2)?;
    assert_eq!(
        battle.take_object_audio(),
        [(id, x, -1, Some("R_BWANGA_ATK"))]
    );
    battle.monsters[0].confirm_death()?;
    battle.monsters[0].confirm_death()?;
    assert_eq!(battle.take_boss_appear_audio().collect::<Vec<_>>(), [(id, None)]);
    assert_eq!(
        battle.take_object_audio(),
        [(id, x, 16, None), (id, x, -1, Some("BWANGA_DIE"))]
    );
    assert!(battle.take_object_audio().is_empty());
    Ok(())
}

/// 文件名 Action_60HP 与实际分界不同。以 action.ai 的 30% 为准，7 在冷却时走近身或远程分支。
#[test]
fn charnak_bwanga_decisions() -> Result<()> {
    for (hp, cooling, dx, expected) in [
        (100, false, 50, 2),
        (30, false, 50, 2),
        (29, false, 50, 7),
        (29, true, 50, 2),
        (29, true, 300, 9),
    ] {
        let (_, _, mut b, _) = snow_room(16019, 0, 52)?;
        let m = &mut b.monsters[0];
        m.right = true;
        let [x, y, _] = m.position();
        m.hp = ((i64::from(m.max_hp()) * hp + 99) / 100) as i32;
        if cooling {
            let slot = m.data.attack_slot(7).unwrap();
            m.attack_timers[slot].start(m.data.skills[slot].cooltime, 4900);
        }
        let result = m
            .decide_attack([x + dx, y, 0], 0, 5000, || 0, |_, _| 0)
            .map(|s| m.data.skills[s].index);
        assert_eq!(result, Some(expected), "HP {hp} CD {cooling} dx {dx}");
    }
    Ok(())
}

/// 跳砸的第二个冲击波和蛛网的出生参照都是脚本选中的角色。保留本体坐标与目标坐标的差距。
#[test]
fn charnak_act_targets() -> Result<()> {
    for (map, row, level, slot) in [
        (16019, 0, 52, 6),
        (9307, 2, 57, 5),
        (9307, 2, 57, 3),
        (16019, 0, 52, 2),
        (16019, 0, 52, 9),
        (16013, 1, 49, 0),
        (16017, 2, 49, 0),
    ] {
        let (pvf, room, mut b, _) = snow_room(map, row, level)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        let [x, y, _] = m.position();
        let target = [if x > 480 { x - 300 } else { x + 300 }, y, 0];
        let mut local = actor(pvf, 11, target)?;
        local.runtime.hit_enabled = false;
        // install_native_targets 每次按角色的实际朝向重新采集，不能只在旧快照中设置朝向。
        local.runtime.resources.facing = crate::character::movement::MovementDirection::Left;
        local.objects.install_scene(
            [0x111, 11],
            false,
            Arc::from([super::candidate_test::character(11, 0, target)]),
        );
        m.control.target = Some(Key::Character([0x111, 11]));
        m.right = x < target[0];
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let mut first = BTreeMap::new();
        let mut landings = BTreeMap::new();
        let mut order = vec![];
        let mut peak = 0;
        let mut hidden = false;
        let mut teleported = false;
        let mut children = vec![];
        for now in (0..=9000).step_by(20) {
            if map == 16019 && slot == 2 && now == 60 {
                b.monsters[0].action_trigger(crate::action::Event::AttackSuccess, now);
            }
            local.runtime.resources.now_ms = now;
            b.update(&mut local, &room.collision, now, &[])?;
            b.resolve_act_summons(pvf, &room.collision, &mut local, now)?;
            let m = &b.monsters[0];
            if let State::Attack(i) = m.state {
                let current = m.data.skills[i].index;
                if order.last() != Some(&current) {
                    order.push(current);
                }
            } else if !order.is_empty() {
                break;
            }
            peak = peak.max(m.position()[2]);
            hidden |= m.camouflaged();
            // 参照角色朝左，脚本 -250 依其朝向偏移，位置搜索仍由原地图决定。
            if map == 16019
                && slot == 9
                && let Some(end) = act::teleport_position(
                    &room.collision,
                    m.footprint(),
                    m.data.floating_height,
                    &m.passage,
                    [target[0] + 250, target[1], 0],
                )
            {
                teleported |= m.position() == end && m.position()[0] != x;
            }
            for o in &m.objects.instances {
                // 落地时 WebLanding.act 复用 8621 的编号，拥有单独的末动作实例。
                if o.definition.is_pooled() {
                    landings.insert(o.id, o.definition.index);
                    continue;
                }
                first
                    .entry(o.id)
                    .or_insert((o.definition.index, o.position()));
            }
            for actor in b.monsters.iter().skip(1) {
                children.push(actor.info.monster_index);
            }
        }
        let spawned = first.into_values().collect::<Vec<_>>();
        let count = |index| spawned.iter().filter(|r| r.0 == index).count();
        let check = match (map, slot) {
            (16019, 6) => {
                peak >= 800
                    && count(8208) == 1
                    && count(8207) == 2
                    && spawned.contains(&(8207, target))
            }
            (9307, 5) => {
                hidden
                    && count(8622) == 1
                    && spawned
                        .iter()
                        .any(|(i, p)| *i == 8622 && p[..2] == target[..2])
            }
            (9307, 3) => {
                order.starts_with(&[3, 4])
                    && count(8620) == 1
                    && count(8621) == 10
                    && landings.values().filter(|&&index| index == 8621).count() == 10
            }
            (16019, 2) => order.starts_with(&[2, 3]),
            (16019, 9) => teleported && order.starts_with(&[9, 10]),
            (16013, 0) => count(8038) > 0,
            (16017, 0) => children.contains(&61330),
            _ => unreachable!(),
        };
        assert!(
            check,
            "MAP {map} slot {slot} target {target:?} order {order:?} peak {peak} hidden {hidden} objects {spawned:?} first summon {:?}",
            children.first()
        );
    }
    Ok(())
}

/// 山脊领主沙凡特的防区是 MAP 声明的 (0,0)，退回、接令和重新追击不能覆盖它。
#[test]
fn charnak_zone_defence() -> Result<()> {
    let (_, room, mut battle, _) = snow_room(5611, 0, 43)?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 1017);
    assert_eq!(m.native_ai_mode.pattern, 1);
    m.change_native_ai_mode(15, 1)?;
    m.advance_native_ai_mode_base(false, 335)?;
    assert_eq!(m.native_ai_mode.mode, 27);
    let step = m.native_mode_walk(&room.collision, None, 336, || 0)?;
    assert_eq!(step, Walk::Direction([-1, -1]));
    m.position[0] = 0.;
    assert_eq!(
        m.native_mode_walk(&room.collision, None, 337, || 0)?,
        Walk::Direction([0, -1])
    );
    m.advance_native_ai_mode_base(true, 670)?;
    assert_eq!(m.native_ai_mode.mode, 4);
    m.advance_native_ai_mode_base(false, 1005)?;
    m.advance_native_ai_mode_base(false, 1340)?;
    assert_eq!(m.native_ai_mode.mode, 27);
    m.position[1] = 0.;
    assert_eq!(
        m.native_mode_walk(&room.collision, None, 1341, || 0)?,
        Walk::Direction([0, 0])
    );
    assert_eq!(m.native_ai_mode.mode, 15);
    Ok(())
}

/// 史苏克覆盖了受击和注销入口，但仍使用下级精灵的草人状态、随机消耗与独立死亡动画。
#[test]
fn charnak_shisuke() -> Result<()> {
    let (_, _, mut battle, _) = snow_room(5607, 2, 43)?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 50078);
    assert!(m.data.lower_spirit.is_some() && m.data.naias.is_some());
    m.set_master(Some(11), 0);
    m.switch(State::Waiting, 0)?;
    let mut draws = 0;
    m.naias_counter(m.right, true, || {
        draws += 1;
        0
    });
    assert_eq!(draws, 1);
    assert!(m.objects.native_children.is_empty());
    m.confirm_death()?;
    assert_eq!(m.alpha(), 0);
    assert!(
        m.objects
            .effects
            .iter()
            .any(|e| e.path == "monster/spirit/wateranimation/die.ani" && e.independent)
    );
    assert!(
        m.object_audio()
            .any(|(_, sound)| sound == Some("WATERSOUL_DIE"))
    );
    m.advance_death(5000, &mut Vec::new());
    assert!(m.take_removal());
    assert!(!m.take_removal());
    assert_eq!(
        m.object_audio()
            .filter(|(_, s)| *s == Some("WATERSOUL_DIE"))
            .count(),
        1
    );
    Ok(())
}

/// 使用 16h 的实际派生身份检查母子双向命令、蛇的成长和投石车召唤物的自爆。
#[test]
fn charnak_summon_orders() -> Result<()> {
    for (map, row, level, summon, child) in [(16017, 2, 49, 0, 61330), (9005, 4, 45, 1, 61702)] {
        let (pvf, room, mut b, _) = snow_room(map, row, level)?;
        b.install_control(11, None, 0);
        let [x, y, _] = b.monsters[0].position();
        let mut local = actor(pvf, 11, [x + 80, y, 0])?;
        local.runtime.hit_enabled = false;
        local.runtime.attack_enabled = false;
        let focus = [0x111, 11];
        let mut particles = crate::particle_scene::ParticleScene::default();
        let mut tick = |b: &mut Battle, now: i32| -> Result<()> {
            local.runtime.resources.now_ms = now;
            b.update(&mut local, &room.collision, now, &[])?;
            b.resolve_monster_summons(pvf, &room.collision, &mut local, &mut particles, now)
        };
        b.monsters[0].control.target = Some(Key::Character(focus));
        b.monsters[0].probe_attack(summon, 0)?;
        let mut now = 0;
        while b.monsters.len() == 1 && now <= 9000 {
            tick(&mut b, now)?;
            now += 20;
        }
        assert_eq!(b.monsters.len(), 2);
        assert_eq!(b.monsters[1].info.monster_index, child);
        assert_eq!(b.monsters[1].source(), Some(b.monsters[0].identity()));
        tick(&mut b, now)?;
        let orders: &[(usize, usize, i32, i32)] = if child == 61330 {
            // OrderAttack、OrderCover 和 NoMotionOrderAttack，其中后两者没有主动画。
            [(0, 1, 1, 5000), (0, 2, 2, 3000), (0, 4, 1, 5000)].as_slice()
        } else {
            // command.act 的 SUMMON MASTER 回叫投石车指挥官，Bomb.act 再向我方队伍发命令。
            [(1, 1, 2, 5000), (0, 2, 1, 50000)].as_slice()
        };
        for &(sender, slot, command, duration) in orders {
            now += 20;
            let target = 1 - sender;
            b.monsters[target].order = None;
            let m = &mut b.monsters[sender];
            m.control.target = Some(Key::Character(focus));
            m.probe_attack(slot, now)?;
            let start = now;
            loop {
                tick(&mut b, now)?;
                let m = &mut b.monsters[target];
                if m.order.as_ref().is_some_and(|o| o.command == command) {
                    assert_eq!(m.command_focus(now + duration - 1), Some(focus));
                    assert_eq!(m.command_focus(now + duration), None);
                    break;
                }
                ensure!(
                    now - start < 3000,
                    "MAP {map} sender {sender} slot {slot} missing order {command}"
                );
                now += 20;
            }
        }
        now += 20;
        if child == 61330 {
            let m = &mut b.monsters[1];
            let before = m.equipment_value(0, 100);
            m.probe_attack(1, now)?;
            for time in (now..=now + 600).step_by(20) {
                tick(&mut b, time)?;
                // 刚创建的召唤物要等入场完成，才按自身时钟进入首帧。
            }
            let snake = &b.monsters[1];
            assert_eq!(snake.equipment_value(0, 100), before + 200);
            assert_eq!(snake.animation.image_rate, Some([1.15; 2]));
        } else {
            let id = b.monsters[1].identity();
            b.monsters[1].probe_attack(0, now)?;
            let mut bomb = false;
            for time in (now..=now + 2500).step_by(20) {
                tick(&mut b, time)?;
                bomb |= b.monsters.iter().any(|m| {
                    m.objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == 40008)
                });
                if bomb
                    && !b
                        .monsters
                        .iter()
                        .any(|m| m.identity() == id && m.hp > 0 && !m.acknowledged)
                {
                    break;
                }
            }
            assert!(bomb);
            assert!(
                !b.monsters
                    .iter()
                    .any(|m| m.identity() == id && m.hp > 0 && !m.acknowledged)
            );
        }
    }
    Ok(())
}

/// 山脊与利库天井分别使用原 1021 和 8，首次进入、第二列切换和重发都沿条件包驱动。
#[test]
fn charnak_sharedo_shield() -> Result<()> {
    for (map, row, level) in [(5605, 0, 43), (9001, 4, 45)] {
        let (pvf, _, mut host, group) = snow_room(map, row, level)?;
        let (_, _, mut peer, _) = snow_room(map, row, level)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        peer.monsters[0].last = Some(1000);
        host.update_conditions(1000);
        let mut out = Vec::new();
        host.publish_conditions(&mut out);
        let rows = MonsterAICondition::decode_body(&out[0].body)?;
        assert!(peer.receive_monster_ai_condition(11, &rows));
        assert!(!peer.receive_monster_ai_condition(11, &rows));
        let player = actor(pvf, 11, [480, 220, 0])?;
        for b in [&mut host, &mut peer] {
            b.advance_zealot_auras(1000)?;
            let m = &mut b.monsters[0];
            assert!(m.chilling());
            assert_eq!(m.modified("[attack speed]", 1000), 1200);
            assert_eq!(
                m.object_audio().collect::<Vec<_>>(),
                [(0xdbd, None), (0xdbd, Some("WINDSHIELD_LOOP"))]
            );
            assert!(
                m.zealot_layers()
                    .any(|(p, _)| p.ends_with("animation_islandgoblin/chillingaura.ani"))
            );
            let effect = m
                .chilling_contact(1001, true, Some(0x111), &player)?
                .unwrap();
            assert_eq!(
                (effect.status, effect.level, effect.probability),
                (1, 7, 7.)
            );
            assert_eq!(m.zealot_layers().count(), 2);
            m.apply_condition([2, 1]);
            assert_eq!(m.modified("[attack speed]", 1000), 1000);
            assert!(m.chilling());
            b.advance_zealot_auras(6000)?;
            assert_eq!(b.monsters[0].object_audio().count(), 0);
            b.advance_zealot_auras(6001)?;
            assert_eq!(
                b.monsters[0].object_audio().collect::<Vec<_>>(),
                [(0xdbd, None)]
            );
            assert!(b.monsters[0].chilling());
            b.advance_zealot_auras(11000)?;
            assert!(!b.monsters[0].chilling());
            assert_eq!(b.monsters[0].zealot_layers().count(), 0);
            b.advance_zealot_auras(16000)?;
            assert!(!b.monsters[0].chilling());
            b.advance_zealot_auras(16001)?;
            assert!(b.monsters[0].chilling());
            assert_eq!(b.monsters[0].object_audio().count(), 2);
            b.monsters[0].hp = 0;
            b.advance_zealot_auras(16002)?;
            assert!(!b.monsters[0].chilling());
            assert_eq!(
                b.monsters[0].object_audio().collect::<Vec<_>>(),
                [(0xdbd, None)]
            );
        }
        // 视野内没有同伴，但本房仍登记三只怪物时不能打开冰盾。
        let (_, _, mut b, _) = snow_room(map, row, level)?;
        for _ in 0..2 {
            let (_, _, mut other, _) = snow_room(map, row, level)?;
            let mut m = other.monsters.remove(0);
            m.hp = 0;
            b.monsters.push(m);
        }
        b.install_control(11, None, 0);
        b.update_conditions(1000);
        assert_eq!(b.monsters[0].ai_condition(), Some([2, 0]));
        assert!(!b.monsters[0].chilling());
    }
    Ok(())
}

/// 9001 的 8 对 3 号发第七号通知，原始距离含 300。移动与站立共用状态零，非本机受令者等 05。
#[test]
fn charnak_island_order() -> Result<()> {
    let (_, room, mut b, group) = snow_room(9001, 4, 45)?;
    let width = room.collision.columns() as i32 * 16;
    for (i, dx) in [300, 301, -20, -40].into_iter().enumerate() {
        let (_, _, mut other, _) = snow_room(9001, 2, 45)?;
        let mut gab = other.monsters.remove(0);
        gab.info.monster_unique_id += i as u16 + 1;
        gab.position = [(400 + dx) as f32, 320., 0.];
        b.monsters.push(gab);
    }
    b.install_control(11, Some(group), 0);
    for m in &mut b.monsters {
        m.set_master(Some(11), 0);
        m.switch(State::Waiting, 0)?;
    }
    b.monsters[3].set_master(Some(22), 0);
    b.monsters[4].probe_attack(0, 0)?;
    let m = &mut b.monsters[0];
    m.position = [400., 320., 0.];
    let target = Some([430, 320, 0]);
    m.island_mode(target, width, 334, || panic!())?;
    assert_eq!(m.native_ai_mode.mode, 15);
    m.island_mode(target, width, 668, || panic!())?;
    assert_eq!(m.native_ai_mode.mode, 1);
    m.island_mode(target, width, 1002, || 2)?;
    let x = m.native_ai_mode.island_command.take().unwrap();
    assert_eq!(x, 430);
    b.island_command(0, x, 1002)?;
    let [leader, active, far, away, busy] = b.monsters.as_slice() else {
        unreachable!()
    };
    assert_eq!(
        leader
            .native
            .sounds
            .iter()
            .filter(|s| **s == "GOBLIN_COMMAND")
            .count(),
        3
    );
    assert_eq!(
        leader
            .objects
            .effects
            .iter()
            .filter(|e| e.path.ends_with("/command.ani"))
            .count(),
        3
    );
    assert!(matches!(active.state, State::Attack(0)) && !active.right);
    assert!(matches!(far.state, State::Waiting) && far.objects.effects.is_empty());
    assert!(matches!(away.state, State::Waiting) && away.right);
    for m in [active, away] {
        assert!(
            m.objects
                .effects
                .iter()
                .any(|e| e.path.ends_with("/commandreceive.ani"))
        );
    }
    assert!(busy.objects.effects.is_empty());
    // 84FF90：首次抽签等于 3 继续，第二次等于 5 继续，第三次小于 10 才退。
    let m = &mut b.monsters[0];
    let mut rolls = [3, 5, 9].into_iter();
    m.island_mode(target, width, 1336, || rolls.next().unwrap())?;
    assert_eq!(m.native_ai_mode.mode, 3);
    assert_eq!(m.ranged_retreat(430, width), [-1, 0]);
    assert_eq!(m.native_ai_mode.crossing_x, 330);
    m.position[0] = 330.;
    m.walking_velocity[0] = -1.;
    m.apply_condition([2, 0]);
    let mut rolls = [3, 9].into_iter();
    m.island_mode(target, width, 1670, || rolls.next().unwrap())?;
    assert_eq!(m.native_ai_mode.mode, 2);
    m.native_ai_mode.alignment = Some((320, 1));
    m.walking_velocity[1] = 1.;
    assert!(m.island_mode(target, width, 2004, || 99)?);
    assert!(matches!(m.state, State::Attack(0)));
    assert_eq!(m.native_ai_mode.mode, 1);
    Ok(())
}

/// 子代不占用 MAP 行。先通过母体的实际召唤流程登记，再对这个实例逐个进入原始攻击槽。
#[test]
fn charnak_spawned_slots() -> Result<()> {
    let mut tested = std::collections::BTreeSet::new();
    for (map, row, level, summon, child) in [
        (5802, 2, 43, 3, 1031),
        (5802, 2, 43, 3, 1032),
        (5802, 2, 43, 3, 1033),
        (16017, 2, 49, 0, 61330),
        (9005, 4, 45, 1, 61702),
        (9104, 3, 50, 2, 61701),
        (9105, 0, 50, 1, 61452),
        (9004, 1, 48, 8, 56711),
        (9210, 2, 47, 4, 61453),
    ] {
        let mut slot = 0;
        loop {
            let mut count = 0;
            for right in [false, true] {
                let (pvf, room, mut b, _) = snow_room(map, row, level)?;
                b.install_control(11, None, 0);
                let [x, y, _] = b.monsters[0].position();
                let mut local = actor(pvf, 11, [x + 80, y, 0])?;
                local.runtime.hit_enabled = false;
                local.runtime.attack_enabled = false;
                local.runtime.damage.random.borrow_mut().seed = 123;
                let mut scene = crate::particle_scene::ParticleScene::default();
                let mut tick = |b: &mut Battle, now: i32| -> Result<()> {
                    local.runtime.resources.now_ms = now;
                    b.update(&mut local, &room.collision, now, &[])?;
                    b.resolve_monster_summons(pvf, &room.collision, &mut local, &mut scene, now)
                };
                b.monsters[0].control.target = Some(Key::Character([0x111, 11]));
                b.monsters[0].probe_attack(summon, 0)?;
                let mut now = 0;
                let i = loop {
                    tick(&mut b, now)?;
                    if let Some(i) = b
                        .monsters
                        .iter()
                        .position(|m| m.info.monster_index == child)
                    {
                        break i;
                    }
                    now += 20;
                    ensure!(now < 20000, "未召唤 {child}");
                };
                let m = &mut b.monsters[i];
                count = m.data.skills.len();
                ensure!(count != 0, "缺少召唤物攻击槽 {child}");
                let index = m.data.skills[slot].index;
                let uid = m.identity();
                m.right = right;
                m.control.target = Some(Key::Character([0x111, 11]));
                m.probe_attack(index, now)?;
                assert_eq!(m.state, State::Attack(slot));
                let started = now;
                loop {
                    now += 20;
                    tick(&mut b, now)?;
                    let Some(m) = b.monsters.iter().find(|m| m.identity() == uid) else {
                        break;
                    };
                    if m.hp == 0 || m.state != State::Attack(slot) {
                        break;
                    }
                    ensure!(
                        now - started <= 20000,
                        "召唤物攻击未退出 {child} {index} {right}"
                    );
                }
                assert!(tested.insert((child, index, right)));
            }
            slot += 1;
            if slot >= count {
                break;
            }
        }
        eprintln!(
            "召唤物 {child} 双向回放 {:?}",
            tested
                .iter()
                .filter(|(id, _, right)| *id == child && *right)
                .map(|(_, i, _)| *i)
                .collect::<Vec<_>>()
        );
    }
    // 九个模板一共二十个槽，同一雪魈在 MAP 与召唤分支各自检验。
    assert_eq!(tested.len(), 40);
    Ok(())
}

/// 原房间的怪物按 Event.ai 消费 3037 数量与二次转职标志，无色事件不能跨技能沿用。
#[test]
fn charnak_cube_replies() -> Result<()> {
    for (map, row, second, expected) in [
        (16017, 2, false, None),
        (16017, 2, true, Some(6)),
        (16015, 1, false, Some(4)),
        (16015, 1, true, Some(3)),
    ] {
        let (pvf, _, mut b, _) = snow_room(map, row, 49)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.switch(State::Waiting, 4000)?;
        m.control.target = Some(Key::Character([0x111, 11]));
        let p = actor(pvf, 11, m.position())?;
        p.cube_events.set(vec![(1, second)]);
        b.prepare_ai_events(&p, &[], 4100)?;
        let m = &b.monsters[0];
        let actual = match m.state {
            State::Attack(slot) => Some(m.data.skills[slot].index),
            _ => None,
        };
        assert_eq!(actual, expected, "{map} {second}");
        assert!(p.cube_events.take().is_empty());
    }
    Ok(())
}

/// 通过实际 Move.act 建立窗口。累计值在差一点、满足、刚好到期和消费后分别检查。
#[test]
fn charnak_damage_replies() -> Result<()> {
    for (map, row, level, threshold, interval, expected) in [
        (16013, 1, 49, 40000, 2000, 5),
        (16019, 0, 52, 18000, 5000, 6),
    ] {
        for dt in [interval - 1, interval] {
            let (_, _, mut b, _) = snow_room(map, row, level)?;
            b.install_control(11, None, 0);
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.control.target = Some(Key::Character([0x111, 11]));
            let [x, y, _] = m.position();
            let pos = [x, y + 300, 0];
            m.switch(State::Waiting, 3999)?;
            m.switch(State::Moving, 4000)?;
            m.ai_events.window.add_damage(threshold - 1, 4001);
            assert!(!m.hit_event(pos, 0, ai::Event::Hit(false), 4001, || 0, |_| false)?);
            m.ai_events.window.add_damage(1, 4000 + dt);
            let fired = m.hit_event(pos, 0, ai::Event::Hit(false), 4000 + dt, || 0, |_| false)?;
            assert_eq!(fired, dt < interval, "{map} {dt}");
            if fired {
                assert_eq!(
                    m.state,
                    State::Attack(m.data.attack_slot(expected).unwrap())
                );
                assert!(!m.ai_events.window.check(threshold, 4000 + dt));
            }
        }
    }
    Ok(())
}
