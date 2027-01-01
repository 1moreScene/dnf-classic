//! 根特外围、东门和南门共用士兵，本汀克的投掷、点燃和接收端。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::StationaryObjectPacket;

/// 共享只读原档和 MAP 目录，每轮重新建房。10065 的第 2 行以原领主类型进入。
fn outer(
    map: u16,
    row: u8,
    level: u8,
) -> Result<(&'static Archive, Room, Battle, dnf_protocol::party::Party)> {
    let (pvf, maps) = antberr_archive();
    let (mut room, mut battle, group) = placement_with_maps(pvf, maps, map, row, level)?;
    if (map, row) == (10065, 2)
        && let MapInfo::Create(info) = &mut room.start.info
    {
        info.monsters[0].monster_type = 3;
        battle = Battle::load(pvf, maps, &room, false, 0)?;
    }
    Ok((pvf, room, battle, group))
}

/// 目标位置只固定入口，后续按 MOB 计时、ACT 指令和 OBJ 自身的 ANI 推进。
fn prepare(p: &mut PlayerCharacter, m: &mut Monster, right: bool) {
    let target = super::candidate_test::character(11, 0, p.runtime.position());
    p.runtime.hit_enabled = false;
    p.objects
        .install_scene([0x111, 11], false, Arc::from([target]));
    m.set_master(Some(11), 0);
    m.right = right;
    m.control.target = Some(target.key);
}

/// 每张分支表分别走原攻击树，换招由原帧控制。从实际对象表记录油瓶、延时爆炸和地火。
#[test]
fn antberr_gent_outer_bentinck() -> Result<()> {
    for (hp, dx, cooling) in [
        (100, 90, None),
        (100, 220, None),
        (70, 220, None),
        (30, 220, None),
        (30, 90, None),
        (30, -90, Some(8)),
        (30, 220, Some(4)),
    ] {
        let (pvf, room, mut b, _) = outer(10065, 2, 61)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, 61709);
        let [x, y, _] = m.position();
        let pos = [x + dx, y, 0];
        let mut p = actor(pvf, 11, pos)?;
        prepare(&mut p, m, dx > 0);
        m.hp = m.max_hp() * hp / 100;
        if let Some(i) = cooling {
            m.attack_timers[i] = AttackTimer::Running(2000);
        }
        let slot = m
            .decide_attack(pos, 0, 2000, || 0, |m, q| m.query(q, pos))
            .context("领主未选招")?;
        m.switch(State::Attack(slot), 2000)?;
        let mut seen = BTreeMap::new();
        let mut slots = vec![];
        let mut scene = crate::particle_scene::ParticleScene::default();
        let mut height = 0;
        let mut has_fire = [false; 2];
        for now in (2000..=8400).step_by(20) {
            p.runtime.resources.now_ms = now;
            // 只回放本次选中的连招。冻结思考也会阻止 DestinationSelect.ai 选路，移动另测。
            b.monsters[0].next_think = 20000;
            b.update(&mut p, &room.collision, now, &[])?;
            b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
            let m = &mut b.monsters[0];
            if let State::Attack(i) = m.state {
                if slots.last() != Some(&i) {
                    slots.push(i);
                }
                height = height.max(m.position()[2]);
                if i >= 10 {
                    has_fire[i - 10] |= !m.attached.is_empty()
                        && m.data.skills[i]
                            .attack
                            .as_ref()
                            .is_some_and(|atk| atk.elemental_properties.contains(&0));
                }
            }
            p.particles.advance_monster_particles(
                pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
            for o in &m.objects.instances {
                let e = seen.entry(o.local_identity()).or_insert((
                    o.definition.index,
                    now,
                    o.position(),
                    0,
                    o.team,
                ));
                e.3 = now;
            }
            b.finish_solo_frame()?;
        }
        let count = |index| seen.values().filter(|v| v.0 == index).count();
        let expected: &[usize] = match (hp, dx, cooling) {
            (100, 90, _) => &[0],
            (100, 220, _) => &[5, 6, 7],
            (70, 220, _) => &[1, 2, 3],
            (30, 220, None) => &[4, 5, 6, 7],
            (30, 90, _) => &[8],
            (30, -90, _) => &[9],
            (30, 220, Some(4)) => &[10, 11],
            _ => unreachable!(),
        };
        assert_eq!(slots, expected, "hp={hp} dx={dx}");
        match slot {
            0 => {
                assert_eq!((count(8201), count(8206)), (1, 1));
            }
            1 | 4 | 5 => {
                let n = if slot == 1 { 6 } else { 7 - slot };
                assert_eq!(count(50706), n, "{seen:?}");
                assert!(count(50756) >= n, "未产生油迹 {seen:?}");
                assert_eq!((count(30006), count(30008)), (3, 3), "{seen:?}");
            }
            8 | 9 => {
                assert!(height > 0);
                assert_eq!(
                    (count(50705), count(50755), count(30006), count(30008)),
                    (4, 4, 4, 4),
                    "{seen:?}"
                );
            }
            10 => assert_eq!(has_fire, [true, true]),
            _ => unreachable!(),
        }
    }
    Ok(())
}

