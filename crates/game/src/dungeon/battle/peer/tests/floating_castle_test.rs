//! 悬空城真实放置行。指令源、受令者、预警创建席分别检查。
use super::*;

/// 4607 的第六行是阿克雄，其余九行均为勒格恩。原始命令的接收者可以排在发令者前面。
#[test]
fn floating_castle_legion() -> Result<()> {
    let (pvf, mut room, _, group) = placement_fixture(4607, 5, 27)?;
    let maps = MapCatalog::load(&pvf)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    let mut row = data.monsters[0].clone();
    data.monsters.clear();
    for i in 0..10 {
        row.list_index = i;
        row.monster_unique_id = 10000 + i as u16;
        row.monster_index = maps.maps[&4607]
            .map
            .dungeon
            .placement(i)
            .unwrap()
            .index
            .try_into()?;
        data.monsters.push(row.clone());
    }
    let map = &room.collision;
    let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for battle in [&mut host, &mut peer] {
        for m in &mut battle.monsters {
            m.set_master(Some(11), 0);
            assert!(!m.advance_knight_wake(2400)?);
            m.last = Some(2400);
            m.next_attack = 20000;
        }
    }
    let commander = &mut host.monsters[5];
    assert_eq!(commander.info.monster_index, 50063);
    let [x, y, _] = commander.position();
    let mut player = actor(&pvf, 11, [x + 50, y, 0])?;
    player.runtime.hit_enabled = false;
    commander.control.target = Some(crate::action::Key::Character([0x111, 11]));
    commander.switch(State::Attack(commander.data.attack_slot(2).unwrap()), 2400)?;
    let mut start = None;
    for now in (2410..10000).step_by(10) {
        player.runtime.resources.now_ms = now;
        host.update(&mut player, map, now, &[])?;
        let issued = host.monsters.iter().filter(|m| m.legion_sliding()).count();
        if issued > 0 {
            assert_eq!(issued, 9);
            assert_eq!(host.monsters[5].animation.frame, Some(4));
            start = Some(now);
            break;
        }
    }
    let now = start.context("missing Axion command")?;
    let m = &host.monsters[0];
    assert_eq!(m.right, m.position()[0] < x + 50);
    assert!(m.data.knight.as_ref().unwrap().slide.is_some());
    assert!(
        m.animation
            .clip
            .frames
            .iter()
            .any(|f| !f.attack_boxes.is_empty())
    );
    let state = m.state_packet();
    assert_eq!((state.state, &state.arguments), (23, &vec![0x111, 11]));
    let mut bad = state.clone();
    bad.arguments.pop();
    assert!(!peer.receive_object(11, ObjectMessage::State(bad), map)?);
    assert!(!peer.receive_object(22, ObjectMessage::State(state.clone()), map)?);
    assert!(peer.receive_object(11, ObjectMessage::State(state.clone()), map)?);
    assert!(!peer.receive_object(11, ObjectMessage::State(state), map)?);
    let origin = m.position[0];
    let sign = if m.right { 1. } else { -1. };
    let mut moved = false;
    let mut launched = false;
    host.monsters[5].switch(State::Waiting, now)?;
    for time in (now + 10..now + 3000).step_by(10) {
        player.runtime.resources.now_ms = time;
        host.update(&mut player, map, time, &[])?;
        let m = &host.monsters[0];
        if !m.legion_sliding() {
            assert!(m.attack_motion.axes.is_none());
            break;
        }
        if let Some(axes) = m.attack_motion.axes {
            if !launched {
                assert_eq!(axes[0].velocity, 1400. * sign);
                assert_eq!(axes[0].acceleration_remaining_ms, 700);
                launched = true;
            } else {
                assert!(axes[0].velocity.abs() < 1400.);
            }
        }
        moved |= (m.position[0] - origin) * sign > 0.;
    }
    assert!(launched && moved && !host.monsters[0].legion_sliding());
    Ok(())
}

