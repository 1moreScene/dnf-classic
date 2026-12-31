//! 同版 22278…22281 用真实 OBJ、ANI、ATK、PTL 和对等消息，不依赖画面或随机抽选的火花。
use super::*;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, SET_STATE, StationaryObjectPacket,
};

const OWNER: Identity = [0x111, 11];

/// 只改测试端发送的四个攻击参数与时间输入，目标使用真实物件工厂及 94500B。
fn spawn(a: &Archive, right: bool, field: u16) -> Result<ObjectWorld> {
    let mut world = ObjectWorld::default();
    world.install_scene(OWNER, false, [].into());
    let mut data: Vec<u8> = [113f32, 223., 337., 449.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    data.extend(field.to_le_bytes());
    data.push(17);
    data.extend(133u16.to_le_bytes());
    data.extend(6123u16.to_le_bytes());
    let def = Arc::new(ObjectDefinition::load(a, 22278)?);
    let p = StationaryObjectPacket {
        owner: Some(OWNER),
        identity: [u16::MAX, 0],
        index: 22278,
        parameter: 0,
        position: [325, 245, 600],
        direction: right.into(),
        data: [],
    };
    let id = world.spawn_skill_stationary(def, p, data, 0, true)?;
    world.start_emp_storm(id, 0)?;
    Ok(world)
}

/// 两个朝向逐帧检查下落、地面攻击、场的实际碰撞帧、十六轮放电、爆炸和单独的感电对象寿命。
#[test]
fn at_spitfire_emp_lifecycle() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut phases = Vec::new();
    for (right, field) in [(false, 1600u16), (true, 2100u16)] {
        let mut w = spawn(&a, right, field)?;
        let mut particles = crate::particle_scene::ParticleScene::default();
        // EmpStormExp.ptl 的高度区间跨过地面，落地立即消失。只在回放固定时钟，
        // 保留 92B830 的原始初始种子与每次递推，确保首粒在地面上方。
        let random = crate::particle_scene::ParticleRandom {
            clock: || 0,
            ..Default::default()
        };
        particles.configure(Default::default(), &random);
        let mut state = Vec::new();
        let mut found = [false; 4];
        let mut ptl = false;
        let mut debris = false;
        let mut states = Vec::new();
        for t in (0..=13000).step_by(20) {
            w.advance(t, [0; 3], true)?;
            particles.advance(&a, &mut w, t)?;
            ptl |= !particles.particles.is_empty();
            debris |= w.emp_bomb_tails().next().is_some();
            for o in &w.instances {
                let i = o.definition.index as usize - 22278;
                assert_eq!(o.motion.right, right);
                assert_eq!(
                    o.attack.as_ref().unwrap().damage,
                    [113., 223., 449., 337.][i]
                );
                if i == 0 {
                    if state.last() != o.received_state.as_ref() {
                        state.push(o.received_state.unwrap());
                        states.push(t);
                    }
                    let (_, limit, interval, duration) = o.emp_lightning().unwrap();
                    assert_eq!((limit, interval, duration), (17, 133, 6123));
                    if o.received_state == Some(2) {
                        assert!(o.attack_boxes().is_empty());
                    }
                    if o.received_state == Some(3) && !o.attack_boxes().is_empty() {
                        assert!(
                            o.attached
                                .iter()
                                .any(|a| a.layer == 24 && a.clock.flip_type == Some(3))
                        );
                        assert!(
                            o.attached
                                .iter()
                                .any(|a| a.layer == 40 && a.clock.flip_type == Some(1))
                        );
                        found[i] = true;
                    }
                    if o.received_state == Some(5) {
                        assert_eq!(o.additional.emp.as_ref().unwrap().discharge.count(), 16);
                    }
                } else if i == 1 {
                    assert!(o.attack_enabled && o.attack_boxes().is_empty());
                    if t == 0 {
                        assert!(o.emp_lightning_hit());
                    }
                    found[i] = true;
                } else {
                    assert_eq!(o.position(), [325, 245, 0]);
                    if i == 3 && !found[i] {
                        assert_eq!(
                            o.attached
                                .iter()
                                .filter(|l| l.clock.flip_type == Some(1))
                                .count(),
                            3
                        );
                    }
                    found[i] |= !o.attack_boxes().is_empty();
                }
            }
            if t == 12240 {
                assert_eq!(w.instances.len(), 1);
            }
        }
        assert_eq!(state, [2, 3, 4, 5]);
        assert_eq!(found, [true; 4]);
        assert!(ptl && debris, "PTL {ptl}, debris {debris}");
        assert!(
            w.instances.len() == 1
                && w.instances[0].emp_lightning_hit()
                && w.effects.is_empty()
                && particles.particles.is_empty()
                && w.emp_bomb_tails().next().is_none()
        );
        phases.push(states);
    }
    assert_eq!(phases[0][1], phases[1][1]);
    assert_eq!(phases[1][2] - phases[0][2], 500);
    assert_eq!(phases[1][3] - phases[0][3], 500);
    Ok(())
}

