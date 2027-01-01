//! 三种多尼尔从 MAP 到自主选招、状态同步和注销的回归。
use super::*;
use crate::particle_scene::ParticleScene;

/// 从当前 PVF 枚举所有普通摆放记录，确保不同房间不会覆盖悬浮高度或改变平面坐标。
#[test]
fn zepplin_placements() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let mut rooms = std::collections::BTreeSet::new();
    let mut totals = [0; 3];
    for (&map, entry) in &maps.maps {
        for (index, mob) in entry.map.dungeon.monsters.iter().enumerate() {
            let Some(slot) = [280, 281, 55007].iter().position(|&id| id == mob.index) else {
                continue;
            };
            let (_, b, _) = placement_with_maps(
                pvf,
                maps,
                map,
                index.try_into()?,
                if slot == 2 { 50 } else { 33 },
            )?;
            let [x, y, _] = mob.position;
            assert_eq!(
                b.monsters[0].position(),
                [x, y, 170],
                "map {map} row {index}"
            );
            rooms.insert(map);
            totals[slot] += 1;
        }
    }
    assert_eq!(
        rooms,
        [3613, 3621, 3622, 3628, 3630, 3638, 3639, 3640, 30015].into()
    );
    assert_eq!(totals, [21, 4, 1]);
    Ok(())
}

/// 角色跟随至同一线，使用 5018D5 的真实控制时钟和原随机源，不直接切状态。
#[test]
fn zepplin_natural_press() -> Result<()> {
    for (map, row, level, id, bottom) in [
        (30015, 0, 50, 55007, 1),
        (3613, 1, 33, 280, 1),
        (3613, 5, 33, 281, 30),
    ] {
        let (pvf, room, mut b, _) = purgatory::fixture(map, row, level)?;
        b.install_control(11, None, 0);
        let mut a = actor(pvf, 11, b.monsters[0].position())?;
        a.runtime.attack_enabled = false;
        a.runtime.hit_enabled = false;
        a.runtime.damage.random.borrow_mut().seed = 17;
        let mut ready = None;
        let mut pressed = None;
        let mut low = None;
        let mut charge = false;
        let mut rise = None;
        let mut recovered = false;
        for now in (0..=120000).step_by(10) {
            let [x, y, _] = b.monsters[0].position();
            a.runtime.physics.axes[0].position = (x + if x > 500 { -30 } else { 30 }) as f32;
            a.runtime.physics.axes[1].position = y as f32;
            a.runtime.physics.axes[2].position = 0.;
            a.runtime.resources.now_ms = now;
            b.update(&mut a, &room.collision, now, &[])?;
            let m = &b.monsters[0];
            let [x, _, z] = m.position();
            match m.state {
                State::Custom(0) => {
                    ready.get_or_insert(now);
                    assert_eq!(z, 170);
                }
                State::Custom(1) => {
                    let start = *pressed.get_or_insert(now);
                    assert_eq!(start - ready.unwrap(), 480);
                    assert!((bottom..=170).contains(&z));
                    if crate::physics::round_coordinate(m.position[2]) == bottom {
                        if low.is_none() {
                            for layer in [-500, 500] {
                                assert_eq!(
                                    m.attached.iter().filter(|(a, _)| a.layer == layer).count(),
                                    1
                                );
                            }
                        }
                        let first = *low.get_or_insert(x);
                        if first != x {
                            assert!(id == 281 && now - start > 1500);
                            charge = true;
                        }
                    }
                }
                _ if low.is_some() => {
                    let end = *rise.get_or_insert(now);
                    let length = end - pressed.unwrap();
                    assert!(
                        length > 1500 && length <= if id == 281 { 2510 } else { 1510 },
                        "{id}: {length}"
                    );
                    if z == 170 {
                        recovered = true;
                        break;
                    }
                }
                _ => {}
            }
        }
        assert!(
            recovered,
            "{id} ready={ready:?} press={pressed:?} low={low:?} rise={rise:?} last={:?}",
            b.monsters[0].position()
        );
        assert_eq!(charge, id == 281);
    }
    Ok(())
}