/// 7FF620 检查严格大于、长帧、结束帧及接收方预警，闭眼独立于四个普通攻击槽。
#[test]
fn floating_castle_eyes() -> Result<()> {
    for row in [8, 9] {
        let (pvf, room, mut host, group) = placement_fixture(4609, row, 27)?;
        let mut peer = placement_fixture(4609, row, 27)?.2;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let m = &mut host.monsters[0];
        let [_, y, _] = m.position();
        let mut local = actor(&pvf, 11, [room.collision.columns() as i32 * 8, y, 0])?;
        local.runtime.hit_enabled = false;
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.switch(State::Attack(0), 0)?;
        let map = &room.collision;
        let attack = m.state_packet();
        assert_eq!((attack.state, &attack.arguments), (8, &vec![0]));
        assert!(m.native.eye_pending && !m.eye_closed());
        assert!(m.super_armor());
        assert!(peer.receive_object(11, ObjectMessage::State(attack), map)?);
        host.update(&mut local, map, 0, &[])?;
        let m = &host.monsters[0];
        assert!(m.eye_closed() && m.super_armor());
        assert!(
            m.attached
                .iter()
                .any(|(a, _)| a.path.to_ascii_lowercase().ends_with("eyeclose.ani"))
        );
        assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
        let mut markers = vec![];
        for now in [0, 500, 501, 1001, 1002, 3000, 5000, 5001] {
            if now == 1002 {
                local.runtime.physics.axes[0].position += 16.;
            }
            local.runtime.resources.now_ms = now;
            host.update(&mut local, map, now, &[])?;
            host.resolve_zealots(&pvf, map, &mut local, now)?;
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode == CREATE_PASSIVE_OBJECT
                    && let Ok(p) = StationaryObjectPacket::<24>::decode_body(&msg.body)
                {
                    assert_eq!(p.index, 48012);
                    assert_eq!(WarningData::header(&p.data)?.index, 30303);
                    assert_eq!(p.position.map(i32::from), local.runtime.position());
                    assert!(peer.receive_monster_warning(&pvf, 11, &p, map, now)?);
                    assert!(!peer.receive_monster_warning(&pvf, 11, &p, map, now)?);
                    markers.push(now);
                }
            }
        }
        assert_eq!(markers, [501, 1002, 3000, 5000]);
        let m = &mut host.monsters[0];
        assert_eq!(m.state, State::Waiting);
        assert!(!m.super_armor());
        m.switch(State::Attack(0), 29999)?;
        assert!(!m.native.eye_pending);
        assert!(matches!(m.state, State::Attack(_)));
        assert!(
            m.attached
                .iter()
                .any(|(a, _)| a.path.to_ascii_lowercase().ends_with("eyeflash_quake.ani"))
        );
        m.switch(State::Waiting, 30000)?;
        m.switch(State::Attack(0), 30000)?;
        assert!(m.native.eye_pending && !m.eye_closed());
        host.update(&mut local, map, 30000, &[])?;
        assert!(host.monsters[0].eye_closed());
    }
    Ok(())
}

/// 5593A2 缺省按目标，905B89 的非零指令永久置位。核对 5017F4 的停止方向和水平速度边界。
#[test]
fn floating_castle_base_facing() -> Result<()> {
    for id in [600, 601, 704, 705, 751, 752, 50023, 50024, 50062, 50063] {
        assert!(native_rtti::base_facing(id));
    }
    let normal = Doc::parse(b"[fix move direction] 0")?.facing()?;
    assert!(!normal.base_standing(true, 888, 448, 0.));
    assert!(normal.base_standing(false, 11, 448, 0.));
    assert!(!normal.base_standing(true, 448, 448, 150.));
    let fixed = Doc::parse(b"[fix move direction] 1\n[fix move direction] 0")?.facing()?;
    assert!(fixed.base_standing(true, 888, 448, -5.));
    assert!(!fixed.base_standing(true, 11, 448, -6.));
    assert!(fixed.base_standing(false, 888, 448, 6.));
    Ok(())
}

