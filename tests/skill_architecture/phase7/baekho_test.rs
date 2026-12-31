use super::*;

/// 发射者和接收者的建立次序互换，分别检查转移、球体发布与错误席位。
#[test]
fn orb_after_request() -> Result<()> {
    let a = archive()?;
    for source in 0..2 {
        let mut p = player(&a, false)?;
        let mut q = player(&a, true)?;
        for (x, t) in [(800., 0), (1040., 1500)] {
            for who in [&mut p, &mut q] {
                who.runtime.physics.axes[0].position = x;
                cast(who, 70, t)?;
            }
            send(&mut p, &mut q, t)?;
        }
        for o in &mut p.objects.instances {
            o.request_priest_state(3, &[0], 2200)?;
            o.request_priest_state(5, &[], 2600)?;
        }
        send(&mut p, &mut q, 2600)?;
        for who in [&mut p, &mut q] {
            let mut nodes = who.objects.baekho_nodes(0).collect::<Vec<_>>();
            Node::order(&mut nodes);
            who.objects.connect_baekho(0, &nodes);
        }
        let target = p.objects.instances[1 - source].network_identity().unwrap();
        p.objects.instances[source].request_priest_state(6, &[field::packed(target)], 3000)?;
        p.objects.collect_outputs();
        p.objects.advance(3000, p.runtime.position(), true)?;
        let mut wire = vec![];
        p.objects.publish_creations(0, &mut wire)?;
        p.objects.publish_creations(0, &mut wire)?;
        assert_eq!(wire.len(), 3);
        q.runtime.resources.now_ms = 3000;
        for (i, m) in wire.iter().enumerate() {
            println!("P7 tiger {source} {} {:?}", m.opcode, m.body);
            if i < 2 {
                let state = SetStatePacket::decode_body(&m.body)?;
                assert_eq!(state.state, [6, 7][i]);
                assert!(!q.receive_object(
                    ObjectMessage::State(state.clone()),
                    1,
                    &empty_map(),
                    &mut None
                )?);
                assert!(q.receive_object(
                    ObjectMessage::State(state.clone()),
                    0,
                    &empty_map(),
                    &mut None
                )?);
                assert!(!q.receive_object(
                    ObjectMessage::State(state),
                    0,
                    &empty_map(),
                    &mut None
                )?);
            } else {
                assert_eq!(PassiveObjectHeader::decode(&m.body)?.index, 24021);
                assert!(!q.receive_baekho(&m.body, 1, 3000)?);
                assert!(q.receive_baekho(&m.body, 0, 3000)?);
                assert!(!q.receive_baekho(&m.body, 0, 3000)?);
            }
        }
    }
    Ok(())
}
