/// 双领主只有最后一击启动终幕。收到 127 后只清除本人控制的敌人，保留装饰和友方召唤物。
#[test]
fn last_boss_sweep() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    let mut local = actor(&pvf, 11, [500, 180, 0])?;
    let mut info = battle.monsters[0].info.clone();
    for (uid, kind, hostile) in [
        (10001, 3, true),
        (10002, 3, true),
        (10003, 0, false),
        (10004, 0, true),
    ] {
        info.monster_unique_id = uid;
        info.monster_type = kind;
        let m = Monster::spawn(
            battle.monsters[0].data.clone(),
            info.clone(),
            [500, 180, 0],
            hostile,
            0,
        )?;
        battle.monsters.push(m);
    }
    battle.install_control(11, Some(group), 0);
    let summon = battle.summon(&pvf, &room.collision, &mut local, native_summon()?, 0)?[0];
    battle.monsters[4].set_master(Some(22), 0);
    battle.monsters[1].confirm_death()?;
    battle.boss_checked(10001, false)?;
    assert!(battle.final_strike(0).is_none());
    assert!(battle.monsters[0].hp > 0);
    battle.monsters[2].last = Some(5);
    battle.monsters[2].contact = Some([504, 180, 38]);
    battle.monsters[2].confirm_death()?;
    assert_eq!(battle.final_strike(5), Some([504, 180, 38]));
    assert!(battle.boss_checked(10000, true).is_err());
    battle.boss_checked(10002, true)?;
    assert_eq!(battle.monsters[0].killer, Some(u16::MAX));
    assert_eq!(battle.monsters[0].hp, 0);
    assert!(!battle.open());
    for m in &battle.monsters[3..] {
        assert!(m.hp > 0);
    }
    assert_eq!(battle.monsters[5].identity(), summon);
    let deaths = battle.update(&mut local, &room.collision, 300, &[])?;
    assert_eq!(deaths.len(), 1);
    assert_eq!(deaths[0].1, u16::MAX);
    battle.boss_checked(10002, true)?;
    assert!(
        battle
            .update(&mut local, &room.collision, 320, &[])?
            .is_empty()
    );
    Ok(())
}

/// 非房主及已退出的控制者不能改写对象。已委派的怪物在换房主时保留归属。
#[test]
fn master_authority() -> Result<()> {
    let (_, room, mut battle, mut group) = fixture()?;
    group.members[2] = Some(33);
    battle.install_control(22, Some(group), 0);
    let map = &room.collision;
    let id = battle.monsters[0].identity();
    let assign = |actor| ObjectMessage::SetMaster { object: id, actor };
    assert!(!battle.receive_object(33, assign(33), map)?);
    assert!(!battle.receive_object(11, assign(44), map)?);
    assert!(!battle.receive_master(11, [id[0], id[1] + 1], 33));
    assert!(!battle.receive_master(11, [0x111, id[1]], 33));
    let full = battle.monsters[0].hp;
    let hp = |requested| {
        ObjectMessage::Hp(HpPacket {
            identity: id,
            requested,
            decrease: full - requested,
        })
    };
    assert!(battle.receive_object(11, hp(full - 1), map)?);
    battle.monsters[0].last = Some(32);
    battle.monsters[0].switch(State::Attack(0), 32)?;
    battle.monsters[0].consumed = true;
    assert!(battle.receive_object(11, assign(33), map)?);
    let resume = battle.monsters[0].state_packet();
    assert!(battle.receive_object(33, ObjectMessage::State(resume), map)?);
    assert!(battle.monsters[0].consumed);
    let repeat = battle.monsters[0].state_packet();
    assert!(battle.receive_object(33, ObjectMessage::State(repeat), map)?);
    assert!(!battle.monsters[0].consumed);
    assert!(!battle.receive_object(11, assign(33), map)?);
    assert!(!battle.receive_object(11, hp(0), map)?);
    let mut down = battle.monsters[0].state_packet();
    down.state = CharacterState::Dead.native_code() as u8;
    assert!(!battle.receive_object(11, ObjectMessage::State(down), map)?);
    assert_eq!(battle.monsters[0].hp, full - 1);
    assert_ne!(battle.monsters[0].state, State::Down);
    assert!(battle.receive_object(33, hp(full - 2), map)?);
    group.members[0] = None;
    group.leader = 1;
    assert!(battle.retain_control(Some(group)));
    assert_eq!(battle.monsters[0].master(), Some(33));
    assert!(!battle.receive_object(11, assign(22), map)?);
    assert!(battle.receive_object(33, hp(full - 3), map)?);
    group.members[2] = None;
    assert!(!battle.retain_control(Some(group)));
    assert_eq!(battle.monsters[0].master(), None);
    assert!(!battle.receive_object(33, hp(0), map)?);
    Ok(())
}

