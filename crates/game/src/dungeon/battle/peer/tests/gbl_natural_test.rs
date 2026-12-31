//! 堕落之殿的周期思考。只布置角色、初始血量和随机种子，不预设目标、方向、攻击或冷却。
use super::*;
use serde_json::{Value, json};
use std::{collections::BTreeSet, io::Write};

/// 在原地图上选择相对站位，仅移动测试角色的地面坐标，保留正常受击和浮空。
fn position_player(
    player: &mut PlayerCharacter,
    room: &Room,
    m: &Monster,
    dx: i32,
    dy: i32,
) -> Result<()> {
    let [x, y, _] = m.position();
    // 目标靠墙或越过不可行走的地形时，先尝试另一侧，再按地图轮廓找最近落脚点。
    let foot = player.runtime.collision_footprint();
    let z = foot.position[2];
    let valid = |x, y| {
        room.collision.can_place_character(
            &crate::world::CollisionFootprint {
                position: [x, y, z],
                ..foot
            },
            player.runtime.floating_height,
            &[],
        )
    };
    let step = if m.right { dx } else { -dx };
    let [tx, ty] = [
        [x + step, y + dy],
        [x - step, y + dy],
        [x + step, y - dy],
        [x - step, y - dy],
    ]
    .into_iter()
    .find(|&[a, b]| valid(a, b))
    .or_else(|| crate::global::motion::SimpleMoveToNearMovablePos([x, y], 160, valid))
    .context("角色在怪物附近没有可落脚的地形")?;
    player.runtime.physics.axes[0].position = tx as f32;
    player.runtime.physics.axes[1].position = ty as f32;
    Ok(())
}

