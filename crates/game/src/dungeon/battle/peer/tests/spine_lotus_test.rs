//! 4037 的 CNLotus 实际主体、附层、状态包和死亡粒子。
use super::*;

/// 比较原附加动作下标，不能用相同文件路径代替不同动画实例。
fn layers(m: &Monster) -> Vec<(usize, i32)> {
    let mut result: Vec<_> = m
        .attached
        .iter()
        .map(|(a, _)| {
            let (&index, _) = m
                .data
                .attack_motion
                .extra
                .iter()
                .find(|(_, motion)| Arc::ptr_eq(&motion.clip, &a.clock.clip))
                .expect("unknown CNLotus animation");
            (index, a.layer)
        })
        .collect();
    result.sort_unstable();
    result
}

/// 820750、81EA40、81F280 的待机、十七种攻击和死亡入口，巢穴不随着换招重复挂入。
#[test]
fn spine_lotus_layers() -> Result<()> {
    let (pvf, room, mut battle, _) = spine::fixture(4037, 0, 37)?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 3002);
    m.info.monster_type = 3;
    let [x, y, z] = m.position();
    assert_eq!(m.drop_origin(), [x - 230, y, z]);
    assert_eq!(m.position(), [x, y, z]);
    assert_eq!(m.native.first_target_sound, Some("LOTUS_LAUGH"));
    assert!(m.fixed_position() && !m.right && m.blocks_status_install());
    let mut player = actor(pvf, 11, m.position())?;
    let lair = [(0, -500), (1, -400), (2, -300), (3, -100), (4, -100)];
    let arms = [-600, -100, 200, 300];
    let effects = [-590, -90, 210, 310];
    let mut ready = lair.to_vec();
    ready.extend(
        arms.into_iter()
            .enumerate()
            .map(|(n, layer)| (n + 10, layer)),
    );
    assert_eq!(layers(m), ready);
    assert!(
        m.native
            .sound_groups
            .contains(&(16, Some("LOTUS_READY_LOOP")))
    );
    let mut warning = m.state_packet();
    warning.state = 18;
    warning.arguments.clear();
    for slot in 0..=16 {
        let now = 6000 + slot as i32 * 1000;
        let state = State::Attack(m.data.attack_slot(slot).unwrap());
        m.switch(state, now)?;
        let mut expected = lair.to_vec();
        match slot {
            0..=7 => {
                let arm = slot / 2;
                let offset = if slot % 2 == 0 { 4 } else { 0 };
                expected = ready.clone();
                expected.retain(|&(n, _)| n != 10 + arm);
                expected.push((20 + arm + offset, effects[arm]));
                expected.push((28 + arm + offset, arms[arm]));
            }
            9 => expected.extend(
                arms.into_iter()
                    .enumerate()
                    .map(|(n, layer)| (n + 32, layer)),
            ),
            10 | 11 => {
                expected = ready.clone();
                expected.push((slot + 8, -200));
            }
            16 => expected.extend([(16, 400), (17, -200)]),
            _ => {}
        }
        assert_eq!(layers(m), expected, "slot {slot}");
        assert_eq!(
            m.receive(&room.collision, ObjectMessage::State(warning.clone()))?,
            matches!(slot, 12 | 13)
        );
        assert_eq!(m.state, state);
        if matches!(slot, 12 | 13) {
            assert_eq!(m.native.sounds.last().copied(), Some("TRAP_OCTOPUS_READY"));
        }
        m.switch(State::Waiting, now + 10)?;
        assert_eq!(layers(m), ready);
    }
    m.hp = 0;
    m.switch(State::Down, 24000)?;
    assert!(
        m.objects
            .outputs
            .iter()
            .any(|output| matches!(output.3, crate::action::Command::Shake([4, 1000])))
    );
    assert_eq!(
        layers(m),
        [
            (5, -500),
            (6, -400),
            (7, -300),
            (8, -100),
            (9, -100),
            (15, 100)
        ]
    );
    assert!(m.native.sounds.ends_with(&["LOTUS_DIE", "LOTUS_BREAK"]));
    m.emit_lotus_smoke(&mut player, 24000);
    for now in (24000..25000).step_by(10) {
        player.particles.advance(pvf, &mut player.objects, now)?;
        if !player.particles.particles.is_empty() {
            return Ok(());
        }
    }
    anyhow::bail!("DieSmoke.ptl")
}