/// 13 产生击杀后同一批消息紧跟 06。保留致死时已确定的击杀者，只报告一次。
#[test]
fn death_at_transfer() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 22, [180, 60, 0])?;
    let id = battle.monsters[0].identity();
    assert!(battle.receive_master(11, id, 22));
    battle.monsters[0].hp = 0;
    battle.monsters[0].killer = Some(11);
    battle.monsters[0].switch(State::Down, 16)?;
    assert!(battle.receive_master(11, id, 11));
    assert!(
        battle
            .update(&mut local, &room.collision, 32, &[])?
            .is_empty()
    );
    let deaths = battle.update(&mut local, &room.collision, 266, &[])?;
    assert_eq!(deaths.len(), 1);
    assert_eq!((deaths[0].0.monster_unique_id, deaths[0].1), (id[1], 11));
    assert!(
        battle
            .update(&mut local, &room.collision, 282, &[])?
            .is_empty()
    );
    assert!(!battle.open());
    battle.monsters[0].confirm_death()?;
    assert!(!battle.receive_master(11, id, 22));
    assert!(battle.open());
    Ok(())
}

/// 原状态门、两秒检查周期、变更通知顺序与新控制者完整基准。
#[test]
fn master_timing() -> Result<()> {
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let p = battle.monsters[0].position();
    let local = actor(&pvf, 11, [p[0] + 100, p[1], 0])?;
    let remote = actor(&pvf, 22, p)?;
    let mut out = vec![];
    battle.distribute(&local, &[&remote], 1999);
    assert_eq!(battle.monsters[0].master(), Some(11));
    battle.monsters[0].state = State::Attack(0);
    battle.distribute(&local, &[&remote], 2000);
    assert_eq!(battle.monsters[0].master(), Some(11));
    battle.monsters[0].state = State::Waiting;
    // 模拟本帧选人前来自 13 的非致死扣血，不能被换主清空基准吞掉。
    battle.monsters[0].sync.hp = Some(battle.monsters[0].hp);
    battle.monsters[0].hp -= 1;
    battle.distribute(&local, &[&remote], 2000);
    assert_eq!(battle.monsters[0].master(), Some(22));
    battle.collect_peer([0x111, 11], [0; 2], 2000, &mut out)?;
    assert_eq!(
        out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [SET_HP, SET_MASTER]
    );
    let last = HpPacket::decode_body(&out[0].body)?;
    assert_eq!((last.requested, last.decrease), (battle.monsters[0].hp, 1));
    out.clear();
    battle.distribute(&local, &[], 3999);
    assert_eq!(battle.monsters[0].master(), Some(22));
    battle.distribute(&local, &[], 4000);
    battle.collect_peer([0x111, 11], [0; 2], 4000, &mut out)?;
    assert_eq!(
        out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [SET_MASTER, MOTION, SET_STATE, SET_HP]
    );
    out.clear();
    battle.distribute(&local, &[], 6000);
    battle.publish_masters(&mut out)?;
    assert!(out.is_empty());
    battle.distribute(&local, &[&remote], 6001);
    assert_eq!(battle.monsters[0].master(), Some(11));
    Ok(())
}

/// 丛林僵尸、饥饿僵尸、骨狱息和卡尔扎克共用 838A60，反弹和躺地都要跳过前段。
#[test]
fn zombie_reaction_sync() -> Result<()> {
    for (map, row, index) in [(2801, 0, 210), (2811, 0, 211), (2826, 3, 212), (2811, 4, 50001)] {
        check_reaction_sync(map, row, 18, index, &[0, 1, 2, 2, 3, 4])?;
    }
    Ok(())
}

/// 龙人、教徒和人偶师的反弹入口不同，尤其 7FC3C0 的 3、2 仍应按 4CCA45 前进一帧。
#[test]
fn dungeon_reaction_sync() -> Result<()> {
    check_reaction_sync(1601, 4, 18, 70, &[0, 1, 2, 2, 3, 4])?;
    check_reaction_sync(3001, 0, 28, 260, &[0, 1, 2, 1, 2, 3])?;
    check_reaction_sync(1802, 4, 20, 37, &[0, 1, 2, 3, 4, 4])
}