/// 每轮重新进入房间。允许角色正常受击，分别检查入场后不再走位和持续保持指定间距。
fn encounter(
    pvf: &Archive,
    maps: &MapCatalog,
    room: &Room,
    [seed, dx, dy, percent]: [i32; 4],
    follow: bool,
) -> Result<Value> {
    let mut battle = Battle::load(pvf, maps, room, false, 0)?;
    battle.install_control(11, None, 0);
    let mut player = actor(pvf, 11, [0; 3])?;
    player.runtime.attributes.set_base("[hp max]", 1_000_000)?;
    player.runtime.assign_hp(1_000_000, true);
    player.runtime.hit_enabled = true;
    player.runtime.attack_enabled = false;
    player.runtime.damage.random.borrow_mut().seed = seed.try_into()?;
    let mut effects = crate::particle_scene::ParticleScene::default();
    let m = &mut battle.monsters[0];
    if percent != 100 {
        m.hp = ((i64::from(m.max_hp()) * i64::from(percent) / 100) as i32).max(1);
    }
    let initial = [m.hp, m.max_hp()];
    let id = m.identity();
    let slots: Vec<_> = m.data.skills.iter().map(|s| s.index).collect();
    let entrance = if m.state == State::ComeIn {
        m.animation.clip.duration_ms()
    } else {
        0
    };
    if !follow {
        ensure!(percent == 100);
        position_player(&mut player, room, m, dx, dy)?;
    }
    let mut attacks = BTreeMap::new();
    let mut wire = BTreeSet::new();
    let mut periodic = BTreeMap::new();
    let mut messages = Vec::new();
    let mut summons = BTreeSet::new();
    for now in (0..=entrance + 20_000).step_by(20) {
        player.update(now, &Default::default(), Some(&room.collision))?;
        let m = &battle.monsters[0];
        let [x, y, _] = m.position();
        if follow {
            position_player(&mut player, room, m, dx, dy)?;
        }
        let pos = player.runtime.position();
        let candidate = super::candidate_test::character(11, 0, pos);
        player
            .objects
            .install_scene([0x111, 11], false, Arc::from([candidate]));
        battle.update(&mut player, &room.collision, now, &[])?;
        battle.resolve_monster_summons(pvf, &room.collision, &mut player, &mut effects, now)?;
        battle.resolve_zealots(pvf, &room.collision, &mut player, now)?;
        battle.create_apc_objects(pvf, &room.collision, &mut player, &[], now)?;
        player
            .particles
            .advance_instances(&mut player.objects, now)?;
        for m in &mut battle.monsters {
            player.particles.advance_monster_particles(
                pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
            if m.identity() != id {
                summons.insert(m.info.monster_index);
            }
        }
        let m = &mut battle.monsters[0];
        let mut decision = m.ai_events.periodic_attack.take();
        if let State::Attack(i) = m.state {
            let slot = m.data.skills[i].index;
            attacks
                .entry(slot)
                .or_insert_with(|| json!({"ms":now, "hp":m.hp, "from":[x,y], "to":pos}));
        }
        battle.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
        for msg in messages.drain(..) {
            if msg.opcode == SET_STATE {
                let p = SetStatePacket::decode_body(&msg.body)?;
                if [p.network_id, p.object_id] == id && p.state == 8 {
                    let slot = usize::try_from(*p.arguments.first().context("攻击包缺少原槽")?)?;
                    wire.insert(slot);
                    if decision == Some(slot) {
                        periodic.entry(slot).or_insert(now);
                        decision = None;
                    }
                }
            }
        }
        ensure!(
            decision.is_none(),
            "周期选招 {decision:?} 未在 {now}ms 发出相同的 05"
        );
        if battle.monsters[0].hp <= 0 {
            break;
        }
    }
    Ok(
        json!({"probe":[seed,dx,dy,percent], "hp":initial, "slots":slots, "attacks":attacks,
              "periodic":periodic, "wire":wire, "summons":summons, "loss":1_000_000-player.runtime.hp.value}),
    )
}

/// Python 传入原房间和各组距离，分难度输出首帧、广播槽与召唤结果供独立断言。
#[test]
#[ignore = "由 tests/test_gbl_natural.py 提供按原 AI 分支选择的场景"]
fn gbl_natural_attacks() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("GBL_NATURAL")?);
    #[derive(serde::Deserialize)]
    struct Scenario {
        case: [u16; 6],
        probes: Vec<[i32; 4]>,
        idle: Vec<[i32; 4]>,
    }
    let cases: Vec<Scenario> = serde_json::from_slice(&std::fs::read(dir.join("cases.json"))?)?;
    let (pvf, maps) = antberr_archive();
    let mut file = std::fs::File::create(dir.join("natural.jsonl"))?;
    let mut idle = std::fs::File::create(dir.join("idle.jsonl"))?;
    for Scenario {
        case,
        probes,
        idle: placements,
    } in cases
    {
        for rank in 0..4 {
            let (room, _) = super::monster_audit::audit_room(pvf, maps, case, rank)?;
            // 对实际摆放行先跑全血、玩家无输入、入场后不改坐标的战斗。
            for &probe in &placements {
                let play = encounter(pvf, maps, &room, probe, false)
                    .with_context(|| format!("无输入摆放 {case:?} 难度 {rank}"))?;
                writeln!(idle, "{}", json!({"case":case, "rank":rank, "play":play}))?;
            }
            for &probe in &probes {
                let play = encounter(pvf, maps, &room, probe, true)
                    .with_context(|| format!("摆放 {case:?} 难度 {rank} 条件 {probe:?}"))?;
                writeln!(file, "{}", json!({"case":case, "rank":rank, "play":play}))?;
            }
        }
    }
    Ok(())
}

