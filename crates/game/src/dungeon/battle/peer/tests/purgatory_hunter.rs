//! 炼狱两张领主房。沿 MAP 登记位置、角色身份、物理轴与正式收发路径检查夜叉王。
use super::*;

/// 两席都以原领主身份重建当前摆放，不能使用单行夹具的普通怪标志。
fn master(room_id: u16, row: u8) -> Result<(&'static Archive, Room, Battle, Battle)> {
    let (pvf, mut room, _, group) = super::purgatory::fixture(room_id, row, 34)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    data.monsters[0].monster_type = 3;
    let maps = super::purgatory::maps();
    let mut host = Battle::load(pvf, maps, &room, false, 0)?;
    let mut guest = Battle::load(pvf, maps, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    guest.install_control(22, Some(group), 0);
    for battle in [&mut host, &mut guest] {
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, 202);
        m.set_master(Some(11), 0);
    }
    Ok((pvf, room, host, guest))
}

/// 站位始终保持在原槽 2、3 的共同范围内，选敌、选招和发射均由真实控制者完成。
#[test]
fn purgatory_hunter_ai() -> Result<()> {
    let (pvf, room, mut host, _) = master(3424, 3)?;
    let m = &mut host.monsters[0];
    assert_eq!(m.targeting.extrema, [1, 1, 0]);
    assert_eq!(m.targeting.primary[0], 2);
    assert!(matches!(m.attack_timers[3], AttackTimer::Ready));
    m.hp = m.max_hp() / 3;
    let mut local = actor(pvf, 11, m.position())?;
    local.runtime.hit_enabled = false;
    local.runtime.damage.random.borrow_mut().seed = 0;
    let mut chosen = vec![];
    let mut previous = None;
    for now in (0..120000).step_by(20) {
        let [x, y, _] = host.monsters[0].position();
        let offset = if x < 300 { 170 } else { -170 };
        local.runtime.physics.axes[0].position = (x + offset) as f32;
        local.runtime.physics.axes[1].position = y as f32;
        local.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[])?;
        let m = &host.monsters[0];
        let current = m.hunter_command();
        if previous != current
            && let Some(cmd) = current
        {
            chosen.push(cmd);
        }
        previous = current;
        if chosen.contains(&14)
            && chosen.contains(&15)
            && m.thrown.iter().any(|used| *used)
            && m.low_health_condition()
        {
            break;
        }
    }
    let m = &mut host.monsters[0];
    assert!(chosen.contains(&14) && chosen.contains(&15), "{chosen:?}");
    assert!(m.low_health_condition());
    assert_eq!(m.native_multipliers[&11], 1.5);
    assert_eq!(m.condition_warlike, 50);
    assert!(m.apply_condition([0, 1]));
    assert_eq!(m.native_multipliers[&11], 1.5);
    assert_eq!(m.condition_warlike, 0);
    assert!(m.apply_condition([2, 1]));
    assert!(matches!(
        m.attack_timers[3],
        AttackTimer::Disabled | AttackTimer::DisabledRunning(_)
    ));
    assert_eq!(m.native_multipliers.get(&11).copied().unwrap_or(1.), 1.);
    Ok(())
}

/// 槽一会直接转入状态六，不会在逐帧的状态八记录中出现。两种模板都从正常选敌跑到落地。
#[test]
fn purgatory_hunter_jump() -> Result<()> {
    for (map, row, level, impact) in [(3412, 0, 32, 30022), (3423, 4, 34, 30064)] {
        let (pvf, room, mut host) = if map == 3423 {
            let (pvf, room, host, _) = master(map, row)?;
            (pvf, room, host)
        } else {
            let (pvf, room, mut host, _) = super::purgatory::fixture(map, row, level)?;
            host.install_control(11, None, 0);
            (pvf, room, host)
        };
        let mut local = actor(pvf, 11, host.monsters[0].position())?;
        local.runtime.hit_enabled = false;
        local.runtime.damage.random.borrow_mut().seed = 17;
        let (mut prepared, mut airborne, mut landed) = (false, false, false);
        for now in (0..120000).step_by(20) {
            let [x, y, _] = host.monsters[0].position();
            local.runtime.physics.axes[0].position = (x + if x < 300 { 120 } else { -120 }) as f32;
            local.runtime.physics.axes[1].position = y as f32;
            local.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[])?;
            let m = &host.monsters[0];
            prepared |= m.hunter_attack_jump();
            airborne |= prepared && m.position()[2] > 0;
            if airborne && m.objects.instances.iter().any(|o| o.definition.index == impact) {
                landed = true;
                break;
            }
        }
        assert!(landed, "{map} prepared={prepared} airborne={airborne}");
    }
    Ok(())
}

