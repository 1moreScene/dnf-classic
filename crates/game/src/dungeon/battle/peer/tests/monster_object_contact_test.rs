//! 怪物物件普通判交与 ACT 直接命中使用不同的发包席，均须在注销之前完成交付。
use super::*;
use crate::passive_object::ObjectDefinition;

/// 角色保留原站立动画与受击框，以足量生命值区分重复结算和首次命中。
fn receiver(pvf: &Archive, room: &Room, id: u16, pos: [i32; 3]) -> Result<PlayerCharacter> {
    let mut p = actor(pvf, id, pos)?;
    p.update(0, &Default::default(), Some(&room.collision))?;
    p.runtime.attributes.set_base("[hp max]", 1_000_000)?;
    p.runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    let max = p.runtime.attributes.integer("[hp max]")?;
    p.runtime.assign_hp(max, true);
    Ok(p)
}

/// 使用实际地图首行、两席角色和原攻击槽。只在入口选择攻击，保留物件运动、选敌和退出条件。
fn actors(
    map: u16,
    monster: u16,
    slot: Option<usize>,
) -> Result<(Room, Battle, PlayerCharacter, PlayerCharacter)> {
    let (pvf, maps) = antberr_archive();
    let (room, mut b, group) = placement_with_maps(pvf, maps, map, 0, 60)?;
    b.install_control(11, Some(group), 0);
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, monster);
    m.set_master(Some(11), 0);
    let [x, y, _] = m.position();
    let first = super::candidate_test::character(11, 0, [x - 160, y, 0]);
    let second = super::candidate_test::character(22, 1, [x - 100, y, 0]);
    let mut p = receiver(pvf, &room, 11, first.position)?;
    let mut q = receiver(pvf, &room, 22, second.position)?;
    for player in [&mut p, &mut q] {
        player.objects.install_scene(
            player.runtime.network_identity.unwrap(),
            false,
            Arc::from([first, second]),
        );
    }
    m.control.target = Some(second.key);
    if let Some(slot) = slot {
        m.probe_attack(slot, 0)?;
    }
    Ok((room, b, p, q))
}

/// 悬空城 4605 第三行和吊灯同坐标，保留真实 MAP 足迹，核对第一轮火石和飞镖出膛后伤人。
#[test]
fn monster_object_contact_chandelier() -> Result<()> {
    use crate::world::PassiveObjectCollision;
    let (pvf, maps) = antberr_archive();
    let point = [640, 270, 160];
    assert!(
        maps.maps[&4605]
            .map
            .passive_objects
            .contains(&[268, 640, 270, 160])
    );
    for (slot, index, pos) in [(0, 30065, [580, 255, 0]), (1, 30079, [556, 270, 0])] {
        let (room, mut b, group) = placement_with_maps(pvf, maps, 4605, 3, 28)?;
        b.install_control(11, Some(group), 0);
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, 50062);
        assert_eq!(m.position(), [640, 270, 0]);
        let mut world = ObjectWorld::default();
        world.install_map_control(Arc::from([]), false);
        let lamp = ObjectDefinition::load(pvf, 268)?;
        assert_eq!(lamp.document.pass_type.as_deref(), Some("[do not pass]"));
        world.create_stationary(
            lamp.into(),
            point,
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(0)),
        )?;
        assert!(PassiveObjectCollision::from_instance(&world.instances[0]).is_none());
        assert!(
            !room
                .collision
                .passive_objects
                .iter()
                .any(|o| o.footprint.position == point)
        );
        let mut p = receiver(pvf, &room, 11, pos)?;
        let candidate = super::candidate_test::character(11, 0, pos);
        p.objects
            .install_scene([0x111, 11], false, Arc::from([candidate]));
        p.runtime.damage.random.borrow_mut().seed = 123;
        m.set_master(Some(11), 0);
        m.right = false;
        m.control.target = Some(candidate.key);
        m.probe_attack(slot, 0)?;
        let hp = p.runtime.hp.value;
        let mut moved = false;
        let mut scene = crate::particle_scene::ParticleScene::default();
        for now in (0..=3000).step_by(10) {
            p.update(now, &Default::default(), Some(&room.collision))?;
            b.monsters[0].next_attack = i32::MAX;
            b.update(&mut p, &room.collision, now, &[])?;
            b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
            for o in &b.monsters[0].objects.instances {
                assert_eq!(o.definition.index, index);
                moved |= o.position()[0] < 620;
            }
            if p.runtime.hp.value < hp && moved {
                break;
            }
        }
        assert!(
            moved && p.runtime.hp.value < hp,
            "50062 → {index} moved={moved}"
        );
    }
    Ok(())
}

