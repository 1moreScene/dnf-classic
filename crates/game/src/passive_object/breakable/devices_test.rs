/// 两份原档 OBJ 共用房主检查，非房主只接受状态包，重复处理不会再开门。
#[test]
fn gate_keeper_party() -> Result<()> {
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let pvf = crate::test_archive()?;
    for id in [30397, 30398] {
        let def = Arc::new(ObjectDefinition::load(&pvf, id)?);
        let mut host = ObjectWorld::default();
        let mut guest = ObjectWorld::default();
        for (world, remote) in [(&mut host, false), (&mut guest, true)] {
            world.install_map_control(Arc::from([]), remote);
            world.create_stationary(
                def.clone(),
                [300, 180, 0],
                true,
                1,
                100,
                (MAP_OBJECT_NETWORK, Some(8)),
            )?;
            world.advance_on_map(100, [0; 3], true, None)?;
        }
        let mut kills = BTreeMap::new();
        let (last, rest) = def.document.int_data[2..].split_last().unwrap();
        for &m in rest {
            kills.insert(m, 1);
        }
        host.update_gate_keepers(&kills, 1100)?;
        kills.insert(*last, 1);
        host.update_gate_keepers(&kills, 2099)?;
        guest.update_gate_keepers(&kills, 2100)?;
        for world in [&mut host, &mut guest] {
            assert!(world.take_messages().is_empty());
            assert_eq!(
                world.instances[0].pass_type.as_deref(),
                Some("[do not pass]")
            );
        }
        host.update_gate_keepers(&kills, 2100)?;
        let messages = host.take_messages();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].opcode, SET_STATE);
        let p = SetStatePacket::decode_body(&messages[0].body)?;
        assert_eq!(
            (p.network_id, p.object_id, p.state),
            (MAP_OBJECT_NETWORK, 8, 0)
        );
        for _ in 0..2 {
            guest.receive_object_state(&p, 2100)?;
        }
        for world in [&mut host, &mut guest] {
            assert!(world.instances[0].pass_type.is_none());
            world.install_map_control(Arc::from([]), false);
            world.update_gate_keepers(&kills, 3200)?;
            assert!(world.take_messages().is_empty());
        }
    }
    Ok(())
}

