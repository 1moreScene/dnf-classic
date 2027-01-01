//! 强制发动单槽后单独追踪父物件接触、派生、伤害和退出。首次回避不等于后继也应回避。
use super::*;

/// 60D690 和 5F0E80 进入报警阶段均早于普通 STUCK 短路。只在真正的爆炸前移除回避。
#[test]
fn monster_pressure_after_stuck() -> Result<()> {
    let (pvf, maps) = super::super::antberr_archive();
    for (map, row, level, slot, mine, blast) in
        [(7007, 5, 47, 1, 340, 40002), (2805, 3, 17, 4, 30043, 30044)]
    {
        for dodge in [true, false] {
            let (room, mut battle, _) =
                super::super::placement_with_maps(pvf, maps, map, row, level)?;
            battle.install_control(11, None, 0);
            let m = &mut battle.monsters[0];
            let [x, y, _] = m.position();
            let right = x < room.collision.columns() as i32 * 8;
            let target = super::super::candidate_test::character(
                11,
                0,
                [x + if right { 90 } else { -90 }, y, 0],
            );
            let mut player = actor(pvf, 11, target.position)?;
            player
                .objects
                .install_scene([0x111, 11], false, Arc::from([target]));
            player.runtime.damage.clock = || 0;
            player.runtime.damage.random.borrow_mut().seed = 123;
            player.runtime.attributes.set_base("[hp max]", 100_000)?;
            player.runtime.assign_hp(100_000, true);
            player.runtime.hit_enabled = true;
            player
                .runtime
                .attributes
                .set_base("[stuck resistance]", if dodge { 100_000 } else { -100_000 })?;
            m.right = right;
            m.control.target = Some(target.key);
            m.audit_object_hits = Some(vec![]);
            m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
            let mut scene = crate::particle_scene::ParticleScene::default();
            let mut first = None;
            let mut bombs = BTreeSet::new();
            for now in (0..=7500).step_by(10) {
                player.update(now, &Default::default(), Some(&room.collision))?;
                player.runtime.resources.now_ms = now;
                let m = &mut battle.monsters[0];
                m.state_changed = false;
                m.next_think = i32::MAX;
                m.next_attack = i32::MAX;
                m.next_destination = i32::MAX;
                if let Some(o) = m
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == mine)
                {
                    let [x, y, _] = o.position();
                    player.runtime.physics.axes[0].position = x as f32;
                    player.runtime.physics.axes[1].position = y as f32;
                }
                battle.update(&mut player, &room.collision, now, &[])?;
                battle.resolve_monster_summons(
                    pvf,
                    &room.collision,
                    &mut player,
                    &mut scene,
                    now,
                )?;
                let m = &battle.monsters[0];
                if first.is_none()
                    && let Some(hit) = m
                        .audit_object_hits
                        .as_ref()
                        .unwrap()
                        .iter()
                        .find(|h| h.obj == mine)
                {
                    assert_eq!(hit.stuck, dodge, "OBJ {mine}");
                    assert_eq!(hit.loss, 0);
                    first = Some(now);
                    player
                        .runtime
                        .attributes
                        .set_base("[stuck resistance]", -100_000)?;
                }
                for o in &m.objects.instances {
                    if o.definition.index == blast {
                        assert!(first.is_some_and(|start| start < now));
                        bombs.insert(o.id);
                    }
                }
                battle.finish_solo_frame()?;
            }
            let m = &battle.monsters[0];
            let hits = m.audit_object_hits.as_ref().unwrap();
            assert!(first.is_some(), "OBJ {mine} 未接触");
            assert_eq!(bombs.len(), 1, "OBJ {mine} 回避 {dodge}");
            assert_eq!(hits.iter().filter(|h| h.obj == mine).count(), 1);
            assert_eq!(
                hits.iter().filter(|h| h.obj == blast && h.loss > 0).count(),
                1,
                "{blast}"
            );
            assert!(
                !m.objects
                    .instances
                    .iter()
                    .any(|o| [mine, blast].contains(&o.definition.index))
            );
        }
    }
    Ok(())
}

