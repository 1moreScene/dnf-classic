//! 独立验证未出枪中断、已出枪过图和跨帧创建顺序。
use super::*;

/// 施放中被击倒、死亡或换房，不能继续给新角色动作追加画面或出枪事件。
#[test]
fn gunner_ranger_hawk_interrupt() -> Result<()> {
    let (a, _) = source()?;
    for id in [10, 26, 51] {
        for event in 0..3 {
            let mut p = actor(&a, 2, id, 1, false)?;
            if id == 26 {
                knockback(&mut p)?;
            }
            step(&mut p, 1, true, false, false)?;
            p.apply_local_notifications()?;
            let token = p.runtime.action.state;
            assert_eq!(
                token.native_code(),
                match id {
                    10 => 25,
                    26 => 40,
                    _ => 41,
                }
            );
            match event {
                0 => p.receive_state(&StateRequest {
                    state: CharacterState::Damage,
                    arguments: vec![4, 2, 0, 0, 0],
                    sent: true,
                    priority: 3,
                })?,
                1 => {
                    p.runtime.hp.dead = true;
                    p.runtime.hp.value = 0;
                    p.receive_state(&StateRequest {
                        state: CharacterState::Dead,
                        arguments: vec![0],
                        sent: true,
                        priority: 3,
                    })?;
                }
                _ => {
                    p.leave_room_objects(11)?;
                    p.place_in_scene(111, 11, [450, 300])?;
                }
            }
            assert_ne!(p.runtime.action.state, token);
            step(&mut p, 191, false, false, false)?;
            assert!(p.runtime.pending_request().is_none_or(|q| q.state != token));
            assert!(
                p.objects
                    .instances
                    .iter()
                    .all(|o| o.definition.index != 22254)
            );
            assert!(
                p.effects
                    .animations
                    .iter()
                    .filter(|e| e.path.contains("/doublegunhawk/")
                        || e.path.contains("/countershoot/")
                        || e.path.ends_with("/bulletguard.ani"))
                    .all(|e| !e.attached)
            );
        }
    }
    Ok(())
}

/// 合并一次长帧时先收 15 再收站立 05，随后跨房间清除两个实例和接枪资格。
#[test]
fn gunner_ranger_hawk_room() -> Result<()> {
    let (a, map) = source()?;
    let mut p = actor(&a, 2, 51, 1, false)?;
    let mut eye = actor(&a, 2, 51, 1, true)?;
    for now in [1, 901] {
        step(&mut p, now, now == 1, false, false)?;
        eye.update(now, &Default::default(), None)?;
        let mut out = Vec::new();
        p.apply_notifications(Some(&mut out))?;
        p.objects.publish_creations(2, &mut out)?;
        for msg in out {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let creation = StationaryObjectPacket::<20>::decode_body(&msg.body)?;
                assert!(eye.receive_skill_object(creation, 2, now)?);
            } else if let Some(packet) = ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)? {
                assert!(eye.receive_object(packet, 2, &map, &mut None)?);
            }
        }
    }
    for v in [&mut p, &mut eye] {
        assert_eq!(
            v.objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 22254)
                .count(),
            2
        );
        assert_eq!(v.runtime.action.state, CharacterState::Standing);
        v.leave_room_objects(911)?;
        v.place_in_scene(122, 911, [410, 305])?;
        assert!(v.objects.instances.is_empty());
        assert!(
            v.receive_state(&StateRequest {
                state: double::state(),
                arguments: vec![1],
                priority: 3,
                sent: true
            })
            .is_err()
        );
    }
    Ok(())
}