/// 大将尹埃的火石由第一席发射。第二席在原弹道上判交，13 回报后仅第一席提交 17。
#[test]
fn monster_object_contact_red_rock() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(pvf, maps, 4605, 3, 28)?;
    let map = &room.collision;
    let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
    let target = super::candidate_test::character(22, 1, [580, 255, 0]);
    let first = super::candidate_test::character(11, 0, [490, 270, 0]);
    let mut p = receiver(pvf, &room, 11, first.position)?;
    let mut q = receiver(pvf, &room, 22, target.position)?;
    let mut copy = receiver(pvf, &room, 22, target.position)?;
    copy.runtime.controlling = false;
    p.runtime.hit_enabled = false;
    for (b, player, seat) in [(&mut host, &mut p, 11), (&mut peer, &mut q, 22)] {
        b.install_control(seat, Some(group), 0);
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.right = false;
        m.control.target = Some(target.key);
        m.probe_attack(0, 0)?;
        player.runtime.damage.random.borrow_mut().seed = 123;
        player
            .objects
            .install_scene([0x111, seat], false, Arc::from([first, target]));
    }
    let mut sources = BTreeMap::new();
    let before = copy.runtime.hp.value;
    for now in (0..=2500).step_by(10) {
        p.runtime.resources.now_ms = now;
        q.runtime.resources.now_ms = now;
        host.monsters[0].next_attack = i32::MAX;
        host.update(&mut p, map, now, &[&copy])?;
        let hp = q.runtime.hp.value;
        peer.update(&mut q, map, now, &[&p])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let obj = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                assert_eq!(obj.index, 30065);
                assert!(peer.receive_native_throw(11, &obj, map, now)?);
                assert!(sources.insert(obj.identity, false).is_none());
            } else if msg.opcode == DESTROY_OBJECT {
                let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                if sources.get(&id) == Some(&true) {
                    assert!(peer.receive_object(11, ObjectMessage::Destroy(id), map)?);
                    assert!(!peer.receive_object(11, ObjectMessage::Destroy(id), map)?);
                    assert_eq!(sources.len(), 4);
                    return Ok(());
                }
            }
        }
        let mut out = vec![];
        peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
        for msg in transfer(1, out)? {
            assert_ne!(msg.opcode, DESTROY_OBJECT);
            if msg.opcode != HIT {
                continue;
            }
            let hit = HitPacket::decode_body(&msg.body)?;
            assert_eq!(sources.insert(hit.attacker, true), Some(false));
            assert_eq!(hit.target, [0x111, 22]);
            assert!(!hit.stuck && q.runtime.hp.value < hp);
            for (sender, expected) in [(11, false), (22, true), (22, false)] {
                assert_eq!(
                    host.receive_native_contact(sender, &hit, &mut copy, map, now)?,
                    Some(expected)
                );
            }
            assert_eq!(copy.runtime.hp.value, before);
        }
    }
    anyhow::bail!("未收到火石的命中回报及回收 {sources:?}")
}

/// 8001 的命中事件触发销毁，8409 只有零贯穿。两个来源均须在本席收到异席 13 后停止。
#[test]
fn monster_object_contact_piercing() -> Result<()> {
    let (pvf, _) = antberr_archive();
    for (map, monster, index) in [(11107, 61303, 8001), (9205, 56450, 8409)] {
        for stuck in [false, true] {
            let (room, mut b, mut p, mut q) = actors(map, monster, Some(1))?;
            q.runtime.controlling = false;
            p.runtime.hit_enabled = false;
            let mut scene = crate::particle_scene::ParticleScene::default();
            let mut delivered = false;
            for now in (0..=3000).step_by(10) {
                p.runtime.resources.now_ms = now;
                b.monsters[0].next_attack = i32::MAX;
                b.update(&mut p, &room.collision, now, &[&q])?;
                b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
                b.collect_peer([0x111, 11], [0; 2], now, &mut vec![])?;
                let Some(o) = b.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == index && !o.dead)
                else {
                    continue;
                };
                assert_eq!(o.piercing_power, Some(0));
                assert!(o.target_reports_contact());
                let source = o.peer_id.unwrap();
                let hit = crate::global::network::SendHitObjectPacket(
                    &mut q,
                    source,
                    [0x111, 22],
                    CollisionBox {
                        origin: o.position().map(|v| v as f32),
                        size: [1.; 3],
                    },
                    stuck,
                );
                let before = q.runtime.hp.value;
                for (sender, expected) in [(11, false), (22, true), (22, false)] {
                    assert_eq!(
                        b.receive_native_contact(sender, &hit, &mut q, &room.collision, now)?,
                        Some(expected)
                    );
                }
                assert_eq!(before, q.runtime.hp.value);
                let mut out = vec![];
                b.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
                let mut trace = vec![];
                for msg in transfer(0, out)? {
                    match msg.opcode {
                        DO_BEHAVIOR if BehaviorPacket::decode_body(&msg.body)?.source == source => {
                            trace.push(DO_BEHAVIOR)
                        }
                        DESTROY_OBJECT
                            if DestroyObjectPacket::decode_body(&msg.body)?.0 == source =>
                        {
                            trace.push(DESTROY_OBJECT)
                        }
                        _ => (),
                    }
                }
                if index == 8001 {
                    assert_eq!(trace, [DO_BEHAVIOR, DESTROY_OBJECT]);
                } else {
                    assert_eq!(trace, [DESTROY_OBJECT]);
                }
                delivered = true;
                break;
            }
            assert!(delivered, "{monster} → {index}");
        }
    }
    Ok(())
}