/// 7AC930 先算旧落点再选路。让目标在视野内、攻击范围外，按 MOB 各自的间隔思考和计算落点。
#[test]
fn antberr_gent_outer_bentinck_move() -> Result<()> {
    let (pvf, room, mut b, _) = outer(10065, 2, 61)?;
    b.install_control(11, None, 0);
    let [x, y, _] = b.monsters[0].position();
    let mut p = actor(pvf, 11, [x + 450, y, 0])?;
    p.runtime.hit_enabled = false;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut trail = None;
    for now in (0..2000).step_by(20) {
        // Move.act 在本帧步行推进前取 [ME] 坐标，帧末怪物已向前走了一步。
        let origin = b.monsters[0].position();
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &room.collision, now, &[])?;
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
        let m = &b.monsters[0];
        let mut oils = m
            .objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 50756);
        let oil = oils.next();
        assert!(oils.next().is_none(), "同一移动周期重复掉落油迹 t={now}");
        if m.state == State::Moving && m.animation.frame == Some(4) && trail.is_none() {
            assert_eq!(m.destination_mode, Some(11));
            assert_ne!(origin[0], x);
            trail = Some(origin);
        }
        assert_eq!(
            oil.map(|o| (o.position(), o.level, o.team)),
            trail.map(|pos| (pos, 50, Some(100))),
            "t={now} frame={:?}",
            m.animation.frame
        );
        let done = trail.is_some() && m.animation.frame == Some(5);
        b.finish_solo_frame()?;
        if done {
            return Ok(());
        }
    }
    anyhow::bail!("移动第 4 帧及其后续帧未执行")
}

/// 本汀克的大油迹和小油迹分别校验直接投放者、真实受击框、火属性、首个爆炸和数量。
#[test]
fn antberr_gent_outer_oil_peer() -> Result<()> {
    let (pvf, _, _, _) = outer(10065, 2, 61)?;
    for (parent, oil, child) in [(50705, 50755, 40003), (50706, 50756, 8176)] {
        let owner = [0x111, 11];
        let net = dnf_protocol::peer::passive_network(0);
        let mut host = ObjectWorld::default();
        let mut peer = ObjectWorld::default();
        host.install_scene(owner, false, Arc::from([]));
        peer.install_scene(owner, true, Arc::from([]));
        let def = Arc::new(ObjectDefinition::load(pvf, parent)?);
        for w in [&mut host, &mut peer] {
            w.create_stationary(def.clone(), [300, 190, 0], true, 0, 0, (net, Some(101)))?;
            if w.remote {
                w.receive_destroy([net, 101])?;
            } else {
                w.instances[0].destroy()?;
            }
            w.advance(1, [300, 190, 0], true)?;
        }
        let p = host
            .take_messages()
            .into_iter()
            .find_map(|m| {
                StationaryObjectPacket::<0>::decode_body(&m.body)
                    .ok()
                    .filter(|v| u32::from(v.index) == oil)
            })
            .context("缺少油迹")?;
        assert_eq!(
            (p.owner, p.parameter, p.position),
            (Some(owner), 0, [300, 190, 0])
        );
        assert!(peer.receive_child(pvf, &p, 1)?);
        for w in [&mut host, &mut peer] {
            let o = w
                .instances
                .iter_mut()
                .find(|o| o.definition.index == oil)
                .unwrap();
            assert_eq!(o.team, Some(100));
            assert!(o.is_explosive_oil() && o.map_target() && !o.damage_boxes().is_empty());
            assert_eq!(o.attached.len(), 1);
            o.explosive_oil_contact(false);
            assert!(!o.oil_ignited());
            o.explosive_oil_contact(true);
            o.explosive_oil_contact(true);
            w.advance(2, [300, 190, 0], true)?;
        }
        let packets = host
            .take_messages()
            .into_iter()
            .filter_map(|m| StationaryObjectPacket::<0>::decode_body(&m.body).ok())
            .collect::<Vec<_>>();
        let n = usize::from(oil == 50755);
        if n == 1 {
            assert_eq!((packets[0].index, packets[0].parameter), (40009, 500));
            assert!(!peer.receive_oil_child(&packets[1], 2)?);
            assert!((3..=6).contains(&packets.len()));
        } else {
            assert_eq!(packets.len(), 2);
        }
        for (i, v) in packets.iter().enumerate() {
            assert_eq!(v.owner, Some(owner));
            if i >= n {
                assert_eq!((v.index, v.parameter), (child, 14));
            }
            let mut bad = v.clone();
            bad.parameter += 1;
            assert!(!peer.receive_oil_child(&bad, 2)?);
            let mut unassigned = v.clone();
            unassigned.identity[1] = u16::MAX;
            assert!(!peer.receive_oil_child(&unassigned, 2)?);
            assert!(peer.receive_oil_child(v, 2)?);
            assert!(!peer.receive_oil_child(v, 2)?);
        }
        assert!(peer.take_messages().is_empty());
        assert!(
            host.instances
                .iter()
                .all(|o| o.attack.is_some() && !o.attack_boxes().is_empty())
        );
        host.advance(6300, [300, 190, 0], true)?;
        assert!(host.instances.is_empty());
    }
    Ok(())
}

