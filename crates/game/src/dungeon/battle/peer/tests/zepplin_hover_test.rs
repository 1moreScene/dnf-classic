//! 以原 MAP 行和 tests/test_zepplin_hover.py 的实测轴核对多尼尔悬浮与下压。
use super::*;

/// 对照 836080 的重力门限和 8360E0 的整数高度差；房间恢复后无需另一次切招。
#[test]
fn zepplin_gravity() -> Result<()> {
    let (_, _, mut battle, _) = purgatory::fixture(30015, 0, 50)?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 55007);
    assert_eq!(m.position(), [557, 173, 170]);
    for (z, bits, ms) in [(89.499, 0x43c93f02, 402), (89.5, 0x43c80000, 400)] {
        m.position[2] = z;
        m.enter_zepplin_hover()?;
        let axis = m.zepplin.as_ref().unwrap().vertical.unwrap();
        assert_eq!(
            (axis.velocity.to_bits(), axis.acceleration_remaining_ms),
            (bits, ms)
        );
        m.advance_zepplin_hover(ms)?;
        assert_eq!(m.position()[2], 170);
    }
    for (adjustment, target) in [(1, 170), (-1, 84), (-600, 60), (0, 170)] {
        battle.set_map_gravity(adjustment)?;
        let m = &mut battle.monsters[0];
        assert_eq!(m.zepplin_floating_height(), target);
        m.advance_zepplin_hover(1000)?;
        assert_eq!(m.position(), [557, 173, target]);
        assert!(m.zepplin.as_ref().unwrap().vertical.is_none());
    }
    Ok(())
}

/// 17 静止准备，18 下压，状态零回升。04 先检查动作再恢复剩余加速时间，不因切换走路重启。
#[test]
fn zepplin_motion_replica() -> Result<()> {
    for (map, row, level, id, bottom, bits, down_ms, up_ms) in [
        (30015, 0, 50, 55007, 1, 0xc47bbe71, 335, 581),
        (3613, 1, 33, 280, 1, 0xc47bbe71, 335, 581),
        (3613, 5, 33, 281, 30, 0xc46520f8, 305, 529),
    ] {
        let (pvf, room, mut host, group) = purgatory::fixture(map, row, level)?;
        let mut peer = Battle::load(pvf, purgatory::maps(), &room, false, 0)?;
        for (battle, seat) in [(&mut host, 11), (&mut peer, 22)] {
            battle.install_control(seat, Some(group.clone()), 0);
            let m = &mut battle.monsters[0];
            m.set_master(Some(11), 0);
            assert_eq!(m.info.monster_index, id);
            assert_eq!(m.position()[2], 170);
            m.switch(State::Custom(0), 0)?;
            m.advance_zepplin_hover(100)?;
            assert_eq!(m.position()[2], 170);
            assert!(m.zepplin.as_ref().unwrap().vertical.is_none());
        }
        let m = &mut host.monsters[0];
        m.switch(State::Custom(1), 100)?;
        let down = m.zepplin.as_ref().unwrap().vertical.unwrap();
        assert_eq!(down.velocity.to_bits(), bits);
        assert_eq!(
            (down.acceleration, down.acceleration_remaining_ms),
            (3000, down_ms)
        );
        m.advance_zepplin_hover(100)?;
        let mut packets = Vec::new();
        m.collect([0x111, 11], [0; 2], 200, &mut packets)?;
        let mut seen = vec![];
        for msg in transfer(0, packets)? {
            if !matches!(msg.opcode, MOTION | SET_STATE) {
                continue;
            }
            seen.push(msg.opcode);
            let event = ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                .context("缺少多尼尔运动基准")?;
            if let ObjectMessage::Motion(p) = event {
                assert_eq!(p.remaining[2], down_ms - 100);
                let mut invalid = p;
                invalid.position[2] = 171.;
                assert!(
                    peer.receive_object(11, ObjectMessage::Motion(invalid), &room.collision)
                        .is_err()
                );
            }
            assert!(peer.receive_object_at(11, event, &room.collision, Some(200))?);
        }
        assert_eq!(seen, [SET_STATE, MOTION]);
        let replica = &mut peer.monsters[0];
        // 同帧先收到了控制席 200 毫秒的校正，不能再把 100 至 200 毫秒重复积分。
        replica.last = Some(200);
        replica.advance_zepplin_hover(100)?;
        assert_eq!(replica.position(), m.position());
        assert_eq!(
            replica.zepplin.as_ref().unwrap().vertical,
            m.zepplin.as_ref().unwrap().vertical
        );
        replica.set_master(Some(22), 200);
        for mobile in [m, replica] {
            mobile.advance_zepplin_hover(down_ms - 100)?;
            assert_eq!(mobile.position()[2], bottom);
            assert!(mobile.zepplin.as_ref().unwrap().vertical.is_none());
            mobile.switch(State::Waiting, 2000)?;
            mobile.advance_zepplin_hover(100)?;
            assert!((bottom + 1..170).contains(&mobile.position()[2]));
            mobile.switch(State::Moving, 2100)?;
            let up = mobile.zepplin.as_ref().unwrap().vertical.unwrap();
            assert_eq!(
                (up.acceleration, up.acceleration_remaining_ms),
                (-1000, up_ms - 100)
            );
            mobile.advance_zepplin_hover(up_ms - 100)?;
            assert_eq!(mobile.position()[2], 170);
            assert!(mobile.zepplin.as_ref().unwrap().vertical.is_none());
        }
    }
    Ok(())
}
