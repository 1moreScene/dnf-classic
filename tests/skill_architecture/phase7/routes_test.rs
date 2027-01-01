use super::*;
use crate::jobs::player::dispatch_profession_effect;

/// 旧版探针同一轮 05 和 PTL，通过新入口分别检查未识别、已识别但拒绝、成功和重放。
#[test]
fn movement_claims() -> Result<()> {
    let a = archive()?;
    for (job, seat) in [(2, 0), (5, 1)] {
        let mut p = player(&a, job, false)?;
        let mut q = player(&a, job, true)?;
        for v in [&mut p, &mut q] {
            cast(v, 79)?;
        }
        assert_eq!(relay(&mut p, &mut q, seat, 0)?, [22247]);
        for now in [300, 301] {
            for v in [&mut p, &mut q] {
                tick(v, now)?;
            }
        }
        let mut wire = vec![];
        p.objects.publish_creations(seat, &mut wire)?;
        let state = wire.iter().find(|v| v.opcode == SET_STATE).unwrap();
        let mut shot = Bullet::decode_particle(
            &wire
                .iter()
                .find(|v| v.opcode == CREATE_PASSIVE_OBJECT)
                .unwrap()
                .body,
        )?;
        let index = shot.index;
        let before = q.objects.instances.len();
        shot.index = u16::MAX;
        assert_eq!(q.receive_moving_skill(&shot, seat, 301)?, None);
        shot.index = index;
        assert_eq!(q.receive_moving_skill(&shot, seat ^ 1, 301)?, Some(false));
        assert_eq!(q.objects.instances.len(), before);
        let map = crate::world::CNRDMap {
            original_gate_cells: Default::default(),
            tiles: vec![vec![[0; 14]; 45]; 60],
            extended_tiles: vec![],
            virtual_movable_area: vec![],
            passive_objects: vec![],
        };
        assert!(q.receive_object(
            ObjectMessage::State(SetStatePacket::decode_body(&state.body)?),
            seat,
            &map,
            &mut None
        )?);
        let mut bad = shot.clone();
        bad.data.push(0);
        assert_eq!(q.receive_moving_skill(&bad, seat, 301)?, Some(false));
        assert_eq!(q.objects.instances.len(), before);
        assert_eq!(q.receive_moving_skill(&shot, seat, 301)?, Some(true));
        assert_eq!(q.receive_moving_skill(&shot, seat, 301)?, Some(false));
        assert_eq!(q.objects.instances.len(), before + 1);
        q.leave_room_objects(302)?;
        assert_eq!(q.receive_moving_skill(&shot, seat, 303)?, Some(false));
        println!("P7 route {job} {seat} {index} {before}");
    }
    Ok(())
}

/// 708CAE、708B02 与 717A25 在完整身份上互斥。04 字节的 43 仍由人偶接收。
#[test]
fn identity_and_lengths() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let mut p = player(&a, job, true)?;
        let mut calls = 0;
        let bad = SkillEffectPacket {
            identity: OWNER,
            skill: 69,
            data: [1, 0],
        }
        .message();
        let result = dispatch_profession_effect(&bad.body, |id| {
            calls += 1;
            assert_eq!(id, OWNER);
            Some(&mut p)
        })?;
        assert_eq!(calls, 1);
        assert_eq!(result, if job == 2 { Some(false) } else { None });
        let lock = SkillEffectPacket {
            identity: TARGET,
            skill: 96,
            data: [0; 7],
        }
        .message();
        assert_eq!(
            dispatch_profession_effect(&lock.body, |id| {
                assert_eq!(id, TARGET);
                None
            })?,
            Some(false)
        );
        let other = SkillEffectPacket {
            identity: OWNER,
            skill: 43,
            data: [0; 4],
        }
        .message();
        assert_eq!(
            dispatch_profession_effect(&other.body, |_| Some(&mut p))?,
            None
        );
        let mut truncated = bad.body.clone();
        truncated.pop();
        assert_eq!(
            dispatch_profession_effect(&truncated, |_| panic!("短包不应选择受体"))?,
            None
        );
        println!("P7 effect {job} {calls} {result:?}");
    }
    Ok(())
}
