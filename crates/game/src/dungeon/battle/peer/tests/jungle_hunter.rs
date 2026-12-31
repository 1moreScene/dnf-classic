//! 3219 同时放置夜叉、艾力斯及波动猎手伽雷斯。用原房间的碰撞、攻击表和身份回放。
use super::*;

/// 由实际入场时钟、选敌和攻击表触发。角色保持中距离，不指定目标、概率、状态和攻击槽。
#[test]
fn jungle_hunter_ai() -> Result<()> {
    for (row, expected) in [(0, 4), (2, 4), (3, 2)] {
        let (pvf, room, mut host, _) = placement_fixture(3219, row, 31)?;
        host.install_control(11, None, 0);
        let [x, y, _] = host.monsters[0].position();
        let mut local = actor(&pvf, 11, [x - 170, y, 0])?;
        local.runtime.hit_enabled = false;
        let mut offset = -170;
        let mut chosen = None;
        let mut pursuing = false;
        for now in (0..60000).step_by(20) {
            let [x, y, _] = host.monsters[0].position();
            if x < 260 {
                offset = 170;
            }
            if x > room.collision.columns() as i32 * 16 - 260 {
                offset = -170;
            }
            local.runtime.physics.axes[0].position = (x + offset) as f32;
            local.runtime.physics.axes[1].position = y as f32;
            local.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[])?;
            let m = &host.monsters[0];
            pursuing |= m.native_ai_mode.mode == 5;
            if let State::Attack(i) = m.state {
                chosen = Some(m.data.skills[i].index);
                assert!(!m.rolling_hunter());
                if expected == 4 && !local.particles.particles.is_empty()
                    || expected == 2
                        && m.objects
                            .instances
                            .iter()
                            .any(|o| o.definition.index == 30003)
                {
                    break;
                }
            }
        }
        let m = &host.monsters[0];
        assert!(pursuing, "{}", m.info.monster_index);
        assert_eq!(chosen, Some(expected), "{}", m.info.monster_index);
        if expected == 4 {
            assert!(!local.particles.particles.is_empty());
        } else {
            assert!(
                m.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 30003)
            );
        }
    }
    Ok(())
}

/// 81C620 按 X 轴严格比较。81C8E0 两列各自修改移动倍率和第四槽，另一列变动不应叠加。
#[test]
fn jungle_hunter_conditions() -> Result<()> {
    for (row, id) in [(0, 200), (2, 50095), (3, 201)] {
        let (pvf, room, mut host, group) = placement_fixture(3219, row, 31)?;
        host.install_control(11, Some(group), 0);
        let m = &mut host.monsters[0];
        assert_eq!(m.info.monster_index, id);
        assert_eq!(m.targeting.elements[2], id == 201);
        assert_eq!(m.targeting.primary[1], i32::from(id != 201));
        assert!(m.apply_condition([0, 2]));
        assert_eq!(m.native_multipliers[&11], 1.5);
        if id != 201 {
            assert_eq!(m.condition_chance(4, 15.), 30.);
        }
        assert!(m.apply_condition([0, 0]));
        assert_eq!(m.native_multipliers[&11], 1.5);
        assert_eq!(m.condition_warlike, 50);
        if id != 201 {
            assert_eq!(m.condition_chance(4, 15.), 15.);
        }
        assert!(m.apply_condition([2, 0]));
        assert_eq!(m.native_multipliers.get(&11).copied().unwrap_or(1.), 1.);
        m.set_master(Some(11), 0);
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.right = true;
        let [x, y, _] = m.position();
        let mut local = actor(&pvf, 11, [x + 150, y, 0])?;
        local.runtime.hit_enabled = false;
        if id == 201 {
            let slot = m.data.attack_slot(1).unwrap();
            for (now, distance) in [(1, 150), (2, 149), (3, -150), (4, -149)] {
                local.runtime.physics.axes[0].position = (x + distance) as f32;
                host.update(&mut local, &room.collision, now, &[])?;
                assert_eq!(
                    matches!(host.monsters[0].attack_timers[slot], AttackTimer::Ready),
                    distance.abs() < 150
                );
            }
            continue;
        }
        m.probe_attack(4, 0)?;
        host.update(&mut local, &room.collision, 29, &[])?;
        assert!(local.particles.particles.is_empty());
        for now in (30..301).step_by(10) {
            host.update(&mut local, &room.collision, now, &[])?;
        }
        assert!(!local.particles.particles.is_empty());
        assert!(
            local
                .particles
                .particles
                .iter()
                .all(|o| o.motion.spawn.position == [(x + 65) as f32, y as f32, 60.])
        );
    }
    Ok(())
}