/// 61811 第零槽给两席分别挂上正负电。原物件的距离条件切到伤害动作，双方只扣自己的生命。
#[test]
fn monster_object_append_sparks() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut host, mut p, mut q) = actors(16207, 61811, Some(0))?;
    let (_, mut peer, group) = placement_with_maps(pvf, maps, 16207, 0, 60)?;
    let mut copy = receiver(pvf, &room, 11, p.runtime.position())?;
    copy.runtime.controlling = false;
    let copy_hp = copy.runtime.hp.value;
    peer.install_control(22, Some(group), 0);
    let m = &mut peer.monsters[0];
    m.set_master(Some(11), 0);
    m.control.target = Some(crate::action::Key::Character([0x111, 22]));
    m.probe_attack(0, 0)?;
    let before = [p.runtime.hp.value, q.runtime.hp.value];
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut sources = BTreeMap::new();
    let mut hits = [0, 0];
    for now in (0..=3500).step_by(10) {
        p.runtime.resources.now_ms = now;
        q.runtime.resources.now_ms = now;
        host.monsters[0].next_attack = i32::MAX;
        host.update(&mut p, &room.collision, now, &[&q])?;
        host.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
        peer.update(&mut q, &room.collision, now, &[&copy])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let h = PassiveObjectHeader::decode(&msg.body)?;
                    if !matches!(h.index, 8223 | 8224) {
                        continue;
                    }
                    assert!(peer.receive_monster_creation(
                        11,
                        h.owner.unwrap(),
                        h.identity,
                        &msg,
                        now,
                        &q.objects
                    )?);
                    sources.insert(h.identity, h.index);
                }
                SET_STATE => {
                    let state = SetStatePacket::decode_body(&msg.body)?;
                    if sources.contains_key(&[state.network_id, state.object_id]) {
                        assert!(peer.receive_object(
                            11,
                            ObjectMessage::State(state),
                            &room.collision
                        )?);
                    }
                }
                DO_BEHAVIOR => {
                    let b = BehaviorPacket::decode_body(&msg.body)?;
                    // PARTY TARGET 的原 33h 先声明两席，再逐一收取对应的 15h。
                    if b.source == host.monsters[0].identity() || sources.contains_key(&b.source) {
                        assert!(
                            peer.receive_monster_behavior_in_room(11, &b, now, &q.objects)
                                .with_context(|| format!(
                                    "时间 {now}，行为 {b:?}，已创建 {sources:?}，命中 {hits:?}"
                                ))?,
                            "{now} {b:?}"
                        );
                    }
                }
                HIT => {
                    let hit = HitPacket::decode_body(&msg.body)?;
                    let Some(&index) = sources.get(&hit.attacker) else {
                        continue;
                    };
                    let seat = usize::from(index == 8224);
                    assert_eq!(hit.target, [0x111, [11, 22][seat]]);
                    assert_eq!(hit.contact_remaining[2..], [0; 3]);
                    assert!(!hit.stuck);
                    hits[seat] += 1;
                    if seat == 0 {
                        assert_eq!(
                            peer.receive_native_contact(11, &hit, &mut copy, &room.collision, now)?,
                            Some(true)
                        );
                        assert_eq!(copy.runtime.hp.value, copy_hp);
                    } else {
                        let mut bad = hit.clone();
                        bad.contact_remaining[1] += 1;
                        for (packet, valid) in [(&bad, false), (&hit, true), (&hit, false)] {
                            assert_eq!(
                                peer.receive_native_contact(
                                    11,
                                    packet,
                                    &mut q,
                                    &room.collision,
                                    now
                                )?,
                                Some(valid)
                            );
                        }
                    }
                }
                _ => (),
            }
        }
        if hits.iter().all(|&n| n >= 2) {
            break;
        }
    }
    assert_eq!(sources.len(), 2);
    assert!(hits.iter().all(|&n| n >= 2), "{hits:?}");
    assert!(p.runtime.hp.value < before[0] && q.runtime.hp.value < before[1]);
    Ok(())
}

