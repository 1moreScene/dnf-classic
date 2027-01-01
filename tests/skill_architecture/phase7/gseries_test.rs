use super::*;

/// 同一发在首次发布前收集或仍挂主件时都必须先交付 05h，第二次发布不补发子弹。
#[test]
fn shot_and_parent_order() -> Result<()> {
    let a = archive()?;
    for (job, seat) in [(2, 0), (5, 1)] {
        for collect in [false, true] {
            let mut p = player(&a, job, false)?;
            let mut q = player(&a, job, true)?;
            for who in [&mut p, &mut q] {
                cast(who, 79)?;
            }
            assert_eq!(relay(&mut p, &mut q, seat, 0)?, [22247]);
            for now in [300, 301] {
                for who in [&mut p, &mut q] {
                    tick(who, now)?;
                }
            }
            if collect {
                p.objects.collect_outputs();
            }
            let mut wire = vec![];
            assert!(p.objects.pending_creations());
            p.objects.publish_creations(seat, &mut wire)?;
            let count = wire.len();
            p.objects.publish_creations(seat, &mut wire)?;
            assert_eq!(wire.len(), count);
            let fire = wire
                .iter()
                .position(|m| {
                    m.opcode == SET_STATE
                        && SetStatePacket::decode_body(&m.body)
                            .is_ok_and(|s| s.state == 3 && s.arguments == [0])
                })
                .unwrap();
            let shot = wire
                .iter()
                .position(|m| m.opcode == CREATE_PASSIVE_OBJECT)
                .unwrap();
            assert!(fire < shot);
            let bullet = Bullet::decode_particle(&wire[shot].body)?;
            assert_eq!(bullet.index, 22248);
            assert!(!q.receive_gseries_moving(bullet.clone(), seat ^ 1, 301)?);
            let state = SetStatePacket::decode_body(&wire[fire].body)?;
            let map = crate::world::CNRDMap {
                original_gate_cells: Default::default(),
                tiles: vec![vec![[0; 14]; 45]; 60],
                extended_tiles: vec![],
                virtual_movable_area: vec![],
                passive_objects: vec![],
            };
            let mut bad = state.clone();
            bad.arguments.clear();
            assert!(!q.receive_object(ObjectMessage::State(bad), seat, &map, &mut None)?);
            assert!(q.receive_object(
                ObjectMessage::State(state.clone()),
                seat,
                &map,
                &mut None
            )?);
            assert!(!q.receive_object(ObjectMessage::State(state), seat, &map, &mut None)?);
            assert!(q.receive_gseries_moving(bullet.clone(), seat, 301)?);
            assert!(!q.receive_gseries_moving(bullet.clone(), seat, 301)?);
            q.leave_room_objects(302)?;
            let late = q.receive_gseries_moving(bullet, seat, 303)?;
            assert!(!late);
            for m in wire {
                println!("P7 G {job} {collect} {} {:?}", m.opcode, m.body);
            }
        }
    }
    Ok(())
}