/// 用另一物件表重放每条 15、05、17。编号重分配、错误席位、损坏的子数据和重复包不获得第二次资格。
#[test]
fn at_spitfire_emp_peer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for seat in [0, 1, 3] {
        let mut w = spawn(&a, seat != 0, 1600)?;
        let mut copy = ObjectWorld::default();
        copy.install_scene(OWNER, true, [].into());
        w.summon_ids.extend(w.instances.iter().map(|o| o.id as u16));
        let mut births = Vec::new();
        let mut states = Vec::new();
        let mut ends = Vec::new();
        for t in (0..=13000).step_by(20) {
            let mut out = Vec::new();
            w.advance(t, [0; 3], true)?;
            copy.advance(t, [0; 3], true)?;
            w.publish_creations(seat, &mut out)?;
            w.publish_removals(&mut out)?;
            for m in out {
                match m.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let (p, data) = StationaryObjectPacket::decode_stationary_data(&m.body)?;
                        births.push(p.index);
                        if p.index == 22280 {
                            assert_eq!(states, [3]);
                        }
                        if p.index == 22281 {
                            assert_eq!(states, [3, 4]);
                        }
                        if p.index == 22278 {
                            let id = copy.spawn_skill_stationary(
                                w.instances[0].definition.clone(),
                                p,
                                data.to_vec(),
                                t,
                                false,
                            )?;
                            copy.start_emp_storm(id, t)?;
                        } else {
                            assert!(!copy.receive_emp_child(&m.body, 2, t)?);
                            let mut bad = p.clone();
                            bad.parameter += 1;
                            assert!(!copy.receive_emp_child(
                                &bad.message_with_additional_data(data).body,
                                seat,
                                t
                            )?);
                            assert!(copy.receive_emp_child(&m.body, seat, t)?);
                            assert!(!copy.receive_emp_child(&m.body, seat, t)?);
                            if p.index == 22279 {
                                assert!(data.is_empty());
                                assert_eq!(p.owner, w.instances[0].peer_id);
                                assert_eq!(w.instances[0].emp_lightning().unwrap().0, p.identity);
                                assert_eq!(
                                    copy.instances[0].emp_lightning(),
                                    w.instances[0].emp_lightning()
                                );
                            }
                        }
                    }
                    SET_STATE => {
                        let p = SetStatePacket::decode_body(&m.body)?;
                        states.push(p.state);
                        assert!(copy.instances[0].accepts_emp_state(p.state));
                        copy.receive_object_state(&p, t)?;
                        assert!(!copy.instances[0].accepts_emp_state(p.state));
                    }
                    DESTROY_OBJECT => {
                        let p = DestroyObjectPacket::decode_body(&m.body)?;
                        copy.receive_destroy(p.0)?;
                        ends.push(p.0);
                    }
                    _ => panic!("unexpected EMP message"),
                }
            }
            assert!(copy.take_messages().is_empty());
        }
        assert_eq!(births, [22278, 22279, 22280, 22281]);
        assert_eq!(states, [3, 4, 5]);
        assert_eq!(ends.len(), 3);
        for world in [&mut copy, &mut w] {
            world.advance(70000, [0; 3], true)?;
            assert_eq!(world.instances.len(), 1);
            let o = &world.instances[0];
            assert!(o.emp_lightning_hit() && o.additional.emp_timer.is_none());
            assert_eq!(o.master, Some(Key::Character(OWNER)));
            world.reset_for_room();
            assert!(world.instances.is_empty() && world.take_messages().is_empty());
        }
    }
    Ok(())
}