/// 不指定攻击槽。角色保持在双方视野内，关闭受击以完整观察两分钟的选招和独立对象。
#[test]
fn floating_castle_eye_natural_lasers() -> Result<()> {
    for row in [8, 9] {
        let (pvf, mut room, _, _) = placement_fixture(4609, row, 27)?;
        let MapInfo::Create(data) = &mut room.start.info else {
            unreachable!()
        };
        data.monsters[0].monster_type = 3;
        let mut battle = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
        battle.install_control(11, None, 0);
        let map = &room.collision;
        let mut player = actor(&pvf, 11, [map.columns() as i32 * 8, 260, 0])?;
        player.runtime.damage.clock = || 0;
        player.runtime.damage.random.borrow_mut().seed = 219;
        player.runtime.hit_enabled = false;
        player.runtime.attack_enabled = false;
        let mut closed = vec![];
        let mut previous = 0;
        let mut slots = std::collections::BTreeSet::new();
        let mut objects = std::collections::BTreeSet::new();
        for now in (0..=120000).step_by(20) {
            player.runtime.physics.axes[1].position = battle.monsters[0].position[1];
            player.runtime.resources.now_ms = now;
            battle.update(&mut player, map, now, &[])?;
            battle.resolve_zealots(&pvf, map, &mut player, now)?;
            let m = &battle.monsters[0];
            let state = m.state_packet().state;
            if state == 20 && previous != 20 {
                assert_eq!(previous, 8);
                closed.push(now);
            }
            if let State::Attack(i) = m.state {
                assert_eq!(m.right, row == 9);
                assert!(m.super_armor());
                slots.insert(m.data.skills[i].index);
            }
            previous = state;
            for o in &m.objects.instances {
                objects.insert(o.definition.index);
            }
        }
        assert!(
            closed.len() >= 2 && closed.windows(2).all(|w| w[1] - w[0] >= 30000),
            "row {row} {closed:?} {slots:?} {objects:?}"
        );
        assert!(
            !slots.is_empty()
                && !slots.contains(&1)
                && !objects.contains(&48029)
                && !objects.contains(&30301)
        );
        assert!(
            [48012, 30303, 30304].iter().all(|id| objects.contains(id)),
            "{objects:?}"
        );
    }
    Ok(())
}

/// 4608 两个施法者使用真实魔杖攻击。先检查施法退出、ATK 快照和到期，再核对实际扣血。
#[test]
fn floating_castle_enchant() -> Result<()> {
    for (row, element) in [(3, 0), (7, 1)] {
        let (pvf, room, mut enhanced, _) = placement_fixture(4608, row, 27)?;
        let map = &room.collision;
        let mut losses = vec![];
        for enchanted in [false, true] {
            let m = &mut enhanced.monsters[0];
            let [x, y, _] = m.position();
            let mut local = actor(&pvf, 11, [x + 65, y, 0])?;
            local.update(0, &Default::default(), Some(map))?;
            let hp = local.runtime.hp.value;
            enhanced.install_control(11, None, 0);
            let m = &mut enhanced.monsters[0];
            m.right = true;
            m.set_mode_clock(4, 0);
            if enchanted {
                let mut draws = [99, 99, 0].into_iter();
                assert!(m.sorceress_mode(true, 334, || draws.next().unwrap())?);
                assert_eq!(m.state_packet().state, 17);
                assert!(m.state_packet().arguments.is_empty());
                assert!(m.enchantments.is_empty());
                m.switch(State::Waiting, 500)?;
                enhanced.resolve_sorceress(0, &mut local, &[], map, 500)?;
            } else {
                local.runtime.damage.random_value();
            }
            let m = &mut enhanced.monsters[0];
            m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 600)?;
            let base = m.data.skills[0].attack.as_ref().unwrap();
            assert!(base.weapon_damage_apply);
            if enchanted {
                let current = m.enchanted_attack(base).unwrap();
                assert!(current.elemental_properties.contains(&element));
                let max = local.runtime.resources.statuses.table.max_level;
                assert_eq!(
                    current.damage_bonus - base.damage_bonus,
                    crate::random::interpolate_range(2., 200., 21, max - 1) as i32
                );
                assert!(!m.enchantments[0].active(500));
                assert!(!m.enchantments[0].active(10500));
                let mut disabled = base.clone();
                disabled.weapon_damage_apply = false;
                assert!(m.enchanted_attack(&disabled).is_none());
            }
            for now in (600..=3600).step_by(10) {
                local.runtime.resources.now_ms = now;
                enhanced.update(&mut local, map, now, &[])?;
                if local.runtime.hp.value < hp {
                    break;
                }
            }
            losses.push(hp - local.runtime.hp.value);
            let m = &mut enhanced.monsters[0];
            if enchanted {
                assert!(
                    m.enchanted_attack(m.data.skills[0].attack.as_ref().unwrap())
                        .is_some()
                );
                m.switch(State::Attack(0), 10500)?;
                assert!(m.enchantments.is_empty());
            } else {
                enhanced = placement_fixture(4608, row, 27)?.2;
            }
        }
        assert!(losses[0] > 0 && losses[1] > losses[0], "{row}: {losses:?}");
    }
    Ok(())
}

