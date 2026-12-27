//! 同版 PVF 下逐帧驱动 610710 工厂、50h 对象时钟、场景表、收发与回收。
use super::*;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT};

/// 测试用实际角色双标识，足迹、伪装和束缚不从受击资格推断。
fn scene(world: &mut ObjectWorld, position: [i32; 3], camouflaged: bool, held: bool) {
    let id = [0x111, 11];
    let c = Candidate {
        key: Key::Character(id),
        network: Some(id),
        kind: Kind::Character(0),
        team: Some(0),
        position,
        right: true,
        level: 31,
        hp: Some(100),
        max: Some(100),
        mp: Some(100),
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    world.install_map_scene(Arc::from([c]));
    world.plant_targets = Arc::from([Target {
        id,
        camouflaged,
        held,
        foot: crate::world::CollisionFootprint {
            position,
            width: 24,
            depth: 20,
            team: 0,
            bounded_by_map: true,
        },
    }]);
}

/// MAP 父对象以行号登记，派生对象进入独立的控制席位对象表。
fn world(a: &Archive, index: u32, remote: bool) -> Result<ObjectWorld> {
    let mut w = ObjectWorld::default();
    w.install_map_control(Arc::from([]), remote);
    w.create_stationary(
        Arc::new(ObjectDefinition::load(a, index)?),
        [400, 200, 0],
        false,
        31,
        0,
        (MAP_OBJECT_NETWORK, Some(9)),
    )?;
    Ok(w)
}

/// 两种方向边界、持续时间、伪装和花冠第五帧，接收端复检方向、高度、参数与单发标志。
#[test]
fn jungle_flowers() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for (index, sign) in [(1006, -1), (1007, 1)] {
        let mut w = world(&a, index, false)?;
        let mut actor = ObjectWorld::default();
        let mut replica = world(&a, index, true)?;
        let mut remote = ObjectWorld::default();
        let height = w.instances[0].stage.initial_height;
        assert!(height > 0);
        assert_eq!(w.instances[0].motion.right, sign == 1);
        for (n, dx, y, hidden) in [
            (3001, -1, 200, false),
            (6002, 201, 200, false),
            (9003, 100, 261, false),
            (12004, 100, 200, true),
            (15004, 200, 260, false),
        ] {
            scene(&mut w, [400 + sign * dx, y, 5], hidden, false);
            w.advance(n, [0; 3], true)?;
            assert_eq!(w.instances[0].stage.mechanism.cycle, 2, "{index} {n}");
        }
        w.advance(15005, [0; 3], true)?;
        assert_eq!(w.instances[0].stage.mechanism.cycle, 3);
        replica.instances[0].receive_device_state(3, &[], 15005)?;
        for t in (15006..18006).step_by(5) {
            w.advance(t, [0; 3], true)?;
            w.update_devices(&a, 1, &mut actor, t)?;
            if w.instances[0].stage.mechanism.cycle == 2 {
                break;
            }
        }
        assert_eq!(w.instances[0].stage.mechanism.cycle, 2);
        assert_eq!(actor.instances.len(), 1);
        let gas = &actor.instances[0];
        assert_eq!(
            (gas.definition.index, gas.level, gas.position()),
            (48021, 10, [400 + sign * 70, 201, height])
        );
        assert!(gas.target_controlled_field());
        let messages = w.take_messages();
        let packet = messages
            .iter()
            .find(|p| p.opcode == CREATE_PASSIVE_OBJECT)
            .unwrap();
        let p = StationaryObjectPacket::<0>::decode_body(&packet.body)?;
        assert_eq!(
            (p.owner, p.identity[0]),
            (Some([MAP_OBJECT_NETWORK, 9]), passive_network(1))
        );
        let mut bad = p.clone();
        bad.position[1] += 1;
        assert_eq!(
            replica.receive_plant_child(&bad, Some(&mut remote), 16000)?,
            Some(false)
        );
        assert_eq!(
            replica.receive_plant_child(&p, Some(&mut remote), 16000)?,
            Some(true)
        );
        assert_eq!(
            replica.receive_plant_child(&p, Some(&mut remote), 16000)?,
            Some(false)
        );
        assert_eq!(remote.instances[0].position(), gas.position());
    }
    Ok(())
}