/// 双端独立时钟，检查动态运动块、火焰时钟和气体。拒绝篡改过的速度和重复创建。
#[test]
fn breakable_device_creation() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, MAP_OBJECT_NETWORK, SET_STATE};
    let pvf = crate::test_archive()?;
    for id in [1037, 1038, 1039, 1045, 1046, 1047, 1015] {
        let mut host = ObjectWorld::default();
        let mut guest = ObjectWorld::default();
        let mut actor = ObjectWorld::default();
        let mut remote = ObjectWorld::default();
        actor.install_scene([0x111, 11], false, Arc::from([]));
        remote.install_scene([0x111, 11], true, Arc::from([]));
        let def = Arc::new(ObjectDefinition::load(&pvf, id)?);
        for (w, r) in [(&mut host, false), (&mut guest, true)] {
            w.install_map_control(Arc::from([]), r);
            w.create_stationary(
                def.clone(),
                [300, 180, 0],
                true,
                1,
                0,
                (MAP_OBJECT_NETWORK, Some(8)),
            )?;
            let mut target = w.instances[0].candidate();
            target.kind = Kind::Character(0);
            target.key = Key::Character([0x111, 11]);
            target.network = Some([0x111, 11]);
            target.team = Some(0);
            target.position = [360, 195, 0];
            w.install_map_control(Arc::from([target]), r);
        }
        let mut clock = 0;
        let mut created = false;
        for _ in 0..100 {
            clock += 5001;
            host.advance_on_map(clock, [0; 3], true, None)?;
            host.update_devices(&pvf, 0, &mut actor, clock)?;
            for p in host
                .take_messages()
                .into_iter()
                .filter(|p| p.opcode == SET_STATE)
            {
                guest.receive_object_state(&SetStatePacket::decode_body(&p.body)?, clock)?;
            }
            host.route_map_children(0, &mut actor);
            crate::particle_scene::ParticleScene::default().advance(&pvf, &mut actor, clock)?;
            if matches!(id, 1037 | 1045) && host.instances[0].device_attack() {
                assert!(guest.instances[0].device_attack());
                clock += 5001;
                host.advance_on_map(clock, [0; 3], true, None)?;
                host.update_devices(&pvf, 0, &mut actor, clock)?;
                assert!(!host.instances[0].device_attack());
                for msg in host
                    .take_messages()
                    .into_iter()
                    .filter(|m| m.opcode == SET_STATE)
                {
                    guest.receive_object_state(&SetStatePacket::decode_body(&msg.body)?, clock)?;
                }
                assert!(!guest.instances[0].device_attack());
                created = true;
            }
            for msg in actor
                .take_messages()
                .into_iter()
                .filter(|p| p.opcode == CREATE_PASSIVE_OBJECT)
            {
                if matches!(id, 1039 | 1047) {
                    let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    guest.expect_device_child(&p, 0, &mut remote)?;
                    assert!(remote.receive_child(&pvf, &p, clock)?);
                } else {
                    let mut p = Packet::decode_particle(&msg.body)?;
                    p.motion.gravity += 1;
                    assert!(!guest.receive_device_motion(&pvf, &p, &mut remote, clock)?);
                    p.motion.gravity -= 1;
                    assert!(guest.receive_device_motion(&pvf, &p, &mut remote, clock)?);
                    assert!(!guest.receive_device_motion(&pvf, &p, &mut remote, clock)?);
                }
                assert_eq!(
                    actor.instances[0].position(),
                    remote.instances[0].position()
                );
                assert!(remote.instances[0].device_attack(), "inactive device {id}");
                if id == 1046 {
                    let body = MovementBody::passive(&host.instances[0]);
                    let obstacle = crate::world::PassiveObjectCollision::from_instance(&host.instances[0]).unwrap();
                    let map = crate::world::CNRDMap {
                        original_gate_cells: Default::default(),
                        tiles: vec![vec![[0; 14]; 20]; 4],
                        extended_tiles: vec![],
                        virtual_movable_area: vec![],
                        passive_objects: vec![obstacle],
                    };
                    let position = host.instances[0].position();
                    let check = |o: &PassiveObject| o.can_move_to(
                        position, Some(&map), std::slice::from_ref(&body), &mut None,
                    );
                    assert!(check(&actor.instances[0]));
                    assert!(!check(&remote.instances[0]));
                    for index in [20032, 30083] {
                        actor.create(ObjectDefinition::load(&pvf, index)?.into(),
                            position.map(|n| n as f32), true, clock)?;
                        assert!(!check(actor.instances.last().unwrap()), "unregistered {index}");
                    }
                }
                created = true;
            }
            if created {
                break;
            }
        }
        assert!(created, "inactive emitter {id}");
    }
    Ok(())
}