/// 8214 的消失行为和 APPEND HIT 在同一帧。四个原物件都由 ACT 自行进入爆炸，不能先注销再取受体。
#[test]
fn monster_object_append_before_destroy() -> Result<()> {
    let (pvf, _) = antberr_archive();
    let (room, mut b, mut p, q) = actors(16110, 61809, None)?;
    let m = &mut b.monsters[0];
    m.objects
        .install_monster_source(m.instance_candidate(), p.objects.action_scene());
    let def = Arc::new(ObjectDefinition::load(pvf, 8214)?);
    let mut sources = BTreeMap::new();
    let stats = m.attack_values();
    let owner = m.identity();
    for uid in 1..=4 {
        let source = [passive_network(0), uid];
        m.objects.create_stationary(
            def.clone(),
            [420 + 80 * i32::from(uid), 270, 0],
            true,
            0,
            0,
            (source[0], Some(uid)),
        )?;
        let o = m.objects.instances.last_mut().unwrap();
        o.inherit_monster(&stats);
        o.set_monster_creator(owner);
        m.objects.published.insert(source);
        sources.insert(source, vec![]);
    }
    let before = p.runtime.hp.value;
    let mut scene = crate::particle_scene::ParticleScene::default();
    for now in (0..=5000).step_by(10) {
        p.runtime.resources.now_ms = now;
        b.monsters[0].next_attack = i32::MAX;
        b.update(&mut p, &room.collision, now, &[&q])?;
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
        let mut out = vec![];
        b.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            match msg.opcode {
                HIT => {
                    let hit = HitPacket::decode_body(&msg.body)?;
                    if let Some(trace) = sources.get_mut(&hit.attacker) {
                        assert_eq!(hit.contact_remaining[2..], [0; 3]);
                        trace.push(hit.target[1]);
                    }
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    if let Some(trace) = sources.get_mut(&id) {
                        trace.push(DESTROY_OBJECT);
                    }
                }
                _ => (),
            }
        }
        if sources
            .values()
            .all(|trace| trace.last() == Some(&DESTROY_OBJECT))
        {
            break;
        }
    }
    assert!(p.runtime.hp.value < before, "{sources:?}");
    for trace in sources.values() {
        assert_eq!(trace, &[11, 22, DESTROY_OBJECT]);
    }
    Ok(())
}

/// 8002 无 PTL 且只追踪平面。奥德萨 11107 的实际左墙无 TIL，向左落空仍须回收，图外向内可入场。
#[test]
fn monster_object_ladder_passage() -> Result<()> {
    use crate::dungeon::path_gates;
    use dnf_pvf::town::{Map, dungeon::DungeonScript};
    let (pvf, _) = antberr_archive();
    let (mut room, mut b, mut p, mut q) = actors(11107, 61303, Some(2))?;
    let positions = Map::parse(&pvf.read("map/odesa2/odesa07.map")?)?
        .dungeon
        .pathgate_pos
        .unwrap();
    let script = DungeonScript::load(pvf, 60)?;
    let maze = &script.mazes[1];
    let pos = [2, 1];
    assert_eq!(maze.specified(pos, false), Some([11107].as_slice()));
    room.gates = path_gates(
        script.pathgate_object.unwrap(),
        positions,
        maze.cell(pos)?,
        pos,
        maze.boss_map[0],
    );
    assert_eq!(
        room.gates.iter().map(|g| g.object).collect::<Vec<_>>(),
        [5512, 5513, 5516]
    );
    apply_gate_tiles(pvf, &mut room)?;
    let m = &b.monsters[0];
    let mut entering = crate::passive_object::ObjectWorld::default();
    entering.install_scene(m.identity(), false, Arc::from([m.instance_candidate()]));
    entering.create_stationary(
        ObjectDefinition::load(pvf, 8002)?.into(),
        [-32, 216, 89],
        true,
        40,
        0,
        (passive_network(0), Some(1)),
    )?;
    for now in (0..=200).step_by(20) {
        entering.advance_on_map(now, m.position(), true, Some(&room.collision))?;
    }
    assert_eq!(entering.instances.len(), 1);
    assert!(
        room.collision
            .contains_x(entering.instances[0].position()[0])
    );
    b.monsters[0].right = false;
    p.runtime.hit_enabled = false;
    q.runtime.hit_enabled = false;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut active = None;
    for now in (0..=6000).step_by(20) {
        p.runtime.resources.now_ms = now;
        b.monsters[0].next_attack = i32::MAX;
        b.update(&mut p, &room.collision, now, &[&q])?;
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
        let mut out = vec![];
        b.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in out {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let h = PassiveObjectHeader::decode(&msg.body)?;
                    if h.index == 8002 {
                        assert!(!h.moving);
                        active = Some(h.identity);
                    }
                }
                HIT => assert_ne!(Some(HitPacket::decode_body(&msg.body)?.attacker), active),
                DESTROY_OBJECT
                    if Some(DestroyObjectPacket::decode_body(&msg.body)?.0) == active =>
                {
                    return Ok(());
                }
                _ => (),
            }
        }
        if let Some(o) = b.monsters[0]
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 8002 && !o.dead)
        {
            assert!(o.homing && o.position()[2] == 89);
            assert!(room.collision.contains_x(o.position()[0]));
        }
    }
    anyhow::bail!("8002 越过左墙未回收 {active:?}")
}