/// 射击触发器跨次保留计数，换弹动作重开第一个攻击动作的帧触发器。
#[test]
fn antberr_gent_outer_reload() -> Result<()> {
    for (map, row, index, n, projectile) in [(10050, 0, 61801, 6, 8200), (10051, 1, 61803, 5, 8201)]
    {
        let (pvf, room, mut b, _) = outer(map, row, 58)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, index);
        let [x, y, _] = m.position();
        let pos = [x + 160, y, 0];
        let mut p = actor(pvf, 11, pos)?;
        prepare(&mut p, m, true);
        let mut scene = crate::particle_scene::ParticleScene::default();
        for shot in 0..n + 2 {
            let start = 2000 + shot * 12000;
            let m = &mut b.monsters[0];
            // 只回放每次开枪后的三秒。补上跳过时段末帧的 50D820 冷却更新，再进入周期思考。
            if shot > 0 {
                m.advance_script_cooltimes(start - 20);
            }
            m.switch(State::Waiting, start)?;
            m.position = [x as f32, y as f32, 0.];
            m.next_think = 0;
            m.right = true;
            let slot = m
                .decide_attack(pos, 0, start, || 0, |m, q| m.query(q, pos))
                .context("士兵未出招")?;
            m.switch(State::Attack(slot), start)?;
            let mut seen = BTreeMap::new();
            for now in (start..start + 3000).step_by(20) {
                p.runtime.resources.now_ms = now;
                b.monsters[0].next_think = start + 10000;
                b.update(&mut p, &room.collision, now, &[])?;
                b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
                let m = &mut b.monsters[0];
                p.particles.advance_monster_particles(
                    pvf,
                    &mut m.objects,
                    &mut m.object_particles,
                    now,
                )?;
                for o in &m.objects.instances {
                    seen.entry(o.local_identity()).or_insert((
                        o.definition.index,
                        now,
                        o.position(),
                        o.attached.len(),
                        o.attack.is_some(),
                    ));
                }
                b.finish_solo_frame()?;
            }
            assert_eq!(slot, usize::from(shot == n), "id={index} shot={shot}");
            let projectiles = seen
                .values()
                .filter(|v| v.0 == projectile)
                .collect::<Vec<_>>();
            assert_eq!(
                projectiles.len(),
                usize::from(shot != n),
                "id={index} shot={shot} {seen:?}"
            );
            if shot != n {
                let (dx, z) = if projectile == 8200 {
                    (40, 82)
                } else {
                    (30, 122)
                };
                assert_eq!(projectiles[0].2, [x + dx, y, z]);
                assert!(projectiles[0].4);
                if projectile == 8201 {
                    let children = seen.values().filter(|v| v.0 == 8206).collect::<Vec<_>>();
                    assert_eq!(children.len(), 1, "{seen:?}");
                    assert!(children[0].3 > 0 && children[0].4);
                }
            }
        }
    }
    Ok(())
}