/// 62A580 发射的火弹由控制席投放。观察席在本轮运动前收到 15h，同一来源仅能创建一次地火。
#[test]
fn bunker_fire_missile() -> Result<()> {
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, MAP_OBJECT_NETWORK,
    };
    let pvf = crate::test_archive()?;
    for (index, level) in [(1015, 4), (8496, 60)] {
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        let mut map = ObjectWorld::default();
        let mut guest_map = ObjectWorld::default();
        let mut actor = ObjectWorld::default();
        let mut observer = ObjectWorld::default();
        for (world, player, remote) in [
            (&mut map, &mut actor, false),
            (&mut guest_map, &mut observer, true),
        ] {
            world.install_map_control(Arc::from([]), remote);
            world.create_stationary(
                def.clone(), [300, 180, 0], true, 1, 0, (MAP_OBJECT_NETWORK, Some(8)),
            )?;
            let mut target = world.instances[0].candidate();
            player.install_scene([0x111, 11], remote, Arc::from([target]));
            target.kind = Kind::Character(0);
            target.key = Key::Character([0x111, 11]);
            target.network = Some([0x111, 11]);
            target.team = Some(0);
            target.position = [360, 195, 0];
            world.install_map_control(Arc::from([target]), remote);
        }
        // 三次原抽样分别得到 8、23、7，选择开门、单个目标和 FireMissile。
        map.advance(3000, [0; 3], true)?;
        map.instances[0].random.seed = 14;
        map.update_devices(&pvf, 0, &mut actor, 3000)?;
        assert!(map.instances[0].stage.device.active);
        let start = map.instances[0].stage.device.reset;
        map.advance(start, [0; 3], true)?;
        map.update_devices(&pvf, 0, &mut actor, start)?;
        let sent = actor.take_messages();
        assert_eq!(sent.len(), 1);
        let shot = Packet::decode_particle(&sent[0].body)?;
        assert_eq!((shot.index, shot.parameter), (40001, level));
        assert!(guest_map.receive_device_motion(&pvf, &shot, &mut observer, start)?);
        for w in [&actor, &observer] {
            let missile = &w.instances[0];
            assert!(missile.target_controlled_field() && missile.attacks_field_target(0));
            assert_eq!(missile.attack_boxes(), [[-8, -6, -8, 17, 12, 16]]);
        }
        let mut now = start;
        let packets = loop {
            now += 20;
            assert!(now < start + shot.motion.life);
            actor.advance(now, [0; 3], true)?;
            let sent = actor.take_messages();
            if !sent.is_empty() {
                break sent;
            }
            observer.advance(now, [0; 3], true)?;
            assert!(actor.instances[0].position()[2] > 0);
        };
        assert_eq!(
            packets.iter().map(|p| p.opcode).collect::<Vec<_>>(),
            [CREATE_PASSIVE_OBJECT, DESTROY_OBJECT]
        );
        let fire = StationaryObjectPacket::<0>::decode_body(&packets[0].body)?;
        assert_eq!((fire.owner, fire.index, fire.parameter), (Some(shot.identity), 40003, level));
        assert_eq!(fire.direction, shot.motion.right.into());
        assert_eq!(fire.position[2], 0);
        assert_eq!(DestroyObjectPacket::decode_body(&packets[1].body)?.0, shot.identity);
        assert!(observer.instances[0].position()[2] > 0);
        let mut wrong = fire.clone();
        wrong.parameter += 1;
        assert!(!observer.receive_child(&pvf, &wrong, now)?);
        wrong = fire.clone();
        wrong.position[0] += 1;
        assert!(!observer.receive_child(&pvf, &wrong, now)?);
        assert!(observer.receive_child(&pvf, &fire, now)?);
        wrong = fire.clone();
        wrong.identity[1] += 1;
        assert!(!observer.receive_child(&pvf, &wrong, now)?);
        observer.receive_destroy(shot.identity)?;
        for world in [&mut actor, &mut observer] {
            world.advance(now, [0; 3], true)?;
            assert_eq!(world.instances.len(), 1);
            let o = &world.instances[0];
            assert_eq!(o.local_identity(), fire.identity);
            assert!(o.map_source_level.is_some() && o.target_controlled_field());
            assert!(o.attacks_field_target(0) && !o.attack_boxes().is_empty());
            assert!(o.attack.as_ref().unwrap().damage > 0.);
        }
        actor.advance(now + 5000, [0; 3], true)?;
        let sent = actor.take_messages();
        assert_eq!(sent.len(), 1);
        assert_eq!(DestroyObjectPacket::decode_body(&sent[0].body)?.0, fire.identity);
        observer.receive_destroy(fire.identity)?;
        observer.advance(now + 5000, [0; 3], true)?;
        assert!(actor.instances.is_empty() && observer.instances.is_empty());
        assert!(observer.take_messages().is_empty());
    }
    Ok(())
}