/// 61811 第十二槽的 8704 首帧有真实攻击框。异席受体交回 13，随后核对 ATK 受体和两条行为。
#[test]
fn monster_object_contact_last_target() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut host, mut p, mut q) = actors(16207, 61811, Some(12))?;
    let (_, mut peer, group) = placement_with_maps(pvf, maps, 16207, 0, 60)?;
    peer.install_control(22, Some(group), 0);
    let m = &mut peer.monsters[0];
    m.set_master(Some(11), 0);
    m.control.target = Some(crate::action::Key::Character([0x111, 22]));
    m.probe_attack(12, 0)?;
    let mut copy = receiver(pvf, &room, 22, q.runtime.position())?;
    copy.runtime.controlling = false;
    p.runtime.hit_enabled = false;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut source = None;
    let mut hits = 0;
    let mut actions = vec![];
    for now in (0..=3000).step_by(10) {
        p.runtime.resources.now_ms = now;
        q.runtime.resources.now_ms = now;
        host.monsters[0].next_attack = i32::MAX;
        host.update(&mut p, &room.collision, now, &[&copy])?;
        host.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let h = PassiveObjectHeader::decode(&msg.body)?;
                    if h.index == 8704 {
                        assert!(peer.receive_monster_creation(
                            11,
                            h.owner.unwrap(),
                            h.identity,
                            &msg,
                            now,
                            &q.objects
                        )?);
                        source = Some(h.identity);
                    }
                }
                DO_BEHAVIOR => {
                    let b = BehaviorPacket::decode_body(&msg.body)?;
                    if Some(b.source) == source {
                        assert!(peer.receive_monster_behavior_in_room(11, &b, now, &q.objects)?);
                        if b.trigger == 1 {
                            actions.push((b.behavior, b.targets));
                        }
                    }
                }
                _ => (),
            }
        }
        if actions.len() == 2 {
            assert_eq!(
                actions,
                [(1, vec![source.unwrap()]), (2, vec![[0x111, 22]])]
            );
            assert_eq!(hits, 1);
            return Ok(());
        }
        let hp = q.runtime.hp.value;
        peer.update(&mut q, &room.collision, now, &[&p])?;
        let mut out = vec![];
        peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
        for msg in transfer(1, out)? {
            if msg.opcode != HIT {
                continue;
            }
            let hit = HitPacket::decode_body(&msg.body)?;
            if Some(hit.attacker) != source {
                continue;
            }
            hits += 1;
            assert_eq!(hit.target, [0x111, 22]);
            assert!(!hit.stuck && q.runtime.hp.value < hp);
            let before = copy.runtime.hp.value;
            for accepted in [true, false] {
                assert_eq!(
                    host.receive_native_contact(22, &hit, &mut copy, &room.collision, now)?,
                    Some(accepted)
                );
            }
            assert_eq!(copy.runtime.hp.value, before);
        }
    }
    anyhow::bail!("8704 身份 {source:?}，命中 {hits} 次，行为 {actions:?}")
}