/// 改造士兵、情报员、奈普的近战 AI、受击事件、异常、成功转招和命中附层。
#[test]
fn antberr_gent_outer_melee() -> Result<()> {
    for (map, row, id) in [(10053, 0, 61800), (10056, 0, 61802), (10055, 4, 56713)] {
        let (pvf, room, mut b, _) = outer(map, row, 58)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, id);
        let [x, y, _] = m.position();
        let pos = [x + 70, y, 0];
        let mut p = actor(pvf, 11, pos)?;
        prepare(&mut p, m, true);
        assert_eq!(
            m.decide_attack(pos, 0, 2000, || 0, |m, q| m.query(q, pos)),
            Some(0)
        );
        use crate::character::active_status::ActiveStatus;
        let first = m.data.skills[0]
            .attack
            .as_ref()
            .context("近战技能缺少 ATK")?;
        if id == 61800 {
            assert!(first.blood && first.hit_attack_type == 1);
        } else if id == 61802 {
            let effect = &first.active_status[0];
            assert_eq!(
                (
                    effect.status,
                    effect.probability,
                    effect.duration,
                    effect.parameters[0]
                ),
                (ActiveStatus::Poison as i32, 30., 5000, 50)
            );
        } else {
            for (slot, expected) in [
                (0, (20., 5000, 90)),
                (1, (30., 5000, 100)),
                (2, (40., 8000, 120)),
            ] {
                let effect = &m.data.skills[slot].attack.as_ref().unwrap().active_status[0];
                assert_eq!(effect.status, ActiveStatus::Bleeding as i32);
                assert_eq!(
                    (effect.probability, effect.duration, effect.parameters[0]),
                    expected
                );
            }
            m.next_think = 0;
            m.attack_timers[0] = AttackTimer::Running(2000);
            assert_eq!(
                m.decide_attack(pos, 0, 2000, || 0, |m, q| m.query(q, pos)),
                Some(1)
            );
        }
        m.hp = m.max_hp() / 2;
        m.switch(State::Waiting, 2000)?;
        let reacted = m.hit_event(pos, 0, ai::Event::Hit(false), 2001, || 0, |_| false)?;
        assert_eq!(reacted, id != 61800);
        let expected = match id {
            61800 => State::Waiting,
            61802 => State::Attack(1),
            _ => State::Attack(2),
        };
        assert_eq!(m.state, expected);
        if id == 56713 {
            let mut sent = false;
            let mut sent2 = false;
            let mut attached = false;
            for now in (2001..=4001).step_by(10) {
                p.runtime.resources.now_ms = now;
                b.monsters[0].next_think = 9000;
                b.update(&mut p, &room.collision, now, &[])?;
                let m = &mut b.monsters[0];
                // 本体接触同时驱动 ACT 与 AI，单独投递 AI 事件不能派发攻击成功行为。
                if !sent && m.state == State::Attack(2) {
                    m.actor_event(&p, ai::Event::Attack(false), now)?;
                    sent = true;
                } else if !sent2 && m.state == State::Attack(1) {
                    m.actor_event(&p, ai::Event::Attack(false), now)?;
                    sent2 = true;
                }
                attached |= m.attached.iter().any(|(a, _)| {
                    a.layer == 100 && a.path.to_ascii_lowercase().ends_with("attack3_damage.ani")
                });
                b.finish_solo_frame()?;
            }
            assert!(sent && sent2 && attached);
            assert!(b.monsters[0].attached.iter().all(|(a, _)| a.layer != 100));
        }
    }
    Ok(())
}