/// 控制端和接收端使用同一份地图，检查 05 到达时两端实际选中的阶段起始帧。
fn check_reaction_sync(map_index: u16, row: u8, level: u8, index: u16, frames: &[usize; 6]) -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(map_index, row, level)?;
    let (_, _, mut peer, _) = placement_fixture(map_index, row, level)?;
    assert_eq!(host.monsters[0].info.monster_index, index);
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [180, 60, 0])?;
    let mut remote = actor(&pvf, 22, [170, 60, 0])?;
    let map = &room.collision;
    let mut airborne = false;
    let mut states = vec![];
    let mut sequences = [Vec::new(), Vec::new()];
    for now in (0..=4000).step_by(16) {
        if now == 0 || now == 400 {
            let attack = AttackInfo {
                damage_reaction: if now == 0 { 1 } else { 2 },
                hit_scale: 1.,
                hit_attack_type: 0,
                hit_integer: 0,
                lift_up: 400,
                ..Default::default()
            };
            host.monsters[0].apply_damage(
                1,
                Some(22),
                &attack,
                MovementDirection::Left,
                0,
                now,
            )?;
        }
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if !matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                continue;
            }
            let packet =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                    .unwrap();
            if let ObjectMessage::State(p) = &packet {
                states.push(p.state);
                if p.state == 3 || p.state == 4 {
                    assert_eq!(p.arguments.len(), 5);
                }
            }
            assert!(peer.receive_object(11, packet, map)?);
            if msg.opcode == SET_STATE {
                assert_eq!(host.monsters[0].animation.frame, peer.monsters[0].animation.frame);
            }
        }
        let (a, b) = (&host.monsters[0], &peer.monsters[0]);
        assert_eq!(a.state, b.state, "{now}");
        assert_eq!(a.reaction.arguments, b.reaction.arguments);
        // 04 在本轮 update 后到达，接收端在下一轮按新速度选下降帧。
        for (m, sequence) in [a, b].into_iter().zip(&mut sequences) {
            if m.state == State::Damage {
                let sample = (m.reaction.arguments[1], m.animation.frame.unwrap());
                if sequence.last() != Some(&sample) {
                    sequence.push(sample);
                }
            }
        }
        assert_eq!(a.hp, b.hp);
        airborne |= b.position()[2] > 0;
        if now > 400 && matches!(a.state, State::Waiting | State::Moving) {
            assert_eq!(b.position()[2], 0);
            break;
        }
    }
    assert!(airborne);
    for sequence in sequences {
        let expected: Vec<_> = [0, 0, 0, 1, 1, 2].into_iter().zip(frames.iter().copied()).collect();
        assert_eq!(sequence, expected, "MOB {index}");
    }
    assert!(states.starts_with(&[3, 0, 4]), "{states:?}");
    assert!(states.ends_with(&[1, 0]), "{states:?}");
    Ok(())
}

/// 05、0C 沿同一死亡时钟驱动一次尸块。频道 38 无论早晚到达都不能重新显示主体或再次发射。
#[test]
fn death_effect_once() -> Result<()> {
    for hp_first in [true, false] {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(22, Some(group), 0);
        let map = &room.collision;
        let mut player = actor(&pvf, 22, [180, 60, 0])?;
        let identity = battle.monsters[0].identity();
        let hp = ObjectMessage::Hp(HpPacket {
            identity,
            requested: 0,
            decrease: battle.monsters[0].hp,
        });
        let state = ObjectMessage::State(SetStatePacket {
            network_id: identity[0],
            object_id: identity[1],
            state: CharacterState::Dead.native_code() as u8,
            arguments: vec![4],
        });
        let messages = if hp_first { [hp, state] } else { [state, hp] };
        for message in messages {
            assert!(battle.receive_object(11, message, map)?);
        }
        if hp_first {
            battle.monsters[0].confirm_death()?;
        }
        assert!(battle.monsters[0].visible());
        assert!(battle.update(&mut player, map, 250, &[])?.is_empty());
        assert_eq!(battle.death_effects.len(), 1);
        assert_eq!(battle.death_effects[0].action, 4);
        assert!(!battle.monsters[0].visible());
        assert_eq!(battle.open(), hp_first);
        battle.monsters[0].confirm_death()?;
        assert!(battle.open());
        assert!(battle.update(&mut player, map, 500, &[])?.is_empty());
        assert!(battle.death_effects.is_empty());
        assert!(!battle.monsters[0].visible());
    }
    Ok(())
}