/// 巨枪多里安的贯穿弹命中后生成 22239。父弹和爆炸各有自己的接触与命中历史。
#[test]
fn monster_dorian_explosion() -> Result<()> {
    let (pvf, maps) = super::super::antberr_archive();
    let (room, mut battle, _) = super::super::placement_with_maps(pvf, maps, 10076, 1, 60)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let target = super::super::candidate_test::character(11, 0, [x + 120, y, 0]);
    let mut player = actor(pvf, 11, target.position)?;
    player
        .objects
        .install_scene([0x111, 11], false, Arc::from([target]));
    player.runtime.attributes.set_base("[hp max]", 100_000)?;
    player.runtime.assign_hp(100_000, true);
    player.runtime.hit_enabled = true;
    player
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100_000)?;
    m.audit_object_hits = Some(vec![]);
    m.right = x < room.collision.columns() as i32 * 8;
    m.control.target = Some(target.key);
    m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 0)?;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut children = BTreeSet::new();
    for now in (0..=6000).step_by(10) {
        player.update(now, &Default::default(), Some(&room.collision))?;
        player.runtime.resources.now_ms = now;
        let m = &mut battle.monsters[0];
        m.state_changed = false;
        m.next_think = i32::MAX;
        m.next_attack = i32::MAX;
        m.next_destination = i32::MAX;
        if children.is_empty()
            && let Some(o) = m
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 8332)
        {
            let [x, y, _] = o.position();
            player.runtime.physics.axes[0].position = x as f32;
            player.runtime.physics.axes[1].position = y as f32;
        }
        battle.update(&mut player, &room.collision, now, &[])?;
        battle.resolve_monster_summons(pvf, &room.collision, &mut player, &mut scene, now)?;
        for o in &battle.monsters[0].objects.instances {
            if o.definition.index == 22239 {
                assert!(o.inherited_attack.is_some(), "{:?}", o.getParent());
                assert!(o.map_source_level.is_none());
                assert!(
                    !o.device_attack() && o.monster_field_attack(),
                    "{:?}",
                    o.getParent()
                );
                children.insert(o.id);
            }
        }
        battle.finish_solo_frame()?;
    }
    let m = &battle.monsters[0];
    assert_eq!(
        children.len(),
        1,
        "{:?}",
        m.audit_object_hits
            .as_ref()
            .unwrap()
            .iter()
            .map(|h| (h.obj, h.loss))
            .collect::<Vec<_>>()
    );
    let hits = m.audit_object_hits.as_ref().unwrap();
    let trace = hits.iter().map(|h| (h.obj, h.loss)).collect::<Vec<_>>();
    assert_eq!(
        trace.iter().map(|h| h.0).collect::<Vec<_>>(),
        [8332, 22239],
        "{trace:?}"
    );
    assert!(trace.iter().all(|h| h.1 > 0), "{trace:?}");
    assert!(
        !m.objects
            .instances
            .iter()
            .any(|o| matches!(o.definition.index, 8332 | 22239))
    );
    Ok(())
}