/// 花在五次普通打击时退场。着火 500 毫秒后爆炸和地火先于 17h，同一份附加比例在两端生效。
#[test]
fn jungle_burn() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut w = world(&a, 1006, false)?;
    for n in 1..=5 {
        w.instances[0].contact_plant(false, true, n)?;
        assert_eq!(w.instances[0].dead, n == 5);
    }
    let events = w.take_messages();
    assert_eq!(events.last().unwrap().opcode, DESTROY_OBJECT);
    assert_eq!(events.iter().filter(|m| m.opcode == SET_STATE).count(), 5);
    for index in [1006, 1007, 1023] {
        let mut w = world(&a, index, false)?;
        let mut actor = ObjectWorld::default();
        let mut replica = world(&a, index, true)?;
        let mut remote = ObjectWorld::default();
        w.instances[0].contact_plant(true, false, 10)?;
        if index != 1023 {
            replica.instances[0].receive_device_state(6, &[], 10)?;
            w.advance(509, [0; 3], true)?;
            assert!(!w.instances.is_empty() && w.map_device_children.is_empty());
        }
        w.advance(510, [0; 3], true)?;
        w.update_devices(&a, 1, &mut actor, 510)?;
        assert!(w.instances.is_empty());
        let msgs = w.take_messages();
        assert_eq!(msgs.last().unwrap().opcode, DESTROY_OBJECT);
        for m in msgs
            .into_iter()
            .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        {
            if let Ok(p) = StationaryObjectPacket::<2>::decode_body(&m.body) {
                assert_eq!((p.index, p.parameter, p.data), (1070, 200, [200, 0]));
                assert_eq!(
                    replica.receive_plant_child(&p, Some(&mut remote), 510)?,
                    Some(true)
                );
            } else {
                let p = StationaryObjectPacket::<0>::decode_body(&m.body)?;
                assert_eq!(
                    (p.index, p.parameter),
                    (40006, if index == 1023 { 7 } else { 20 })
                );
                assert_eq!(
                    replica.receive_plant_child(&p, Some(&mut remote), 510)?,
                    Some(true)
                );
            }
        }
        if index == 1023 {
            assert_eq!(actor.instances.len(), 1);
        } else {
            assert!((2..=4).contains(&actor.instances.len()));
            assert_eq!(actor.instances[0].body_scale(), 2.);
        }
        assert_eq!(actor.instances.len(), remote.instances.len());
        for (a, b) in actor.instances.iter().zip(&remote.instances) {
            assert!(a.target_controlled_field() && b.target_controlled_field());
            assert_eq!(
                (a.position(), a.body_scale(), a.peer_id),
                (b.position(), b.body_scale(), b.peer_id)
            );
        }
        let mut particles = crate::particle_scene::ParticleScene::default();
        particles.advance(&a, &mut actor, 510)?;
        particles.advance(&a, &mut actor, 710)?;
        assert!(
            !particles.particles.is_empty(),
            "missing fire particles {index}"
        );
    }
    Ok(())
}