/// 38 可先于整个对等批次，也可夹在零 HP 和 05 之间。浮空末帧只校正一次死亡的显示。
#[test]
fn death_effect_late_packets() -> Result<()> {
    for confirm_first in [true, false] {
        let (pvf, room, mut battle, group) = fixture()?;
        let map = &room.collision;
        battle.install_control(22, Some(group), 0);
        let mut player = actor(&pvf, 22, [180, 60, 0])?;
        let id = battle.monsters[0].identity();
        let hp = battle.monsters[0].hp;
        let state = |action| ObjectMessage::State(SetStatePacket {
            network_id: id[0],
            object_id: id[1],
            state: CharacterState::Dead.native_code() as u8,
            arguments: vec![action],
        });
        let motion = |z| ObjectMessage::Motion(MotionPacket {
            object: id,
            owner: [0x111, 11],
            room: [0; 2],
            position: [244., 261., z],
            velocity: [0.; 3],
            acceleration: [0; 3],
            remaining: [0; 3],
            direction: 1,
        });
        if confirm_first {
            battle.monsters[0].confirm_death()?;
        } else {
            assert!(battle.receive_object(11, ObjectMessage::Hp(HpPacket {
                identity: id, requested: 0, decrease: hp,
            }), map)?);
        }
        assert!(battle.update(&mut player, map, 32, &[])?.is_empty());
        assert!(battle.receive_object(11, motion(-1.), map).is_err());
        assert!(battle.receive_object(11, motion(16.), map)?);
        battle.monsters[0].confirm_death()?;
        assert!(!battle.receive_object(11, ObjectMessage::Hp(HpPacket {
            identity: id, requested: hp, decrease: -hp,
        }), map)?);
        assert!(!battle.receive_object(22, state(0), map)?);
        assert!(!battle.receive_object(11, state(6), map)?);
        assert!(battle.receive_object(11, state(4), map)?);
        let at = death::duration(battle.monsters[0].max_hp(), id[1]);
        assert!(battle.update(&mut player, map, at, &[])?.is_empty());
        assert_eq!(battle.death_effects.len(), 1);
        let effect = &battle.death_effects[0];
        assert_eq!((effect.identity, effect.position, effect.action), (id, [244, 261, 16], 4));
        assert!(!battle.receive_object(11, motion(0.), map)?);
        assert!(!battle.receive_object(11, state(3), map)?);
        assert!(battle.update(&mut player, map, at + 32, &[])?.is_empty());
        assert!(battle.death_effects.is_empty());
        assert!(battle.open());
    }
    Ok(())
}

/// 频道与对等包分两条连接抵达。用洛兰的实际怪物验证两次零 HP、路由重建、换主和迟到的 38。
#[test]
fn take_over_during_death() -> Result<()> {
    let (pvf, room, mut battle, mut group) = fixture()?;
    battle.install_control(22, Some(group), 0);
    let identity = battle.monsters[0].identity();
    let remaining = battle.monsters[0].hp / 2;
    assert!(remaining > 0);
    let lethal = || {
        ObjectMessage::Hp(HpPacket {
            identity,
            requested: 0,
            decrease: remaining,
        })
    };
    assert!(battle.receive_object(
        11,
        ObjectMessage::Hp(HpPacket {
            identity,
            requested: remaining,
            decrease: remaining
        }),
        &room.collision
    )?);
    for _ in 0..2 {
        assert!(battle.receive_object(11, lethal(), &room.collision)?);
    }
    battle.reset_peer();
    assert_eq!(battle.monsters[0].hp, 0);
    assert!(!battle.open());
    let mut player = actor(&pvf, 22, [180, 60, 0])?;
    group.members[0] = None;
    group.leader = 1;
    assert!(battle.retain_control(Some(group)));
    assert_eq!(battle.monsters[0].master(), None);
    assert!(
        battle
            .update(&mut player, &room.collision, 32, &[])?
            .is_empty()
    );
    assert_eq!(battle.monsters[0].master(), Some(22));
    assert_eq!(battle.monsters[0].hp, remaining);
    assert_ne!(battle.monsters[0].state, State::Down);
    assert!(!battle.receive_object(11, lethal(), &room.collision)?);
    battle.monsters[0].confirm_death()?;
    battle.reset_peer();
    battle.monsters[0].take_control(64)?;
    assert_eq!(battle.monsters[0].hp, 0);
    assert!(battle.open());
    Ok(())
}