/// 6223F0 将原门对象的 TIL 写入当前房间，保留门口实际的阻挡或通行。
fn apply_gate_tiles(pvf: &Archive, room: &mut Room) -> Result<()> {
    use dnf_pvf::{
        appearance::numbered_paths,
        passive_object::{PassiveObjectDocument, relative},
        town::Tile,
    };
    let paths = numbered_paths(&pvf.read("passiveobject/passiveobject.lst")?)?;
    for gate in &room.gates {
        let (path, doc) =
            PassiveObjectDocument::load_indexed(pvf, gate.object.try_into()?, &paths)?;
        for (name, &offset) in doc.string_data.iter().zip(doc.int_data.as_chunks::<2>().0) {
            if name.is_empty() {
                continue;
            }
            let file = relative(&path, name)?;
            if file.ends_with(".til") {
                let tile = Tile::parse(&pvf.read(&file)?)?;
                room.collision
                    .apply_pathgate(gate.direction, gate.position, offset, &tile)?;
            }
        }
    }
    Ok(())
}

/// 杰夫的支援兵在地图右侧外开火，原 8247 通过 Shoot.act 建立 8200，子弹应进场命中。
#[test]
fn monster_object_contact_incoming() -> Result<()> {
    use dnf_pvf::town::dungeon::DungeonScript;
    let (pvf, maps) = antberr_archive();
    let (mut room, mut b, group) = placement_with_maps(pvf, maps, 16303, 4, 60)?;
    let script = DungeonScript::load(pvf, 64)?;
    let maze = &script.mazes[0];
    let pos = [3, 0];
    room.gates = crate::dungeon::path_gates(
        script.pathgate_object.unwrap(),
        maps.maps[&16303].map.dungeon.pathgate_pos.unwrap(),
        maze.cell(pos)?,
        pos,
        maze.boss_map[0],
    );
    assert_eq!(
        room.gates.iter().map(|g| g.object).collect::<Vec<_>>(),
        [5510, 5513]
    );
    apply_gate_tiles(pvf, &mut room)?;
    b.install_control(11, Some(group), 0);
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, 61813);
    let candidate = super::candidate_test::character(11, 0, [1200, 235, 0]);
    let mut p = receiver(pvf, &room, 11, candidate.position)?;
    p.objects
        .install_scene([0x111, 11], false, Arc::from([candidate]));
    p.runtime.damage.random.borrow_mut().seed = 123;
    m.set_master(Some(11), 0);
    m.right = false;
    m.control.target = Some(candidate.key);
    m.probe_attack(9, 0)?;
    let hp = p.runtime.hp.value;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let (mut outside, mut inside) = (false, false);
    for y in [235, 275, 315, 355, 415, 455] {
        let x = 1562;
        let f = crate::world::CollisionFootprint {
            position: [x, y, 72],
            width: 1,
            depth: 1,
            team: 100,
            bounded_by_map: false,
        };
        assert!(!room.collision.can_place_character(&f, 0, &[]));
        assert!(
            room.collision
                .can_place_with_gate(&f, 0, &[], &Default::default(), true)
        );
    }
    // 两个表都保留原有门框。用最后一列检查叠加的墙面是否能盖过此前的通行值。
    let mut closed = room.collision.clone();
    let wall = dnf_pvf::town::Tile {
        images: vec![],
        kind: String::new(),
        pass_type: vec![[2; 14]],
    };
    closed.apply_pathgate(crate::dungeon::Direction::Right, [1562, 235], [0, 0], &wall)?;
    for (grid, position) in [
        (&room.collision, [1520, 215, 72]),
        (&closed, [1562, 235, 72]),
    ] {
        let foot = crate::world::CollisionFootprint {
            position,
            width: 1,
            depth: 1,
            team: 100,
            bounded_by_map: false,
        };
        assert!(!grid.can_place_with_gate(&foot, 0, &[], &Default::default(), true));
    }
    let mut lanes = std::collections::BTreeSet::new();
    let mut soldiers = std::collections::BTreeSet::new();
    let mut bullets = std::collections::BTreeSet::new();
    // 末名支援兵的预警较长。关闭下一轮自主选招，覆盖第十轮开火和最后一枚子弹的 PTL 寿命。
    for now in (0..=32000).step_by(20) {
        p.runtime.resources.now_ms = now;
        b.monsters[0].next_think = i32::MAX;
        b.monsters[0].next_attack = i32::MAX;
        b.update(&mut p, &room.collision, now, &[])?;
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
        for o in &b.monsters[0].objects.instances {
            if o.definition.index == 8247 {
                soldiers.insert(o.id);
            }
            if o.definition.index == 8200 {
                bullets.insert(o.id);
                let [x, y, _] = o.position();
                outside |= !room.collision.contains_x(x) && x > 0;
                if room.collision.contains_x(x) && o.motion.spawn.position[0] >= 1568. {
                    inside = true;
                    lanes.insert(y);
                }
            }
        }
    }
    assert_eq!(soldiers.len(), 6);
    assert_eq!(bullets.len(), 180);
    assert_eq!(
        lanes.into_iter().collect::<Vec<_>>(),
        [235, 275, 315, 355, 415, 455]
    );
    assert!(outside && inside && p.runtime.hp.value < hp && p.runtime.hp.value > 0);
    assert!(
        !b.monsters[0]
            .objects
            .instances
            .iter()
            .any(|o| matches!(o.definition.index, 48012 | 8247 | 8200))
    );
    Ok(())
}