/// 17 使接收端登记期待创建。用同一实例表实际发送 15，点燃资格检查自身、友方与元素。
#[test]
fn antberr_gent_outer_oil_messages() -> Result<()> {
    let (pvf, room, mut host, group) = outer(10065, 2, 61)?;
    let (_, _, mut peer, _) = outer(10065, 2, 61)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let net = dnf_protocol::peer::passive_network(0);
    let pos = [300, 190, 0];
    let parent = [net, 101];
    let root = host.monsters[0].identity();
    let definition = Arc::new(ObjectDefinition::load(pvf, 50705)?);
    for (b, remote) in [(&mut host, false), (&mut peer, true)] {
        let m = &mut b.monsters[0];
        let me = m.instance_candidate();
        m.objects.install_scene(root, remote, Arc::from([me]));
        m.objects.create_stationary(
            definition.clone(),
            pos,
            true,
            50,
            0,
            (net, Some(parent[1])),
        )?;
        if !remote {
            m.objects.published.insert(parent);
            m.objects.instances[0].destroy()?;
            m.objects.advance(1, pos, true)?;
        }
    }
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0, 0], 1, &mut out)?;
    let mut created = None;
    let mut removed = false;
    for msg in out {
        if msg.opcode == dnf_protocol::peer::DESTROY_OBJECT {
            let id = dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0;
            assert_eq!(id, parent);
            assert!(!removed);
            assert!(peer.receive_object(11, ObjectMessage::Destroy(id), &room.collision)?);
            removed = true;
        } else if msg.opcode == dnf_protocol::peer::CREATE_PASSIVE_OBJECT {
            assert!(removed);
            let oil = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
            assert_eq!((oil.index, oil.owner), (50755, Some(root)));
            assert!(peer.receive_native_child(pvf, 11, &oil, 1)?);
            created = Some(oil.identity);
        }
    }
    let identity = created.context("未创建油迹")?;
    let mut local = actor(pvf, 11, pos)?;
    let mut remote = actor(pvf, 11, pos)?;
    remote.runtime.controlling = false;
    for (id, uid) in [(40009, 102), (30008, 103)] {
        let def = Arc::new(ObjectDefinition::load(pvf, id)?);
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.objects
                .create_stationary(def.clone(), pos, true, 0, 1, (net, Some(uid)))?;
            let o = m.objects.instances.last_mut().unwrap();
            o.set_monster_creator(root);
            assert!(!o.attack_boxes().is_empty());
            assert!(o.attack.as_ref().unwrap().elemental_properties.contains(&0));
            if id == 30008 {
                assert_eq!(o.attached.len(), 3);
                assert_eq!(o.attached.iter().filter(|a| a.ground).count(), 2);
            }
        }
        host.attack_explosive_oils(&mut local, &[], true)?;
        if id == 40009 {
            assert!(host.hits.is_empty());
        }
    }
    let [hit] = host.hits.as_slice() else {
        anyhow::bail!("缺少或重复点燃消息")
    };
    assert_eq!((hit.attacker, hit.target), ([net, 103], identity));
    let mut bad = hit.clone();
    bad.attacker = [net, 102];
    assert!(!peer.receive_hit(&mut remote, bad)?);
    assert!(peer.receive_hit(&mut remote, hit.clone())?);
    assert!(!peer.receive_hit(&mut remote, hit.clone())?);
    Ok(())
}

/// 未被点燃时等待独立显示动画结束。炸弹爆炸读主动画，观察席均保留对象号到 17。
#[test]
fn antberr_gent_outer_oil_expiry() -> Result<()> {
    let (pvf, _, _, _) = outer(10065, 2, 61)?;
    for index in [50755, 50756, 30322, 30008] {
        let def = Arc::new(ObjectDefinition::load(pvf, index)?);
        let id = [dnf_protocol::peer::passive_network(0), 55];
        for remote in [false, true] {
            let mut world = ObjectWorld::default();
            let pos = [300, 190, 0];
            world.install_scene([0x111, 11], remote, Arc::from([]));
            world.create_stationary(def.clone(), pos, true, 0, 0, (id[0], Some(id[1])))?;
            let o = &world.instances[0];
            let duration = if index == 30008 {
                o.animation.as_ref().unwrap().clip.duration_ms()
            } else {
                let mut atk = AttackInfo::default();
                atk.elemental_properties.clear();
                assert_eq!(o.native_defense_response(&atk).kind, 3);
                atk.elemental_properties.insert(0);
                let response = o.native_defense_response(&atk);
                assert_eq!((response.kind, response.damage_percent), (0, 0));
                assert_eq!(o.definition.map_layer, dnf_pvf::town::Layer::Normal);
                assert!(matches!(o.object_layers(), [layer] if layer.ground));
                o.attached[0].clock.clip.duration_ms()
            };
            world.advance(duration - 1, pos, true)?;
            assert_eq!(world.instances.len(), 1);
            world.advance(duration + 1, pos, true)?;
            assert_eq!(world.instances.len(), usize::from(remote));
            if remote {
                world.receive_destroy(id)?;
                world.advance(duration + 2, pos, true)?;
                assert!(world.instances.is_empty() && world.take_messages().is_empty());
            }
        }
    }
    Ok(())
}