/// 分别验证死亡 05 先到、生命 0C 先到、频道 38 先到，以及 06 接管后保存的死亡请求。
#[test]
fn floating_castle_eye_death() -> Result<()> {
    for row in [8, 9] {
        let (pvf, room, mut host, group) = placement_fixture(4609, row, 27)?;
        host.install_control(11, Some(group), 0);
        let map = &room.collision;
        let m = &mut host.monsters[0];
        let pos = m.position();
        let id = m.identity();
        let previous = m.hp;
        let hp = || {
            ObjectMessage::Hp(HpPacket {
                identity: id,
                requested: 0,
                decrease: previous,
            })
        };
        m.die()?;
        m.killer = Some(11);
        m.death.as_mut().unwrap().action = 4;
        let saved = m.state_packet();
        let state = || ObjectMessage::State(saved.clone());
        let mut local = actor(&pvf, 11, pos)?;
        let mut other = actor(&pvf, 22, pos)?;
        assert_eq!(host.update(&mut local, map, 250, &[&other])?.len(), 1);
        assert!(!host.monsters[0].eye_dying());
        for order in 0..3 {
            let mut peer = placement_fixture(4609, row, 27)?.2;
            peer.install_control(22, Some(group), 0);
            if order == 2 {
                peer.monsters[0].confirm_death()?;
                assert!(!peer.receive_object(11, state(), map)?);
                assert!(!peer.monsters[0].visible());
                continue;
            }
            if order == 1 {
                assert!(peer.receive_object(11, hp(), map)?);
            }
            assert!(peer.receive_object(11, state(), map)?);
            assert!(peer.receive_object(11, hp(), map)?);
            let mut count = 0;
            other.particles.quality = 2;
            for now in [
                0, 300, 301, 500, 601, 602, 903, 1000, 1204, 1505, 1600, 1800, 4000,
            ] {
                assert!(peer.update(&mut other, map, now, &[&local])?.is_empty());
                let m = &peer.monsters[0];
                assert_eq!(m.state_packet().state, 9);
                assert_eq!(m.attack_motion.extra, Some(2));
                assert!(
                    m.animation
                        .clip
                        .frames
                        .iter()
                        .all(|f| f.damage_boxes.is_empty())
                );
                assert!(m.visible());
                assert_eq!(m.alpha(), 255);
                if now == 500 {
                    assert_eq!(m.eye_death_overlay(), Some((5, [255, 255, 255, 127])));
                }
                if now >= 1000 {
                    assert_eq!(m.eye_death_overlay(), Some((5, [255, 255, 255, 0])));
                }
                let mut messages = Vec::new();
                peer.collect_peer([0x111, 22], [0; 2], now, &mut messages)?;
                for msg in messages {
                    if msg.opcode != CREATE_PASSIVE_OBJECT {
                        continue;
                    }
                    let (mut p, dir) = StatusObjectPacket::decode_directed(&msg.body)?;
                    assert!(peer.eye_death_contact(&p, dir.initial_right()));
                    assert_eq!(
                        p.contact,
                        [pos[0] as i16, pos[1] as i16, pos[2] as i16 + 50, 0, 0, 0]
                    );
                    p.target = [0x111, 11];
                    assert!(!peer.eye_death_contact(&p, dir.initial_right()));
                    count += 1;
                }
                assert_eq!(
                    count,
                    [301, 602, 903, 1204, 1505]
                        .iter()
                        .filter(|&&v| v <= now)
                        .count()
                );
                if order == 0 && now == 301 {
                    peer.monsters[0].confirm_death()?;
                    assert!(peer.update(&mut other, map, 5000, &[&local])?.is_empty());
                    assert!(peer.monsters[0].death_ready() && peer.death_effects.is_empty());
                    break;
                }
                if now == 1800 {
                    assert!(!other.particles.particles.is_empty());
                    peer.monsters[0].set_master(Some(22), now);
                }
            }
            if order == 1 {
                assert!(peer.update(&mut other, map, 4001, &[])?.is_empty());
                let m = &peer.monsters[0];
                assert_eq!(m.state_packet().state, 5);
                assert_eq!(m.state_packet().arguments, [4]);
                assert_eq!(m.attack_motion.extra, None);
                assert_eq!(peer.update(&mut other, map, 4251, &[])?.len(), 1);
                assert!(peer.update(&mut other, map, 4501, &[])?.is_empty());
            }
        }
    }
    Ok(())
}

