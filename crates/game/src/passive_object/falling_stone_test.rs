//! 6CE3F0 的落地门和 6CE820 的淡出边界，逐项对照同版指令回放。
use super::*;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, passive_network,
};

/// 8854 由命中行为请求预警；两种火箭由高度门请求预警。仅有相同标签不能改变原接触路径。
#[test]
fn falling_stone_warning_event() -> Result<()> {
    let pvf = crate::test_archive()?;
    for index in [8854, 8171, 8493] {
        let definition = ObjectDefinition::load(&pvf, index)?;
        let program = definition.program_at(ActionTarget::Stand).unwrap();
        assert!(program.observes_attack_success());
        assert!(
            program
                .declarations()
                .any(|c| matches!(c, Command::Create(o) if o.warning_parameters.is_some()))
        );
        assert_eq!(program.creates_warning_on_hit(), index == 8854);
    }
    Ok(())
}

/// 以原版无运动参数的 15h 创建，实例运动完全由 CNFallingStone 初始化。
fn stone(definition: Arc<ObjectDefinition>, remote: bool, right: bool) -> Result<ObjectWorld> {
    let mut w = ObjectWorld::default();
    w.install_scene([0x111, 11], remote, Arc::from([]));
    w.create_stationary(
        definition,
        [321, 230, 450],
        right,
        0,
        0,
        (passive_network(0), Some(5)),
    )?;
    Ok(w)
}

/// 观察席先跨到 PTL 终点，仍需凭原父标识接收正确火花。检查位置、朝向、单次验收和两次 17h。
#[test]
fn falling_stone_spark_peer() -> Result<()> {
    let pvf = crate::test_archive()?;
    for index in [344, 8856, 30390] {
        let definition = Arc::new(ObjectDefinition::load(&pvf, index)?);
        for right in [false, true] {
            let mut host = stone(definition.clone(), false, right)?;
            let mut peer = stone(definition.clone(), true, right)?;
            host.advance(1449, [0; 3], true)?;
            let o = &host.instances[0];
            assert_eq!(o.position(), [321, 230, 31]);
            assert_eq!(o.object_layers()[0].layer, 100);
            assert!(o.particle.is_some() && !o.vanish_on_collision() && !o.bounded_by_map());
            assert!(o.attack.is_some() && !o.attack_boxes().is_empty());
            let parent = o.local_identity();
            assert!(host.take_messages().is_empty());
            host.advance(1450, [0; 3], true)?;
            let packets = host.take_messages();
            assert_eq!(
                packets.iter().map(|p| p.opcode).collect::<Vec<_>>(),
                [CREATE_PASSIVE_OBJECT, DESTROY_OBJECT]
            );
            let p = StationaryObjectPacket::<0>::decode_body(&packets[0].body)?;
            assert_eq!(p.owner, Some(parent));
            assert_eq!(
                (p.index, p.parameter, p.position),
                (30389, 0, [321, 230, 0])
            );
            assert_eq!(p.direction, right.into());
            assert_eq!(
                DestroyObjectPacket::decode_body(&packets[1].body)?.0,
                parent
            );
            assert!(
                host.outputs
                    .iter()
                    .any(|out| matches!(&out.3, Command::Sound(s) if s=="BRICK_BREAK"))
            );
            assert!(
                host.outputs
                    .iter()
                    .any(|out| matches!(out.3, Command::Shake([4, 500])))
            );
            peer.advance(1510, [0; 3], true)?;
            assert!(peer.take_messages().is_empty());
            for axis in 0..3 {
                let mut wrong = p.clone();
                wrong.position[axis] += 1;
                assert_ne!(
                    peer.receive_registered_child(&pvf, &wrong, 1510)?,
                    Some(true)
                );
            }
            assert_eq!(peer.receive_registered_child(&pvf, &p, 1510)?, Some(true));
            let mut replay = p.clone();
            replay.identity[1] += 1;
            assert_ne!(
                peer.receive_registered_child(&pvf, &replay, 1510)?,
                Some(true)
            );
            peer.receive_destroy(parent)?;
            for (w, start) in [(&mut host, 1450), (&mut peer, 1510)] {
                for (elapsed, alpha) in [(0, 255), (250, 127), (499, 0)] {
                    w.advance(start + elapsed, [0; 3], true)?;
                    assert_eq!(w.instances.len(), 1);
                    let spark = &w.instances[0];
                    assert_eq!(spark.local_identity(), p.identity);
                    assert_eq!(spark.layer_color(true), Some([255, 255, 255, alpha]));
                    assert_eq!(spark.layer_color(false), None);
                    assert_eq!(
                        spark
                            .object_layers()
                            .iter()
                            .map(|o| o.layer)
                            .collect::<Vec<_>>(),
                        [100, 200]
                    );
                    assert!(!spark.attack_boxes().is_empty() && spark.attack.is_some());
                }
                w.advance(start + 500, [0; 3], true)?;
            }
            assert!(host.instances.is_empty());
            let end = host.take_messages();
            assert_eq!(end.len(), 1);
            assert_eq!(
                DestroyObjectPacket::decode_body(&end[0].body)?.0,
                p.identity
            );
            assert!(
                !peer.instances[0].attack_enabled && peer.instances[0].damage_boxes().is_empty()
            );
            peer.receive_destroy(p.identity)?;
            peer.advance(2020, [0; 3], true)?;
            assert!(peer.instances.is_empty() && peer.take_messages().is_empty());
        }
    }
    Ok(())
}

/// 6CE3F3 先执行公共推进。短帧到 Z=0 仍可派生，越过地面的 [vanish] 先销毁，不能补发火花。
#[test]
fn falling_stone_long_frame() -> Result<()> {
    let pvf = crate::test_archive()?;
    let definition = Arc::new(ObjectDefinition::load(&pvf, 8856)?);
    for (time, spark) in [(1501, true), (1510, false), (3501, false)] {
        let mut world = stone(definition.clone(), false, true)?;
        world.advance(time, [0; 3], true)?;
        assert_eq!(world.instances.len(), usize::from(spark));
        let messages = world.take_messages();
        assert_eq!(messages.len(), 1 + usize::from(spark));
        assert_eq!(messages.last().unwrap().opcode, DESTROY_OBJECT);
        assert_eq!(
            world
                .outputs
                .iter()
                .any(|o| matches!(o.3, Command::Shake(_))),
            spark
        );
    }
    Ok(())
}
