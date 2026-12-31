/// 同时推进原 MAP 的房主和副本。向下与向左的轨迹会触及下边界或左边界。
#[test]
fn spiner_map_edge() -> Result<()> {
    use dnf_protocol::peer::{SET_PARTICLE, SET_STATE};
    let pvf = crate::test_archive()?;
    let maps = crate::dungeon::MapCatalog::load(&pvf)?;
    let def = Arc::new(ObjectDefinition::load(&pvf, 270)?);
    for id in [2001, 2004, 2403, 2411] {
        let entry = &maps.maps[&id];
        let map = CNRDMap::load(&pvf, &entry.path, &entry.map)?;
        let (row, &[_, x, y, z]) = entry
            .map
            .passive_objects
            .iter()
            .enumerate()
            .find(|(_, o)| o[0] == 270)
            .unwrap();
        for heading in [90, 135, 180, 225] {
            let mut host = ObjectWorld::default();
            let mut peer = ObjectWorld::default();
            for (world, remote) in [(&mut host, false), (&mut peer, true)] {
                world.install_map_control(Arc::from([]), remote);
                world.create_stationary(
                    def.clone(),
                    [x, y, z],
                    true,
                    0,
                    0,
                    (MAP_OBJECT_NETWORK, Some(row.try_into()?)),
                )?;
                let o = &mut world.instances[0];
                o.bind_map_geometry(0, None);
                assert_eq!(o.position(), [x, y, 50]);
                let mut target = o.candidate();
                target.kind = Kind::Character(0);
                target.key = Key::Character([0x111, 11]);
                target.team = Some(0);
                target.position = [x + 20, y, 0];
                world.install_map_control(Arc::from([target]), remote);
            }
            host.instances[0].random.seed = (0..)
                .find(|&seed| {
                    90 + 45 * ((SeededRandom { seed }).next_value() % 4) as i32 == heading
                })
                .unwrap();
            let mut turns = 0;
            for now in [500, 501]
                .into_iter()
                .chain((517..5501).step_by(16))
                .chain([5501, 5502])
            {
                for world in [&mut host, &mut peer] {
                    world.advance_on_map(now, [0; 3], true, Some(&map))?;
                    world.update_devices(&pvf, 0, &mut ObjectWorld::default(), now)?;
                    assert_eq!(world.instances.len(), 1, "{id} @ {now}");
                    let o = &world.instances[0];
                    assert!(
                        !o.dead && o.position()[2] == 50 && map.can_place(&o.footprint()),
                        "{id} @ {now} {:?}",
                        o.position()
                    );
                }
                assert!(peer.take_messages().is_empty());
                let packets = host.take_messages();
                let order = packets.iter().map(|p| p.opcode).collect::<Vec<_>>();
                if now == 5502 {
                    assert!(order.ends_with(&[SET_STATE, SET_PARTICLE]));
                } else if !order.is_empty() {
                    assert_eq!(order, [SET_PARTICLE, SET_STATE]);
                    turns += 1;
                }
                for msg in packets {
                    match msg.opcode {
                        SET_PARTICLE => {
                            let p = SetParticlePacket::decode_body(&msg.body)?;
                            let mut bad = p.clone();
                            bad.motion.as_mut().unwrap().0[18] ^= 1;
                            assert!(!peer.receive_map_particle(&bad, &map, now)?);
                            assert!(!host.receive_map_particle(&p, &map, now)?);
                            assert!(peer.receive_map_particle(&p, &map, now)?, "{id} @ {now}");
                        }
                        SET_STATE => peer
                            .receive_object_state(&SetStatePacket::decode_body(&msg.body)?, now)?,
                        _ => unreachable!(),
                    }
                }
                let o = &host.instances[0];
                let other = &peer.instances[0];
                assert_eq!(o.position(), other.position());
                assert_eq!(o.motion.velocity, other.motion.velocity);
                assert!(o.device_attack() && !o.attack_boxes().is_empty());
                assert_eq!(
                    o.stage.mechanism.cycle == 4,
                    (501..=5501).contains(&now),
                    "{id} @ {now}"
                );
                assert_eq!(o.device_attack(), other.device_attack());
                if now == 501 {
                    assert_eq!(o.stage.mechanism.impact, heading);
                }
                if now == 1509 && heading == 90 {
                    assert_eq!(o.position(), [x, y + 29, 50]);
                }
                if now == 5502 {
                    assert_eq!(o.motion.velocity, [0.; 3]);
                }
            }
            if id == 2001 && matches!(heading, 90 | 180) {
                assert!(turns >= 2);
            }
        }
    }
    Ok(())
}