/// 4608 全部十行从进房开始，十秒后只保留一名施法者，不指定状态、条件、技能或抽样结果。用实际 16h 确认召唤落地。
#[test]
fn floating_castle_natural_summons() -> Result<()> {
    for (row, child) in [(3, 601), (7, 600)] {
        let (pvf, mut room, _, _) = placement_fixture(4608, row, 27)?;
        let maps = MapCatalog::load(&pvf)?;
        let MapInfo::Create(data) = &mut room.start.info else {
            unreachable!()
        };
        let mut entry = data.monsters.pop().unwrap();
        for i in 0..10 {
            entry.list_index = i;
            entry.monster_unique_id = 10000 + u16::from(i);
            entry.monster_index = maps.maps[&4608]
                .map
                .dungeon
                .placement(i)
                .unwrap()
                .index
                .try_into()?;
            entry.monster_level = if matches!(i, 3 | 7) { 28 } else { 27 };
            data.monsters.push(entry.clone());
        }
        let mut battle = Battle::load(&pvf, &maps, &room, false, 0)?;
        let row = row as usize;
        battle.install_control(11, None, 0);
        let map = &room.collision;
        let mut player = actor(&pvf, 11, battle.monsters[row].position())?;
        player.runtime.damage.clock = || 0;
        player.runtime.damage.random.borrow_mut().seed = 219;
        player.runtime.hit_enabled = false;
        player.runtime.attack_enabled = false;
        let mut spells = Vec::new();
        let mut previous = 0;
        for now in (0..=180000).step_by(20) {
            if now == 10000 {
                for (i, m) in battle.monsters.iter_mut().enumerate() {
                    if i != row {
                        m.confirm_death()?;
                    }
                }
            }
            let m = &battle.monsters[row];
            player.runtime.physics.axes[0].position =
                m.position[0] + if m.right { 150. } else { -150. };
            player.runtime.physics.axes[1].position = m.position[1];
            player.runtime.resources.now_ms = now;
            battle.update(&mut player, map, now, &[])?;
            battle.resolve_zealots(&pvf, map, &mut player, now)?;
            battle.resolve_act_summons(&pvf, map, &mut player, now)?;
            let m = &battle.monsters[row];
            if now < 10000 {
                assert_eq!(m.sorceress.as_ref().unwrap().summoned, 0);
            } else if now == 10000 {
                assert_eq!(
                    m.vapor
                        .scene
                        .iter()
                        .filter(|v| matches!(v.key, crate::action::Key::Monster(_)))
                        .count(),
                    1
                );
            }
            let state = m.state_packet().state;
            if state == 17 && previous != state {
                spells.push((now, m.sorceress.as_ref().unwrap().cast));
            }
            previous = state;
            if battle
                .monsters
                .iter()
                .any(|v| v.info.monster_index == child && v.source() == Some(m.identity()))
            {
                break;
            }
        }
        let m = &battle.monsters[row];
        assert!(
            spells
                .iter()
                .any(|&(t, cast)| t >= 10000 && cast == Some(sorceress::Spell::Summon)),
            "{row} {spells:?}"
        );
        assert!(
            battle
                .monsters
                .iter()
                .any(|v| v.info.monster_index == child && v.source() == Some(m.identity()))
        );
    }
    Ok(())
}