/// 13059 的五只女信徒与玩家同队。无敌人也应由控制者自然请求发言，两席都能消费 ACT 原文。
#[test]
fn gbl_natural_friendly_room() -> Result<()> {
    use dnf_pvf::character::TextValue;
    let (pvf, maps) = antberr_archive();
    let (mut room, row) =
        super::monster_audit::audit_room(pvf, maps, [110, 13059, 0, 61114, 48, 0], 0)?;
    let MapInfo::Create(info) = &mut room.start.info else {
        unreachable!()
    };
    let rows = &maps.maps[&room.map_index].map.dungeon.monsters;
    assert_eq!(rows.len(), 5);
    for (i, placement) in rows.iter().enumerate().skip(1) {
        info.monsters.push(MapMonster {
            monster_unique_id: row.monster_unique_id + u16::try_from(i)?,
            list_index: i.try_into()?,
            monster_index: placement.index.try_into()?,
            ..row.clone()
        });
    }
    let mut host = Battle::load(pvf, maps, &room, false, 0)?;
    let mut guest = Battle::load(pvf, maps, &room, false, 0)?;
    let (_, _, group) = placement_with_maps(pvf, maps, 13059, 0, 48)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    let mut player = actor(pvf, 11, host.monsters[0].position())?;
    let mut other = actor(pvf, 22, host.monsters[0].position())?;
    let hp = player.runtime.hp.value;
    let mut host_lines = BTreeSet::new();
    let mut guest_lines = BTreeSet::new();
    let mut attacks = BTreeSet::new();
    let mut roam = false;
    for now in (0..=30000).step_by(20) {
        // 第二席接收房间消息，不进入控制者候选表，避免本用例额外触发 06 移交。
        host.update(&mut player, &room.collision, now, &[])?;
        guest.update(&mut other, &room.collision, now, &[])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if !matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                continue;
            }
            let packet =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?.unwrap();
            if let ObjectMessage::State(p) = &packet
                && p.state == 8
            {
                assert_eq!(p.arguments, [0]);
                attacks.insert(p.object_id);
            }
            assert!(guest.receive_object(11, packet, &room.collision)?);
        }
        assert!(host.open() && guest.open());
        for (battle, lines, actor) in [
            (&mut host, &mut host_lines, &mut player),
            (&mut guest, &mut guest_lines, &mut other),
        ] {
            for m in &mut battle.monsters {
                assert_eq!(
                    (m.info.monster_index, m.team(), m.hostile),
                    (61114, 0, false)
                );
                assert!(m.control.target.is_none());
                roam |= m.destination_mode == Some(4);
                if let Some(TextValue::Reference { table, key }) =
                    m.take_speech(|| actor.runtime.damage.random_value())
                {
                    assert_eq!(*table, 7);
                    assert!(matches!(
                        key.as_str(),
                        "speech_on_gbllady_2" | "speech_on_gbllady_3"
                    ));
                    lines.insert(key.to_owned());
                }
            }
        }
    }
    assert_eq!(hp, player.runtime.hp.value);
    assert!(roam);
    assert_eq!(attacks.len(), 5);
    assert!(
        !host_lines.is_empty() && !guest_lines.is_empty(),
        "{host_lines:?} {guest_lines:?}"
    );
    Ok(())
}

/// 玩家已阵亡时不应把空目标的距离零解释为进入近身、偏移攻击框，且仍须推进原思考时钟。
#[test]
fn gbl_natural_empty_target() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for case in [[110, 13001, 0, 61101, 48, 0], [112, 13029, 0, 61805, 50, 0]] {
        let (room, _) = super::monster_audit::audit_room(pvf, maps, case, 0)?;
        let mut battle = Battle::load(pvf, maps, &room, false, 0)?;
        battle.install_control(11, None, 0);
        let mut player = actor(pvf, 11, battle.monsters[0].position())?;
        // 13001 的入场动作要活着的敌人进入范围才会开始。先正常唤醒，空目标测试从退态后起算。
        let mut start = 0;
        while battle.monsters[0].state == State::ComeIn && start < 10000 {
            battle.update(&mut player, &room.collision, start, &[])?;
            start += 40;
        }
        assert_ne!(battle.monsters[0].state, State::ComeIn);
        player.runtime.assign_hp(0, true);
        assert!(player.runtime.hp.dead);
        let mut out = vec![];
        for now in (start..=start + 10000).step_by(40) {
            battle.update(&mut player, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            assert!(m.control.target.is_none());
            assert!(!matches!(m.state, State::Attack(_)));
            battle.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        }
        assert!(battle.monsters[0].next_think >= start + 10000, "{case:?}");
    }
    Ok(())
}