/// 原 8200 双向直线 PTL。图外入场须保留，飞离及越界后才反向的弹体仍须回收。
#[test]
fn monster_object_contact_incoming_bounds() -> Result<()> {
    use crate::{
        particle::{ParticleMotion, Spawn},
        passive_object::Projectile,
        world::CNRDMap,
    };
    let pvf = crate::test_archive()?;
    let shot = Projectile::load(
        &pvf,
        8200,
        "passiveobject/actionobject/monster/jeff/dummy_assaulter/particle/bullet.ptl",
    )?;
    let map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 40]; 7],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for (from, right) in [(-100, true), (1668, false)] {
        for (start, direction, bounded, enter) in [
            (from, right, false, true),
            (from, right, true, false),
            (from, !right, false, false),
            (if right { 5 } else { 1563 }, !right, false, false),
        ] {
            let mut world = ObjectWorld::default();
            world.install_native_monster([0x211, 10000], 61813, 0, true);
            let point = [start, 235, 72];
            let spawn = Spawn {
                object: 0,
                at: 0,
                position: point.map(|v| v as f32),
                rotation: [0.; 3],
                variation: Default::default(),
            };
            world.spawn_with_bounds(
                shot.definition.clone(),
                Some(Arc::new(shot.parameters().clone())),
                ParticleMotion::new(spawn, direction),
                bounded,
                60,
            )?;
            world.advance_on_map(50, point, true, Some(&map))?;
            assert_eq!(
                world.instances.len(),
                usize::from(enter),
                "{start} {direction} {bounded}"
            );
            if enter {
                assert!(!map.contains_x(world.instances[0].position()[0]));
                world.advance_on_map(500, point, true, Some(&map))?;
                assert!(map.contains_x(world.instances[0].position()[0]));
                world.advance_on_map(3000, point, true, Some(&map))?;
                assert!(world.instances.is_empty());
            } else {
                world.advance_on_map(500, point, true, Some(&map))?;
                assert!(world.instances.is_empty());
            }
        }
    }
    Ok(())
}

/// 16104 精锐弓手的上行箭以 61407 正在追踪的角色为落点，隔离单怪时没有这个候选。
#[test]
fn monster_object_contact_archers() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (slot, first) in [(1, 8478), (2, 8481), (3, 8480)] {
        let (mut room, _, group) = placement_with_maps(pvf, maps, 16104, 0, 60)?;
        let MapInfo::Create(ref mut info) = room.start.info else {
            unreachable!()
        };
        let mut ally = info.monsters[0].clone();
        ally.monster_unique_id += 1;
        ally.list_index = 1;
        ally.monster_index = 61407;
        info.monsters.push(ally);
        let mut b = Battle::load(pvf, maps, &room, false, 0)?;
        b.install_control(11, Some(group), 0);
        let candidate = super::candidate_test::character(11, 0, [600, 246, 0]);
        let mut p = receiver(pvf, &room, 11, candidate.position)?;
        p.runtime.damage.random.borrow_mut().seed = 123;
        p.objects
            .install_scene([0x111, 11], false, Arc::from([candidate]));
        for m in &mut b.monsters {
            m.set_master(Some(11), 0);
            m.control.target = Some(candidate.key);
        }
        b.monsters[0].probe_attack(slot, 0)?;
        let hp = p.runtime.hp.value;
        let mut scene = crate::particle_scene::ParticleScene::default();
        let mut seen = std::collections::BTreeSet::new();
        for now in (0..=6500).step_by(10) {
            // 下行斜箭从角色原位置上方发出。沿箭头平移站位，不改箭的运动、攻击框和高度。
            if let Some(arrow) = b.monsters[0]
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 8479)
                && let Some(&bounds) = arrow.attack_box_slice().first()
            {
                let [x, y, _] = crate::collision::CollisionBox::from_bounds(bounds)
                    .in_world(arrow.position(), arrow.motion.right)
                    .center();
                p.runtime.physics.axes[0].position = x as f32;
                p.runtime.physics.axes[1].position = y as f32;
            }
            p.runtime.resources.now_ms = now;
            for m in &mut b.monsters {
                m.next_attack = i32::MAX;
            }
            b.update(&mut p, &room.collision, now, &[])?;
            b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
            for o in &b.monsters[0].objects.instances {
                seen.insert(o.definition.index);
            }
            if seen.contains(&8479) && b.monsters[0].objects.instances.is_empty() {
                break;
            }
        }
        assert!(
            [first, 48012, 8479].iter().all(|x| seen.contains(x)) && p.runtime.hp.value < hp,
            "slot {slot} seen {seen:?}, hp {hp} → {}",
            p.runtime.hp.value
        );
    }
    Ok(())
}