/// 05 先于 1D，1D 的种子只有一个 DWORD。两席只各创建一个 30003，右偏 80 左偏 70。
#[test]
fn jungle_hunter_spit_peer() -> Result<()> {
    for command in [0xe, 0xf] {
        let packet = MonsterMessagePacket::with_seed([0x211, 10000], 11, command, 0x89abcdef)?;
        let body = packet.message()?.body;
        assert_eq!(&body[8..], &0x89abcdef_u32.to_le_bytes());
        assert_eq!(
            MonsterMessagePacket::decode_body(&body)?.seed(),
            Some(0x89abcdef)
        );
    }
    let (_, _, master, _) = placement_fixture(3423, 4, 34)?;
    let m = &master.monsters[0];
    assert!(get_up::hunter_master(m.info.monster_index));
    for slot in [2, 3] {
        let projectile = &m.data.skills[m.data.attack_slot(slot).unwrap()].throws[0].object;
        let a = projectile.definition.attack.as_ref().unwrap();
        assert_eq!(
            (
                a.damage_bonus,
                a.active_status[0].duration,
                a.active_status[1].duration
            ),
            (20, 10000, 20000)
        );
    }
    for right in [false, true] {
        let (pvf, room, mut host, group) = placement_fixture(3219, 3, 31)?;
        let (_, _, mut peer, _) = placement_fixture(3219, 3, 31)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let [x, y, z] = host.monsters[0].position();
        let mut local = actor(&pvf, 11, [x + if right { 200 } else { -200 }, y, 0])?;
        let mut other = actor(&pvf, 22, [x + 250, y, 0])?;
        local.runtime.hit_enabled = false;
        other.runtime.hit_enabled = false;
        for battle in [&mut host, &mut peer] {
            let m = &mut battle.monsters[0];
            m.set_master(Some(11), 0);
            m.control.target = Some(crate::action::Key::Character([0x111, 11]));
            m.right = right;
        }
        host.monsters[0].probe_attack(2, 0)?;
        let (mut commands, mut shots) = (0, 0);
        for now in (0..5000).step_by(10) {
            local.runtime.resources.now_ms = now;
            other.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[&other])?;
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in transfer(0, out)? {
                match msg.opcode {
                    MOTION | SET_STATE => {
                        let Some(msg) =
                            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        else {
                            continue;
                        };
                        if msg.identity() == host.monsters[0].identity() {
                            assert!(peer.receive_object(11, msg, &room.collision)?);
                        }
                    }
                    MONSTER_MESSAGE => {
                        let p = MonsterMessagePacket::decode_body(&msg.body)?;
                        assert_eq!((p.command, msg.body.len()), (0xe, 12));
                        assert!(!peer.receive_monster_message(
                            22,
                            &p,
                            &room.collision,
                            &mut other,
                            now
                        )?);
                        assert!(peer.receive_monster_message(
                            11,
                            &p,
                            &room.collision,
                            &mut other,
                            now
                        )?);
                        assert!(!peer.receive_monster_message(
                            11,
                            &p,
                            &room.collision,
                            &mut other,
                            now
                        )?);
                        commands += 1;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let mut p =
                            PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                        assert_eq!(
                            (p.index, p.motion.gravity, p.motion.life),
                            (30003, 600, 5000)
                        );
                        assert_eq!(
                            p.motion.position,
                            [x + if right { 80 } else { -70 }, y, z + 50]
                        );
                        assert_eq!(host.monsters[0].animation.frame, Some(6));
                        assert!(
                            host.monsters[0]
                                .attached
                                .iter()
                                .any(|(a, _)| a.layer == 1000)
                        );
                        p.motion.position[0] += 1;
                        assert!(!peer.receive_native_throw(11, &p, &room.collision, now)?);
                        p.motion.position[0] -= 1;
                        assert!(peer.receive_native_throw(11, &p, &room.collision, now)?);
                        assert!(!peer.receive_native_throw(11, &p, &room.collision, now)?);
                        let o = peer.monsters[0].objects.instances.last().unwrap();
                        assert!(!o.isMyControlObject());
                        let a = o.attack.as_ref().unwrap();
                        assert_eq!(
                            (
                                a.damage_bonus,
                                a.active_status[0].duration,
                                a.active_status[1].duration
                            ),
                            (10, 5000, 0)
                        );
                        shots += 1;
                    }
                    _ => {}
                }
            }
            peer.update(&mut other, &room.collision, now, &[&local])?;
            if !matches!(host.monsters[0].state, State::Attack(_)) {
                break;
            }
        }
        assert_eq!((commands, shots), (1, 1));
    }
    Ok(())
}