/// 本体随下压接触一次，05h 的 19 先于回升的 04h，交接基准不能重新触发下压。
#[test]
fn zepplin_press_contact_and_return() -> Result<()> {
    let (pvf, room, mut b, group) = purgatory::fixture(30015, 0, 50)?;
    let mut peer = Battle::load(pvf, purgatory::maps(), &room, false, 0)?;
    peer.install_control(22, Some(group), 0);
    peer.monsters[0].set_master(Some(11), 0);
    b.install_control(11, None, 0);
    let [x, y, _] = b.monsters[0].position();
    let mut a = actor(pvf, 11, [x, y, 0])?;
    a.runtime.attack_enabled = false;
    a.runtime.damage.random.borrow_mut().seed = 17;
    let hp = a.runtime.hp.value;
    let mut damaged = None;
    let mut states = vec![];
    b.monsters[0].switch(State::Custom(0), 0)?;
    for now in (0..=3300).step_by(10) {
        a.update(now, &Default::default(), Some(&room.collision))?;
        b.update(&mut a, &room.collision, now, &[])?;
        let m = &mut b.monsters[0];
        if a.runtime.hp.value < hp {
            assert_eq!(
                *damaged.get_or_insert(a.runtime.hp.value),
                a.runtime.hp.value
            );
        }
        let mut out = Vec::new();
        m.collect([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if !matches!(msg.opcode, MOTION | SET_STATE) {
                continue;
            }
            let event =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?.unwrap();
            if let ObjectMessage::State(ref p) = event {
                states.push(p.state);
            }
            assert!(
                peer.receive_object_at(11, event, &room.collision, Some(now))?,
                "now {now} {states:?}"
            );
        }
        if states.contains(&19) && m.position()[2] == 170 {
            assert_eq!(peer.monsters[0].position()[2], 170);
            break;
        }
    }
    assert!(states.starts_with(&[17, 18, 19]), "{states:?}");
    assert!(damaged.is_some());
    assert_eq!(b.monsters[0].position()[2], 170);
    Ok(())
}

/// 只有 +168 确认移除后生成两类碎片，各自只生成一次。
#[test]
fn zepplin_removal() -> Result<()> {
    // 两份 PTL 的 [display effect rate] 都是 30、70、100，分别向零取整后相加。
    for (map, row, level, quality, count) in [
        (30015, 0, 50, 0, 3),
        (3613, 1, 33, 1, 7),
        (3613, 5, 33, 2, 12),
    ] {
        let (pvf, room, mut b, _) = purgatory::fixture(map, row, level)?;
        b.install_control(11, None, 0);
        let mut a = actor(pvf, 11, [350, 180, 0])?;
        let mut scene = ParticleScene::default();
        scene.set_effect_rate(quality);
        b.monsters[0].die()?;
        b.update(&mut a, &room.collision, 500, &[])?;
        b.resolve_monster_summons(pvf, &room.collision, &mut a, &mut scene, 500)?;
        scene.advance_instances(&mut a.objects, 500)?;
        assert!(scene.particles.is_empty());
        b.monsters[0].confirm_death()?;
        for now in [501, 502] {
            b.resolve_monster_summons(pvf, &room.collision, &mut a, &mut scene, now)?;
            scene.advance_instances(&mut a.objects, now)?;
            assert_eq!(scene.particles.len(), count);
        }
    }
    Ok(())
}

/// EX 触底后受控打断。换主基准保留下压，离开动作撤销冲击层，一秒后再恢复攻击开关。
#[test]
fn zepplin_interrupt() -> Result<()> {
    let (pvf, room, mut b, _) = purgatory::fixture(3613, 5, 33)?;
    b.install_control(11, None, 0);
    let mut a = actor(pvf, 11, [350, 180, 0])?;
    a.runtime.hit_enabled = false;
    let m = &mut b.monsters[0];
    m.switch(State::Custom(0), 0)?;
    assert!(
        m.attack_timers
            .iter()
            .all(|v| matches!(v, AttackTimer::Disabled))
    );
    for now in [0, 480, 820] {
        a.runtime.resources.now_ms = now;
        b.update(&mut a, &room.collision, now, &[])?;
    }
    let m = &mut b.monsters[0];
    assert_eq!(m.position()[2], 30);
    assert!(m.zepplin_pressing());
    let state = m.state_packet();
    m.set_master(Some(22), 820);
    assert!(m.receive_at(&room.collision, ObjectMessage::State(state), Some(830))?);
    assert_eq!(m.attack_motion.started, 480);
    assert_eq!(
        m.attached
            .iter()
            .filter(|(a, _)| a.layer.abs() == 500)
            .count(),
        2
    );
    m.switch(State::Held, 840)?;
    assert!(m.attached.iter().all(|(a, _)| a.layer.abs() != 500));
    m.switch(State::Waiting, 900)?;
    m.advance_zepplin_hover(529)?;
    assert_eq!(m.position()[2], 170);
    m.advance_native_notifications(1839)?;
    assert!(
        m.attack_timers
            .iter()
            .all(|v| matches!(v, AttackTimer::Disabled))
    );
    m.advance_native_notifications(1840)?;
    assert!(
        m.attack_timers
            .iter()
            .all(|v| matches!(v, AttackTimer::Ready))
    );
    Ok(())
}
