//! 3613 第 5 行 EX 多尼尔。按原 MOB 槽号回放攻击入口和双席创建消息。
use super::*;
use crate::global::animation::GetAnifRotateAngle;

/// 8365F0 只读 ETC 1 的当前帧。跨过 1 帧不补发，停留期间也不能重复发射。
#[test]
fn zepplin_cannon_latch() -> Result<()> {
    let (pvf, room, mut battle, _) = purgatory::fixture(3613, 5, 33)?;
    battle.install_control(11, None, 0);
    let mut player = actor(pvf, 11, [440, 230, 0])?;
    player.runtime.hit_enabled = false;
    let m = &mut battle.monsters[0];
    m.set_master(Some(11), 0);
    m.probe_attack(0, 0)?;
    assert_eq!(m.attached.len(), 4);
    let front = &m.data.extra_motion(1).unwrap().clip;
    let clock = &m
        .attached
        .iter()
        .find(|(a, _)| Arc::ptr_eq(&a.clock.clip, front))
        .unwrap()
        .0
        .clock;
    let cycle = clock.scaled_duration_ms();
    let first = clock.GetFrameStartTime(1);
    assert_eq!(clock.speed_percent, m.animation.speed_percent);
    for &(now, count) in &[
        (0, 0),
        (cycle + 2, 0),
        (cycle + first - 4, 0),
        (cycle + first + 2, 2),
        (2 * cycle - 5, 2),
        (2 * cycle + 2, 2),
        (2 * cycle + first + 2, 4),
    ] {
        battle.update(&mut player, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        assert_eq!(m.objects.instances.len(), count, "{now}");
        assert!(
            m.objects
                .instances
                .iter()
                .all(|o| o.definition.index == 30018)
        );
        if now == cycle + first + 2 {
            assert_eq!(m.animation.frame, Some(1));
            assert!(
                m.attached
                    .iter()
                    .filter(|(a, _)| a.path.contains("fireeffect"))
                    .all(|(a, _)| a.clock.frame == Some(0))
            );
        }
    }
    Ok(())
}

/// 836490 和 836540 的原始两组枪口、转角和三枚炸弹，逐发用相同房间和实际 04/05 验证 15h。
#[test]
fn zepplin_cannon_two_seats() -> Result<()> {
    for (slot, right) in [(0, false), (1, true), (2, false)] {
        let (pvf, room, mut host, group) = purgatory::fixture(3613, 5, 33)?;
        let (_, _, mut peer, _) = purgatory::fixture(3613, 5, 33)?;
        let map = &room.collision;
        let mut local = actor(pvf, 11, [480, 210, 0])?;
        let mut other = actor(pvf, 22, [540, 210, 0])?;
        local.runtime.hit_enabled = false;
        other.runtime.hit_enabled = false;
        for (b, seat) in [(&mut host, 11), (&mut peer, 22)] {
            b.install_control(seat, Some(group), 0);
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.control.target = Some(crate::action::Key::Character([0x111, 11]));
            m.right = right;
            assert_eq!((m.info.monster_index, m.position()[2]), (281, 170));
        }
        // 83629F 以 25 为分界，仅让槽一触发移动。
        local.runtime.damage.random.borrow_mut().seed = (0..)
            .find(|&seed| {
                let mut r = crate::random::SeededRandom { seed };
                r.next_value() % 100 == if slot == 1 { 24 } else { 25 }
            })
            .unwrap();
        host.monsters[0].probe_attack(slot, 0)?;
        let mut shots: usize = 0;
        let mut drifts = 0;
        for now in (0..4000).step_by(10) {
            local.runtime.resources.now_ms = now;
            other.runtime.resources.now_ms = now;
            host.update(&mut local, map, now, &[&other])?;
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            let m = &host.monsters[0];
            for msg in transfer(0, out)? {
                match msg.opcode {
                    MOTION | SET_STATE => {
                        let Some(event) =
                            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        else {
                            continue;
                        };
                        if event.identity() == m.identity() {
                            assert!(peer.receive_object_at(11, event, map, Some(now))?);
                        }
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        if peer.has_object(id) {
                            peer.receive_object_at(11, ObjectMessage::Destroy(id), map, Some(now))?;
                        }
                    }
                    MONSTER_MESSAGE => {
                        let p = MonsterMessagePacket::decode_body(&msg.body)?;
                        assert_eq!((p.command, msg.body.len()), (0x0e, 10));
                        assert!(msg.body[8..].iter().all(|b| *b < 2));
                        assert!(!peer.receive_monster_message(22, &p, map, &mut other, now)?);
                        assert!(peer.receive_monster_message(11, &p, map, &mut other, now)?);
                        assert!(!peer.receive_monster_message(11, &p, map, &mut other, now)?);
                        drifts += 1;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let mut p =
                            PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                        let [x, y, z] = m.position();
                        let sign = if right { 1 } else { -1 };
                        assert_eq!((p.motion.right, z), (right, 170));
                        if slot == 2 {
                            assert_eq!(p.index, 30019);
                            assert_eq!(p.motion.position, [x + sign * [55, 0, -55][shots], y, z]);
                        } else {
                            assert_eq!(p.index, 30018);
                            let n = (shots / 2) as i32;
                            let step = if slot == 0 { 0 } else { 10 - (n - 10).abs() };
                            assert_eq!(i32::from(p.motion.rotation[1]), -45 - 10 * step);
                            let [dx, dy, dz] = [[65, 10, -44], [72, -10, -37]][shots % 2];
                            assert_eq!(
                                p.motion.position,
                                [x + sign * (dx - 9 * step), y + dy, z + dz]
                            );
                            if n == 10 && slot == 1 {
                                assert_eq!(m.attached.len(), 4);
                                for (a, _) in &m.attached {
                                    assert!(
                                        (GetAnifRotateAngle(&a.clock) + 100_f32.to_radians()).abs()
                                            < 1e-5
                                    );
                                }
                            }
                        }
                        let r = &peer.monsters[0];
                        assert!(
                            !peer.has_object(p.identity),
                            "slot {slot}, shot {shots}, reused {:?}",
                            p.identity
                        );
                        assert_eq!(r.master(), Some(11));
                        assert_eq!(r.right, p.motion.right);
                        assert!(
                            matches!(r.state, State::Attack(_)),
                            "{slot} {shots} {:?}",
                            r.state
                        );
                        assert_eq!(r.thrown.iter().filter(|v| **v).count(), shots);
                        let t = &r.data.skills[r.data.attack_slot(slot).unwrap()].throws[shots];
                        let [x, y, z] = r.position();
                        let [dx, dy, dz] = t.offset;
                        assert_eq!(
                            p.motion,
                            t.object
                                .movement([x + sign * dx, y + dy, z + dz], r.right, t.yaw)?
                        );
                        p.motion.position[0] += 1;
                        assert!(!peer.receive_native_throw(11, &p, map, now)?);
                        p.motion.position[0] -= 1;
                        assert!(
                            peer.receive_native_throw(11, &p, map, now)?,
                            "slot {slot}, at {now}, shot {shots}, host {:?}, peer {:?}",
                            m.position(),
                            peer.monsters[0].position()
                        );
                        assert!(!peer.receive_native_throw(11, &p, map, now)?);
                        shots += 1;
                    }
                    _ => {}
                }
            }
            peer.update(&mut other, map, now, &[&local])?;
            if m.state == State::Waiting {
                assert_eq!(peer.monsters[0].state, State::Waiting);
                break;
            }
        }
        assert_eq!(shots, if slot == 2 { 3 } else { 42 });
        assert_eq!(drifts, usize::from(slot == 1));
        assert_eq!(host.monsters[0].state, State::Waiting);
    }
    Ok(())
}

/// 604FA0：弹体提前命中或落地消失都只创建一次。空中取朝向，落地保留爆炸和烟雾。
#[test]
fn zepplin_bullet_removal() -> Result<()> {
    let (_, _, mut battle, _) = purgatory::fixture(3613, 5, 33)?;
    let m = &mut battle.monsters[0];
    let row = &m.data.skills[m.data.attack_slot(0).unwrap()].throws[0];
    let world = &mut m.objects;
    for (i, right) in [true, false, true].into_iter().enumerate() {
        let o = row.object.fire(
            world,
            0,
            [300, 260, 120],
            right,
            row.life,
            [0, row.object.pitch()],
        )?;
        if i != 2 {
            o.destroy()?;
        }
    }
    world.advance(1, [300, 260, 170], true)?;
    assert_eq!(world.effects.len(), 2);
    for (effect, name) in world
        .effects
        .iter()
        .zip(["bulletsmoker.ani", "bulletsmokel.ani"])
    {
        assert!(effect.path.ends_with(name), "{}", effect.path);
        assert_eq!(effect.position, [300, 260, 120]);
        assert!(effect.independent);
    }
    world.advance(350, [300, 260, 170], true)?;
    assert!(world.instances.is_empty());
    let ground = world
        .effects
        .iter()
        .filter(|f| f.position[2] == 0)
        .collect::<Vec<_>>();
    assert_eq!(ground.len(), 2);
    assert!(ground[0].path.ends_with("bulletblast.ani"));
    assert!(ground[1].path.ends_with("bulletsmoke.ani"));
    assert_eq!(ground[0].position, ground[1].position);
    Ok(())
}

/// 在 Fire.ani 的前方范围内保持距离，由原攻击种类、控制席目标选择和移动时钟自然发动。
#[test]
fn zepplin_cannon_natural() -> Result<()> {
    let (pvf, room, mut battle, _) = purgatory::fixture(3613, 5, 33)?;
    battle.install_control(11, None, 0);
    let mut player = actor(pvf, 11, [520, 260, 0])?;
    player.runtime.hit_enabled = false;
    player.runtime.damage.random.borrow_mut().seed = 17;
    let mut observed = [false; 2];
    for now in (0..=120000).step_by(20) {
        let m = &battle.monsters[0];
        let [x, y, _] = m.position();
        player.runtime.physics.axes[0].position = (x + if x < 300 {
            210
        } else if x > 580 {
            -210
        } else if m.right {
            210
        } else {
            -210
        }) as f32;
        player.runtime.physics.axes[1].position = y as f32;
        player.runtime.resources.now_ms = now;
        battle.update(&mut player, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        if let State::Attack(i) = m.state {
            let slot = m.data.skills[i].index;
            assert!(slot < observed.len());
            if m.thrown.iter().any(|v| *v)
                && m.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 30018)
            {
                observed[slot] = true;
            }
            if observed == [true; 2] {
                break;
            }
        }
    }
    assert_eq!(observed, [true; 2]);
    Ok(())
}