/// 飞行炸弹由创建席重发完整 09，另一端不能自行施力；错误速度或重复原点均无效。
#[test]
fn antberr_gent_outer_bomb_peer() -> Result<()> {
    let (pvf, room, _, _) = outer(10065, 2, 61)?;
    let id = [dnf_protocol::peer::passive_network(0), 101];
    let bomb = Projectile::load(
        pvf,
        30006,
        "monster/newmonsters/heaven/letsburn_bentinck/particle/bombdown.ptl",
    )?;
    for (source_x, right) in [(310, false), (300, true)] {
        let mut host = ObjectWorld::default();
        let mut peer = ObjectWorld::default();
        for (w, remote) in [(&mut host, false), (&mut peer, true)] {
            w.install_scene([0x111, 11], remote, Arc::from([]));
            let o = bomb.fire(w, 0, [300, 190, 30], right, -1, [45, 0])?;
            o.peer_id = Some(id);
            assert!(o.is_kagel_bomb() && !o.damage_boxes().is_empty());
            o.strike_bomb(source_x, 0)?;
        }
        assert!(peer.take_messages().is_empty());
        let msg = host
            .take_messages()
            .into_iter()
            .find(|m| m.opcode == dnf_protocol::peer::SET_PARTICLE)
            .context("缺少反弹 09")?;
        let p = dnf_protocol::peer::SetParticlePacket::decode_body(&msg.body)?;
        let mut bad = p.clone();
        bad.motion.as_mut().unwrap().0[18] ^= 1;
        assert!(!peer.receive_monster_particle(&bad, &room.collision, 0)?);
        assert!(peer.receive_monster_particle(&p, &room.collision, 0)?);
        assert!(!peer.receive_monster_particle(&p, &room.collision, 0)?);
        let a = &host.instances[0];
        let b = &peer.instances[0];
        assert_eq!(a.position(), [300, 190, 31]);
        assert_eq!(a.position(), b.position());
        assert_eq!(a.motion.spawn.rotation, b.motion.spawn.rotation);
        let angle = a.motion.spawn.rotation[1] as i32;
        assert!(if right {
            (45..=64).contains(&angle)
        } else {
            (116..=135).contains(&angle)
        });
    }
    Ok(())
}

/// 4FEDBC 和 944433 区分创建者与控制席。允许自击的子物件命中原创建者一次，重放不重复扣血。
#[test]
fn antberr_gent_outer_self_hit() -> Result<()> {
    let net = dnf_protocol::peer::passive_network(0);
    for (id, level, allowed) in [
        (40003, 14, false),
        (40009, 500, false),
        (30008, 0, true),
        (8176, 14, true),
    ] {
        let (pvf, room, mut b, group) = outer(10065, 2, 61)?;
        let mut peer = Battle::load(pvf, &antberr_archive().1, &room, false, 0)?;
        b.install_control(11, Some(group.clone()), 0);
        peer.install_control(22, Some(group), 0);
        let pos = b.monsters[0].position();
        let root = b.monsters[0].identity();
        let mut p = actor(pvf, 11, pos)?;
        let mut remote = actor(pvf, 11, pos)?;
        remote.runtime.controlling = false;
        let def = Arc::new(ObjectDefinition::load(pvf, id)?);
        for (battle, replica) in [(&mut b, false), (&mut peer, true)] {
            let m = &mut battle.monsters[0];
            m.set_master(Some(11), 0);
            m.switch(State::Waiting, 0)?;
            m.animation.advance(0)?;
            let frame = m.animation.current_frame().context("待机动作首帧未安装")?;
            let me = m.instance_candidate();
            m.objects.install_scene(root, replica, Arc::from([me]));
            let stats = m.attack_values();
            m.objects
                .create_stationary(def.clone(), pos, true, level, 0, (net, Some(101)))?;
            if !replica {
                m.objects.published.insert([net, 101]);
            }
            let o = &mut m.objects.instances[0];
            o.inherit_monster(&stats);
            o.set_monster_creator(root);
            assert_eq!(o.attack_root(), root);
            assert_eq!(o.attack.as_ref().unwrap().attack_myself, allowed, "{id}");
            assert!(
                intersect_animation_boxes(
                    o.attack_box_slice(),
                    o.position(),
                    o.motion.right,
                    &frame.damage_boxes,
                    pos,
                    m.right
                )
                .is_some(),
                "{id}"
            );
        }
        let bounds = crate::collision::CollisionBox {
            origin: pos.map(|n| n as f32),
            size: [1.; 3],
        };
        let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
            &mut p,
            [net, 101],
            root,
            bounds,
        );
        let body =
            crate::global::network::SendHitObjectPacketWithNoStuck(&mut p, root, root, bounds);
        assert!(!b.monster_hit(&mut p, 11, &body, 0)?);
        assert!(!b.monster_hit(&mut p, 22, &packet, 0)?);
        b.resolve_projectiles(0, 1, &mut p, 0, true)?;
        assert_eq!(b.hits.len(), usize::from(allowed), "{id}");
        assert!(!b.monster_hit(&mut p, 11, &packet, 0)?);
        let packet = b.hits.first().unwrap_or(&packet);
        let hp = peer.monsters[0].hp;
        assert_eq!(
            peer.receive_hit(&mut remote, packet.clone())?,
            allowed,
            "{id}"
        );
        assert!(!peer.receive_hit(&mut remote, packet.clone())?);
        assert_eq!(peer.monsters[0].hp, hp);
        let m = &b.monsters[0];
        assert_eq!(
            m.objects.instances[0]
                .history
                .objects
                .contains(&m.hit_key()),
            allowed,
            "{id}"
        );
    }
    Ok(())
}