/// 第二席命中 8332 后回报第一席。真实 33h、15h、17h 按发送次序投递，父弹与爆炸各判交一次。
#[test]
fn monster_dorian_explosion_party() -> Result<()> {
    use dnf_protocol::peer::{
        BehaviorPacket, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DO_BEHAVIOR, DestroyObjectPacket,
        HIT, HitPacket, ObjectMessage, PassiveObjectHeader, StationaryObjectPacket,
    };
    let (pvf, maps) = super::super::antberr_archive();
    let (room, mut host, group) = super::super::placement_with_maps(pvf, maps, 10076, 1, 60)?;
    let map = &room.collision;
    let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
    let [x, y, _] = host.monsters[0].position();
    let first = super::super::candidate_test::character(11, 0, [x - 90, y, 0]);
    let second = super::super::candidate_test::character(22, 1, [x + 120, y, 0]);
    let mut p = actor(pvf, 11, first.position)?;
    let mut q = actor(pvf, 22, second.position)?;
    let mut copy = actor(pvf, 22, second.position)?;
    copy.runtime.controlling = false;
    p.runtime.hit_enabled = false;
    for (b, player, id) in [(&mut host, &mut p, 11), (&mut peer, &mut q, 22)] {
        b.install_control(id, Some(group), 0);
        player
            .objects
            .install_scene([0x111, id], false, Arc::from([first, second]));
        player.runtime.attributes.set_base("[hp max]", 100_000)?;
        player.runtime.assign_hp(100_000, true);
        player
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100_000)?;
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.control.target = Some(second.key);
        m.audit_object_hits = Some(Vec::new());
        m.right = true;
        m.probe_attack(0, 0)?;
    }
    let mut effects = crate::particle_scene::ParticleScene::default();
    let mut other = crate::particle_scene::ParticleScene::default();
    let mut ids = BTreeMap::new();
    let mut removed = Vec::new();
    let mut hits = Vec::new();
    let mut messages = Vec::new();
    for now in (0..=4500).step_by(10) {
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.state_changed = false;
            m.next_think = i32::MAX;
            m.next_attack = i32::MAX;
            m.next_destination = i32::MAX;
        }
        p.runtime.resources.now_ms = now;
        q.update(now, &Default::default(), Some(map))?;
        if let Some(o) = peer.monsters[0]
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 8332 && !o.dead)
        {
            for a in [&mut q, &mut copy] {
                for (axis, n) in a.runtime.physics.axes.iter_mut().zip(o.position()).take(2) {
                    axis.position = n as f32;
                }
            }
        }
        host.update(&mut p, map, now, &[&copy])?;
        host.resolve_monster_summons(pvf, map, &mut p, &mut effects, now)?;
        peer.update(&mut q, map, now, &[&p])?;
        peer.resolve_monster_summons(pvf, map, &mut q, &mut other, now)?;
        let mut out = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in super::super::transfer(0, out)? {
            messages.push((now, msg.opcode));
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let h = PassiveObjectHeader::decode(&msg.body)?;
                    if h.index == 8332 {
                        assert!(
                            peer.receive_monster_creation(
                                11,
                                h.owner.unwrap(),
                                h.identity,
                                &msg,
                                now,
                                &q.objects
                            )?,
                            "8332 {messages:?}"
                        );
                    } else {
                        assert_eq!(h.index, 22239);
                        let c = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert_eq!(ids.get(&c.owner.unwrap()), Some(&8332));
                        let world = &mut peer.monsters[0].objects;
                        let mut bad = c.clone();
                        bad.parameter += 1;
                        assert_ne!(world.receive_registered_child(pvf, &bad, now)?, Some(true));
                        assert_eq!(
                            world.receive_registered_child(pvf, &c, now)?,
                            Some(true),
                            "{c:?} {messages:?}"
                        );
                        assert_ne!(world.receive_registered_child(pvf, &c, now)?, Some(true));
                        let child = world
                            .instances
                            .iter()
                            .find(|o| o.peer_id == Some(h.identity))
                            .unwrap();
                        assert!(
                            child.inherited_attack.is_some()
                                && !child.device_attack()
                                && child.target_reports_contact()
                        );
                    }
                    assert_eq!(ids.insert(h.identity, h.index), None);
                }
                DO_BEHAVIOR => {
                    let event = BehaviorPacket::decode_body(&msg.body)?;
                    if ids.contains_key(&event.source) {
                        assert!(
                            peer.receive_monster_behavior(11, &event, now)?,
                            "{event:?} {messages:?}"
                        );
                    }
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    if let Some(index) = ids.get(&id) {
                        assert!(
                            peer.receive_object(11, ObjectMessage::Destroy(id), map)?,
                            "{id:?} {messages:?}"
                        );
                        removed.push(*index);
                    }
                }
                HIT => anyhow::bail!("控制席重复发送攻击 {messages:?}"),
                _ => {}
            }
        }
        let mut out = Vec::new();
        peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
        for msg in super::super::transfer(1, out)? {
            if msg.opcode == HIT {
                let hit = HitPacket::decode_body(&msg.body)?;
                assert!(!hit.stuck);
                hits.push(ids[&hit.attacker]);
                assert_eq!(
                    host.receive_native_contact(22, &hit, &mut copy, map, now)?,
                    Some(true),
                    "{hit:?} {messages:?}"
                );
                assert_eq!(
                    host.receive_native_contact(22, &hit, &mut copy, map, now)?,
                    Some(false)
                );
            }
        }
    }
    assert_eq!(hits, [8332, 22239], "{messages:?}");
    assert_eq!(removed, [8332, 22239]);
    let trace = peer.monsters[0].audit_object_hits.as_ref().unwrap();
    assert_eq!(trace.len(), 2);
    assert!(trace.iter().all(|h| h.loss > 0));
    Ok(())
}