/// 83B2A0 与 839D60 的原生法阵独立验收来源、队伍、模板和等级。
#[test]
fn floating_castle_circle() -> Result<()> {
    for (row, child) in [(3, 601), (7, 600)] {
        let (pvf, room, mut host, group) = placement_fixture(4608, row, 27)?;
        let mut peer = placement_fixture(4608, row, 27)?.2;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let map = &room.collision;
        let m = &mut host.monsters[0];
        let mut local = actor(&pvf, 11, m.position())?;
        m.set_mode_clock(4, 0);
        m.condition = Some([2, 0]);
        let mut draws = [99, 0, 99].into_iter();
        assert!(m.sorceress_mode(true, 334, || draws.next().unwrap())?);
        assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
        assert_eq!(peer.monsters[0].state, State::Custom(0));
        m.switch(State::Waiting, 500)?;
        host.resolve_sorceress(0, &mut local, &[], map, 500)?;
        let mut count = [0; 2];
        for now in (500..=5500).step_by(20) {
            host.resolve_act_summons(&pvf, map, &mut local, now)?;
            for msg in std::mem::take(&mut host.summons.created) {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let p = StationaryObjectPacket::<10>::decode_body(&msg.body)?;
                        assert_eq!(
                            p.data,
                            SummonCircleData::base(child, host.monsters[0].team(), 27)
                        );
                        assert!(peer.receive_native_monster_circle(&pvf, 11, &p, now)?);
                        assert!(!peer.receive_native_monster_circle(&pvf, 11, &p, now)?);
                        count[0] += 1;
                    }
                    SUMMON_MONSTER => {
                        let packet = SummonPacket::decode_body(&msg.body)?;
                        assert!(peer.receive_summon(&pvf, map, &local, packet.clone(), now)?);
                        assert!(!peer.receive_summon(&pvf, map, &local, packet, now)?);
                        count[1] += 1;
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(count, [1, 1]);
        for b in [&host, &peer] {
            assert_eq!(b.monsters[1].info.monster_index, child);
            assert_eq!(b.monsters[1].source(), Some(b.monsters[0].identity()));
        }
    }
    Ok(())
}

/// 同一实例接收端退出 17 后安装附魔。半径边界、驱散和已经出手的攻击分别验证。
#[test]
fn floating_castle_allies() -> Result<()> {
    let (pvf, mut room, _, group) = placement_fixture(4608, 3, 27)?;
    let maps = MapCatalog::load(&pvf)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    for i in [0, 5, 7] {
        let mut row = data.monsters[0].clone();
        row.list_index = i;
        row.monster_unique_id += 1 + u16::from(i);
        row.monster_index = maps.maps[&4608]
            .map
            .dungeon
            .placement(i)
            .unwrap()
            .index
            .try_into()?;
        data.monsters.push(row);
    }
    let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [500, 300, 0])?;
    let mut remote = actor(&pvf, 22, [500, 300, 0])?;
    for b in [&mut host, &mut peer] {
        for (m, x) in b.monsters.iter_mut().zip([500., 800., 801., 600.]) {
            m.position = [x, 300., 0.];
            m.set_master(Some(11), 0);
        }
    }
    let map = &room.collision;
    let m = &mut host.monsters[0];
    m.set_mode_clock(4, 0);
    let mut draws = [99, 99, 0].into_iter();
    assert!(m.sorceress_mode(true, 334, || draws.next().unwrap())?);
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    m.switch(State::Waiting, 500)?;
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    for (b, p) in [(&mut host, &mut local), (&mut peer, &mut remote)] {
        b.resolve_sorceress(0, p, &[], map, 500)?;
        assert_eq!(
            b.monsters
                .iter()
                .map(|m| m.enchantments.len())
                .collect::<Vec<_>>(),
            [1, 1, 0, 1]
        );
        assert!(p.runtime.resources.enchantments.is_empty());
        let ally = &mut b.monsters[3];
        ally.switch(State::Attack(0), 600)?;
        assert!(ally.has_dispellable());
        ally.disenchant();
        assert!(!ally.has_dispellable());
        let base = ally.data.skills[0].attack.as_ref().unwrap();
        assert_eq!(
            ally.enchanted_attack(base).unwrap().damage_bonus - base.damage_bonus,
            29
        );
        ally.switch(State::Attack(0), 610)?;
        assert!(
            ally.enchanted_attack(ally.data.skills[0].attack.as_ref().unwrap())
                .is_none()
        );
    }
    Ok(())
}

/// 低血量火焰光环复用接触对象，首次半间隔，死亡后不再结算。
#[test]
fn floating_castle_flame() -> Result<()> {
    let (pvf, _, mut b, _) = placement_fixture(4608, 3, 27)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let mut p = actor(&pvf, 11, m.position())?;
    m.switch(State::Attack(0), 0)?;
    m.condition = Some([0, 0]);
    m.switch(State::Waiting, 1)?;
    for (now, count) in [
        (1, 0),
        (1500, 0),
        (1501, 1),
        (4500, 0),
        (4501, 1),
        (7501, 0),
    ] {
        if now == 7501 {
            b.monsters[0].hp = 0;
        }
        b.advance_monster_auras(&mut p, &[], now)?;
        let contacts = b.take_native_contacts();
        assert_eq!(contacts.len(), count, "{now}");
        if let Some((packet, _)) = contacts.first() {
            assert_eq!((packet.index, packet.parameter), (42004, 25));
            assert!(b.native_contact_source(11, packet).is_some());
            let mut forged = packet.clone();
            forged.parameter += 1;
            assert!(b.native_contact_source(11, &forged).is_none());
        }
    }
    Ok(())
}

/// 退出施法产生的冰针和模式四转十六的十字冰针沿用同一预警原语。
#[test]
fn floating_castle_ice() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(4608, 7, 27)?;
    let mut peer = placement_fixture(4608, 7, 27)?.2;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let map = &room.collision;
    let mut local = actor(&pvf, 11, host.monsters[0].position())?;
    for b in [&mut host, &mut peer] {
        b.monsters[0].condition = Some([0, 0]);
        b.monsters[0].set_mode_clock(4, 0);
    }
    let m = &mut host.monsters[0];
    let mut rolls = [0, 99, 99, 99].into_iter();
    assert!(m.sorceress_mode(true, 334, || rolls.next().unwrap())?);
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    m.switch(State::Waiting, 500)?;
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    for (now, expected, speed) in [(500, 1, 130), (10000, 0, 100), (10001, 4, 100)] {
        if now > 500 {
            assert!(!host.monsters[0].sorceress_mode(true, now, || 99)?);
        }
        host.resolve_sorceress(0, &mut local, &[], map, now)?;
        host.resolve_zealots(&pvf, map, &mut local, now)?;
        let mut count = 0;
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode == CREATE_PASSIVE_OBJECT
                && let Ok(p) = StationaryObjectPacket::<24>::decode_body(&msg.body)
            {
                let data = WarningData::header(&p.data)?;
                assert_eq!(
                    (p.index, p.parameter, data.index, data.speed),
                    (48012, 1, 30059, speed)
                );
                assert!(peer.receive_monster_warning(&pvf, 11, &p, map, now)?);
                assert!(!peer.receive_monster_warning(&pvf, 11, &p, map, now)?);
                count += 1;
            }
        }
        assert_eq!(count, expected, "{now}");
    }
    Ok(())
}