/// 81D610 按原槽分派。区别普通状态八、嵌套跳攻与起身通知，验证缓存、描边和破碎。
#[test]
fn purgatory_hunter_armor() -> Result<()> {
    let (pvf, room, mut host, mut guest) = master(3423, 4)?;
    let m = &mut host.monsters[0];
    let other = &mut guest.monsters[0];
    let mut local = actor(pvf, 11, m.position())?;
    local.particles.quality = 0;
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    other.control.target = m.control.target;
    m.probe_attack(1, 1)?;
    let request = m.state_packet();
    assert_eq!((request.state, &request.arguments), (8, &vec![1]));
    assert!(other.receive(&room.collision, ObjectMessage::State(request))?);
    let sounds = other.native.sounds.len();
    other.sync.resuming = true;
    assert!(other.receive(&room.collision, ObjectMessage::State(m.state_packet()))?);
    assert_eq!(other.native.sounds.len(), sounds);
    for actor in [&mut *m, other] {
        assert!(matches!(actor.state, State::Jump(_)));
        assert!(actor.hunter_armor());
        assert_eq!(actor.attack_armor(), None);
        actor.switch(State::Waiting, 2)?;
        assert!(actor.hunter_armor());
        actor.probe_attack(2, 3)?;
        assert_eq!(actor.attack_armor(), Some(50));
        actor.switch(State::Waiting, 4)?;
        assert!(!actor.hunter_armor());
        actor.start_hunter_jump(5)?;
        assert!(!actor.hunter_armor());
    }
    m.sync_hunter_armor(&mut local, 6)?;
    assert_eq!(
        m.native
            .sounds
            .iter()
            .filter(|&&s| s == "SUPERARMOR")
            .count(),
        2
    );
    assert!(!local.particles.particles.is_empty());
    m.switch(State::Waiting, 7)?;
    m.probe_attack(3, 10)?;
    // SpitPoison2 的十四帧均有受击类型 1，主体的 200 毫秒入场覆盖附加的 150 毫秒脉冲。
    assert_eq!(m.animation.current_frame().unwrap().damage_type, Some(1));
    for (now, pulse, scale) in [
        (11, 0.5, 0.5),
        (86, 0.25, 0.3125),
        (161, 0., 0.125),
        (211, 0., 0.),
    ] {
        m.sync_hunter_armor(&mut local, now)?;
        m.update_armor(now);
        assert_eq!(m.hunter.as_ref().unwrap().armor_scale, pulse);
        assert_eq!(m.armor.unwrap().scale_delta, scale);
    }
    let (_, _, mut group, _) = super::purgatory::fixture(3423, 2, 32)?;
    let m = &mut group.monsters[0];
    m.probe_attack(0, 1)?;
    assert!(m.hunter_armor() && m.super_armor());
    assert_eq!(m.attack_armor(), None);
    m.probe_attack(4, 2)?;
    assert!(!m.hunter_armor());
    Ok(())
}

/// 两端先安装 05 再接收 04。左右、普通和低血条件均以相同攻击时钟和实际房间通行推进。
#[test]
fn purgatory_hunter_claw() -> Result<()> {
    let (pvf, room, mut host, mut guest) = master(3423, 4)?;
    let [x, y, z] = host.monsters[0].position();
    let mut local = actor(pvf, 11, [x + 180, y, 0])?;
    let remote = actor(pvf, 22, [x - 180, y, 0])?;
    local.runtime.hit_enabled = false;
    for (now, right, hp, velocity, accel, residual) in [
        (0, true, 2, 280.0000305175781, -560, -0.00011051073670387268),
        (
            600,
            false,
            0,
            -420.0000305175781,
            840,
            -0.00021951831877231598,
        ),
    ] {
        let m = &mut host.monsters[0];
        let origin = m.position();
        assert!(m.apply_condition([hp, 2]));
        m.right = right;
        m.probe_attack(0, now)?;
        assert_eq!(m.attack_motion.axes.unwrap()[0].velocity, velocity);
        let attack = m.data.skills[0].attack.as_ref().unwrap();
        assert_eq!(
            (attack.damage_bonus, attack.push_aside, attack.lift_up),
            (10, 400, 200)
        );
        assert_eq!(
            (
                attack.active_status[0].probability,
                attack.active_status[0].duration
            ),
            (30., 10000)
        );
        local.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if matches!(msg.opcode, MOTION | SET_STATE)
                && let Some(msg) =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
                && msg.identity() == host.monsters[0].identity()
            {
                assert!(guest.receive_object(11, msg, &room.collision)?);
            }
        }
        for b in [&host, &guest] {
            let m = &b.monsters[0];
            let [axis, other, _] = m.attack_motion.axes.context("缺少爪击位移")?;
            assert_eq!(
                (
                    axis.velocity,
                    axis.acceleration,
                    axis.acceleration_remaining_ms
                ),
                (velocity, accel, 500)
            );
            assert_eq!(other.velocity, 0.);
            assert_eq!(m.position(), origin);
        }
        for t in (now + 10..=now + 510).step_by(10) {
            local.runtime.resources.now_ms = t;
            host.update(&mut local, &room.collision, t, &[&remote])?;
        }
        let m = &host.monsters[0];
        // 520B50 逐帧写回单精度。500 毫秒后停止加速，仍留有原指令的舍入余量。
        let axis = m.attack_motion.axes.unwrap()[0];
        assert_eq!(
            (
                axis.velocity,
                axis.acceleration,
                axis.acceleration_remaining_ms
            ),
            (residual, 0, 0)
        );
        assert_eq!(
            m.position(),
            [origin[0] + if right { 70 } else { -105 }, y, z]
        );
    }
    Ok(())
}