/// 与原 53B2C0 的隔离指令对照。地面坐标始终落在范围内，仅移除目标或改变被计数者的存活标志。
#[test]
fn gbl_natural_conditions() {
    use dnf_pvf::monster::ai::{Area, Comparison, Condition, Context, Decision, Query, Variable};
    let env = Context {
        from: [100, 100, 0],
        to: [120, 100, 0],
        right: true,
        hp: [1, 1],
        level: 48,
        state: 0,
        target_state: 0,
        command: -1,
        random: 0,
    };
    let area = Area([150., 150., 100., 100.]);
    let check = |condition| {
        Decision::Think(
            condition,
            Box::new(Decision::Return(1)),
            Box::new(Decision::Return(0)),
        )
    };
    let run = |node: &Decision, state| {
        node.run(
            Context {
                target_state: state,
                ..env
            },
            || panic!(),
            |_| panic!(),
            |_| panic!(),
        )
    };
    for condition in [
        Condition::TargetDirection,
        Condition::InAttackArea(area),
        Condition::BoxArea(area, [60., 0.]),
        Condition::Surround([150, 10, 150, 10, 100, 0, 100, 0]),
    ] {
        let node = check(condition);
        assert_eq!((run(&node, 0), run(&node, -1)), (1, 0));
    }
    let distance = check(Condition::Compare(
        Variable::TargetDistance,
        Comparison::Equal(0.),
    ));
    assert_eq!(run(&distance, -1), 1);
    let actor = ai::Actor {
        position: env.from,
        team: 0,
        kind: 2,
        index: 61114,
        alive: true,
        width: 0,
        right: true,
    };
    let count = |candidate: ai::Actor, kind| {
        candidate.accepts(
            Query::Count {
                area,
                team: 1,
                kind,
                index: -1,
            },
            env.from,
            true,
            0,
            false,
            false,
            true,
        )
    };
    assert!(count(actor, 2));
    let dead = ai::Actor {
        alive: false,
        ..actor
    };
    assert!(!count(dead, 2));
    assert!(count(dead, 100));
}

