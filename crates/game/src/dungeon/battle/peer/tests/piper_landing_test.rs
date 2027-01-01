//! 从哈穆林实际摆放的皮特启动原槽 8，核对 30534 的承托、失去承托和落地。
use super::*;

/// 只保留 6416 摆放 2，按实际地下城读取等级基准、碰撞和怪物动作。
fn hameln() -> Result<(Room, Battle, PlayerCharacter)> {
    let (pvf, maps) = antberr_archive();
    let (room, _) = monster_audit::audit_room(pvf, maps, [51, 6416, 2, 1077, 53, 3], 0)?;
    let mut b = Battle::load(pvf, maps, &room, false, 0)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    m.switch(State::Waiting, 0)?;
    m.piper_cube(true, 0, || 0)?;
    let mut p = actor(pvf, 11, m.position())?;
    p.runtime.hit_enabled = false;
    Ok((room, b, p))
}

/// 按 61F120 受击计数走 620150 提前销毁，保留最后一帧承托。
fn break_tower(m: &mut Monster, now: i32) -> Result<()> {
    let tower = m
        .objects
        .instances
        .iter_mut()
        .find(|o| o.definition.index == 30534 && !o.dead)
        .context("缺少鼠塔")?;
    for _ in 0..tower.definition.document.int_data[7] {
        tower.damage_contact(None, 1, true, tower.position(), false, now)?;
    }
    assert!(!tower.dead);
    Ok(())
}

/// 比较 PTL 自然到期与提前击破。离塔后先经重力下落，不能长期保留图像顶边的高度。
#[test]
fn tower_release() -> Result<()> {
    for destroy in [false, true] {
        let (room, mut b, mut p) = hameln()?;
        let mut top = 0;
        let mut off = None;
        let mut falling = false;
        for now in (0..=36000).step_by(20) {
            p.runtime.resources.now_ms = now;
            b.update(&mut p, &room.collision, now, &[])?;
            let m = &mut b.monsters[0];
            let z = m.position()[2];
            if m.piper_tower() {
                top = top.max(z);
                if destroy && now == 2000 {
                    assert!(z > 0);
                    break_tower(m, now)?;
                }
            } else if top > 0 {
                let released = *off.get_or_insert(now);
                falling |= z > 0 && z < top;
                if now - released >= 2000 {
                    assert_eq!(z, 0, "击破 {destroy}，离塔时刻 {released}");
                    assert!(m.act_vertical.is_none());
                    assert_eq!(m.piper_damage(1), 1);
                    break;
                }
            }
        }
        assert!(falling, "缺少下落过程，最高 {top}，离塔 {off:?}");
        assert_eq!(off.context("鼠塔未销毁")? < 30000, destroy);
    }
    Ok(())
}

/// 04、05、15、17 经真实队列传送。副本不另建鼠塔，击破后接收下落与待机，换主不残留无敌。
#[test]
fn tower_replica() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut host, mut p) = hameln()?;
    let map = &room.collision;
    let mut guest = Battle::load(pvf, maps, &room, false, 0)?;
    let party = dnf_protocol::party::Party {
        id: 1,
        title: 0,
        capacity: 4,
        members: [Some(11), Some(22), None, None],
        leader: 0,
    };
    let mut q = actor(pvf, 22, host.monsters[0].position())?;
    q.runtime.hit_enabled = false;
    for (b, seat) in [(&mut host, 11), (&mut guest, 22)] {
        b.install_control(seat, Some(party.clone()), 0);
        b.monsters[0].set_master(Some(11), 0);
    }
    let mut seen = [false; 4];
    for now in (0..=4000).step_by(20) {
        p.runtime.resources.now_ms = now;
        q.runtime.resources.now_ms = now;
        host.update(&mut p, map, now, &[&q])?;
        let mut packets = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut packets)?;
        for msg in transfer(0, packets)? {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let tower = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                assert_eq!(tower.index, 30534);
                assert!(guest.receive_native_throw(11, &tower, map, now)?);
                assert!(!guest.receive_native_throw(11, &tower, map, now)?);
                seen[0] = true;
            } else if matches!(msg.opcode, MOTION | SET_STATE | DESTROY_OBJECT) {
                let event =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
                        .context("缺少鼠塔或皮特的同步基准")?;
                if let ObjectMessage::Motion(mut movement) = event
                    && movement.position[2] > 0.
                {
                    seen[1] = true;
                    seen[3] |= movement.velocity[2] < 0.;
                    movement.position[2] = f32::MAX;
                    assert!(
                        guest
                            .receive_object(11, ObjectMessage::Motion(movement), map)
                            .is_err()
                    );
                }
                assert!(guest.receive_object_at(11, event, map, Some(now))?);
                seen[2] |= msg.opcode == DESTROY_OBJECT;
            }
        }
        guest.update(&mut q, map, now, &[&p])?;
        assert_eq!(
            host.monsters[0].position()[2],
            guest.monsters[0].position()[2],
            "{now}"
        );
        if now == 2000 {
            assert!(guest.monsters[0].position()[2] > 0);
            assert_eq!(guest.monsters[0].piper_damage(1), 0);
            break_tower(&mut host.monsters[0], now)?;
        }
    }
    assert_eq!(seen, [true; 4]);
    guest.monsters[0].set_master(Some(22), 4000);
    for b in [&mut host, &mut guest] {
        let m = &mut b.monsters[0];
        assert!(!m.piper_tower());
        assert_eq!(m.position()[2], 0);
        assert!(m.act_vertical.is_none());
        assert_eq!(m.piper_damage(1), 1);
    }
    Ok(())
}

/// 塔顶死亡清除锁存，塔的后续更新不再给死亡主体写入高度或请求原槽 9。
#[test]
fn tower_owner_death() -> Result<()> {
    let (room, mut b, mut p) = hameln()?;
    for now in (0..=2000).step_by(20) {
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &room.collision, now, &[])?;
    }
    let m = &mut b.monsters[0];
    assert!(m.position()[2] > 0);
    m.assign_act_hp(0, 2000)?;
    assert_eq!(m.state, State::Down);
    m.piper_update(&mut p, &room.collision, b.summon_basis, true, 2020)?;
    m.piper_resume(&room.collision, b.summon_basis, true, 2020)?;
    assert_eq!(m.state, State::Down);
    assert!(m.act_vertical.is_none());
    assert_eq!(m.piper_damage(1), 1);
    Ok(())
}