/// 8996、8252 的 [hit info] 是 [burn]。只允许首次接触，随后按同一时钟检查延迟扣血和物件退出。
#[test]
fn monster_followup_delayed_damage() -> Result<()> {
    let (pvf, maps) = super::super::antberr_archive();
    for (id, slot, index) in [(56418, 1, 8996), (61007, 1, 8996), (61000, 0, 8252)] {
        let (room, mut battle) = if id == 61000 {
            let (room, battle, _) = super::super::placement_with_maps(pvf, maps, 7104, 0, 58)?;
            (room, battle)
        } else {
            let (room, info, data, pos) = isolated_template(pvf, maps, [1, 10, 0, id, 60, 0])?;
            let mut b = Battle::load(pvf, maps, &room, false, 0)?;
            b.monsters.push(Monster::spawn(data, info, pos, true, 0)?);
            (room, b)
        };
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, id);
        let [x, y, _] = m.position();
        let pos = [x + 30, y, 0];
        let mut player = actor(pvf, 11, pos)?;
        player.runtime.attributes.set_base("[hp max]", 100_000)?;
        player.runtime.assign_hp(100_000, true);
        player
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100_000)?;
        player.runtime.damage.random.borrow_mut().seed = 37;
        player.runtime.attack_enabled = false;
        player.runtime.hit_enabled = false;
        m.right = x < room.collision.columns() as i32 * 8;
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.probe_attack(slot, 0)?;
        m.audit_object_hits = Some(Vec::new());
        let mut hit = None;
        let mut middle = None;
        let mut settled = false;
        let mut objects = BTreeSet::new();
        let mut last_actions = BTreeSet::new();
        let mut scene = crate::particle_scene::ParticleScene::default();
        for now in (0..=10000).step_by(10) {
            let m = &mut battle.monsters[0];
            m.next_attack = i32::MAX;
            m.next_think = i32::MAX;
            m.state_changed = false;
            player.update(now, &Default::default(), Some(&room.collision))?;
            if hit.is_none() {
                if let Some(o) = m.objects.instances.iter().find(|o| {
                    o.definition.index == index && !o.dead && !o.attack_box_slice().is_empty()
                }) {
                    assert_eq!(o.attack.as_ref().unwrap().delayed_hit_hp(), Some(true));
                    let [x, y, _] =
                        crate::collision::CollisionBox::from_bounds(o.attack_box_slice()[0])
                            .in_world(o.position(), o.motion.right)
                            .center();
                    player.runtime.physics.axes[0].position = x as f32;
                    player.runtime.physics.axes[1].position = y as f32;
                    player.runtime.hit_enabled = true;
                }
            }
            battle.update(&mut player, &room.collision, now, &[])?;
            battle.resolve_monster_summons(pvf, &room.collision, &mut player, &mut scene, now)?;
            let m = &battle.monsters[0];
            for o in &m.objects.instances {
                if o.definition.index == index {
                    // 8252 注销后以同一编号播放 LightingEnd.act。该实例保留 ANI，不继承主体 ATK。
                    if o.attack.is_some() {
                        objects.insert(o.id);
                    } else {
                        assert!(o.history.objects.is_empty());
                        last_actions.insert(o.id);
                    }
                }
            }
            if hit.is_none() && !player.runtime.damage.delayed.is_empty() {
                let hits = m.audit_object_hits.as_ref().unwrap();
                assert_eq!(hits.len(), 1, "{id}");
                assert_eq!(
                    (hits[0].obj, hits[0].loss, hits[0].stuck),
                    (index, 0, false)
                );
                assert_eq!(player.runtime.damage.delayed.len(), 1);
                assert!(player.runtime.damage.delayed[0].hp);
                player.runtime.hit_enabled = false;
                // 同槽还有怪物本体判交。当次零扣血由上面的物件回调保证，延迟交付以本帧结束值为准。
                hit = Some((now, player.runtime.hp.value));
            }
            if let Some((start, hp)) = hit {
                assert_eq!(m.audit_object_hits.as_ref().unwrap().len(), 1, "{id}");
                if now == start + 500 {
                    assert!(
                        player.runtime.hp.value < hp && !player.runtime.damage.delayed.is_empty()
                    );
                    middle = Some(player.runtime.hp.value);
                }
                if now == start + 1000 {
                    assert!(
                        player.runtime.hp.value < middle.unwrap()
                            && player.runtime.damage.delayed.is_empty()
                    );
                    settled = true;
                }
            }
            battle.finish_solo_frame()?;
            if settled && battle.monsters[0].objects.instances.is_empty() {
                break;
            }
        }
        assert!(settled, "{id} 未交付延迟伤害");
        let expected = if index == 8996 { (3, 0) } else { (1, 1) };
        assert_eq!((objects.len(), last_actions.len()), expected, "{id}");
        assert!(battle.monsters[0].objects.instances.is_empty(), "{id}");
    }
    Ok(())
}