/// 13021 和 60041 各自从原图的一枚 1024 开始，改变首次接近的时刻。由第六帧产生 16，
/// 等待落地后跟随孵化物。保留原怪物首行和受击，排除直接构造章鱼或改写攻击冷却的路径。
#[test]
fn gbl_natural_starfish() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf, maps) = antberr_archive();
    let expected = BTreeSet::from([(250, 0), (250, 1), (252, 1), (253, 3)]);
    for map in [13021, 60041] {
        let (room, _) =
            super::monster_audit::audit_room(pvf, maps, [111, map, 0, 61102, 49, 0], 0)?;
        let eggs = maps.maps[&map]
            .map
            .passive_objects
            .iter()
            .enumerate()
            .filter(|(_, r)| r[0] == 1024)
            .collect::<Vec<_>>();
        assert_eq!(eggs.len(), 3);
        let mut map_attacks = BTreeSet::new();
        // summon_from 仅在有接收席时发布 16。
        let (_, _, group) = placement_with_maps(pvf, maps, map, 0, 49)?;
        for attempt in 0..16 {
            let (row, &[_, x, y, z]) = eggs[attempt % eggs.len()];
            let mut battle = Battle::load(pvf, maps, &room, false, 0)?;
            battle.install_control(11, Some(group), 0);
            let mut player = actor(pvf, 11, [x + 55, y, 0])?;
            player.runtime.attributes.set_base("[hp max]", 1_000_000)?;
            player.runtime.assign_hp(1_000_000, true);
            player.runtime.damage.random.borrow_mut().seed = 123 + attempt as u32;
            let mut world = ObjectWorld::default();
            let source = [MAP_OBJECT_NETWORK, row.try_into()?];
            world.install_map_control(Arc::from([]), false);
            world.create_stationary(
                ObjectDefinition::load(pvf, 1024)?.into(),
                [x, y, z],
                true,
                0,
                0,
                (source[0], Some(source[1])),
            )?;
            let mut effects = crate::particle_scene::ParticleScene::default();
            let mut pool = false;
            let mut spawned = BTreeMap::new();
            let mut chosen = BTreeSet::new();
            let mut sent = BTreeSet::new();
            let mut out = Vec::new();
            let start = attempt as i32 * 40;
            for now in (start..=start + 40_000).step_by(20) {
                player.update(now, &Default::default(), Some(&room.collision))?;
                if let Some(m) = battle.monsters.iter().skip(1).find(|m| {
                    expected
                        .iter()
                        .any(|slot| slot.0 == m.info.monster_index && !map_attacks.contains(slot))
                }) {
                    position_player(&mut player, &room, m, 50, 0)?;
                }
                let target = super::candidate_test::character(11, 0, player.runtime.position());
                player
                    .objects
                    .install_scene([0x111, 11], false, Arc::from([target]));
                world.install_map_control(Arc::from([target]), false);
                world.advance_on_map(now, [0; 3], true, Some(&room.collision))?;
                world.update_devices(pvf, 0, &mut player.objects, now)?;
                battle.update_map_summons(pvf, &room.collision, &mut player, &mut world, now)?;
                world.route_map_children(0, &mut player.objects);
                player.particles.advance(pvf, &mut player.objects, now)?;
                pool |= player
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 1031);
                battle.update(&mut player, &room.collision, now, &[])?;
                battle.resolve_monster_summons(
                    pvf,
                    &room.collision,
                    &mut player,
                    &mut effects,
                    now,
                )?;
                battle.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
                for msg in out.drain(..) {
                    if msg.opcode == SET_STATE {
                        let p = SetStatePacket::decode_body(&msg.body)?;
                        if p.state == 8
                            && let Some(&index) = spawned.get(&[p.network_id, p.object_id])
                        {
                            sent.insert((index, usize::try_from(p.arguments[0])?));
                        }
                    }
                    if msg.opcode == SUMMON_MONSTER {
                        for child in SummonPacket::decode_body(&msg.body)?.monsters {
                            assert_eq!((child.action, child.level), (1, 49));
                            assert!(now - start >= 5600);
                            assert!(spawned.insert(child.identity, child.index).is_none());
                        }
                    }
                }
                for m in battle.monsters.iter().skip(1) {
                    assert_eq!(spawned.get(&m.identity()), Some(&m.info.monster_index));
                    assert_eq!(m.source(), Some(source));
                    if let State::Attack(i) = m.state {
                        let attack = (m.info.monster_index, m.data.skills[i].index);
                        assert!(expected.contains(&attack), "意外的孵化物攻击 {attack:?}");
                        chosen.insert(attack);
                        map_attacks.insert(attack);
                    }
                }
                if pool
                    && !spawned.is_empty()
                    && spawned.values().all(|index| {
                        expected
                            .iter()
                            .filter(|(id, _)| id == index)
                            .all(|s| map_attacks.contains(s))
                    })
                {
                    break;
                }
            }
            assert_eq!(chosen, sent);
            assert!(
                pool && (1..=2).contains(&spawned.len()),
                "房间 {map} 第 {row} 行 {spawned:?} 水洼 {pool}"
            );
            if map_attacks == expected {
                break;
            }
        }
        assert_eq!(map_attacks, expected, "房间 {map}");
    }
    Ok(())
}

/// 让 61109 自行发射 8540。飞行物命中时由原 [WHICH] 回选施放者，攻击 1 不能等下次周期随机抽中。
#[test]
fn gbl_natural_projectile() -> Result<()> {
    // 近处在发射动作结束前命中，远处飞行时间足以让发射动作结束。
    projectile_strike(265, false)?;
    projectile_strike(310, true)
}