/// 4601 六名侍剑骑兵的原生十秒整队，下一次整队避开各自上一行和上一列。
#[test]
fn floating_castle_formation() -> Result<()> {
    let (pvf, mut room, _, _) = placement_fixture(4601, 0, 27)?;
    let maps = MapCatalog::load(&pvf)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    for i in 1..6 {
        let mut row = data.monsters[0].clone();
        row.list_index = i;
        row.monster_unique_id += u16::from(i);
        data.monsters.push(row);
    }
    let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
    b.install_control(11, None, 0);
    for m in &mut b.monsters {
        monster_audit::awaken_knight(m)?;
        assert!(!m.formation_due(9999));
    }
    let leader = b
        .monsters
        .iter()
        .enumerate()
        .min_by_key(|(_, m)| m.position()[0])
        .unwrap()
        .0;
    let mut previous = std::collections::BTreeMap::new();
    for now in [10000, 20000] {
        for i in 0..6 {
            assert!(b.monsters[i].formation_due(now));
            b.order_formation(i, &room.collision, now)?;
            assert!(!b.monsters[i].formation_due(now));
        }
        let mut taken = std::collections::BTreeSet::new();
        for (i, m) in b.monsters.iter().enumerate() {
            if i == leader {
                assert_eq!(m.native_ai_mode.mode, 15);
                continue;
            }
            assert_eq!(m.native_ai_mode.mode, 25);
            let [x, y] = m.knight.as_ref().unwrap().formation_position.unwrap();
            assert_eq!([x % 48, y % 48], [0; 2]);
            assert!(taken.insert([x, y]));
            if let Some([a, b]) = previous.insert(i, [x, y]) {
                assert!(x != a && y != b);
            }
        }
        assert_eq!(taken.len(), 5);
    }
    Ok(())
}

/// 对十种怪物的各个原始攻击槽分别回放左右朝向，另跑一次自主选招。
#[test]
fn floating_castle_attack_slots() -> Result<()> {
    let (pvf, _, _, _) = placement_fixture(4601, 0, 27)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut player = actor(&pvf, 11, [0; 3])?;
    for ([map, row, id, level, kind], count) in [
        [4601, 0, 705, 27, 0],
        [4604, 0, 704, 27, 0],
        [4605, 3, 50062, 28, 0],
        [4607, 5, 50063, 28, 0],
        [4608, 0, 601, 27, 0],
        [4608, 3, 50023, 28, 0],
        [4608, 5, 600, 27, 0],
        [4608, 7, 50024, 28, 0],
        [4609, 8, 751, 27, 3],
        [4609, 9, 752, 27, 3],
    ]
    .into_iter()
    .zip([2, 3, 3, 3, 2, 1, 3, 3, 4, 4])
    {
        let report =
            monster_audit::inspect(&pvf, &maps, &mut player, [17, map, row, id, level, kind])?;
        let slots = report["slots"].as_array().unwrap();
        assert_eq!(slots.len(), count, "{id}");
        for s in slots {
            let plays = s["plays"].as_array().unwrap();
            assert_eq!(plays.len(), 2);
            for p in plays {
                assert_eq!(p["exited"], true, "{id} {s}");
            }
        }
        eprintln!(
            "{id} slots={} natural={} probes={}",
            slots.len(),
            report["natural"]["states"],
            report["probes"]
        );
    }
    Ok(())
}

