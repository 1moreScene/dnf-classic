/// 两端从 818 的原生命中建立待创建项。水平相等仍按 15h 的布尔朝向验收，三次 09 不换对象号。
#[test]
fn underfoot_skeleton_pile_particle_peer() -> Result<()> {
    use dnf_protocol::peer::{
        DESTROY_OBJECT, MAP_OBJECT_NETWORK, ParticleMovement, PassiveObjectPacket, SET_PARTICLE,
    };
    let pvf = crate::test_archive()?;
    let pile = Arc::new(ObjectDefinition::load(&pvf, 818)?);
    for source in [200, 300, 400] {
        let mut host = ObjectWorld::default();
        let mut peer = ObjectWorld::default();
        for (actor, remote) in [(&mut host, false), (&mut peer, true)] {
            actor.install_scene([0x111, 11], remote, [].into());
            let mut world = ObjectWorld::default();
            world.install_map_control([].into(), remote);
            world.create_stationary(
                pile.clone(),
                [300, 200, 0],
                true,
                40,
                0,
                (MAP_OBJECT_NETWORK, Some(9)),
            )?;
            let pile = &mut world.instances[0];
            pile.bind_map_geometry(0, None);
            pile.map_contact(false, true, source, 0)?;
            actor.install_bodies(vec![MovementBody::passive(pile)].into());
            world.route_map_children(0, actor);
            crate::particle_scene::ParticleScene::default().advance(&pvf, actor, 0)?;
        }
        let messages = host.take_messages();
        let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&messages[0].body)?;
        assert_eq!(p.motion.right, source <= 300);
        assert!(peer.receive_moving_child(&pvf, &p, 0)?);
        assert!(!peer.receive_moving_child(&pvf, &p, 0)?);
        let mut velocities = Vec::new();
        let mut removed = false;
        for now in (10..=4000).step_by(10) {
            host.advance(now, [0; 3], true)?;
            peer.advance(now, [0; 3], true)?;
            for msg in host.take_messages() {
                if msg.opcode == SET_PARTICLE {
                    let p = SetParticlePacket::decode_body(&msg.body)?;
                    let mut bad = p.clone();
                    bad.motion.as_mut().unwrap().0[34] ^= 1;
                    assert!(!peer.receive_particle_change(&bad, now)?);
                    assert!(peer.receive_particle_change(&p, now)?);
                    assert!(!peer.receive_particle_change(&p, now)?);
                    let bytes = p.motion.unwrap().0;
                    velocities.push(i32::from_le_bytes(bytes[34..38].try_into()?));
                } else if msg.opcode == DESTROY_OBJECT {
                    peer.receive_destroy(p.identity)?;
                    removed = true;
                }
            }
            if removed {
                break;
            }
            assert_eq!(host.instances[0].position(), peer.instances[0].position());
        }
        assert_eq!(velocities, [139, 97, 67]);
        assert!(removed);
        host.advance(4010, [0; 3], true)?;
        assert!(host.instances.is_empty() && host.effects.is_empty());
        assert!(peer.take_messages().is_empty());
    }
    Ok(())
}