/// 高格近身会令云提前消失。远处静止角色应先收到云下 8249 的雷击。
#[test]
fn monster_object_contact_golgo_cloud() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut b, group) = placement_with_maps(pvf, maps, 16110, 0, 60)?;
    b.install_control(11, Some(group), 0);
    let candidate = super::candidate_test::character(11, 0, [160, 275, 0]);
    let mut p = receiver(pvf, &room, 11, candidate.position)?;
    p.runtime.damage.random.borrow_mut().seed = 123;
    p.objects
        .install_scene([0x111, 11], false, Arc::from([candidate]));
    let m = &mut b.monsters[0];
    m.set_master(Some(11), 0);
    m.control.target = Some(candidate.key);
    m.probe_attack(9, 0)?;
    let hp = p.runtime.hp.value;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut seen = std::collections::BTreeSet::new();
    for now in (0..=4500).step_by(10) {
        p.runtime.resources.now_ms = now;
        b.monsters[0].next_attack = i32::MAX;
        b.update(&mut p, &room.collision, now, &[])?;
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
        for o in &b.monsters[0].objects.instances {
            seen.insert(o.definition.index);
        }
        if seen.contains(&8249) && p.runtime.hp.value < hp {
            break;
        }
    }
    assert!(
        [8248, 48012, 8249].iter().all(|x| seen.contains(x)) && p.runtime.hp.value < hp,
        "seen {seen:?}, hp {hp} → {}, monster {:?}",
        p.runtime.hp.value,
        b.monsters[0].position()
    );
    Ok(())
}

/// 16303 的 8229 自身无爆炸伤害。落地向原 MAP 第 1 号掩体发送行为，由掩体发动 APPEND HIT。
#[test]
fn monster_object_contact_omega() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut b, group) = placement_with_maps(pvf, maps, 16303, 4, 60)?;
    b.install_control(11, Some(group), 0);
    let candidate = super::candidate_test::character(11, 0, [900, 335, 0]);
    let mut p = receiver(pvf, &room, 11, candidate.position)?;
    let mut world = ObjectWorld::default();
    world.install_map_control(Arc::from([candidate]), false);
    let [index, x, y, z] = maps.maps[&16303].map.passive_objects[1];
    assert_eq!(index, 8238);
    world.create_stationary(
        ObjectDefinition::load(pvf, 8238)?.into(),
        [x, y, z],
        true,
        0,
        0,
        (MAP_OBJECT_NETWORK, Some(1)),
    )?;
    let bunker = world.instances[0].candidate();
    p.objects
        .install_scene([0x111, 11], false, Arc::from([candidate, bunker]));
    let m = &mut b.monsters[0];
    m.set_master(Some(11), 0);
    m.control.target = Some(candidate.key);
    m.probe_attack(2, 0)?;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut seen = std::collections::BTreeSet::new();
    let mut hits = vec![];
    for now in (0..=16000).step_by(20) {
        p.runtime.resources.now_ms = now;
        b.monsters[0].next_attack = i32::MAX;
        b.update(&mut p, &room.collision, now, &[])?;
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
        world.advance_on_map(now, [0; 3], true, Some(&room.collision))?;
        b.resolve_map_last_actions(pvf, &room.collision, &mut world, &mut p, now)?;
        for o in &b.monsters[0].objects.instances {
            seen.insert(o.definition.index);
        }
        hits.extend(world.instances[0].take_append_hits());
    }
    assert!(
        [8227, 8230, 48012, 8229, 8236]
            .iter()
            .all(|x| seen.contains(x)),
        "seen {seen:?}"
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0, [0x111, 11]);
    assert_eq!(hits[0].1.origin, [(x + 5) as f32, (y + 5) as f32, 5.]);
    Ok(())
}