/// 7FF130 在保留时间后只提交纵轴。7FF330 的临时偏移不改变死亡坐标。
#[test]
fn floating_castle_eye_walk_and_loot() -> Result<()> {
    for row in [8, 9] {
        let (_, _, mut b, _) = placement_fixture(4609, row, 27)?;
        let m = &mut b.monsters[0];
        let [x, y, z] = m.position();
        for (right, delta) in [(false, -115), (true, 115)] {
            m.right = right;
            for kind in [0, 3, 8] {
                m.info.monster_type = kind;
                assert_eq!(
                    m.drop_origin(),
                    [x + if kind == 0 { 0 } else { delta }, y, z]
                );
                assert_eq!(m.position(), [x, y, z]);
            }
        }
        m.set_mode_clock(4, 0);
        m.eye_mode(true, 334, || 10)?;
        assert_eq!(m.native_ai_mode.mode, 4);
        m.eye_mode(true, 668, || 9)?;
        assert_eq!(m.native_ai_mode.mode, 5);
        assert_eq!(
            m.choose_walk(walking::Mode::Pursue, [1, -1], 700, || 0),
            Walk::Direction([0, -1])
        );
        assert_eq!(m.pending_walk(1700), Some(Walk::Direction([0, -1])));
        assert_eq!(m.pending_walk(1701), None);
        assert_eq!(
            m.choose_walk(walking::Mode::Approach, [-1, 1], 1701, || 29),
            Walk::Direction([0, 0])
        );
        assert!(m.pending_walk(2701).is_some());
        m.eye_mode(false, 2702, || 99)?;
        assert_eq!(m.native_ai_mode.mode, 13);
        m.switch(State::Damage, 2703)?;
        assert!(m.native.eye_pending);
    }
    Ok(())
}

/// 8ACC39 即使读取失败也写零，重复段中尚未访问的列仍保存上次结果。
#[test]
fn floating_castle_seal_parameters() -> Result<()> {
    let script = dnf_pvf::town::dungeon::DungeonScript::parse(
        b"[minimum required level] 24 [basis level] 27 [maze info] [size] 1 1 [greed] `B`
          [hit count] 50 50 50 50 [seal door appear rate] 10 [hit count] 3 7 [seal door appear rate]"
    )?;
    assert_eq!(script.hit_count, [3, 7, 0, 50]);
    assert_eq!(script.seal_door_appear_rate, 0);
    Ok(())
}

/// DGN 两类事件各自声明的模板须能沿普通放置行加载。这里只验收包，不启用活动。
#[test]
fn floating_castle_event_monsters() -> Result<()> {
    let (pvf, _, _, _) = placement_fixture(4602, 0, 27)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut player = actor(&pvf, 11, [0; 3])?;
    let script = dnf_pvf::town::dungeon::DungeonScript::load(&pvf, 17)?;
    for map in (4601..=4609).chain([60007]) {
        let d = &maps.maps[&map].map.dungeon;
        assert_eq!(d.event_monster_position.len(), 4);
        for (i, &point) in d.event_monster_position.iter().enumerate() {
            for base in [100, 200] {
                assert_eq!(
                    crate::dungeon::event_monsters::position(d, base + i as u8),
                    Some(point)
                );
            }
        }
        assert_eq!(crate::dungeon::event_monsters::position(d, 104), None);
    }
    for id in [61727, 61459] {
        assert!(crate::dungeon::event_monsters::declared(&script, id));
        let report = monster_audit::inspect(&pvf, &maps, &mut player, [17, 4602, 0, id, 27, 0])?;
        let slots = report["slots"].as_array().unwrap();
        // 61727 为 [attack action] 的 Attack1.act，61459 的动作表为空。
        assert_eq!(slots.len(), usize::from(id == 61727));
        if id == 61727 {
            let plays = slots[0]["plays"].as_array().unwrap();
            assert_eq!(plays.len(), 2);
            assert!(plays.iter().all(|p| p["exited"] == true));
        }
    }
    Ok(())
}