/// 13 的 STUCK 同样走 +274。冷却边界分别使用新弹体，完整经过控制端起跳、换 ATK 与预警接收。
#[test]
fn jungle_hunter_rolling_counter() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(3219, 2, 31)?;
    let (_, _, mut peer, _) = placement_fixture(3219, 2, 31)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x - 100, y, 0])?;
    let mut other = actor(&pvf, 22, [x + 100, y, 0])?;
    local.runtime.hit_enabled = false;
    other.runtime.hit_enabled = false;
    for battle in [&mut host, &mut peer] {
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.right = false;
    }
    let shot = Projectile::load(&pvf, 30075, "monster/goblin/particle/fastthrowstone.ptl")?;
    for now in [5000, 5001] {
        local.runtime.resources.now_ms = now;
        let m = &mut host.monsters[0];
        let o = shot.fire(
            &mut local.objects,
            now,
            [x, y, 25],
            true,
            shot.lifetime().unwrap(),
            [0, 0],
        )?;
        let id = [passive_network(0), now as u16];
        o.peer_id = Some(id);
        let p = crate::global::network::SendHitObjectPacket(
            &mut local,
            id,
            m.identity(),
            CollisionBox {
                origin: [x as f32, y as f32, 25.],
                size: [1.; 3],
            },
            true,
        );
        assert!(m.receive_attack(&mut local, &p, true, &host.rules, &mut host.effects, None)?);
        assert_eq!(m.rolling_hunter(), now > 5000);
    }
    let mut emitted = 0;
    let mut changes = vec![];
    let mut apex = 0;
    for now in (5001..8500).step_by(10) {
        local.runtime.resources.now_ms = now;
        other.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&other])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        let m = &host.monsters[0];
        for msg in transfer(0, out)? {
            match msg.opcode {
                MOTION | SET_STATE => {
                    let Some(msg) =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                    else {
                        continue;
                    };
                    if msg.identity() == m.identity() {
                        assert!(peer.receive_object(11, msg, &room.collision)?);
                    }
                }
                CREATE_PASSIVE_OBJECT => {
                    let mut p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    assert_eq!((p.index, p.parameter, p.position[2]), (48012, 1, 0));
                    assert_eq!(m.attack_motion.axes.unwrap()[0].velocity, -500.);
                    p.parameter = 0;
                    assert!(!peer.receive_laser(11, &p, &room.collision, now)?);
                    p.parameter = 1;
                    assert!(peer.receive_laser(11, &p, &room.collision, now)?);
                    assert!(!peer.receive_laser(11, &p, &room.collision, now)?);
                    assert!(
                        !peer.monsters[0]
                            .objects
                            .instances
                            .last()
                            .unwrap()
                            .isMyControlObject()
                    );
                    emitted += 1;
                }
                _ => {}
            }
        }
        peer.update(&mut other, &room.collision, now, &[&local])?;
        if !m.rolling_hunter() {
            break;
        }
        apex = apex.max(m.position()[2]);
        if let Some(extra) = m.attack_motion.extra
            && changes.last() != Some(&extra)
        {
            let slot = m.data.attack_slot(5).unwrap();
            let a = m.data.skills[slot]
                .active_attack(m.attack_body(), None, 0)
                .unwrap();
            assert_eq!((a.damage_bonus, a.push_aside), (10, 400));
            assert_eq!(m.position()[2] > 100, extra == 0);
            changes.push(extra);
        }
    }
    assert_eq!((emitted, changes), (1, vec![0, 1]));
    assert!((310..=321).contains(&apex), "{apex}");
    assert_eq!(host.monsters[0].position()[2], 0);
    Ok(())
}