/// 分开验证 33h 选择、34h 控制权、忙碌门和随后由目标席发出的 05h。
fn projectile_strike(distance: i32, combo: bool) -> Result<()> {
    use crate::action::{Command, Message};
    use dnf_protocol::peer::{
        BehaviorPacket, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DO_BEHAVIOR, DestroyObjectPacket,
        PassiveObjectHeader, SEND_MESSAGE, SummonCommand, SummonCommandPacket,
    };
    let (pvf, maps) = antberr_archive();
    let (room, _) = super::monster_audit::audit_room(pvf, maps, [112, 13038, 3, 61109, 53, 3], 0)?;
    let mut battle = Battle::load(pvf, maps, &room, false, 0)?;
    let (_, _, group) = placement_with_maps(pvf, maps, 13038, 3, 53)?;
    battle.install_control(11, Some(group), 0);
    let mut guest = Battle::load(pvf, maps, &room, false, 0)?;
    guest.install_control(22, Some(group), 0);
    let mut observer = actor(pvf, 22, [0; 3])?;
    // 旁观席必须在实际参战表中，创建物件才会发 15h。阵亡角色不触发控制者移交。
    observer.runtime.assign_hp(0, true);
    let mut player = actor(pvf, 11, [0; 3])?;
    player.runtime.attributes.set_base("[hp max]", 1_000_000)?;
    player.runtime.assign_hp(1_000_000, true);
    player.runtime.hit_enabled = true;
    player.runtime.attack_enabled = false;
    player.runtime.damage.random.borrow_mut().seed = 219;
    let mut effects = crate::particle_scene::ParticleScene::default();
    let mut out = Vec::new();
    let mut projectile = None;
    let mut hit = None;
    let mut issued = None;
    let mut selected = Vec::new();
    let mut sent = Vec::new();
    let mut directed = None;
    let mut received = Vec::new();
    let id = battle.monsters[0].identity();
    let expected = SummonCommandPacket {
        target: id,
        controller: 11,
        command: SummonCommand::Attack(1),
    };
    for now in (0..=12000).step_by(20) {
        player.update(now, &Default::default(), Some(&room.collision))?;
        position_player(&mut player, &room, &battle.monsters[0], distance, 0)?;
        let target = super::candidate_test::character(11, 0, player.runtime.position());
        player.objects.install_scene(
            [0x111, 11],
            false,
            Arc::from([target, battle.monsters[0].object_candidate().unwrap()]),
        );
        observer.runtime.resources.now_ms = now;
        guest.update(&mut observer, &room.collision, now, &[&player])?;
        let hp = player.runtime.hp.value;
        battle.update(&mut player, &room.collision, now, &[&observer])?;
        battle.resolve_monster_summons(pvf, &room.collision, &mut player, &mut effects, now)?;
        player
            .particles
            .advance_instances(&mut player.objects, now)?;
        let m = &mut battle.monsters[0];
        player.particles.advance_monster_particles(
            pvf,
            &mut m.objects,
            &mut m.object_particles,
            now,
        )?;
        if let Some(n) = m.ai_events.periodic_attack.take() {
            selected.push((now, n));
        }
        for o in &m.objects.instances {
            if o.definition.index == 8540 && projectile.is_none() {
                projectile = o.peer_id;
            }
        }
        if hp > player.runtime.hp.value {
            hit.get_or_insert(now);
        }
        for (src, dst, command) in &m.objects.directed {
            if let Command::Message(Message::Attack(n)) = command {
                directed.get_or_insert((now, src.network, dst.network, *n));
            }
        }
        battle.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, std::mem::take(&mut out))? {
            match msg.opcode {
                SET_STATE => {
                    let p = SetStatePacket::decode_body(&msg.body)?;
                    if [p.network_id, p.object_id] != id {
                        continue;
                    }
                    if p.state == 8 {
                        sent.push((now, p.arguments[0]));
                        if p.arguments == [1] {
                            assert_eq!(received, [DO_BEHAVIOR, SEND_MESSAGE]);
                        }
                    }
                    assert!(guest.receive_object(11, ObjectMessage::State(p), &room.collision)?);
                }
                MOTION => {
                    let p =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?;
                    if let Some(p) = p {
                        guest.receive_object(11, p, &room.collision)?;
                    }
                }
                CREATE_PASSIVE_OBJECT => {
                    let p = PassiveObjectHeader::decode(&msg.body)?;
                    if p.index != 8540 {
                        continue;
                    }
                    assert_eq!(p.owner, Some(id));
                    assert_eq!(Some(p.identity), projectile);
                    assert!(guest.receive_monster_creation(
                        11,
                        id,
                        p.identity,
                        &msg,
                        now,
                        &player.objects
                    )?);
                    assert!(!guest.receive_ai_command(11, expected, now));
                }
                DO_BEHAVIOR => {
                    let p = BehaviorPacket::decode_body(&msg.body)?;
                    if Some(p.source) != projectile {
                        continue;
                    }
                    assert_eq!(p.action, [0, 0]);
                    if p.trigger == 1 {
                        // 第二条触发器在第 1 帧重置攻击框，接收席也要消费。
                        assert_eq!((p.behavior, &p.targets[..]), (2, &[p.source][..]));
                        assert!(guest.receive_monster_behavior_in_room(
                            11,
                            &p,
                            now,
                            &player.objects
                        )?);
                        continue;
                    }
                    assert_eq!(p.trigger, 0);
                    if p.behavior == 0 {
                        assert_eq!(p.targets, [id]);
                        issued = Some(now);
                    } else {
                        assert_eq!(p.behavior, 1);
                        assert_eq!(p.targets, [p.source]);
                    }
                    assert!(guest.receive_monster_behavior_in_room(
                        11,
                        &p,
                        now,
                        &player.objects
                    )?);
                    received.push(msg.opcode);
                }
                SEND_MESSAGE => {
                    assert_eq!(received, [DO_BEHAVIOR]);
                    let p = SummonCommandPacket::decode(&msg.body)?;
                    assert_eq!(p, expected);
                    assert!(!guest.receive_ai_command(22, p, now));
                    assert!(!guest.receive_ai_command(
                        11,
                        SummonCommandPacket {
                            controller: 22,
                            ..p
                        },
                        now
                    ));
                    assert!(!guest.receive_ai_command(
                        11,
                        SummonCommandPacket {
                            command: SummonCommand::Attack(0),
                            ..p
                        },
                        now
                    ));
                    let before = guest.monsters[0].state;
                    assert!(guest.receive_ai_command(11, p, now));
                    assert_eq!(guest.monsters[0].state, before);
                    assert!(!guest.receive_ai_command(11, p, now));
                    received.push(msg.opcode);
                }
                DESTROY_OBJECT => {
                    let key = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    if Some(key) == projectile {
                        guest.receive_object(11, ObjectMessage::Destroy(key), &room.collision)?;
                    }
                }
                _ => {}
            }
        }
        if hit == Some(now) {
            let p = battle.monsters[0].state_packet();
            assert_eq!((p.state, p.arguments), (8, vec![i32::from(combo)]));
            assert_eq!(guest.monsters[0].state, battle.monsters[0].state);
        }
        if hit.is_some_and(|t| now >= t + 400) {
            break;
        }
    }
    eprintln!(
        "8540 {projectile:?} hit={hit:?} selected={selected:?} issued={issued:?} sent={sent:?} directed={directed:?}"
    );
    assert!(projectile.is_some() && hit.is_some());
    assert_eq!(issued, hit);
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].1, 0);
    if combo {
        assert_eq!(sent, [(selected[0].0, 0), (hit.unwrap(), 1)]);
    } else {
        assert_eq!(sent, [(selected[0].0, 0)]);
    }
    assert_eq!(received, [DO_BEHAVIOR, SEND_MESSAGE, DO_BEHAVIOR]);
    assert_eq!(directed, None);
    Ok(())
}