/// 820660 只由控制端抽取六次触手。副本通过 05 保持完全相同的主体、加速和特效抑制。
#[test]
fn spine_lotus_chain_peers() -> Result<()> {
    let (pvf, mut room, _, group) = spine::fixture(4037, 0, 37)?;
    room.monster_difficulty.dungeon_index = Some(26);
    let (_, maps) = spine::catalog();
    let map = &room.collision;
    for start in [10, 11] {
        let mut host = Battle::load(pvf, maps, &room, false, 0)?;
        let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
        host.install_control(11, Some(group.clone()), 0);
        peer.install_control(22, Some(group.clone()), 0);
        let pos = host.monsters[0].position();
        let mut a = actor(pvf, 11, [pos[0] - 120, pos[1], 0])?;
        a.runtime.hit_enabled = false;
        let b = actor(pvf, 22, [pos[0] - 150, pos[1], 0])?;
        for battle in [&mut host, &mut peer] {
            let m = &mut battle.monsters[0];
            m.set_master(Some(11), 0);
            m.set_native_attribute_multiplier(10, 1.25);
        }
        host.monsters[0].probe_attack(start, 0)?;
        let mut states = vec![];
        for now in (0..30000).step_by(10) {
            a.runtime.resources.now_ms = now;
            host.update(&mut a, map, now, &[&b])?;
            let mut packets = vec![];
            host.collect_peer([0x111, 11], [3, 1], now, &mut packets)?;
            for msg in packets {
                if msg.opcode != SET_STATE {
                    continue;
                }
                let state = SetStatePacket::decode_body(&msg.body)?;
                assert_eq!(state.state, 8);
                let slot = state.arguments.first().copied();
                assert!(peer.receive_object(11, ObjectMessage::State(state), map)?);
                let h = &host.monsters[0];
                let p = &peer.monsters[0];
                assert_eq!(h.state, p.state);
                assert_eq!(layers(h), layers(p));
                assert_eq!(h.position(), pos);
                assert!(!h.right && !p.right);
                assert_eq!(h.native_multipliers[&10], p.native_multipliers[&10]);
                if h.state == State::Waiting {
                    assert_eq!(h.native_multipliers[&10], 1.25);
                    assert!(
                        slot.is_some_and(|s| (0..8).contains(&s) && (s as usize) % 2 == 11 - start)
                    );
                    break;
                }
                assert_eq!(h.native_multipliers[&10], 3.25);
                assert_eq!(h.animation.speed_percent, p.animation.speed_percent);
                let slot = slot.unwrap() as usize;
                if states.is_empty() {
                    assert_eq!(slot, start);
                } else {
                    assert!(slot < 8 && slot % 2 == 11 - start);
                    assert!(layers(h).iter().all(|&(n, _)| !(20..28).contains(&n)));
                }
                states.push(slot);
            }
            if host.monsters[0].state == State::Waiting {
                break;
            }
        }
        assert_eq!(states.len(), 7, "{states:?}");
        assert_eq!(host.monsters[0].state, State::Waiting);
    }
    Ok(())
}