/// 持续声组在场内消失、换房均退出，失效后不得再产生附加子物件。
#[test]
fn at_spitfire_emp_room() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut w = spawn(&a, true, 2000)?;
    w.advance(1200, [0; 3], true)?;
    assert_eq!(w.instances[0].received_state, Some(3));
    w.reset_for_room();
    assert!(w.instances.is_empty() && w.effects.is_empty() && w.emp_debris.is_empty());
    assert!(
        w.outputs
            .iter()
            .any(|o| matches!(o.3, Command::MotionSound(10000, None)))
    );
    w.advance(9000, [0; 3], true)?;
    assert!(w.instances.is_empty() && w.take_messages().is_empty());
    Ok(())
}

/// 665C70 取目标半高和身份，22279 的创建参数不被 22278 的落点覆盖。额外测试 665BB0 的可选分支。
#[test]
fn at_spitfire_emp_hit_and_optional_timer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut w = spawn(&a, false, 2000)?;
    let o = &mut w.instances[1];
    assert!(o.emp_lightning_hit() && o.additional.emp_timer.is_none());
    o.contact_effect(
        crate::collision::CollisionBox {
            origin: [1.; 3],
            size: [5.; 3],
        },
        ContactTarget {
            position: [427, 244, 13],
            height: 121,
            identity: Some([2, 3]),
        },
        20,
    )?;
    assert_eq!(o.contact_effects.len(), 1);
    let effect = &o.contact_effects[0];
    assert_eq!(effect.position, [427, 245, 73]);
    assert!(matches!(
        effect.reference,
        Some(GraphicReference {
            object: GraphicObject::Network([2, 3]),
            before: false
        })
    ));
    assert!(!effect.right);
    o.apply_creation_data(&40000u16.to_le_bytes())?;
    let timer = o.additional.emp_timer.as_mut().unwrap();
    assert!(!timer.isOnEvent(0));
    assert!(!timer.isOnEvent(39999));
    assert!(timer.isOnEvent(40000));
    assert!(!timer.isOnEvent(40001));
    Ok(())
}

/// 故意让第一帧跨越落地，丢弃 22279，再对照 05 和 15 的先后顺序。另一子物件不依赖丢失的编号。
#[test]
fn at_spitfire_emp_delayed_publication() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut w = spawn(&a, true, 1700)?;
    let mut copy = ObjectWorld::default();
    copy.install_scene(OWNER, true, [].into());
    w.advance(1200, [0; 3], true)?;
    let mut wire = Vec::new();
    w.publish_creations(2, &mut wire)?;
    assert_eq!(
        wire.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [
            CREATE_PASSIVE_OBJECT,
            CREATE_PASSIVE_OBJECT,
            SET_STATE,
            CREATE_PASSIVE_OBJECT
        ]
    );
    let (p, data) = StationaryObjectPacket::decode_stationary_data(&wire[0].body)?;
    let id = copy.spawn_skill_stationary(
        w.instances[0].definition.clone(),
        p,
        data.to_vec(),
        1200,
        false,
    )?;
    copy.start_emp_storm(id, 1200)?;
    assert!(!copy.receive_emp_child(&wire[3].body, 2, 1200)?);
    copy.receive_object_state(&SetStatePacket::decode_body(&wire[2].body)?, 1200)?;
    assert!(copy.receive_emp_child(&wire[3].body, 2, 1200)?);
    assert!(!copy.receive_emp_child(&wire[1].body, 2, 1200)?);
    assert!(copy.instances[0].emp_lightning().is_none());
    assert_eq!(copy.instances[1].definition.index, 22280);
    assert_eq!(copy.instances[1].position(), [325, 245, 0]);
    copy.reset_for_room();
    assert!(!copy.receive_emp_child(&wire[3].body, 2, 1200)?);
    Ok(())
}