/// 81C120 先发射再转身。跳过第八帧不补发，但经过第九帧后仍可发射第二、三枚。
#[test]
fn purgatory_hunter_spit() -> Result<()> {
    let (pvf, room, mut host, mut guest) = master(3424, 3)?;
    let [x, y, z] = host.monsters[0].position();
    let mut local = actor(pvf, 11, [x + 100, y, 0])?;
    let mut remote = actor(pvf, 22, [x - 200, y, 0])?;
    local.runtime.hit_enabled = false;
    remote.runtime.hit_enabled = false;
    for m in [&mut host.monsters[0], &mut guest.monsters[0]] {
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.right = false;
    }
    let mut now = 0;
    for (frames, expected) in [
        (
            &[8, 8, 9, 10, 11, 12][..],
            vec![(8, 0, false), (10, 45, true), (12, 320, false)],
        ),
        (&[9, 10, 11, 12], vec![(10, 45, true), (12, 320, false)]),
        (&[8, 10, 11, 12], vec![(8, 0, false)]),
        (&[8, 9, 11, 12], vec![(8, 0, false), (12, 320, false)]),
    ] {
        host.monsters[0].right = false;
        host.monsters[0].probe_attack(3, now)?;
        let mut shots = vec![];
        let mut commands = 0;
        for &frame in frames {
            now += 10;
            local.runtime.resources.now_ms = now;
            remote.runtime.resources.now_ms = now;
            // 目标极值相同时可重选另一席，两席一起越过夜叉王，独立验证发射与转身次序。
            let direction = if frame < 10 { 1 } else { -1 };
            local.runtime.physics.axes[0].position = (x + direction * 100) as f32;
            remote.runtime.physics.axes[0].position = (x + direction * 200) as f32;
            host.monsters[0].animation.seek_to_frame(frame, now)?;
            host.update(&mut local, &room.collision, now, &[&remote])?;
            let m = &host.monsters[0];
            assert_eq!(m.animation.frame, Some(frame as usize));
            assert_eq!(m.right, frame < 10);
            assert_eq!(
                m.attached.iter().filter(|(a, _)| a.layer == 1000).count(),
                usize::from(frames[0] == 8)
            );
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in transfer(0, out)? {
                match msg.opcode {
                    MOTION | SET_STATE => {
                        if let Some(msg) =
                            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
                            && msg.identity() == host.monsters[0].identity()
                        {
                            assert!(guest.receive_object(11, msg, &room.collision)?);
                        }
                    }
                    MONSTER_MESSAGE => {
                        let p = MonsterMessagePacket::decode_body(&msg.body)?;
                        assert_eq!((p.command, msg.body.len()), (0xf, 12));
                        assert!(guest.receive_monster_message(
                            11,
                            &p,
                            &room.collision,
                            &mut remote,
                            now
                        )?);
                        assert!(!guest.receive_monster_message(
                            11,
                            &p,
                            &room.collision,
                            &mut remote,
                            now
                        )?);
                        commands += 1;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let p =
                            PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                        assert_eq!(p.index, 30003);
                        assert_eq!(
                            p.motion.position,
                            [x + if p.motion.right { 80 } else { -70 }, y, z + 50]
                        );
                        shots.push((frame, p.motion.rotation[0], p.motion.right));
                        assert!(guest.receive_native_throw(11, &p, &room.collision, now)?);
                        assert!(!guest.receive_native_throw(11, &p, &room.collision, now)?);
                        let o = guest.monsters[0].objects.instances.last().unwrap();
                        assert!(!o.locally_controlled());
                        let attack = o.attack.as_ref().unwrap();
                        assert_eq!(
                            (
                                attack.damage_bonus,
                                attack.active_status[0].duration,
                                attack.active_status[1].duration
                            ),
                            (20, 10000, 20000)
                        );
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(shots, expected);
        assert_eq!(commands, 1);
    }
    Ok(())
}