/// 81EFD0 根据全员干扰发射器及血量条件开关槽 16，81FFDA 在冷却相等时仍拒绝。
#[test]
fn spine_lotus_mind_mode() -> Result<()> {
    let (pvf, room, mut battle, _) = spine::fixture(4037, 0, 37)?;
    battle.install_control(11, None, 0);
    let pos = battle.monsters[0].position();
    let mut a = actor(pvf, 11, [pos[0] - 100, pos[1], 0])?;
    let mut b = actor(pvf, 22, pos)?;
    for now in (0..=2500).step_by(10) {
        a.runtime.resources.now_ms = now;
        battle.update(&mut a, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        assert_eq!(m.position(), pos);
        assert!(!m.right);
        if m.native_ai_mode.mode == 23 {
            break;
        }
    }
    let m = &mut battle.monsters[0];
    assert_eq!(m.native_ai_mode.mode, 23);
    let i = m.data.attack_slot(16).unwrap();
    m.apply_condition([0, 1]);
    a.runtime.resources.worn_ids[17] = 22053;
    b.runtime.resources.worn_ids[17] = 22053;
    m.lotus_mind_enabled([&a, &b].into_iter());
    assert!(matches!(
        m.attack_timers[i],
        AttackTimer::Disabled | AttackTimer::DisabledRunning(_)
    ));
    b.runtime.resources.worn_ids[17] = 0;
    m.lotus_mind_enabled([&a, &b].into_iter());
    assert!(matches!(
        m.attack_timers[i],
        AttackTimer::Ready | AttackTimer::Running(_)
    ));
    assert!(!m.lotus_mind_ready(5000));
    assert!(m.lotus_mind_ready(5001));
    m.switch(State::Attack(i), 5001)?;
    m.switch(State::Waiting, 6000)?;
    assert!(!m.lotus_mind_ready(11000));
    assert!(m.lotus_mind_ready(11001));
    Ok(())
}

/// 820498 通过 11h 按原登记顺序选敌。伪装席不入表，角色和受控召唤物按完整身份分别结算。
#[test]
fn spine_lotus_mind_targets() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    let (pvf, room, mut battle, group) = spine::fixture(4037, 0, 37)?;
    battle.install_control(11, Some(group), 0);
    let [x, y, _] = battle.monsters[0].position();
    let pos = [x - 120, y, 0];
    let mut a = actor(pvf, 11, pos)?;
    let mut b = actor(pvf, 22, [x - 400, y, 0])?;
    b.effects.camouflaged = true;
    let mut info = battle.monsters[0].info.clone();
    info.monster_index = 250;
    info.monster_level = 8;
    let data = Template::load(
        pvf,
        &Doc::paths(pvf)?,
        &info,
        &battle.tables,
        &battle.monster_resources,
        Origin::Map(room.monster_difficulty, room.start.map_random_seed),
    )?;
    // 在 81FFDA 的严格冷却门后建立受体，和第一次可施放的精神攻击共用创建时刻。
    let cast = 5001;
    let donor = Monster::spawn(Arc::new(data), info, pos, true, cast)?;
    let ally = [0x211, 11];
    let mut target = donor.spawn_copy(ally, pos, 0, cast)?;
    target.set_master(Some(11), cast);
    battle.monsters.push(target);
    battle.refresh_target_order();
    let boss = &mut battle.monsters[0];
    boss.set_master(Some(11), cast);
    boss.probe_attack(16, cast)?;
    // 820D37 在 1 帧选敌。对齐该帧，避免受体先进入章鱼扑咬或在 501BB0 重分配给另一席。
    boss.animation.seek_to_frame(1, cast)?;
    let mut found = false;
    for now in [cast, cast + 10] {
        a.runtime.resources.now_ms = now;
        battle.update(&mut a, &room.collision, now, &[&b])?;
        for packet in std::mem::take(&mut battle.summons.created) {
            if packet.opcode != SET_STATE {
                continue;
            }
            let p = SetStatePacket::decode_body(&packet.body)?;
            if p.state != 19 {
                continue;
            }
            assert_eq!(p.arguments.len(), 7);
            assert_eq!(&p.arguments[..2], &[0x111, 11]);
            assert_eq!(&p.arguments[3..5], &[0x211, 11]);
            assert_eq!(p.arguments[6], 0xffff);
            let personal = ActiveStatus::from_id(p.arguments[2])?;
            let pet = ActiveStatus::from_id(p.arguments[5])?;
            assert!(a.runtime.has_active_status(personal));
            let target = &battle.monsters[1];
            assert_eq!(target.master(), Some(11));
            assert!(target.active() && target.hp > 0 && !target.acknowledged);
            assert!(!target.blocks_status_install() && !target.status_immune());
            assert!(
                target.statuses.as_ref().is_some_and(|s| s.has(pet)),
                "未安装 {pet:?}，状态 {:?} 等级 {}",
                target.state,
                target.info.monster_level
            );
            assert!(battle.monsters[0].native.mind.is_empty());
            found = true;
        }
        if found {
            break;
        }
    }
    assert!(found);
    Ok(())
}

#[path = "spine_lotus/natural_test.rs"]
mod natural;
