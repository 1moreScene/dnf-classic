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