/// 由怪物创建的花先播出现动作，再按相同的花冠时钟吐气，15h 仍以该植物的双标识作父对象。
#[test]
fn jungle_dynamic_flower() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let id = [passive_network(0), 907];
    let mut w = ObjectWorld::default();
    let mut remote = ObjectWorld::default();
    for (world, observer) in [(&mut w, false), (&mut remote, true)] {
        world.remote = observer;
        world.create_at_level(
            Arc::new(ObjectDefinition::load(&a, 1007)?),
            [400., 200., 0.],
            false,
            0,
            31,
        )?;
        let o = &mut world.instances[0];
        o.set_monster_creator([100, 5]);
        o.peer_id = Some(id);
        assert_eq!(o.stage.mechanism.cycle, 4);
        assert_eq!(o.attached.len(), 1);
    }
    scene(&mut w, [440, 210, 0], false, false);
    for t in (0..6000).step_by(10) {
        w.advance(t, [0; 3], true)?;
        remote.advance(t, [0; 3], true)?;
        for packet in w.take_messages() {
            match packet.opcode {
                SET_STATE => {
                    remote.receive_object_state(&SetStatePacket::decode_body(&packet.body)?, t)?
                }
                CREATE_PASSIVE_OBJECT => {
                    let p = StationaryObjectPacket::<0>::decode_body(&packet.body)?;
                    assert_eq!((p.owner, p.index, p.parameter), (Some(id), 48021, 10));
                    assert_eq!(remote.receive_plant_child(&p, None, t)?, Some(true));
                }
                _ => {}
            }
        }
        if w.instances.len() == 2 {
            break;
        }
    }
    for world in [&w, &remote] {
        assert_eq!(world.instances.len(), 2);
        let gas = &world.instances[1];
        assert_eq!(
            gas.master,
            Some(Key::Passive(Some([100, 5]), world.instances[0].id))
        );
        assert!(gas.monster_plant_attack() && !gas.target_controlled_field());
    }
    Ok(())
}

/// 627C60 的扫描门槛与 62D931 的地面足迹使用两种不同的宽度和计时规则。
#[test]
fn jungle_vine_and_mine() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut w = world(&a, 1023, false)?;
    let mut actor = ObjectWorld::default();
    for (t, position, held) in [
        (301, [511, 225, 0], false),
        (602, [510, 226, 0], false),
        (903, [510, 225, 1], false),
        (1204, [510, 225, 0], true),
        (3204, [510, 225, 0], false),
        (3504, [510, 225, 0], false),
        (3505, [510, 225, 0], false),
    ] {
        scene(&mut w, position, false, held);
        w.advance(t, [0; 3], true)?;
        w.update_devices(&a, 1, &mut actor, t)?;
        let sounds = w.take_vine_audio();
        if t == 3204 {
            assert_eq!(
                sounds,
                vec![([0x111, 11], 510, 10000, Some("WALK_VINE_LOOP"))]
            );
        } else {
            assert!(sounds.is_empty(), "{t}");
        }
        assert_eq!(actor.instances.len(), usize::from(t == 3505), "{t}");
    }
    assert_eq!(
        (
            actor.instances[0].definition.index,
            actor.instances[0].position()
        ),
        (1030, [510, 225, 0])
    );
    scene(&mut w, [400, 200, 0], false, true);
    w.advance(3806, [0; 3], true)?;
    assert_eq!(w.take_vine_audio(), vec![([0x111, 11], 0, 10000, None)]);
    let mut trap = ObjectWorld::default();
    trap.create_at_level(
        Arc::new(ObjectDefinition::load(&a, 261)?),
        [400., 200., 0.],
        true,
        0,
        1,
    )?;
    let o = &mut trap.instances[0];
    o.set_monster_creator([100, 12]);
    o.peer_id = Some([passive_network(1), 900]);
    o.set_plant_basis(31);
    assert!(o.monster_plant_attack());
    assert!((o.attack.as_ref().unwrap().damage - 98.77551).abs() < 0.001);
    for (t, pos) in [
        (1999, [400, 200, 0]),
        (2000, [400, 200, 1]),
        (2001, [427, 200, 0]),
        (2002, [426, 200, 0]),
    ] {
        scene(&mut trap, pos, false, false);
        trap.advance(t, [0; 3], true)?;
        assert_eq!(
            trap.instances[0].stage.mechanism.cycle,
            if t == 2002 { 3 } else { 2 },
            "{t}"
        );
    }
    trap.instances[0].contact_plant(true, false, 2010)?;
    trap.advance(2010, [0; 3], true)?;
    assert_eq!(trap.instances.len(), 1);
    let fire = &trap.instances[0];
    assert_eq!((fire.definition.index, fire.level), (40003, 3));
    assert!(fire.monster_plant_attack() && !fire.device_attack());
    let packets = trap.take_messages();
    assert_eq!(packets.last().unwrap().opcode, DESTROY_OBJECT);
    Ok(())
}