/// 第二席的实际攻击框生成 13，第一席控制炸弹并产生唯一的 09，第二席只回放运动。
#[test]
fn antberr_gent_outer_bomb_player_hit() -> Result<()> {
    let (pvf, room, mut host, group) = outer(10065, 2, 61)?;
    let mut peer = Battle::load(pvf, &antberr_archive().1, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    let id = [dnf_protocol::peer::passive_network(0), 101];
    let src = [dnf_protocol::peer::passive_network(1), 103];
    let bomb = Projectile::load(
        pvf,
        30006,
        "monster/newmonsters/heaven/letsburn_bentinck/particle/bombdown.ptl",
    )?;
    let pos = [300, 190, 15];
    let mut local = actor(pvf, 22, [320, 190, 0])?;
    let mut remote = actor(pvf, 22, [320, 190, 0])?;
    remote.runtime.controlling = false;
    let attack = Arc::new(ObjectDefinition::load(pvf, 40006)?);
    for (b, player, replica) in [
        (&mut host, &mut remote, false),
        (&mut peer, &mut local, true),
    ] {
        let m = &mut b.monsters[0];
        let me = m.instance_candidate();
        let root = m.identity();
        m.objects.install_scene(root, replica, Arc::from([me]));
        let o = bomb.fire(&mut m.objects, 0, pos, true, -1, [45, 0])?;
        o.peer_id = Some(id);
        o.set_monster_creator(root);
        player
            .objects
            .install_scene([0x111, 22], !replica, Arc::from([]));
        player.objects.create_stationary(
            attack.clone(),
            pos,
            true,
            7,
            0,
            (src[0], Some(src[1])),
        )?;
    }
    peer.attack_grabbing_legs(&mut local, true)?;
    let [hit] = peer.hits.as_slice() else {
        anyhow::bail!("角色物件攻击框未击中飞行炸弹")
    };
    assert_eq!((hit.attacker, hit.target), (src, id));
    assert!(peer.monsters[0].objects.take_messages().is_empty());
    assert!(host.receive_hit(&mut remote, hit.clone())?);
    assert!(!host.receive_hit(&mut remote, hit.clone())?);
    let packets = host.monsters[0].objects.take_messages();
    let motions = packets
        .iter()
        .filter(|msg| msg.opcode == dnf_protocol::peer::SET_PARTICLE)
        .collect::<Vec<_>>();
    assert_eq!(motions.len(), 1);
    let p = dnf_protocol::peer::SetParticlePacket::decode_body(&motions[0].body)?;
    assert!(
        peer.monsters[0]
            .objects
            .receive_monster_particle(&p, &room.collision, 0)?
    );
    let host = &host.monsters[0].objects.instances[0];
    let peer = &peer.monsters[0].objects.instances[0];
    assert_eq!(host.position(), peer.position());
    assert_eq!(host.position()[2], pos[2] + 1);
    assert!((116..=135).contains(&(peer.motion.spawn.rotation[1] as i32)));
    Ok(())
}

/// 6CB8E0、6CB990 分开检查地面附层和两条 PTL。爆炸离地时也应发射且只播放一次音效。
#[test]
fn antberr_gent_outer_bomb_effects() -> Result<()> {
    use crate::action::Command;
    use std::collections::BTreeSet;
    let (pvf, _) = antberr_archive();
    let bomb = Projectile::load(
        pvf,
        30006,
        "monster/newmonsters/heaven/letsburn_bentinck/particle/bombdown.ptl",
    )?;
    let def = Arc::new(ObjectDefinition::load(pvf, 30008)?);
    for right in [true, false] {
        for z in [0, 30] {
            let mut world = ObjectWorld::default();
            let mut p = actor(pvf, 11, [300, 190, 0])?;
            bomb.fire(&mut world, 0, [300, 190, 30], right, -1, [45, 0])?;
            world.create_at_level(def.clone(), [300., 190., z as f32], right, 0, 0)?;
            let o = &mut world.instances[1];
            let layers = o
                .attached
                .iter()
                .map(|a| (a.layer, a.ground))
                .collect::<Vec<_>>();
            assert_eq!(
                layers,
                if z == 0 {
                    vec![(1, true), (1, false), (2, true)]
                } else {
                    vec![]
                }
            );
            o.native_particles(&mut p.particles, 0)?;
            p.particles.advance_instances(&mut p.objects, 0)?;
            let count = p.particles.particles.len();
            assert_eq!(
                p.particles
                    .particles
                    .iter()
                    .map(|s| Arc::as_ptr(&s.document))
                    .collect::<BTreeSet<_>>()
                    .len(),
                2
            );
            o.native_particles(&mut p.particles, 20)?;
            p.particles.advance_instances(&mut p.objects, 20)?;
            assert_eq!(p.particles.particles.len(), count);
            world.collect_outputs();
            for tag in ["THROW_BOMB", "BOMB_EXPLOSION"] {
                assert_eq!(
                    world
                        .outputs
                        .iter()
                        .filter(|c| matches!(&c.3,Command::Sound(s) if s==tag))
                        .count(),
                    1,
                    "{tag}"
                );
            }
        }
    }
    Ok(())
}

/// 双方用原始 [vanish] PTL 同时落地，延迟交付 17。观察席不得继续穿过地面或提前丢失 15 的创建者。
#[test]
fn antberr_gent_outer_oil_flight() -> Result<()> {
    use crate::passive_object::{ObjectSpawn, moving};
    let (pvf, _, battle, _) = outer(10065, 2, 61)?;
    let me = battle.monsters[0].instance_candidate();
    let net = dnf_protocol::peer::passive_network(0);
    let id = [net, 101];
    let owner = battle.monsters[0].identity();
    let start = [300, 190, 80];
    for (index, child, ptl) in [
        (50705, 50755, "8throw/icemissilecenter.ptl"),
        (50706, 50756, "3throw/redoilflask1.ptl"),
    ] {
        let shot = Projectile::load(
            pvf,
            index,
            &format!("monster/newmonsters/heaven/letsburn_bentinck/particle/{ptl}"),
        )?;
        for bounded in [false, true] {
            let mut host = ObjectWorld::default();
            let mut peer = ObjectWorld::default();
            for (w, remote) in [(&mut host, false), (&mut peer, true)] {
                w.install_scene(owner, remote, Arc::from([me]));
                let data = shot.movement(start, true, shot.initial_yaw()?)?;
                w.spawn_registered(
                    ObjectSpawn {
                        definition: shot.definition.clone(),
                        level: 0,
                        master: Some(me.key),
                    },
                    Some(Arc::new(shot.parameters().clone())),
                    moving::initial_motion(&data, 0),
                    bounded,
                    Some((net, Some(id[1]))),
                )?;
            }
            let mut result = None;
            for now in (20..=3000).step_by(20) {
                host.advance(now, start, true)?;
                peer.advance(now, start, true)?;
                if let Some(packet) = host
                    .take_messages()
                    .into_iter()
                    .filter(|msg| msg.opcode == dnf_protocol::peer::CREATE_PASSIVE_OBJECT)
                    .find_map(|msg| StationaryObjectPacket::<0>::decode_body(&msg.body).ok())
                {
                    result = Some((now, packet));
                    break;
                }
            }
            let (now, packet) = result.context("油瓶没有自然落地")?;
            assert_eq!((packet.index, packet.owner), (child, Some(owner)));
            let end = peer
                .instances
                .first()
                .context("观察席在收到 17 前丢失油瓶")?
                .position();
            assert_eq!(packet.position.map(i32::from), [end[0], end[1], 0]);
            peer.advance(now + 100, start, true)?;
            assert_eq!(peer.instances[0].position(), end);
            assert!(peer.take_messages().is_empty());
            peer.receive_destroy(id)?;
            assert!(peer.receive_child(pvf, &packet, now + 100)?);
            assert!(!peer.receive_child(pvf, &packet, now + 100)?);
        }
    }
    Ok(())
}
